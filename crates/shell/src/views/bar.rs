//! The bar: the islands and the pill at rest.
use crate::state::*;
use crate::ui::*;
use bardeck_compose::painter::Shared;
use bardeck_compose::Align;
use bardeck_core::agents::Phase;
use bardeck_core::color::{Color, Palette};
use bardeck_core::config::{Ai, Count, DeckApp, Detail, Edge, Island};
use bardeck_core::date::{countdown, minutes, span, Date};
use bardeck_core::feeds::Sky;
use bardeck_core::usage::{Plan, Window};
use bardeck_core::words::{plural, weekday_short};
use bardeck_core::{rect, Rect};

pub const H: f32 = 40.0;
/// As tall as the others, except while it shows a notification.
pub const PILL_H: f32 = H;
/// How wide the pill is, whatever it shows, so that the bar stands still. Only notifications and calls may need more.
const PILL_W: f32 = 240.0;
pub const SLOT: f32 = 42.0;
const ICON: f32 = 26.0;
const MARK: f32 = 19.0;
/// The sprite of the mark, among those of the apps.
const START: &str = "start:";
/// The picture of a screenshot in the pill.
const SHOT_H: f32 = 28.0;
const SHOT_GAP: f32 = 6.0;
pub const SHOT_ROUND: f32 = 6.0;
pub const CODE_SIZE: (f32, f32) = (400.0, 196.0);

/// The size whose line the others stand on, and how far that is below the middle of a letter's height, as the font has it.
const LINE: f32 = 13.0;
const MIDDLE: f32 = 0.414;

/// Lays things out from left to right. Without a painter it only measures.
struct Flow<'u, 'a, 'p> {
    ui: Option<&'u mut Ui<'a, 'p>>,
    sh: &'u Shared,
    c: Palette,
    x: f32,
    h: f32,
}
impl<'a, 'p> Flow<'_, 'a, 'p> {
    fn add(&mut self, w: f32, f: impl FnOnce(&mut Ui<'a, 'p>, Rect)) {
        let r = rect(self.x, 0.0, w, self.h);
        if let Some(ui) = &mut self.ui {
            f(ui, r);
        }
        self.x += w;
    }
    fn gap(&mut self, w: f32) {
        self.x += w;
    }
    fn text(&mut self, s: &str, size: f32, weight: u16, col: Color) {
        self.sized(s, s, size, weight, col);
    }
    /// Text in the space `like` would take, so that the island does not twitch with every digit.
    fn sized(&mut self, s: &str, like: &str, size: f32, weight: u16, col: Color) {
        let w = self.sh.measure(s, size, weight, None).0.max(self.sh.measure(like, size, weight, None).0).ceil() + 1.0;
        // Words of nearly the same size stand on one line, not each in its own middle: that would be a pixel off.
        let up = if size < 14.0 { (size - LINE) * MIDDLE } else { 0.0 };
        self.add(w, |ui, r| ui.text(s, r.offset(0.0, -up), size, weight, col));
    }
    fn icon(&mut self, glyph: char, size: f32, col: Color) {
        self.icon_off(glyph, size, 0.0, col);
    }
    /// The same, moved to the right by that much, without taking more room.
    fn icon_off(&mut self, glyph: char, size: f32, by: f32, col: Color) {
        self.add(size + 2.0, |ui, r| ui.p.icon(glyph, r.offset(by, 0.0), size, col));
    }
}

pub fn size(st: &State, sh: &Shared, ctx: Ctx, i: Island) -> (f32, f32) {
    let h = match i {
        Island::Pill => pill_height(st),
        Island::Phone if matches!(st.phone(), OnPhone::Call | OnPhone::Note) => TALL,
        _ => H,
    };
    let mut f = Flow { ui: None, sh, c: st.pal, x: 0.0, h };
    island(&mut f, st, ctx, i);
    (f.x.ceil(), h)
}
/// How wide an island is while nothing special is going on: that is what the others are arranged around.
pub fn rest(st: &State, sh: &Shared, ctx: Ctx, i: Island) -> f32 {
    if i != Island::Phone {
        return size(st, sh, ctx, i).0;
    }
    let mut f = Flow { ui: None, sh, c: st.pal, x: 0.0, h: H };
    battery(&mut f, st);
    f.x.ceil()
}
/// With two lines of text.
const TALL: f32 = 62.0;
fn pill_height(st: &State) -> f32 {
    match st.pill() {
        Pill::Toast | Pill::Call | Pill::Reminder(_) => TALL,
        _ => PILL_H,
    }
}
pub fn draw(ui: &mut Ui, i: Island) {
    let (st, ctx, c, h) = (ui.st, ui.ctx, ui.c, ui.p.area().h);
    let sh = ui.p.shared();
    if let Some(whole) = whole(st, i) {
        let a = ui.p.area();
        let s = ui.spot(a, &whole.0, super::radius(&What::Island(i), a.h), whole.1);
        s.alt = super::menu::about(st, &What::Island(i)).map_or(Act::None, |m| Act::Open(What::Menu(m)));
        s.detail = detail(st, i);
        s.take = st.shot.map(|s| s.id).filter(|_| i == Island::Pill && st.pill() == Pill::Shot);
        // Without words on it, it says them when pointed at.
        s.tip = match i {
            Island::Ai if st.cfg.ai.detail == Detail::Rings => Some(s.detail.clone()),
            Island::ShowDesktop => Some(s.label.clone()),
            Island::Desktops => Some(s.detail.clone()),
            _ => None,
        };
    }
    island(&mut Flow { ui: Some(ui), sh, c, x: 0.0, h }, st, ctx, i);
}

/// What an island says, in words.
fn detail(st: &State, i: Island) -> String {
    let s = &st.stats;
    match i {
        Island::Memory if s.mem_total > 0 => format!("{}, {}", percent(s.mem_used as f32 / s.mem_total as f32), bytes(s.mem_used)),
        Island::Cpu => percent(s.cpu),
        Island::Gpu => s.gpus.iter().map(|g| format!("{} {}", g.name, percent(g.load))).collect::<Vec<_>>().join(", "),
        Island::Disk => s.disks.first().map_or(String::new(), |d| format!("{}: {} free", d.letter, bytes(d.free))),
        Island::Phone => st.deck.phones.first().map_or("Not connected".into(), |p| format!("{}: {}", p.name, super::deck::how(st, p))),
        Island::Network => format!("Download {}, Upload {}", speed(s.down), speed(s.up)),
        Island::Ai => {
            let shown = |w: &Window| percent(st.cfg.ai.shown(w.used / 100.0));
            let words = |(p, l): (&Plan, Vec<Window>)| match &l[..] {
                [w] => format!("{} {}", p.name, shown(w)),
                _ => format!("{} {}", p.name, l.iter().map(|w| format!("{} {}", super::widgets::window_name(w).to_lowercase(), shown(w))).collect::<Vec<_>>().join(" and ")),
            };
            let all: Vec<_> = on_bar(st).map(words).collect();
            let what = if st.cfg.ai.count == Count::Left && !all.is_empty() { "Left: ".to_string() } else { String::new() };
            what + &all.join(", ")
        }
        Island::ScreenTime => span(st.screen.total(Date::of(st.now))),
        Island::Desktops => st.desktops.all.get(st.desktops.at).map_or(String::new(), |d| d.name.clone()),
        _ => String::new(),
    }
}

