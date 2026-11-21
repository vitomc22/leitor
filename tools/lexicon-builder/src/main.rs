//! uso: lexicon-builder --en <en.jsonl.gz> [--pt <pt.jsonl.gz>] [--eng <eng.tsv.bz2> --por <por.tsv.bz2> --links <links.tar.bz2>] --out lexicon.sqlite
use std::path::PathBuf;

use lexicon_builder::{build, Inputs, Limits};

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let get = |k: &str| args.iter().position(|a| a == k).and_then(|i| args.get(i + 1)).map(PathBuf::from);
    let inp = Inputs {
        en_wikt: get("--en").expect("--en obrigatório"),
        pt_wikt: get("--pt"),
        tatoeba_eng: get("--eng"),
        tatoeba_por: get("--por"),
        tatoeba_links: get("--links"),
    };
    let out = get("--out").unwrap_or_else(|| PathBuf::from("lexicon.sqlite"));
    let t = std::time::Instant::now();
    let s = build(&inp, &out, &Limits::default())?;
    let size = std::fs::metadata(&out)?.len();
    eprintln!(
        "ok: {} lemas, {} formas, {} exemplos, {:.1} MB em {:?}",
        s.lemmas,
        s.forms,
        s.examples,
        size as f64 / 1e6,
        t.elapsed()
    );
    Ok(())
}
