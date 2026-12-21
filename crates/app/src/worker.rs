//! Threads de fundo: preparação (extração, capa, recorte, OCR) e tradução Bergamot.

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::Result;
use core_pdf::analyze::analyze;
use core_pdf::{has_visual_cover, RgbaImage};
use core_text::{LayoutOpts, Rect};
use serde_json::json;
use store::Store;
use translate::queue::{step, translate_now, Step};
use translate::Translator;

use crate::shared::Shared;

pub const COVER_W: u32 = 420;

pub fn encode_png(img: &RgbaImage) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, img.w, img.h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut w = enc.write_header()?;
        w.write_image_data(&img.px)?;
    }
    Ok(out)
}

fn lexicon(sh: &Shared) -> Option<lexicon::Lexicon> {
    if sh.assets_ready.load(Ordering::SeqCst) {
        lexicon::Lexicon::open(&sh.paths.lexicon).ok()
    } else {
        None
    }
}

pub fn spawn_prep(sh: Arc<Shared>) {
    std::thread::Builder::new()
        .name("prep".into())
        .spawn(move || {
            // Um erro transitório (ex.: disputa de lock no SQLite) não pode matar
            // a thread para sempre e deixar o livro preso em "preparando".
            while !sh.stop.load(Ordering::SeqCst) {
                if let Err(e) = prep_loop(&sh) {
                    log::error!("prep: {e:#}");
                    std::thread::sleep(Duration::from_millis(500));
                } else {
                    break;
                }
            }
        })
        .unwrap();
}

/// Extrai e analisa uma página; grava no banco.
pub fn prepare_page(sh: &Shared, store: &Store, lex: Option<&lexicon::Lexicon>, book: i64, page: u32) -> Result<()> {
    let t = Instant::now();
    let pt = sh.pdf.extract(book as u64, page)?;
    let is_word = |w: &str| lex.map(|l| l.is_word(w)).unwrap_or(false);
    let opts = if lex.is_some() {
        LayoutOpts { is_word: Some(&is_word) }
    } else {
        LayoutOpts::default()
    };
    let a = analyze(&pt, &opts);
    store.save_page(book, page, &a.segments, !a.valid_text, a.has_figures)?;
    log::debug!("página {page} de {book}: {} segmentos em {:?}", a.segments.len(), t.elapsed());
    Ok(())
}

/// Inspeciona a página 0 em cores: se for uma capa visual real, salva PNG ('pdf');
/// senão marca como 'missing' para a camada Kotlin buscar online ou gerar capa editorial.
pub fn inspect_cover(sh: &Shared, store: &Store, book: i64) -> Result<String> {
    if let Some(b) = store.book(book)? {
        if store.encoded_cover(book)?.is_some() && b.cover_kind != "none" && b.cover_kind != "missing" {
            return Ok(b.cover_kind);
        }
        if b.cover_kind == "missing" {
            return Ok("missing".into());
        }
    }
    let pt = sh.pdf.extract(book as u64, 0)?;
    let rgba = sh.pdf.render_color(book as u64, 0, COVER_W)?;
    if has_visual_cover(&pt, &rgba) {
        let png = encode_png(&rgba)?;
        store.set_cover_with_kind(book, &png, "pdf")?;
        sh.emit(json!({ "type": "cover_ready", "bookId": book, "kind": "pdf" }));
        Ok("pdf".into())
    } else {
        store.set_cover_kind(book, "missing")?;
        sh.emit(json!({ "type": "cover_needed", "bookId": book }));
        Ok("missing".into())
    }
}

/// Recorte automático: mediana das caixas de conteúdo de até 15 páginas.
fn ensure_crop(sh: &Shared, store: &Store, book: i64, pages: u32) -> Result<()> {
    if store.crop(book)?.is_some() {
        return Ok(());
    }
    let n = pages.min(15).max(1);
    let mut boxes = Vec::new();
    for i in 0..n {
        let p = if pages <= 15 { i } else { 1 + i * (pages - 2) / n };
        let (pw, ph) = store.page_size(book, p)?;
        let img = sh.pdf.render(book as u64, p, 300)?;
        if let Some((x0, y0, x1, y1)) = image_fx::content_bbox(&img.px, img.w as usize, img.h as usize, 200) {
            let (w, h) = (img.w as f32, img.h as f32);
            boxes.push([x0 as f32 / w * pw, y0 as f32 / h * ph, x1 as f32 / w * pw, y1 as f32 / h * ph]);
        }
    }
    let r = match image_fx::median_box(&boxes) {
        Some(b) => {
            let m = 6.0;
            Rect::new((b[0] - m).max(0.0), (b[1] - m).max(0.0), b[2] + m, b[3] + m)
        }
        None => {
            let (pw, ph) = store.page_size(book, 0)?;
            Rect::new(0.0, 0.0, pw, ph)
        }
    };
    store.set_crop(book, &r)?;
    Ok(())
}

