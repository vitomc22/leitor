//! Modo benchmark (`am start ... --es bench 1`): mede render, extração,
//! tradução, RAM e quadros da UI; grava bench.json na pasta externa do app.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use core_text::LayoutOpts;
use serde_json::{json, Value};
use translate::Translator;

use crate::shared::Shared;

#[cfg(target_os = "android")]
thread_local! {
    static FRAMES: RefCell<Option<Rc<RefCell<crate::android::platform::FrameStats>>>> = const { RefCell::new(None) };
}

#[cfg(target_os = "android")]
pub fn set_frame_stats(f: Rc<RefCell<crate::android::platform::FrameStats>>) {
    FRAMES.with(|x| *x.borrow_mut() = Some(f));
}

fn frames() -> Value {
    #[cfg(target_os = "android")]
    {
        FRAMES.with(|f| match &*f.borrow() {
            Some(s) => {
                let s = s.borrow();
                json!({"frames": s.frames, "avg_ms": if s.frames > 0 { s.total_ms / s.frames as f64 } else { 0.0 }, "max_ms": s.max_ms, "mpix": s.pixels as f64 / 1e6})
            }
            None => Value::Null,
        })
    }
    #[cfg(not(target_os = "android"))]
    Value::Null
}

fn reset_frames() {
    #[cfg(target_os = "android")]
    FRAMES.with(|f| {
        if let Some(s) = &*f.borrow() {
            *s.borrow_mut() = Default::default();
        }
    });
}

pub fn mem_kb(field: &str) -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines()
                .find(|l| l.starts_with(field))
                .and_then(|l| l.split_whitespace().nth(1))
                .and_then(|v| v.parse().ok())
        })
        .unwrap_or(0)
}

