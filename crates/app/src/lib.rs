//! Leitor de PDF offline EN→PT. Entrada Android (`android_main`) e desktop (`run_desktop`).

slint::include_modules!();

pub mod bench;
mod cards;
pub mod controller;
pub mod events;
pub mod host;
pub mod render;
pub mod shared;
pub mod worker;

#[cfg(target_os = "android")]
pub mod android;

use std::sync::atomic::Ordering;
use std::sync::Arc;

use shared::{Paths, Shared};

/// Parâmetros derivados do aparelho (docs/device.md): cache = min(64 MB, RAM/24),
/// threads de tradução = max(1, núcleos/2) se RAM < 3 GB.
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
    let budget = (64 * 1024 * 1024).min((ram_kb as usize * 1024) / 24);
    // Medido no RK3562: cada worker do Bergamot (caminho ruy/ARM) custa ~200 MB,
    // então com < 4 GB usamos 1 worker para ficar no orçamento de 300 MB.
    let threads = if ram_kb < 4 * 1024 * 1024 { 1 } else { (cores / 2).max(1) };
    let low_ram = ram_kb < 1_600_000;
    (budget, threads, low_ram)
}

/// Inicia workers e a UI; bloqueia no laço de eventos.
pub fn start(paths: Paths, dpr: f32, assets: impl FnOnce(&Paths) -> anyhow::Result<()> + Send + 'static) -> anyhow::Result<()> {
    std::fs::create_dir_all(&paths.data)?;
    // Cria/migra o banco antes de qualquer outra thread.
    drop(store::Store::open(&paths.db)?);
    let pdf = core_pdf::PdfEngine::start(paths.pdfium.as_deref())?;
    let (budget, threads, low_ram) = device_params();
    log::info!("cache {} MB, {} threads de tradução, low_ram={low_ram}", budget >> 20, threads);
    let sh = Shared::new(paths, pdf, threads, low_ram);
    {
        let sh = sh.clone();
        std::thread::spawn(move || {
            let t = std::time::Instant::now();
            match assets(&sh.paths) {
                Ok(()) => {
                    log::info!("assets prontos em {:?}", t.elapsed());
                    sh.assets_ready.store(true, Ordering::SeqCst);
                    sh.notify();
                    events::to_ui(events::UiMsg::AssetsReady);
                    events::to_ui(events::UiMsg::Progress);
                }
                Err(e) => {
                    log::error!("assets: {e:#}");
                    events::to_ui(events::UiMsg::Toast(format!("Falha ao preparar arquivos: {e}")));
                }
            }
        });
    }
    let bench = host::bench_arg();
    let renderer = render::Renderer::start(sh.clone(), budget);
    if bench.is_none() {
        worker::spawn_prep(sh.clone());
        worker::spawn_translator(sh.clone());
    }
    let ui = AppWindow::new()?;
    controller::install(&ui, sh.clone(), renderer, dpr)?;
    // Teste: adiciona e abre um PDF por caminho (am start --es add <caminho>).
    if let Some(path) = host::add_arg() {
        use std::os::fd::IntoRawFd;
        match std::fs::File::open(&path) {
            Ok(f) => events::post(events::SysMsg::BookPicked {
                fd: f.into_raw_fd(),
                uri: format!("file://{path}"),
                name: path.rsplit('/').next().unwrap_or("").into(),
            }),
            Err(e) => log::error!("add {path}: {e}"),
        }
    }
    if let Some(arg) = bench {
        bench::spawn(sh.clone(), arg);
    }
    ui.run()?;
    sh.stop.store(true, Ordering::SeqCst);
    sh.notify();
    Ok(())
}

pub fn _unused(_: Arc<()>) {}
