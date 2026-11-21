//! Golden images: compara a saída dos filtros com PNGs de referência em
//! testdata/golden (UPDATE_GOLDEN=1 regrava).

use std::fs::File;
use std::path::PathBuf;

use image_fx::*;

fn golden_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/golden")
}

/// Página sintética "escaneada": papel cinza com ruído e traços desbotados.
fn synthetic(w: usize, h: usize) -> Vec<u8> {
    let mut px = vec![0u8; w * h];
    let mut seed = 12345u32;
    for y in 0..h {
        for x in 0..w {
            seed = seed.wrapping_mul(1103515245).wrapping_add(12345);
            let noise = ((seed >> 16) % 25) as i32 - 12;
            let line = (y % 24) >= 8 && (y % 24) < 18 && x > 30 && x < w - 30 && y > 20 && y < h - 20;
            let glyph = line && ((x / 6 + y / 24) % 7 != 0) && (x % 6 < 2 || (y % 24) == 8 || (y % 24) == 17);
            let v = if glyph { 95 } else { 208 };
            px[y * w + x] = (v + noise).clamp(0, 255) as u8;
        }
    }
    px
}

fn read_png(p: &PathBuf) -> Option<(usize, usize, Vec<u8>)> {
    let d = png::Decoder::new(std::io::BufReader::new(File::open(p).ok()?));
    let mut r = d.read_info().ok()?;
    let mut buf = vec![0; r.output_buffer_size()?];
    let info = r.next_frame(&mut buf).ok()?;
    buf.truncate(info.buffer_size());
    Some((info.width as usize, info.height as usize, buf))
}

fn write_png(p: &PathBuf, w: usize, h: usize, px: &[u8]) {
    let f = File::create(p).unwrap();
    let mut e = png::Encoder::new(f, w as u32, h as u32);
    e.set_color(png::ColorType::Grayscale);
    e.set_depth(png::BitDepth::Eight);
    e.write_header().unwrap().write_image_data(px).unwrap();
}

/// Compara com tolerância: média de |diff| ≤ 1.0 e ≤ 0,5% de pixels com diff > 32.
fn check(name: &str, w: usize, h: usize, px: &[u8]) {
    let p = golden_dir().join(format!("{name}.png"));
    if std::env::var("UPDATE_GOLDEN").is_ok() || !p.exists() {
        std::fs::create_dir_all(golden_dir()).unwrap();
        write_png(&p, w, h, px);
        eprintln!("golden gravado: {}", p.display());
        return;
    }
    let (gw, gh, g) = read_png(&p).expect("png");
    assert_eq!((gw, gh), (w, h), "{name}: tamanho");
    let mut sum = 0u64;
    let mut big = 0usize;
    for (a, b) in px.iter().zip(&g) {
        let d = (*a as i32 - *b as i32).unsigned_abs();
        sum += d as u64;
        if d > 32 {
            big += 1;
        }
    }
    let mean = sum as f64 / px.len() as f64;
    assert!(
        mean <= 1.0 && big * 200 <= px.len(),
        "{name}: média {mean:.2}, pixels muito diferentes {big}"
    );
}

#[test]
fn golden_filters() {
    let (w, h) = (240, 160);
    let src = synthetic(w, h);
    check("fx_input", w, h, &src);
    for (name, fx) in [
        (
            "fx_strong",
            Fx {
                contrast: Contrast::Strong,
                ..Fx::default()
            },
        ),
        (
            "fx_max_thick_whiten",
            Fx {
                contrast: Contrast::Max,
                thicken: true,
                whiten: true,
                ..Fx::default()
            },
        ),
        (
            "fx_whiten",
            Fx {
                whiten: true,
                ..Fx::default()
            },
        ),
    ] {
        let mut px = src.clone();
        apply(&mut px, w, h, &fx);
        check(name, w, h, &px);
    }
}

#[test]
fn golden_autocrop() {
    let (w, h) = (240, 160);
    let mut px = synthetic(w, h);
    apply(
        &mut px,
        w,
        h,
        &Fx {
            whiten: true,
            ..Fx::default()
        },
    );
    let (x0, y0, x1, y1) = content_bbox(&px, w, h, 200).unwrap();
    assert!(x0 >= 25 && y0 >= 20 && x1 <= w - 25 && y1 <= h - 15, "{x0} {y0} {x1} {y1}");
    let mut crop = Vec::new();
    for y in y0..y1 {
        crop.extend_from_slice(&px[y * w + x0..y * w + x1]);
    }
    check("autocrop", x1 - x0, y1 - y0, &crop);
}
