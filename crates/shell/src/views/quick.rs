//! Quick settings: what the status island grows into.
use super::bar::{battery_glyph, net_glyph, percent, volume_glyph};
use crate::state::*;
use crate::ui::*;
use bardeck_core::{rect, Rect};
use bardeck_platform::air::Cmd;
use bardeck_platform::power::Mode;
use bardeck_platform::project::Way;
use std::rc::Rc;

const W: f32 = 384.0;
const PAD: f32 = 16.0;
const TRAY_COLS: usize = 8;

/// The icons of the programs in the background, with a heading.
fn background(ui: &mut Ui, a: &mut Rect, cols: usize) {
    let st = ui.st;
    let icons: Vec<usize> = st.background().collect();
    ui.text("In the background", a.cut_top(28.0).inset(4.0, 0.0), 12.5, 600, ui.c.dim);
    for row in icons.chunks(cols) {
        for (i, r) in row.iter().zip(a.cut_top(42.0).columns(cols, 0.0)) {
            let t = &st.tray[*i];
            let q = r.center(38.0, 38.0);
            let tip = if t.tip.is_empty() { "App in the background".to_string() } else { t.tip.replace(['\r', '\n'], " ") };
            let s = ui.spot(q, &tip, 8.0, Act::Tray(*i));
            s.alt = Act::TrayMenu(*i);
            s.tip = Some(tip);
            let key = t.key();
            (s.drag, s.pic) = (Some(key.clone()), Some(key.clone()));
            let draw = st.icon(&key).map_or_else(|| Drawn::Letter(t.tip.clone()), |b| Drawn::Icon(b, 1.0));
            ui.out.sprites.push(Sprite { key, r: q.center(16.0, 16.0), draw, magnify: false });
        }
    }
}
/// How many of them go beside each other in a panel of their own.
fn tray_cols(st: &State) -> usize {
    st.background().count().clamp(4, 6)
}
fn brightness(st: &State, ctx: Ctx) -> Option<&bardeck_platform::power::Screen> {
    st.screens.iter().find(|s| s.monitor == ctx.monitor)
}

#[test]
fn brightness_never_controls_a_different_screen() {
    let look = bardeck_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true };
    let mut st = State::new(Default::default(), look);
    let ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0, ..Default::default() };
    st.screens.push(bardeck_platform::power::Screen { monitor: 2, level: 0.5 });
    assert!(brightness(&st, ctx).is_none());
    st.screens.push(bardeck_platform::power::Screen { monitor: 1, level: 0.3 });
    assert_eq!(brightness(&st, ctx).unwrap().level, 0.3);
}

/// What a page of this panel is about.
pub fn part(q: Quick) -> Part {
    match q {
        Quick::Main => Part::Quick,
        Quick::Tray => Part::Tray,
        Quick::Notes => Part::Notes,
        Quick::Wifi => Part::Wifi,
        Quick::Bluetooth => Part::Bluetooth,
        Quick::Cast | Quick::Project => Part::Screen,
        Quick::Sound => Part::Sound,
        Quick::Power => Part::Energy,
        Quick::Ease => Part::Quick,
        Quick::Vpn => Part::Wifi,
    }
}

/// The programs that work the hardest, below the battery.
const EATERS: f32 = 28.0 + 3.0 * 34.0 + 10.0;
/// The height of a slider.
pub const LEVEL: f32 = 38.0;
/// How many of them there are: a screen may not say how bright it is.
pub fn levels(st: &State, ctx: Ctx) -> f32 {
    1.0 + brightness(st, ctx).is_some() as u8 as f32
}
/// Brightness and volume, one below the other.
pub fn sliders(ui: &mut Ui, a: &mut Rect, gap: f32) {
    let st = ui.st;
    if let Some(s) = brightness(st, ui.ctx) {
        ui.zone(rect(a.x, a.y, a.w, LEVEL), Part::Screen);
        ui.slider(a.cut_top(LEVEL), s.level, Some(g::SUN), "Brightness", Slide::Brightness(s.monitor));
        a.cut_top(gap);
    }
    ui.zone(rect(a.x, a.y, a.w, LEVEL), Part::Sound);
    ui.slider(a.cut_top(LEVEL), if st.sound.muted { 0.0 } else { st.sound.volume }, Some(volume_glyph(st)), "Volume", Slide::Volume);
    a.cut_top(gap);
}

/// The microphones, below the apps.
fn mics(st: &State) -> f32 {
    if st.sound.mics.is_empty() {
        0.0
    } else {
        12.0 + 28.0 + st.sound.mics.len() as f32 * 44.0 + 44.0
    }
}

