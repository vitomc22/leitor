//! Gera lexicon.sqlite a partir de:
//! - dump wiktextract do en.wiktionary (entradas em inglês: POS, glosses, flexões, traduções pt);
//! - dump wiktextract do pt.wiktionary (entradas de língua inglesa com definição em PT);
//! - pares eng–por do Tatoeba (exemplos).
//!
//! Determinístico: mesma entrada → mesmo arquivo (ordem de inserção fixa, VACUUM no fim).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{BufRead, Read};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use rusqlite::{params, Connection};
use serde::Deserialize;

#[derive(Deserialize, Default)]
struct WEntry {
    #[serde(default)]
    word: String,
    #[serde(default)]
    pos: String,
    #[serde(default)]
    lang_code: String,
    #[serde(default)]
    senses: Vec<WSense>,
    #[serde(default)]
    forms: Vec<WForm>,
    #[serde(default)]
    translations: Vec<WTrans>,
}

#[derive(Deserialize, Default)]
struct WSense {
    #[serde(default)]
    glosses: Vec<String>,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    form_of: Vec<WRef>,
    #[serde(default)]
    alt_of: Vec<WRef>,
    #[serde(default)]
    translations: Vec<WTrans>,
}

#[derive(Deserialize, Default)]
struct WRef {
    #[serde(default)]
    word: String,
}

#[derive(Deserialize, Default)]
struct WForm {
    #[serde(default)]
    form: String,
    #[serde(default)]
    tags: Vec<String>,
}

#[derive(Deserialize, Default)]
struct WTrans {
    #[serde(default)]
    word: Option<String>,
    #[serde(default)]
    lang_code: Option<String>,
    #[serde(default)]
    code: Option<String>,
}

#[derive(Default, Debug)]
struct Lemma {
    word: String,
    pos: String,
    glosses: Vec<String>,
    defs_pt: Vec<String>,
    trans: Vec<String>,
    forms: Vec<String>,
}

pub struct Inputs {
    pub en_wikt: PathBuf,
    pub pt_wikt: Option<PathBuf>,
    pub tatoeba_eng: Option<PathBuf>,
    pub tatoeba_por: Option<PathBuf>,
    pub tatoeba_links: Option<PathBuf>,
}

pub struct Limits {
    pub max_senses: usize,
    pub max_trans: usize,
    pub max_examples: usize,
    pub max_example_chars: usize,
    pub max_gloss_chars: usize,
    /// Lemas sem tradução nem definição PT só entram com frequência ≥ isto no Tatoeba.
    pub min_freq_untranslated: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            max_senses: 4,
            max_trans: 5,
            max_examples: 5,
            max_example_chars: 90,
            max_gloss_chars: 180,
            min_freq_untranslated: 1,
        }
    }
}

const SKIP_POS: &[&str] = &[
    "name",
    "symbol",
    "character",
    "suffix",
    "prefix",
    "infix",
    "interfix",
    "circumfix",
    "root",
    "affix",
    "punct",
];
const BAD_TAGS: &[&str] = &[
    "obsolete",
    "archaic",
    "rare",
    "dialectal",
    "nonstandard",
    "misspelling",
    "Middle-English",
];

fn open_text(p: &Path) -> Result<Box<dyn BufRead>> {
    let f = std::fs::File::open(p).with_context(|| format!("abrindo {}", p.display()))?;
    let name = p.to_string_lossy();
    let r: Box<dyn Read> = if name.ends_with(".gz") {
        Box::new(flate2::read::MultiGzDecoder::new(f))
    } else if name.ends_with(".bz2") {
        Box::new(bzip2::read::MultiBzDecoder::new(f))
    } else {
        Box::new(f)
    };
    Ok(Box::new(std::io::BufReader::with_capacity(1 << 20, r)))
}

fn truncate(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        return s.to_string();
    }
    let t: String = s.chars().take(n).collect();
    format!("{}…", t.trim_end())
}

fn is_bad(tags: &[String]) -> bool {
    tags.iter().any(|t| BAD_TAGS.contains(&t.as_str()))
}

