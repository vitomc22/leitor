//! Conteúdo dos cartões de palavra e de frase (sem LLM: dicionário + banco).

use lexicon::{pos_pt, Lexicon};
use store::{SegRow, Store};

#[derive(Default, Clone, Debug)]
pub struct WordCard {
    pub word: String,
    /// Forma de dicionário (ou a expressão) — chave do vocabulário salvo.
    pub lemma: String,
    /// Classe gramatical em PT (só a principal).
    pub pos: String,
    pub pos_line: String,
    pub translations: String,
    pub definition: String,
    pub definition_label: String,
    pub examples: Vec<(String, String)>,
    pub occurrences: Vec<(String, String)>,
    pub footer_pt: String,
}

const PENDING: &str = "(tradução em andamento…)";

pub fn word_card(lex: Option<&Lexicon>, store: &Store, book: i64, word: &str, phrase: Option<&[&str]>, seg: Option<&SegRow>) -> WordCard {
    let mut c = WordCard {
        word: lexicon::clean_word(word),
        ..Default::default()
    };
    c.lemma = c.word.clone();
    if let Some(s) = seg {
        c.footer_pt = s.text_pt.clone().unwrap_or_else(|| PENDING.into());
    }
    let Some(lex) = lex else {
        c.definition = "O dicionário ainda está sendo preparado; tente de novo em instantes.".into();
        return c;
    };
    let t0 = std::time::Instant::now();
    let look = match phrase {
        Some(ws) => lex.lookup_phrase(ws).ok().flatten(),
        None => lex.lookup(word).ok(),
    };
    let Some(look) = look else { return c };
    if phrase.is_some() {
        c.word = look.query.clone();
    }
    let Some(e) = look.entries.first() else {
        c.definition = "Palavra não encontrada no dicionário.".into();
        return c;
    };
    c.pos = pos_pt(&e.pos).to_string();
    let mut pos = c.pos.clone();
    if e.lemma.to_lowercase() != c.word.to_lowercase() {
        pos.push_str(&format!(" · forma de \"{}\"", e.lemma));
    }
    // Outras classes gramaticais da mesma palavra.
    let others: Vec<&str> = look
        .entries
        .iter()
        .skip(1)
        .map(|x| pos_pt(&x.pos))
        .filter(|p| *p != pos_pt(&e.pos))
        .collect();
    if !others.is_empty() {
        let mut o = others.clone();
        o.dedup();
        pos.push_str(&format!(" (também {})", o.join(", ")));
    }
    c.pos_line = pos;
    // Até 3 traduções, somando entradas se a primeira tiver poucas.
    let mut tr: Vec<String> = Vec::new();
    for x in &look.entries {
        for t in &x.translations {
            if tr.len() < 3 && !tr.contains(t) {
                tr.push(t.clone());
            }
        }
    }
    c.translations = tr.join(" · ");
    if !e.defs_pt.is_empty() {
        c.definition_label = "Definição".into();
        c.definition = e.defs_pt.iter().take(2).cloned().collect::<Vec<_>>().join("\n");
    } else if !e.glosses_en.is_empty() {
        c.definition_label = "Definição (em inglês)".into();
        c.definition = e.glosses_en.iter().take(2).cloned().collect::<Vec<_>>().join("\n");
    }
    c.examples = look.examples.clone();
    let key = if phrase.is_some() { c.word.clone() } else { e.lemma.clone() };
    c.lemma = key.clone();
    let first = key.split_whitespace().next().unwrap_or(&key).to_string();
    let t1 = t0.elapsed();
    let mut occ = store
        .occurrences(book, &c.word, seg.map(|s| s.id).unwrap_or(0), 3)
        .unwrap_or_default();
    if occ.len() < 3 && first.to_lowercase() != c.word.to_lowercase() {
        for o in store
            .occurrences(book, &first, seg.map(|s| s.id).unwrap_or(0), 3)
            .unwrap_or_default()
        {
            if occ.len() < 3 && !occ.iter().any(|x| x.id == o.id) {
                occ.push(o);
            }
        }
    }
    log::debug!("cartão: dicionário {:?}, ocorrências {:?}", t1, t0.elapsed() - t1);
    c.occurrences = occ
        .into_iter()
        .map(|o| (o.text_en, o.text_pt.unwrap_or_else(|| PENDING.into())))
        .collect();
    c
}

/// Texto PT da frase (ou dos segmentos tocados).
pub fn sentence_pt(segs: &[&SegRow]) -> (String, Vec<i64>) {
    let mut missing = Vec::new();
    let mut parts = Vec::new();
    for s in segs {
        match &s.text_pt {
            Some(t) => parts.push(t.clone()),
            None => {
                missing.push(s.id);
                parts.push(PENDING.into());
            }
        }
    }
    (parts.join(" "), missing)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn segrow(id: i64, pt: Option<&str>) -> SegRow {
        SegRow {
            id,
            page_no: 0,
            idx: id as u32,
            para: 0,
            kind: core_text::Kind::Text,
            text_en: format!("segment {id}."),
            text_pt: pt.map(Into::into),
            bbox: core_text::Rect::default(),
            spans: Vec::new(),
        }
    }

    #[test]
    fn sentence_pt_joins_translated_segments() {
        let (a, b) = (segrow(1, Some("Olá.")), segrow(2, Some("Tudo bem?")));
        let (text, missing) = sentence_pt(&[&a, &b]);
        assert_eq!(text, "Olá. Tudo bem?");
        assert!(missing.is_empty());
    }

    #[test]
    fn sentence_pt_marks_pending_segments() {
        let (a, b, c) = (segrow(1, Some("Olá.")), segrow(2, None), segrow(3, None));
        let (text, missing) = sentence_pt(&[&a, &b, &c]);
        assert_eq!(text, format!("Olá. {PENDING} {PENDING}"));
        assert_eq!(missing, vec![2, 3]);
    }

    #[test]
    fn word_card_without_lexicon_explains_and_keeps_footer() {
        let store = Store::open_memory().unwrap();
        let seg = segrow(1, Some("Frase traduzida."));
        let card = word_card(None, &store, 0, "truth,", None, Some(&seg));
        assert_eq!(card.word, "truth");
        assert_eq!(card.lemma, "truth");
        assert_eq!(card.footer_pt, "Frase traduzida.");
        assert!(card.definition.contains("dicionário ainda está sendo preparado"));
    }

    #[test]
    fn word_card_footer_is_pending_without_translation() {
        let store = Store::open_memory().unwrap();
        let seg = segrow(1, None);
        let card = word_card(None, &store, 0, "truth", None, Some(&seg));
        assert_eq!(card.footer_pt, PENDING);
    }
}
