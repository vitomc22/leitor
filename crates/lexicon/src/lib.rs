//! Consulta ao dicionário local (lexicon.sqlite gerado por tools/lexicon-builder).

use std::path::Path;

use anyhow::Result;
use rusqlite::{params, Connection, OpenFlags, OptionalExtension};

pub const SCHEMA: &str = r#"
CREATE TABLE lemma(id INTEGER PRIMARY KEY, word TEXT NOT NULL, pos TEXT NOT NULL);
CREATE TABLE form(form TEXT NOT NULL, lemma_id INTEGER NOT NULL);
CREATE TABLE sense(lemma_id INTEGER NOT NULL, rank INTEGER NOT NULL, def_pt TEXT, gloss_en TEXT);
CREATE TABLE trans(lemma_id INTEGER NOT NULL, rank INTEGER NOT NULL, pt TEXT NOT NULL);
CREATE TABLE mwe(phrase TEXT NOT NULL, lemma_id INTEGER NOT NULL);
CREATE TABLE example(id INTEGER PRIMARY KEY, en TEXT NOT NULL, pt TEXT NOT NULL);
CREATE TABLE example_word(word TEXT NOT NULL, example_id INTEGER NOT NULL);
"#;

pub const INDEXES: &str = r#"
CREATE INDEX lemma_word ON lemma(word);
CREATE INDEX form_form ON form(form);
CREATE INDEX sense_lemma ON sense(lemma_id, rank);
CREATE INDEX trans_lemma ON trans(lemma_id, rank);
CREATE INDEX mwe_phrase ON mwe(phrase);
CREATE INDEX exw_word ON example_word(word);
"#;

/// Tokeniza em palavras (letras, dígitos, apóstrofo e hífen internos), minúsculas.
pub fn tokens(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let chars: Vec<char> = s.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        let inner =
            (c == '\'' || c == '-' || c == '’') && !cur.is_empty() && chars.get(i + 1).map(|n| n.is_alphanumeric()).unwrap_or(false);
        if c.is_alphanumeric() || inner {
            cur.extend(c.to_lowercase());
        } else if !cur.is_empty() {
            out.push(std::mem::take(&mut cur).replace('’', "'"));
        }
    }
    if !cur.is_empty() {
        out.push(cur.replace('’', "'"));
    }
    out
}

/// Limpa uma palavra tocada: tira pontuação das bordas, possessivo e aspas.
pub fn clean_word(w: &str) -> String {
    let t = w.trim_matches(|c: char| !c.is_alphanumeric());
    let t = t.strip_suffix("'s").or_else(|| t.strip_suffix("’s")).unwrap_or(t);
    t.to_string()
}

/// Candidatos a lema por regras simples (fallback quando `form` não tem a palavra).
pub fn heuristic_lemmas(w: &str) -> Vec<String> {
    let mut v = Vec::new();
    let mut push = |s: String| {
        if s.len() >= 2 && !v.contains(&s) {
            v.push(s);
        }
    };
    if let Some(s) = w.strip_suffix("ies") {
        push(format!("{s}y"));
    }
    if let Some(s) = w.strip_suffix("es") {
        push(s.to_string());
    }
    if let Some(s) = w.strip_suffix('s') {
        if !w.ends_with("ss") {
            push(s.to_string());
        }
    }
    if let Some(s) = w.strip_suffix("ied") {
        push(format!("{s}y"));
    }
    if let Some(s) = w.strip_suffix("ed") {
        push(s.to_string());
        push(format!("{s}e"));
        let b = s.as_bytes();
        if b.len() >= 2 && b[b.len() - 1] == b[b.len() - 2] {
            push(s[..s.len() - 1].to_string());
        }
    }
    if let Some(s) = w.strip_suffix("ing") {
        push(s.to_string());
        push(format!("{s}e"));
        let b = s.as_bytes();
        if b.len() >= 2 && b[b.len() - 1] == b[b.len() - 2] {
            push(s[..s.len() - 1].to_string());
        }
    }
    if let Some(s) = w.strip_suffix("ly") {
        push(s.to_string());
    }
    if let Some(s) = w.strip_suffix("er") {
        push(s.to_string());
        push(format!("{s}e"));
    }
    if let Some(s) = w.strip_suffix("est") {
        push(s.to_string());
        push(format!("{s}e"));
    }
    v
}

