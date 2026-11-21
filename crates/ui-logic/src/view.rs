//! Geometria da página na tela: recorte, ajuste à largura, zoom e deslocamento.

use core_text::Rect;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PageView {
    /// Região da página exibida a zoom 1 (pontos PDF): página inteira ou recorte.
    pub crop: Rect,
    pub view_w: f32,
    pub view_h: f32,
    pub zoom: f32,
    /// Posição do canto superior esquerdo do conteúdo na tela (px lógicos).
    pub pan_x: f32,
    pub pan_y: f32,
}

impl PageView {
    pub fn new(crop: Rect, view_w: f32, view_h: f32) -> Self {
        let mut v = PageView {
            crop,
            view_w,
            view_h,
            zoom: 1.0,
            pan_x: 0.0,
            pan_y: 0.0,
        };
        v.clamp();
        v
    }

    /// px lógicos por ponto PDF.
    pub fn scale(&self) -> f32 {
        self.view_w / self.crop.w().max(1.0) * self.zoom
    }

    pub fn content_w(&self) -> f32 {
        self.crop.w() * self.scale()
    }

    pub fn content_h(&self) -> f32 {
        self.crop.h() * self.scale()
    }

    pub fn to_screen(&self, x: f32, y: f32) -> (f32, f32) {
        let s = self.scale();
        ((x - self.crop.x0) * s + self.pan_x, (y - self.crop.y0) * s + self.pan_y)
    }

    pub fn to_page(&self, x: f32, y: f32) -> (f32, f32) {
        let s = self.scale();
        ((x - self.pan_x) / s + self.crop.x0, (y - self.pan_y) / s + self.crop.y0)
    }

    pub fn rect_to_screen(&self, r: &Rect) -> Rect {
        let (x0, y0) = self.to_screen(r.x0, r.y0);
        let (x1, y1) = self.to_screen(r.x1, r.y1);
        Rect::new(x0, y0, x1, y1)
    }

    /// Mantém o conteúdo na tela (centraliza se menor que a vista).
    pub fn clamp(&mut self) {
        let (cw, ch) = (self.content_w(), self.content_h());
        self.pan_x = if cw <= self.view_w {
            (self.view_w - cw) / 2.0
        } else {
            self.pan_x.clamp(self.view_w - cw, 0.0)
        };
        self.pan_y = if ch <= self.view_h {
            0.0
        } else {
            self.pan_y.clamp(self.view_h - ch, 0.0)
        };
    }

    pub fn pan(&mut self, dx: f32, dy: f32) {
        self.pan_x += dx;
        self.pan_y += dy;
        self.clamp();
    }

    /// Zoom mantendo fixo o ponto da tela (fx, fy).
    pub fn set_zoom(&mut self, z: f32, fx: f32, fy: f32) {
        let (px, py) = self.to_page(fx, fy);
        self.zoom = z.clamp(1.0, 4.0);
        let s = self.scale();
        self.pan_x = fx - (px - self.crop.x0) * s;
        self.pan_y = fy - (py - self.crop.y0) * s;
        self.clamp();
    }

    /// Região da página visível (pontos), limitada ao recorte.
    pub fn visible_region(&self) -> Rect {
        let (x0, y0) = self.to_page(0.0, 0.0);
        let (x1, y1) = self.to_page(self.view_w, self.view_h);
        Rect::new(
            x0.max(self.crop.x0),
            y0.max(self.crop.y0),
            x1.min(self.crop.x1),
            y1.min(self.crop.y1),
        )
    }

    /// No fim da página (para avançar ao rolar)?
    pub fn at_bottom(&self) -> bool {
        self.pan_y <= self.view_h - self.content_h() + 1.0
    }
    pub fn at_top(&self) -> bool {
        self.pan_y >= -1.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_width_and_roundtrip() {
        let v = PageView::new(Rect::new(50.0, 50.0, 550.0, 800.0), 800.0, 1000.0);
        assert!((v.scale() - 1.6).abs() < 1e-4);
        let (sx, sy) = v.to_screen(300.0, 400.0);
        let (px, py) = v.to_page(sx, sy);
        assert!((px - 300.0).abs() < 1e-3 && (py - 400.0).abs() < 1e-3);
        assert_eq!(v.pan_x, 0.0);
    }

    #[test]
    fn zoom_keeps_focus_point() {
        let mut v = PageView::new(Rect::new(0.0, 0.0, 500.0, 700.0), 500.0, 600.0);
        let before = v.to_page(250.0, 300.0);
        v.set_zoom(2.0, 250.0, 300.0);
        let after = v.to_page(250.0, 300.0);
        assert!((before.0 - after.0).abs() < 1e-3 && (before.1 - after.1).abs() < 1e-3);
    }

    #[test]
    fn pan_is_clamped() {
        let mut v = PageView::new(Rect::new(0.0, 0.0, 500.0, 1000.0), 500.0, 600.0);
        v.pan(0.0, 10000.0);
        assert_eq!(v.pan_y, 0.0);
        v.pan(0.0, -10000.0);
        assert_eq!(v.pan_y, 600.0 - 1000.0);
        assert!(v.at_bottom());
    }
}
