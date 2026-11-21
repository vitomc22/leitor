//! Palavras → blocos (XY-cut) → linhas → parágrafos → segmentos (frases).

use crate::classify::{classify_block, Kind};
use crate::geom::{median, Rect};
use crate::sentences::split_sentences;
use crate::words::Word;

/// Trecho de uma palavra dentro do texto de um segmento (offsets em bytes).
/// Uma palavra dehifenizada gera dois `Span` com o mesmo intervalo.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Span {
    pub start: u32,
    pub end: u32,
    pub bbox: Rect,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Segment {
    pub kind: Kind,
    /// Índice do parágrafo na página.
    pub para: u32,
    pub text: String,
    pub bbox: Rect,
    pub spans: Vec<Span>,
}

impl Segment {
    /// Palavra (intervalo de bytes) que contém o offset dado.
    pub fn word_at(&self, off: u32) -> Option<&Span> {
        self.spans.iter().find(|s| off >= s.start && off < s.end)
    }
}

#[derive(Default)]
pub struct LayoutOpts<'a> {
    /// Dicionário opcional, usado para decidir se o hífen no fim de linha é
    /// de composição ("well-known") ou de quebra ("inter-national").
    pub is_word: Option<&'a dyn Fn(&str) -> bool>,
}

#[derive(Clone, Debug)]
struct Line {
    words: Vec<Word>,
    bbox: Rect,
    size: f32,
}

/// Monta segmentos de uma página.
pub fn layout_page(words: Vec<Word>, figures: &[Rect], opts: &LayoutOpts) -> Vec<Segment> {
    let words = merge_drop_caps(words);
    // Palavras dentro de figuras viram parte da figura.
    let mut fig_words: Vec<Vec<Word>> = vec![Vec::new(); figures.len()];
    let mut free = Vec::with_capacity(words.len());
    for w in words {
        match figures.iter().position(|f| f.contains(w.bbox.cx(), w.bbox.cy())) {
            Some(i) => fig_words[i].push(w),
            None => free.push(w),
        }
    }

    let mut sizes: Vec<f32> = free.iter().map(|w| w.size.max(w.bbox.h() * 0.8)).collect();
    let med = if sizes.is_empty() { 10.0 } else { median(&mut sizes).max(1.0) };

    // Átomos: palavras livres + figuras.
    let mut rects: Vec<Rect> = free.iter().map(|w| w.bbox).collect();
    let nwords = rects.len();
    rects.extend(figures.iter().copied());
    let items: Vec<usize> = (0..rects.len()).collect();
    let mut leaves = Vec::new();
    xycut(&items, &rects, med, &mut leaves, 0);

    let mut segs = Vec::new();
    let mut para = 0u32;
    let mut free_opt: Vec<Option<Word>> = free.into_iter().map(Some).collect();
    for leaf in leaves {
        let (figs, ws): (Vec<usize>, Vec<usize>) = leaf.into_iter().partition(|&i| i >= nwords);
        for fi in figs {
            let f = fi - nwords;
            let mut fw = std::mem::take(&mut fig_words[f]);
            fw.sort_by(|a, b| cmp_f(a.bbox.cy(), b.bbox.cy()).then(cmp_f(a.bbox.x0, b.bbox.x0)));
            let (text, spans) = join_words(&fw, " ");
            segs.push(Segment {
                kind: Kind::Figure,
                para,
                text,
                bbox: figures[f],
                spans,
            });
            para += 1;
        }
        if ws.is_empty() {
            continue;
        }
        let bw: Vec<Word> = ws.iter().filter_map(|&i| free_opt[i].take()).collect();
        let lines = build_lines(bw);
        let kind = classify_block(lines.iter().flat_map(|l| l.words.iter()));
        if kind != Kind::Text {
            let all: Vec<Word> = lines.iter().flat_map(|l| l.words.iter().cloned()).collect();
            let (text, spans) = join_lines_raw(&lines);
            let bbox = Rect::union_all(all.iter().map(|w| &w.bbox)).unwrap_or_default();
            segs.push(Segment {
                kind,
                para,
                text,
                bbox,
                spans,
            });
            para += 1;
            continue;
        }
        for p in split_paragraphs(&lines) {
            let words = dehyphenate(&p, opts);
            let (text, spans) = join_words(&words, " ");
            for (s, e) in split_sentences(&text) {
                let st: Vec<Span> = spans
                    .iter()
                    .filter(|sp| sp.start as usize >= s && (sp.end as usize) <= e)
                    .map(|sp| Span {
                        start: sp.start - s as u32,
                        end: sp.end - s as u32,
                        bbox: sp.bbox,
                    })
                    .collect();
                if st.is_empty() {
                    continue;
                }
                let bbox = Rect::union_all(st.iter().map(|s| &s.bbox)).unwrap();
                segs.push(Segment {
                    kind: Kind::Text,
                    para,
                    text: text[s..e].to_string(),
                    bbox,
                    spans: st,
                });
            }
            para += 1;
        }
    }
    segs
}

