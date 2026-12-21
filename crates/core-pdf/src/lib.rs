//! Acesso ao PDF via pdfium. Todo uso do pdfium acontece numa única thread
//! dedicada (pdfium não é thread-safe); o resto do app conversa com ela por
//! canais através de [`PdfEngine`].

pub mod analyze;

use std::collections::HashMap;
use std::fs::File;
use std::path::Path;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::thread;
use std::time::Instant;

use anyhow::{anyhow, Result};
use core_text::{RawChar, Rect};
use pdfium_render::prelude::*;

/// Bitmap em escala de cinza (1 byte por pixel, sem padding).
#[derive(Clone)]
pub struct GrayImage {
    pub w: u32,
    pub h: u32,
    pub px: Vec<u8>,
}

/// Bitmap colorido RGBA8888 (4 bytes por pixel, sem padding).
#[derive(Clone)]
pub struct RgbaImage {
    pub w: u32,
    pub h: u32,
    pub px: Vec<u8>,
}

impl GrayImage {
    pub fn new(w: u32, h: u32, fill: u8) -> Self {
        GrayImage {
            w,
            h,
            px: vec![fill; (w * h) as usize],
        }
    }
    pub fn bytes(&self) -> usize {
        self.px.len()
    }
}

/// Conteúdo extraído de uma página.
pub struct PageText {
    pub width: f32,
    pub height: f32,
    pub chars: Vec<RawChar>,
    /// Caixas de imagens (figuras) em coordenadas da página.
    pub figures: Vec<Rect>,
}

#[derive(Debug, Clone)]
pub struct DocInfo {
    pub page_count: u32,
    pub title: Option<String>,
    pub author: Option<String>,
    /// Tamanho (largura, altura) em pontos de cada página.
    pub sizes: Vec<(f32, f32)>,
}

pub type DocId = u64;

enum Req {
    Open {
        id: DocId,
        file: File,
        reply: Sender<Result<DocInfo>>,
    },
    Close {
        id: DocId,
    },
    /// Renderiza a página inteira em cinza com largura `w` px.
    Render {
        id: DocId,
        page: u32,
        w: u32,
        reply: Sender<Result<GrayImage>>,
    },
    /// Renderiza a página inteira em cores (RGBA) com largura `w` px.
    RenderColor {
        id: DocId,
        page: u32,
        w: u32,
        reply: Sender<Result<RgbaImage>>,
    },
    /// Renderiza uma região (em pontos) da página na escala `scale` (px/pt).
    RenderRegion {
        id: DocId,
        page: u32,
        region: Rect,
        scale: f32,
        reply: Sender<Result<GrayImage>>,
    },
    Extract {
        id: DocId,
        page: u32,
        reply: Sender<Result<PageText>>,
    },
}

/// Handle clonável para a thread do pdfium.
#[derive(Clone)]
pub struct PdfEngine {
    // Dois canais: renderização tem prioridade sobre extração.
    hi: Sender<Req>,
    lo: Sender<Req>,
}

impl PdfEngine {
    /// Inicia a thread do pdfium. `lib` = caminho de libpdfium.so; `None` usa
    /// o carregador do sistema (no Android a lib está no nativeLibraryDir).
    pub fn start(lib: Option<&Path>) -> Result<PdfEngine> {
        let bindings = match lib {
            Some(p) => Pdfium::bind_to_library(p),
            None => Pdfium::bind_to_system_library(),
        }
        .map_err(|e| anyhow!("pdfium: {e:?}"))?;
        let (hi, hrx) = channel();
        let (lo, lrx) = channel();
        // `Pdfium` não é Send em todas as configurações: movemos só os bindings.
        let bindings = SendBox(bindings);
        thread::Builder::new().name("pdfium".into()).spawn(move || {
            let b = bindings;
            let pdfium: &'static Pdfium = Box::leak(Box::new(Pdfium::new(b.0)));
            worker(pdfium, hrx, lrx)
        })?;
        Ok(PdfEngine { hi, lo })
    }

