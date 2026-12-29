//! A menu of Windows, in our look.
use crate::native::{Native, Row};
use crate::state::*;
use crate::ui::*;
use bardeck_compose::painter::Shared;
use bardeck_core::rect;

const PAD: f32 = 7.0;
const GAP: f32 = 9.0;

/// The menu, and what the line it belongs to is called if there is no room for the menu with that line.
fn find(st: &State, w: isize) -> Option<(&Native, Option<&str>)> {
    let i = st.native.iter().position(|n| n.window == w)?;
    let from = (i > 1).then(|| {
        let n = &st.native[i - 1];
        n.open.and_then(|l| n.lines.get(l)).map_or("", |l| l.label.as_str())
    });
    Some((&st.native[i], from))
}
/// As high as those of ours, unless there are many.
fn row(rows: &[Row], back: bool, ctx: Ctx) -> f32 {
    let gaps = rows.iter().filter(|r| **r == Row::Gap).count();
    let lines = rows.len() - gaps + back as usize;
    ((ctx.h - 84.0 - 2.0 * PAD - gaps as f32 * GAP) / lines.max(1) as f32).floor().clamp(20.0, 30.0)
}

pub fn size(st: &State, sh: &Shared, ctx: Ctx, w: isize) -> (f32, f32) {
    let Some((n, from)) = find(st, w) else { return (120.0, 40.0) };
    let wide = |s: &str, size| if s.is_empty() { 0.0 } else { sh.measure(s, size, 400, None).0 };
    let line = |l: &bardeck_platform::menus::Line| wide(&l.label, 13.0) + if l.keys.is_empty() { 0.0 } else { wide(&l.keys, 11.5) + 24.0 };
    let widest = n.lines.iter().map(line).chain(from.map(|f| wide(f, 13.0))).fold(120.0, f32::max).min(420.0);
    let rows = n.rows();
    let one = row(&rows, from.is_some(), ctx);
    let high: f32 = rows.iter().map(|r| if *r == Row::Gap { GAP } else { one }).sum();
    (widest.ceil() + 86.0, high + from.map_or(0.0, |_| one) + 2.0 * PAD)
}

pub fn draw(ui: &mut Ui, w: isize) {
    let (st, c) = (ui.st, ui.c);
    let Some((n, from)) = find(st, w) else { return };
    let rows = n.rows();
    let high = row(&rows, from.is_some(), ui.ctx);
    let mut a = ui.p.area().inset(PAD, PAD);
    if let Some(name) = from {
        let r = a.cut_top(high);
        ui.spot(r, name, 8.0, Act::NativeBack);
        let mut q = r.inset(11.0, 0.0);
        ui.p.icon(g::LEFT, q.cut_left(16.0), 10.0, c.dim);
        q.cut_left(12.0);
        ui.text(name, q, 13.0, 600, c.text);
    }
    for one in rows {
        let r = a.cut_top(if one == Row::Gap { GAP } else { high });
        let i = match one {
            Row::Line(i) => i,
            Row::Gap => {
                ui.p.fill(rect(r.x + 8.0, r.cy() - 0.5, r.w - 16.0, 1.0), 0.0, c.line);
                continue;
            }
            Row::More => {
                ui.spot(r, "More", 8.0, Act::NativeMore(w));
                let mut q = r.inset(11.0, 0.0);
                ui.p.icon(g::DOWN, q.cut_left(16.0), 10.0, c.dim);
                q.cut_left(12.0);
                ui.text("More", q, 13.0, 400, c.text);
                continue;
            }
        };
        let l = &n.lines[i];
        if n.open == Some(i) || n.keys && n.at == Some(i) {
            ui.p.fill(r, 8.0, c.text.alpha(0.08));
        }
        let s = ui.spot(r, &l.label, 8.0, Act::Native(w, i));
        s.glow = s.glow.filter(|_| !l.grey);
        let mut q = r.inset(11.0, 0.0);
        let sign = q.cut_left(16.0);
        if l.checked {
            ui.p.icon(g::CHECK, sign, 12.0, c.accent);
        } else if let Some(b) = n.pictures.get(&i) {
            ui.p.image_fit(b, sign.center(16.0, 16.0), if l.grey { 0.4 } else { 1.0 });
        }
        q.cut_left(12.0);
        let end = q.cut_right(12.0);
        if l.more {
            ui.p.icon(g::RIGHT, end, 10.0, c.dim);
        }
        if !l.keys.is_empty() {
            let wide = ui.p.measure(&l.keys, 11.5, 400).ceil() + 1.0;
            ui.right(&l.keys, q.cut_right(wide), 11.5, 400, c.faint);
            q.cut_right(8.0);
        }
        ui.text(&l.label, q, 13.0, 400, if l.grey { c.faint } else { c.text });
    }
}
