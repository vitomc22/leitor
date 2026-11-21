//! Hit-test com "snap": acha a palavra mais próxima de um toque impreciso.

use crate::geom::Rect;

/// Índice da caixa mais próxima de (x, y) dentro de `radius`. Em empate de
/// distância (ex.: dentro de duas caixas) vence a de centro mais próximo.
pub fn nearest(boxes: &[Rect], x: f32, y: f32, radius: f32) -> Option<usize> {
    let mut best: Option<(usize, f32, f32)> = None;
    for (i, b) in boxes.iter().enumerate() {
        let d = b.dist(x, y);
        if d > radius {
            continue;
        }
        let c = (b.cx() - x).hypot(b.cy() - y);
        let better = match best {
            None => true,
            Some((_, bd, bc)) => d < bd - 1e-3 || ((d - bd).abs() <= 1e-3 && c < bc),
        };
        if better {
            best = Some((i, d, c));
        }
    }
    best.map(|b| b.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inside_and_snap() {
        let b = [Rect::new(0.0, 0.0, 10.0, 10.0), Rect::new(20.0, 0.0, 30.0, 10.0)];
        assert_eq!(nearest(&b, 5.0, 5.0, 3.0), Some(0));
        assert_eq!(nearest(&b, 17.0, 5.0, 5.0), Some(1));
        assert_eq!(nearest(&b, 15.0, 50.0, 5.0), None);
    }
}