fn cmp_f(a: f32, b: f32) -> std::cmp::Ordering {
    a.partial_cmp(&b).unwrap_or(std::cmp::Ordering::Equal)
}

/// Intervalos cobertos ao projetar no eixo; devolve lacunas (início, fim) ≥ `min_gap`.
fn gaps(mut iv: Vec<(f32, f32)>, min_gap: f32) -> Vec<(f32, f32)> {
    iv.sort_by(|a, b| cmp_f(a.0, b.0));
    let mut out = Vec::new();
    let mut end = f32::NEG_INFINITY;
    for (a, b) in iv {
        if end > f32::NEG_INFINITY && a - end >= min_gap {
            out.push((end, a));
        }
        end = end.max(b);
    }
    out
}

fn vgaps(items: &[usize], rects: &[Rect], tx: f32) -> Vec<(f32, f32)> {
    gaps(items.iter().map(|&i| (rects[i].x0, rects[i].x1)).collect(), tx)
}

/// XY-cut recursivo, preferindo cortes verticais (colunas). Faixas horizontais
/// consecutivas que compartilham a mesma calha de coluna são refundidas, para
/// que um layout de duas colunas com lacunas alinhadas seja lido coluna a coluna.
fn xycut(items: &[usize], rects: &[Rect], med: f32, out: &mut Vec<Vec<usize>>, depth: u32) {
    if items.len() <= 1 || depth > 40 {
        if !items.is_empty() {
            out.push(items.to_vec());
        }
        return;
    }
    let tx = 1.2 * med;
    let ty = 0.8 * med;
    let vg = vgaps(items, rects, tx);
    if !vg.is_empty() {
        let mut groups: Vec<Vec<usize>> = vec![Vec::new(); vg.len() + 1];
        for &i in items {
            let cx = rects[i].cx();
            let k = vg.iter().take_while(|g| cx > g.1).count();
            groups[k].push(i);
        }
        for g in groups.iter().filter(|g| !g.is_empty()) {
            xycut(g, rects, med, out, depth + 1);
        }
        return;
    }
    let hg = gaps(items.iter().map(|&i| (rects[i].y0, rects[i].y1)).collect(), ty);
    if hg.is_empty() {
        out.push(items.to_vec());
        return;
    }
    let mut bands: Vec<Vec<usize>> = vec![Vec::new(); hg.len() + 1];
    for &i in items {
        let cy = rects[i].cy();
        let k = hg.iter().take_while(|g| cy > g.1).count();
        bands[k].push(i);
    }
    bands.retain(|b| !b.is_empty());
    // Refunde faixas consecutivas com calhas sobrepostas.
    let mut merged: Vec<Vec<usize>> = Vec::new();
    for b in bands {
        if let Some(last) = merged.last_mut() {
            let g1 = vgaps(last, rects, tx);
            let g2 = vgaps(&b, rects, tx);
            let share = !g1.is_empty() && g1.iter().any(|a| g2.iter().any(|c| a.0.max(c.0) + tx <= a.1.min(c.1) + 1e-3));
            if share {
                let mut u = last.clone();
                u.extend(b.iter().copied());
                if !vgaps(&u, rects, tx).is_empty() {
                    *last = u;
                    continue;
                }
            }
        }
        merged.push(b);
    }
    if merged.len() == 1 {
        // Não houve progresso horizontal real; tenta colunas no grupo fundido.
        let g = &merged[0];
        if g.len() < items.len() || !vgaps(g, rects, tx).is_empty() {
            xycut(g, rects, med, out, depth + 1);
        } else {
            out.push(g.clone());
        }
        return;
    }
    for g in merged {
        xycut(&g, rects, med, out, depth + 1);
    }
}

