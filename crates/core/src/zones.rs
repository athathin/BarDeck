//! Ways to share a screen between windows, for Win+Z.
use crate::{rect, Rect};

/// The parts of a screen, as fractions of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub name: &'static str,
    pub zones: Vec<Rect>,
}
/// The ways that make sense on a screen of that shape.
pub fn layouts(w: f32, h: f32) -> Vec<Layout> {
    const T: f32 = 1.0 / 3.0;
    let all: [(&str, &[[f32; 4]]); 7] = [
        ("Halves", &[[0.0, 0.0, 0.5, 1.0], [0.5, 0.0, 0.5, 1.0]]),
        ("Large and small", &[[0.0, 0.0, 2.0 * T, 1.0], [2.0 * T, 0.0, T, 1.0]]),
        ("Small and large", &[[0.0, 0.0, T, 1.0], [T, 0.0, 2.0 * T, 1.0]]),
        ("One and two", &[[0.0, 0.0, 0.5, 1.0], [0.5, 0.0, 0.5, 0.5], [0.5, 0.5, 0.5, 0.5]]),
        ("Quarters", &[[0.0, 0.0, 0.5, 0.5], [0.5, 0.0, 0.5, 0.5], [0.0, 0.5, 0.5, 0.5], [0.5, 0.5, 0.5, 0.5]]),
        ("Thirds", &[[0.0, 0.0, T, 1.0], [T, 0.0, T, 1.0], [2.0 * T, 0.0, T, 1.0]]),
        ("Wide middle", &[[0.0, 0.0, 0.25, 1.0], [0.25, 0.0, 0.5, 1.0], [0.75, 0.0, 0.25, 1.0]]),
    ];
    // Columns are for screens that have the width for them.
    let n = if w.max(h) * 0.9 >= w.min(h) * 1.4 { 7 } else { 5 };
    let turned = |z: &[f32; 4]| if h > w { rect(z[1], z[0], z[3], z[2]) } else { rect(z[0], z[1], z[2], z[3]) };
    all[..n].iter().map(|(name, z)| Layout { name, zones: z.iter().map(turned).collect() }).collect()
}
/// That part of an area, in whole pixels: neighbours touch and never overlap.
pub fn part(z: Rect, of: Rect) -> Rect {
    let x = |f: f32| (of.x + of.w * f).round();
    let y = |f: f32| (of.y + of.h * f).round();
    rect(x(z.x), y(z.y), x(z.right()) - x(z.x), y(z.bottom()) - y(z.y))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_layout_fills_the_screen_once() {
        for (w, h) in [(1920.0, 1034.0), (1366.0, 722.0), (1080.0, 1874.0), (1280.0, 978.0), (3440.0, 1394.0)] {
            let area = rect(100.0, -20.0, w, h);
            let all = layouts(w, h);
            assert!(all.len() >= 5);
            for l in all {
                let parts: Vec<Rect> = l.zones.iter().map(|z| part(*z, area)).collect();
                assert_eq!(parts.iter().map(|p| p.w * p.h).sum::<f32>(), w * h, "{} on {w}x{h}", l.name);
                for (i, a) in parts.iter().enumerate() {
                    assert!(a.x >= area.x && a.y >= area.y && a.right() <= area.right() && a.bottom() <= area.bottom());
                    assert!(parts[i + 1..].iter().all(|b| a.right() <= b.x || b.right() <= a.x || a.bottom() <= b.y || b.bottom() <= a.y));
                }
            }
        }
    }
    #[test]
    fn an_upright_screen_is_divided_from_top_to_bottom() {
        assert_eq!(layouts(1080.0, 1920.0)[0].zones[1], rect(0.0, 0.5, 1.0, 0.5));
    }
}