/// Etapa 1: en.wiktionary.
fn read_en(p: &Path, lim: &Limits) -> Result<(Vec<Lemma>, Vec<(String, String, String)>)> {
    let mut lemmas: Vec<Lemma> = Vec::new();
    let mut index: HashMap<(String, String), usize> = HashMap::new();
    // (forma, lema, pos) vindos de entradas "form-of".
    let mut form_of: Vec<(String, String, String)> = Vec::new();
    for line in open_text(p)?.lines() {
        let line = line?;
        let e: WEntry = match serde_json::from_str(&line) {
            Ok(e) => e,
            Err(_) => continue,
        };
        if e.lang_code != "en" || e.word.is_empty() || SKIP_POS.contains(&e.pos.as_str()) {
            continue;
        }
        let mut glosses = Vec::new();
        let mut trans_count: Vec<(String, u32, usize)> = Vec::new();
        let mut add_tr = |t: &WTrans, trans_count: &mut Vec<(String, u32, usize)>| {
            let code = t.lang_code.as_deref().or(t.code.as_deref()).unwrap_or("");
            if code != "pt" {
                return;
            }
            if let Some(w) = t.word.as_deref().map(str::trim).filter(|w| !w.is_empty()) {
                let n = trans_count.len();
                match trans_count.iter_mut().find(|x| x.0 == w) {
                    Some(x) => x.1 += 1,
                    None => trans_count.push((w.to_string(), 1, n)),
                }
            }
        };
        for t in &e.translations {
            add_tr(t, &mut trans_count);
        }
        let mut only_form_of = !e.senses.is_empty();
        for s in &e.senses {
            for t in &s.translations {
                add_tr(t, &mut trans_count);
            }
            let refs = if !s.form_of.is_empty() { &s.form_of } else { &s.alt_of };
            if !refs.is_empty() {
                for r in refs {
                    if !r.word.is_empty() && r.word != e.word {
                        form_of.push((e.word.clone(), r.word.clone(), e.pos.clone()));
                    }
                }
                continue;
            }
            only_form_of = false;
            if is_bad(&s.tags) {
                continue;
            }
            if let Some(g) = s.glosses.last() {
                let g = truncate(g.trim(), lim.max_gloss_chars);
                if !g.is_empty() && !glosses.contains(&g) && glosses.len() < lim.max_senses {
                    glosses.push(g);
                }
            }
        }
        if only_form_of {
            continue;
        }
        trans_count.sort_by(|a, b| b.1.cmp(&a.1).then(a.2.cmp(&b.2)));
        let trans: Vec<String> = trans_count.into_iter().take(lim.max_trans).map(|x| x.0).collect();
        if glosses.is_empty() && trans.is_empty() {
            continue;
        }
        let forms: Vec<String> = e
            .forms
            .iter()
            .filter(|f| {
                !f.form.is_empty()
                    && f.form != e.word
                    && !f.form.contains(' ')
                    && !f.tags.iter().any(|t| {
                        matches!(
                            t.as_str(),
                            "alternative" | "obsolete" | "archaic" | "table-tags" | "romanization" | "inflection-template"
                        )
                    })
            })
            .map(|f| f.form.clone())
            .collect();
        let key = (e.word.clone(), e.pos.clone());
        match index.get(&key) {
            Some(&i) => {
                // Mesma palavra/POS em outra etimologia: funde.
                let l = &mut lemmas[i];
                for g in glosses {
                    if l.glosses.len() < lim.max_senses && !l.glosses.contains(&g) {
                        l.glosses.push(g);
                    }
                }
                for t in trans {
                    if l.trans.len() < lim.max_trans && !l.trans.contains(&t) {
                        l.trans.push(t);
                    }
                }
                for f in forms {
                    if !l.forms.contains(&f) {
                        l.forms.push(f);
                    }
                }
            }
            None => {
                index.insert(key, lemmas.len());
                lemmas.push(Lemma {
                    word: e.word,
                    pos: e.pos,
                    glosses,
                    defs_pt: Vec::new(),
                    trans,
                    forms,
                });
            }
        }
    }
    Ok((lemmas, form_of))
}

/// Etapa 2: definições em PT (pt.wiktionary, entradas "Inglês").
fn read_pt(p: &Path, lim: &Limits) -> Result<HashMap<(String, String), Vec<String>>> {
    let mut out: HashMap<(String, String), Vec<String>> = HashMap::new();
    for line in open_text(p)?.lines() {
        let line = line?;
        let e: WEntry = match serde_json::from_str(&line) {
            Ok(e) => e,
            Err(_) => continue,
        };
        if e.lang_code != "en" || e.word.is_empty() {
            continue;
        }
        let v = out.entry((e.word.clone(), e.pos.clone())).or_default();
        for s in &e.senses {
            if let Some(g) = s.glosses.last() {
                let g = truncate(g.trim(), lim.max_gloss_chars);
                if !g.is_empty() && v.len() < lim.max_senses && !v.contains(&g) {
                    v.push(g);
                }
            }
        }
    }
    Ok(out)
}