    pub fn open(&self, id: DocId, file: File) -> Result<DocInfo> {
        let (tx, rx) = channel();
        self.hi.send(Req::Open { id, file, reply: tx })?;
        rx.recv()?
    }

    pub fn close(&self, id: DocId) {
        let _ = self.hi.send(Req::Close { id });
    }

    pub fn render(&self, id: DocId, page: u32, w: u32) -> Result<GrayImage> {
        let (tx, rx) = channel();
        self.hi.send(Req::Render { id, page, w, reply: tx })?;
        rx.recv()?
    }

    pub fn render_color(&self, id: DocId, page: u32, w: u32) -> Result<RgbaImage> {
        let (tx, rx) = channel();
        self.hi.send(Req::RenderColor { id, page, w, reply: tx })?;
        rx.recv()?
    }

    pub fn render_region(&self, id: DocId, page: u32, region: Rect, scale: f32) -> Result<GrayImage> {
        let (tx, rx) = channel();
        self.hi.send(Req::RenderRegion {
            id,
            page,
            region,
            scale,
            reply: tx,
        })?;
        rx.recv()?
    }

    /// Extração de texto (fila de baixa prioridade).
    pub fn extract(&self, id: DocId, page: u32) -> Result<PageText> {
        let (tx, rx) = channel();
        self.lo.send(Req::Extract { id, page, reply: tx })?;
        rx.recv()?
    }
}

struct SendBox<T>(T);
unsafe impl<T> Send for SendBox<T> {}

fn worker(pdfium: &'static Pdfium, hi: Receiver<Req>, lo: Receiver<Req>) {
    let mut docs: HashMap<DocId, PdfDocument<'static>> = HashMap::new();
    loop {
        // Prioriza a fila alta; bloqueia curto na baixa para não girar em vão.
        let req = match hi.try_recv() {
            Ok(r) => r,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => return,
            Err(_) => match lo.recv_timeout(std::time::Duration::from_millis(5)) {
                Ok(r) => r,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => match hi.recv_timeout(std::time::Duration::from_millis(20)) {
                    Ok(r) => r,
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                    Err(_) => return,
                },
                Err(_) => match hi.recv() {
                    Ok(r) => r,
                    Err(_) => return,
                },
            },
        };
        match req {
            Req::Open { id, file, reply } => {
                let r = open_doc(pdfium, file).map(|(d, info)| {
                    docs.insert(id, d);
                    info
                });
                let _ = reply.send(r);
            }
            Req::Close { id } => {
                docs.remove(&id);
            }
            Req::Render { id, page, w, reply } => {
                let r = docs
                    .get(&id)
                    .ok_or_else(|| anyhow!("doc {id} fechado"))
                    .and_then(|d| render(d, page, w));
                let _ = reply.send(r);
            }
            Req::RenderColor { id, page, w, reply } => {
                let r = docs
                    .get(&id)
                    .ok_or_else(|| anyhow!("doc {id} fechado"))
                    .and_then(|d| render_color(d, page, w));
                let _ = reply.send(r);
            }
            Req::RenderRegion {
                id,
                page,
                region,
                scale,
                reply,
            } => {
                let r = docs
                    .get(&id)
                    .ok_or_else(|| anyhow!("doc {id} fechado"))
                    .and_then(|d| render_region(d, page, region, scale));
                let _ = reply.send(r);
            }
            Req::Extract { id, page, reply } => {
                let r = docs
                    .get(&id)
                    .ok_or_else(|| anyhow!("doc {id} fechado"))
                    .and_then(|d| extract(d, page));
                let _ = reply.send(r);
            }
        }
    }
}

