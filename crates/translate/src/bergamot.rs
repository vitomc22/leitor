//! FFI para libbergamot_shim.so (ver crates/translate/cpp/shim.h).

use std::ffi::{c_char, c_int, CStr, CString};
use std::path::{Path, PathBuf};

use anyhow::{anyhow, bail, Result};

use crate::Translator;

#[repr(C)]
struct BtEngine {
    _p: [u8; 0],
}

extern "C" {
    fn bt_new(config_yaml: *const c_char, workers: c_int, err: *mut *mut c_char) -> *mut BtEngine;
    fn bt_translate(e: *mut BtEngine, input: *const *const c_char, n: usize, out: *mut *mut c_char, err: *mut *mut c_char) -> c_int;
    fn bt_free_string(s: *mut c_char);
    fn bt_free(e: *mut BtEngine);
}

pub struct Bergamot {
    e: *mut BtEngine,
}

// O AsyncService do Bergamot é thread-safe para chamadas concorrentes.
unsafe impl Send for Bergamot {}
unsafe impl Sync for Bergamot {}

fn take_err(p: *mut c_char) -> String {
    if p.is_null() {
        return "erro desconhecido".into();
    }
    let s = unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
    unsafe { bt_free_string(p) };
    s
}

fn find(dir: &Path, prefix: &str, suffix: &str) -> Result<PathBuf> {
    for e in std::fs::read_dir(dir)? {
        let p = e?.path();
        let n = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if n.starts_with(prefix) && n.ends_with(suffix) {
            return Ok(p);
        }
    }
    bail!("arquivo {prefix}*{suffix} não encontrado em {}", dir.display())
}

/// Configuração Marian usada pelo Firefox Translations (gemm int8 com alphas).
pub fn config_for(dir: &Path) -> Result<String> {
    let model = find(dir, "model.", ".bin")?;
    let vocab = find(dir, "vocab.", ".spm")?;
    let lex = find(dir, "lex.", ".bin")?;
    Ok(format!(
        "models: [{m}]\nvocabs: [{v}, {v}]\nshortlist: [{l}, false]\nbeam-size: 1\nnormalize: 1.0\n\
         word-penalty: 0\nmax-length-break: 128\nmini-batch-words: 1024\nworkspace: 128\n\
         max-length-factor: 2.0\nskip-cost: true\ncpu-threads: 0\nquiet: true\nquiet-translation: true\n\
         gemm-precision: int8shiftAlphaAll\n",
        m = model.display(),
        v = vocab.display(),
        l = lex.display()
    ))
}

impl Bergamot {
    pub fn load(model_dir: &Path, workers: usize) -> Result<Bergamot> {
        let cfg = CString::new(config_for(model_dir)?)?;
        let mut err: *mut c_char = std::ptr::null_mut();
        let e = unsafe { bt_new(cfg.as_ptr(), workers as c_int, &mut err) };
        if e.is_null() {
            return Err(anyhow!("bergamot: {}", take_err(err)));
        }
        Ok(Bergamot { e })
    }
}

impl Translator for Bergamot {
    fn translate(&self, src: &[String]) -> Result<Vec<String>> {
        if src.is_empty() {
            return Ok(Vec::new());
        }
        let cs: Vec<CString> = src.iter().map(|s| CString::new(s.replace('\0', " ")).unwrap()).collect();
        let ptrs: Vec<*const c_char> = cs.iter().map(|c| c.as_ptr()).collect();
        let mut out: Vec<*mut c_char> = vec![std::ptr::null_mut(); src.len()];
        let mut err: *mut c_char = std::ptr::null_mut();
        let rc = unsafe { bt_translate(self.e, ptrs.as_ptr(), ptrs.len(), out.as_mut_ptr(), &mut err) };
        if rc != 0 {
            return Err(anyhow!("bergamot: {}", take_err(err)));
        }
        Ok(out
            .into_iter()
            .map(|p| {
                let s = unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
                unsafe { bt_free_string(p) };
                s
            })
            .collect())
    }
}

impl Drop for Bergamot {
    fn drop(&mut self) {
        unsafe { bt_free(self.e) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn translates_sentence() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../leitor-deps/models/enpt-base");
        if !dir.exists() {
            eprintln!("modelo ausente; pulando");
            return;
        }
        let b = Bergamot::load(&dir, 1).unwrap();
        let out = b
            .translate(&["The book is on the table.".to_string(), "I like cats.".to_string()])
            .unwrap();
        assert_eq!(out.len(), 2);
        assert!(out[0].to_lowercase().contains("livro"), "{}", out[0]);
        assert!(out[1].to_lowercase().contains("gato"), "{}", out[1]);
    }
}
