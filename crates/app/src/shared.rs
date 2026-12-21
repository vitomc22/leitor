//! Estado compartilhado entre a camada JNI (Kotlin) e os workers Rust.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicI64, AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use anyhow::Result;
use core_pdf::{GrayImage, PdfEngine};
use core_text::Rect;

pub trait HostCallbacks: Send + Sync {
    fn open_uri(&self, uri: &str) -> Result<std::fs::File>;
    fn on_event(&self, json: &str);
    fn on_service(&self, title: &str, pct: i32, state: i32);
}

#[derive(Clone, Debug)]
pub struct Paths {
    pub data: PathBuf,
    pub db: PathBuf,
    pub lexicon: PathBuf,
    pub model: PathBuf,
    pub ocr: PathBuf,
    pub external: Option<PathBuf>,
    pub pdfium: Option<PathBuf>,
}

impl Paths {
    pub fn new(data: PathBuf, external: Option<PathBuf>, pdfium: Option<PathBuf>) -> Paths {
        Paths {
            db: data.join("leitor.db"),
            lexicon: data.join("lexicon.sqlite"),
            model: data.join("model"),
            ocr: data.join("ocr"),
            data,
            external,
            pdfium,
        }
    }
}

pub struct GrayCache {
    items: Vec<((i64, u32, [i32; 5]), Arc<GrayImage>)>,
    bytes: usize,
    budget: usize,
}

impl GrayCache {
    pub fn new(budget: usize) -> Self {
        Self {
            items: Vec::new(),
            bytes: 0,
            budget,
        }
    }

    pub fn key(book: i64, page: u32, r: &Rect, scale: f32) -> (i64, u32, [i32; 5]) {
        (
            book,
            page,
            [
                r.x0 as i32,
                r.y0 as i32,
                r.x1 as i32,
                r.y1 as i32,
                (scale * 1000.0) as i32,
            ],
        )
    }

    pub fn get(&mut self, k: &(i64, u32, [i32; 5])) -> Option<Arc<GrayImage>> {
        let i = self.items.iter().position(|(kk, _)| kk == k)?;
        let it = self.items.remove(i);
        let v = it.1.clone();
        self.items.push(it);
        Some(v)
    }

    pub fn put(&mut self, k: (i64, u32, [i32; 5]), v: Arc<GrayImage>) {
        self.bytes += v.bytes();
        self.items.push((k, v));
        while self.bytes > self.budget && self.items.len() > 1 {
            let (_, old) = self.items.remove(0);
            self.bytes -= old.bytes();
        }
    }

    pub fn evict_book(&mut self, book: i64) {
        self.items.retain(|((b, _, _), img)| {
            if *b == book {
                self.bytes = self.bytes.saturating_sub(img.bytes());
                false
            } else {
                true
            }
        });
    }
}

pub struct Shared {
    pub paths: Paths,
    pub pdf: PdfEngine,
    pub host: Arc<dyn HostCallbacks>,
    pub cache: Mutex<GrayCache>,
    pub current_book: AtomicI64,
    pub current_page: AtomicU32,
    pub battery_level: AtomicI32,
    pub charging: AtomicBool,
    pub battery_guard: AtomicBool,
    pub assets_ready: AtomicBool,
    pub stop: AtomicBool,
    pub urgent: Mutex<Vec<i64>>,
    pub ocr_now: Mutex<Option<(i64, u32)>>,
    open_docs: Mutex<HashSet<i64>>,
    wake: (Mutex<u64>, Condvar),
    pub translate_threads: usize,
    pub low_ram: bool,
}

impl Shared {
    pub fn new(
        paths: Paths,
        pdf: PdfEngine,
        host: Arc<dyn HostCallbacks>,
        cache_budget: usize,
        translate_threads: usize,
        low_ram: bool,
    ) -> Arc<Shared> {
        Arc::new(Shared {
            paths,
            pdf,
            host,
            cache: Mutex::new(GrayCache::new(cache_budget)),
            current_book: AtomicI64::new(0),
            current_page: AtomicU32::new(0),
            battery_level: AtomicI32::new(100),
            charging: AtomicBool::new(true),
            battery_guard: AtomicBool::new(true),
            assets_ready: AtomicBool::new(false),
            stop: AtomicBool::new(false),
            urgent: Mutex::new(Vec::new()),
            ocr_now: Mutex::new(None),
            open_docs: Mutex::new(HashSet::new()),
            wake: (Mutex::new(0), Condvar::new()),
            translate_threads,
            low_ram,
        })
    }

    pub fn set_battery(&self, level: i32, charging: bool) {
        self.battery_level.store(level, Ordering::SeqCst);
        self.charging.store(charging, Ordering::SeqCst);
        self.notify();
    }

