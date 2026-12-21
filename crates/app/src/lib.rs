//! Núcleo nativo headless do Leitor (exposto via JNI para o app Android Kotlin/Compose).

pub mod cards;
pub mod shared;
pub mod worker;

#[cfg(target_os = "android")]
pub mod jni_api;

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{anyhow, Result};
use core_pdf::RgbaImage;
use core_text::Rect;
use image_fx::{Contrast, Fx, Theme};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use store::srs::{self, Rating};
use store::{NewVocab, PageState, Store};

use shared::{HostCallbacks, Paths, Shared};

pub fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Parâmetros derivados do aparelho (docs/device.md): cache = min(64 MB, RAM/24),
/// 1 worker de tradução com < 4 GB de RAM para ficar dentro do orçamento de memória.
pub fn device_params() -> (usize, usize, bool) {
    let ram_kb: u64 = std::fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|s| {
            s.lines()
                .next()
                .and_then(|l| l.split_whitespace().nth(1))
                .and_then(|v| v.parse().ok())
        })
        .unwrap_or(3_000_000);
    let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
    let budget = (48 * 1024 * 1024).min((ram_kb as usize * 1024) / 32);
    let threads = if ram_kb < 4 * 1024 * 1024 { 1 } else { (cores / 2).max(1) };
    let low_ram = ram_kb < 1_600_000;
    (budget, threads, low_ram)
}

pub struct Engine {
    pub sh: Arc<Shared>,
}

impl Engine {
    pub fn start(paths: Paths, host: Arc<dyn HostCallbacks>) -> Result<Self> {
        std::fs::create_dir_all(&paths.data)?;
        drop(Store::open(&paths.db)?);
        let pdf = core_pdf::PdfEngine::start(paths.pdfium.as_deref())?;
        let (budget, threads, low_ram) = device_params();
        log::info!(
            "engine pronto: cache {} MB, {} thread(s) tradução, low_ram={low_ram}",
            budget >> 20,
            threads
        );
        let sh = Shared::new(paths, pdf, host, budget, threads, low_ram);
        worker::spawn_prep(sh.clone());
        worker::spawn_translator(sh.clone());
        Ok(Engine { sh })
    }

    pub fn set_assets_ready(&self, ready: bool) {
        self.sh.assets_ready.store(ready, Ordering::SeqCst);
        self.sh.notify();
        if ready {
            self.sh.emit(json!({ "type": "assets_ready" }));
        }
    }

    pub fn set_battery(&self, level: i32, charging: bool) {
        self.sh.set_battery(level, charging);
    }

    pub fn set_battery_guard(&self, enabled: bool) {
        self.sh.battery_guard.store(enabled, Ordering::SeqCst);
        self.sh.notify();
    }

    pub fn import_book(&self, mut file: File, uri: &str, display_name: &str) -> Result<Value> {
        let mut hasher = Sha256::new();
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            let n = file.read(&mut buf)?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
        }
        let sha = format!("{:x}", hasher.finalize());
        file.seek(SeekFrom::Start(0))?;

        let store = Store::open(&self.sh.paths.db)?;
        // Abre num id temporário se ainda não sabemos o id; depois migra/reabre.
        let tmp_id = u64::MAX - 1;
        let info = self.sh.pdf.open(tmp_id, file)?;
        self.sh.pdf.close(tmp_id);

        let (title, author) = store::parse_title_author(info.title.as_deref(), info.author.as_deref(), display_name);
        let (id, existed) = store.add_book_with_author(&sha, uri, &title, &author, &info.sizes)?;
        store.touch_book(id)?;
        let _ = self.sh.ensure_open(id, uri);

        if !existed {
            // Extrai página 0 imediatamente para resposta instantânea na abertura e no smoke test.
            let lex = self.open_lexicon();
            let _ = worker::prepare_page(&self.sh, &store, lex.as_ref(), id, 0);
            let _ = worker::inspect_cover(&self.sh, &store, id);
        } else if store.book(id)?.map(|b| b.cover_kind == "none").unwrap_or(false) {
            let _ = worker::inspect_cover(&self.sh, &store, id);
        }

