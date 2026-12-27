//! A colour that was picked: its relatives, sliders to change it, and what it is called.
use crate::state::*;
use crate::ui::*;
use bardeck_core::color::Color;
use bardeck_core::tints::{self, CODES};
use bardeck_core::{rect, Rect};

const PAD: f32 = 18.0;
const W: f32 = 400.0;
const LINE: f32 = 34.0;
const SLIDER: f32 = 26.0;
/// How many codes are in view before one has to scroll.
const SEEN: f32 = 6.5;

pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    let before = if st.colours.len() > 1 { 24.0 + 28.0 + 12.0 } else { 0.0 };
    let h = PAD * 2.0 + 32.0 + 12.0 + 50.0 + 8.0 + 26.0 + 14.0 + 3.0 * (SLIDER + 8.0) + 6.0 + before + SEEN * LINE;
    (W, h.min(crate::layout::room(st, ctx)))
}
/// A row of colours to choose from; the one in use has a ring.
fn row(ui: &mut Ui, r: Rect, all: &[Color], now: Color, what: &str) {
    for (c, cell) in all.iter().zip(r.columns(all.len(), 5.0)) {
        let q = 8.0f32.min(cell.h / 2.0);
        if c.hex() == now.hex() {
            ui.p.fill(cell.inset(-2.5, -2.5), q + 2.5, ui.c.text);
            ui.p.fill(cell.inset(-1.0, -1.0), q + 1.0, ui.c.raised);
        }
        ui.p.fill(cell, q, *c);
        ui.spot(cell, &format!("{what} {}", c.hex()), q, Act::Colour(*c)).tip = Some(c.hex());
    }
}
pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(PAD, PAD);
    let mut h = a.cut_top(32.0);
    ui.icon_button(h.cut_right(30.0).center(30.0, 30.0), g::CLOSE, "Close", Act::Close);
    ui.icon_button(h.cut_right(34.0).center(30.0, 30.0), g::PICKER, "Pick another one", Act::ColorPicker);
    ui.text("Colour", h.cut_left(70.0), 15.0, 600, c.text);
    if !st.colour_copied.is_empty() {
        ui.text(&format!("Copied {}", st.colour_copied), h, 12.5, 400, c.dim);
    }
    a.cut_top(12.0);
    let now = st.colour.rgb();
    row(ui, a.cut_top(50.0), &tints::shades(now), now, "Shade");
    a.cut_top(8.0);
    row(ui, a.cut_top(26.0), &tints::hues(now), now, "Hue");
    a.cut_top(14.0);
    let k = st.colour;
    for (i, (name, v, shown)) in
        [("Hue", k.h / 360.0, format!("{}°", k.h.round())), ("Saturation", k.s, format!("{}%", (k.s * 100.0).round())), ("Lightness", k.l, format!("{}%", (k.l * 100.0).round()))]
            .into_iter()
            .enumerate()
    {
        let mut l = a.cut_top(SLIDER);
        ui.text(name, l.cut_left(80.0), 12.5, 400, c.dim);
        ui.text(&shown, l.cut_right(40.0).inset(4.0, 0.0), 12.5, 600, c.text);
        ui.slider(l.center(l.w, 18.0), v, None, name, Slide::Colour(i as u8));
        a.cut_top(8.0);
    }
    a.cut_top(6.0);
    if st.colours.len() > 1 {
        ui.text("Picked before", a.cut_top(24.0), 12.0, 600, c.dim);
        let old: Vec<Color> = st.colours.iter().filter_map(|h| Color::parse(h)).collect();
        // As wide as in a full row, however few there are.
        let r = a.cut_top(28.0);
        let one = (r.w + 5.0) / COLOURS as f32;
        row(ui, rect(r.x, r.y, one * old.len() as f32 - 5.0, r.h), &old, now, "Picked before:");
        a.cut_top(12.0);
    }
    ui.out.body = Some((a, CODES.len() as f32 * LINE));
}
pub fn list(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let now = st.colour.rgb();
    let mut a = ui.p.area();
    for name in CODES {
        let r = a.cut_top(LINE);
        let text = tints::code(name, now);
        ui.spot(r, &format!("Copy {name}: {text}"), 8.0, Act::ColourCopy(name));
        let mut r = r.inset(10.0, 0.0);
        let mine = st.cfg.general.colour_code == name;
        let s = ui.icon_button(r.cut_right(28.0).center(28.0, 28.0), if mine { g::CHECK } else { g::PIN }, &format!("Always copy {name} when a colour is picked"), Act::ColourCode(name));
        s.tip = Some(if mine { "This one is copied when you pick" } else { "Copy this one when picking" }.into());
        ui.text(name, r.cut_left(96.0), 12.5, 400, c.dim);
        ui.text(&text, r, 13.0, 600, c.text);
    }
}
