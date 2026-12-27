//! Colours: the accent taken from the wallpaper and the palettes built from it.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

pub const fn rgb(hex: u32) -> Color {
    Color { r: ((hex >> 16) & 255) as f32 / 255.0, g: ((hex >> 8) & 255) as f32 / 255.0, b: (hex & 255) as f32 / 255.0, a: 1.0 }
}

impl Color {
    /// The thinnest layer that makes this colour look like that one, for what lies above text.
    pub fn veil(self, to: Color) -> Color {
        let all = [(self.r, to.r), (self.g, to.g), (self.b, to.b)];
        let a = all.iter().map(|&(f, t)| if t > f { (t - f) / (1.0 - f) } else { (f - t) / f.max(1e-6) }).fold(0.0, f32::max).clamp(0.001, 1.0);
        let [r, g, b] = all.map(|(f, t)| (f + (t - f) / a).clamp(0.0, 1.0));
        Color { r, g, b, a }
    }
    pub const WHITE: Color = rgb(0xffffff);
    pub const BLACK: Color = rgb(0);
    pub const fn alpha(self, a: f32) -> Color {
        Color { a, ..self }
    }
    pub fn mix(self, o: Color, t: f32) -> Color {
        let m = |a: f32, b: f32| a + (b - a) * t;
        Color { r: m(self.r, o.r), g: m(self.g, o.g), b: m(self.b, o.b), a: m(self.a, o.a) }
    }
    pub fn luminance(self) -> f32 {
        let f = |c: f32| if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
        0.2126 * f(self.r) + 0.7152 * f(self.g) + 0.0722 * f(self.b)
    }
    pub fn contrast(self, o: Color) -> f32 {
        let (a, b) = (self.luminance(), o.luminance());
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }
    pub fn hsl(self) -> (f32, f32, f32) {
        let (mx, mn) = (self.r.max(self.g).max(self.b), self.r.min(self.g).min(self.b));
        let (l, d) = ((mx + mn) / 2.0, mx - mn);
        if d < 1e-5 {
            return (0.0, 0.0, l);
        }
        let s = d / (1.0 - (2.0 * l - 1.0).abs()).max(1e-5);
        let h = if mx == self.r {
            ((self.g - self.b) / d).rem_euclid(6.0)
        } else if mx == self.g {
            (self.b - self.r) / d + 2.0
        } else {
            (self.r - self.g) / d + 4.0
        };
        (h * 60.0, s.min(1.0), l)
    }
    pub fn from_hsl(h: f32, s: f32, l: f32) -> Color {
        let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
        let hp = h.rem_euclid(360.0) / 60.0;
        let x = c * (1.0 - (hp % 2.0 - 1.0).abs());
        let (r, g, b) = match hp as u32 {
            0 => (c, x, 0.0),
            1 => (x, c, 0.0),
            2 => (0.0, c, x),
            3 => (0.0, x, c),
            4 => (x, 0.0, c),
            _ => (c, 0.0, x),
        };
        let m = l - c / 2.0;
        Color { r: r + m, g: g + m, b: b + m, a: 1.0 }
    }
    pub fn hex(self) -> String {
        let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        format!("#{:02x}{:02x}{:02x}", q(self.r), q(self.g), q(self.b))
    }
    pub fn parse(s: &str) -> Option<Color> {
        let h = s.trim().trim_start_matches('#');
        (h.len() == 6).then(|| u32::from_str_radix(h, 16).ok()).flatten().map(rgb)
    }
}

/// The hue covering the most of an image, weighted towards colours that read as colours.
/// `None` for a grey image.
pub fn accent(rgba: &[u8]) -> Option<Color> {
    let mut w = [0f32; 36];
    let mut sum = [(0f32, 0f32, 0f32); 36];
    let mut n = 0f32;
    for p in rgba.as_chunks::<4>().0.iter().filter(|p| p[3] > 128) {
        let c = Color { r: p[0] as f32 / 255.0, g: p[1] as f32 / 255.0, b: p[2] as f32 / 255.0, a: 1.0 };
        let (h, s, l) = c.hsl();
        n += 1.0;
        let k = s * (1.0 - (2.0 * l - 1.0).abs()).powf(0.7);
        if k < 0.06 {
            continue;
        }
        let i = (h / 10.0) as usize % 36;
        w[i] += k;
        sum[i].0 += c.r * k;
        sum[i].1 += c.g * k;
        sum[i].2 += c.b * k;
    }
    let smooth = |i: usize| w[i] + 0.6 * (w[(i + 1) % 36] + w[(i + 35) % 36]);
    let i = (0..36).max_by(|&a, &b| smooth(a).total_cmp(&smooth(b)))?;
    if w[i] < n * 0.004 || w[i] == 0.0 {
        return None;
    }
    let c = Color { r: sum[i].0 / w[i], g: sum[i].1 / w[i], b: sum[i].2 / w[i], a: 1.0 };
    Some(vivid(c))
}

