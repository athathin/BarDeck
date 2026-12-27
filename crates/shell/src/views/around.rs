//! Desktops, help with seeing and typing, connections through a VPN, and the clocks of other places.
use crate::state::*;
use crate::ui::*;
use bardeck_core::cities::apart;
use bardeck_core::date::minutes;
use bardeck_core::{rect, Rect};
use bardeck_platform::desktops::{Cmd, Desktop};
use bardeck_platform::{air, ease};

const PAD: f32 = 16.0;
const ROW: f32 = 46.0;

// Desktops.

pub fn desktops_size(st: &State, ctx: Ctx) -> (f32, f32) {
    (340.0, (PAD * 2.0 + 34.0 + st.desktops.all.len().max(1) as f32 * ROW + 8.0 + 36.0).min(crate::layout::room(st, ctx)))
}
pub fn desktops(ui: &mut Ui) {
    let st = ui.st;
    let mut a = ui.p.area().inset(PAD, PAD);
    ui.text("Desktops", a.cut_top(28.0).inset(4.0, 0.0), 15.0, 600, ui.c.text);
    a.cut_top(6.0);
    ui.button(a.cut_bottom(36.0), Some(g::ADD), "New desktop", Kind::Normal, Act::Desktop(Cmd::New));
    a.cut_bottom(8.0);
    ui.out.body = Some((a, st.desktops.all.len() as f32 * ROW));
}
pub fn desktop_list(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    for (i, d) in st.desktops.all.iter().enumerate() {
        let r = a.cut_top(ROW).inset(0.0, 2.0);
        if st.renaming == Some(d.id) {
            let mut r = r;
            ui.button(r.cut_right(76.0).inset(0.0, 2.0), None, "Rename", Kind::Primary, Act::Submit(Field::Desktop));
            r.cut_right(8.0);
            ui.field(r.inset(0.0, 2.0), Field::Desktop, "Name", Some(g::EDIT), 13.0);
            continue;
        }
        let on = i == st.desktops.at;
        ui.p.fill(r, 8.0, if on { c.accent.alpha(0.22) } else { c.card });
        ui.spot(r, &d.name, 8.0, if on { Act::None } else { Act::Desktop(Cmd::Go(d.id)) }).role = Role::Radio(on);
        let mut r = r.inset(12.0, 0.0);
        ui.p.icon(g::SCREEN, r.cut_left(18.0), 15.0, if on { c.accent } else { c.dim });
        r.cut_left(10.0);
        if st.desktops.all.len() > 1 {
            ui.icon_button(r.cut_right(30.0).center(28.0, 28.0), g::CLOSE, &format!("Remove {}", d.name), Act::Desktop(Cmd::Remove(d.id))).tip =
                Some("Remove. Its windows go to the one beside it".into());
        }
        ui.icon_button(r.cut_right(30.0).center(28.0, 28.0), g::EDIT, &format!("Rename {}", d.name), Act::DesktopName(Some(d.id))).tip = Some("Rename".into());
        ui.text(&d.name, r, 13.0, if on { 600 } else { 400 }, c.text);
    }
}

pub const STRIP: f32 = 46.0;
/// Above all windows, as in the Task View of Windows. `r` is the line for it.
pub fn strip(ui: &mut Ui, mut r: Rect) {
    let (st, c) = (ui.st, ui.c);
    let all = &st.desktops.all;
    let n = all.len() as f32;
    let w = ((r.w - 40.0) / n).min(150.0);
    r = r.center(n * w + 40.0, r.h);
    let one = |ui: &mut Ui, r: Rect, i: usize, d: &Desktop| {
        let on = i == st.desktops.at;
        ui.p.fill(r, 8.0, if on { c.accent.alpha(0.24) } else { c.card });
        let s = ui.spot(r, &d.name, 8.0, if on { Act::None } else { Act::Desktop(Cmd::Go(d.id)) });
        s.role = Role::Radio(on);
        s.alt = Act::Open(What::Menu(Menu::Desktop(d.id)));
        ui.center(&d.name, r.inset(8.0, 0.0), 12.5, if on { 600 } else { 400 }, if on { c.text } else { c.dim });
    };
    for (i, d) in all.iter().enumerate() {
        one(ui, r.cut_left(w).inset(3.0, 5.0), i, d);
    }
    ui.icon_button(r.center(32.0, 32.0), g::ADD, "New desktop", Act::Desktop(Cmd::New)).tip = Some("New desktop".into());
}

// Quick settings.

