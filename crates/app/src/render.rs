//! Thread de renderização: páginas PDF (por região, com cache LRU em cinza)
//! e páginas Reflow (texto disposto com fontdue + recortes do PDF).

use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::Instant;

use core_pdf::GrayImage;
use core_text::{Kind, Rect};
use image_fx::Fx;
use slint::{Rgba8Pixel, SharedPixelBuffer};
use store::Store;
use ui_logic::reflow::{self, InWord, Item, LaidWord, Style};

use crate::shared::Shared;

pub static SERIF: &[u8] = include_bytes!("../fonts/NotoSerif-Medium.ttf");

#[derive(Clone, Debug)]
pub enum RenderReq {
    Pdf {
        id: u64,
        book: i64,
        page: u32,
        region: Rect,
        scale: f32,
        fx: Fx,
        prefetch: bool,
    },
    Reflow {
        id: u64,
        book: i64,
        page: u32,
        width: u32,
        font_px: f32,
        pt: bool,
        fx: Fx,
    },
}

pub struct RenderOut {
    pub id: u64,
    pub gray: Arc<GrayImage>,
    pub rgba: SharedPixelBuffer<Rgba8Pixel>,
    /// Reflow: palavras dispostas (px físicos) com índice do segmento na página.
    pub words: Option<Vec<LaidWord>>,
    pub ms: f64,
}

#[derive(Clone)]
pub struct Renderer {
    tx: Sender<RenderReq>,
}

impl Renderer {
    pub fn start(sh: Arc<Shared>, budget: usize) -> Renderer {
        let (tx, rx) = channel();
        std::thread::Builder::new()
            .name("render".into())
            .spawn(move || run(sh, rx, budget))
            .unwrap();
        Renderer { tx }
    }
    pub fn send(&self, r: RenderReq) {
        let _ = self.tx.send(r);
    }
}

struct Cache {
    items: Vec<((i64, u32, [i32; 5]), Arc<GrayImage>)>,
    bytes: usize,
    budget: usize,
}

impl Cache {
    fn key(book: i64, page: u32, r: &Rect, scale: f32) -> (i64, u32, [i32; 5]) {
        (
            book,
            page,
            [r.x0 as i32, r.y0 as i32, r.x1 as i32, r.y1 as i32, (scale * 1000.0) as i32],
        )
    }
    fn get(&mut self, k: &(i64, u32, [i32; 5])) -> Option<Arc<GrayImage>> {
        let i = self.items.iter().position(|(kk, _)| kk == k)?;
        let it = self.items.remove(i);
        let v = it.1.clone();
        self.items.push(it);
        Some(v)
    }
    fn put(&mut self, k: (i64, u32, [i32; 5]), v: Arc<GrayImage>) {
        self.bytes += v.bytes();
        self.items.push((k, v));
        while self.bytes > self.budget && self.items.len() > 1 {
            let (_, old) = self.items.remove(0);
            self.bytes -= old.bytes();
        }
    }
}

pub fn to_rgba(gray: &GrayImage, theme: image_fx::Theme) -> SharedPixelBuffer<Rgba8Pixel> {
    let mut buf = SharedPixelBuffer::<Rgba8Pixel>::new(gray.w, gray.h);
    let mut tmp = Vec::new();
    image_fx::to_rgba(&gray.px, theme, &mut tmp);
    buf.make_mut_bytes().copy_from_slice(&tmp);
    buf
}

fn run(sh: Arc<Shared>, rx: Receiver<RenderReq>, budget: usize) {
    let mut cache = Cache {
        items: Vec::new(),
        bytes: 0,
        budget,
    };
    let font = reflow::load_font(SERIF).expect("fonte");
    let store = match Store::open(&sh.paths.db) {
        Ok(s) => s,
        Err(e) => {
            log::error!("render: {e:#}");
            return;
        }
    };
    while let Ok(first) = rx.recv() {
        // Último pedido visível vence; pré-carregamentos ficam para depois.
        let mut main: Option<RenderReq> = None;
        let mut pre: Vec<RenderReq> = Vec::new();
        for r in std::iter::once(first).chain(rx.try_iter()) {
            match r {
                RenderReq::Pdf { prefetch: true, .. } => pre.push(r),
                _ => main = Some(r),
            }
        }
        if let Some(r) = main {
            handle(&sh, &store, &font, &mut cache, r);
        }
        for r in pre {
            if let RenderReq::Pdf {
                book, page, region, scale, ..
            } = r
            {
                let k = Cache::key(book, page, &region, scale);
                if cache.get(&k).is_none() {
                    if let Ok(img) = sh.pdf.render_region(book as u64, page, region, scale) {
                        cache.put(k, Arc::new(img));
                    }
                }
            }
        }
    }
}

