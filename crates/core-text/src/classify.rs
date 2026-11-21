//! Classificação de blocos (texto, código, matemática) e qualidade do texto extraído.

use crate::words::Word;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Text,
    Code,
    Math,
    Figure,
}

impl Kind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Kind::Text => "text",
            Kind::Code => "code",
            Kind::Math => "math",
            Kind::Figure => "figure",
        }
    }
    pub fn parse(s: &str) -> Kind {
        match s {
            "code" => Kind::Code,
            "math" => Kind::Math,
            "figure" => Kind::Figure,
            _ => Kind::Text,
        }
    }
}

pub fn is_math_char(c: char) -> bool {
    matches!(c, '=' | '+' | '^' | '_' | '<' | '>' | '|' | '~' | '*' | '/')
        || ('\u{0391}'..='\u{03C9}').contains(&c)
        || ('\u{2200}'..='\u{22FF}').contains(&c)
        || ('\u{2190}'..='\u{21FF}').contains(&c)
        || ('\u{27C0}'..='\u{27EF}').contains(&c)
        || ('\u{2A00}'..='\u{2AFF}').contains(&c)
        || ('\u{1D400}'..='\u{1D7FF}').contains(&c)
        || matches!(c, '±' | '×' | '÷' | '√' | '∞' | '′' | '″' | '·' | '°')
}

const CODE_PUNCT: &[char] = &[
    '{', '}', ';', '(', ')', '[', ']', '=', '<', '>', '#', '$', '&', '|', '\\', '/', '*', '_', ':', '"', '\'',
];

fn is_wordlike(t: &str) -> bool {
    let core: &str = t.trim_matches(|c: char| !c.is_alphanumeric());
    core.chars().count() >= 3
        && core.chars().all(|c| c.is_alphabetic() || c == '\'' || c == '-')
        && core.chars().any(|c| "aeiouyAEIOUY".contains(c))
}

/// Classifica um bloco a partir das palavras.
pub fn classify_block<'a>(words: impl Iterator<Item = &'a Word>) -> Kind {
    let (mut n, mut mono, mut chars, mut math, mut punct, mut wordlike) = (0usize, 0usize, 0usize, 0usize, 0usize, 0usize);
    let mut strong_math = 0usize;
    for w in words {
        n += 1;
        if w.mono {
            mono += 1;
        }
        if is_wordlike(&w.text) {
            wordlike += 1;
        }
        for c in w.text.chars() {
            chars += 1;
            if is_math_char(c) {
                math += 1;
                if !c.is_ascii() {
                    strong_math += 1;
                }
            }
            if CODE_PUNCT.contains(&c) {
                punct += 1;
            }
        }
    }
    if n == 0 {
        return Kind::Text;
    }
    let wl = wordlike as f32 / n as f32;
    if mono as f32 / n as f32 >= 0.6 {
        return Kind::Code;
    }
    let r = |x: usize| x as f32 / chars.max(1) as f32;
    if strong_math > 0 && r(math) >= 0.12 && wl < 0.5 {
        return Kind::Math;
    }
    if r(punct) >= 0.18 && wl < 0.45 && n >= 3 {
        return Kind::Code;
    }
    if r(math) >= 0.2 && wl < 0.3 {
        return Kind::Math;
    }
    Kind::Text
}

/// O texto extraído de uma página parece válido? Detecta fontes sem
/// ToUnicode (lixo, PUA, U+FFFD) e páginas sem texto útil.
pub fn text_is_valid(words: &[Word]) -> bool {
    let mut chars = 0usize;
    let mut bad = 0usize;
    let mut letters = 0usize;
    for w in words {
        for c in w.text.chars() {
            chars += 1;
            if c == '\u{FFFD}' || ('\u{E000}'..='\u{F8FF}').contains(&c) || c.is_control() {
                bad += 1;
            }
            if c.is_alphabetic() {
                letters += 1;
            }
        }
    }
    if chars < 20 {
        return chars > 0 && bad == 0;
    }
    if bad as f32 / chars as f32 > 0.05 {
        return false;
    }
    if (letters as f32) / (chars as f32) < 0.4 {
        return false;
    }
    let wl = words.iter().filter(|w| is_wordlike(&w.text)).count();
    // Texto latino legítimo tem bastantes palavras com vogais.
    wl as f32 / words.len().max(1) as f32 >= 0.25
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::Rect;
    fn ws(t: &str) -> Vec<Word> {
        t.split_whitespace().map(|s| Word::new(s, Rect::default(), 10.0)).collect()
    }
    #[test]
    fn prose_is_text() {
        assert_eq!(
            classify_block(ws("The quick brown fox jumps over the lazy dog.").iter()),
            Kind::Text
        );
    }
    #[test]
    fn symbols_are_code() {
        assert_eq!(classify_block(ws("if (x[i] == 0) { y = f(x); }").iter()), Kind::Code);
    }
    #[test]
    fn formula_is_math() {
        assert_eq!(classify_block(ws("∑ x_i = ∫ f(x) dx ≤ α").iter()), Kind::Math);
    }
    #[test]
    fn garbage_detection() {
        assert!(text_is_valid(&ws(
            "This is a perfectly normal sentence with words in it, written by a human being."
        )));
        assert!(!text_is_valid(&ws("\u{E001}\u{E002}\u{E003} \u{E004}\u{E005} \u{E006}\u{E007}\u{E008}\u{E009} \u{E00A}\u{E00B}\u{E00C} \u{E00D}\u{E00E}\u{E00F}\u{E010}\u{E011}\u{E012}")));
        assert!(!text_is_valid(&ws("#$%&' ()*+ ,-./ 0123 4567 89:; <=>? @!#$ %^&*")));
        assert!(!text_is_valid(&ws("Xkq Zrtp Bcdfg Hjklm Npqrs Tvwxz Bcdfgh Jklmnp Qrstv Wxzbc")));
    }
}
