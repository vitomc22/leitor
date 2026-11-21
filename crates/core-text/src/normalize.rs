//! Normalização de caracteres: ligaduras, aspas, espaços e hífens.

/// Expande um caractere em zero ou mais caracteres normalizados.
/// Retorna `None` se o caractere deve ser mantido como está.
pub fn expand(c: char) -> Option<&'static str> {
    Some(match c {
        '\u{FB00}' => "ff",
        '\u{FB01}' => "fi",
        '\u{FB02}' => "fl",
        '\u{FB03}' => "ffi",
        '\u{FB04}' => "ffl",
        '\u{FB05}' | '\u{FB06}' => "st",
        '\u{0132}' => "IJ",
        '\u{0133}' => "ij",
        '\u{2018}' | '\u{2019}' | '\u{201B}' | '\u{2032}' | '\u{00B4}' | '\u{0060}' => "'",
        '\u{201C}' | '\u{201D}' | '\u{201F}' | '\u{2033}' | '\u{00AB}' | '\u{00BB}' => "\"",
        // U+0002: pdfium marca assim o hífen de quebra no fim da linha.
        '\u{0002}' | '\u{2010}' | '\u{2011}' | '\u{00AD}' => "-",
        '\u{00A0}' | '\u{2000}'..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}' => " ",
        '\u{200B}' | '\u{200C}' | '\u{200D}' | '\u{FEFF}' => "",
        '\u{2024}' => ".",
        '\u{2026}' => "...",
        _ => return None,
    })
}

/// Normaliza uma string inteira (útil para testes e para texto vindo de OCR).
pub fn normalize_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match expand(c) {
            Some(e) => out.push_str(e),
            None => out.push(c),
        }
    }
    out
}

/// Caractere de controle/sem significado que deve ser descartado.
pub fn is_junk(c: char) -> bool {
    (c.is_control() && c != '\n' && c != '\t') || c == '\u{FFFE}' || c == '\u{FFFF}'
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ligatures_and_quotes() {
        assert_eq!(normalize_str("\u{FB01}nal o\u{FB03}ce"), "final office");
        assert_eq!(normalize_str("\u{201C}don\u{2019}t\u{201D}"), "\"don't\"");
        assert_eq!(normalize_str("a\u{00A0}b\u{200B}c"), "a bc");
        assert_eq!(normalize_str("co\u{2010}op"), "co-op");
        assert_eq!(normalize_str("inter\u{2}"), "inter-");
    }
}