fn handle(sh: &Shared, store: &Store, font: &fontdue::Font, cache: &mut Cache, r: RenderReq) {
    let t = Instant::now();
    match r {
        RenderReq::Pdf {
            id,
            book,
            page,
            region,
            scale,
            fx,
            ..
        } => {
            let k = Cache::key(book, page, &region, scale);
            let raw = match cache.get(&k) {
                Some(v) => v,
                None => match sh.pdf.render_region(book as u64, page, region, scale) {
                    Ok(img) => {
                        let a = Arc::new(img);
                        cache.put(k, a.clone());
                        a
                    }
                    Err(e) => {
                        log::error!("render p{page}: {e:#}");
                        return;
                    }
                },
            };
            let mut g = (*raw).clone();
            image_fx::apply(&mut g.px, g.w as usize, g.h as usize, &fx);
            let rgba = to_rgba(&g, fx.theme);
            let ms = t.elapsed().as_secs_f64() * 1000.0;
            deliver(RenderOut {
                id,
                gray: Arc::new(g),
                rgba,
                words: None,
                ms,
            });
        }
        RenderReq::Reflow {
            id,
            book,
            page,
            width,
            font_px,
            pt,
            fx,
        } => {
            let segs = store.page_segments(book, page).unwrap_or_default();
            let margin = (font_px * 1.2).round();
            let avail = width as f32 - 2.0 * margin;
            // Recortes de código/fórmula/figura.
            let mut crops: Vec<(usize, GrayImage)> = Vec::new();
            for (i, s) in segs.iter().enumerate() {
                if s.kind != Kind::Text && s.bbox.w() > 1.0 {
                    let sc = (avail / s.bbox.w()).min(3.0);
                    let r = Rect::new(s.bbox.x0 - 2.0, s.bbox.y0 - 2.0, s.bbox.x1 + 2.0, s.bbox.y1 + 2.0);
                    if let Ok(mut img) = sh.pdf.render_region(book as u64, page, r, sc) {
                        image_fx::apply(
                            &mut img.px,
                            img.w as usize,
                            img.h as usize,
                            &Fx {
                                theme: image_fx::Theme::Paper,
                                ..fx
                            },
                        );
                        crops.push((i, img));
                    }
                }
            }
            let mut items: Vec<Item> = Vec::new();
            let mut cur: Vec<InWord> = Vec::new();
            let mut cur_para = None;
            for (i, s) in segs.iter().enumerate() {
                if s.kind != Kind::Text {
                    if !cur.is_empty() {
                        items.push(Item::Para(std::mem::take(&mut cur)));
                    }
                    if let Some((_, img)) = crops.iter().find(|(ci, _)| *ci == i) {
                        items.push(Item::Image {
                            w: img.w,
                            h: img.h,
                            px: &img.px,
                            seg: i,
                        });
                    }
                    cur_para = None;
                    continue;
                }
                if cur_para.is_some() && cur_para != Some(s.para) && !cur.is_empty() {
                    items.push(Item::Para(std::mem::take(&mut cur)));
                }
                cur_para = Some(s.para);
                match (&s.text_pt, pt) {
                    (Some(t), true) => {
                        let mut off = 0usize;
                        for w in t.split(' ') {
                            if !w.is_empty() {
                                cur.push(InWord {
                                    text: w,
                                    seg: i,
                                    start: off as u32,
                                    end: (off + w.len()) as u32,
                                });
                            }
                            off += w.len() + 1;
                        }
                    }
                    _ => {
                        let mut last = u32::MAX;
                        for sp in &s.spans {
                            if sp.start == last {
                                continue;
                            }
                            last = sp.start;
                            cur.push(InWord {
                                text: &s.text_en[sp.start as usize..sp.end as usize],
                                seg: i,
                                start: sp.start,
                                end: sp.end,
                            });
                        }
                    }
                }
            }
            if !cur.is_empty() {
                items.push(Item::Para(cur));
            }
            let st = Style {
                size: font_px,
                line_height: 1.45,
                margin,
                para_gap: font_px * 0.7,
            };
            let laid = reflow::layout(font, &st, width, &items);
            let mut g = GrayImage {
                w: laid.w,
                h: laid.h,
                px: laid.px,
            };
            if fx.contrast != image_fx::Contrast::Normal {
                image_fx::apply(
                    &mut g.px,
                    g.w as usize,
                    g.h as usize,
                    &Fx {
                        thicken: false,
                        whiten: false,
                        ..fx
                    },
                );
            }
            let rgba = to_rgba(&g, fx.theme);
            let ms = t.elapsed().as_secs_f64() * 1000.0;
            deliver(RenderOut {
                id,
                gray: Arc::new(g),
                rgba,
                words: Some(laid.words),
                ms,
            });
        }
    }
}

fn deliver(out: RenderOut) {
    let _ = slint::invoke_from_event_loop(move || crate::controller::on_render(out));
}