/// Islands that are one big button: what they are called and what they open.
fn whole(st: &State, i: Island) -> Option<(String, Act)> {
    let w = |s: &'static str| Some((s.to_string(), Act::Toggle(What::Widget(i))));
    match i {
        Island::Pill => Some(match st.pill() {
            Pill::Toast => {
                let t = st.toast.as_ref()?;
                (
                    format!("{}: {}. {}", t.note.app, t.note.title, t.note.body),
                    match &t.to {
                        To::Sender => Act::NoteOpen(t.note.id),
                        To::Thread(id) => Act::Agent(id.clone()),
                        To::Update => Act::Open(What::Update),
                        To::Event(_) => Act::Toggle(What::Clock),
                        // One click on what has just come up is no place to run a program.
                        To::File(p) if bardeck_core::downloads::starts_something(p) => Act::Reveal(p.clone()),
                        To::File(p) => Act::Url(p.clone()),
                    },
                )
            }
            Pill::Agents => match st.busy_agents()[..] {
                [a] => (format!("{}: {}", a.title, doing(a.phase)), Act::Agent(a.id.clone())),
                _ => ("T3 Code".into(), st.t3().map_or(Act::Toggle(What::Home), |a| Act::App(a.id.clone()))),
            },
            Pill::Shot => (super::clips::called(st).into(), Act::Open(What::Shot)),
            Pill::Recording => ("Stop recording".into(), Act::Record(false)),
            Pill::Call => (format!("{} is calling", caller(st)), Act::Deck(DeckApp::Sync, vec![])),
            Pill::OnCall => (format!("On the phone with {}", caller(st)), Act::Deck(DeckApp::Sync, vec![])),
            Pill::Code => (format!("Copy: {}", st.code.as_ref()?.digits), Act::CopyCode),
            Pill::Media => (st.track.as_ref().map(|t| format!("{} – {}", t.title, t.artist))?, Act::Toggle(What::Home)),
            Pill::Reminder(n) => (format!("It is time: {}", st.own.get(n)?.title), Act::Toggle(What::Clock)),
            Pill::Next(..) => ("Calendar".into(), Act::Toggle(What::Clock)),
            _ => ("Home".to_string(), Act::Toggle(What::Home)),
        }),
        Island::Memory => w("Memory"),
        Island::Cpu => w("Processor"),
        Island::Gpu => w("Graphics card"),
        Island::Disk => w("Disks"),
        Island::Network => w("Network"),
        Island::Ai => w("AI limits"),
        Island::Github => w("GitHub"),
        Island::ScreenTime => w("Screen time"),
        Island::Wallpaper => w("Wallpaper"),
        Island::Phone => match st.phone() {
            OnPhone::Call => Some((format!("{} is calling", caller(st)), Act::Toggle(What::Widget(i)))),
            OnPhone::Talk => Some((format!("On the phone with {}", caller(st)), Act::Toggle(What::Widget(i)))),
            OnPhone::Note => st.phone_toast.as_ref().map(|t| (format!("{}. {}", t.note.title, t.note.body), Act::Toggle(What::Widget(i)))),
            OnPhone::Rest => w("Phone"),
        },
        Island::Desktops => w("Desktops"),
        Island::ShowDesktop => Some((super::settings::island_name(i).into(), Act::ShowDesktop)),
        Island::Status | Island::Apps => None,
    }
}

/// The AI accounts on the bar, each with the limits that stand for it: at least one.
fn on_bar(st: &State) -> impl Iterator<Item = (&Plan, Vec<Window>)> {
    let seats = bardeck_core::usage::seats(&st.cfg.ai, &st.accounts);
    st.accounts.iter().zip(seats).filter(|x| x.1 == bardeck_core::config::Seat::Bar).map(|(p, _)| (p, p.main(st.cfg.ai.number, utc(st)))).filter(|x| !x.1.is_empty())
}

pub fn percent(v: f32) -> String {
    format!("{}%", (v.clamp(0.0, 1.0) * 100.0).round() as u32)
}
pub fn load_color(c: &Palette, v: f32) -> Color {
    if v > 0.92 {
        c.bad
    } else if v > 0.8 {
        c.warn
    } else {
        c.accent
    }
}
/// The empty part next to it. That is all there is to see of a limit with nothing left, so it has to say so.
pub fn load_track(c: &Palette, v: f32) -> Color {
    if v > 0.8 {
        load_color(c, v).alpha(0.3)
    } else {
        c.track
    }
}
/// How far a limit is used, in words.
pub fn limit(ai: &Ai, used: f32) -> String {
    let p = percent(ai.shown(used / 100.0));
    match ai.count {
        Count::Left => "{} left".replace("{}", &p),
        Count::Used => p,
    }
}
pub fn speed(v: f64) -> String {
    format!("{}/s", bytes(v as u64))
}

/// As wide as a speed gets: three digits, a point and the wider unit. The island keeps this room, whatever goes on.
const FASTEST: &str = "88.8 MB/s";

fn gauge(f: &mut Flow, v: f32, glyph: char) {
    let c = f.c;
    f.add(24.0, |ui, r| {
        ui.p.ring(r.cx(), r.cy(), 11.0, 2.4, v, load_color(&c, v), c.track);
        ui.p.icon(glyph, r, 10.0, c.dim);
    });
}

fn sky_glyph(s: Sky, day: bool) -> &'static str {
    match s {
        Sky::Clear if day => "☀️",
        Sky::Clear => "🌙",
        Sky::Partly if day => "⛅",
        Sky::Partly | Sky::Cloudy | Sky::Fog => "☁️",
        Sky::Rain => "🌧️",
        Sky::Snow => "🌨️",
        Sky::Storm => "⛈️",
    }
}
/// The weather as a picture. The one Windows has for fog is a grey square, so ours is a cloud over mist.
pub fn sky(ui: &mut Ui, s: Sky, day: bool, r: Rect, size: f32, align: Align) {
    let style = |size| Ui::style(size, 400, ui.c.text, align);
    if s != Sky::Fog {
        return ui.p.text(sky_glyph(s, day), r, style(size));
    }
    let wide = ui.p.measure(sky_glyph(s, day), size, 400);
    let x = if align == Align::Center { r.cx() } else { r.x + wide / 2.0 };
    let small = size * 0.86;
    ui.p.text(sky_glyph(s, day), rect(x - wide, r.y - size * 0.2, wide * 2.0, r.h), Ui::style(small, 400, ui.c.text, Align::Center));
    let h = (size * 0.09).max(1.2);
    for (i, w) in [0.86, 0.56].into_iter().enumerate() {
        let w = wide * w;
        ui.p.fill(rect(x - w / 2.0, r.cy() + size * (0.36 + 0.2 * i as f32), w, h), h / 2.0, ui.c.dim);
    }
}
pub fn degrees(st: &State, t: f32) -> String {
    let t = if st.cfg.weather.units == bardeck_core::config::Units::Fahrenheit { t * 1.8 + 32.0 } else { t };
    format!("{}°", t.round() as i32)
}
pub fn net_glyph(st: &State) -> char {
    let n = &st.net;
    if n.name.is_empty() {
        g::OFFLINE
    } else if n.wireless {
        g::WIFI[n.bars.min(4) as usize]
    } else {
        g::ETHERNET
    }
}
pub fn volume_glyph(st: &State) -> char {
    let s = &st.sound;
    match (s.volume * 100.0) as u32 {
        _ if s.muted => g::MUTE,
        0 => g::VOLUME[0],
        1..=33 => g::VOLUME[1],
        34..=66 => g::VOLUME[2],
        _ => g::VOLUME[3],
    }
}
/// How far the loudspeaker has to go to the right to stand in the middle of its neighbours. It loses its waves on the
/// right as it gets quieter, and a battery or the bell begins a little inside its square. Shares of a square, as the font has them.
fn volume_shift(volume: char, size: f32, battery: Option<(&bardeck_platform::power::Battery, f32)>) -> f32 {
    let empty = match volume {
        g::MUTE => 0.0625,
        v => (3 - g::VOLUME.iter().position(|x| *x == v).unwrap_or(3)) as f32 * 0.1875,
    };
    let before = battery.map_or(0.06 * size, |(b, size)| if b.plugged { 0.038 } else { 0.125 } * size);
    (empty * size + before) / 2.0
}
pub fn battery_glyph(b: &bardeck_platform::power::Battery) -> char {
    let i = (b.percent as usize + 5) / 10;
    if b.plugged {
        g::CHARGING[i.min(10)]
    } else {
        g::BATTERY[i.min(10)]
    }
}