/// Same hue, in the range where it works as an accent on dark and light glass.
pub fn vivid(c: Color) -> Color {
    let (h, s, l) = c.hsl();
    let mut out = Color::from_hsl(h, s.clamp(0.55, 0.85), l.clamp(0.58, 0.68));
    // Blues and violets look darker than their lightness says.
    for _ in 0..8 {
        if out.contrast(rgb(0x131318)) >= 5.0 {
            break;
        }
        out = out.mix(Color::WHITE, 0.08);
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub dark: bool,
    pub text: Color,
    pub dim: Color,
    pub faint: Color,
    /// Behind a page of cards, darker than the panels.
    pub ground: Color,
    pub card: Color,
    /// Buttons and the empty part of sliders, rings and switches.
    pub track: Color,
    /// What fields and pickers sit in, and what lies on top there: the chosen item.
    pub well: Color,
    pub raised: Color,
    /// Under the pointer.
    pub glow: Color,
    pub line: Color,
    pub accent: Color,
    pub on_accent: Color,
    /// Over what is seen through the glass.
    pub tint: Color,
    /// Panels without glass, and what lies on the ground.
    pub solid: Color,
    pub good: Color,
    pub warn: Color,
    pub bad: Color,
}

impl Palette {
    /// The purple all Deck apps share.
    pub const DECK: &str = "#7c5cff";
    /// The slate greys of the Deck apps, for dark and light. Only the accent is a choice.
    pub fn new(dark: bool, accent: Color, strength: f32) -> Self {
        let strength = strength.clamp(0.3, 0.95);
        // White wherever it can be read, as on the purple of the Deck apps.
        let on_accent = if accent.contrast(Color::WHITE) >= 4.0 { Color::WHITE } else { rgb(0x101014) };
        if dark {
            let panel = rgb(0x1d1f28);
            Self {
                dark,
                text: rgb(0xf2f2f7),
                dim: rgb(0x9a9db0),
                faint: rgb(0x7b7e92),
                ground: rgb(0x15161c),
                card: rgb(0x262935),
                track: rgb(0x343849),
                well: rgb(0x15161c),
                raised: rgb(0x30344a),
                glow: Color::WHITE.alpha(0.055),
                line: rgb(0x353948),
                accent,
                on_accent,
                tint: panel.alpha(strength),
                solid: panel,
                good: rgb(0x3dd68c),
                warn: rgb(0xffb547),
                bad: rgb(0xf0666a),
            }
        } else {
            // White glass needs more body than black, or a dark wallpaper makes it look dirty.
            let strength = 1.0 - (1.0 - strength) * 0.62;
            let panel = Color::WHITE;
            let mut accent = accent;
            while accent.contrast(Color::WHITE) < 4.0 {
                accent = accent.mix(Color::BLACK, 0.06);
            }
            Self {
                dark,
                text: rgb(0x1b1d24),
                dim: rgb(0x5e6272),
                faint: rgb(0x7d8192),
                ground: rgb(0xf3f4f7),
                card: rgb(0xebedf2),
                track: rgb(0xdfe2eb),
                well: rgb(0xf3f4f7),
                raised: rgb(0xdfe2eb),
                glow: Color::BLACK.alpha(0.045),
                line: rgb(0xd0d4de),
                accent,
                on_accent: Color::WHITE,
                tint: panel.alpha(strength),
                solid: panel,
                good: rgb(0x16935a),
                warn: rgb(0xb06f00),
                bad: rgb(0xc9343a),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_veil_turns_one_colour_into_another() {
        for dark in [true, false] {
            let p = Palette::new(dark, Color::BLACK, 0.8);
            let v = p.solid.veil(p.raised);
            assert!(v.a < 0.5, "the text underneath stays readable");
            let seen = |v: f32, c: f32, a: f32| v * (1.0 - a) + c * a;
            for (from, over, to) in [(p.solid.r, v.r, p.raised.r), (p.solid.g, v.g, p.raised.g), (p.solid.b, v.b, p.raised.b)] {
                assert!((seen(from, over, v.a) - to).abs() < 0.004 && (0.0..=1.0).contains(&over));
            }
        }
    }
    #[test]
    fn hsl_round_trip() {
        for c in [0x336699, 0xffcc00, 0x10ff80, 0x7f7f7f, 0xd76689] {
            let (h, s, l) = rgb(c).hsl();
            assert_eq!(Color::from_hsl(h, s, l).hex(), rgb(c).hex());
        }
    }
    #[test]
    fn accent_follows_the_image() {
        let img = |hex: u32, n: usize| [(hex >> 16) as u8, (hex >> 8) as u8, hex as u8, 255].repeat(n);
        let mut px = img(0x808080, 600);
        px.extend(img(0xd05070, 300));
        px.extend(img(0x3060c0, 100));
        let (h, ..) = accent(&px).unwrap().hsl();
        assert!(!(20.0..=330.0).contains(&h), "{h}");
        assert_eq!(accent(&img(0x404040, 100)), None);
        assert_eq!(accent(&[]), None);
    }
    #[test]
    fn text_is_readable_on_every_accent() {
        for h in (0..360).step_by(15) {
            for dark in [true, false] {
                let p = Palette::new(dark, vivid(Color::from_hsl(h as f32, 0.9, 0.4)), 0.7);
                assert!(p.text.contrast(p.solid) > 7.0);
                assert!(p.on_accent.contrast(p.accent) > 3.0, "hue {h} dark {dark}: {}", p.on_accent.contrast(p.accent));
            }
        }
    }
}
