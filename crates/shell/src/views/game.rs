//! Win+G: what one wants to have at hand while playing.
use super::home::media;
use super::quick::{levels, sliders};
use crate::state::*;
use crate::ui::*;
use bardeck_core::config::Island;
use bardeck_core::date::minutes;
use bardeck_core::Rect;
use std::rc::Rc;

const PAD: f32 = 18.0;
const LEVEL: f32 = 38.0;

pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    let track = if st.visible_track().is_some() { 116.0 + 12.0 } else { 0.0 };
    (420.0, PAD * 2.0 + 32.0 + 12.0 + 78.0 + 12.0 + levels(st, ctx) * (LEVEL + 10.0) + 2.0 + 62.0 + 12.0 + track + 36.0)
}
fn load(ui: &mut Ui, r: Rect, name: &str, value: &str, v: f32, opens: Island) {
    let c = ui.c;
    ui.card(r);
    ui.spot(r, name, 10.0, Act::Open(What::Widget(opens))).detail = value.into();
    let mut a = r.inset(12.0, 11.0);
    let bar = a.cut_bottom(4.0);
    ui.text(name, a.cut_top(16.0), 12.0, 400, c.dim);
    ui.text(value, a.cut_top(28.0), 19.0, 600, c.text);
    let v = v.clamp(0.0, 1.0);
    ui.p.fill(bar, 2.0, c.track);
    let mut full = bar;
    full.w = (bar.w * v).max(4.0);
    ui.p.fill(full, 2.0, if v > 0.9 { c.warn } else { c.accent });
}
pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(PAD, PAD);
    let mut h = a.cut_top(32.0);
    ui.icon_button(h.cut_right(30.0).center(30.0, 30.0), g::CLOSE, "Close", Act::Close);
    h.cut_right(8.0);
    ui.right(&st.clock(minutes(st.now)), h.cut_right(70.0), 15.0, 600, c.text);
    ui.p.icon(g::GAME, h.cut_left(20.0), 17.0, c.dim);
    h.cut_left(9.0);
    ui.text("Game", h, 15.0, 600, c.text);
    a.cut_top(12.0);
    let s = &st.stats;
    let part = |v: f32| format!("{:.0}%", v * 100.0);
    let row = a.cut_top(78.0).columns(3, 10.0);
    let cpu = st.cpu.back().copied();
    load(ui, row[0], "Processor", &cpu.map_or("…".into(), part), cpu.unwrap_or(0.0), Island::Cpu);
    let gpu = st.gpu.back().copied();
    load(ui, row[1], "Graphics", &gpu.map_or("…".into(), part), gpu.unwrap_or(0.0), Island::Gpu);
    let mem = s.mem_used as f32 / s.mem_total.max(1) as f32;
    load(ui, row[2], "Memory", &if s.mem_total > 0 { part(mem) } else { "…".into() }, mem, Island::Memory);
    a.cut_top(12.0);
    sliders(ui, &mut a, 10.0);
    a.cut_top(2.0);
    let quiet = st.cfg.alerts.do_not_disturb;
    let filming = st.recording.is_some();
    let mut tiles: Vec<(char, &str, Option<bool>, Act)> = vec![(g::CAMERA, "Screenshot", None, Act::Snip)];
    if st.cfg.record.on {
        tiles.push((if filming { g::STOP } else { g::FILM }, if filming { "Stop" } else { "Record" }, Some(filming), Act::Record(false)));
    }
    tiles.push((g::BELL, "Quiet", Some(quiet), Act::Set(Rc::new(|c| c.alerts.do_not_disturb ^= true))));
    let cells = a.cut_top(62.0).columns(tiles.len(), 8.0);
    for ((glyph, name, on, act), r) in tiles.into_iter().zip(cells) {
        super::quick::small(ui, r, glyph, name, on, act);
    }
    a.cut_top(12.0);
    if st.visible_track().is_some() {
        media(ui, a.cut_top(116.0));
        a.cut_top(12.0);
    }
    ui.button(a.cut_top(36.0), None, "Open the Xbox Game Bar", Kind::Normal, Act::Url("ms-gamebar:".into()));
}
