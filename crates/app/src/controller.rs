//! Controlador da interface: liga a UI Slint ao estado do leitor.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

use core_pdf::GrayImage;
use core_text::{hittest, Rect};
use image_fx::{Contrast, Fx, Theme as FxTheme};
use slint::{ComponentHandle, Image, Model, ModelRc, SharedString, VecModel};
use store::{SegRow, Store};
use ui_logic::gesture::{Gesture, Recognizer};
use ui_logic::view::PageView;

use crate::events::{SysMsg, UiMsg};
use crate::render::{RenderOut, RenderReq, Renderer};
use crate::shared::Shared;
use crate::{AppWindow, BookItem, Box as UiBox, Pair, Theme, WordChip};

thread_local! {
    static CTL: RefCell<Option<Ctl>> = const { RefCell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut Ctl) -> R) -> Option<R> {
    CTL.with(|c| match c.try_borrow_mut() {
        Ok(mut g) => g.as_mut().map(f),
        Err(_) => {
            log::warn!("controlador ocupado (reentrância)");
            None
        }
    })
}

pub fn on_sys(m: SysMsg) {
    with(|c| c.sys(m));
}
pub fn on_msg(m: UiMsg) {
    with(|c| c.msg(m));
}
pub fn on_render(o: RenderOut) {
    with(|c| c.rendered(o));
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub contrast: i32,
    pub thicken: bool,
    pub whiten: bool,
    pub autocrop: bool,
    pub theme: i32,
    pub reflow_font: i32,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            contrast: 0,
            thicken: false,
            whiten: false,
            autocrop: true,
            theme: 0,
            reflow_font: 24,
        }
    }
}

impl Settings {
    fn load(p: &std::path::Path) -> Settings {
        let d = Settings::default();
        let Ok(t) = std::fs::read_to_string(p) else { return d };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&t) else {
            return d;
        };
        let i = |k: &str, def: i32| v.get(k).and_then(|x| x.as_i64()).map(|x| x as i32).unwrap_or(def);
        let b = |k: &str, def: bool| v.get(k).and_then(|x| x.as_bool()).unwrap_or(def);
        Settings {
            contrast: i("contrast", d.contrast),
            thicken: b("thicken", d.thicken),
            whiten: b("whiten", d.whiten),
            autocrop: b("autocrop", d.autocrop),
            theme: i("theme", d.theme),
            reflow_font: i("reflow_font", d.reflow_font),
        }
    }
    fn save(&self, p: &std::path::Path) {
        let v = serde_json::json!({
            "contrast": self.contrast, "thicken": self.thicken, "whiten": self.whiten,
            "autocrop": self.autocrop, "theme": self.theme, "reflow_font": self.reflow_font,
        });
        let _ = std::fs::write(p, v.to_string());
    }
    pub fn fx(&self) -> Fx {
        Fx {
            contrast: match self.contrast {
                1 => Contrast::Strong,
                2 => Contrast::Max,
                _ => Contrast::Normal,
            },
            thicken: self.thicken,
            whiten: self.whiten,
            theme: match self.theme {
                1 => FxTheme::Sepia,
                2 => FxTheme::Inverted,
                _ => FxTheme::Paper,
            },
        }
    }
}

#[derive(Clone, Debug)]
struct HitWord {
    /// Coordenadas de conteúdo: pontos PDF (modo PDF) ou px físicos (Reflow).
    rect: Rect,
    seg: usize,
    start: u32,
    end: u32,
}

struct OpenBook {
    id: i64,
    title: String,
    pages: u32,
    sizes: Vec<(f32, f32)>,
    crop: Option<Rect>,
}

struct Disp {
    gray: Arc<GrayImage>,
    /// PDF: região (pontos) que o bitmap cobre; Reflow: (0,0,w,h) em px físicos.
    region: Rect,
    scale: f32,
}

