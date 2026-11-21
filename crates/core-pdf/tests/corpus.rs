//! Testes sobre o corpus testdata/pdfs (gerado por tools/make-corpus.py).

use std::fs::File;
use std::path::PathBuf;
use std::sync::OnceLock;

use core_pdf::analyze::analyze;
use core_pdf::PdfEngine;
use core_text::{hittest, Kind, LayoutOpts, Rect, Segment};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn engine() -> &'static PdfEngine {
    static E: OnceLock<PdfEngine> = OnceLock::new();
    E.get_or_init(|| {
        let lib = std::env::var("PDFIUM_LIB")
            .map(PathBuf::from)
            .unwrap_or_else(|_| root().join("../leitor-deps/pdfium-linux-x64/lib/libpdfium.so"));
        PdfEngine::start(Some(&lib)).expect("pdfium")
    })
}

static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

fn open(name: &str) -> (u64, core_pdf::DocInfo) {
    let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let f = File::open(root().join("testdata/pdfs").join(name)).unwrap();
    let info = engine().open(id, f).unwrap();
    (id, info)
}

fn segments(name: &str, page: u32) -> (Vec<Segment>, bool) {
    let (id, _) = open(name);
    let pt = engine().extract(id, page).unwrap();
    let a = analyze(&pt, &LayoutOpts::default());
    engine().close(id);
    (a.segments, a.valid_text)
}

fn all_text(s: &[Segment]) -> String {
    s.iter().map(|s| s.text.as_str()).collect::<Vec<_>>().join(" ")
}

fn core(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase()
}

#[derive(Debug)]
struct TruthWord {
    t: String,
    r: Rect,
    part2: Option<Rect>,
}

fn truth(name: &str, page: usize) -> Vec<TruthWord> {
    let j: serde_json::Value =
        serde_json::from_reader(File::open(root().join("testdata/pdfs").join(name.replace(".pdf", ".json"))).unwrap()).unwrap();
    let rect = |w: &serde_json::Value| {
        Rect::new(
            w["x0"].as_f64().unwrap() as f32,
            w["y0"].as_f64().unwrap() as f32,
            w["x1"].as_f64().unwrap() as f32,
            w["y1"].as_f64().unwrap() as f32,
        )
    };
    j["pages"][page]["words"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| TruthWord {
            t: w["t"].as_str().unwrap().to_string(),
            r: rect(w),
            part2: w.get("part2").map(rect),
        })
        .collect()
}

/// Fração de palavras do gabarito acertadas por um toque no centro (com snap).
fn hit_accuracy(name: &str, page: u32) -> (f32, Vec<String>) {
    let (segs, _) = segments(name, page);
    let mut boxes = Vec::new();
    let mut texts = Vec::new();
    for s in &segs {
        for sp in &s.spans {
            boxes.push(sp.bbox);
            texts.push(s.text[sp.start as usize..sp.end as usize].to_string());
        }
    }
    let tw = truth(name, page as usize);
    let mut ok = 0;
    let mut miss = Vec::new();
    let mut total = 0;
    for w in &tw {
        let mut taps = vec![w.r];
        if let Some(p2) = w.part2 {
            taps.push(p2);
        }
        for r in taps {
            total += 1;
            // Toque deslocado para simular imprecisão (2 pt).
            match hittest::nearest(&boxes, r.cx() + 1.0, r.cy() + 2.0, 6.0) {
                Some(i) if core(&texts[i]) == core(&w.t) => ok += 1,
                Some(i) => miss.push(format!("{} -> {}", w.t, texts[i])),
                None => miss.push(format!("{} -> nada", w.t)),
            }
        }
    }
    (ok as f32 / total.max(1) as f32, miss)
}

#[test]
fn one_column_text_and_hits() {
    let (s, valid) = segments("one_column.pdf", 0);
    assert!(valid);
    assert!(s[0].text.starts_with("It is a truth universally acknowledged"), "{}", s[0].text);
    assert!(s[0].text.ends_with("wife."), "{}", s[0].text);
    let (acc, miss) = hit_accuracy("one_column.pdf", 0);
    assert!(acc >= 0.95, "acerto {acc}: {:?}", &miss[..miss.len().min(10)]);
}

#[test]
fn two_column_reading_order_and_hits() {
    let (s, _) = segments("two_column.pdf", 0);
    let t = all_text(&s);
    assert!(t.starts_with("Two Column Layout Test Document"), "{}", &t[..80]);
    // Última palavra da coluna 1 vem antes da primeira da coluna 2.
    let tw = truth("two_column.pdf", 0);
    let col2_first = tw.iter().find(|w| w.r.x0 > 300.0).unwrap();
    let col1_last = tw.iter().filter(|w| w.r.x0 < 290.0).last().unwrap();
    let a = t.find(&col1_last.t).unwrap();
    let b = t.rfind(&col2_first.t).unwrap();
    assert!(a < b, "col1 '{}'@{a} col2 '{}'@{b}", col1_last.t, col2_first.t);
    let (acc, miss) = hit_accuracy("two_column.pdf", 0);
    assert!(acc >= 0.95, "acerto {acc}: {:?}", &miss[..miss.len().min(10)]);
}