fn build_lines(mut words: Vec<Word>) -> Vec<Line> {
    words.sort_by(|a, b| cmp_f(a.bbox.cy(), b.bbox.cy()));
    let mut lines: Vec<Line> = Vec::new();
    // Faixa típica de cada linha (média de centro e altura), para que um
    // elemento alto não faça a linha "engolir" as vizinhas.
    let mut bands: Vec<(f32, f32, f32)> = Vec::new(); // (soma cy, soma h, n)
    for w in words {
        let h = w.bbox.h().max(1.0);
        if let (Some(l), Some(b)) = (lines.last_mut(), bands.last_mut()) {
            let (cy, lh) = (b.0 / b.2, b.1 / b.2);
            let (y0, y1) = (cy - lh / 2.0, cy + lh / 2.0);
            let ov = w.bbox.y1.min(y1) - w.bbox.y0.max(y0);
            if ov > 0.5 * h.min(lh) {
                l.bbox = l.bbox.union(&w.bbox);
                l.size = l.size.max(w.size);
                l.words.push(w);
                *b = (b.0 + l.words.last().unwrap().bbox.cy(), b.1 + h, b.2 + 1.0);
                continue;
            }
        }
        bands.push((w.bbox.cy(), h, 1.0));
        lines.push(Line {
            bbox: w.bbox,
            size: w.size,
            words: vec![w],
        });
    }
    for l in &mut lines {
        l.words.sort_by(|a, b| cmp_f(a.bbox.x0, b.bbox.x0));
    }
    lines
}

/// Letra capitular: 1–2 letras com altura ≥ 2× a mediana, encostada à esquerda
/// da primeira linha de um parágrafo. É juntada à palavra seguinte ("M" + "r." →
/// "Mr."), mantendo as duas caixas para o hit-test.
fn merge_drop_caps(mut words: Vec<Word>) -> Vec<Word> {
    let mut hs: Vec<f32> = words.iter().map(|w| w.bbox.h()).collect();
    let med = median(&mut hs).max(1.0);
    let mut i = 0;
    while i < words.len() {
        let cap = &words[i];
        let letters = cap.text.chars().filter(|c| c.is_alphabetic()).count();
        let is_cap = cap.bbox.h() >= 2.0 * med && (1..=2).contains(&letters) && cap.text.chars().count() <= 3;
        if !is_cap {
            i += 1;
            continue;
        }
        let cb = cap.bbox;
        // Palavra mais à esquerda da primeira linha ao lado da capitular.
        let best = words
            .iter()
            .enumerate()
            .filter(|(j, w)| {
                *j != i
                    && w.bbox.h() < 2.0 * med
                    && w.bbox.x0 >= cb.x1 - 0.5 * med
                    && w.bbox.x0 - cb.x1 < 2.5 * med
                    && w.bbox.cy() >= cb.y0 - 0.5 * med
                    && w.bbox.cy() <= cb.y0 + 1.5 * med
            })
            .min_by(|a, b| cmp_f(a.1.bbox.x0, b.1.bbox.x0))
            .map(|(j, _)| j);
        match best {
            Some(j) => {
                let cap = words.remove(i);
                let j = if j > i { j - 1 } else { j };
                let w = &mut words[j];
                w.text = format!("{}{}", cap.text, w.text);
                let mut boxes = vec![cap.bbox];
                boxes.extend(w.boxes.iter().copied());
                w.boxes = boxes;
                // A caixa da palavra continua a da linha (não a da capitular).
            }
            None => i += 1,
        }
    }
    words
}