/// Executa uma closure na thread da UI e espera o resultado.
fn on_ui<R: Send + 'static>(f: impl FnOnce() -> R + Send + 'static) -> R {
    let slot = Arc::new(Mutex::new(None));
    let s2 = slot.clone();
    slint::invoke_from_event_loop(move || {
        *s2.lock().unwrap() = Some(f());
    })
    .unwrap();
    loop {
        if let Some(r) = slot.lock().unwrap().take() {
            return r;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

pub fn spawn(sh: Arc<Shared>, arg: String) {
    std::thread::spawn(move || {
        let r = run(&sh, &arg);
        let out = match r {
            Ok(v) => v,
            Err(e) => json!({"error": format!("{e:#}")}),
        };
        let dir = sh.paths.external.clone().unwrap_or(sh.paths.data.clone());
        let p = dir.join("bench.json");
        let _ = std::fs::write(&p, serde_json::to_string_pretty(&out).unwrap());
        log::info!("BENCH_DONE {}", p.display());
    });
}

fn run(sh: &Arc<Shared>, _arg: &str) -> anyhow::Result<Value> {
    let dir = sh.paths.external.clone().unwrap_or(sh.paths.data.clone());
    let mut out = serde_json::Map::new();
    out.insert("rss_start_kb".into(), json!(mem_kb("VmRSS:")));

    // Render e extração (big_800.pdf: páginas A4 de prosa).
    let f = std::fs::File::open(dir.join("big_800.pdf"))?;
    let doc = 900_001u64;
    let t = Instant::now();
    let info = sh.pdf.open(doc, f)?;
    out.insert("open_800_pages_ms".into(), json!(t.elapsed().as_secs_f64() * 1000.0));
    for w in [800u32, 1280] {
        let mut ms = Vec::new();
        for p in 0..8 {
            let t = Instant::now();
            sh.pdf.render(doc, 100 + p, w)?;
            ms.push(t.elapsed().as_secs_f64() * 1000.0);
        }
        out.insert(format!("render_a4_{w}px_ms"), json!(ms.iter().sum::<f64>() / ms.len() as f64));
    }
    let (mut ex, mut an) = (0.0, 0.0);
    let n = 20;
    for p in 0..n {
        let t = Instant::now();
        let pt = sh.pdf.extract(doc, 200 + p)?;
        ex += t.elapsed().as_secs_f64() * 1000.0;
        let t = Instant::now();
        let _ = core_pdf::analyze::analyze(&pt, &LayoutOpts::default());
        an += t.elapsed().as_secs_f64() * 1000.0;
    }
    out.insert("extract_ms_per_page".into(), json!(ex / n as f64));
    out.insert("analyze_ms_per_page".into(), json!(an / n as f64));
    out.insert("pages".into(), json!(info.page_count));
    sh.pdf.close(doc);
    out.insert("rss_after_pdf_kb".into(), json!(mem_kb("VmRSS:")));

    // Tradução.
    while !sh.assets_ready.load(Ordering::SeqCst) {
        std::thread::sleep(Duration::from_millis(200));
    }
    let text = std::fs::read_to_string(dir.join("prose_en.txt"))?;
    let paras: Vec<String> = text.lines().filter(|l| !l.trim().is_empty()).take(40).map(String::from).collect();
    let words: usize = paras.iter().map(|p| p.split_whitespace().count()).sum();
    let mut tr = serde_json::Map::new();
    out.insert("hwm_before_translation_kb".into(), json!(mem_kb("VmHWM:")));
    for threads in [1usize, 2] {
        let t = Instant::now();
        let b = translate::bergamot::Bergamot::load(&sh.paths.model, threads)?;
        let load = t.elapsed().as_secs_f64() * 1000.0;
        let t = Instant::now();
        let r = b.translate(&paras)?;
        let s = t.elapsed().as_secs_f64();
        tr.insert(
            format!("threads_{threads}"),
            json!({"load_ms": load, "words": words, "secs": s, "words_per_s": words as f64 / s, "rss_kb": mem_kb("VmRSS:"), "hwm_kb": mem_kb("VmHWM:"), "sample_pt": r.first()}),
        );
        drop(b);
    }
    out.insert("translation".into(), Value::Object(tr));
    out.insert("hwm_after_translation_kb".into(), json!(mem_kb("VmHWM:")));

    // Leitura (sem tradutor carregado): RSS atual é o que vale.
    // UI: abre o livro e vira páginas medindo quadros e tempo de render.
    let path = dir.join("big_800.pdf");
    let uri = format!("file://{}", path.display());
    let f = std::fs::File::open(&path)?;
    let (tx, rx) = std::sync::mpsc::channel();
    {
        let sh2 = sh.clone();
        let uri = uri.clone();
        std::thread::spawn(move || {
            use std::os::fd::IntoRawFd;
            let _ = tx.send(());
            crate::events::post(crate::events::SysMsg::BookPicked {
                fd: f.into_raw_fd(),
                uri,
                name: "big_800.pdf".into(),
            });
            let _ = sh2;
        });
    }
    let _ = rx.recv();
    std::thread::sleep(Duration::from_secs(4));
    on_ui(reset_frames);
    let mut turn_ms = Vec::new();
    for _ in 0..12 {
        let t = Instant::now();
        on_ui(|| {
            crate::controller::bench_turn();
        });
        // Espera o render chegar.
        let mut waited = 0;
        loop {
            std::thread::sleep(Duration::from_millis(10));
            waited += 10;
            if on_ui(crate::controller::bench_rendered) || waited > 3000 {
                break;
            }
        }
        turn_ms.push(t.elapsed().as_secs_f64() * 1000.0);
        std::thread::sleep(Duration::from_millis(300));
    }
    out.insert("page_turn_ms".into(), json!(turn_ms));
    out.insert("page_turn_avg_ms".into(), json!(turn_ms.iter().sum::<f64>() / turn_ms.len() as f64));
    out.insert("ui_frames".into(), on_ui(frames));
    out.insert("hwm_final_kb".into(), json!(mem_kb("VmHWM:")));
    out.insert("rss_final_kb".into(), json!(mem_kb("VmRSS:")));
    Ok(Value::Object(out))
}