fn prep_loop(sh: &Arc<Shared>) -> Result<()> {
    let store = Store::open(&sh.paths.db)?;
    let mut gen = 0u64;
    let mut lex: Option<lexicon::Lexicon> = None;
    #[cfg(feature = "ocr")]
    let mut ocr_engine: Option<ocr::Ocr> = None;
    let mut last_progress = Instant::now();
    while !sh.stop.load(Ordering::SeqCst) {
        if lex.is_none() {
            lex = lexicon(sh);
        }
        let cur = sh.current_book.load(Ordering::SeqCst);
        let mut books = store.books()?;
        books.retain(|b| b.status != "ready" && !b.status.starts_with("error"));
        books.sort_by_key(|b| b.id != cur);
        let mut did = false;
        for b in &books {
            if let Err(e) = sh.ensure_open(b.id, &b.uri) {
                log::warn!("livro {}: {e:#}", b.id);
                continue;
            }
            let around = if b.id == cur {
                sh.current_page.load(Ordering::SeqCst)
            } else {
                b.last_page
            };
            if let Some(p) = store.next_pending_page(b.id, around)? {
                if let Err(e) = prepare_page(sh, &store, lex.as_ref(), b.id, p) {
                    log::error!("extração p{p}: {e:#}");
                    store.save_page(b.id, p, &[], true, false)?;
                }
                if p == 0 || (b.id == cur && (p as i64 - around as i64).abs() <= 3) {
                    sh.emit(json!({ "type": "page_ready", "bookId": b.id, "page": p }));
                }
                if p == 0 && b.cover_kind == "none" {
                    let _ = inspect_cover(sh, &store, b.id);
                }
                sh.notify();
                did = true;
                break;
            }
            ensure_crop(sh, &store, b.id, b.page_count)?;
            let asked = sh.ocr_now.lock().unwrap().take();
            let prog = store.progress(b.id)?;
            let ocr_page = match asked {
                Some((bk, p)) if bk == b.id => Some(p),
                _ if sh.charging.load(Ordering::SeqCst) && prog.segs_done == prog.segs_total => store.next_ocr_page(b.id)?,
                _ => None,
            };
            if let Some(p) = ocr_page {
                #[cfg(feature = "ocr")]
                {
                    if ocr_engine.is_none() && sh.assets_ready.load(Ordering::SeqCst) {
                        ocr_engine = ocr::Ocr::load(
                            &sh.paths.ocr.join("text-detection.onnx"),
                            &sh.paths.ocr.join("text-recognition.onnx"),
                        )
                        .map_err(|e| log::error!("OCR: {e:#}"))
                        .ok();
                    }
                    if let Some(o) = &ocr_engine {
                        let t = Instant::now();
                        match ocr_page_now(sh, &store, o, lex.as_ref(), b.id, p) {
                            Ok(n) => log::info!("OCR p{p}: {n} segmentos em {:?}", t.elapsed()),
                            Err(e) => log::error!("OCR p{p}: {e:#}"),
                        }
                        sh.emit(json!({ "type": "page_ready", "bookId": b.id, "page": p }));
                        sh.notify();
                        did = true;
                        break;
                    }
                }
                #[cfg(not(feature = "ocr"))]
                let _ = p;
            }
            if prog.pages_done == prog.pages_total && prog.segs_done == prog.segs_total && prog.ocr_pending == 0 {
                store.set_status(b.id, "ready")?;
                sh.emit(json!({ "type": "progress", "bookId": b.id }));
            }
        }
        if last_progress.elapsed() > Duration::from_millis(1500) {
            sh.emit(json!({ "type": "progress" }));
            last_progress = Instant::now();
        }
        if !did {
            sh.wait(&mut gen, Duration::from_secs(10));
        }
    }
    Ok(())
}

#[cfg(feature = "ocr")]
pub fn ocr_page_now(sh: &Shared, store: &Store, o: &ocr::Ocr, lex: Option<&lexicon::Lexicon>, book: i64, page: u32) -> Result<usize> {
    let (pw, _) = store.page_size(book, page)?;
    let wpx = ((pw / 72.0) * 200.0) as u32;
    let mut img = sh.pdf.render(book as u64, page, wpx)?;
    image_fx::apply(
        &mut img.px,
        img.w as usize,
        img.h as usize,
        &image_fx::Fx {
            whiten: true,
            ..Default::default()
        },
    );
    let chars = o.recognize(&img.px, img.w, img.h, pw / img.w as f32)?;
    let words = core_text::build_words(&chars);
    let is_word = |w: &str| lex.map(|l| l.is_word(w)).unwrap_or(false);
    let opts = if lex.is_some() {
        LayoutOpts { is_word: Some(&is_word) }
    } else {
        LayoutOpts::default()
    };
    let segs = core_text::layout_page(words, &[], &opts);
    store.save_page(book, page, &segs, false, true)?;
    Ok(segs.len())
}