/// Traduz o erro do pdfium para uma mensagem que o leitor entende.
fn open_error(e: PdfiumError) -> anyhow::Error {
    match e {
        PdfiumError::PdfiumLibraryInternalError(PdfiumInternalError::PasswordError) => {
            anyhow!("PDF protegido por senha — não suportado")
        }
        PdfiumError::PdfiumLibraryInternalError(PdfiumInternalError::FormatError) => {
            anyhow!("o arquivo não parece ser um PDF válido")
        }
        PdfiumError::PdfiumLibraryInternalError(PdfiumInternalError::FileError) => {
            anyhow!("não foi possível ler o arquivo PDF")
        }
        PdfiumError::PdfiumLibraryInternalError(PdfiumInternalError::SecurityError) => {
            anyhow!("este PDF tem restrições de segurança que impedem a abertura")
        }
        e => anyhow!("não foi possível abrir o PDF: {e:?}"),
    }
}

fn open_doc(pdfium: &'static Pdfium, file: File) -> Result<(PdfDocument<'static>, DocInfo)> {
    let doc = pdfium.load_pdf_from_reader(file, None).map_err(open_error)?;
    let pages = doc.pages();
    let n = pages.len() as u32;
    let mut sizes = Vec::with_capacity(n as usize);
    for i in 0..n {
        // page_size não carrega a página inteira.
        let r = pages.page_size(i as PdfPageIndex).map_err(|e| anyhow!("{e:?}"))?;
        sizes.push((r.width().value, r.height().value));
    }
    let title = doc
        .metadata()
        .get(PdfDocumentMetadataTagType::Title)
        .map(|t| t.value().trim().to_string())
        .filter(|t| !t.is_empty());
    let author = doc
        .metadata()
        .get(PdfDocumentMetadataTagType::Author)
        .map(|t| t.value().trim().to_string())
        .filter(|t| !t.is_empty() && !t.eq_ignore_ascii_case("unknown"));
    Ok((
        doc,
        DocInfo {
            page_count: n,
            title,
            author,
            sizes,
        },
    ))
}

/// O pdfium não renderiza em bitmaps `Gray`; renderizamos em BGRx com a flag
/// de escala de cinza (B=G=R) e extraímos um canal.
fn gray_from_bitmap(bmp: &PdfBitmap) -> GrayImage {
    let w = bmp.width() as u32;
    let h = bmp.height() as u32;
    let raw = bmp.as_raw_bytes();
    let stride = if h > 0 { raw.len() / h as usize } else { 0 };
    let mut px = Vec::with_capacity((w * h) as usize);
    for y in 0..h as usize {
        let row = &raw[y * stride..y * stride + w as usize * 4];
        px.extend(row.chunks_exact(4).map(|p| p[1]));
    }
    GrayImage { w, h, px }
}

fn rgba_from_bitmap(bmp: &PdfBitmap) -> RgbaImage {
    let w = bmp.width() as u32;
    let h = bmp.height() as u32;
    let raw = bmp.as_raw_bytes();
    let stride = if h > 0 { raw.len() / h as usize } else { 0 };
    let mut px = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h as usize {
        let row = &raw[y * stride..y * stride + w as usize * 4];
        for p in row.chunks_exact(4) {
            px.extend_from_slice(&[p[2], p[1], p[0], 255]);
        }
    }
    RgbaImage { w, h, px }
}

fn render_color(doc: &PdfDocument, page: u32, w: u32) -> Result<RgbaImage> {
    let t = Instant::now();
    let p = doc.pages().get(page as PdfPageIndex).map_err(|e| anyhow!("{e:?}"))?;
    let cfg = PdfRenderConfig::new()
        .set_target_width(w as Pixels)
        .set_format(PdfBitmapFormat::BGRx)
        .render_form_data(false)
        .render_annotations(true);
    let bmp = p.render_with_config(&cfg).map_err(|e| anyhow!("{e:?}"))?;
    let img = rgba_from_bitmap(&bmp);
    log::debug!("render_color p{page} {}x{} em {:?}", img.w, img.h, t.elapsed());
    Ok(img)
}