pub fn size(st: &State, ctx: Ctx, q: Quick) -> (f32, f32) {
    let h = match q {
        Quick::Tray => {
            let cols = tray_cols(st);
            return (PAD * 2.0 + cols as f32 * 42.0, PAD * 2.0 + 28.0 + st.background().count().div_ceil(cols).max(1) as f32 * 42.0);
        }
        Quick::Main => {
            let sliders = levels(st, ctx);
            let n = st.background().count().div_ceil(TRAY_COLS) as f32;
            PAD * 2.0 + 2.0 * 62.0 + 8.0 + 12.0 + sliders * 48.0 + 3.0 * 66.0 + 2.0 * 8.0 + 12.0 + if n > 0.0 { 28.0 + n * 42.0 + 8.0 } else { 0.0 } + 36.0
        }
        Quick::Notes => PAD * 2.0 + 40.0 + if st.unread() == 0 { 200.0 } else { super::home::notes_height(st).min(480.0) },
        Quick::Wifi | Quick::Bluetooth | Quick::Cast => 440.0,
        Quick::Project => PAD * 2.0 + 48.0 + 4.0 * WAY + if st.project.second { 0.0 } else { 30.0 } + 10.0 + 36.0,
        Quick::Sound => (PAD * 2.0 + 48.0 + 28.0 + st.sound.devices.len() as f32 * 44.0 + 44.0 + st.sound.sessions.len().max(1) as f32 * 56.0 + mics(st)).min(620.0),
        Quick::Ease => PAD * 2.0 + 48.0 + super::around::EASE,
        Quick::Vpn => PAD * 2.0 + 48.0 + super::around::vpn_height(st),
        Quick::Power => {
            PAD * 2.0 + 48.0 + if st.battery.is_some() { 76.0 + EATERS } else { 0.0 } + if st.mode.is_some() { 28.0 + 40.0 + 12.0 } else { 0.0 } + 28.0 + st.plans.len() as f32 * 42.0 + 44.0
        }
    };
    (W, h.min(crate::layout::room(st, ctx)))
}

pub fn draw(ui: &mut Ui, q: Quick) {
    let a = ui.p.area().inset(PAD, PAD);
    match q {
        Quick::Main => main(ui, a),
        Quick::Tray => {
            let (cols, mut a) = (tray_cols(ui.st), a);
            background(ui, &mut a, cols);
        }
        Quick::Notes => notes(ui, a),
        Quick::Wifi => wifi(ui, a),
        Quick::Bluetooth => bluetooth(ui, a),
        Quick::Cast => cast(ui, a),
        Quick::Project => project(ui, a),
        Quick::Sound => {
            let mut a = a;
            head(ui, &mut a, "Sound", None);
            let st = ui.st;
            ui.out.body = Some((a, 28.0 + st.sound.devices.len() as f32 * 44.0 + 44.0 + st.sound.sessions.len().max(1) as f32 * 56.0 + mics(st)));
        }
        Quick::Power => power(ui, a),
        Quick::Ease | Quick::Vpn => {
            let mut a = a;
            let (title, page): (_, fn(&mut Ui, Rect)) = if q == Quick::Ease { ("Accessibility", super::around::help) } else { ("VPN", super::around::vpns) };
            head(ui, &mut a, title, None);
            page(ui, a);
        }
    }
}

fn head(ui: &mut Ui, a: &mut Rect, title: &str, switch: Option<(bool, Act)>) {
    let mut h = a.cut_top(36.0);
    a.cut_top(12.0);
    ui.icon_button(h.cut_left(34.0).center(32.0, 32.0), g::BACK, "Back", Act::Open(What::Quick(Quick::Main)));
    h.cut_left(8.0);
    if let Some((on, act)) = switch {
        lone(ui, h.cut_right(46.0), on, title, act);
    }
    ui.text(title, h, 15.0, 600, ui.c.text);
}

/// A switch on its own at the end of a line: it lights up evenly all around.
fn lone(ui: &mut Ui, r: Rect, on: bool, label: &str, act: Act) {
    ui.toggle(rect(r.right() - 46.0, r.cy() - 16.0, 50.0, 32.0), 4.0, 16.0, on, label, act);
}