#[derive(Clone, Debug, PartialEq)]
enum CardState {
    None,
    Word {
        word: String,
        seg: Option<usize>,
        phrase: Option<Vec<String>>,
    },
    Sentence {
        a: usize,
        b: usize,
    },
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum DragMode {
    None,
    Pan,
    HandleA,
    HandleB,
}

pub struct Ctl {
    ui: slint::Weak<AppWindow>,
    sh: Arc<Shared>,
    store: Store,
    lex: Option<lexicon::Lexicon>,
    renderer: Renderer,
    settings: Settings,
    book: Option<OpenBook>,
    page: u32,
    mode: i32,
    view: PageView,
    reflow_scroll: f32,
    reflow_h: f32,
    disp: Option<Disp>,
    req_id: u64,
    segs: Vec<SegRow>,
    hit: Vec<HitWord>,
    sel: Option<(usize, usize)>,
    card: CardState,
    card_prev: CardState,
    rec: Recognizer,
    t0: Instant,
    timer: slint::Timer,
    drag: DragMode,
    /// Toque longo: ponto inicial e se o dedo já se moveu de verdade.
    long_at: Option<(f32, f32, bool)>,
    handles: bool,
    toast_timer: slint::Timer,
    pub dpr: f32,
    pub last_render_ms: f64,
}

fn now_ms(t0: Instant) -> u64 {
    t0.elapsed().as_millis() as u64
}

fn ubox(r: &Rect) -> UiBox {
    UiBox {
        x: r.x0,
        y: r.y0,
        w: r.w(),
        h: r.h(),
    }
}

pub fn install(ui: &AppWindow, sh: Arc<Shared>, renderer: Renderer, dpr: f32) -> anyhow::Result<()> {
    let store = Store::open(&sh.paths.db)?;
    let settings = Settings::load(&sh.paths.data.join("settings.json"));
    let ctl = Ctl {
        ui: ui.as_weak(),
        sh,
        store,
        lex: None,
        renderer,
        settings,
        book: None,
        page: 0,
        mode: 0,
        view: PageView::new(Rect::new(0.0, 0.0, 595.0, 842.0), 800.0, 1200.0),
        reflow_scroll: 0.0,
        reflow_h: 0.0,
        disp: None,
        req_id: 0,
        segs: Vec::new(),
        hit: Vec::new(),
        sel: None,
        card: CardState::None,
        card_prev: CardState::None,
        rec: Recognizer::new(14.0, 450, 90.0),
        t0: Instant::now(),
        timer: slint::Timer::default(),
        drag: DragMode::None,
        long_at: None,
        handles: false,
        toast_timer: slint::Timer::default(),
        dpr,
        last_render_ms: 0.0,
    };
    CTL.with(|c| *c.borrow_mut() = Some(ctl));
    wire(ui);
    with(|c| {
        c.apply_settings_ui();
        c.refresh_library();
    });
    crate::events::ui_ready();
    Ok(())
}

fn wire(ui: &AppWindow) {
    ui.on_open_book(|id| {
        with(|c| c.open_book(id as i64));
    });
    ui.on_remove_book(|id| {
        with(|c| c.remove_book(id as i64));
    });
    ui.on_add_book(|| crate::host::pick_book());
    ui.on_pointer(|k, x, y| {
        with(|c| c.pointer(k, x, y));
    });
    ui.on_prev_page(|| {
        with(|c| c.turn(-1));
    });
    ui.on_next_page(|| {
        with(|c| c.turn(1));
    });
    ui.on_go_library(|| {
        with(|c| c.go_library());
    });
    ui.on_set_mode(|m| {
        with(|c| c.set_mode(m));
    });
    ui.on_zoom(|d| {
        with(|c| c.zoom(d));
    });
    ui.on_toggle_settings(|| {
        with(|c| {
            if let Some(ui) = c.ui.upgrade() {
                ui.set_settings_open(!ui.get_settings_open());
            }
        });
    });
    ui.on_set_contrast(|v| {
        with(|c| c.change(|s| s.contrast = v));
    });
    ui.on_toggle_thicken(|| {
        with(|c| c.change(|s| s.thicken = !s.thicken));
    });
    ui.on_toggle_whiten(|| {
        with(|c| c.change(|s| s.whiten = !s.whiten));
    });
    ui.on_toggle_autocrop(|| {
        with(|c| c.change(|s| s.autocrop = !s.autocrop));
    });
    ui.on_set_theme(|v| {
        with(|c| c.change(|s| s.theme = v));
    });
    ui.on_font(|d| {
        with(|c| c.change(|s| s.reflow_font = (s.reflow_font + d).clamp(16, 44)));
    });
    ui.on_close_card(|| {
        with(|c| c.close_card());
    });
    ui.on_card_back(|| {
        with(|c| {
            let prev = std::mem::replace(&mut c.card_prev, CardState::None);
            c.show_card(prev);
        });
    });
    ui.on_chip_tapped(|i| {
        with(|c| c.chip_tapped(i as usize));
    });
    ui.on_ocr_now(|| {
        with(|c| {
            if let Some(b) = &c.book {
                *c.sh.ocr_now.lock().unwrap() = Some((b.id, c.page));
                c.sh.notify();
                c.toast("Reconhecendo texto da página…");
            }
        });
    });
    ui.on_reader_resized(|| {
        with(|c| c.layout_changed());
    });
}

/// Trata o botão Voltar. Retorna true se consumiu.
pub fn back() -> bool {
    with(|c| {
        let ui = c.ui.upgrade()?;
        if c.card != CardState::None {
            c.close_card();
            return Some(true);
        }
        if ui.get_settings_open() {
            ui.set_settings_open(false);
            return Some(true);
        }
        if ui.get_screen() == 1 {
            c.go_library();
            return Some(true);
        }
        Some(false)
    })
    .flatten()
    .unwrap_or(false)
}

pub fn save_position() {
    with(|c| c.save_position());
}

impl Ctl {
    fn toast(&mut self, t: &str) {
        let Some(ui) = self.ui.upgrade() else { return };
        ui.set_toast(t.into());
        let w = self.ui.clone();
        self.toast_timer
            .start(slint::TimerMode::SingleShot, Duration::from_millis(2600), move || {
                if let Some(ui) = w.upgrade() {
                    ui.set_toast("".into());
                }
            });
    }

    fn lex(&mut self) -> Option<&lexicon::Lexicon> {
        if self.lex.is_none() && self.sh.assets_ready.load(Ordering::SeqCst) {
            self.lex = lexicon::Lexicon::open(&self.sh.paths.lexicon).ok();
        }
        self.lex.as_ref()
    }

    // ---------- sistema ----------

    fn sys(&mut self, m: SysMsg) {
        match m {
            SysMsg::BookPicked { fd, uri, name } => {
                self.toast("Adicionando livro…");
                let sh = self.sh.clone();
                std::thread::spawn(move || {
                    use std::os::fd::FromRawFd;
                    let f = unsafe { std::fs::File::from_raw_fd(fd) };
                    match add_book(&sh, f, &uri, &name) {
                        Ok((id, existed)) => crate::events::to_ui(UiMsg::BookAdded { id, existed }),
                        Err(e) => crate::events::to_ui(UiMsg::Toast(format!("{e:#}"))),
                    }
                });
            }
            SysMsg::Battery { .. } => {}
        }
    }

