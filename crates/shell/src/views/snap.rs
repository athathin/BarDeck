//! Win+Z: parts of the screen for the window, and then others for the rest of it.
use crate::state::*;
use crate::ui::*;
use bardeck_core::zones::part;
use bardeck_core::{rect, Rect};

const PAD: f32 = 18.0;
const COLS: usize = 3;
const W: f32 = 468.0;
const GAP: f32 = 10.0;
const TILE: f32 = (W - 2.0 * PAD - (COLS - 1) as f32 * GAP) / COLS as f32;
/// The second step: windows for what is left.
const SHOT: f32 = (W - 2.0 * PAD - GAP) / 2.0;
const SHOT_H: f32 = 132.0;
/// How many of them are offered.
pub const SEEN: usize = 6;

/// How high a small screen is that is as wide as a tile.
fn tile_h(st: &State) -> f32 {
    (TILE * st.snap.area.h / st.snap.area.w.max(1.0)).clamp(60.0, 150.0)
}
pub fn size(st: &State) -> (f32, f32) {
    let s = &st.snap;
    let inner = match s.next {
        _ if s.window == 0 => 120.0,
        Some(_) => s.others.len().min(SEEN).div_ceil(2) as f32 * (SHOT_H + GAP) - GAP + 10.0 + 36.0,
        None => s.layouts.len().div_ceil(COLS) as f32 * (tile_h(st) + GAP) - GAP,
    };
    (W, PAD * 2.0 + 34.0 + 12.0 + inner)
}
/// A small screen with its parts. `mark`: how each of them looks, and the number on it.
fn screen(ui: &Ui, r: Rect, zones: &[Rect], mark: impl Fn(usize) -> (bardeck_core::color::Color, Option<usize>)) -> Vec<Rect> {
    ui.p.fill(r, 8.0, ui.c.well);
    zones
        .iter()
        .enumerate()
        .map(|(i, z)| {
            let q = part(*z, r.inset(4.0, 4.0)).inset(1.5, 1.5);
            let (fill, n) = mark(i);
            ui.p.fill(q, 7.0, fill);
            if let Some(n) = n {
                ui.center(&n.to_string(), q, 13.0, 600, ui.c.text);
            }
            q
        })
        .collect()
}
pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let s = &st.snap;
    let mut a = ui.p.area().inset(PAD, PAD);
    let mut h = a.cut_top(34.0);
    a.cut_top(12.0);
    ui.icon_button(h.cut_right(30.0).center(30.0, 30.0), g::CLOSE, "Close", Act::Close);
    h.cut_right(8.0);
    if s.window == 0 {
        ui.text("Snap", h, 15.0, 600, c.text);
        return ui.empty(a, g::WINDOW, "No window to place", "Click one first, then press Win+Z");
    }
    if let (Some(next), Some(l)) = (s.next, s.at.and_then(|i| s.layouts.get(i))) {
        let small = h.cut_left(34.0 * s.area.w / s.area.h.max(1.0));
        screen(ui, small, &l.zones, |i| (if i == next { c.accent } else { c.track }, None));
        h.cut_left(12.0);
        ui.text("What goes there?", h, 15.0, 600, c.text);
        let foot = a.cut_bottom(36.0);
        a.cut_bottom(10.0);
        let foot = foot.columns(2, 8.0);
        ui.button(foot[0], None, "Leave it free", Kind::Normal, Act::SnapSkip);
        ui.button(foot[1], None, "Done", Kind::Normal, Act::Close);
        for (i, w) in s.others.iter().take(SEEN).enumerate() {
            let Some(win) = st.wins.iter().find(|x| x.hwnd == *w) else { continue };
            let id = st.owner.get(w).cloned().unwrap_or_default();
            let r = rect(a.x + (i % 2) as f32 * (SHOT + GAP), a.y + (i / 2) as f32 * (SHOT_H + GAP), SHOT, SHOT_H);
            ui.spot(r, &win.title, 8.0, Act::SnapNext(*w));
            let mut t = rect(r.x + 9.0, r.y + 4.0, r.w - 14.0, 22.0);
            ui.picture(&IconRef::App(id.clone()), t.cut_left(17.0).center(16.0, 16.0));
            t.cut_left(7.0);
            ui.text(&win.title, t, 12.0, 400, c.dim);
            let shot = rect(r.x + 6.0, r.y + 28.0, r.w - 12.0, r.h - 34.0);
            ui.p.fill(shot, 8.0, c.card);
            if win.minimized {
                ui.picture(&IconRef::App(id), shot.center(40.0, 40.0));
            }
            ui.out.thumbs.push((*w, shot));
        }
        return;
    }
    if let Some(id) = st.owner.get(&s.window) {
        ui.picture(&IconRef::App(id.clone()), h.cut_left(22.0).center(20.0, 20.0));
        h.cut_left(10.0);
    }
    let title = st.wins.iter().find(|w| w.hwnd == s.window).map_or("", |w| w.title.as_str());
    ui.text(title, h, 14.0, 600, c.text);
    let high = tile_h(st);
    for (n, l) in s.layouts.iter().enumerate() {
        let r = rect(a.x + (n % COLS) as f32 * (TILE + GAP), a.y + (n / COLS) as f32 * (high + GAP), TILE, high);
        let on = s.at == Some(n);
        let zones = screen(ui, r, &l.zones, |i| (c.track, on.then_some(i + 1)));
        for (i, z) in zones.into_iter().enumerate() {
            ui.spot(z, &format!("{}, part {}", l.name, i + 1), 7.0, Act::Snap(n, i));
        }
        if on {
            ui.p.stroke(r, 8.0, 1.5, c.accent);
        }
    }
}