fn ends_sentence(w: &Word) -> bool {
    let t = w.text.trim_end_matches(['"', '\'', ')', ']']);
    t.ends_with(['.', '!', '?', ':'])
}

fn split_paragraphs(lines: &[Line]) -> Vec<Vec<Line>> {
    if lines.is_empty() {
        return Vec::new();
    }
    let bx0 = lines.iter().map(|l| l.bbox.x0).fold(f32::INFINITY, f32::min);
    let bx1 = lines.iter().map(|l| l.bbox.x1).fold(f32::NEG_INFINITY, f32::max);
    let mut sp: Vec<f32> = lines.windows(2).map(|w| w[1].bbox.cy() - w[0].bbox.cy()).collect();
    let med_sp = median(&mut sp);
    let mut sizes: Vec<f32> = lines.iter().map(|l| l.size.max(l.bbox.h() * 0.8)).collect();
    let size = median(&mut sizes).max(1.0);
    // Quantas linhas começam na margem esquerda (para saber se recuo é sinal).
    let flush_left = lines.iter().filter(|l| l.bbox.x0 - bx0 < 0.5 * size).count();
    let indent_signals = flush_left * 2 > lines.len();

    let mut out: Vec<Vec<Line>> = vec![vec![lines[0].clone()]];
    for w in lines.windows(2) {
        let (a, b) = (&w[0], &w[1]);
        let gap_break = med_sp > 0.0 && (b.bbox.cy() - a.bbox.cy()) > 1.6 * med_sp;
        let indent_break = indent_signals && b.bbox.x0 - bx0 > 1.0 * size && a.bbox.x0 - bx0 < 0.5 * size;
        let short_break = a.bbox.x1 < bx1 - 3.0 * size && a.words.last().map(ends_sentence).unwrap_or(false);
        let size_break = (b.size - a.size).abs() > 0.2 * size.max(1.0) && a.size > 0.0 && b.size > 0.0;
        if gap_break || indent_break || short_break || size_break {
            out.push(Vec::new());
        }
        out.last_mut().unwrap().push(b.clone());
    }
    out
}

/// Junta palavras partidas por hífen no fim da linha.
fn dehyphenate(lines: &[Line], opts: &LayoutOpts) -> Vec<Word> {
    let mut out: Vec<Word> = Vec::new();
    let mut pending: Option<Word> = None;
    for l in lines {
        for (i, w) in l.words.iter().enumerate() {
            let mut w = w.clone();
            if i == 0 {
                if let Some(p) = pending.take() {
                    let starts_lower = w.text.chars().next().map(|c| c.is_lowercase()).unwrap_or(false);
                    if starts_lower {
                        let a = p.text.trim_end_matches('-');
                        let joined = format!("{a}{}", w.text);
                        let keep_hyphen = match opts.is_word {
                            Some(f) => {
                                let core = |s: &str| s.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase();
                                !f(&core(&joined)) && f(&core(a)) && f(&core(&w.text))
                            }
                            None => false,
                        };
                        let text = if keep_hyphen { format!("{a}-{}", w.text) } else { joined };
                        let mut boxes = p.boxes.clone();
                        boxes.extend(w.boxes.iter().copied());
                        w = Word {
                            text,
                            bbox: p.bbox.union(&w.bbox),
                            boxes,
                            size: p.size.max(w.size),
                            mono: p.mono,
                        };
                    } else {
                        out.push(p);
                    }
                }
            }
            let last = i + 1 == l.words.len();
            let t = &w.text;
            let hyph = t.len() > 2 && t.ends_with('-') && t[..t.len() - 1].chars().last().map(|c| c.is_alphabetic()).unwrap_or(false);
            if last && hyph {
                pending = Some(w);
            } else {
                out.push(w);
            }
        }
    }
    if let Some(p) = pending {
        out.push(p);
    }
    out
}