    fn msg(&mut self, m: UiMsg) {
        match m {
            UiMsg::BookAdded { id, existed } => {
                self.refresh_library();
                if existed {
                    self.toast("Este livro já estava na biblioteca.");
                }
                self.open_book(id);
            }
            UiMsg::Toast(t) => self.toast(&t),
            UiMsg::Progress => {
                self.refresh_library();
                self.update_status();
            }
            UiMsg::AssetsReady => {
                self.lex();
            }
            UiMsg::PageReady { book, page } | UiMsg::Translated { book, page } => {
                let is_cur = self.book.as_ref().map(|b| b.id == book).unwrap_or(false) && page == self.page;
                if is_cur {
                    let pt_mode = self.mode == 2;
                    self.load_segments();
                    if self.mode != 0 && (pt_mode || self.disp.is_none() || self.hit.is_empty()) {
                        self.request_render();
                    }
                    let card = self.card.clone();
                    if card != CardState::None {
                        self.show_card(card);
                    }
                    self.update_page_message();
                }
                self.update_status();
            }
        }
    }

    // ---------- biblioteca ----------

    fn status_text(&self, b: &store::Book) -> String {
        let Ok(p) = self.store.progress(b.id) else { return String::new() };
        let pct = (p.fraction() * 100.0).round() as i32;
        let mut s = if b.status == "ready" {
            "Pronto — traduzido".to_string()
        } else if p.pages_done < p.pages_total {
            format!("Preparando {pct}%")
        } else if p.segs_done < p.segs_total {
            if self.sh.may_translate() {
                format!("Traduzindo {pct}%")
            } else {
                format!("Pausado (bateria baixa) {pct}%")
            }
        } else {
            "Pronto".to_string()
        };
        if p.ocr_pending > 0 {
            s.push_str(&format!(" · {} pág. escaneadas (OCR ao carregar)", p.ocr_pending));
        }
        format!("{s} · {} páginas", b.page_count)
    }

    fn refresh_library(&mut self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let books = self.store.books().unwrap_or_default();
        let items: Vec<BookItem> = books
            .iter()
            .map(|b| {
                let cover = self.store.cover(b.id).ok().flatten();
                let img = cover.as_deref().and_then(crate::worker::decode_cover).map(|(w, h, px)| {
                    let g = GrayImage { w, h, px: px.to_vec() };
                    Image::from_rgba8(crate::render::to_rgba(&g, FxTheme::Paper))
                });
                BookItem {
                    id: b.id as i32,
                    title: b.title.clone().into(),
                    status: self.status_text(b).into(),
                    has_cover: img.is_some(),
                    cover: img.unwrap_or_default(),
                }
            })
            .collect();
        ui.set_books(ModelRc::new(VecModel::from(items)));
        let info = if !self.sh.assets_ready.load(Ordering::SeqCst) {
            "Preparando dicionário e tradutor (primeira execução)…"
        } else {
            ""
        };
        ui.set_library_info(info.into());
    }

    fn remove_book(&mut self, id: i64) {
        self.sh.forget(id);
        let _ = self.store.delete_book(id);
        self.refresh_library();
        self.toast("Livro removido da biblioteca (o PDF não foi apagado).");
    }

    fn go_library(&mut self) {
        self.save_position();
        self.close_card();
        self.book = None;
        self.sh.current_book.store(0, Ordering::SeqCst);
        if let Some(ui) = self.ui.upgrade() {
            ui.set_screen(0);
            ui.set_settings_open(false);
        }
        self.refresh_library();
    }

    fn save_position(&mut self) {
        if let Some(b) = &self.book {
            let _ = self.store.set_last_page(b.id, self.page);
            let _ = self.store.set_view_mode(
                b.id,
                match self.mode {
                    1 => "reflow_en",
                    2 => "reflow_pt",
                    _ => "pdf",
                },
            );
        }
    }

    // ---------- leitor ----------

    fn open_book(&mut self, id: i64) {
        let Ok(Some(b)) = self.store.book(id) else { return };
        if let Err(e) = self.sh.ensure_open(id, &b.uri) {
            self.toast(&format!("{e:#}"));
            return;
        }
        let sizes: Vec<(f32, f32)> = (0..b.page_count)
            .map(|p| self.store.page_size(id, p).unwrap_or((595.0, 842.0)))
            .collect();
        let crop = self.store.crop(id).ok().flatten();
        self.book = Some(OpenBook {
            id,
            title: b.title.clone(),
            pages: b.page_count,
            sizes,
            crop,
        });
        self.mode = match b.view_mode.as_str() {
            "reflow_en" => 1,
            "reflow_pt" => 2,
            _ => 0,
        };
        self.sh.current_book.store(id, Ordering::SeqCst);
        if let Some(ui) = self.ui.upgrade() {
            ui.set_screen(1);
            ui.set_mode(self.mode);
        }
        self.view.zoom = 1.0;
        self.goto(b.last_page.min(b.page_count.saturating_sub(1)));
    }

    fn crop_for(&self, page: u32) -> Rect {
        let b = self.book.as_ref().unwrap();
        let (pw, ph) = b.sizes.get(page as usize).copied().unwrap_or((595.0, 842.0));
        let full = Rect::new(0.0, 0.0, pw, ph);
        if !self.settings.autocrop {
            return full;
        }
        match b.crop {
            Some(c) => Rect::new(c.x0.max(0.0), c.y0.max(0.0), c.x1.min(pw), c.y1.min(ph)),
            None => full,
        }
    }

    fn goto(&mut self, page: u32) {
        let Some(b) = &self.book else { return };
        if b.crop.is_none() {
            let id = b.id;
            if let Ok(c) = self.store.crop(id) {
                self.book.as_mut().unwrap().crop = c;
            }
        }
        let pages = self.book.as_ref().unwrap().pages;
        self.page = page.min(pages.saturating_sub(1));
        self.sh.current_page.store(self.page, Ordering::SeqCst);
        self.sh.notify();
        self.close_card();
        self.disp = None;
        self.reflow_scroll = 0.0;
        let (vw, vh) = self.view_size();
        let zoom = self.view.zoom;
        self.view = PageView::new(self.crop_for(self.page), vw, vh);
        if zoom > 1.0 {
            self.view.set_zoom(zoom, 0.0, 0.0);
        }
        self.load_segments();
        if let Some(ui) = self.ui.upgrade() {
            ui.set_page_label(format!("{} / {}", self.page + 1, pages).into());
            ui.set_page_image(Image::default());
            ui.set_highlights(ModelRc::default());
        }
        self.request_render();
        self.prefetch();
        self.update_status();
        self.update_page_message();
        if self.page % 5 == 0 {
            self.save_position();
        }
    }

