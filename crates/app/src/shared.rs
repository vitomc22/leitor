//! Estado compartilhado entre a UI e os workers.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicI64, AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::Duration;

use anyhow::Result;
use core_pdf::PdfEngine;

pub static SHARED: OnceLock<Arc<Shared>> = OnceLock::new();
static INIT_BATTERY: Mutex<Option<(i32, bool)>> = Mutex::new(None);

pub fn set_initial_battery(level: i32, charging: bool) {
    *INIT_BATTERY.lock().unwrap() = Some((level, charging));
}

#[derive(Clone, Debug)]
pub struct Paths {
    pub data: PathBuf,
    pub db: PathBuf,
    pub lexicon: PathBuf,
    pub model: PathBuf,
    pub ocr: PathBuf,
    /// Pasta acessível por adb (bench, PDFs de teste).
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

pub struct Shared {
    pub paths: Paths,
    pub pdf: PdfEngine,
    pub current_book: AtomicI64,
    pub current_page: AtomicU32,
    pub battery_level: AtomicI32,
    pub charging: AtomicBool,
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
    pub fn new(paths: Paths, pdf: PdfEngine, translate_threads: usize, low_ram: bool) -> Arc<Shared> {
        let (lvl, ch) = INIT_BATTERY.lock().unwrap().unwrap_or((100, true));
        let s = Arc::new(Shared {
            paths,
            pdf,
            current_book: AtomicI64::new(0),
            current_page: AtomicU32::new(0),
            battery_level: AtomicI32::new(lvl),
            charging: AtomicBool::new(ch),
            assets_ready: AtomicBool::new(false),
            stop: AtomicBool::new(false),
            urgent: Mutex::new(Vec::new()),
            ocr_now: Mutex::new(None),
            open_docs: Mutex::new(HashSet::new()),
            wake: (Mutex::new(0), Condvar::new()),
            translate_threads,
            low_ram,
        });
        let _ = SHARED.set(s.clone());
        s
    }

    pub fn set_battery(&self, level: i32, charging: bool) {
        self.battery_level.store(level, Ordering::SeqCst);
        self.charging.store(charging, Ordering::SeqCst);
        self.notify();
    }

    /// Política: traduz se carregando OU bateria > 30%.
    pub fn may_translate(&self) -> bool {
        self.charging.load(Ordering::SeqCst) || self.battery_level.load(Ordering::SeqCst) > 30
    }

    pub fn notify(&self) {
        let (m, c) = &self.wake;
        *m.lock().unwrap() += 1;
        c.notify_all();
    }

    /// Espera um `notify` (ou o timeout).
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

    /// Garante que o PDF do livro está aberto no pdfium.
    pub fn ensure_open(&self, book: i64, uri: &str) -> Result<()> {
        let mut set = self.open_docs.lock().unwrap();
        if set.contains(&book) {
            return Ok(());
        }
        let f = crate::host::open_uri(uri)?;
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
    }
}
