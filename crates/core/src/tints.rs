//! What a picked colour is called in the languages of design and code, and its relatives.
use crate::color::Color;

/// The names a colour can be written in. The settings keep the name, so they may move but not change.
pub const CODES: [&str; 16] = ["HEX", "RGB", "HSL", "HSV", "HSB", "HSI", "HWB", "CMYK", "NCol", "CIELAB", "CIEXYZ", "Oklab", "Oklch", "VEC4", "Decimal", "HEX integer"];

/// Lighter and darker ones, the colour itself in the middle.
pub const SHADES: usize = 7;
pub fn shades(c: Color) -> [Color; SHADES] {
    let (h, s, l) = c.hsl();
    std::array::from_fn(|i| {
        let k = i as f32 / (SHADES / 2) as f32 - 1.0;
        // A part of the way to white or black, so that the steps are even and none is either.
        match k {
            k if k > 0.0 => Color::from_hsl(h, s, l + (1.0 - l) * k * 0.75),
            k if k < 0.0 => Color::from_hsl(h, s, l + l * k * 0.75),
            _ => c,
        }
    })
}
/// The same colour all around the wheel. A grey has no hue, so it borrows some strength.
pub const HUES: usize = 12;
pub fn hues(c: Color) -> [Color; HUES] {
    let (h, s, l) = c.hsl();
    std::array::from_fn(|i| if i == 0 { c } else { Color::from_hsl(h + i as f32 * 360.0 / HUES as f32, s.max(0.35), l.clamp(0.2, 0.85)) })
}

fn hsv(c: Color) -> (f32, f32, f32) {
    let (mx, mn) = (c.r.max(c.g).max(c.b), c.r.min(c.g).min(c.b));
    (c.hsl().0, if mx > 0.0 { (mx - mn) / mx } else { 0.0 }, mx)
}
fn linear(c: Color) -> [f32; 3] {
    [c.r, c.g, c.b].map(|v| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) })
}
/// In daylight (D65), 0–1.
fn xyz(c: Color) -> [f32; 3] {
    let [r, g, b] = linear(c);
    [0.4124564 * r + 0.3575761 * g + 0.1804375 * b, 0.2126729 * r + 0.7151522 * g + 0.072175 * b, 0.0193339 * r + 0.119192 * g + 0.9503041 * b]
}
fn lab(c: Color) -> [f32; 3] {
    let [x, y, z] = xyz(c);
    let [x, y, z] = [x / 0.95047, y, z / 1.08883].map(|t| if t > 0.008856 { t.cbrt() } else { 7.787 * t + 16.0 / 116.0 });
    [116.0 * y - 16.0, 500.0 * (x - y), 200.0 * (y - z)]
}
fn oklab(c: Color) -> [f32; 3] {
    let [r, g, b] = linear(c);
    let l = (0.41222147 * r + 0.53633254 * g + 0.051445995 * b).cbrt();
    let m = (0.2119035 * r + 0.6806995 * g + 0.10739696 * b).cbrt();
    let s = (0.08830246 * r + 0.28171884 * g + 0.6299787 * b).cbrt();
    [0.21045426 * l + 0.7936178 * m - 0.004072047 * s, 1.9779985 * l - 2.4285922 * m + 0.4505937 * s, 0.025904037 * l + 0.78277177 * m - 0.80867577 * s]
}
/// Rounded, and never “-0”.
fn n(v: f32, places: i32) -> f32 {
    let k = 10f32.powi(places);
    (v * k).round() / k + 0.0
}