fn read_sentences(p: &Path, max_chars: usize) -> Result<HashMap<u64, String>> {
    let mut m = HashMap::new();
    for line in open_text(p)?.lines() {
        let line = line?;
        let mut it = line.splitn(3, '\t');
        let (Some(id), Some(_), Some(text)) = (it.next(), it.next(), it.next()) else {
            continue;
        };
        if text.chars().count() > max_chars {
            continue;
        }
        if let Ok(id) = id.parse() {
            m.insert(id, text.to_string());
        }
    }
    Ok(m)
}

/// Etapa 3: pares (en, pt) do Tatoeba, ordenados por (tamanho, id).
fn read_pairs(eng: &Path, por: &Path, links: &Path, max_chars: usize) -> Result<Vec<(String, String)>> {
    let en = read_sentences(eng, max_chars)?;
    let pt = read_sentences(por, max_chars * 3 / 2)?;
    let mut best: BTreeMap<u64, u64> = BTreeMap::new();
    let mut handle = |line: &str| {
        let mut it = line.split('\t');
        if let (Some(a), Some(b)) = (it.next(), it.next()) {
            if let (Ok(a), Ok(b)) = (a.trim().parse::<u64>(), b.trim().parse::<u64>()) {
                if en.contains_key(&a) && pt.contains_key(&b) {
                    let e = best.entry(a).or_insert(b);
                    if b < *e {
                        *e = b;
                    }
                }
            }
        }
    };
    let name = links.to_string_lossy().to_string();
    if name.ends_with(".tar.bz2") {
        let mut ar = tar::Archive::new(bzip2::read::MultiBzDecoder::new(std::fs::File::open(links)?));
        for f in ar.entries()? {
            let f = f?;
            for line in std::io::BufReader::new(f).lines() {
                handle(&line?);
            }
        }
    } else {
        for line in open_text(links)?.lines() {
            handle(&line?);
        }
    }
    let mut pairs: Vec<(u64, String, String)> = best.into_iter().map(|(a, b)| (a, en[&a].clone(), pt[&b].clone())).collect();
    pairs.sort_by(|x, y| x.1.len().cmp(&y.1.len()).then(x.0.cmp(&y.0)));
    Ok(pairs.into_iter().map(|(_, e, p)| (e, p)).collect())
}

pub struct Stats {
    pub lemmas: usize,
    pub forms: usize,
    pub examples: usize,
}