fn island(f: &mut Flow, st: &State, ctx: Ctx, i: Island) {
    let c = f.c;
    let day = Date::of(st.now);
    match i {
        Island::Pill => return pill(f, st, ctx),
        Island::Apps => return apps(f, st, ctx),
        Island::Phone => return phone(f, st, ctx),
        Island::Desktops => {
            let all = &st.desktops.all;
            f.gap(16.0);
            for (n, _) in all.iter().enumerate() {
                let on = n == st.desktops.at;
                f.add(if on { 18.0 } else { 8.0 }, |ui, r| ui.p.fill(r.center(r.w, 8.0), 4.0, if on { c.accent } else { c.faint }));
                f.gap(if n + 1 < all.len() { 6.0 } else { 0.0 });
            }
            f.gap(16.0);
            return;
        }
        Island::ShowDesktop => return f.add(H, |ui, r| ui.p.icon(g::SCREEN, r, 18.0, c.text)),
        Island::Status => {
            f.gap(6.0);
            // Between two neighbours, whether they are one button or two.
            const APART: f32 = 18.0;
            let chunk = |f: &mut Flow, label: &str, detail: String, act: Act, part: Part, draw: &mut dyn FnMut(&mut Flow)| {
                let from = f.x;
                // The clickable area goes under what is drawn, so reserve it first.
                f.gap(APART / 2.0);
                draw(f);
                f.gap(APART / 2.0);
                let r = rect(from, 4.0, f.x - from, f.h - 8.0);
                if let Some(ui) = &mut f.ui {
                    let s = ui.spot(r, label, 10.0, act);
                    s.alt = Act::Open(What::Menu(Menu::Part(part)));
                    s.detail = detail;
                }
            };
            if let Some(w) = &st.weather {
                chunk(f, "Weather", degrees(st, w.temp), Act::Toggle(What::Weather), Part::Weather, &mut |f| {
                    let wide = f.sh.measure(sky_glyph(w.sky, w.day), 14.0, 400, None).0.ceil() + 1.0;
                    f.add(wide, |ui, r| sky(ui, w.sky, w.day, r, 14.0, Align::Left));
                    f.gap(5.0);
                    f.text(&degrees(st, w.temp), 13.0, 600, c.text);
                });
            }
            if st.cfg.bar.tray && st.background().next().is_some() {
                let n = st.background().count().to_string();
                chunk(f, "In the background", n, Act::Toggle(What::Quick(Quick::Tray)), Part::Tray, &mut |f| {
                    f.icon(if st.cfg.bar.edge == Edge::Top { g::DOWN } else { g::UP }, 12.0, c.text);
                });
            }
            if let Some(l) = st.layouts.iter().find(|l| l.id == st.layout).filter(|_| st.layouts.len() > 1) {
                let next = bardeck_platform::language::next(&st.layouts, l.id).unwrap_or(l.id);
                chunk(f, "Keyboard language", l.name.clone(), Act::Language(next), Part::Language, &mut |f| {
                    f.sized(&l.short, "EN", 12.5, 600, c.text);
                });
            }
            let now = format!("{}, {}", if st.net.name.is_empty() { "Not connected" } else { &st.net.name }, percent(st.sound.volume));
            chunk(f, "Quick settings", now, Act::Toggle(What::Quick(Quick::Main)), Part::Quick, &mut |f| {
                if !st.in_use.microphone.is_empty() {
                    f.icon(g::MIC, 13.0, c.warn);
                    f.gap(APART);
                }
                if !st.in_use.camera.is_empty() {
                    f.icon(g::CAMERA, 13.0, c.good);
                    f.gap(APART);
                }
                f.icon(net_glyph(st), 15.0, if st.net.online { c.text } else { c.dim });
                f.gap(APART);
                let volume = volume_glyph(st);
                let shift = volume_shift(volume, 15.0, st.battery.as_ref().map(|b| (b, 17.0)));
                // The wheel works here, so it reaches into the air on both sides.
                let around = rect(f.x - 4.0, 0.0, 15.0 + 2.0 + 8.0, f.h);
                if let Some(ui) = &mut f.ui {
                    ui.zone(around, Part::Sound);
                }
                f.icon_off(volume, 15.0, shift, if st.sound.muted { c.dim } else { c.text });
                if let Some(b) = &st.battery {
                    f.gap(APART);
                    f.icon(battery_glyph(b), 17.0, if b.percent <= 10 && !b.plugged { c.bad } else { c.text });
                    f.gap(3.0);
                    f.sized(&format!("{}%", b.percent), "88%", 12.5, 400, c.dim);
                }
            });
            if st.cfg.home.notifications {
                let n = st.unread();
                chunk(f, "Notifications", n.to_string(), Act::Toggle(What::Quick(Quick::Notes)), Part::Notes, &mut |f| {
                    f.icon(g::BELL, 15.0, if st.cfg.alerts.do_not_disturb { c.dim } else { c.text });
                    if n > 0 {
                        f.gap(4.0);
                        f.text(&if n > 99 { "99+".to_string() } else { n.to_string() }, 12.5, 600, c.accent);
                    }
                });
            }
            let now = bardeck_core::words::long_date(day) + ", " + &st.clock(minutes(st.now));
            chunk(f, "Calendar", now, Act::Toggle(What::Clock), Part::Clock, &mut |f| {
                f.text(&format!("{} {}", weekday_short(day.weekday()), day.d), 13.0, 400, c.dim);
                f.gap(7.0);
                let time = |secs| if st.cfg.general.seconds { bardeck_core::date::clock_with(secs, st.h24()) } else { st.clock(minutes(secs)) };
                // As many digits as there are: room for one more would leave a hole beside a short time.
                f.text(&time(st.now), 13.5, 600, c.text);
            });
            f.gap(6.0);
            return;
        }
        _ => {}
    }
    f.gap(10.0);
    match i {
        Island::Memory => {
            let s = &st.stats;
            let v = if s.mem_total > 0 { s.mem_used as f32 / s.mem_total as f32 } else { 0.0 };
            gauge(f, v, g::MEMORY);
            f.gap(8.0);
            f.sized(&percent(v), "88%", 13.0, 600, c.text);
            f.gap(6.0);
            f.sized(&bytes(s.mem_used), &bytes(s.mem_total), 12.5, 400, c.dim);
        }
        Island::Cpu | Island::Gpu => {
            let (v, past) = if i == Island::Cpu {
                f.icon(g::CPU, 15.0, c.dim);
                (st.stats.cpu, &st.cpu)
            } else {
                // There is no sign that everybody knows, so it says what it is.
                f.text("GPU", 11.5, 600, c.dim);
                (st.stats.gpu(), &st.gpu)
            };
            f.gap(7.0);
            f.sized(&percent(v), "88%", 13.0, 600, c.text);
            f.gap(8.0);
            f.add(52.0, |ui, r| {
                let mut h: Vec<f32> = past.iter().copied().collect();
                while h.len() < 30 {
                    h.insert(0, 0.0);
                }
                ui.p.chart(rect(r.x, 11.0, r.w, r.h - 22.0), &h[h.len() - 30..], 1.6, load_color(&c, v), true);
            });
        }
        Island::Disk => {
            let d = st.stats.disks.first().cloned().unwrap_or_default();
            let v = if d.total > 0 { 1.0 - d.free as f32 / d.total as f32 } else { 0.0 };
            gauge(f, v, g::DISK);
            f.gap(8.0);
            f.text(&bytes(d.free), 13.0, 600, c.text);
            f.gap(5.0);
            f.text("free", 12.5, 400, c.dim);
        }
        Island::Network => {
            let wide = |s: &str| f.sh.measure(s, 12.5, 400, None).0.ceil();
            let room = wide(FASTEST);
            for (glyph, v) in [('↓', speed(st.stats.down)), ('↑', speed(st.stats.up))] {
                // Each in the middle of its half, so that neither moves the other.
                let spare = (room - wide(&v)).max(0.0) / 2.0;
                f.gap(if glyph == '↑' { 10.0 } else { 0.0 } + spare);
                f.text(&glyph.to_string(), 13.0, 600, c.accent);
                f.gap(4.0);
                f.text(&v, 12.5, 400, c.text);
                f.gap(spare);
            }
        }
        Island::Ai => {
            let cfg = &st.cfg.ai;
            let all: Vec<_> = on_bar(st).collect();
            if all.is_empty() {
                f.icon(g::BOLT, 14.0, c.dim);
                f.gap(7.0);
                f.text("AI limits", 12.5, 400, c.dim);
            } else if cfg.detail == Detail::Rings {
                // One small thing, quiet until a limit is nearly used up. The rest is a click away.
                let edge = (f.h - 24.0) / 2.0;
                f.x = edge;
                let rings = all.into_iter().take(3).map(|x| x.1);
                // Accounts share one place while each has one ring. With two, the session is around the week.
                let places: Vec<_> = if rings.clone().any(|l| l.len() > 1) { rings.collect() } else { vec![rings.flatten().collect()] };
                for (n, l) in places.iter().enumerate() {
                    f.gap(if n > 0 { 6.0 } else { 0.0 });
                    f.add(24.0, |ui, r| {
                        for (i, w) in l.iter().enumerate() {
                            let v = w.used / 100.0;
                            ui.p.ring(r.cx(), r.cy(), 10.6 - 3.7 * i as f32, 2.3, cfg.shown(v), if v > 0.8 { load_color(&c, v) } else { c.dim }, load_track(&c, v));
                        }
                    });
                }
                f.gap(edge);
                return;
            } else {
                for (n, (p, l)) in all.iter().enumerate() {
                    for (i, w) in l.iter().enumerate() {
                        let v = w.used / 100.0;
                        let shown = cfg.shown(v);
                        f.gap(if n + i > 0 { 12.0 } else { 0.0 });
                        f.add(20.0, |ui, r| ui.p.ring(r.cx(), r.cy(), 8.5, 3.0, shown, load_color(&c, v), load_track(&c, v)));
                        f.gap(7.0);
                        if cfg.detail == Detail::Names && i == 0 {
                            f.text(&p.name, 12.5, 400, c.dim);
                            f.gap(5.0);
                        }
                        if l.len() > 1 {
                            f.text(&super::widgets::window_name(w), 12.5, 400, c.dim);
                            f.gap(5.0);
                        }
                        f.sized(&percent(shown), "88%", 13.0, 600, c.text);
                    }
                }
            }
        }
        Island::Github => {
            let today = st.github.iter().find(|d| d.0 == day).map_or(0, |d| d.2);
            f.icon(g::CODE, 14.0, c.dim);
            f.gap(8.0);
            f.text(&today.to_string(), 13.0, 600, c.text);
            f.gap(5.0);
            f.text("today", 12.5, 400, c.dim);
            f.gap(9.0);
            for i in (0..7).rev() {
                let level = st.github.iter().find(|d| d.0 == day.add(-i)).map_or(0, |d| d.1);
                f.add(10.0, |ui, r| ui.p.fill(r.center(10.0, 10.0), 3.0, level_color(&c, level)));
                f.gap(if i > 0 { 3.0 } else { 0.0 });
            }
        }
        Island::ScreenTime => {
            for (id, _) in st.screen.top(day, 3) {
                f.add(20.0, |ui, r| ui.picture(&IconRef::App(id), r.center(20.0, 20.0)));
                f.gap(3.0);
            }
            f.gap(5.0);
            f.text(&span(st.screen.total(day)), 13.0, 600, c.text);
        }
        Island::Wallpaper => {
            f.x = 5.0;
            f.add(74.0, |ui, r| {
                let r = r.inset(0.0, 5.0);
                match &st.wallpaper {
                    Some(b) => ui.p.image(b, r, 6.0, 1.0),
                    None => ui.p.fill(r, 6.0, c.track),
                }
            });
            f.gap(5.0);
            return;
        }
        _ => {}
    }
    f.gap(14.0);
}

