//! Funções dependentes de plataforma (Android via JNI; desktop para desenvolvimento).

use anyhow::Result;

#[cfg(target_os = "android")]
pub use crate::android::jni::{bench_arg, pick_book, service};

#[cfg(target_os = "android")]
pub fn add_arg() -> Option<String> {
    crate::android::jni::intent_extra("add")
}

#[cfg(not(target_os = "android"))]
pub fn add_arg() -> Option<String> {
    std::env::var("LEITOR_ADD").ok()
}

#[cfg(target_os = "android")]
pub fn open_uri(uri: &str) -> Result<std::fs::File> {
    if let Some(p) = uri.strip_prefix("file://") {
        return Ok(std::fs::File::open(p)?);
    }
    crate::android::jni::open_uri(uri)
}

#[cfg(not(target_os = "android"))]
pub fn open_uri(uri: &str) -> Result<std::fs::File> {
    Ok(std::fs::File::open(uri.strip_prefix("file://").unwrap_or(uri))?)
}

#[cfg(not(target_os = "android"))]
pub fn pick_book() {
    // Desktop: usa o zenity se existir.
    std::thread::spawn(|| {
        if let Ok(o) = std::process::Command::new("zenity")
            .args(["--file-selection", "--file-filter=*.pdf"])
            .output()
        {
            let p = String::from_utf8_lossy(&o.stdout).trim().to_string();
            if !p.is_empty() {
                use std::os::fd::IntoRawFd;
                if let Ok(f) = std::fs::File::open(&p) {
                    let name = std::path::Path::new(&p)
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_default();
                    crate::events::post(crate::events::SysMsg::BookPicked {
                        fd: f.into_raw_fd(),
                        uri: format!("file://{p}"),
                        name,
                    });
                }
            }
        }
    });
}

#[cfg(not(target_os = "android"))]
pub fn service(title: &str, pct: i32, state: i32) {
    log::info!("serviço: {title} {pct}% estado {state}");
}

#[cfg(not(target_os = "android"))]
pub fn bench_arg() -> Option<String> {
    std::env::var("LEITOR_BENCH").ok()
}