pub fn build(inp: &Inputs, out: &Path, lim: &Limits) -> Result<Stats> {
    let (mut lemmas, form_of) = read_en(&inp.en_wikt, lim)?;
    eprintln!("en.wiktionary: {} lemas, {} relações form-of", lemmas.len(), form_of.len());
    if let Some(p) = &inp.pt_wikt {
        let pt = read_pt(p, lim)?;
        let mut hit = 0;
        for l in &mut lemmas {
            if let Some(d) = pt.get(&(l.word.clone(), l.pos.clone())) {
                l.defs_pt = d.clone();
                hit += 1;
            }
        }
        // Entradas só do pt.wiktionary.
        let have: HashSet<(String, String)> = lemmas.iter().map(|l| (l.word.clone(), l.pos.clone())).collect();
        let mut extra: Vec<_> = pt.into_iter().filter(|(k, v)| !have.contains(k) && !v.is_empty()).collect();
        extra.sort();
        for ((w, p), d) in extra {
            lemmas.push(Lemma {
                word: w,
                pos: p,
                defs_pt: d,
                ..Default::default()
            });
        }
        eprintln!("pt.wiktionary: {hit} lemas com definição em PT");
    }

    let pairs = match (&inp.tatoeba_eng, &inp.tatoeba_por, &inp.tatoeba_links) {
        (Some(e), Some(p), Some(l)) => read_pairs(e, p, l, lim.max_example_chars)?,
        _ => Vec::new(),
    };
    eprintln!("tatoeba: {} pares eng–por", pairs.len());

    // Mapa forma → lemas (palavra), para indexar exemplos e frequência.
    let mut form_to_lemma: HashMap<String, Vec<String>> = HashMap::new();
    for l in &lemmas {
        let lw = l.word.to_lowercase();
        form_to_lemma.entry(lw.clone()).or_default().push(lw.clone());
        for f in &l.forms {
            form_to_lemma.entry(f.to_lowercase()).or_default().push(lw.clone());
        }
    }
    for (f, lw, _) in &form_of {
        form_to_lemma.entry(f.to_lowercase()).or_default().push(lw.to_lowercase());
    }
    for v in form_to_lemma.values_mut() {
        v.sort();
        v.dedup();
    }

    // Frequência por lema nos exemplos + exemplos por lema (os mais curtos).
    let mut freq: HashMap<String, u32> = HashMap::new();
    let mut ex_of: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, (en, _)) in pairs.iter().enumerate() {
        let mut seen = HashSet::new();
        for t in lexicon::tokens(en) {
            if let Some(ls) = form_to_lemma.get(&t) {
                for l in ls {
                    if seen.insert(l.clone()) {
                        *freq.entry(l.clone()).or_default() += 1;
                        let v = ex_of.entry(l.clone()).or_default();
                        if v.len() < lim.max_examples {
                            v.push(i);
                        }
                    }
                }
            }
        }
    }

    // Filtro de tamanho: sem tradução/definição PT exige alguma frequência.
    lemmas.retain(|l| {
        !l.trans.is_empty()
            || !l.defs_pt.is_empty()
            || freq.get(&l.word.to_lowercase()).copied().unwrap_or(0) >= lim.min_freq_untranslated
            || l.word.contains(' ')
    });

    let _ = std::fs::remove_file(out);
    let c = Connection::open(out)?;
    c.execute_batch("PRAGMA journal_mode=OFF; PRAGMA synchronous=OFF; PRAGMA page_size=4096;")?;
    c.execute_batch(lexicon::SCHEMA)?;
    let tx = c.unchecked_transaction()?;
    let mut ids: HashMap<(String, String), i64> = HashMap::new();
    let mut word_ids: HashMap<String, Vec<(i64, String)>> = HashMap::new();
    let mut nforms = 0;
    let ne = {
        let mut il = tx.prepare("INSERT INTO lemma(id, word, pos) VALUES (?, ?, ?)")?;
        let mut is = tx.prepare("INSERT INTO sense VALUES (?, ?, ?, ?)")?;
        let mut it = tx.prepare("INSERT INTO trans VALUES (?, ?, ?)")?;
        let mut im = tx.prepare("INSERT INTO mwe VALUES (?, ?)")?;
        let mut iform = tx.prepare("INSERT INTO form VALUES (?, ?)")?;
        for (i, l) in lemmas.iter().enumerate() {
            let id = i as i64 + 1;
            il.execute(params![id, l.word, l.pos])?;
            ids.insert((l.word.clone(), l.pos.clone()), id);
            word_ids.entry(l.word.clone()).or_default().push((id, l.pos.clone()));
            let mut rank = 0;
            for d in &l.defs_pt {
                is.execute(params![id, rank, d, Option::<String>::None])?;
                rank += 1;
            }
            for g in &l.glosses {
                is.execute(params![id, rank, Option::<String>::None, g])?;
                rank += 1;
            }
            for (r, t) in l.trans.iter().enumerate() {
                it.execute(params![id, r as i64, t])?;
            }
            if l.word.contains(' ') {
                im.execute(params![l.word.to_lowercase(), id])?;
            }
            for f in &l.forms {
                iform.execute(params![f, id])?;
                nforms += 1;
            }
        }
        // form-of: liga a forma ao lema de mesma POS (ou a qualquer POS da palavra).
        let mut seen = HashSet::new();
        for (f, lw, pos) in &form_of {
            let targets: Vec<i64> = match ids.get(&(lw.clone(), pos.clone())) {
                Some(&id) => vec![id],
                None => word_ids.get(lw).map(|v| v.iter().map(|x| x.0).collect()).unwrap_or_default(),
            };
            for id in targets {
                if seen.insert((f.clone(), id)) {
                    iform.execute(params![f, id])?;
                    nforms += 1;
                }
            }
        }
        let kept: HashSet<String> = lemmas.iter().map(|l| l.word.to_lowercase()).collect();
        let mut ie = tx.prepare("INSERT INTO example VALUES (?, ?, ?)")?;
        let mut iw = tx.prepare("INSERT INTO example_word VALUES (?, ?)")?;
        let mut used: BTreeMap<usize, i64> = BTreeMap::new();
        let mut keys: Vec<&String> = ex_of.keys().filter(|k| kept.contains(*k)).collect();
        keys.sort();
        for k in &keys {
            for &i in &ex_of[*k] {
                used.entry(i).or_insert(0);
            }
        }
        for (n, (i, slot)) in used.iter_mut().enumerate() {
            *slot = n as i64 + 1;
            ie.execute(params![*slot, pairs[*i].0, pairs[*i].1])?;
        }
        for k in keys {
            for &i in &ex_of[k] {
                iw.execute(params![k, used[&i]])?;
            }
        }
        used.len()
    };
    tx.commit()?;
    c.execute_batch(lexicon::INDEXES)?;
    c.execute_batch("ANALYZE; VACUUM;")?;
    Ok(Stats {
        lemmas: lemmas.len(),
        forms: nforms,
        examples: ne,
    })
}