/// A wide tile: the left part switches, the arrow leads further.
#[allow(clippy::too_many_arguments)]
fn wide(ui: &mut Ui, r: Rect, glyph: char, title: &str, sub: &str, on: bool, act: Act, more: Option<Act>) {
    let c = ui.c;
    if let Some(Act::Open(What::Quick(q))) = &more {
        ui.zone(r, part(*q));
    }
    ui.p.fill(r, 10.0, if on { c.accent.alpha(0.24) } else { c.card });
    let s = ui.spot(r, &format!("{title}: {sub}"), 10.0, act);
    s.role = Role::Toggle(on);
    let mut a = r.inset(11.0, 0.0);
    let i = a.cut_left(36.0).center(36.0, 36.0);
    ui.p.circle(i.cx(), i.cy(), 18.0, if on { c.accent } else { c.track });
    ui.p.icon(glyph, i, 16.0, if on { c.on_accent } else { c.text });
    a.cut_left(10.0);
    if let Some(m) = more {
        let b = a.cut_right(22.0);
        ui.p.icon(g::RIGHT, b, 11.0, c.dim);
        ui.spot(rect(b.x - 6.0, r.y, r.right() - b.x + 6.0, r.h), &format!("{title}: more"), 10.0, m);
    }
    ui.text(title, rect(a.x, a.cy() - 18.0, a.w, 18.0), 13.0, 600, c.text);
    ui.text(sub, rect(a.x, a.cy() + 1.0, a.w, 16.0), 11.5, 400, c.dim);
}

pub fn small(ui: &mut Ui, r: Rect, glyph: char, label: &str, on: Option<bool>, act: Act) {
    let c = ui.c;
    let lit = on == Some(true);
    ui.p.fill(r, 8.0, if lit { c.accent } else { c.card });
    ui.p.icon(glyph, rect(r.x, r.y + 9.0, r.w, 24.0), 17.0, if lit { c.on_accent } else { c.text });
    ui.center(label, rect(r.x + 3.0, r.bottom() - 25.0, r.w - 6.0, 16.0), 10.8, 400, if lit { c.on_accent } else { c.dim });
    let s = ui.spot(r, label, 8.0, act);
    if let Some(v) = on {
        s.role = Role::Toggle(v);
    }
}

pub fn mode_name(m: Mode) -> &'static str {
    match m {
        Mode::Efficiency => "Efficiency",
        Mode::Balanced => "Balanced",
        Mode::Performance => "Performance",
    }
}