    fn update_page_message(&mut self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let Some(b) = &self.book else { return };
        let state = self.store.page_state(b.id, self.page).unwrap_or(store::PageState::Pending);
        let (msg, ocr) = match state {
            store::PageState::NeedsOcr if self.mode != 0 || self.segs.is_empty() => (
                "Página escaneada (sem texto). O OCR roda sozinho quando o aparelho estiver carregando.".to_string(),
                cfg!(feature = "ocr"),
            ),
            store::PageState::Pending if self.mode != 0 => ("Preparando o texto desta página…".to_string(), false),
            _ if self.mode != 0 && self.segs.is_empty() => ("Esta página não tem texto.".to_string(), false),
            _ => (String::new(), false),
        };
        ui.set_page_message(msg.into());
        ui.set_page_needs_ocr(ocr);
    }

    fn update_status(&mut self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let Some(b) = &self.book else { return };
        let Ok(Some(bk)) = self.store.book(b.id) else { return };
        let s = self.status_text(&bk);
        ui.set_book_status(s.split(" · ").next().unwrap_or("").into());
    }

    fn view_size(&self) -> (f32, f32) {
        match self.ui.upgrade() {
            Some(ui) => (ui.get_reader_width().max(100.0), ui.get_reader_height().max(100.0)),
            None => (800.0, 1200.0),
        }
    }

    fn layout_changed(&mut self) {
        if self.book.is_none() {
            return;
        }
        let (vw, vh) = self.view_size();
        if (vw - self.view.view_w).abs() < 1.0 && (vh - self.view.view_h).abs() < 1.0 {
            return;
        }
        let z = self.view.zoom;
        self.view = PageView::new(self.crop_for(self.page), vw, vh);
        if z > 1.0 {
            self.view.set_zoom(z, 0.0, 0.0);
        }
        self.disp = None;
        self.load_segments();
        self.request_render();
    }

    fn load_segments(&mut self) {
        let Some(b) = &self.book else { return };
        self.segs = self.store.page_segments(b.id, self.page).unwrap_or_default();
        if self.mode == 0 {
            self.hit = self
                .segs
                .iter()
                .enumerate()
                .flat_map(|(i, s)| {
                    s.spans.iter().map(move |sp| HitWord {
                        rect: sp.bbox,
                        seg: i,
                        start: sp.start,
                        end: sp.end,
                    })
                })
                .collect();
        }
        self.update_highlights();
    }

    fn render_region_for_view(&self) -> Rect {
        if self.view.zoom <= 1.0 + 1e-3 {
            return self.view.crop;
        }
        let v = self.view.visible_region();
        let (mw, mh) = (v.w() * 0.5, v.h() * 0.5);
        let c = self.view.crop;
        Rect::new(
            (v.x0 - mw).max(c.x0),
            (v.y0 - mh).max(c.y0),
            (v.x1 + mw).min(c.x1),
            (v.y1 + mh).min(c.y1),
        )
    }

    fn request_render(&mut self) {
        let Some(b) = &self.book else { return };
        self.req_id += 1;
        let fx = self.settings.fx();
        if self.mode == 0 {
            let region = self.render_region_for_view();
            let scale = self.view.scale() * self.dpr;
            self.renderer.send(RenderReq::Pdf {
                id: self.req_id,
                book: b.id,
                page: self.page,
                region,
                scale,
                fx,
                prefetch: false,
            });
        } else {
            let (vw, _) = self.view_size();
            self.renderer.send(RenderReq::Reflow {
                id: self.req_id,
                book: b.id,
                page: self.page,
                width: (vw * self.dpr) as u32,
                font_px: self.settings.reflow_font as f32 * self.dpr,
                pt: self.mode == 2,
                fx,
            });
        }
    }

    fn prefetch(&mut self) {
        if self.sh.low_ram || self.mode != 0 {
            return;
        }
        let Some(b) = &self.book else { return };
        let next = self.page + 1;
        if next >= b.pages {
            return;
        }
        let (vw, vh) = self.view_size();
        let v = PageView::new(self.crop_for(next), vw, vh);
        self.renderer.send(RenderReq::Pdf {
            id: 0,
            book: b.id,
            page: next,
            region: v.crop,
            scale: v.scale() * self.dpr,
            fx: self.settings.fx(),
            prefetch: true,
        });
    }

    fn rendered(&mut self, o: RenderOut) {
        if o.id != self.req_id || self.book.is_none() {
            return;
        }
        self.last_render_ms = o.ms;
        let Some(ui) = self.ui.upgrade() else { return };
        let (w, h) = (o.gray.w as f32, o.gray.h as f32);
        if self.mode == 0 {
            let region = self.render_region_for_view();
            self.disp = Some(Disp {
                gray: o.gray,
                region,
                scale: self.view.scale() * self.dpr,
            });
        } else {
            self.reflow_h = h / self.dpr;
            if let Some(words) = o.words {
                self.hit = words
                    .into_iter()
                    .map(|w| HitWord {
                        rect: w.rect,
                        seg: w.seg,
                        start: w.start,
                        end: w.end,
                    })
                    .collect();
            }
            self.disp = Some(Disp {
                gray: o.gray,
                region: Rect::new(0.0, 0.0, w, h),
                scale: 1.0,
            });
        }
        ui.set_page_image(Image::from_rgba8(o.rgba));
        self.place_image();
        if self.mode == 0 {
            let c = self.view.crop;
            log::info!(
                "VIEW page={} crop={},{},{},{} scale={} pan={},{} dpr={} render_ms={:.0}",
                self.page,
                c.x0,
                c.y0,
                c.x1,
                c.y1,
                self.view.scale(),
                self.view.pan_x,
                self.view.pan_y,
                self.dpr,
                o.ms
            );
        }
        self.update_highlights();
    }