pub fn spawn_translator(sh: Arc<Shared>) {
    std::thread::Builder::new()
        .name("traducao".into())
        .spawn(move || {
            while !sh.stop.load(Ordering::SeqCst) {
                if let Err(e) = translate_loop(&sh) {
                    log::error!("tradução: {e:#}");
                    std::thread::sleep(Duration::from_millis(500));
                } else {
                    break;
                }
            }
        })
        .unwrap();
}

fn translate_loop(sh: &Arc<Shared>) -> Result<()> {
    let store = Store::open(&sh.paths.db)?;
    let mut gen = 0u64;
    let mut engine: Option<Box<dyn Translator>> = None;
    let mut service_state = 0;
    let mut last_service = Instant::now() - Duration::from_secs(10);
    while !sh.stop.load(Ordering::SeqCst) {
        if !sh.assets_ready.load(Ordering::SeqCst) {
            sh.wait(&mut gen, Duration::from_secs(2));
            continue;
        }
        let urgent: Vec<i64> = std::mem::take(&mut *sh.urgent.lock().unwrap());
        let cur = sh.current_book.load(Ordering::SeqCst);
        let book = match store.books_with_untranslated()? {
            v if v.contains(&cur) => Some(cur),
            v => v.first().copied(),
        };
        if !urgent.is_empty() || (book.is_some() && sh.may_translate()) {
            if engine.is_none() {
                let t = Instant::now();
                match translate::bergamot::Bergamot::load(&sh.paths.model, sh.translate_threads) {
                    Ok(b) => {
                        log::info!("modelo carregado em {:?}", t.elapsed());
                        engine = Some(Box::new(b));
                    }
                    Err(e) => {
                        log::error!("modelo: {e:#}");
                        sh.emit(json!({ "type": "toast", "message": format!("Erro ao carregar o tradutor: {e}") }));
                        sh.wait(&mut gen, Duration::from_secs(60));
                        continue;
                    }
                }
            }
        }
        if !urgent.is_empty() {
            let tr = engine.as_deref().unwrap();
            if let Err(e) = translate_now(&store, tr, &urgent) {
                log::error!("urgente: {e:#}");
            }
            if let Some(s) = urgent.first().and_then(|id| store.segment(*id).ok().flatten()) {
                sh.emit(json!({ "type": "translated", "bookId": sh.current_book.load(Ordering::SeqCst), "page": s.page_no }));
            }
            continue;
        }
        let Some(book) = book else {
            if engine.is_some() {
                engine = None;
                log::info!("tradutor descarregado (sem trabalho)");
            }
            if service_state != 0 {
                sh.host.on_service("", 0, 0);
                service_state = 0;
            }
            sh.wait(&mut gen, Duration::from_secs(30));
            continue;
        };
        let title = store.book(book)?.map(|b| b.title).unwrap_or_default();
        if !sh.may_translate() {
            engine = None;
            if service_state != 2 {
                sh.host.on_service(&title, 0, 2);
                service_state = 2;
            }
            sh.wait(&mut gen, Duration::from_secs(30));
            continue;
        }
        let around = if book == cur {
            sh.current_page.load(Ordering::SeqCst)
        } else {
            store.book(book)?.map(|b| b.last_page).unwrap_or(0)
        };
        let Some(tr) = engine.as_deref() else { continue };
        match step(&store, tr, book, around, 150) {
            Ok(Step::Translated { page, .. }) => {
                if book == cur {
                    sh.emit(json!({ "type": "translated", "bookId": book, "page": page }));
                }
            }
            Ok(Step::Idle) => {}
            Err(e) => {
                log::error!("passo de tradução: {e:#}");
                std::thread::sleep(Duration::from_secs(2));
            }
        }
        if last_service.elapsed() > Duration::from_secs(3) {
            let pct = (store.progress(book)?.fraction() * 100.0) as i32;
            sh.host.on_service(&title, pct, 1);
            service_state = 1;
            last_service = Instant::now();
            sh.emit(json!({ "type": "progress", "bookId": book, "pct": pct }));
        }
    }
    Ok(())
}