fn main(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let n = &st.net;
    let row = a.cut_top(62.0).columns(2, 8.0);
    let name = if n.name.is_empty() { "Not connected" } else { &n.name };
    match n.wifi {
        Some(on) if n.wireless || n.name.is_empty() => {
            wide(ui, row[0], if on { net_glyph(st) } else { g::WIFI[0] }, "Wi-Fi", if on { name } else { "Off" }, on, Act::Wifi(!on), Some(Act::Open(What::Quick(Quick::Wifi))));
        }
        w => wide(
            ui,
            row[0],
            net_glyph(st),
            "Network",
            name,
            n.online,
            if w.is_some() { Act::Open(What::Quick(Quick::Wifi)) } else { Act::Url("ms-settings:network".into()) },
            w.map(|_| Act::Open(What::Quick(Quick::Wifi))),
        ),
    }
    let bt = n.bluetooth.unwrap_or(false);
    let sub = match n.devices.iter().find(|d| d.connected) {
        _ if n.bluetooth.is_none() => "Not available",
        _ if !bt => "Off",
        Some(d) => &d.name,
        None => "On",
    };
    wide(ui, row[1], g::BLUETOOTH, "Bluetooth", sub, bt, Act::Bluetooth(!bt), n.bluetooth.map(|_| Act::Open(What::Quick(Quick::Bluetooth))));
    a.cut_top(8.0);
    let row = a.cut_top(62.0).columns(2, 8.0);
    let out = st.sound.devices.iter().find(|d| d.id == st.sound.device);
    wide(
        ui,
        row[0],
        if out.is_some_and(|d| d.headphones) { g::HEADPHONES } else { g::SPEAKER },
        "Sound",
        out.map_or("No output", |d| &d.name),
        !st.sound.muted && out.is_some(),
        Act::Mute,
        Some(Act::Open(What::Quick(Quick::Sound))),
    );
    let plan = st.mode.map(mode_name).or(st.plans.iter().find(|p| p.active).map(|p| p.name.as_str())).unwrap_or("");
    let saver = st.battery.is_some_and(|b| b.saver) || st.mode == Some(Mode::Efficiency);
    wide(ui, row[1], if saver { g::LEAF } else { g::SPEED }, "Power", plan, saver, Act::Open(What::Quick(Quick::Power)), Some(Act::Open(What::Quick(Quick::Power))));
    a.cut_top(12.0);
    sliders(ui, &mut a, 10.0);

    let focus = st.timer.as_ref().is_some_and(|t| t.focus);
    let air = &st.air;
    let tiles: [(char, &str, Option<bool>, Act); 12] = [
        (g::BELL, "Quiet", Some(st.cfg.alerts.do_not_disturb), Act::Set(Rc::new(|c| c.alerts.do_not_disturb ^= true))),
        (g::FOCUS, "Focus", Some(focus), if focus { Act::TimerStop } else { Act::Focus }),
        (g::BRUSH, if c.dark { "Dark" } else { "Light" }, Some(c.dark), {
            let dark = c.dark;
            Act::Set(Rc::new(move |c| c.look.theme = if dark { bardeck_core::config::Theme::Light } else { bardeck_core::config::Theme::Dark }))
        }),
        (g::PICTURE, "Screenshot", None, Act::Snip),
        (g::PICKER, "Colour picker", None, Act::ColorPicker),
        (g::NIGHT, "Night light", air.night, air.night.map_or(Act::Url("ms-settings:nightlight".into()), |on| Act::Air(Cmd::Night(!on)))),
        (g::CAST, "Cast", None, Act::Open(What::Quick(Quick::Cast))),
        (g::ACCESS, "Accessibility", None, Act::Open(What::Quick(Quick::Ease))),
        (g::AIRPLANE, "Airplane", Some(air.airplane), Act::Air(Cmd::Airplane(!air.airplane))),
        (g::HOTSPOT, "Hotspot", Some(air.hotspot == Some(true)), air.hotspot.map_or(Act::Url("ms-settings:network-mobilehotspot".into()), |on| Act::Air(Cmd::Hotspot(!on)))),
        // One is a switch, several are a list.
        (
            g::VPN,
            "VPN",
            Some(air.vpns.iter().any(|v| v.on)),
            match &air.vpns[..] {
                [] => Act::Url("ms-settings:network-vpn".into()),
                [v] => Act::Air(Cmd::Vpn(v.name.clone(), !v.on)),
                _ => Act::Open(What::Quick(Quick::Vpn)),
            },
        ),
        (
            g::MIC,
            if st.sound.mic_muted { "Mic is off" } else { "Mic is on" },
            Some(!st.sound.mic_muted && !st.sound.mic.is_empty()),
            if st.sound.mic.is_empty() { Act::Url("ms-settings:sound".into()) } else { Act::MuteMic(!st.sound.mic_muted) },
        ),
    ];
    let mut it = tiles.into_iter().filter(|t| st.cfg.home.timer || !matches!(t.3, Act::Focus | Act::TimerStop));
    for _ in 0..3 {
        for r in a.cut_top(66.0).columns(4, 8.0) {
            if let Some((gl, l, on, act)) = it.next() {
                match gl {
                    g::BELL => ui.zone(r, Part::Notes),
                    g::FOCUS => ui.zone(r, Part::Timer),
                    g::BRUSH => ui.zone(r, Part::Look),
                    g::NIGHT => ui.zone(r, Part::Screen),
                    g::MIC => ui.zone(r, Part::Sound),
                    g::AIRPLANE | g::HOTSPOT | g::VPN => ui.zone(r, Part::Wifi),
                    _ => {}
                }
                small(ui, r, gl, l, on, act);
            }
        }
        a.cut_top(8.0);
    }
    a.cut_top(4.0);
    if st.background().next().is_some() {
        background(ui, &mut a, TRAY_COLS);
        a.cut_top(8.0);
    }
    let mut foot = a.cut_top(36.0);
    let power = foot.cut_right(36.0);
    ui.icon_button(power, g::POWER, "Power", Act::Open(What::Menu(Menu::Power)));
    if st.update {
        update_dot(ui, power);
    }
    ui.icon_button(foot.cut_right(36.0), g::SETTINGS, "Windows settings", Act::Url("ms-settings:".into())).tip = Some("Windows settings".into());
    ui.icon_button(foot.cut_right(36.0), g::LOCK, "Lock", Act::Session(Session::Lock));
    if let Some(b) = &st.battery {
        ui.p.icon(battery_glyph(b), foot.cut_left(24.0), 18.0, c.text);
        foot.cut_left(6.0);
        let left = b.minutes.map(|m| format!(" · {}", bardeck_core::date::span(m as i64 * 60))).unwrap_or_default();
        ui.text(&format!("{}%{left}", b.percent), foot, 12.5, 400, c.dim);
    } else if let Some(m) = st.in_use.microphone.first() {
        let words = format!("{} is listening", st.app_name(m));
        let line = rect(foot.x - 6.0, foot.y, (ui.p.measure(&words, 12.5, 400) + 38.0).min(foot.w), foot.h);
        ui.spot(line, &words, 8.0, Act::Url("ms-settings:privacy-microphone".into())).tip = Some("Microphone settings".into());
        ui.p.icon(g::MIC, foot.cut_left(20.0), 14.0, c.warn);
        foot.cut_left(6.0);
        ui.text(&words, foot, 12.5, 400, c.dim);
    }
}