/// Seconds since 1970 in UTC; the state keeps local time.
pub fn utc(_: &State) -> i64 {
    bardeck_platform::util::now()
}
pub fn level_color(c: &Palette, level: u8) -> Color {
    match level {
        0 => c.track,
        n => c.accent.alpha([0.35, 0.55, 0.78, 1.0][(n as usize - 1).min(3)]),
    }
}

/// Where the parts of an app on the bar are in its slot: what lights up, with the icon in its very middle, and the dot.
pub fn app_spot(slot: Rect) -> Rect {
    slot.center(38.0, 38.0)
}
pub fn app_icon(slot: Rect) -> Rect {
    slot.center(ICON, ICON)
}
/// The mark fills its place, unlike most icons.
fn slot_mark(slot: Rect) -> Rect {
    slot.center(MARK, MARK)
}
pub fn app_dot(slot: Rect, w: f32) -> Rect {
    rect(slot.cx() - w / 2.0, slot.bottom() - 6.0, w, 3.2)
}
fn apps(f: &mut Flow, st: &State, ctx: Ctx) {
    let c = f.c;
    f.gap(5.0);
    f.add(SLOT, |ui, r| {
        ui.out.sprites.push(Sprite { key: START.into(), r: slot_mark(r), draw: Drawn::Mark, magnify: true });
        let s = ui.spot(app_spot(r), "Start", 8.0, Act::Toggle(What::Start));
        s.alt = Act::Open(What::Menu(Menu::Start));
        s.pic = Some(START.into());
    });
    let n = st.tasks.len().min(ctx.apps);
    for t in &st.tasks[..n] {
        f.add(SLOT, |ui, r| {
            let name = st.app_name(&t.id);
            let on = t.windows.contains(&st.active);
            let alert = st.alert(t);
            let open = if t.windows.is_empty() { String::new() } else { format!(", {}", plural(t.windows.len() as u64, "window", "windows")) };
            let waiting = Some(st.count_of(t)).filter(|n| *n > 0).map(|n| format!(", {} waiting", plural(n as u64, "message", "messages"))).unwrap_or_default();
            let far = st.progress_of(t).and_then(|p| p.done).map(|v| format!(", {}", percent(v))).unwrap_or_default();
            let s = ui.spot(app_spot(r), &format!("{name}{open}{waiting}{far}"), 8.0, Act::App(t.id.clone()));
            s.alt = Act::Open(What::Menu(Menu::App(t.id.clone())));
            s.tip = Some(name.clone());
            s.drag = Some(t.id.clone());
            s.pic = s.drag.clone();
            let key = st.cfg.bar.icons.get(&t.id).unwrap_or(&t.id);
            let draw = match ui.st.icon(key) {
                Some(b) => Drawn::Icon(b, 1.0),
                None => Drawn::Letter(name),
            };
            ui.out.sprites.push(Sprite { key: t.id.clone(), r: app_icon(r), draw, magnify: true });
            let n = st.count_of(t);
            if let Some(b) = st.sign_of(t) {
                ui.out.sprites.push(Sprite { key: format!("sign:{}", t.id), r: rect(r.cx() + 2.0, r.cy() + 1.0, 14.0, 14.0), draw: Drawn::Icon(b.clone(), 1.0), magnify: false });
            } else if n > 0 {
                let n = if n > 99 { "99+".to_string() } else { n.to_string() };
                let w = 9.0 + n.len() as f32 * 6.0;
                ui.out.sprites.push(Sprite { key: format!("count:{}", t.id), r: rect((r.cx() + 17.0 - w).round(), r.cy() - 18.0, w, 15.0), draw: Drawn::Count(n), magnify: false });
            }
            if let Some(p) = st.progress_of(t) {
                use bardeck_platform::thumbs::How;
                let col = match p.how {
                    How::Runs => c.good,
                    How::Paused => c.warn,
                    How::Failed => c.bad,
                };
                ui.out.sprites.push(Sprite { key: format!("way:{}", t.id), r: app_dot(r, 28.0), draw: Drawn::Way(col, p.done), magnify: false });
            } else if !t.windows.is_empty() {
                let w = if on {
                    16.0
                } else if t.windows.len() > 1 {
                    9.0
                } else {
                    4.0
                };
                let col = if alert {
                    c.warn
                } else if on {
                    c.accent
                } else {
                    c.faint
                };
                ui.out.sprites.push(Sprite { key: format!("dot:{}", t.id), r: app_dot(r, w), draw: Drawn::Dot(col), magnify: false });
            }
        });
    }
    if n < st.tasks.len() {
        f.add(SLOT, |ui, r| {
            let alert = st.tasks[n..].iter().any(|t| st.alert(t));
            ui.p.icon(g::MORE, r, 16.0, if alert { c.warn } else { c.dim });
            ui.spot(app_spot(r), "More apps", 8.0, Act::Toggle(What::Widget(Island::Apps)));
        });
    }
    f.gap(5.0);
}

