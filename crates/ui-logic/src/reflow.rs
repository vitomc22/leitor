//! Layout e rasterização de texto (fontdue) para o modo Reflow e para os
//! "chips" de palavras do cartão de frase. Produz um bitmap cinza mais as
//! caixas de cada palavra, para reaproveitar hit-test e seleção do modo PDF.

use std::collections::HashMap;

use core_text::Rect;
use fontdue::{Font, FontSettings, Metrics};

pub fn load_font(bytes: &[u8]) -> Result<Font, &'static str> {
    Font::from_bytes(bytes, FontSettings::default())
}

/// Palavra a dispor, com referência ao segmento de origem.
#[derive(Clone, Debug)]
pub struct InWord<'a> {
    pub text: &'a str,
    pub seg: usize,
    pub start: u32,
    pub end: u32,
}

pub enum Item<'a> {
    Para(Vec<InWord<'a>>),
    /// Recorte de imagem (código, fórmula, figura), em cinza.
    Image {
        w: u32,
        h: u32,
        px: &'a [u8],
        seg: usize,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct LaidWord {
    pub rect: Rect,
    pub seg: usize,
    pub start: u32,
    pub end: u32,
}

pub struct Laid {
    pub w: u32,
    pub h: u32,
    pub px: Vec<u8>,
    pub words: Vec<LaidWord>,
    /// Caixa (em px) de cada item de imagem, por segmento.
    pub images: Vec<(usize, Rect)>,
}

pub struct Style {
    pub size: f32,
    pub line_height: f32,
    pub margin: f32,
    pub para_gap: f32,
}

struct GlyphCache<'f> {
    font: &'f Font,
    size: f32,
    map: HashMap<char, (Metrics, Vec<u8>)>,
}

impl<'f> GlyphCache<'f> {
    fn get(&mut self, c: char) -> &(Metrics, Vec<u8>) {
        let (font, size) = (self.font, self.size);
        self.map.entry(c).or_insert_with(|| font.rasterize(c, size))
    }
}

/// Largura de um texto em px.
pub fn measure(font: &Font, size: f32, text: &str) -> f32 {
    let mut w = 0.0;
    let mut prev: Option<char> = None;
    for c in text.chars() {
        if let Some(p) = prev {
            w += font.horizontal_kern(p, c, size).unwrap_or(0.0);
        }
        w += font.metrics(c, size).advance_width;
        prev = Some(c);
    }
    w
}

/// Dispõe e rasteriza. `width` em px físicos.
pub fn layout(font: &Font, st: &Style, width: u32, items: &[Item]) -> Laid {
    let lm = font.horizontal_line_metrics(st.size).expect("métricas de linha");
    let line_px = (lm.new_line_size * st.line_height).ceil();
    let space = measure(font, st.size, " ");
    let maxw = width as f32 - 2.0 * st.margin;

    // 1ª passada: posições.
    struct Placed<'a> {
        text: &'a str,
        x: f32,
        y: f32,
        w: f32,
        seg: usize,
        start: u32,
        end: u32,
    }
    let mut placed: Vec<Placed> = Vec::new();
    let mut images: Vec<(usize, Rect, u32, u32, &[u8])> = Vec::new();
    // Margem vertical não acompanha a lateral (coluna centrada em telas largas).
    let vmargin = st.margin.min(st.size * 1.6);
    let mut y = vmargin;
    for it in items {
        match it {
            Item::Para(words) => {
                let mut x = 0.0f32;
                let mut line_has = false;
                for w in words {
                    let ww = measure(font, st.size, w.text);
                    if line_has && x + ww > maxw {
                        y += line_px;
                        x = 0.0;
                    }
                    placed.push(Placed {
                        text: w.text,
                        x: st.margin + x,
                        y,
                        w: ww,
                        seg: w.seg,
                        start: w.start,
                        end: w.end,
                    });
                    x += ww + space;
                    line_has = true;
                }
                if line_has {
                    y += line_px;
                }
                y += st.para_gap;
            }
            Item::Image { w, h, px, seg } => {
                let scale = (maxw / *w as f32).min(1.5);
                let dw = (*w as f32 * scale).round();
                let dh = (*h as f32 * scale).round();
                images.push((*seg, Rect::new(st.margin, y, st.margin + dw, y + dh), *w, *h, px));
                y += dh + st.para_gap;
            }
        }
    }
    let h = (y + vmargin).ceil().max(1.0) as u32;
    let mut px = vec![255u8; (width * h) as usize];

    // Imagens (vizinho mais próximo).
    for (_, r, iw, ih, src) in &images {
        let (dw, dh) = (r.w() as u32, r.h() as u32);
        for dy in 0..dh {
            let sy = (dy * ih / dh.max(1)).min(ih - 1);
            let row = (r.y0 as u32 + dy) * width;
            for dx in 0..dw {
                let sx = (dx * iw / dw.max(1)).min(iw - 1);
                let x = r.x0 as u32 + dx;
                if x < width && r.y0 as u32 + dy < h {
                    px[(row + x) as usize] = src[(sy * iw + sx) as usize];
                }
            }
        }
    }

    // Texto.
    let mut cache = GlyphCache {
        font,
        size: st.size,
        map: HashMap::new(),
    };
    let mut words = Vec::with_capacity(placed.len());
    for p in &placed {
        let base = p.y + lm.ascent;
        let mut x = p.x;
        let mut prev: Option<char> = None;
        for c in p.text.chars() {
            if let Some(pc) = prev {
                x += font.horizontal_kern(pc, c, st.size).unwrap_or(0.0);
            }
            let (m, bmp) = cache.get(c);
            let gx = (x + m.xmin as f32).round() as i32;
            let gy = (base - m.height as f32 - m.ymin as f32).round() as i32;
            for row in 0..m.height {
                let yy = gy + row as i32;
                if yy < 0 || yy >= h as i32 {
                    continue;
                }
                for col in 0..m.width {
                    let xx = gx + col as i32;
                    if xx < 0 || xx >= width as i32 {
                        continue;
                    }
                    let cov = bmp[row * m.width + col];
                    let i = (yy as u32 * width + xx as u32) as usize;
                    let v = 255 - cov;
                    if v < px[i] {
                        px[i] = v;
                    }
                }
            }
            x += m.advance_width;
            prev = Some(c);
        }
        words.push(LaidWord {
            rect: Rect::new(p.x, p.y, p.x + p.w, p.y + line_px),
            seg: p.seg,
            start: p.start,
            end: p.end,
        });
    }
    Laid {
        w: width,
        h,
        px,
        words,
        images: images.into_iter().map(|(s, r, ..)| (s, r)).collect(),
    }
}

