//! Segmentação de frases: UAX#29 + exceções (abreviações, iniciais, números).

use unicode_segmentation::UnicodeSegmentation;

const ABBREV: &[&str] = &[
    "mr", "mrs", "ms", "dr", "prof", "st", "jr", "sr", "fig", "figs", "eq", "eqs", "no", "nos", "vol", "vols", "ch", "chap", "sec", "sect",
    "ref", "refs", "tab", "cf", "e.g", "i.e", "vs", "al", "approx", "dept", "ed", "eds", "p", "pp", "art", "gen", "gov", "lt", "col",
    "capt", "sgt", "rev", "hon", "mt", "ft", "ave", "jan", "feb", "mar", "apr", "jun", "jul", "aug", "sep", "sept", "oct", "nov", "dec",
    "ex", "viz", "resp", "corp",
];

/// Último token "palavra" antes do ponto final do trecho.
fn last_token(s: &str) -> &str {
    let t = s.trim_end();
    let t = t.trim_end_matches(['"', '\'', ')', ']']);
    let t = t.strip_suffix('.').unwrap_or(t);
    let start = t
        .rfind(|c: char| c.is_whitespace() || c == '(' || c == '"' || c == '[')
        .map(|i| i + 1)
        .unwrap_or(0);
    &t[start..]
}

fn should_merge(prev: &str, next: &str) -> bool {
    let p = prev.trim_end();
    // Continuação em minúscula nunca começa frase nova ("\"Is it?\" she asked").
    if next.trim_start().chars().next().map(|c| c.is_lowercase()).unwrap_or(false) {
        return true;
    }
    if !p.ends_with('.') {
        return false;
    }
    let tok = last_token(p);
    let low = tok.to_lowercase();
    if ABBREV.contains(&low.as_str()) {
        return true;
    }
    // Inicial: "J. R. Tolkien"
    if tok.chars().count() == 1 && tok.chars().all(|c| c.is_uppercase()) {
        return true;
    }
    // Próximo trecho começa com dígito ou minúscula (ex.: "Fig. 3", "approx. ten").
    let n = next.trim_start();
    if let Some(c) = n.chars().next() {
        if c.is_lowercase() || (c.is_ascii_digit() && tok.chars().all(|c| c.is_alphabetic()) && tok.len() <= 5) {
            return true;
        }
    }
    false
}

/// Intervalos de bytes `[início, fim)` de cada frase, sem espaços nas bordas.
pub fn split_sentences(text: &str) -> Vec<(usize, usize)> {
    let raw: Vec<(usize, &str)> = text.split_sentence_bound_indices().collect();
    let mut out: Vec<(usize, usize)> = Vec::new();
    for (i, s) in raw {
        let e = i + s.len();
        if let Some(last) = out.last_mut() {
            if should_merge(&text[last.0..last.1], s) {
                last.1 = e;
                continue;
            }
        }
        out.push((i, e));
    }
    out.into_iter()
        .filter_map(|(s, e)| {
            let seg = &text[s..e];
            let lead = seg.len() - seg.trim_start().len();
            let t = seg.trim();
            if t.is_empty() {
                None
            } else {
                Some((s + lead, s + lead + t.len()))
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sents(t: &str) -> Vec<&str> {
        split_sentences(t).into_iter().map(|(s, e)| &t[s..e]).collect()
    }
    #[test]
    fn basic() {
        assert_eq!(sents("One. Two! Three?"), ["One.", "Two!", "Three?"]);
    }
    #[test]
    fn abbreviations() {
        assert_eq!(
            sents("Dr. Smith came. See Fig. 3 for details."),
            ["Dr. Smith came.", "See Fig. 3 for details."]
        );
        assert_eq!(sents("Use tools, e.g. Rust. Then stop."), ["Use tools, e.g. Rust.", "Then stop."]);
        assert_eq!(
            sents("As noted by Smith et al. The result holds."),
            ["As noted by Smith et al. The result holds."]
        );
    }
    #[test]
    fn initials_and_numbers() {
        assert_eq!(
            sents("J. R. R. Tolkien wrote it. Pi is 3.14 roughly."),
            ["J. R. R. Tolkien wrote it.", "Pi is 3.14 roughly."]
        );
    }
    #[test]
    fn quotes() {
        assert_eq!(sents("\"Is it?\" she asked. Yes."), ["\"Is it?\" she asked.", "Yes."]);
    }
}
