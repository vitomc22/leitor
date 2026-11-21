//! Serialização compacta das caixas de palavras de um segmento.
//! Registro: start u32, end u32, x0 y0 x1 y1 f32 (little-endian) = 24 bytes.

use crate::geom::Rect;
use crate::layout::Span;

pub fn encode(spans: &[Span]) -> Vec<u8> {
    let mut v = Vec::with_capacity(spans.len() * 24);
    for s in spans {
        v.extend_from_slice(&s.start.to_le_bytes());
        v.extend_from_slice(&s.end.to_le_bytes());
        for f in [s.bbox.x0, s.bbox.y0, s.bbox.x1, s.bbox.y1] {
            v.extend_from_slice(&f.to_le_bytes());
        }
    }
    v
}

pub fn decode(b: &[u8]) -> Vec<Span> {
    b.chunks_exact(24)
        .map(|c| {
            let u = |i: usize| u32::from_le_bytes(c[i..i + 4].try_into().unwrap());
            let f = |i: usize| f32::from_le_bytes(c[i..i + 4].try_into().unwrap());
            Span {
                start: u(0),
                end: u(4),
                bbox: Rect::new(f(8), f(12), f(16), f(20)),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roundtrip() {
        let s = vec![Span {
            start: 1,
            end: 5,
            bbox: Rect::new(1.5, 2.0, 3.25, 4.0),
        }];
        assert_eq!(decode(&encode(&s)), s);
    }
}