pub fn pos_pt(pos: &str) -> &'static str {
    match pos {
        "noun" => "substantivo",
        "verb" => "verbo",
        "adj" => "adjetivo",
        "adv" => "advérbio",
        "prep" => "preposição",
        "pron" => "pronome",
        "conj" => "conjunção",
        "article" => "artigo",
        "det" => "determinante",
        "intj" => "interjeição",
        "num" => "numeral",
        "phrase" | "prep_phrase" => "expressão",
        "particle" => "partícula",
        "contraction" => "contração",
        "abbrev" => "abreviação",
        "proverb" => "provérbio",
        _ => "palavra",
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entry {
    pub lemma_id: i64,
    pub lemma: String,
    pub pos: String,
    pub translations: Vec<String>,
    pub defs_pt: Vec<String>,
    pub glosses_en: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Lookup {
    /// Palavra como consultada (limpa).
    pub query: String,
    pub entries: Vec<Entry>,
    pub examples: Vec<(String, String)>,
}

pub struct Lexicon {
    conn: Connection,
}

impl Lexicon {
    pub fn open(path: &Path) -> Result<Lexicon> {
        let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
        Ok(Lexicon { conn })
    }

    pub fn from_conn(conn: Connection) -> Lexicon {
        Lexicon { conn }
    }

    fn lemma_ids_exact(&self, w: &str) -> Result<Vec<(i64, String, String)>> {
        let mut st = self
            .conn
            .prepare_cached("SELECT id, word, pos FROM lemma WHERE word = ? ORDER BY id")?;
        let v = st
            .query_map([w], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(v)
    }

    fn lemma_ids_form(&self, w: &str) -> Result<Vec<(i64, String, String)>> {
        let mut st = self.conn.prepare_cached(
            "SELECT DISTINCT l.id, l.word, l.pos FROM form f JOIN lemma l ON l.id = f.lemma_id WHERE f.form = ? ORDER BY l.id",
        )?;
        let v = st
            .query_map([w], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(v)
    }

    /// Lemas para uma palavra: flexões conhecidas primeiro ("ran" → "run"),
    /// depois a própria palavra, depois heurísticas.
    pub fn lemmas(&self, word: &str) -> Result<Vec<(i64, String, String)>> {
        let w = clean_word(word);
        let mut out = Vec::new();
        for cand in [w.clone(), w.to_lowercase()] {
            for l in self.lemma_ids_form(&cand)?.into_iter().chain(self.lemma_ids_exact(&cand)?) {
                if !out.iter().any(|o: &(i64, String, String)| o.0 == l.0) {
                    out.push(l);
                }
            }
            if !out.is_empty() {
                break;
            }
        }
        if out.is_empty() {
            for h in heuristic_lemmas(&w.to_lowercase()) {
                out.extend(self.lemma_ids_exact(&h)?);
                if !out.is_empty() {
                    break;
                }
            }
        }
        Ok(out)
    }

    pub fn is_word(&self, w: &str) -> bool {
        self.lemmas(w).map(|v| !v.is_empty()).unwrap_or(false)
    }

    fn entry(&self, id: i64, lemma: String, pos: String) -> Result<Entry> {
        let mut st = self.conn.prepare_cached("SELECT pt FROM trans WHERE lemma_id = ? ORDER BY rank")?;
        let translations = st.query_map([id], |r| r.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?;
        let mut st = self
            .conn
            .prepare_cached("SELECT def_pt, gloss_en FROM sense WHERE lemma_id = ? ORDER BY rank")?;
        let mut defs_pt = Vec::new();
        let mut glosses_en = Vec::new();
        for r in st.query_map([id], |r| Ok((r.get::<_, Option<String>>(0)?, r.get::<_, Option<String>>(1)?)))? {
            let (d, g) = r?;
            if let Some(d) = d {
                defs_pt.push(d);
            }
            if let Some(g) = g {
                glosses_en.push(g);
            }
        }
        Ok(Entry {
            lemma_id: id,
            lemma,
            pos,
            translations,
            defs_pt,
            glosses_en,
        })
    }

    pub fn examples(&self, lemma: &str, limit: usize) -> Result<Vec<(String, String)>> {
        let mut st = self.conn.prepare_cached(
            "SELECT e.en, e.pt FROM example_word w JOIN example e ON e.id = w.example_id WHERE w.word = ? ORDER BY length(e.en), e.id LIMIT ?",
        )?;
        let v = st
            .query_map(params![lemma, limit as i64], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(v)
    }

    /// Consulta completa de uma palavra: entradas (ordenadas por utilidade) e exemplos.
    pub fn lookup(&self, word: &str) -> Result<Lookup> {
        let q = clean_word(word);
        let mut entries = Vec::new();
        for (id, l, p) in self.lemmas(&q)? {
            entries.push(self.entry(id, l, p)?);
        }
        // Ordem: lema idêntico com tradução > flexão com tradução > idêntico sem
        // tradução > resto ("she" não deve virar "forma de herself").
        let ql = q.to_lowercase();
        entries.sort_by_key(|e| {
            let info = !e.translations.is_empty() || !e.defs_pt.is_empty();
            let exact = e.lemma.to_lowercase() == ql;
            match (exact, info) {
                (true, true) => 0,
                (false, true) => 1,
                (true, false) => 2,
                (false, false) => 3 + e.glosses_en.is_empty() as u8,
            }
        });
        let examples = match entries.first() {
            Some(e) => self.examples(&e.lemma.to_lowercase(), 3)?,
            None => Vec::new(),
        };
        Ok(Lookup {
            query: q,
            entries,
            examples,
        })
    }

    /// Expressão multi-palavra (2–5 palavras), com lematização palavra a palavra.
    pub fn lookup_phrase(&self, words: &[&str]) -> Result<Option<Lookup>> {
        if words.len() < 2 || words.len() > 5 {
            return Ok(None);
        }
        let cleaned: Vec<String> = words.iter().map(|w| clean_word(w).to_lowercase()).collect();
        let mut cands = vec![cleaned.join(" ")];
        // Variante com cada palavra lematizada (ex.: "looked up" → "look up").
        let lem: Vec<String> = cleaned
            .iter()
            .map(|w| {
                self.lemmas(w)
                    .ok()
                    .and_then(|v| v.first().map(|l| l.1.to_lowercase()))
                    .unwrap_or_else(|| w.clone())
            })
            .collect();
        cands.push(lem.join(" "));
        for c in cands {
            let mut st = self.conn.prepare_cached(
                "SELECT l.id, l.word, l.pos FROM mwe m JOIN lemma l ON l.id = m.lemma_id WHERE m.phrase = ? ORDER BY l.id",
            )?;
            let ids = st
                .query_map([&c], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                .collect::<rusqlite::Result<Vec<(i64, String, String)>>>()?;
            if !ids.is_empty() {
                let mut entries = Vec::new();
                for (id, l, p) in ids {
                    entries.push(self.entry(id, l, p)?);
                }
                let examples = self.examples(&c, 3)?;
                return Ok(Some(Lookup {
                    query: c,
                    entries,
                    examples,
                }));
            }
        }
        Ok(None)
    }

    pub fn lemma_word(&self, id: i64) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row("SELECT word FROM lemma WHERE id = ?", [id], |r| r.get(0))
            .optional()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub fn fixture() -> Lexicon {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(SCHEMA).unwrap();
        c.execute_batch(INDEXES).unwrap();
        c.execute_batch(
            "INSERT INTO lemma VALUES (1,'run','verb'),(2,'run','noun'),(3,'look up','verb'),(4,'look','verb'),(5,'city','noun'),(6,'ran','noun'),(7,'herself','pron'),(8,'she','pron');
             INSERT INTO form VALUES ('ran',1),('running',1),('runs',1),('runs',2),('looked',4),('she',7);
             INSERT INTO trans VALUES (1,0,'correr'),(1,1,'executar'),(2,0,'corrida'),(3,0,'procurar'),(7,0,'ela mesma'),(8,0,'ela');
             INSERT INTO sense VALUES (1,0,'mover-se rapidamente',NULL),(1,1,NULL,'To move swiftly.'),(2,0,NULL,'Act of running.');
             INSERT INTO mwe VALUES ('look up',3);
             INSERT INTO example VALUES (1,'I run every day.','Eu corro todo dia.'),(2,'Run!','Corra!');
             INSERT INTO example_word VALUES ('run',1),('run',2);",
        )
        .unwrap();
        Lexicon::from_conn(c)
    }

    #[test]
    fn tokenize() {
        assert_eq!(tokens("Don't run—it's well-known."), ["don't", "run", "it's", "well-known"]);
    }

    #[test]
    fn lemmatize_via_form() {
        let l = fixture();
        let r = l.lookup("Ran,").unwrap();
        assert_eq!(r.entries[0].lemma, "run");
        assert_eq!(r.entries[0].pos, "verb");
        assert_eq!(r.entries[0].translations, ["correr", "executar"]);
        assert_eq!(r.entries[0].defs_pt, ["mover-se rapidamente"]);
        assert_eq!(r.examples[0].0, "Run!");
    }

    #[test]
    fn exact_lemma_with_translation_wins() {
        let l = fixture();
        assert_eq!(l.lookup("She").unwrap().entries[0].lemma, "she");
        // "ran" (substantivo sem tradução) perde para a flexão de "run".
        assert_eq!(l.lookup("ran").unwrap().entries[0].lemma, "run");
    }

    #[test]
    fn heuristic_fallback() {
        let l = fixture();
        assert_eq!(l.lookup("cities").unwrap().entries[0].lemma, "city");
        assert!(l.is_word("cities"));
        assert!(!l.is_word("xyzzy"));
    }

    #[test]
    fn phrase_with_inflection() {
        let l = fixture();
        let r = l.lookup_phrase(&["looked", "up"]).unwrap().unwrap();
        assert_eq!(r.entries[0].translations, ["procurar"]);
        assert!(l.lookup_phrase(&["blue", "sky"]).unwrap().is_none());
    }
}