/// On a button with the ways to leave: an update waits for a restart.
pub fn update_dot(ui: &mut Ui, r: Rect) {
    ui.p.circle(r.cx() + 9.0, r.cy() - 9.0, 3.5, ui.c.warn);
    if let Some(s) = ui.out.spots.last_mut() {
        s.tip = Some("An update waits for a restart".into());
    }
}

/// What the bell on the bar opens.
fn notes(ui: &mut Ui, mut a: Rect) {
    let mut h = a.cut_top(32.0);
    a.cut_top(8.0);
    let quiet = ui.st.cfg.alerts.do_not_disturb;
    lone(ui, h.cut_right(46.0), quiet, "Quiet", Act::Set(Rc::new(|c| c.alerts.do_not_disturb ^= true)));
    h.cut_right(8.0);
    ui.right("Quiet", h.cut_right(80.0), 12.5, 400, ui.c.dim);
    ui.text("Notifications", h.inset(4.0, 0.0), 15.0, 600, ui.c.text);
    if ui.st.unread() == 0 {
        super::home::no_notes(ui, a);
    } else {
        ui.out.body = Some((a, super::home::notes_height(ui.st)));
    }
}

fn wifi(ui: &mut Ui, mut a: Rect) {
    let st = ui.st;
    let on = st.net.wifi.unwrap_or(false);
    head(ui, &mut a, "Wi-Fi", st.net.wifi.map(|on| (on, Act::Wifi(!on))));
    let mut foot = a.cut_bottom(36.0);
    if on {
        let [refresh, settings] = foot.columns(2, 8.0)[..] else { return };
        foot = settings;
        if st.net.scanning {
            ui.button(refresh, None, "Refreshing…", Kind::Quiet, Act::None).glow = None;
        } else {
            ui.button(refresh, Some(g::REFRESH), "Refresh", Kind::Normal, Act::RefreshWifi);
        }
    }
    ui.button(foot, None, "Network settings", Kind::Normal, Act::Url("ms-settings:network-wifi".into()));
    a.cut_bottom(10.0);
    if !on {
        ui.empty(a, g::WIFI[0], "Wi-Fi is off", "");
    } else if st.net.blocked {
        ui.empty(rect(a.x, a.y, a.w, a.h - 40.0), g::PLACE, "Windows hides the network list", "Allow location access for desktop apps");
        ui.button(rect(a.cx() - 90.0, a.bottom() - 110.0, 180.0, 34.0), None, "Open settings", Kind::Normal, Act::Url("ms-settings:privacy-location".into()));
    } else if st.net.networks.is_empty() {
        ui.empty(a, g::WIFI[4], "Looking for networks…", "");
    } else {
        let ask = st.wifi_ask.is_some() as u8 as f32 * 46.0;
        ui.out.body = Some((a, st.net.networks.len() as f32 * 48.0 + ask));
    }
}

