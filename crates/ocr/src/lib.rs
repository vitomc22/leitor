//! OCR de páginas escaneadas (ocrs + rten). Saída em `RawChar`, para entrar
//! no mesmo pipeline de layout do texto nativo.

use std::path::Path;

use anyhow::{anyhow, Result};
use core_text::{RawChar, Rect};
use ocrs::{ImageSource, OcrEngine, OcrEngineParams, TextItem};

pub struct Ocr {
    engine: OcrEngine,
}

impl Ocr {
    pub fn load(detection: &Path, recognition: &Path) -> Result<Ocr> {
        let det = rten::Model::load_file(detection).map_err(|e| anyhow!("modelo de detecção: {e}"))?;
        let rec = rten::Model::load_file(recognition).map_err(|e| anyhow!("modelo de reconhecimento: {e}"))?;
        let engine = OcrEngine::new(OcrEngineParams {
            detection_model: Some(det),
            recognition_model: Some(rec),
            ..Default::default()
        })
        .map_err(|e| anyhow!("ocrs: {e}"))?;
        Ok(Ocr { engine })
    }

    /// Reconhece texto num bitmap cinza. `pt_per_px` converte pixels em pontos da página.
    pub fn recognize(&self, px: &[u8], w: u32, h: u32, pt_per_px: f32) -> Result<Vec<RawChar>> {
        let src = ImageSource::from_bytes(px, (w, h)).map_err(|e| anyhow!("imagem: {e:?}"))?;
        let input = self.engine.prepare_input(src).map_err(|e| anyhow!("{e}"))?;
        let words = self.engine.detect_words(&input).map_err(|e| anyhow!("{e}"))?;
        let lines = self.engine.find_text_lines(&input, &words);
        let rec = self.engine.recognize_text(&input, &lines).map_err(|e| anyhow!("{e}"))?;
        if std::env::var("OCR_DEBUG").is_ok() {
            eprintln!(
                "ocr: {} palavras, {} linhas, {} reconhecidas",
                words.len(),
                lines.len(),
                rec.iter().flatten().count()
            );
        }
        let mut out = Vec::new();
        for line in rec.into_iter().flatten() {
            let lr = line.bounding_rect();
            let size = (lr.height() as f32 * pt_per_px * 0.8).max(1.0);
            for word in line.words() {
                for c in word.chars() {
                    let r = c.rect;
                    out.push(RawChar::new(
                        c.char,
                        Rect::new(
                            r.left() as f32 * pt_per_px,
                            lr.top() as f32 * pt_per_px,
                            r.right() as f32 * pt_per_px,
                            lr.bottom() as f32 * pt_per_px,
                        ),
                        size,
                        false,
                    ));
                }
                out.push(RawChar::new(' ', Rect::default(), 0.0, false));
            }
            out.push(RawChar::new(' ', Rect::default(), 0.0, false));
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_pdf::PdfEngine;
    use core_text::{build_words, layout_page, LayoutOpts};
    use std::path::PathBuf;

    #[test]
    fn scanned_page_becomes_text() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let models = root.join("../leitor-deps/ocr-models");
        if !models.exists() {
            eprintln!("modelos ausentes; pulando");
            return;
        }
        let ocr = Ocr::load(&models.join("text-detection.onnx"), &models.join("text-recognition.onnx")).unwrap();
        let e = PdfEngine::start(Some(&root.join("../leitor-deps/pdfium-linux-x64/lib/libpdfium.so"))).unwrap();
        let info = e
            .open(1, std::fs::File::open(root.join("testdata/pdfs/scanned.pdf")).unwrap())
            .unwrap();
        let (pw, _) = info.sizes[0];
        // ~200 DPI com o filtro "clarear fundo".
        let wpx = (pw / 72.0 * 200.0) as u32;
        let mut img = e.render(1, 0, wpx).unwrap();
        image_fx::apply(
            &mut img.px,
            img.w as usize,
            img.h as usize,
            &image_fx::Fx {
                whiten: true,
                ..Default::default()
            },
        );
        let t = std::time::Instant::now();
        let chars = ocr.recognize(&img.px, img.w, img.h, pw / img.w as f32).unwrap();
        eprintln!("ocr: {} chars em {:?}", chars.len(), t.elapsed());
        let segs = layout_page(build_words(&chars), &[], &LayoutOpts::default());
        let text: String = segs.iter().map(|s| s.text.as_str()).collect::<Vec<_>>().join(" ");
        assert!(text.contains("truth universally acknowledged"), "{}", &text[..text.len().min(300)]);
        // As caixas caem perto das posições reais (1ª palavra recuada: x≈90pt, linha base ≈90pt).
        let first = &segs[0].spans[0].bbox;
        assert!((first.x0 - 90.0).abs() < 6.0 && (first.y1 - 92.0).abs() < 8.0, "{first:?}");
    }
}
