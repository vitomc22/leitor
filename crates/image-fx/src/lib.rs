//! Filtros para tela de baixo contraste, sobre bitmaps em escala de cinza.
//! Loops simples sobre fatias para o compilador vetorizar (NEON no ARM).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Contrast {
    Normal,
    Strong,
    Max,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Theme {
    /// Preto no branco.
    Paper,
    /// Sépia de alto contraste.
    Sepia,
    /// Branco no preto.
    Inverted,
    /// Noturno "Lumina": texto claro e frio sobre grafite.
    Night,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fx {
    pub contrast: Contrast,
    pub thicken: bool,
    /// Leva o papel (fundo) para branco puro.
    pub whiten: bool,
    pub theme: Theme,
}

impl Default for Fx {
    fn default() -> Self {
        Fx {
            contrast: Contrast::Normal,
            thicken: false,
            whiten: false,
            theme: Theme::Paper,
        }
    }
}

/// Nível do papel estimado pelo histograma (moda na metade clara).
pub fn paper_level(px: &[u8]) -> u8 {
    let mut h = [0u32; 256];
    for &p in px {
        h[p as usize] += 1;
    }
    let mut best = 255usize;
    for i in 128..256 {
        if h[i] > h[best] {
            best = i;
        }
    }
    best as u8
}

/// Monta a LUT combinada: (clarear fundo) → contraste → gamma.
pub fn build_lut(contrast: Contrast, whiten_from: Option<u8>) -> [u8; 256] {
    let (gamma, k) = match contrast {
        Contrast::Normal => (1.0f32, 1.0f32),
        Contrast::Strong => (1.6, 1.35),
        Contrast::Max => (2.4, 1.8),
    };
    let mut lut = [0u8; 256];
    for (i, v) in lut.iter_mut().enumerate() {
        let mut x = i as f32 / 255.0;
        if let Some(w) = whiten_from {
            // Estica [0, w] para [0, 1]: tudo ≥ w vira branco puro.
            let w = (w as f32 / 255.0).max(0.05);
            x = (x / w).min(1.0);
        }
        // Contraste em torno de 0.5 e gamma escurecendo meios-tons.
        x = ((x - 0.5) * k + 0.5).clamp(0.0, 1.0);
        x = x.powf(gamma);
        *v = (x * 255.0 + 0.5) as u8;
    }
    lut
}

pub fn apply_lut(px: &mut [u8], lut: &[u8; 256]) {
    for p in px.iter_mut() {
        *p = lut[*p as usize];
    }
}

/// Filtro mínimo 3×3 (dilata a tinta escura), separável.
pub fn thicken(px: &mut [u8], w: usize, h: usize) {
    if w < 3 || h < 3 {
        return;
    }
    let mut tmp = vec![0u8; px.len()];
    for y in 0..h {
        let row = &px[y * w..(y + 1) * w];
        let out = &mut tmp[y * w..(y + 1) * w];
        out[0] = row[0].min(row[1]);
        for x in 1..w - 1 {
            out[x] = row[x - 1].min(row[x]).min(row[x + 1]);
        }
        out[w - 1] = row[w - 2].min(row[w - 1]);
    }
    px[..w].copy_from_slice(&tmp[..w]);
    for x in 0..w {
        px[x] = tmp[x].min(tmp[w + x]);
    }
    for y in 1..h - 1 {
        let (a, rest) = tmp[(y - 1) * w..].split_at(w);
        let (b, c) = rest.split_at(w);
        let out = &mut px[y * w..(y + 1) * w];
        for x in 0..w {
            out[x] = a[x].min(b[x]).min(c[x]);
        }
    }
    let y = h - 1;
    for x in 0..w {
        px[y * w + x] = tmp[(y - 1) * w + x].min(tmp[y * w + x]);
    }
}

/// Aplica os filtros de legibilidade.
pub fn apply(px: &mut [u8], w: usize, h: usize, fx: &Fx) {
    let whiten = if fx.whiten {
        Some(paper_level(px).saturating_sub(18))
    } else {
        None
    };
    if fx.contrast != Contrast::Normal || whiten.is_some() {
        let lut = build_lut(fx.contrast, whiten);
        apply_lut(px, &lut);
    }
    if fx.thicken {
        thicken(px, w, h);
    }
}

/// Converte para RGBA aplicando o tema.
pub fn to_rgba(px: &[u8], theme: Theme, out: &mut Vec<u8>) {
    out.clear();
    out.reserve(px.len() * 4);
    let (ink, paper): ([f32; 3], [f32; 3]) = match theme {
        Theme::Paper => ([0.0; 3], [255.0; 3]),
        Theme::Sepia => ([38.0, 22.0, 8.0], [246.0, 236.0, 210.0]),
        Theme::Inverted => ([255.0; 3], [0.0; 3]),
        Theme::Night => ([205.0, 207.0, 213.0], [12.0, 15.0, 19.0]),
    };
    let mut lut = [[0u8; 4]; 256];
    for (i, e) in lut.iter_mut().enumerate() {
        let t = i as f32 / 255.0;
        for c in 0..3 {
            e[c] = (ink[c] + (paper[c] - ink[c]) * t + 0.5) as u8;
        }
        e[3] = 255;
    }
    for &p in px {
        out.extend_from_slice(&lut[p as usize]);
    }
}

/// Caixa do conteúdo (pixels mais escuros que `thresh`), ignorando ruído:
/// linhas/colunas precisam de ao menos 0,2% de pixels escuros.
pub fn content_bbox(px: &[u8], w: usize, h: usize, thresh: u8) -> Option<(usize, usize, usize, usize)> {
    let mut rows = vec![0u32; h];
    let mut cols = vec![0u32; w];
    for y in 0..h {
        let row = &px[y * w..(y + 1) * w];
        let mut n = 0u32;
        for (x, &p) in row.iter().enumerate() {
            let d = (p < thresh) as u32;
            n += d;
            cols[x] += d;
        }
        rows[y] = n;
    }
    let rmin = (w as u32 / 500).max(1);
    let cmin = (h as u32 / 500).max(1);
    let y0 = rows.iter().position(|&n| n >= rmin)?;
    let y1 = rows.iter().rposition(|&n| n >= rmin)?;
    let x0 = cols.iter().position(|&n| n >= cmin)?;
    let x1 = cols.iter().rposition(|&n| n >= cmin)?;
    Some((x0, y0, x1 + 1, y1 + 1))
}

/// Mediana por coordenada de várias caixas normalizadas (0..1), para o
/// recorte não "pular" entre páginas.
pub fn median_box(boxes: &[[f32; 4]]) -> Option<[f32; 4]> {
    if boxes.is_empty() {
        return None;
    }
    let mut out = [0f32; 4];
    for (i, o) in out.iter_mut().enumerate() {
        let mut v: Vec<f32> = boxes.iter().map(|b| b[i]).collect();
        v.sort_by(|a, b| a.partial_cmp(b).unwrap());
        *o = v[v.len() / 2];
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lut_normal_is_identity() {
        let l = build_lut(Contrast::Normal, None);
        assert!(l.iter().enumerate().all(|(i, &v)| v as usize == i));
    }

    #[test]
    fn whiten_pushes_paper_to_white() {
        let mut px = vec![210u8; 100];
        px[5] = 40;
        apply(
            &mut px,
            10,
            10,
            &Fx {
                whiten: true,
                ..Fx::default()
            },
        );
        assert_eq!(px[0], 255);
        assert!(px[5] < 60);
    }

    #[test]
    fn stronger_contrast_darkens_midtones() {
        let n = build_lut(Contrast::Normal, None)[128];
        let s = build_lut(Contrast::Strong, None)[128];
        let m = build_lut(Contrast::Max, None)[128];
        assert!(m < s && s < n);
    }

    #[test]
    fn thicken_dilates_dark_pixel() {
        let mut px = vec![255u8; 25];
        px[12] = 0;
        thicken(&mut px, 5, 5);
        let dark = px.iter().filter(|&&p| p == 0).count();
        assert_eq!(dark, 9);
        assert_eq!(px[0], 255);
    }

    #[test]
    fn bbox_ignores_specks() {
        let (w, h) = (1000, 1000);
        let mut px = vec![255u8; w * h];
        for y in 100..900 {
            for x in 150..850 {
                if (x + y) % 3 == 0 {
                    px[y * w + x] = 0;
                }
            }
        }
        px[5 * w + 5] = 0; // sujeira isolada
        assert_eq!(content_bbox(&px, w, h, 200), Some((150, 100, 850, 900)));
    }

    #[test]
    fn median_is_robust() {
        let b = [[0.1, 0.1, 0.9, 0.9], [0.12, 0.1, 0.88, 0.9], [0.5, 0.5, 0.6, 0.6]];
        assert_eq!(median_box(&b).unwrap(), [0.12, 0.1, 0.88, 0.9]);
    }

    #[test]
    fn themes() {
        let mut out = Vec::new();
        to_rgba(&[0, 255], Theme::Inverted, &mut out);
        assert_eq!(out, vec![255, 255, 255, 255, 0, 0, 0, 255]);
    }
}