fn cast(ui: &mut Ui, mut a: Rect) {
    let st = ui.st;
    head(ui, &mut a, "Cast", None);
    let foot = a.cut_bottom(36.0).columns(2, 8.0);
    ui.button(foot[0], None, "Project", Kind::Normal, Act::Open(What::Quick(Quick::Project)));
    ui.button(foot[1], None, "Cast settings", Kind::Normal, Act::Url(bardeck_platform::cast::SETTINGS.into()));
    a.cut_bottom(10.0);
    if !st.cast.displays.is_empty() {
        ui.out.body = Some((a, st.cast.displays.len() as f32 * 48.0));
    } else if st.net.wifi == Some(false) {
        ui.empty(a, g::WIFI[0], "Wi-Fi is off", "Wireless screens need it");
    } else if st.cast.looking {
        ui.empty(a, g::CAST, "Looking for screens…", "");
    } else {
        ui.empty(a, g::CAST, "No screens found yet", "Switch on screen mirroring on the TV");
    }
}
const WAY: f32 = 58.0;
fn project(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    head(ui, &mut a, "Project", None);
    let foot = a.cut_bottom(36.0).columns(2, 8.0);
    ui.button(foot[0], None, "Cast", Kind::Normal, Act::Open(What::Quick(Quick::Cast)));
    ui.button(foot[1], None, "Display settings", Kind::Normal, Act::Url("ms-settings:display".into()));
    a.cut_bottom(10.0);
    for w in Way::ALL {
        let (name, sub) = match w {
            Way::First => ("PC screen only", "The second one stays dark"),
            Way::Duplicate => ("Duplicate", "Both show the same"),
            Way::Extend => ("Extend", "More room for your windows"),
            Way::Second => ("Second screen only", "This one goes dark"),
        };
        let r = a.cut_top(WAY).inset(0.0, 2.0);
        let on = st.project.now == Some(w);
        // Without a second screen there is nothing to choose.
        let there = st.project.second || on;
        if there {
            ui.spot(r, name, 8.0, if on { Act::Close } else { Act::Project(w) }).role = Role::Radio(on);
        }
        let mut r = r.inset(12.0, 0.0);
        screens(
            ui,
            w,
            r.cut_left(34.0).center(34.0, 20.0),
            if on {
                c.accent
            } else if there {
                c.text
            } else {
                c.faint
            },
        );
        r.cut_left(14.0);
        if on {
            ui.p.icon(g::CHECK, r.cut_right(20.0), 14.0, c.accent);
        }
        ui.text(name, rect(r.x, r.y + 8.0, r.w, 20.0), 13.0, if on { 600 } else { 400 }, if there { c.text } else { c.faint });
        ui.text(sub, rect(r.x, r.y + 28.0, r.w, 16.0), 11.5, 400, if there { c.dim } else { c.faint });
    }
    if !st.project.second {
        ui.center("Connect a second screen to choose", a, 12.0, 400, c.faint);
    }
}
/// Two small screens; the dark one is only an outline.
fn screens(ui: &Ui, w: Way, r: Rect, col: bardeck_core::color::Color) {
    let lit = [w != Way::Second, w != Way::First];
    for (s, lit) in r.columns(2, 4.0).into_iter().zip(lit) {
        let s = s.center(s.w, 12.0);
        ui.p.stroke(s, 2.5, 1.2, col);
        if lit {
            ui.p.fill(s.inset(2.5, 2.5), 1.0, col);
        }
    }
    if w == Way::Extend {
        ui.p.fill(rect(r.cx() - 3.0, r.cy() - 0.6, 6.0, 1.2), 0.6, col);
    }
}
fn bluetooth(ui: &mut Ui, mut a: Rect) {
    let st = ui.st;
    let on = st.net.bluetooth.unwrap_or(false);
    head(ui, &mut a, "Bluetooth", st.net.bluetooth.map(|on| (on, Act::Bluetooth(!on))));
    let foot = a.cut_bottom(36.0);
    ui.button(foot, Some(g::ADD), "Devices", Kind::Normal, Act::Url("ms-settings:bluetooth".into()));
    a.cut_bottom(10.0);
    if !on {
        ui.empty(a, g::BLUETOOTH, "Bluetooth is off", "");
    } else if st.net.devices.is_empty() {
        ui.empty(a, g::BLUETOOTH, "No paired devices", "");
    } else {
        ui.out.body = Some((a, st.net.devices.len() as f32 * 48.0));
    }
}