/// What an agent is up to.
pub fn doing(p: Phase) -> &'static str {
    match p {
        Phase::Question => "Waiting for your answer",
        Phase::Approval => "Waiting for your permission",
        Phase::Failed => "Stopped by an error",
        Phase::Done => "Finished",
        Phase::Working | Phase::Idle => "At work",
    }
}
pub fn greeting(st: &State) -> String {
    let hello = match minutes(st.now) / 60 {
        5..=11 => "Good morning",
        12..=17 => "Good afternoon",
        18..=22 => "Good evening",
        _ => "Good night",
    };
    let name = if st.cfg.general.name.is_empty() { st.user.split(' ').next().unwrap_or("") } else { &st.cfg.general.name };
    if name.is_empty() {
        hello.into()
    } else {
        format!("{hello}, {name}")
    }
}
/// The colour of the album cover, if that is wanted and there is one.
pub fn music_color(st: &State) -> Color {
    st.cover.as_ref().and_then(|c| c.2).filter(|_| st.cfg.look.album_colour).unwrap_or(st.pal.accent)
}

/// Where the picture of a screenshot sits in the pill.
pub fn shot_place(st: &State) -> Option<Rect> {
    let p = st.stash.get(st.shot?.id)?.picture?;
    let w = (SHOT_H * p.w as f32 / p.h.max(1) as f32).clamp(SHOT_H, 64.0).round();
    Some(rect(SHOT_GAP, (PILL_H - SHOT_H) / 2.0, w, SHOT_H))
}

/// The phone, and what it has to say.
fn phone(f: &mut Flow, st: &State, ctx: Ctx) {
    match st.phone() {
        OnPhone::Call => ringing(f, st, ctx),
        OnPhone::Talk => talking(f, st),
        OnPhone::Note => {
            if let Some(t) = &st.phone_toast {
                note(f, st, ctx, &t.note, &t.to, 230.0);
            }
        }
        OnPhone::Rest => battery(f, st),
    }
}
fn battery(f: &mut Flow, st: &State) {
    let c = f.c;
    f.gap(10.0);
    let p = st.deck.phones.first().filter(|p| p.connected);
    f.icon(g::PHONE, 15.0, if p.is_some() { c.text } else { c.faint });
    f.gap(6.0);
    match p.map(|p| (p.battery, p.charging)) {
        Some((Some(b), charging)) => {
            f.sized(&format!("{b}%"), "88%", 13.0, 600, if b <= 15 && !charging { c.bad } else { c.text });
            if charging {
                f.gap(3.0);
                f.icon(g::BOLT, 11.0, c.good);
            }
        }
        Some(_) => f.text("Connected", 12.5, 400, c.dim),
        None => f.text("Away", 12.5, 400, c.dim),
    }
    let missed = st.notes_of(true).filter(|n| st.missed(n)).count();
    if missed > 0 {
        f.gap(8.0);
        f.icon(g::CALL, 12.0, c.bad);
        f.gap(3.0);
        f.text(&missed.to_string(), 12.5, 600, c.bad);
    }
    let n = st.notes_of(true).count() - missed;
    if n > 0 {
        f.gap(7.0);
        f.text(&if n > 99 { "99+".to_string() } else { n.to_string() }, 12.5, 600, c.accent);
    }
    f.gap(14.0);
}

