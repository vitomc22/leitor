//! Página do PDF → segmentos (usa core-text).

use core_text::{build_words, layout_page, text_is_valid, LayoutOpts, Rect, Segment};

use crate::PageText;

pub struct Analysis {
    pub segments: Vec<Segment>,
    pub valid_text: bool,
    pub has_figures: bool,
}

/// Analisa o texto extraído. Imagens que cobrem quase a página inteira são
/// tratadas como digitalização (não como figura).
pub fn analyze(pt: &PageText, opts: &LayoutOpts) -> Analysis {
    let area = pt.width * pt.height;
    let figures: Vec<Rect> = pt.figures.iter().copied().filter(|f| f.w() * f.h() < 0.7 * area).collect();
    let scan_like = pt.figures.iter().any(|f| f.w() * f.h() >= 0.7 * area);
    let words = build_words(&pt.chars);
    let valid = !words.is_empty() && text_is_valid(&words);
    let segments = if valid { layout_page(words, &figures, opts) } else { Vec::new() };
    Analysis {
        segments,
        valid_text: valid && !(scan_like && pt.chars.len() < 20),
        has_figures: !figures.is_empty(),
    }
}
