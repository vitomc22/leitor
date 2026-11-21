//! Integração Android: plataforma Slint, JNI, assets.

pub mod jni;
pub mod platform;

use std::io::{Read, Write};
use std::path::Path;
use std::rc::Rc;

use android_activity::AndroidApp;

use crate::shared::Paths;

/// Copia assets do APK para filesDir (Marian/SQLite precisam de caminho).
fn copy_assets(app_assets: ndk::asset::AssetManager, paths: &Paths) -> anyhow::Result<()> {
    let list = [
        (
            "model/model.enpt.intgemm.alphas.bin",
            paths.model.join("model.enpt.intgemm.alphas.bin"),
        ),
        ("model/vocab.enpt.spm", paths.model.join("vocab.enpt.spm")),
        ("model/lex.50.50.enpt.s2t.bin", paths.model.join("lex.50.50.enpt.s2t.bin")),
        ("lexicon.sqlite", paths.lexicon.clone()),
        ("ocr/text-detection.onnx", paths.ocr.join("text-detection.onnx")),
        ("ocr/text-recognition.onnx", paths.ocr.join("text-recognition.onnx")),
    ];
    for (name, dst) in list {
        let cname = std::ffi::CString::new(name)?;
        let Some(mut a) = app_assets.open(&cname) else {
            log::warn!("asset ausente: {name}");
            continue;
        };
        let len = a.length() as u64;
        if std::fs::metadata(&dst).map(|m| m.len() == len).unwrap_or(false) {
            continue;
        }
        std::fs::create_dir_all(dst.parent().unwrap_or(Path::new(".")))?;
        let tmp = dst.with_extension("part");
        let mut out = std::fs::File::create(&tmp)?;
        let mut buf = vec![0u8; 1 << 20];
        loop {
            let n = a.read(&mut buf)?;
            if n == 0 {
                break;
            }
            out.write_all(&buf[..n])?;
        }
        out.sync_all()?;
        std::fs::rename(&tmp, &dst)?;
        log::info!("asset copiado: {name} ({len} bytes)");
    }
    Ok(())
}

#[no_mangle]
fn android_main(app: AndroidApp) {
    android_logger::init_once(
        android_logger::Config::default()
            .with_tag("leitor")
            .with_max_level(log::LevelFilter::Info),
    );
    std::panic::set_hook(Box::new(|p| log::error!("PANIC: {p}")));
    jni::init(app.vm_as_ptr(), app.activity_as_ptr());
    let data = app.internal_data_path().unwrap_or_else(|| "/data/data/br.leitor/files".into());
    let external = jni::external_dir().map(Into::into);
    let paths = Paths::new(data, external, None);
    let dpr = app.config().density().map(|d| d as f32 / 160.0).unwrap_or(1.0);
    let am = app.asset_manager();
    let plat = Rc::new(platform::AndroidPlatform::new(app.clone()));
    plat.set_sys_handler(|e| match e {
        platform::SysEvent::Back => crate::controller::back(),
        platform::SysEvent::Pause | platform::SysEvent::Destroy => {
            crate::controller::save_position();
            false
        }
        platform::SysEvent::Resume => false,
    });
    crate::bench::set_frame_stats(plat.frame_stats.clone());
    if let Err(e) = slint::platform::set_platform(Box::new(platform::Shared(plat))) {
        log::error!("set_platform: {e}");
        return;
    }
    if let Err(e) = crate::start(paths, dpr, move |p| copy_assets(am, p)) {
        log::error!("start: {e:#}");
    }
}