/// Who is on the phone.
pub fn caller(st: &State) -> String {
    st.call().map_or(String::new(), |c| [&c.name, &c.number].into_iter().find(|t| !t.is_empty()).cloned().unwrap_or("Unknown number".into()))
}
/// Two lines of text in the pill, together in its middle.
fn lines(r: Rect) -> (Rect, Rect) {
    (rect(r.x, r.cy() - 17.0, r.w, 18.0), rect(r.x, r.cy(), r.w, 16.0))
}
/// The room for words that are `w` wide. Where the bar is full they give up some of it, but never go below `least`.
fn words(ctx: Ctx, w: f32, least: f32, most: f32) -> f32 {
    let w = w.clamp(least, most);
    (w - (w - least) * ctx.cut).ceil() + 2.0
}
/// A notification that has just come, with at most that much text.
fn note(f: &mut Flow, st: &State, ctx: Ctx, n: &bardeck_platform::notify::Note, to: &To, most: f32) {
    let c = f.c;
    f.gap(16.0);
    f.add(32.0, |ui, r| match bardeck_core::color::Color::parse(&n.body) {
        _ if matches!(to, To::File(_)) => {
            if let To::File(p) = to {
                ui.picture(&IconRef::File(p.clone()), r.center(32.0, 32.0));
            }
        }
        _ if matches!(to, To::Event(_)) => ui.p.icon(g::CALENDAR, r, 20.0, c.accent),
        _ if !n.aumid.is_empty() || n.face.is_some() => ui.sender(n, r.center(34.0, 34.0)),
        Some(picked) => ui.p.fill(r.center(30.0, 30.0), 8.0, picked),
        None if n.app == bardeck_core::APP => super::welcome::mark(ui, r.center(26.0, 26.0)),
        None => ui.p.icon(g::BELL, r, 20.0, c.dim),
    });
    f.gap(13.0);
    let body = n.body.replace('\n', " · ");
    let w = words(ctx, f.sh.measure(&n.title, 13.5, 600, None).0.max(f.sh.measure(&body, 12.5, 400, None).0), 150.0, most);
    f.add(w, |ui, r| {
        ui.text(if n.title.is_empty() { &n.app } else { &n.title }, rect(r.x, 11.0, r.w, 20.0), 13.5, 600, c.text);
        ui.text(if body.is_empty() { &n.app } else { &body }, rect(r.x, 31.0, r.w, 18.0), 12.5, 400, c.dim);
    });
    f.gap(8.0);
    if let Some((glyph, label, act)) = super::deck::answer(st, n) {
        f.add(32.0, |ui, r| {
            ui.icon_button(r.center(28.0, 28.0), glyph, &label, act);
        });
    }
    if let To::Event(Some(link)) = to {
        f.add(62.0, |ui, r| {
            ui.button(r.center(62.0, 32.0), None, "Join", Kind::Primary, Act::Join(link.clone()));
        });
        f.gap(6.0);
    }
    if let To::File(p) = to {
        f.add(30.0, |ui, r| {
            ui.icon_button(r.center(28.0, 28.0), g::FOLDER, "Show in folder", Act::Reveal(p.clone())).tip = Some("Show in folder".into());
        });
    }
    // All of them are in the list and in the menu.
    for (i, name) in st.buttons(n).iter().take(if ctx.plain { 0 } else { 2 }) {
        let w = f.sh.measure(name, 13.0, 600, None).0.min(120.0).ceil() + 20.0;
        f.add(w, |ui, r| {
            ui.button(r.center(w, 30.0), None, name, Kind::Normal, Act::Press(n.id, *i));
        });
        f.gap(6.0);
    }
    f.add(30.0, |ui, r| {
        ui.icon_button(r.center(28.0, 28.0), g::CLOSE, "Dismiss", Act::NoteDismiss(n.id));
    });
    f.gap(12.0);
}
/// It is time for something, and it stays until that is answered.
fn reminder(f: &mut Flow, st: &State, ctx: Ctx, i: usize) {
    let c = f.c;
    let Some(e) = st.own.get(i) else { return };
    f.gap(18.0);
    match &e.picture {
        Some(p) => f.add(56.0, |ui, r| super::clock::thumb(ui, p, r.center(56.0, 38.0), 6.0, Act::Url(p.clone()))),
        None => f.add(30.0, |ui, r| ui.p.icon(g::BELL, r, 20.0, c.accent)),
    }
    f.gap(13.0);
    let when = st.clock(minutes(e.start));
    let w = words(ctx, f.sh.measure(&e.title, 13.5, 600, None).0, 90.0, 260.0);
    f.add(w, |ui, r| {
        ui.text(&e.title, rect(r.x, 11.0, r.w, 20.0), 13.5, 600, c.text);
        ui.text(&when, rect(r.x, 31.0, r.w, 18.0), 12.5, 400, c.dim);
    });
    f.gap(12.0);
    for (name, kind, act) in [("Done", Kind::Primary, Act::Reminded(i)), ("In 10 min", Kind::Normal, Act::RemindLater(i))] {
        let w = f.sh.measure(name, 13.0, 600, None).0.ceil() + 22.0;
        f.add(w, |ui, r| {
            ui.button(r.center(w, 32.0), None, name, kind, act);
        });
        f.gap(6.0);
    }
    f.gap(10.0);
}
/// Somebody calls.
fn ringing(f: &mut Flow, st: &State, ctx: Ctx) {
    let c = f.c;
    let who = caller(st);
    f.gap(18.0);
    f.add(34.0, |ui, r| crate::ui::letter(ui.p, &c, &who, r.center(34.0, 34.0)));
    f.gap(13.0);
    let w = words(ctx, f.sh.measure(&who, 13.5, 600, None).0, 110.0, 250.0);
    f.add(w, |ui, r| {
        ui.text(&who, rect(r.x, 11.0, r.w, 20.0), 13.5, 600, c.text);
        ui.text("is calling", rect(r.x, 31.0, r.w, 18.0), 12.5, 400, c.dim);
    });
    f.gap(12.0);
    let answer = st.call().is_some_and(|c| c.can_answer);
    for (yes, glyph, label, col) in [(true, g::CALL, "Answer", c.good), (false, g::HANG_UP, "Decline", c.bad)] {
        if yes && !answer {
            continue;
        }
        f.add(38.0, |ui, r| {
            let r = r.center(38.0, 38.0);
            ui.p.fill(r, 19.0, col.alpha(0.24));
            ui.p.icon(glyph, r, 15.0, col);
            ui.spot(r, label, 19.0, Act::Answer(yes));
        });
        f.gap(8.0);
    }
    f.gap(6.0);
}
/// Somebody is on the phone.
fn talking(f: &mut Flow, st: &State) {
    let c = f.c;
    let since = st.call().map_or(0, |c| c.since);
    f.gap(14.0);
    f.icon(g::CALL, 14.0, c.good);
    f.gap(9.0);
    let who = caller(st);
    let w = f.sh.measure(&who, 13.5, 600, None).0.min(190.0).ceil() + 2.0;
    f.add(w, |ui, r| ui.text(&who, r, 13.5, 600, c.text));
    f.gap(9.0);
    if since > 0 {
        let t = countdown((bardeck_platform::util::now() - since).max(0));
        // As wide as the widest digits, or the pill would change its size every second.
        f.sized(&t, &t.replace(|d: char| d.is_ascii_digit(), "0"), 12.5, 400, c.dim);
    } else {
        f.text("Calling…", 12.5, 400, c.dim);
    }
    f.gap(9.0);
    f.add(30.0, |ui, r| {
        let r = r.center(30.0, 30.0);
        ui.p.fill(r, 15.0, c.bad.alpha(0.24));
        ui.p.icon(g::HANG_UP, r, 13.0, c.bad);
        ui.spot(r, "Hang up", 15.0, Act::Answer(false));
    });
    f.gap(8.0);
}
fn pill(f: &mut Flow, st: &State, ctx: Ctx) {
    let mut alone = Flow { ui: None, sh: f.sh, c: f.c, x: 0.0, h: f.h };
    said(&mut alone, st, ctx);
    let (from, spare) = (f.x, (PILL_W - alone.x).max(0.0));
    // A screenshot flies to its place on the left.
    f.gap(if st.pill() == Pill::Shot { 0.0 } else { spare / 2.0 });
    said(f, st, ctx);
    f.x = from + alone.x + spare;
}
/// What the pill has to say.
fn said(f: &mut Flow, st: &State, ctx: Ctx) {
    let c = f.c;
    match st.pill() {
        Pill::Idle => {
            f.gap(18.0);
            f.add(8.0, |ui, r| ui.p.circle(r.cx(), r.cy(), 3.5, c.accent));
            f.gap(9.0);
            let hello = greeting(st);
            let w = f.sh.measure(&hello, 13.5, 600, None).0.ceil() + 1.0;
            f.add(w.min(PILL_W - 18.0 - 8.0 - 9.0 - 14.0), |ui, r| ui.text(&hello, r, 13.5, 600, c.text));
            f.gap(14.0);
        }
        Pill::Agents => {
            let list = st.busy_agents();
            let Some(a) = list.first() else { return };
            let waits = a.phase.waits();
            f.gap(11.0);
            f.add(26.0, |ui, r| match st.t3() {
                Some(a) => ui.picture(&IconRef::App(a.id.clone()), r.center(26.0, 26.0)),
                None => ui.p.icon(g::CODE, r, 16.0, c.dim),
            });
            f.gap(10.0);
            let n = list.len() as u64;
            let title = match n {
                1 => a.title.clone(),
                _ if waits => plural(n, "agent waits for you", "agents wait for you"),
                _ => plural(n, "agent at work", "agents at work"),
            };
            f.add(PILL_W - 11.0 - 26.0 - 10.0 - 14.0, |ui, r| {
                if n > 1 {
                    return ui.text(&title, r, 13.0, 600, if waits { c.warn } else { c.text });
                }
                let (top, below) = lines(r);
                ui.text(&title, top, 13.0, 600, c.text);
                ui.text(doing(a.phase), below, 11.5, 400, if waits { c.warn } else { c.dim });
            });
            f.gap(14.0);
        }
        Pill::Media => {
            let Some(t) = &st.track else { return };
            f.gap(8.0);
            f.add(28.0, |ui, r| {
                let r = r.center(28.0, 28.0);
                match &st.cover {
                    Some(k) => ui.p.image(&k.1, r, 8.0, 1.0),
                    None => ui.picture(&IconRef::App(t.app.clone()), r),
                }
            });
            f.gap(10.0);
            let wave = if st.cfg.look.wave { 26.0 + 16.0 } else { 0.0 };
            f.add(PILL_W - 8.0 - 28.0 - 10.0 - 14.0 - wave, |ui, r| {
                let full = ui.p.measure(&t.title, 13.0, 600);
                let (top, below) = lines(r);
                let (title, artist) = if t.artist.is_empty() { (r, None) } else { (top, Some(below)) };
                let style = Ui::style(13.0, 600, c.text, Align::Left);
                if full > r.w && st.cfg.look.marquee && st.look.animations {
                    ui.out.marquee = Some((title, t.title.clone(), style));
                } else {
                    ui.p.text(&t.title, title, style);
                }
                if let Some(a) = artist {
                    ui.text(&t.artist, a, 11.5, 400, c.dim);
                }
            });
            f.gap(14.0);
            if st.cfg.look.wave {
                f.add(26.0, |ui, r| ui.out.wave = Some((r.center(26.0, 20.0), music_color(st))));
                f.gap(16.0);
            }
        }
        Pill::Timer => {
            let Some(t) = &st.timer else { return };
            let left = t.left().as_secs_f32();
            f.gap(10.0);
            f.add(28.0, |ui, r| {
                ui.p.ring(r.cx(), r.cy(), 12.0, 3.0, left / t.total.max(1) as f32, c.accent, c.track);
                ui.p.icon(if t.focus { g::FOCUS } else { g::TIMER }, r, 11.0, c.dim);
            });
            f.gap(10.0);
            f.sized(&countdown(left.ceil() as i64), &countdown(t.total), 15.0, 600, c.text);
            f.gap(8.0);
            f.text(
                if t.paused.is_some() {
                    "Paused"
                } else if t.focus {
                    "Focus"
                } else {
                    "Timer"
                },
                12.5,
                400,
                c.dim,
            );
            f.gap(10.0);
            f.add(30.0, |ui, r| {
                let r = r.center(30.0, 30.0);
                let (gl, l) = if t.paused.is_some() { (g::PLAY, "Resume") } else { (g::PAUSE, "Pause") };
                ui.icon_button(r, gl, l, Act::TimerPause);
            });
            f.gap(8.0);
        }
        Pill::Toast => {
            if let Some(t) = &st.toast {
                note(f, st, ctx, &t.note, &t.to, 330.0);
            }
        }
        Pill::Reminder(i) => reminder(f, st, ctx, i),
        Pill::Call => ringing(f, st, ctx),
        Pill::OnCall => talking(f, st),
        Pill::Shot => {
            let Some((shot, item, place)) = st.shot.and_then(|s| Some((s, st.stash.get(s.id)?, shot_place(st)?))) else { return };
            f.gap(SHOT_GAP);
            f.add(place.w, |ui, r| {
                let r = r.center(place.w, place.h);
                match item.face().and_then(|p| st.icon(&format!("{}{p}", crate::icons::BIG))) {
                    Some(b) if !shot.away => {
                        ui.p.image(&b, r, SHOT_ROUND, 1.0);
                        ui.p.stroke(r, SHOT_ROUND, 1.0, c.line);
                    }
                    // Its place, until it is there.
                    _ => ui.p.fill(r, SHOT_ROUND, c.track),
                }
            });
            f.gap(11.0);
            let (title, sub) = (super::clips::called(st), "Drag it anywhere");
            let w = f.sh.measure(title, 13.0, 600, None).0.max(f.sh.measure(sub, 11.5, 400, None).0).ceil() + 2.0;
            f.add(w, |ui, r| {
                let (top, below) = lines(r);
                ui.text(title, top, 13.0, 600, c.text);
                ui.text(sub, below, 11.5, 400, c.dim);
            });
            f.gap(20.0);
        }
        Pill::Recording => {
            let Some(since) = st.recording else { return };
            f.gap(18.0);
            f.add(12.0, |ui, r| ui.p.fill(r.center(12.0, 12.0), 6.0, c.bad));
            f.gap(10.0);
            let time = countdown(since.elapsed().as_secs() as i64);
            f.sized(&time, &time.replace(|c: char| c.is_ascii_digit(), "0"), 15.0, 600, c.text);
            f.gap(9.0);
            f.text("Recording", 12.5, 400, c.dim);
            f.gap(12.0);
            f.icon(g::STOP, 13.0, c.dim);
            f.gap(18.0);
        }
        Pill::Code => {
            let Some(k) = &st.code else { return };
            f.gap(18.0);
            f.icon(g::KEY, 14.0, c.dim);
            f.gap(9.0);
            f.text(&spaced(&k.digits), 16.0, 600, c.text);
            f.gap(10.0);
            f.icon(if k.copied { g::CHECK } else { g::COPY }, 14.0, if k.copied { c.good } else { c.dim });
            f.gap(18.0);
        }
        Pill::Language(name) => {
            f.gap(18.0);
            f.icon(g::KEYBOARD, 16.0, c.accent);
            f.gap(11.0);
            let w = f.sh.measure(&name, 13.0, 600, None).0.ceil() + 1.0;
            f.add(w.min(PILL_W - 18.0 - 18.0 - 11.0 - 14.0), |ui, r| ui.text(&name, r, 13.0, 600, c.text));
            f.gap(14.0);
        }
        Pill::Volume | Pill::Brightness(_) => {
            let (v, glyph) = match st.pill() {
                Pill::Brightness(v) => (v, g::SUN),
                _ => (if st.sound.muted { 0.0 } else { st.sound.volume }, volume_glyph(st)),
            };
            let full = f.sh.measure("100%", 13.0, 600, None).0.ceil() + 1.0;
            f.gap(16.0);
            f.icon(glyph, 16.0, c.text);
            f.gap(12.0);
            f.add(PILL_W - 16.0 - 18.0 - 12.0 - 12.0 - full - 16.0, |ui, r| {
                let b = rect(r.x, r.cy() - 3.0, r.w, 6.0);
                ui.p.fill(b, 3.0, c.track);
                ui.p.fill(rect(b.x, b.y, (b.w * v).max(if v > 0.0 { 6.0 } else { 0.0 }), b.h), 3.0, c.accent);
            });
            f.gap(12.0);
            f.sized(&percent(v), "100%", 13.0, 600, c.text);
            f.gap(16.0);
        }
        Pill::Next(start, title) => {
            let min = (start - st.now + 59) / 60;
            let when = if min > 0 { format!("in {min} min") } else { "now".to_string() };
            f.gap(14.0);
            f.icon(g::CALENDAR, 15.0, c.accent);
            f.gap(10.0);
            let room = PILL_W - 14.0 - 17.0 - 10.0 - 8.0 - f.sh.measure(&when, 12.5, 400, None).0.ceil() - 1.0 - 14.0;
            let w = (f.sh.measure(&title, 13.0, 600, None).0.ceil() + 1.0).min(room);
            f.add(w, |ui, r| ui.text(&title, r, 13.0, 600, c.text));
            f.gap(8.0);
            f.text(&when, 12.5, 400, c.dim);
            f.gap(14.0);
        }
    }
}