    /// Política padrão: traduz se carregando OU bateria > 30% (ou se guarda desligada).
    pub fn may_translate(&self) -> bool {
        !self.battery_guard.load(Ordering::SeqCst)
            || self.charging.load(Ordering::SeqCst)
            || self.battery_level.load(Ordering::SeqCst) > 30
    }

    pub fn emit(&self, v: serde_json::Value) {
        self.host.on_event(&v.to_string());
    }

    pub fn notify(&self) {
        let (m, c) = &self.wake;
        *m.lock().unwrap() += 1;
        c.notify_all();
    }

    pub fn wait(&self, gen_seen: &mut u64, timeout: Duration) {
        let (m, c) = &self.wake;
        let g = m.lock().unwrap();
        if *g != *gen_seen {
            *gen_seen = *g;
            return;
        }
        let (g, _) = c.wait_timeout(g, timeout).unwrap();
        *gen_seen = *g;
    }

    pub fn ensure_open(&self, book: i64, uri: &str) -> Result<()> {
        let mut set = self.open_docs.lock().unwrap();
        if set.contains(&book) {
            return Ok(());
        }
        let f = if let Some(p) = uri.strip_prefix("file://") {
            std::fs::File::open(p)?
        } else {
            self.host.open_uri(uri)?
        };
        self.pdf.open(book as u64, f)?;
        set.insert(book);
        Ok(())
    }

    pub fn mark_open(&self, book: i64) {
        self.open_docs.lock().unwrap().insert(book);
    }

    pub fn forget(&self, book: i64) {
        if self.open_docs.lock().unwrap().remove(&book) {
            self.pdf.close(book as u64);
        }
        self.cache.lock().unwrap().evict_book(book);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_pdf::GrayImage;
    use core_text::Rect;

    fn img(bytes: usize) -> Arc<GrayImage> {
        Arc::new(GrayImage {
            w: bytes as u32,
            h: 1,
            px: vec![7u8; bytes],
        })
    }

    fn key(page: u32) -> (i64, u32, [i32; 5]) {
        GrayCache::key(1, page, &Rect::new(0.0, 0.0, 10.0, 10.0), 1.5)
    }

    #[test]
    fn cache_key_rounds_geometry() {
        let a = GrayCache::key(1, 2, &Rect::new(0.4, 9.6, 10.4, 20.2), 1.234);
        let b = GrayCache::key(1, 2, &Rect::new(0.0, 9.0, 10.0, 20.0), 1.2344);
        assert_eq!(a, b);
        assert_ne!(a, GrayCache::key(1, 3, &Rect::new(0.0, 9.0, 10.0, 20.0), 1.2344));
    }

    #[test]
    fn cache_hit_moves_entry_to_the_front() {
        let mut c = GrayCache::new(25);
        let (k0, k1) = (key(0), key(1));
        c.put(k0, img(10));
        c.put(k1, img(10));
        assert!(c.get(&k0).is_some());
        // k0 foi usado por último: com orçamento apertado ele sobrevive e k1 sai.
        c.put(key(2), img(10));
        assert!(c.get(&k0).is_some());
        assert!(c.get(&k1).is_none());
    }

    #[test]
    fn cache_evicts_oldest_entries_over_budget() {
        let mut c = GrayCache::new(25);
        c.put(key(0), img(10));
        c.put(key(1), img(10));
        c.put(key(2), img(10)); // 30 bytes > 25: o mais antigo (p0) sai
        assert!(c.get(&key(0)).is_none());
        assert!(c.get(&key(1)).is_some());
        assert!(c.get(&key(2)).is_some());
        // O último item nunca é descartado, mesmo sozinho acima do orçamento.
        let mut c = GrayCache::new(1);
        c.put(key(0), img(50));
        assert!(c.get(&key(0)).is_some());
    }

    #[test]
    fn evict_book_keeps_other_books_and_accounts_bytes() {
        let mut c = GrayCache::new(1 << 20);
        c.put(GrayCache::key(1, 0, &Rect::default(), 1.0), img(10));
        c.put(GrayCache::key(1, 1, &Rect::default(), 1.0), img(10));
        c.put(GrayCache::key(2, 0, &Rect::default(), 1.0), img(10));
        c.evict_book(1);
        assert!(c.get(&GrayCache::key(1, 0, &Rect::default(), 1.0)).is_none());
        assert!(c.get(&GrayCache::key(1, 1, &Rect::default(), 1.0)).is_none());
        assert!(c.get(&GrayCache::key(2, 0, &Rect::default(), 1.0)).is_some());
        assert_eq!(c.bytes, 10);
    }
}