/// Posições (x, y, largura) de "chips" de palavras com quebra de linha.
pub fn chips(font: &Font, size: f32, words: &[&str], width: f32, pad: f32, gap: f32, row_h: f32) -> (Vec<(f32, f32, f32)>, f32) {
    let mut out = Vec::new();
    let (mut x, mut y) = (0.0f32, 0.0f32);
    for w in words {
        let cw = measure(font, size, w) + 2.0 * pad;
        if x > 0.0 && x + cw > width {
            x = 0.0;
            y += row_h + gap;
        }
        out.push((x, y, cw));
        x += cw + gap;
    }
    let h = if words.is_empty() { 0.0 } else { y + row_h };
    (out, h)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn font() -> Font {
        load_font(include_bytes!("../../../android/app/src/main/res/font/literata_regular.ttf")).unwrap()
    }

    fn words(t: &str) -> Vec<InWord<'_>> {
        let mut v = Vec::new();
        let mut off = 0;
        for w in t.split(' ') {
            v.push(InWord {
                text: w,
                seg: 0,
                start: off as u32,
                end: (off + w.len()) as u32,
            });
            off += w.len() + 1;
        }
        v
    }

    #[test]
    fn wraps_and_boxes_are_inside() {
        let f = font();
        let st = Style {
            size: 24.0,
            line_height: 1.4,
            margin: 16.0,
            para_gap: 10.0,
        };
        let t = "The quick brown fox jumps over the lazy dog and keeps running far away";
        let l = layout(&f, &st, 300, &[Item::Para(words(t))]);
        assert_eq!(l.words.len(), 14);
        let lines: std::collections::BTreeSet<i32> = l.words.iter().map(|w| w.rect.y0 as i32).collect();
        assert!(lines.len() >= 3, "deveria quebrar em várias linhas");
        for w in &l.words {
            assert!(w.rect.x1 <= 300.0 - 16.0 + 0.5, "{w:?}");
        }
        // Há tinta dentro da caixa da primeira palavra.
        let r = l.words[0].rect;
        let mut ink = 0;
        for y in r.y0 as u32..r.y1 as u32 {
            for x in r.x0 as u32..r.x1 as u32 {
                if l.px[(y * l.w + x) as usize] < 128 {
                    ink += 1;
                }
            }
        }
        assert!(ink > 50);
    }

    #[test]
    fn image_items_are_placed() {
        let f = font();
        let st = Style {
            size: 20.0,
            line_height: 1.4,
            margin: 10.0,
            para_gap: 8.0,
        };
        let img = vec![0u8; 100 * 20];
        let l = layout(
            &f,
            &st,
            220,
            &[
                Item::Para(words("Above")),
                Item::Image {
                    w: 100,
                    h: 20,
                    px: &img,
                    seg: 3,
                },
            ],
        );
        assert_eq!(l.images.len(), 1);
        let r = l.images[0].1;
        assert!(r.y0 > l.words[0].rect.y1 - 1.0);
        assert_eq!(l.px[((r.y0 as u32 + 2) * l.w + r.x0 as u32 + 2) as usize], 0);
    }

    #[test]
    fn chips_wrap() {
        let f = font();
        let (pos, h) = chips(&f, 20.0, &["alpha", "beta", "gamma", "delta", "epsilon"], 200.0, 8.0, 6.0, 44.0);
        assert_eq!(pos.len(), 5);
        assert!(h > 44.0);
        assert!(pos.iter().all(|p| p.0 + p.2 <= 200.0 || p.0 == 0.0));
    }
}