        self.sh.current_book.store(id, Ordering::SeqCst);
        let book = store.book(id)?.ok_or_else(|| anyhow!("livro {id} ausente"))?;
        self.sh.current_page.store(book.last_page, Ordering::SeqCst);
        self.sh.notify();
        self.book_json(&store, &book)
    }

    pub fn list_books(&self) -> Result<Value> {
        let store = Store::open(&self.sh.paths.db)?;
        let books = store.books()?;
        let mut out = Vec::with_capacity(books.len());
        for b in &books {
            out.push(self.book_json(&store, b)?);
        }
        Ok(Value::Array(out))
    }

    pub fn open_book(&self, book_id: i64) -> Result<Value> {
        let store = Store::open(&self.sh.paths.db)?;
        let book = store.book(book_id)?.ok_or_else(|| anyhow!("livro {book_id} não encontrado"))?;
        store.touch_book(book_id)?;
        self.sh.ensure_open(book_id, &book.uri)?;
        self.sh.current_book.store(book_id, Ordering::SeqCst);
        self.sh.current_page.store(book.last_page, Ordering::SeqCst);
        // Garante extração imediata da página atual se ainda estiver pendente.
        if store.page_state(book_id, book.last_page).ok() == Some(PageState::Pending) {
            let lex = self.open_lexicon();
            let _ = worker::prepare_page(&self.sh, &store, lex.as_ref(), book_id, book.last_page);
        }
        self.sh.notify();
        let book = store.book(book_id)?.unwrap_or(book);
        self.book_json(&store, &book)
    }

    pub fn delete_book(&self, book_id: i64) -> Result<()> {
        let store = Store::open(&self.sh.paths.db)?;
        if self.sh.current_book.load(Ordering::SeqCst) == book_id {
            self.sh.current_book.store(0, Ordering::SeqCst);
        }
        self.sh.forget(book_id);
        store.delete_book(book_id)?;
        Ok(())
    }

    pub fn update_book_meta(&self, book_id: i64, title: &str, author: &str) -> Result<()> {
        let store = Store::open(&self.sh.paths.db)?;
        store.set_book_meta(book_id, title.trim(), author.trim())?;
        Ok(())
    }

    pub fn get_cover(&self, book_id: i64) -> Result<Option<Vec<u8>>> {
        let store = Store::open(&self.sh.paths.db)?;
        store.encoded_cover(book_id)
    }

    pub fn set_cover(&self, book_id: i64, bytes: &[u8], kind: &str) -> Result<()> {
        let store = Store::open(&self.sh.paths.db)?;
        store.set_cover_with_kind(book_id, bytes, kind)?;
        self.sh.emit(json!({ "type": "cover_ready", "bookId": book_id, "kind": kind }));
        Ok(())
    }

    pub fn set_current_page(&self, book_id: i64, page: u32) -> Result<()> {
        let store = Store::open(&self.sh.paths.db)?;
        store.set_last_page(book_id, page)?;
        self.sh.current_book.store(book_id, Ordering::SeqCst);
        self.sh.current_page.store(page, Ordering::SeqCst);
        self.sh.notify();
        Ok(())
    }

    pub fn set_view_mode(&self, book_id: i64, mode: &str) -> Result<()> {
        let store = Store::open(&self.sh.paths.db)?;
        store.set_view_mode(book_id, mode)?;
        Ok(())
    }

    pub fn page_bounds(&self, book_id: i64, page: u32, auto_crop: bool) -> Result<[f32; 6]> {
        let store = Store::open(&self.sh.paths.db)?;
        let (pw, ph) = store.page_size(book_id, page)?;
        let r = if auto_crop {
            store.crop(book_id)?.unwrap_or_else(|| Rect::new(0.0, 0.0, pw, ph))
        } else {
            Rect::new(0.0, 0.0, pw, ph)
        };
        let x0 = r.x0.clamp(0.0, pw);
        let y0 = r.y0.clamp(0.0, ph);
        let x1 = r.x1.clamp(x0 + 1.0, pw).max(x0 + 1.0);
        let y1 = r.y1.clamp(y0 + 1.0, ph).max(y0 + 1.0);
        Ok([x0, y0, x1, y1, pw, ph])
    }

    pub fn render_pdf_page_rgba(
        &self,
        book_id: i64,
        page: u32,
        width_px: u32,
        theme_id: i32,
        contrast_id: i32,
        thicken: bool,
        whiten: bool,
        auto_crop: bool,
    ) -> Result<(u32, u32, Vec<u8>, Value)> {
        let store = Store::open(&self.sh.paths.db)?;
        let book = store.book(book_id)?.ok_or_else(|| anyhow!("livro {book_id} não encontrado"))?;
        self.sh.ensure_open(book_id, &book.uri)?;

        // Garante texto extraído da página atual se ainda pendente.
        if store.page_state(book_id, page).ok() == Some(PageState::Pending) {
            let lex = self.open_lexicon();
            let _ = worker::prepare_page(&self.sh, &store, lex.as_ref(), book_id, page);
        }

        let [x0, y0, x1, y1, pw, ph] = self.page_bounds(book_id, page, auto_crop)?;
        let region = Rect::new(x0, y0, x1, y1);
        let scale = (width_px as f32 / region.w().max(1.0)).clamp(0.25, 6.0);

        let key = shared::GrayCache::key(book_id, page, &region, scale);
        let gray = {
            let cached = self.sh.cache.lock().unwrap().get(&key);
            match cached {
                Some(g) => g,
                None => {
                    let g = Arc::new(self.sh.pdf.render_region(book_id as u64, page, region, scale)?);
                    self.sh.cache.lock().unwrap().put(key, g.clone());
                    g
                }
            }
        };

        let mut px = gray.px.clone();
        let fx = Fx {
            contrast: match contrast_id {
                1 => Contrast::Strong,
                2 => Contrast::Max,
                _ => Contrast::Normal,
            },
            thicken,
            whiten,
            theme: parse_theme(theme_id),
        };
        image_fx::apply(&mut px, gray.w as usize, gray.h as usize, &fx);
        let mut rgba = Vec::new();
        image_fx::to_rgba(&px, fx.theme, &mut rgba);

        let segs = store.page_segments(book_id, page)?;
        let state = store.page_state(book_id, page).unwrap_or(PageState::Pending);
        let saved = store.vocab_forms().unwrap_or_default();

        let segs_json: Vec<Value> = segs
            .iter()
            .map(|s| {
                let spans: Vec<Value> = s
                    .spans
                    .iter()
                    .map(|sp| {
                        json!([
                            sp.start,
                            sp.end,
                            sp.bbox.x0,
                            sp.bbox.y0,
                            sp.bbox.x1,
                            sp.bbox.y1
                        ])
                    })
                    .collect();
                json!({
                    "id": s.id,
                    "para": s.para,
                    "kind": s.kind.as_str(),
                    "textEn": s.text_en,
                    "textPt": s.text_pt,
                    "bbox": [s.bbox.x0, s.bbox.y0, s.bbox.x1, s.bbox.y1],
                    "spans": spans
                })
            })
            .collect();

        let meta = json!({
            "w": gray.w,
            "h": gray.h,
            "pageW": pw,
            "pageH": ph,
            "crop": [x0, y0, x1, y1],
            "scale": scale,
            "needsOcr": state == PageState::NeedsOcr,
            "textState": match state { PageState::Done => "done", PageState::NeedsOcr => "ocr", PageState::Pending => "pending" },
            "savedWords": saved,
            "segments": segs_json
        });

        Ok((gray.w, gray.h, rgba, meta))
    }

    pub fn render_pdf_crop_png(
        &self,
        book_id: i64,
        page: u32,
        region: Rect,
        width_px: u32,
        theme_id: i32,
    ) -> Result<Vec<u8>> {
        let store = Store::open(&self.sh.paths.db)?;
        let book = store.book(book_id)?.ok_or_else(|| anyhow!("livro {book_id} não encontrado"))?;
        self.sh.ensure_open(book_id, &book.uri)?;
        let scale = (width_px as f32 / region.w().max(1.0)).clamp(0.5, 4.0);
        let gray = self.sh.pdf.render_region(book_id as u64, page, region, scale)?;
        let mut rgba = Vec::new();
        image_fx::to_rgba(&gray.px, parse_theme(theme_id), &mut rgba);
        worker::encode_png(&RgbaImage {
            w: gray.w,
            h: gray.h,
            px: rgba,
        })
    }

    pub fn get_editorial_page(&self, book_id: i64, page: u32) -> Result<Value> {
        let store = Store::open(&self.sh.paths.db)?;
        let book = store.book(book_id)?.ok_or_else(|| anyhow!("livro {book_id} não encontrado"))?;
        self.sh.ensure_open(book_id, &book.uri)?;
        if store.page_state(book_id, page).ok() == Some(PageState::Pending) {
            let lex = self.open_lexicon();
            let _ = worker::prepare_page(&self.sh, &store, lex.as_ref(), book_id, page);
        }
        let segs = store.page_segments(book_id, page)?;
        let state = store.page_state(book_id, page).unwrap_or(PageState::Pending);
        let saved = store.vocab_forms().unwrap_or_default();

        // Agrupa segmentos por parágrafo mantendo ordem de leitura.
        let mut paras: Vec<Value> = Vec::new();
        let mut cur_para: Option<u32> = None;
        let mut cur_segs: Vec<Value> = Vec::new();
        for s in &segs {
            if cur_para != Some(s.para) && !cur_segs.is_empty() {
                paras.push(json!({ "para": cur_para.unwrap_or(0), "segments": std::mem::take(&mut cur_segs) }));
            }
            cur_para = Some(s.para);
            cur_segs.push(json!({
                "id": s.id,
                "kind": s.kind.as_str(),
                "textEn": s.text_en,
                "textPt": s.text_pt,
                "bbox": [s.bbox.x0, s.bbox.y0, s.bbox.x1, s.bbox.y1]
            }));
        }
        if !cur_segs.is_empty() {
            paras.push(json!({ "para": cur_para.unwrap_or(0), "segments": cur_segs }));
        }

        Ok(json!({
            "page": page,
            "pageCount": book.page_count,
            "needsOcr": state == PageState::NeedsOcr,
            "textState": match state { PageState::Done => "done", PageState::NeedsOcr => "ocr", PageState::Pending => "pending" },
            "savedWords": saved,
            "paragraphs": paras
        }))
    }

    pub fn lookup_word(
        &self,
        book_id: i64,
        page: u32,
        segment_id: i64,
        word: &str,
        phrase: Option<&str>,
    ) -> Result<Value> {
        let store = Store::open(&self.sh.paths.db)?;
        let lex = self.open_lexicon();
        let seg = if segment_id > 0 {
            store.segment(segment_id)?
        } else {
            None
        };
        if let Some(ref s) = seg {
            if s.text_pt.is_none() {
                self.translate_urgent(&[s.id]);
            }
        }
        let phrase_words: Vec<String> = phrase
            .filter(|p| !p.trim().is_empty())
            .map(|p| p.split_whitespace().map(|w| w.to_string()).collect())
            .unwrap_or_default();
        let phrase_refs: Vec<&str> = phrase_words.iter().map(|s| s.as_str()).collect();
        let phrase_arg = if phrase_refs.len() >= 2 {
            Some(phrase_refs.as_slice())
        } else {
            None
        };

        let card = cards::word_card(lex.as_ref(), &store, book_id, word, phrase_arg, seg.as_ref());
        let saved_id = store.vocab_id(&card.lemma).ok().flatten();
        let context_en = seg.as_ref().map(|s| s.text_en.clone()).unwrap_or_default();
        let pending_seg_id = seg.as_ref().and_then(|s| s.text_pt.is_none().then_some(s.id)).unwrap_or(0);

        Ok(json!({
            "word": card.word,
            "lemma": card.lemma,
            "pos": card.pos,
            "posLine": card.pos_line,
            "translations": card.translations,
            "definition": card.definition,
            "definitionLabel": card.definition_label,
            "contextEn": context_en,
            "contextPt": card.footer_pt,
            "pendingSegmentId": pending_seg_id,
            "page": page,
            "bookId": book_id,
            "savedId": saved_id,
            "examples": card.examples.iter().map(|(e, p)| json!({"en": e, "pt": p})).collect::<Vec<_>>(),
            "occurrences": card.occurrences.iter().map(|(e, p)| json!({"en": e, "pt": p})).collect::<Vec<_>>()
        }))
    }

    pub fn translate_urgent(&self, segment_ids: &[i64]) {
        if segment_ids.is_empty() {
            return;
        }
        let mut q = self.sh.urgent.lock().unwrap();
        for &id in segment_ids {
            if id > 0 && !q.contains(&id) {
                q.push(id);
            }
        }
        drop(q);
        self.sh.notify();
    }

    pub fn request_ocr(&self, book_id: i64, page: u32) {
        *self.sh.ocr_now.lock().unwrap() = Some((book_id, page));
        self.sh.notify();
    }

    pub fn save_vocab(&self, payload: &str) -> Result<i64> {
        let v: Value = serde_json::from_str(payload)?;
        let store = Store::open(&self.sh.paths.db)?;
        let nv = NewVocab {
            term: v["term"].as_str().unwrap_or(""),
            surface: v["surface"].as_str().unwrap_or(""),
            pos: v["pos"].as_str().unwrap_or(""),
            translations: v["translations"].as_str().unwrap_or(""),
            definition: v["definition"].as_str().unwrap_or(""),
            context_en: v["contextEn"].as_str().unwrap_or(""),
            context_pt: v["contextPt"].as_str().unwrap_or(""),
            book_id: v["bookId"].as_i64().filter(|&id| id > 0),
            book_title: v["bookTitle"].as_str().unwrap_or(""),
            page_no: v["page"].as_u64().unwrap_or(0) as u32,
        };
        let (id, _) = store.add_vocab(&nv, now_secs())?;
        Ok(id)
    }

    pub fn delete_vocab(&self, id: i64) -> Result<()> {
        let store = Store::open(&self.sh.paths.db)?;
        store.delete_vocab(id)
    }

    pub fn list_vocab(&self, mode: &str, query: &str) -> Result<Value> {
        let store = Store::open(&self.sh.paths.db)?;
        let now = now_secs();
        let q = query.trim().to_lowercase();
        let due_list = store.vocab_due(now, None)?;
        let all_list = store.vocab_all()?;
        let items = if mode == "due" { &due_list } else { &all_list };
        let filtered: Vec<Value> = items
            .iter()
            .filter(|v| {
                q.is_empty()
                    || v.term.to_lowercase().contains(&q)
                    || v.translations.to_lowercase().contains(&q)
                    || v.book_title.to_lowercase().contains(&q)
            })
            .map(|v| vocab_json(v, now))
            .collect();
        Ok(json!({
            "dueCount": due_list.len(),
            "totalCount": all_list.len(),
            "items": filtered
        }))
    }

    pub fn review_vocab(&self, id: i64, rating: i32) -> Result<Value> {
        let store = Store::open(&self.sh.paths.db)?;
        let r = Rating::from_i32(rating).ok_or_else(|| anyhow!("nota inválida: {rating}"))?;
        let now = now_secs();
        let updated = store.review_vocab(id, r, now)?;
        Ok(match updated {
            Some(v) => vocab_json(&v, now),
            None => Value::Null,
        })
    }

    fn open_lexicon(&self) -> Option<lexicon::Lexicon> {
        if self.sh.assets_ready.load(Ordering::SeqCst) {
            lexicon::Lexicon::open(&self.sh.paths.lexicon).ok()
        } else {
            None
        }
    }

    fn book_json(&self, store: &Store, b: &store::Book) -> Result<Value> {
        let prog = store.progress(b.id)?;
        let has_cover = store.encoded_cover(b.id)?.is_some();
        let read_pct = if b.page_count == 0 {
            0
        } else {
            (((b.last_page + 1).min(b.page_count) as f32 / b.page_count as f32) * 100.0).round() as i32
        };
        let trans_pct = (prog.fraction() * 100.0).round() as i32;
        Ok(json!({
            "id": b.id,
            "title": b.title,
            "author": b.author,
            "uri": b.uri,
            "pageCount": b.page_count,
            "lastPage": b.last_page,
            "viewMode": b.view_mode,
            "status": b.status,
            "coverKind": b.cover_kind,
            "hasCover": has_cover,
            "readPct": read_pct,
            "translatePct": trans_pct,
            "openedAt": b.opened_at
        }))
    }
}