/// Detecta se a página 0 de um PDF tem arte visual de capa real (e não apenas
/// uma página branca com texto/folha de rosto).
pub fn has_visual_cover(page_text: &PageText, rgba: &RgbaImage) -> bool {
    let page_area = page_text.width * page_text.height;
    if page_area > 1.0 {
        for fig in &page_text.figures {
            if fig.w() * fig.h() / page_area >= 0.30 {
                return true;
            }
        }
    }
    let total = (rgba.w as usize) * (rgba.h as usize);
    if total == 0 || rgba.px.len() < total * 4 {
        return false;
    }
    let mut non_white = 0usize;
    let mut colorful = 0usize;
    for p in rgba.px.chunks_exact(4) {
        let (r, g, b) = (p[0], p[1], p[2]);
        if !(r > 232 && g > 232 && b > 232) {
            non_white += 1;
        }
        let max_c = r.max(g).max(b);
        let min_c = r.min(g).min(b);
        if max_c - min_c >= 24 {
            colorful += 1;
        }
    }
    let non_white_frac = non_white as f32 / total as f32;
    let colorful_frac = colorful as f32 / total as f32;
    non_white_frac >= 0.28 || colorful_frac >= 0.08
}

fn render(doc: &PdfDocument, page: u32, w: u32) -> Result<GrayImage> {
    let t = Instant::now();
    let p = doc.pages().get(page as PdfPageIndex).map_err(|e| anyhow!("{e:?}"))?;
    let cfg = PdfRenderConfig::new()
        .set_target_width(w as Pixels)
        .set_format(PdfBitmapFormat::BGRx)
        .use_grayscale_rendering(true)
        .render_form_data(false)
        .render_annotations(true);
    let bmp = p.render_with_config(&cfg).map_err(|e| anyhow!("{e:?}"))?;
    let img = gray_from_bitmap(&bmp);
    log::debug!("render p{page} {}x{} em {:?}", img.w, img.h, t.elapsed());
    Ok(img)
}

fn render_region(doc: &PdfDocument, page: u32, region: Rect, scale: f32) -> Result<GrayImage> {
    let p = doc.pages().get(page as PdfPageIndex).map_err(|e| anyhow!("{e:?}"))?;
    let pw = (p.width().value * scale).round() as Pixels;
    let ph = (p.height().value * scale).round() as Pixels;
    let rw = (region.w() * scale).round().max(1.0) as Pixels;
    let rh = (region.h() * scale).round().max(1.0) as Pixels;
    let mut bmp = PdfBitmap::empty(rw, rh, PdfBitmapFormat::BGRx).map_err(|e| anyhow!("{e:?}"))?;
    // O caminho "com form data" usa FPDF_RenderPageBitmap, que respeita a
    // origem negativa (o caminho com matriz ignora `set_origin`).
    let cfg = PdfRenderConfig::new()
        .set_fixed_size(pw, ph)
        .set_origin(-(region.x0 * scale).round() as Pixels, -(region.y0 * scale).round() as Pixels)
        .use_grayscale_rendering(true)
        .render_form_data(true)
        .set_clear_color(PdfColor::WHITE);
    p.render_into_bitmap_with_config(&mut bmp, &cfg).map_err(|e| anyhow!("{e:?}"))?;
    Ok(gray_from_bitmap(&bmp))
}

fn is_mono_font(name: &str, fixed: bool) -> bool {
    if fixed {
        return true;
    }
    let n = name.to_ascii_lowercase();
    [
        "mono",
        "courier",
        "consol",
        "code",
        "menlo",
        "inconsolata",
        "cmtt",
        "sfmono",
        "lmtt",
        "typewriter",
    ]
    .iter()
    .any(|k| n.contains(k))
}

