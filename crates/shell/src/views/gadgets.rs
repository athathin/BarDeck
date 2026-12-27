//! What lies on the desktop: the time, how busy the computer is, the Recycle Bin.
use super::bar::{load_color, percent, speed};
use crate::state::*;
use crate::ui::*;
use bardeck_core::color::Color;
use bardeck_core::config::Gadget;
use bardeck_core::date::minutes;
use bardeck_core::words::{plural, weekday};
use bardeck_core::{rect, Rect};

const W: f32 = 212.0;
const PAD: f32 = 14.0;
const HEAD: f32 = 26.0;
const ROW: f32 = 25.0;
/// The bars of the traffic are full at ten megabits per second.
const FULL: f64 = 1_310_720.0;

pub fn name(g: Gadget) -> &'static str {
    match g {
        Gadget::Clock => "Clock",
        Gadget::System => "System",
        Gadget::Network => "Network",
        Gadget::Disk => "Disks",
        Gadget::Bin => "Recycle Bin",
    }
}

pub fn size(st: &State, g: Gadget) -> (f32, f32) {
    let rows = match g {
        Gadget::Clock => return (W, 72.0),
        Gadget::System => 3,
        Gadget::Network => 3,
        Gadget::Disk => st.stats.disks.len().max(1),
        Gadget::Bin => 1,
    };
    (W, HEAD + rows as f32 * ROW + 16.0)
}

fn row(ui: &mut Ui, a: &mut Rect, label: &str, value: &str, bar: Option<(f32, Color)>) -> Rect {
    let c = ui.c;
    let r = a.cut_top(ROW);
    let w = ui.p.measure(value, 12.0, 600) + 4.0;
    let mut t = rect(r.x, r.y + 1.0, r.w, 17.0);
    ui.right(value, t.cut_right(w), 12.0, 600, c.text);
    ui.text(label, t, 12.0, 400, c.dim);
    if let Some((v, col)) = bar {
        let v = v.clamp(0.0, 1.0);
        let b = rect(r.x, r.bottom() - 5.0, r.w, 3.0);
        ui.p.fill(b, 1.5, c.track);
        if v > 0.0 {
            ui.p.fill(rect(b.x, b.y, (b.w * v).max(3.0), b.h), 1.5, col);
        }
    }
    r
}

pub fn draw(ui: &mut Ui, g: Gadget) {
    let (st, c) = (ui.st, ui.c);
    let all = ui.p.area();
    let mut a = all.inset(PAD, 8.0);
    if g == Gadget::Clock {
        ui.center(&st.clock(minutes(st.now)), a.cut_top(34.0), 26.0, 600, c.text);
        let d = st.today();
        ui.text(weekday(d.weekday()), a, 12.0, 400, c.dim);
        ui.right(&format!("{:02}.{:02}.{}", d.d, d.m, d.y), a, 12.0, 400, c.dim);
        return;
    }
    let head = a.cut_top(HEAD);
    ui.center(name(g), head, 13.0, 600, c.text);
    let s = &st.stats;
    let title = match g {
        Gadget::System => Act::Url("taskmgr.exe".into()),
        Gadget::Network if !st.cfg.desk.network_link.is_empty() => Act::Url(st.cfg.desk.network_link.clone()),
        Gadget::Network => Act::Url("ms-settings:network".into()),
        Gadget::Disk => Act::Files,
        _ => Act::Url("shell:RecycleBinFolder".into()),
    };
    let lit = if g == Gadget::Bin { all.inset(6.0, 6.0) } else { head.inset(-8.0, 1.0) };
    ui.spot(lit, name(g), 8.0, title);
    match g {
        Gadget::System => {
            let mem = s.mem_used as f32 / s.mem_total.max(1) as f32;
            for (l, v) in [("Processor", s.cpu), ("Memory", mem), ("Swap", s.swap)] {
                row(ui, &mut a, l, &percent(v), Some((v, load_color(&c, v))));
            }
        }
        Gadget::Network => {
            let own = &st.cfg.desk.network_text;
            let (l, v) = match () {
                _ if !own.is_empty() => ("IP address", own.as_str()),
                _ if st.net.name.is_empty() => ("Not connected", ""),
                _ => (st.net.name.as_str(), ""),
            };
            row(ui, &mut a, l, v, None);
            for (l, v) in [("Upload", s.up), ("Download", s.down)] {
                row(ui, &mut a, l, &speed(v), Some(((v / FULL) as f32, c.accent)));
            }
        }
        Gadget::Disk => {
            for d in &s.disks {
                let (used, root) = (d.total.saturating_sub(d.free), format!("{}:\\", d.letter));
                let v = used as f32 / d.total.max(1) as f32;
                let r = row(ui, &mut a, &root, &format!("{} / {}", bytes(used), bytes(d.total)), Some((v, load_color(&c, v))));
                ui.spot(rect(r.x - 6.0, r.y - 1.0, r.w + 12.0, r.h), &root, 8.0, Act::Url(root.clone()));
            }
        }
        Gadget::Bin => {
            let (n, size) = s.bin.unwrap_or_default();
            row(ui, &mut a, &plural(n, "item", "items"), &bytes(size), None);
        }
        Gadget::Clock => {}
    }
}