#[test]
fn hyphenation_joined() {
    let mut n = 0;
    for page in 0..2u32 {
        let (s, _) = segments("hyphen_heavy.pdf", page);
        let t = all_text(&s);
        let tw = truth("hyphen_heavy.pdf", page as usize);
        for w in tw.iter().filter(|w| w.part2.is_some()) {
            n += 1;
            assert!(t.contains(&w.t), "palavra '{}' não foi juntada", w.t);
        }
        let (acc, miss) = hit_accuracy("hyphen_heavy.pdf", page);
        assert!(acc >= 0.95, "acerto {acc}: {:?}", &miss[..miss.len().min(10)]);
    }
    assert!(n >= 8, "poucas hifenizações no corpus: {n}");
}

#[test]
fn ligatures_normalized() {
    let (s, _) = segments("ligatures.pdf", 0);
    let t = all_text(&s);
    for w in ["final", "office", "fifty", "flawless", "fluffy", "Scientific", "affliction"] {
        assert!(t.contains(w), "faltou '{w}' em: {t}");
    }
}

#[test]
fn code_block_detected() {
    let (s, _) = segments("code.pdf", 0);
    let code: Vec<_> = s.iter().filter(|s| s.kind == Kind::Code).collect();
    assert_eq!(code.len(), 1, "{:?}", s.iter().map(|s| (s.kind, &s.text)).collect::<Vec<_>>());
    assert!(code[0].text.contains("println!"));
    assert!(s.iter().any(|s| s.kind == Kind::Text && s.text.contains("prose continues")));
}

#[test]
fn formula_detected() {
    let (s, _) = segments("formulas.pdf", 0);
    assert!(
        s.iter().any(|s| s.kind == Kind::Math),
        "{:?}",
        s.iter().map(|s| (s.kind, &s.text)).collect::<Vec<_>>()
    );
    assert!(s.iter().any(|s| s.kind == Kind::Text && s.text.contains("sum runs over")));
}

#[test]
fn table_extracts_cells() {
    let (s, _) = segments("table.pdf", 0);
    let t = all_text(&s);
    for w in ["Trial", "Speed", "passed", "13.1"] {
        assert!(t.contains(w), "{t}");
    }
}

#[test]
fn no_tounicode_is_invalid() {
    let (_, valid) = segments("no_tounicode.pdf", 0);
    assert!(!valid);
}

#[test]
fn scanned_needs_ocr() {
    let (s, valid) = segments("scanned.pdf", 0);
    assert!(!valid && s.is_empty());
}

#[test]
fn big_pdf_opens_fast() {
    let t = std::time::Instant::now();
    let (id, info) = open("big_800.pdf");
    assert_eq!(info.page_count, 820);
    let img = engine().render(id, 799, 800).unwrap();
    assert_eq!(img.w, 800);
    engine().close(id);
    assert!(t.elapsed().as_secs_f32() < 5.0);
}

#[test]
fn password_fails_clearly() {
    let f = File::open(root().join("testdata/pdfs/password.pdf")).unwrap();
    let e = engine().open(999, f).err().expect("deveria falhar");
    assert!(e.to_string().contains("senha"), "{e}");
}

#[test]
fn render_region_matches_full_render() {
    let (id, info) = open("one_column.pdf");
    let (pw, _) = info.sizes[0];
    let full = engine().render(id, 0, 600).unwrap();
    let s = 600.0 / pw;
    let region = Rect::new(72.0, 80.0, 272.0, 180.0);
    let part = engine().render_region(id, 0, region, s).unwrap();
    let ox = (72.0 * s).round() as u32;
    let oy = (80.0 * s).round() as u32;
    let mut diff = 0u64;
    for y in 0..part.h.min(full.h - oy) {
        for x in 0..part.w.min(full.w - ox) {
            let a = part.px[(y * part.w + x) as usize] as i32;
            let b = full.px[((y + oy) * full.w + x + ox) as usize] as i32;
            diff += (a - b).unsigned_abs() as u64;
        }
    }
    let dark = part.px.iter().filter(|&&p| p < 128).count();
    assert!(dark > 500, "região renderizada em branco");
    let mean = diff as f64 / (part.w * part.h) as f64;
    assert!(mean < 4.0, "diferença média {mean}");
    engine().close(id);
}

#[test]
fn golden_render() {
    let (id, _) = open("one_column.pdf");
    let img = engine().render(id, 0, 400).unwrap();
    engine().close(id);
    let dark = img.px.iter().filter(|&&p| p < 128).count();
    assert!(dark > 2000, "página renderizada em branco");
    let p = root().join("testdata/golden/render_one_column_p1.png");
    if std::env::var("UPDATE_GOLDEN").is_ok() || !p.exists() {
        let mut e = png::Encoder::new(File::create(&p).unwrap(), img.w, img.h);
        e.set_color(png::ColorType::Grayscale);
        e.set_depth(png::BitDepth::Eight);
        e.write_header().unwrap().write_image_data(&img.px).unwrap();
        return;
    }
    let d = png::Decoder::new(std::io::BufReader::new(File::open(&p).unwrap()));
    let mut r = d.read_info().unwrap();
    let mut buf = vec![0; r.output_buffer_size().unwrap()];
    let info = r.next_frame(&mut buf).unwrap();
    assert_eq!((info.width, info.height), (img.w, img.h));
    let diff: u64 = img
        .px
        .iter()
        .zip(&buf)
        .map(|(a, b)| (*a as i32 - *b as i32).unsigned_abs() as u64)
        .sum();
    let mean = diff as f64 / img.px.len() as f64;
    assert!(mean < 1.5, "render difere do golden: média {mean}");
}