/// `482913` → `482 913`.
pub fn spaced(d: &str) -> String {
    let n = d.chars().count();
    if n < 5 || d.contains(['-', ' ']) {
        return d.into();
    }
    d.chars().take(n / 2).chain([' ']).chain(d.chars().skip(n / 2)).collect()
}

/// A one-time code from a notification.
pub fn code(ui: &mut Ui) {
    let Some(k) = &ui.st.code else { return };
    let c = ui.c;
    let mut a = ui.p.area().inset(22.0, 20.0);
    let mut head = a.cut_top(22.0);
    ui.icon_button(head.cut_right(24.0), g::CLOSE, "Close", Act::Close);
    ui.p.icon(g::KEY, head.cut_left(18.0), 14.0, c.dim);
    head.cut_left(8.0);
    ui.text(&format!("Code from {}", k.from), head, 13.0, 400, c.dim);
    a.cut_top(16.0);
    let row = a.cut_top(60.0);
    let n = k.digits.chars().count();
    let half = if n >= 5 { n / 2 } else { n };
    let (w, gap, mid) = (((row.w - 16.0) / n as f32 - 6.0).min(48.0), 6.0, 14.0);
    let total = n as f32 * w + (n as f32 - 1.0) * gap + if half < n { mid - gap } else { 0.0 };
    let mut x = row.cx() - total / 2.0;
    for (i, ch) in k.digits.chars().enumerate() {
        let r = rect(x, row.y, w, row.h);
        ui.p.fill(r, 8.0, if k.copied { c.good.alpha(0.22) } else { c.card });
        ui.center(&ch.to_string(), r, 28.0, 600, if k.copied { c.good } else { c.text });
        x += w + if i + 1 == half { mid } else { gap };
    }
    let b = a.cut_bottom(38.0);
    let (gl, l) = if k.copied { (g::CHECK, "Copied") } else { (g::COPY, "Copy") };
    ui.button(b, Some(gl), l, if k.copied { Kind::Normal } else { Kind::Primary }, Act::CopyCode);
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_loudspeaker_stands_in_the_middle() {
        use super::{g, volume_shift};
        let b = bardeck_platform::power::Battery { plugged: false, ..Default::default() };
        for (glyph, wide) in [(g::VOLUME[0], 0.4375), (g::VOLUME[1], 0.625), (g::VOLUME[2], 0.8125), (g::VOLUME[3], 1.0), (g::MUTE, 0.9375)] {
            // From the square of its left neighbour to what can be seen of the battery there are twice the gap, 15 and 0.125 · 17.
            let left = 19.0 + volume_shift(glyph, 15.0, Some((&b, 17.0)));
            let right = 38.0 + 15.0 + 0.125 * 17.0 - left - wide * 15.0;
            assert!((left - right).abs() < 0.02, "{left} {right}");
        }
        // Without a battery the bell comes next.
        assert!((volume_shift(g::VOLUME[3], 15.0, None) - 0.45).abs() < 0.01);
    }
    #[test]
    fn show_desktop_is_a_button_without_a_panel() {
        use super::*;
        let look = bardeck_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true };
        let st = State::new(Default::default(), look);
        assert!(matches!(whole(&st, Island::ShowDesktop), Some((_, Act::ShowDesktop))));
    }

    #[test]
    fn only_notifications_and_calls_make_the_pill_wider() {
        use super::*;
        use bardeck_platform::{media::Track, notify::Note};
        use std::time::{Duration, Instant};
        let look = bardeck_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true };
        let sh = bardeck_compose::Gfx::fonts().unwrap();
        let (at, soon) = (Instant::now(), Instant::now() + Duration::from_secs(60));
        let ctx = Ctx { apps: 0, monitor: 0, w: 1920.0, h: 1080.0, ..Default::default() };
        let wide = |st: &State| size(st, &sh, ctx, Island::Pill).0;
        let new = || State::new(Default::default(), look);
        let mut all = vec![new()];
        for (title, wave) in [("a", true), ("A very long title of a song that never seems to end at all", true), ("a", false)] {
            let mut st = new();
            st.cfg.look.wave = wave;
            st.track = Some(Track {
                app: "a".into(),
                title: title.into(),
                artist: "b".into(),
                cover: None,
                playing: true,
                position: 0.0,
                duration: 9.0,
                at,
                can_next: true,
                can_prev: true,
                can_seek: true,
                sources: 1,
            });
            all.push(st);
        }
        let mut st = new();
        st.cfg.general.name = "Somebody with a remarkably long name".into();
        all.push(st);
        for name in ["Greek", "Chinese (Simplified, Mainland China), another keyboard"] {
            let mut st = new();
            st.spoken = Some((name.into(), soon));
            all.push(st);
        }
        for v in [0.0, 0.5, 1.0] {
            let mut st = new();
            (st.sound.volume, st.volume_until) = (v, Some(soon));
            all.push(st);
        }
        let mut st = new();
        st.recording = Some(at);
        all.push(st);
        let mut st = new();
        st.timer = Some(Timer { total: 7200, ends: soon, paused: None, focus: true });
        all.push(st);
        for title in ["Tea", "A meeting about a great many things that could have been a letter"] {
            let mut st = new();
            st.events = vec![bardeck_core::ics::Event { title: title.into(), place: String::new(), start: st.now + 600, end: st.now + 900, all_day: false, link: None }];
            assert!(matches!(st.pill(), Pill::Next(..)));
            all.push(st);
        }
        for st in &all {
            assert_eq!(wide(st), PILL_W, "{:?}", st.pill());
        }
        let mut st = new();
        let note = Note { title: "Somebody".into(), body: "Are we still on for tomorrow? I can bring the prints.".into(), ..Default::default() };
        st.toast = Some(Toast { note, until: soon, to: To::Sender });
        assert!(wide(&st) > PILL_W);
    }

    #[test]
    fn codes_are_split_in_half() {
        assert_eq!(super::spaced("482913"), "482 913");
        assert_eq!(super::spaced("1234"), "1234");
        assert_eq!(super::spaced("AB-12-CD"), "AB-12-CD");
    }
}