/// The colour written like that. An unknown name is a hex code.
pub fn code(name: &str, c: Color) -> String {
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
    let (r, g, b) = (byte(c.r), byte(c.g), byte(c.b));
    let p = |v: f32| (v * 100.0).round() + 0.0;
    let turn = |h: f32| h.round() % 360.0;
    let whole = r << 16 | g << 8 | b;
    let (h, s, v) = hsv(c);
    let (white, black) = (c.r.min(c.g).min(c.b), 1.0 - v);
    match name {
        "RGB" => format!("rgb({r}, {g}, {b})"),
        "HSL" => {
            let (h, s, l) = c.hsl();
            format!("hsl({}, {}%, {}%)", turn(h), p(s), p(l))
        }
        "HSV" | "HSB" => format!("{}({}, {}%, {}%)", name.to_lowercase(), turn(h), p(s), p(v)),
        "HSI" => {
            let i = (c.r + c.g + c.b) / 3.0;
            format!("hsi({}, {}%, {}%)", turn(h), p(if i > 0.0 { 1.0 - white / i } else { 0.0 }), p(i))
        }
        "HWB" => format!("hwb({}, {}%, {}%)", turn(h), p(white), p(black)),
        "CMYK" => {
            let part = |x: f32| p(if v > 0.0 { (v - x) / v } else { 0.0 });
            format!("cmyk({}%, {}%, {}%, {}%)", part(c.r), part(c.g), part(c.b), p(black))
        }
        "NCol" => {
            // Six hues have a letter, and what follows is how far it is to the next one.
            let far = ((h / 60.0 * 100.0).round() as usize) % 600;
            format!("{}{}, {}%, {}%", ["R", "Y", "G", "C", "B", "M"][far / 100], far % 100, p(white), p(black))
        }
        "CIELAB" => {
            let [l, a, b] = lab(c).map(|v| n(v, 0));
            format!("CIELab({l}, {a}, {b})")
        }
        "CIEXYZ" => {
            let [x, y, z] = xyz(c).map(|v| n(v * 100.0, 0));
            format!("XYZ({x}, {y}, {z})")
        }
        "Oklab" => {
            let [l, a, b] = oklab(c).map(|v| n(v, 2));
            format!("oklab({l}, {a}, {b})")
        }
        "Oklch" => {
            let [l, a, b] = oklab(c);
            let chroma = n(a.hypot(b), 2);
            let hue = if chroma > 0.0 { n(b.atan2(a).to_degrees().rem_euclid(360.0), 1) % 360.0 } else { 0.0 };
            format!("oklch({}, {chroma}, {hue})", n(l, 2))
        }
        "VEC4" => format!("({}f, {}f, {}f, 1f)", n(c.r, 2), n(c.g, 2), n(c.b, 2)),
        "Decimal" => whole.to_string(),
        "HEX integer" => format!("0xFF{whole:06X}"),
        _ => c.hex(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::rgb;
    #[test]
    fn a_colour_has_many_names() {
        let c = rgb(0xef68ff);
        let want =
            ["#ef68ff", "rgb(239, 104, 255)", "hsl(294, 100%, 70%)", "hsv(294, 59%, 100%)", "hsb(294, 59%, 100%)", "hsi(294, 48%, 78%)", "hwb(294, 41%, 0%)", "cmyk(6%, 59%, 0%, 0%)", "B89, 41%, 0%"];
        for (name, w) in CODES.iter().zip(want) {
            assert_eq!(code(name, c), w, "{name}");
        }
        assert_eq!((code("Decimal", c), code("HEX integer", c)), ("15689983".into(), "0xFFEF68FF".into()));
        // Known from the standards.
        let red = rgb(0xff0000);
        assert_eq!(code("CIELAB", red), "CIELab(53, 80, 67)");
        assert_eq!(code("CIEXYZ", red), "XYZ(41, 21, 2)");
        assert_eq!(code("Oklab", red), "oklab(0.63, 0.22, 0.13)");
        assert_eq!(code("Oklch", red), "oklch(0.63, 0.26, 29.2)");
        assert_eq!(code("VEC4", red), "(1f, 0f, 0f, 1f)");
    }
    #[test]
    fn black_white_and_grey_have_names_too() {
        for c in [0, 0xffffff, 0x808080].map(rgb) {
            for name in CODES {
                let t = code(name, c);
                assert!(!t.contains("NaN") && !t.contains("inf") && !t.contains("-0,") && !t.contains("-0)"), "{name} {t}");
            }
            assert!(code("Oklch", c).ends_with(" 0, 0)"), "{}", code("Oklch", c));
        }
        assert_eq!(code("CMYK", rgb(0)), "cmyk(0%, 0%, 0%, 100%)");
    }
    #[test]
    fn relatives_go_from_dark_to_light_around_the_colour() {
        for c in [0x336699, 0xef68ff, 0x808080].map(rgb) {
            let s = shades(c);
            assert_eq!(s[SHADES / 2], c);
            assert!(s.windows(2).all(|w| w[0].hsl().2 < w[1].hsl().2));
            let mut all: Vec<String> = hues(c).iter().map(|c| c.hex()).collect();
            all.dedup();
            assert_eq!((hues(c)[0], all.len()), (c, HUES));
        }
    }
}