    fn place_image(&mut self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let Some(d) = &self.disp else { return };
        let r = if self.mode == 0 {
            self.view.rect_to_screen(&d.region)
        } else {
            let (vw, vh) = self.view_size();
            self.reflow_scroll = self.reflow_scroll.clamp((vh - self.reflow_h).min(0.0), 0.0);
            Rect::new(0.0, self.reflow_scroll, vw, self.reflow_scroll + self.reflow_h)
        };
        ui.set_page_rect(ubox(&r));
    }

    /// Conteúdo → tela.
    fn to_screen(&self, r: &Rect) -> Rect {
        if self.mode == 0 {
            self.view.rect_to_screen(r)
        } else {
            let s = 1.0 / self.dpr;
            Rect::new(r.x0 * s, r.y0 * s + self.reflow_scroll, r.x1 * s, r.y1 * s + self.reflow_scroll)
        }
    }

    /// Tela → conteúdo, e o raio de snap (6 mm) em unidades de conteúdo.
    fn to_content(&self, x: f32, y: f32) -> (f32, f32, f32) {
        let snap_px = 36.0 / self.dpr; // ~6 mm a 150 dpi
        if self.mode == 0 {
            let (px, py) = self.view.to_page(x, y);
            (px, py, snap_px / self.view.scale())
        } else {
            (x * self.dpr, (y - self.reflow_scroll) * self.dpr, snap_px * self.dpr)
        }
    }

    fn word_at(&self, x: f32, y: f32) -> Option<usize> {
        let (cx, cy, r) = self.to_content(x, y);
        let rects: Vec<Rect> = self.hit.iter().map(|h| h.rect).collect();
        hittest::nearest(&rects, cx, cy, r)
    }

    fn inside_word(&self, x: f32, y: f32) -> bool {
        let (cx, cy, _) = self.to_content(x, y);
        self.hit.iter().any(|h| h.rect.contains(cx, cy))
    }

    fn word_text(&self, i: usize) -> String {
        let h = &self.hit[i];
        let s = &self.segs[h.seg];
        let t = if self.mode == 2 {
            s.text_pt.as_deref().unwrap_or(&s.text_en)
        } else {
            &s.text_en
        };
        t.get(h.start as usize..h.end as usize).unwrap_or("").to_string()
    }

    fn update_highlights(&mut self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let mut boxes = Vec::new();
        let (mut ha, mut hb) = (None, None);
        if let Some((a, b)) = self.sel {
            for i in a..=b.min(self.hit.len().saturating_sub(1)) {
                let r = self.to_screen(&self.hit[i].rect);
                boxes.push(ubox(&r));
            }
            if a < self.hit.len() && b < self.hit.len() {
                let ra = self.to_screen(&self.hit[a].rect);
                let rb = self.to_screen(&self.hit[b].rect);
                ha = Some(UiBox {
                    x: ra.x0,
                    y: ra.y1,
                    w: 0.0,
                    h: 0.0,
                });
                hb = Some(UiBox {
                    x: rb.x1,
                    y: rb.y1,
                    w: 0.0,
                    h: 0.0,
                });
            }
        } else if let CardState::Word { seg: Some(_), .. } = &self.card {
            // Destaque da palavra tocada é feito em select_word.
        }
        ui.set_highlights(ModelRc::new(VecModel::from(boxes)));
        let ha = if self.handles { ha } else { None };
        ui.set_show_handles(ha.is_some());
        if let (Some(a), Some(b)) = (ha, hb) {
            ui.set_handle_a(a);
            ui.set_handle_b(b);
        }
    }

    fn turn(&mut self, d: i32) {
        let Some(b) = &self.book else { return };
        let p = self.page as i64 + d as i64;
        if p < 0 || p >= b.pages as i64 {
            return;
        }
        self.goto(p as u32);
    }

    fn set_mode(&mut self, m: i32) {
        if self.book.is_none() || m == self.mode {
            return;
        }
        self.mode = m;
        if let Some(ui) = self.ui.upgrade() {
            ui.set_mode(m);
        }
        self.save_position();
        let p = self.page;
        self.goto(p);
    }

    fn zoom(&mut self, d: i32) {
        if self.mode != 0 || self.book.is_none() {
            return;
        }
        let z = if d > 0 {
            (self.view.zoom * 1.5).min(4.0)
        } else {
            (self.view.zoom / 1.5).max(1.0)
        };
        let (vw, vh) = self.view_size();
        self.view.set_zoom(z, vw / 2.0, vh / 3.0);
        self.place_image();
        self.update_highlights();
        self.request_render();
    }

    fn change(&mut self, f: impl FnOnce(&mut Settings)) {
        let old = self.settings.clone();
        f(&mut self.settings);
        self.settings.save(&self.sh.paths.data.join("settings.json"));
        self.apply_settings_ui();
        if self.book.is_some() {
            if old.autocrop != self.settings.autocrop {
                let p = self.page;
                self.goto(p);
            } else {
                self.request_render();
            }
        }
    }

    fn apply_settings_ui(&mut self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let s = &self.settings;
        ui.set_contrast(s.contrast);
        ui.set_thicken(s.thicken);
        ui.set_whiten(s.whiten);
        ui.set_autocrop(s.autocrop);
        ui.set_reflow_font(s.reflow_font);
        ui.global::<Theme>().set_mode(s.theme);
    }

