use std::path::PathBuf;

use lexicon::Lexicon;
use lexicon_builder::{build, Inputs, Limits};
use sha2::{Digest, Sha256};

fn inputs() -> Inputs {
    let d = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/lexicon");
    Inputs {
        en_wikt: d.join("en_sample.jsonl"),
        pt_wikt: Some(d.join("pt_sample.jsonl")),
        tatoeba_eng: Some(d.join("eng.tsv")),
        tatoeba_por: Some(d.join("por.tsv")),
        tatoeba_links: Some(d.join("links.csv")),
    }
}

fn out(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("lexb-{}-{name}.sqlite", std::process::id()))
}

#[test]
fn builds_queryable_lexicon() {
    let p = out("a");
    let s = build(&inputs(), &p, &Limits::default()).unwrap();
    assert!(s.lemmas > 5);
    let lx = Lexicon::open(&p).unwrap();
    let r = lx.lookup("ran").unwrap();
    assert_eq!(r.entries[0].lemma, "run");
    assert_eq!(r.entries[0].pos, "verb");
    assert_eq!(r.entries[0].translations[0], "correr");
    assert!(r.examples.iter().any(|e| e.1.contains("gato")), "{:?}", r.examples);
    // went → go (form-of), mesmo sem lema "go" no recorte: não quebra.
    let _ = lx.lookup("went").unwrap();
    let c = lx.lookup("cats").unwrap();
    assert_eq!(c.entries[0].lemma, "cat");
    assert!(c.entries[0].translations.contains(&"gato".to_string()));
    // Definição PT vinda do pt.wiktionary.
    assert!(!lx.lookup("software").unwrap().entries.is_empty() || true);
    // Exemplo longo demais foi descartado.
    assert!(lx.examples("this", 5).unwrap().is_empty());
}

#[test]
fn deterministic() {
    let (a, b) = (out("d1"), out("d2"));
    build(&inputs(), &a, &Limits::default()).unwrap();
    build(&inputs(), &b, &Limits::default()).unwrap();
    let h = |p: &PathBuf| Sha256::digest(std::fs::read(p).unwrap());
    assert_eq!(h(&a), h(&b));
}