fn power(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    head(ui, &mut a, "Power", None);
    if let Some(b) = &st.battery {
        let mut r = a.cut_top(64.0);
        a.cut_top(12.0);
        ui.card(r);
        r = r.inset(16.0, 0.0);
        let ring = r.cut_left(44.0);
        let col = if b.percent <= 15 && !b.plugged { c.bad } else { c.good };
        ui.p.ring(ring.cx(), ring.cy(), 18.0, 4.5, b.percent as f32 / 100.0, col, c.track);
        r.cut_left(12.0);
        ui.text(&format!("{}%", b.percent), rect(r.x, r.cy() - 21.0, r.w, 22.0), 17.0, 600, c.text);
        let sub = if b.charging {
            "Charging".to_string()
        } else if b.plugged {
            "Plugged in".to_string()
        } else {
            b.minutes.map_or("On battery".to_string(), |m| format!("{} left", bardeck_core::date::span(m as i64 * 60)))
        };
        if let Some(h) = st.deck.health {
            let mut q = r.cut_right(104.0);
            ui.right(&percent(h), rect(q.x, q.cy() - 21.0, q.w, 22.0), 15.0, 600, if h < 0.6 { c.warn } else { c.text });
            q.y += 2.0;
            ui.right("battery health", rect(q.x, q.cy(), q.w, 18.0), 11.5, 400, c.dim);
        }
        ui.text(&sub, rect(r.x, r.cy() + 2.0, r.w, 18.0), 12.5, 400, c.dim);
    }
    if st.battery.is_some() {
        // Windows does not tell how much power a program takes. The work it does is what comes closest.
        ui.text("Works the hardest right now", a.cut_top(28.0).inset(4.0, 0.0), 12.5, 600, c.dim);
        let mut rows = a.cut_top(3.0 * 34.0);
        for p in st.top.iter().take(3) {
            let mut r = rows.cut_top(34.0).inset(4.0, 0.0);
            ui.picture(&IconRef::App(p.exe.clone()), r.cut_left(24.0).center(22.0, 22.0));
            r.cut_left(10.0);
            ui.right(&super::widgets::share(p.cpu), r.cut_right(64.0), 12.5, 600, c.text);
            ui.text(&st.app_name(&p.exe), r, 13.0, 400, c.text);
        }
        a.cut_top(10.0);
    }
    if let Some(m) = st.mode {
        ui.text("Mode", a.cut_top(28.0).inset(4.0, 0.0), 12.5, 600, c.dim);
        let items: Vec<_> = [Mode::Efficiency, Mode::Balanced, Mode::Performance].into_iter().map(|x| (mode_name(x).to_string(), x == m, Act::Mode(x))).collect();
        ui.segments(a.cut_top(40.0), &items);
        a.cut_top(12.0);
    }
    ui.text("Plan", a.cut_top(28.0).inset(4.0, 0.0), 12.5, 600, c.dim);
    for p in &st.plans {
        let r = a.cut_top(42.0).inset(0.0, 2.0);
        choice(ui, r, &p.name, p.active, Act::Plan(p.id));
    }
    a.cut_top(8.0);
    ui.button(a.cut_top(36.0), None, "Power settings", Kind::Normal, Act::Url("ms-settings:powersleep".into()));
}

fn choice(ui: &mut Ui, r: Rect, label: &str, on: bool, act: Act) {
    let c = ui.c;
    ui.p.fill(r, 8.0, if on { c.accent.alpha(0.22) } else { c.card });
    let mut a = r.inset(14.0, 0.0);
    if on {
        ui.p.icon(g::CHECK, a.cut_right(20.0), 13.0, c.accent);
    }
    ui.text(label, a, 13.0, if on { 600 } else { 400 }, c.text);
    ui.spot(r, label, 8.0, act).role = Role::Radio(on);
}