    // ---------- gestos ----------

    fn pointer(&mut self, kind: i32, x: f32, y: f32) {
        let t = now_ms(self.t0);
        let gs = match kind {
            0 => {
                let g = self.rec.down(x, y, t);
                let w = self.ui.clone();
                let _ = w;
                self.timer.start(slint::TimerMode::Repeated, Duration::from_millis(60), || {
                    with(|c| {
                        let t = now_ms(c.t0);
                        let gs = c.rec.tick(t);
                        if !c.rec.is_pressed() {
                            c.timer.stop();
                        }
                        for g in gs {
                            c.gesture(g);
                        }
                    });
                });
                g
            }
            1 => self.rec.moved(x, y, t),
            2 => {
                self.timer.stop();
                self.rec.up(x, y, t)
            }
            _ => {
                self.timer.stop();
                self.rec.cancel();
                self.drag = DragMode::None;
                self.hide_magnifier();
                Vec::new()
            }
        };
        for g in gs {
            self.gesture(g);
        }
    }

    fn gesture(&mut self, g: Gesture) {
        match g {
            Gesture::Tap { x, y } => self.tap(x, y),
            Gesture::LongPress { x, y } => self.long_press(x, y),
            Gesture::LongMove { x, y } => {
                let Some((lx, ly, moved)) = self.long_at else { return };
                if !moved && (x - lx).hypot(y - ly) < 24.0 {
                    return;
                }
                self.long_at = Some((lx, ly, true));
                // Estende a seleção a partir da palavra inicial até o dedo.
                if let (Some(i0), Some(i)) = (self.word_at(lx, ly), self.word_at(x, y - 30.0)) {
                    self.sel = Some((i0.min(i), i0.max(i)));
                    self.update_highlights();
                }
                self.show_magnifier(x, y);
            }
            Gesture::LongEnd { .. } => {
                self.hide_magnifier();
                let moved = self.long_at.map(|l| l.2).unwrap_or(false);
                self.long_at = None;
                if moved {
                    if let Some((a, b)) = self.sel {
                        self.selection_card(a, b);
                    }
                }
            }
            Gesture::DragStart { x0, y0 } => {
                self.drag = DragMode::Pan;
                if let (Some((a, b)), Some(ui)) = (self.sel, self.ui.upgrade()) {
                    let (ha, hb) = (ui.get_handle_a(), ui.get_handle_b());
                    let near = |h: &UiBox| (h.x - x0).abs() < 40.0 && y0 >= h.y - 10.0 && y0 <= h.y + 66.0;
                    if near(&ha) {
                        self.drag = DragMode::HandleA;
                    } else if near(&hb) {
                        self.drag = DragMode::HandleB;
                    }
                    let _ = (a, b);
                }
            }
            Gesture::Drag { x, y, dx, dy } => match self.drag {
                DragMode::Pan => {
                    if self.mode == 0 {
                        self.view.pan(dx, dy);
                    } else {
                        self.reflow_scroll += dy;
                    }
                    self.place_image();
                    self.update_highlights();
                }
                DragMode::HandleA | DragMode::HandleB => {
                    // O dedo cobre o texto: mira um pouco acima da alça.
                    if let (Some((a, b)), Some(i)) = (self.sel, self.word_at(x, y - 34.0)) {
                        let (na, nb) = if self.drag == DragMode::HandleA { (i, b) } else { (a, i) };
                        self.sel = Some((na.min(nb), na.max(nb)));
                        self.update_highlights();
                    }
                    self.show_magnifier(x, y);
                }
                DragMode::None => {}
            },
            Gesture::DragEnd { .. } => {
                let d = std::mem::replace(&mut self.drag, DragMode::None);
                self.hide_magnifier();
                match d {
                    DragMode::HandleA | DragMode::HandleB => {
                        if let Some((a, b)) = self.sel {
                            self.selection_card(a, b);
                        }
                    }
                    DragMode::Pan if self.mode == 0 && self.view.zoom > 1.0 => {
                        let v = self.view.visible_region();
                        let covered = self.disp.as_ref().map(|d| {
                            d.region.x0 <= v.x0 + 0.5 && d.region.y0 <= v.y0 + 0.5 && d.region.x1 >= v.x1 - 0.5 && d.region.y1 >= v.y1 - 0.5
                        });
                        if covered != Some(true) {
                            self.request_render();
                        }
                    }
                    _ => {}
                }
            }
            Gesture::Swipe { dir } => {
                if self.drag == DragMode::Pan || self.drag == DragMode::None {
                    self.turn(dir);
                }
            }
        }
    }

    fn tap(&mut self, x: f32, y: f32) {
        if self.book.is_none() {
            return;
        }
        let (vw, _) = self.view_size();
        let edge = vw * 0.15;
        if (x < edge || x > vw - edge) && !self.inside_word(x, y) {
            self.turn(if x < edge { -1 } else { 1 });
            return;
        }
        match self.word_at(x, y) {
            Some(i) => {
                if self.mode == 2 {
                    self.handles = false;
                    let seg = self.hit[i].seg;
                    let (a, b) = self.seg_range(seg);
                    self.sel = Some((a, b));
                    self.update_highlights();
                    self.show_card(CardState::Sentence { a, b });
                } else {
                    self.handles = false;
                    self.sel = Some((i, i));
                    self.update_highlights();
                    let w = self.word_text(i);
                    self.card_prev = CardState::None;
                    self.show_card(CardState::Word {
                        word: w,
                        seg: Some(self.hit[i].seg),
                        phrase: None,
                    });
                }
            }
            None => {
                if self.card != CardState::None {
                    self.close_card();
                }
            }
        }
    }