fn extract(doc: &PdfDocument, page: u32) -> Result<PageText> {
    let p = doc.pages().get(page as PdfPageIndex).map_err(|e| anyhow!("{e:?}"))?;
    let height = p.height().value;
    let width = p.width().value;
    let text = p.text().map_err(|e| anyhow!("{e:?}"))?;
    let mut chars = Vec::with_capacity(text.len().max(0) as usize);
    let mut font_cache: HashMap<String, bool> = HashMap::new();
    for ch in text.chars().iter() {
        let c = match ch.unicode_char() {
            Some(c) => c,
            None => continue,
        };
        if c.is_whitespace() {
            chars.push(RawChar::new(' ', Rect::default(), 0.0, false));
            continue;
        }
        let b = match ch.loose_bounds() {
            Ok(b) => b,
            Err(_) => continue,
        };
        let r = Rect::new(b.left().value, height - b.top().value, b.right().value, height - b.bottom().value);
        let name = ch.font_name();
        let mono = match font_cache.get(&name) {
            Some(m) => *m,
            None => {
                let m = is_mono_font(&name, ch.font_is_fixed_pitch());
                font_cache.insert(name, m);
                m
            }
        };
        chars.push(RawChar::new(c, r, ch.scaled_font_size().value, mono));
    }
    // Figuras: objetos de imagem com área relevante.
    let mut figures = Vec::new();
    for o in p.objects().iter() {
        if o.object_type() != PdfPageObjectType::Image {
            continue;
        }
        if let Ok(q) = o.bounds() {
            let b = q.to_rect();
            let r = Rect::new(b.left().value, height - b.top().value, b.right().value, height - b.bottom().value);
            if r.w() * r.h() > 0.02 * width * height {
                figures.push(r);
            }
        }
    }
    Ok(PageText {
        width,
        height,
        chars,
        figures,
    })
}

#[cfg(test)]
mod cover_tests {
    use super::*;

    fn blank_page() -> PageText {
        PageText {
            width: 595.0,
            height: 842.0,
            chars: vec![],
            figures: vec![],
        }
    }

    #[test]
    fn plain_white_text_page_is_not_a_cover() {
        let mut px = vec![255u8; 100 * 100 * 4];
        // Simula 8% de texto preto.
        for i in 0..800 {
            px[i * 4] = 20;
            px[i * 4 + 1] = 20;
            px[i * 4 + 2] = 20;
        }
        let img = RgbaImage { w: 100, h: 100, px };
        assert!(!has_visual_cover(&blank_page(), &img));
    }

    #[test]
    fn colorful_or_dark_cover_is_detected() {
        let mut px = vec![255u8; 100 * 100 * 4];
        for i in 0..1200 {
            px[i * 4] = 30;
            px[i * 4 + 1] = 110;
            px[i * 4 + 2] = 160;
        }
        let img = RgbaImage { w: 100, h: 100, px };
        assert!(has_visual_cover(&blank_page(), &img));

        let dark = RgbaImage {
            w: 100,
            h: 100,
            px: vec![24u8; 100 * 100 * 4],
        };
        assert!(has_visual_cover(&blank_page(), &dark));
    }

    #[test]
    fn large_embedded_figure_counts_as_cover() {
        let mut pt = blank_page();
        pt.figures.push(Rect::new(0.0, 0.0, 400.0, 600.0));
        let white = RgbaImage {
            w: 10,
            h: 10,
            px: vec![255u8; 10 * 10 * 4],
        };
        assert!(has_visual_cover(&pt, &white));
    }

    #[test]
    fn open_errors_are_human_readable() {
        let msg = |e: PdfiumInternalError| open_error(PdfiumError::PdfiumLibraryInternalError(e)).to_string();
        assert_eq!(msg(PdfiumInternalError::FormatError), "o arquivo não parece ser um PDF válido");
        assert_eq!(msg(PdfiumInternalError::PasswordError), "PDF protegido por senha — não suportado");
        assert_eq!(msg(PdfiumInternalError::FileError), "não foi possível ler o arquivo PDF");
        assert!(msg(PdfiumInternalError::SecurityError).contains("segurança"));
        // Erros desconhecidos mantêm o detalhe técnico para depuração.
        assert!(msg(PdfiumInternalError::Unknown).starts_with("não foi possível abrir o PDF:"));
    }
}