/// Programs of Windows that help, and the keys that can be made easier.
const HELP: [(char, &str, &str, &str); 5] = [
    (g::SEARCH, "Magnifier", "Win with + and − changes the size, Win+Esc ends it", "magnify.exe"),
    (g::SPEAKER, "Narrator", "Reads the screen aloud", "narrator.exe"),
    (g::TEXT, "Live captions", "Writes down what the computer plays", "LiveCaptions.exe"),
    (g::MIC, "Voice access", "Use the computer by speaking", "VoiceAccess.exe"),
    (g::KEYBOARD, "On-screen keyboard", "", "osk.exe"),
];
const KEYS: [(ease::Keys, &str, &str); 3] = [
    (ease::Keys::Sticky, "Sticky keys", "Shift, Ctrl and Alt one after the other"),
    (ease::Keys::Filter, "Filter keys", "Ignores short and repeated presses"),
    (ease::Keys::Toggle, "Toggle keys", "A sound for Caps Lock and Num Lock"),
];
pub const EASE: f32 = (HELP.len() + KEYS.len()) as f32 * ROW + 8.0 + 36.0;
fn line(ui: &mut Ui, r: Rect, glyph: char, title: &str, sub: &str) {
    let mut r = r.inset(12.0, 0.0);
    ui.p.icon(glyph, r.cut_left(18.0), 15.0, ui.c.dim);
    r.cut_left(12.0);
    if sub.is_empty() {
        return ui.text(title, r, 13.0, 600, ui.c.text);
    }
    ui.text(title, rect(r.x, r.cy() - 18.0, r.w, 18.0), 13.0, 600, ui.c.text);
    ui.text(sub, rect(r.x, r.cy(), r.w, 16.0), 11.5, 400, ui.c.dim);
}
pub fn help(ui: &mut Ui, mut a: Rect) {
    let c = ui.c;
    for (glyph, title, sub, exe) in HELP {
        let r = a.cut_top(ROW).inset(0.0, 2.0);
        ui.p.fill(r, 8.0, c.card);
        ui.spot(r, title, 8.0, Act::Url(exe.into()));
        line(ui, r, glyph, title, sub);
    }
    for ((k, title, sub), on) in KEYS.into_iter().zip(ui.st.eased) {
        let mut r = a.cut_top(ROW).inset(0.0, 2.0);
        ui.p.fill(r, 8.0, c.card);
        let t = r.cut_right(58.0);
        ui.toggle(rect(t.x, t.cy() - 16.0, 50.0, 32.0), 4.0, 16.0, on, title, Act::Ease(k, !on));
        line(ui, r, g::KEYBOARD, title, sub);
    }
    a.cut_top(8.0);
    ui.button(a.cut_top(36.0), None, "All settings", Kind::Normal, Act::Url("ms-settings:easeofaccess".into()));
}
pub fn vpn_height(st: &State) -> f32 {
    st.air.vpns.len() as f32 * ROW + 8.0 + 36.0
}
pub fn vpns(ui: &mut Ui, mut a: Rect) {
    let c = ui.c;
    for v in &ui.st.air.vpns {
        let r = a.cut_top(ROW).inset(0.0, 2.0);
        ui.p.fill(r, 8.0, if v.on { c.accent.alpha(0.22) } else { c.card });
        ui.spot(r, &v.name, 8.0, Act::Air(air::Cmd::Vpn(v.name.clone(), !v.on))).role = Role::Toggle(v.on);
        line(ui, r, g::VPN, &v.name, if v.on { "Connected" } else { "" });
    }
    a.cut_top(8.0);
    ui.button(a.cut_top(36.0), None, "VPN settings", Kind::Normal, Act::Url("ms-settings:network-vpn".into()));
}

// Clocks.

pub const CLOCKS: f32 = 54.0;
/// How many fit beside each other.
pub const MOST: usize = 4;
pub fn clocks(ui: &mut Ui, a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let n = st.clocks.len().min(MOST);
    for (r, (name, ahead)) in a.columns(n, 8.0).into_iter().zip(&st.clocks) {
        let there = st.now + ahead;
        let days = there.div_euclid(86400) - st.now.div_euclid(86400);
        let day = match days {
            0 => String::new(),
            1 => ", tomorrow".into(),
            _ => ", yesterday".into(),
        };
        ui.card(r);
        let time = st.clock(minutes(there));
        ui.center(name, rect(r.x + 6.0, r.y + 7.0, r.w - 12.0, 16.0), 11.5, 400, c.dim);
        ui.center(&time, rect(r.x + 4.0, r.y + 23.0, r.w - 8.0, 22.0), 15.0, 600, c.text);
        // Said, and shown when pointed at: there is little room.
        let s = ui.spot(r, &format!("{name} {time}"), 10.0, Act::None);
        s.tip = Some(format!("{name}: {}{day}", apart(*ahead)));
    }
}