    fn seg_range(&self, seg: usize) -> (usize, usize) {
        let a = self.hit.iter().position(|h| h.seg == seg).unwrap_or(0);
        let b = self.hit.iter().rposition(|h| h.seg == seg).unwrap_or(a);
        (a, b)
    }

    fn long_press(&mut self, x: f32, y: f32) {
        let Some(i) = self.word_at(x, y) else { return };
        self.long_at = Some((x, y, false));
        self.handles = true;
        let (a, b) = self.seg_range(self.hit[i].seg);
        self.sel = Some((a, b));
        self.update_highlights();
        self.card_prev = CardState::None;
        self.show_card(CardState::Sentence { a, b });
    }

    /// Seleção terminada: 2–5 palavras tentam expressão; senão, frase.
    fn selection_card(&mut self, a: usize, b: usize) {
        let mut words: Vec<String> = Vec::new();
        let mut last = None;
        for i in a..=b {
            if last == Some((self.hit[i].seg, self.hit[i].start)) {
                continue;
            }
            last = Some((self.hit[i].seg, self.hit[i].start));
            words.push(self.word_text(i));
        }
        if self.mode != 2 && (2..=5).contains(&words.len()) {
            let refs: Vec<&str> = words.iter().map(|s| s.as_str()).collect();
            let found = self.lex().and_then(|l| l.lookup_phrase(&refs).ok().flatten()).is_some();
            if found {
                self.card_prev = CardState::Sentence { a, b };
                self.show_card(CardState::Word {
                    word: words.join(" "),
                    seg: Some(self.hit[a].seg),
                    phrase: Some(words),
                });
                return;
            }
        }
        if words.len() == 1 && self.mode != 2 {
            self.show_card(CardState::Word {
                word: words[0].clone(),
                seg: Some(self.hit[a].seg),
                phrase: None,
            });
            return;
        }
        self.show_card(CardState::Sentence { a, b });
    }

    fn show_magnifier(&mut self, x: f32, y: f32) {
        let Some(ui) = self.ui.upgrade() else { return };
        let Some(d) = &self.disp else { return };
        let (mw, mh) = (260.0f32, 96.0f32);
        let zoom = 2.0;
        // Centro do conteúdo sob (x, y-30) em px do bitmap.
        let (cx, cy) = if self.mode == 0 {
            let (px, py) = self.view.to_page(x, y - 30.0);
            ((px - d.region.x0) * d.scale, (py - d.region.y0) * d.scale)
        } else {
            (x * self.dpr, (y - 30.0 - self.reflow_scroll) * self.dpr)
        };
        let sw = (mw * self.dpr / zoom) as i32;
        let shh = (mh * self.dpr / zoom) as i32;
        let (x0, y0) = (cx as i32 - sw / 2, cy as i32 - shh / 2);
        let mut px = vec![255u8; (sw * shh) as usize];
        for yy in 0..shh {
            for xx in 0..sw {
                let (sx, sy) = (x0 + xx, y0 + yy);
                if sx >= 0 && sy >= 0 && (sx as u32) < d.gray.w && (sy as u32) < d.gray.h {
                    px[(yy * sw + xx) as usize] = d.gray.px[(sy as u32 * d.gray.w + sx as u32) as usize];
                }
            }
        }
        let g = GrayImage {
            w: sw as u32,
            h: shh as u32,
            px,
        };
        ui.set_magnifier_image(Image::from_rgba8(crate::render::to_rgba(&g, self.settings.fx().theme)));
        let (vw, _) = self.view_size();
        let mx = (x - mw / 2.0).clamp(4.0, vw - mw - 4.0);
        let my = (y - mh - 90.0).max(4.0);
        ui.set_magnifier_rect(UiBox {
            x: mx,
            y: my,
            w: mw,
            h: mh,
        });
        ui.set_magnifier(true);
    }

    fn hide_magnifier(&mut self) {
        if let Some(ui) = self.ui.upgrade() {
            ui.set_magnifier(false);
        }
    }

    // ---------- cartões ----------

    fn close_card(&mut self) {
        self.card = CardState::None;
        self.card_prev = CardState::None;
        self.sel = None;
        self.update_highlights();
        if let Some(ui) = self.ui.upgrade() {
            ui.set_card_kind(0);
        }
    }

    fn request_urgent(&mut self, ids: &[i64]) {
        if ids.is_empty() {
            return;
        }
        self.sh.urgent.lock().unwrap().extend_from_slice(ids);
        self.sh.notify();
    }

    fn show_card(&mut self, c: CardState) {
        let t = Instant::now();
        self.show_card_inner(c);
        self.keep_selection_visible();
        log::info!("CARD_MS {:.1}", t.elapsed().as_secs_f64() * 1000.0);
    }

    /// O cartão ocupa a metade de baixo: rola para a seleção ficar acima dele.
    fn keep_selection_visible(&mut self) {
        let Some((a, b)) = self.sel else { return };
        if self.card == CardState::None || b >= self.hit.len() {
            return;
        }
        let (_, vh) = self.view_size();
        let total_h = self
            .ui
            .upgrade()
            .map(|u| u.window().size().to_logical(u.window().scale_factor()).height)
            .unwrap_or(vh);
        let card_top = total_h * 0.5 - 12.0;
        let top = self.to_screen(&self.hit[a].rect).y0;
        let bottom = self.to_screen(&self.hit[b].rect).y1;
        if bottom <= card_top {
            return;
        }
        let dy = (card_top - bottom).max(12.0 - top);
        if self.mode == 0 {
            self.view.pan(0.0, dy);
        } else {
            self.reflow_scroll += dy;
        }
        self.place_image();
        self.update_highlights();
        if self.mode == 0 && self.view.zoom > 1.0 {
            self.request_render();
        }
    }