fn join_words(words: &[Word], sep: &str) -> (String, Vec<Span>) {
    let mut text = String::new();
    let mut spans = Vec::new();
    for w in words {
        if !text.is_empty() {
            text.push_str(sep);
        }
        let s = text.len() as u32;
        text.push_str(&w.text);
        let e = text.len() as u32;
        for b in &w.boxes {
            spans.push(Span {
                start: s,
                end: e,
                bbox: *b,
            });
        }
    }
    (text, spans)
}

/// Junta linhas preservando quebras (para código/fórmulas).
fn join_lines_raw(lines: &[Line]) -> (String, Vec<Span>) {
    let mut text = String::new();
    let mut spans = Vec::new();
    for (li, l) in lines.iter().enumerate() {
        if li > 0 {
            text.push('\n');
        }
        let (t, sp) = join_words(&l.words, " ");
        let off = text.len() as u32;
        text.push_str(&t);
        spans.extend(sp.into_iter().map(|s| Span {
            start: s.start + off,
            end: s.end + off,
            bbox: s.bbox,
        }));
    }
    (text, spans)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::words::{build_words, tests::line_chars};

    fn page(lines: &[(&str, f32, f32)]) -> Vec<Word> {
        let mut c = Vec::new();
        for (t, x, y) in lines {
            c.extend(line_chars(t, *x, *y, 10.0));
            c.push(crate::words::RawChar::new(' ', Rect::default(), 10.0, false));
        }
        build_words(&c)
    }

    fn texts(s: &[Segment]) -> Vec<String> {
        s.iter().map(|s| s.text.clone()).collect()
    }

    #[test]
    fn single_column_paragraph_and_sentences() {
        let w = page(&[("The cat sat on the mat. It was", 0.0, 0.0), ("happy there.", 0.0, 12.0)]);
        let s = layout_page(w, &[], &LayoutOpts::default());
        assert_eq!(texts(&s), ["The cat sat on the mat.", "It was happy there."]);
        assert_eq!(s[0].para, s[1].para);
    }

    #[test]
    fn dehyphenation_joins_and_keeps_two_boxes() {
        let w = page(&[("This is inter-", 0.0, 0.0), ("national news.", 0.0, 12.0)]);
        let s = layout_page(w, &[], &LayoutOpts::default());
        assert_eq!(s[0].text, "This is international news.");
        let i = s[0].text.find("international").unwrap() as u32;
        let boxes: Vec<_> = s[0].spans.iter().filter(|sp| sp.start == i).collect();
        assert_eq!(boxes.len(), 2);
        assert!(boxes[1].bbox.y0 > boxes[0].bbox.y0);
    }

    #[test]
    fn dehyphenation_keeps_compound_with_dictionary() {
        let dict = |w: &str| matches!(w, "well" | "known" | "the" | "is");
        let opts = LayoutOpts { is_word: Some(&dict) };
        let w = page(&[("It is well-", 0.0, 0.0), ("known here.", 0.0, 12.0)]);
        let s = layout_page(w, &[], &opts);
        assert!(s[0].text.contains("well-known"), "{:?}", s[0].text);
    }

    #[test]
    fn no_join_when_next_starts_uppercase() {
        let w = page(&[("Pages 1-", 0.0, 0.0), ("Ten more.", 0.0, 12.0)]);
        let s = layout_page(w, &[], &LayoutOpts::default());
        assert!(!s[0].text.contains("1-Ten"));
    }

    #[test]
    fn two_columns_read_left_then_right() {
        // Duas colunas com lacunas de parágrafo alinhadas.
        let w = page(&[
            ("Left one line.", 0.0, 0.0),
            ("Right one line.", 200.0, 0.0),
            ("Left two line.", 0.0, 12.0),
            ("Right two line.", 200.0, 12.0),
            ("Left three.", 0.0, 40.0),
            ("Right three.", 200.0, 40.0),
        ]);
        let s = layout_page(w, &[], &LayoutOpts::default());
        let t = texts(&s);
        let pos = |x: &str| t.iter().position(|s| s.contains(x)).unwrap();
        assert!(pos("Left three") < pos("Right one"), "{t:?}");
        assert!(pos("Left one") < pos("Left two"));
    }

    #[test]
    fn heading_then_two_columns() {
        let w = page(&[
            ("A Title Spanning Both Columns Of Text Here", 0.0, 0.0),
            ("Left a.", 0.0, 30.0),
            ("Right a.", 200.0, 30.0),
            ("Left b.", 0.0, 42.0),
            ("Right b.", 200.0, 42.0),
        ]);
        let s = layout_page(w, &[], &LayoutOpts::default());
        let t = texts(&s);
        assert!(t[0].starts_with("A Title"));
        let pos = |x: &str| t.iter().position(|s| s.contains(x)).unwrap();
        assert!(pos("Left b") < pos("Right a"), "{t:?}");
    }

    #[test]
    fn paragraph_break_on_indent() {
        let w = page(&[
            ("First paragraph text goes here and", 0.0, 0.0),
            ("ends here.", 0.0, 12.0),
            ("Second paragraph starts here and", 20.0, 24.0),
            ("continues on this line fully okay", 0.0, 36.0),
        ]);
        let s = layout_page(w, &[], &LayoutOpts::default());
        assert_eq!(s.len(), 2);
        assert_ne!(s[0].para, s[1].para);
    }

    #[test]
    fn drop_cap_joins_word_and_keeps_line_order() {
        // "M" capitular de 3 linhas de altura à esquerda do parágrafo.
        let mut c = vec![crate::words::RawChar::new('M', Rect::new(0.0, 0.0, 30.0, 34.0), 40.0, false)];
        c.push(crate::words::RawChar::new(' ', Rect::default(), 0.0, false));
        for (t, y) in [
            ("r. Jones, of the Manor Farm, had locked", 0.0),
            ("the hen-houses for the night, but was", 12.0),
            ("too drunk to remember to shut the holes.", 24.0),
        ] {
            c.extend(line_chars(t, 34.0, y, 10.0));
            c.push(crate::words::RawChar::new(' ', Rect::default(), 0.0, false));
        }
        let s = layout_page(build_words(&c), &[], &LayoutOpts::default());
        let all: Vec<&str> = s.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(
            all.join(" "),
            "Mr. Jones, of the Manor Farm, had locked the hen-houses for the night, but was too drunk to remember to shut the holes."
        );
        // O toque na capitular encontra "Mr." (duas caixas para a mesma palavra).
        let mr: Vec<_> = s[0].spans.iter().filter(|sp| sp.start == 0).collect();
        assert_eq!(mr.len(), 2);
    }

    #[test]
    fn tall_inline_element_does_not_merge_lines() {
        let mut w = page(&[("first line here", 20.0, 0.0), ("second line here", 20.0, 12.0)]);
        // Elemento alto (ex.: fórmula) só na primeira linha.
        w.push(Word::new("X", Rect::new(200.0, -2.0, 210.0, 22.0), 10.0));
        let lines = build_lines(w);
        assert!(lines
            .iter()
            .any(|l| l.words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>() == ["second", "line", "here"]));
    }

    #[test]
    fn mono_block_is_code() {
        let mut c = line_chars("fn main() { let x = 1; }", 0.0, 0.0, 10.0);
        for x in &mut c {
            x.mono = true;
        }
        let s = layout_page(build_words(&c), &[], &LayoutOpts::default());
        assert_eq!(s[0].kind, Kind::Code);
    }

    #[test]
    fn figure_absorbs_labels() {
        let mut w = page(&[("Text above.", 0.0, 0.0)]);
        w.extend(page(&[("axis", 10.0, 100.0)]));
        let fig = Rect::new(0.0, 80.0, 200.0, 200.0);
        let s = layout_page(w, &[fig], &LayoutOpts::default());
        assert!(s.iter().any(|s| s.kind == Kind::Figure && s.text == "axis"));
        assert!(s.iter().all(|s| s.kind == Kind::Figure || !s.text.contains("axis")));
    }
}