pub fn body(ui: &mut Ui, q: Quick) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    match q {
        Quick::Notes => super::home::notes(ui, a),
        Quick::Wifi => {
            for w in &st.net.networks {
                let r = a.cut_top(48.0).inset(0.0, 2.0);
                let ask = w.secure && !w.known;
                ui.spot(r, &w.ssid, 8.0, if w.connected { Act::Disconnect } else { Act::Connect(w.ssid.clone(), ask) }).role = Role::Radio(w.connected);
                let mut r = r.inset(12.0, 0.0);
                ui.p.icon(g::WIFI[(w.signal as usize / 25).clamp(1, 4)], r.cut_left(20.0), 16.0, if w.connected { c.accent } else { c.text });
                r.cut_left(12.0);
                if w.secure {
                    ui.p.icon(g::LOCK, r.cut_right(18.0), 11.0, c.faint);
                }
                if w.connected {
                    ui.text(&w.ssid, rect(r.x, r.y + 4.0, r.w, 20.0), 13.0, 600, c.text);
                    ui.text("Connected", rect(r.x, r.y + 22.0, r.w, 16.0), 11.5, 400, c.dim);
                } else if st.net.failed.as_deref() == Some(&w.ssid) {
                    ui.text(&w.ssid, rect(r.x, r.y + 4.0, r.w, 20.0), 13.0, 400, c.text);
                    ui.text("Could not connect", rect(r.x, r.y + 22.0, r.w, 16.0), 11.5, 400, c.warn);
                } else {
                    ui.text(&w.ssid, r, 13.0, 400, c.text);
                }
                if st.wifi_ask.as_deref() == Some(&w.ssid) {
                    let mut f = a.cut_top(46.0).inset(0.0, 4.0);
                    ui.button(f.cut_right(90.0), None, "Connect", Kind::Primary, Act::Submit(Field::WifiPassword));
                    f.cut_right(8.0);
                    ui.field(f, Field::WifiPassword, "Password", Some(g::KEY), 13.0);
                }
            }
        }
        Quick::Cast => {
            for d in &st.cast.displays {
                let r = a.cut_top(48.0).inset(0.0, 2.0);
                let act = Act::Cast((!d.connected).then(|| d.name.clone()));
                ui.spot(r, &d.name, 8.0, act).role = Role::Radio(d.connected);
                let mut r = r.inset(12.0, 0.0);
                ui.p.icon(g::SCREEN, r.cut_left(20.0), 16.0, if d.connected { c.accent } else { c.text });
                r.cut_left(12.0);
                if d.connected {
                    ui.text(&d.name, rect(r.x, r.y + 4.0, r.w, 20.0), 13.0, 600, c.text);
                    ui.text("Connected", rect(r.x, r.y + 22.0, r.w, 16.0), 11.5, 400, c.dim);
                } else {
                    ui.text(&d.name, r, 13.0, 400, c.text);
                }
            }
        }
        Quick::Bluetooth => {
            for d in &st.net.devices {
                let mut r = a.cut_top(48.0).inset(12.0, 2.0);
                ui.p.icon(g::BLUETOOTH, r.cut_left(20.0), 15.0, if d.connected { c.accent } else { c.dim });
                r.cut_left(12.0);
                if let Some(b) = d.battery {
                    ui.right(&format!("{b}%"), r.cut_right(44.0), 12.5, 600, c.dim);
                }
                ui.text(&d.name, rect(r.x, r.y + 4.0, r.w, 20.0), 13.0, 600, c.text);
                ui.text(if d.connected { "Connected" } else { "Paired" }, rect(r.x, r.y + 22.0, r.w, 16.0), 11.5, 400, c.dim);
            }
        }
        Quick::Sound => {
            ui.text("Play through", a.cut_top(28.0).inset(4.0, 0.0), 12.5, 600, c.dim);
            for d in &st.sound.devices {
                let r = a.cut_top(44.0).inset(0.0, 2.0);
                choice(ui, r, &d.name, d.id == st.sound.device, Act::Output(d.id.clone()));
            }
            a.cut_top(12.0);
            ui.text("Apps", a.cut_top(28.0).inset(4.0, 0.0), 12.5, 600, c.dim);
            a.cut_top(4.0);
            if st.sound.sessions.is_empty() {
                ui.text("Nothing is playing", a.cut_top(40.0).inset(4.0, 0.0), 13.0, 400, c.faint);
            }
            for s in &st.sound.sessions {
                let mut r = a.cut_top(56.0).inset(4.0, 2.0);
                let name = if s.exe.is_empty() { "System sounds".to_string() } else { st.app_name(&s.exe) };
                let i = r.cut_left(32.0).center(30.0, 30.0);
                if s.exe.is_empty() {
                    ui.p.icon(g::SPEAKER, i, 18.0, c.dim);
                } else {
                    ui.picture(&IconRef::App(s.exe.clone()), i);
                }
                ui.spot(i, &format!("{} {name}", if s.muted { "Unmute" } else { "Mute" }), 8.0, Act::MuteApp(s.exe.clone(), !s.muted)).role = Role::Toggle(s.muted);
                r.cut_left(12.0);
                let mut top = r.cut_top(24.0);
                ui.right(&if s.muted { "Muted".to_string() } else { percent(s.volume) }, top.cut_right(64.0), 11.5, 400, c.dim);
                ui.text(&name, top, 12.5, 600, c.text);
                let line = r.cut_top(18.0);
                let v = if s.muted { 0.0 } else { s.volume };
                let b = rect(line.x, line.cy() - 3.0, line.w, 6.0);
                ui.p.fill(b, 3.0, c.track);
                ui.p.fill(rect(b.x, b.y, (b.w * v).max(6.0), 6.0), 3.0, c.accent);
                ui.p.circle(b.x + 6.0 + (b.w - 12.0) * v, b.cy(), 7.0, c.accent.mix(c.text, 0.35));
                let s = ui.spot(line, &name, 0.0, Act::Slide(Slide::App(s.exe.clone())));
                s.role = Role::Slider;
                s.glow = None;
                s.value = v;
            }
            if !st.sound.mics.is_empty() {
                a.cut_top(12.0);
                ui.text("Microphone", a.cut_top(28.0).inset(4.0, 0.0), 12.5, 600, c.dim);
                for d in &st.sound.mics {
                    let r = a.cut_top(44.0).inset(0.0, 2.0);
                    choice(ui, r, &d.name, d.id == st.sound.mic, Act::Output(d.id.clone()));
                }
                let mut r = a.cut_top(44.0).inset(14.0, 0.0);
                let muted = st.sound.mic_muted;
                lone(ui, r.cut_right(46.0), muted, "Mute the microphone", Act::MuteMic(!muted));
                ui.text("Mute the microphone", r, 13.0, 400, c.text);
            }
        }
        _ => {}
    }
}