    fn show_card_inner(&mut self, c: CardState) {
        let Some(ui) = self.ui.upgrade() else { return };
        let Some(book) = self.book.as_ref().map(|b| b.id) else { return };
        match &c {
            CardState::None => {
                self.close_card();
                return;
            }
            CardState::Word { word, seg, phrase } => {
                let segrow = seg.and_then(|s| self.segs.get(s)).cloned();
                if let Some(s) = &segrow {
                    if s.text_pt.is_none() {
                        self.request_urgent(&[s.id]);
                    }
                }
                let refs: Option<Vec<&str>> = phrase.as_ref().map(|p| p.iter().map(|s| s.as_str()).collect());
                self.lex();
                log::info!("CARD word={word}");
                let wc = crate::cards::word_card(self.lex.as_ref(), &self.store, book, word, refs.as_deref(), segrow.as_ref());
                ui.set_card_word(wc.word.into());
                ui.set_card_pos_line(wc.pos_line.into());
                ui.set_card_translations(wc.translations.into());
                ui.set_card_definition(wc.definition.into());
                ui.set_card_definition_label(wc.definition_label.into());
                let pairs = |v: Vec<(String, String)>| {
                    ModelRc::new(VecModel::from(
                        v.into_iter()
                            .map(|(en, pt)| Pair {
                                en: en.into(),
                                pt: pt.into(),
                            })
                            .collect::<Vec<_>>(),
                    ))
                };
                ui.set_card_examples(pairs(wc.examples));
                ui.set_card_occurrences(pairs(wc.occurrences));
                ui.set_card_footer_pt(wc.footer_pt.into());
                ui.set_card_can_back(matches!(self.card_prev, CardState::Sentence { .. }));
                ui.set_card_kind(1);
            }
            CardState::Sentence { a, b } => {
                let (a, b) = (*a, (*b).min(self.hit.len().saturating_sub(1)));
                if self.hit.is_empty() {
                    return;
                }
                let mut seg_ids: Vec<usize> = (a..=b).map(|i| self.hit[i].seg).collect();
                seg_ids.dedup();
                let rows: Vec<&SegRow> = seg_ids.iter().filter_map(|i| self.segs.get(*i)).collect();
                let (pt, missing) = crate::cards::sentence_pt(&rows);
                // Chips com as palavras originais (EN) dos segmentos selecionados.
                let mut words: Vec<String> = Vec::new();
                for r in &rows {
                    let mut last = u32::MAX;
                    for sp in &r.spans {
                        if sp.start != last {
                            words.push(r.text_en[sp.start as usize..sp.end as usize].to_string());
                            last = sp.start;
                        }
                    }
                }
                let refs: Vec<&str> = words.iter().map(|s| s.as_str()).collect();
                let font = SANS.with(|f| f.clone());
                let width = ui.get_card_chip_area_width();
                let (pos, h) = ui_logic::reflow::chips(&font, 20.0, &refs, width, 10.0, 6.0, 44.0);
                let chips: Vec<WordChip> = pos
                    .iter()
                    .zip(&words)
                    .map(|((x, y, w), t)| WordChip {
                        text: t.clone().into(),
                        x: *x,
                        y: *y,
                        w: *w,
                    })
                    .collect();
                ui.set_card_chips(ModelRc::new(VecModel::from(chips)));
                ui.set_card_chips_height(h);
                ui.set_card_sentence_pt(pt.into());
                ui.set_card_can_back(false);
                ui.set_card_kind(2);
                self.request_urgent(&missing);
            }
        }
        self.card = c;
    }

    fn chip_tapped(&mut self, i: usize) {
        let Some(ui) = self.ui.upgrade() else { return };
        let chips = ui.get_card_chips();
        let Some(chip) = chips.row_data(i) else { return };
        let seg = match &self.card {
            CardState::Sentence { a, .. } => self.hit.get(*a).map(|h| h.seg),
            _ => None,
        };
        self.card_prev = self.card.clone();
        self.show_card(CardState::Word {
            word: chip.text.to_string(),
            seg,
            phrase: None,
        });
    }
}

thread_local! {
    static SANS: Rc<fontdue::Font> = Rc::new(ui_logic::reflow::load_font(include_bytes!("../fonts/NotoSans-Medium.ttf")).expect("fonte"));
}

/// Adiciona um livro: hash, metadados, registro no banco.
fn add_book(sh: &Shared, mut f: std::fs::File, uri: &str, name: &str) -> anyhow::Result<(i64, bool)> {
    use sha2::{Digest, Sha256};
    use std::io::{Read, Seek, SeekFrom};
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    let sha: String = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
    f.seek(SeekFrom::Start(0))?;
    let store = Store::open(&sh.paths.db)?;
    if let Some(b) = store.books()?.into_iter().find(|b| b.sha256 == sha) {
        store.add_book(&sha, uri, &b.title, &[])?;
        return Ok((b.id, true));
    }
    static TMP: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(u64::MAX / 2);
    let tmp = TMP.fetch_add(1, Ordering::SeqCst);
    let info = sh.pdf.open(tmp, f)?;
    sh.pdf.close(tmp);
    let fallback = name.trim_end_matches(".pdf").trim_end_matches(".PDF").replace('_', " ");
    let title = match info.title {
        Some(t) if t.len() > 2 && !t.to_lowercase().contains("untitled") && !t.to_lowercase().ends_with(".dvi") => t,
        _ if !fallback.is_empty() => fallback,
        _ => "Sem título".into(),
    };
    let (id, existed) = store.add_book(&sha, uri, &title, &info.sizes)?;
    sh.notify();
    Ok((id, existed))
}

#[allow(dead_code)]
fn _unused(_: SharedString) {}

/// Benchmark: vira para a próxima página.
pub fn bench_turn() {
    with(|c| c.turn(1));
}

/// Benchmark: a página atual já foi renderizada?
pub fn bench_rendered() -> bool {
    with(|c| c.disp.is_some()).unwrap_or(false)
}
