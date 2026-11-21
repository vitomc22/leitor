//! Caracteres crus (com bbox) → palavras.

use crate::geom::Rect;
use crate::normalize;

/// Caractere extraído do PDF (ou do OCR).
#[derive(Clone, Debug)]
pub struct RawChar {
    pub c: char,
    pub bbox: Rect,
    /// Tamanho da fonte em pontos (0 se desconhecido).
    pub size: f32,
    /// Fonte monoespaçada.
    pub mono: bool,
}

impl RawChar {
    pub fn new(c: char, bbox: Rect, size: f32, mono: bool) -> Self {
        RawChar { c, bbox, size, mono }
    }
}

/// Palavra: texto normalizado + caixas (mais de uma quando dehifenizada).
#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    pub text: String,
    pub bbox: Rect,
    /// Caixas originais (1, ou 2+ quando a palavra foi juntada entre linhas).
    pub boxes: Vec<Rect>,
    pub size: f32,
    pub mono: bool,
}

impl Word {
    pub fn new(text: &str, bbox: Rect, size: f32) -> Self {
        Word {
            text: text.to_string(),
            bbox,
            boxes: vec![bbox],
            size,
            mono: false,
        }
    }
}

fn eff_size(c: &RawChar) -> f32 {
    if c.size > 0.5 {
        c.size
    } else {
        c.bbox.h().max(1.0)
    }
}

/// Agrupa caracteres (na ordem do fluxo de conteúdo) em palavras.
///
/// Quebra em espaço, em lacunas horizontais grandes, em mudança de linha base e
/// quando x retrocede. Ligaduras são expandidas dividindo a caixa.
pub fn build_words(chars: &[RawChar]) -> Vec<Word> {
    let mut words = Vec::new();
    let mut cur = String::new();
    let mut cur_box: Option<Rect> = None;
    let mut cur_size = 0.0f32;
    let mut mono_n = 0usize;
    let mut n = 0usize;
    let mut last: Option<(Rect, f32)> = None;

    let flush =
        |cur: &mut String, cur_box: &mut Option<Rect>, cur_size: &mut f32, mono_n: &mut usize, n: &mut usize, words: &mut Vec<Word>| {
            let t = cur.trim();
            if !t.is_empty() {
                if let Some(b) = *cur_box {
                    words.push(Word {
                        text: t.to_string(),
                        bbox: b,
                        boxes: vec![b],
                        size: *cur_size,
                        mono: *mono_n * 2 > *n,
                    });
                }
            }
            cur.clear();
            *cur_box = None;
            *cur_size = 0.0;
            *mono_n = 0;
            *n = 0;
        };

    for ch in chars {
        let expanded_opt = normalize::expand(ch.c);
        if expanded_opt.is_none() && normalize::is_junk(ch.c) {
            continue;
        }
        let expanded: Vec<char> = match expanded_opt {
            Some(s) => s.chars().collect(),
            None => vec![ch.c],
        };
        if expanded.is_empty() {
            continue;
        }
        if expanded.iter().all(|c| c.is_whitespace()) {
            flush(&mut cur, &mut cur_box, &mut cur_size, &mut mono_n, &mut n, &mut words);
            last = None;
            continue;
        }
        // Caixa degenerada (alguns PDFs dão largura 0): não usa para lacunas.
        let size = eff_size(ch);
        if let Some((lb, ls)) = last {
            let s = size.max(ls);
            let same_line = (ch.bbox.cy() - lb.cy()).abs() < 0.5 * s.max(lb.h()).max(ch.bbox.h());
            let gap = ch.bbox.x0 - lb.x1;
            let backwards = ch.bbox.x0 < lb.x0 - 0.3 * s;
            if !same_line || gap > 0.25 * s || backwards {
                flush(&mut cur, &mut cur_box, &mut cur_size, &mut mono_n, &mut n, &mut words);
            }
        }
        // Divide a caixa entre os caracteres expandidos (ligaduras).
        let k = expanded.len() as f32;
        for (i, c) in expanded.iter().enumerate() {
            let w = ch.bbox.w() / k;
            let b = Rect::new(ch.bbox.x0 + w * i as f32, ch.bbox.y0, ch.bbox.x0 + w * (i as f32 + 1.0), ch.bbox.y1);
            cur.push(*c);
            cur_box = Some(match cur_box {
                None => b,
                Some(a) => a.union(&b),
            });
        }
        cur_size = cur_size.max(size);
        n += 1;
        if ch.mono {
            mono_n += 1;
        }
        last = Some((ch.bbox, size));
    }
    flush(&mut cur, &mut cur_box, &mut cur_size, &mut mono_n, &mut n, &mut words);
    words
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Gera caracteres para uma linha de texto com largura fixa por caractere.
    pub fn line_chars(text: &str, x: f32, y: f32, size: f32) -> Vec<RawChar> {
        let cw = size * 0.5;
        let mut out = Vec::new();
        let mut cx = x;
        for c in text.chars() {
            out.push(RawChar::new(c, Rect::new(cx, y, cx + cw, y + size), size, false));
            cx += cw;
        }
        out
    }

    #[test]
    fn splits_on_spaces() {
        let w = build_words(&line_chars("hello big world", 0.0, 0.0, 10.0));
        let t: Vec<_> = w.iter().map(|w| w.text.as_str()).collect();
        assert_eq!(t, ["hello", "big", "world"]);
        assert!(w[1].bbox.x0 > w[0].bbox.x1);
    }

    #[test]
    fn splits_on_gap_without_space_char() {
        let mut c = line_chars("ab", 0.0, 0.0, 10.0);
        c.extend(line_chars("cd", 30.0, 0.0, 10.0));
        let w = build_words(&c);
        assert_eq!(w.len(), 2);
    }

    #[test]
    fn ligature_expanded_and_box_split() {
        let c = vec![
            RawChar::new('\u{FB01}', Rect::new(0.0, 0.0, 10.0, 10.0), 10.0, false),
            RawChar::new('n', Rect::new(10.0, 0.0, 15.0, 10.0), 10.0, false),
        ];
        let w = build_words(&c);
        assert_eq!(w[0].text, "fin");
        assert_eq!(w[0].bbox, Rect::new(0.0, 0.0, 15.0, 10.0));
    }

    #[test]
    fn splits_on_line_change() {
        let mut c = line_chars("end", 0.0, 0.0, 10.0);
        c.extend(line_chars("start", 0.0, 14.0, 10.0));
        let w = build_words(&c);
        assert_eq!(w.len(), 2);
    }

    #[test]
    fn mono_flag() {
        let mut c = line_chars("let", 0.0, 0.0, 10.0);
        for x in &mut c {
            x.mono = true;
        }
        assert!(build_words(&c)[0].mono);
    }
}