fn parse_theme(id: i32) -> Theme {
    match id {
        0 => Theme::Paper,
        1 => Theme::Sepia,
        2 => Theme::Inverted,
        _ => Theme::Night,
    }
}

fn vocab_json(v: &store::Vocab, now: i64) -> Value {
    let prev = srs::preview(&v.card, now);
    let intervals: Vec<String> = prev.iter().map(|&s| srs::fmt_interval(s)).collect();
    let due_label = if v.card.due <= now {
        "Agora".into()
    } else {
        format!("em {}", srs::fmt_interval(v.card.due - now))
    };
    json!({
        "id": v.id,
        "term": v.term,
        "surface": v.surface,
        "pos": v.pos,
        "translations": v.translations,
        "definition": v.definition,
        "contextEn": v.context_en,
        "contextPt": v.context_pt,
        "bookId": v.book_id,
        "bookTitle": v.book_title,
        "page": v.page_no,
        "dueLabel": due_label,
        "intervals": intervals
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vocab(due: i64) -> store::Vocab {
        store::Vocab {
            id: 7,
            term: "truth".into(),
            surface: "truth".into(),
            pos: "substantivo".into(),
            translations: "verdade".into(),
            definition: "fato".into(),
            context_en: "It is a truth.".into(),
            context_pt: "É uma verdade.".into(),
            book_id: Some(3),
            book_title: "Livro".into(),
            page_no: 2,
            added_at: 0,
            card: srs::Card {
                stability: 1.0,
                difficulty: 5.0,
                reps: 1,
                lapses: 0,
                last_review: 0,
                due,
            },
        }
    }

    #[test]
    fn vocab_json_labels_due_now_and_future() {
        let now = 1_000_000;
        let v = vocab_json(&vocab(now - 60), now);
        assert_eq!(v["dueLabel"], "Agora");
        assert_eq!(v["intervals"].as_array().unwrap().len(), 4);
        let future = now + 3 * 86_400;
        let v = vocab_json(&vocab(future), now);
        assert_eq!(v["dueLabel"], "em 3 dias");
        assert_eq!(v["id"], 7);
        assert_eq!(v["bookId"], 3);
        assert_eq!(v["page"], 2);
    }

    #[test]
    fn parse_theme_maps_ids() {
        assert_eq!(parse_theme(0), Theme::Paper);
        assert_eq!(parse_theme(1), Theme::Sepia);
        assert_eq!(parse_theme(2), Theme::Inverted);
        assert_eq!(parse_theme(3), Theme::Night);
        assert_eq!(parse_theme(-1), Theme::Night);
    }

    #[test]
    fn now_secs_is_a_plausible_epoch() {
        // Depois de 2024 e antes de 2100.
        let t = now_secs();
        assert!(t > 1_700_000_000, "{t}");
        assert!(t < 4_102_444_800, "{t}");
    }
}
