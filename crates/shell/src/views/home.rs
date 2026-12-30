//! The pill's main panel: what goes on now. Music, timer, things kept and notifications.
use super::bar::{greeting, music_color};
use super::quick::{levels, sliders, LEVEL};
use crate::state::*;
use crate::ui::*;
use bardeck_compose::Align;
use bardeck_core::date::{countdown, minutes};
use bardeck_core::stash::StashKind;
use bardeck_core::words::long_date;
use bardeck_core::{rect, Rect};

const W: f32 = 456.0;
const PAD: f32 = 18.0;
const LIST: f32 = 186.0;
/// Between the sliders.
const GAP: f32 = 6.0;

fn tabs(st: &State) -> Vec<Tab> {
    let h = &st.cfg.home;
    [(h.stash, Tab::Stash), (h.notifications, Tab::Notes)].into_iter().filter(|t| t.0).map(|t| t.1).collect()
}
/// The tab on show; the chosen one may have been switched off.
fn tab(st: &State) -> Option<Tab> {
    let t = tabs(st);
    t.iter().copied().find(|x| *x == st.tab).or(t.first().copied())
}
/// The song, and the air below it.
const SONG: f32 = 116.0 + 10.0;
/// The tabs, and the air around their list.
const TABS: f32 = 36.0 + 10.0 + 10.0;
/// The shortest list worth showing, on a small screen.
const SHORT: f32 = 100.0;
/// The longest list of notifications before it scrolls.
const LONG: f32 = 2.0 * LIST;

/// Who gets how much of the panel.
struct Plan {
    height: f32,
    /// The list under the tabs, if there are any.
    list: f32,
    /// The place of the song says that nothing is playing, because no list can use it.
    idle: bool,
}
/// The panel is as tall as its parts in the settings, whatever goes on in them: what a song does not need goes to the
/// list. Only notifications make it taller.
fn plan(st: &State, ctx: Ctx) -> Plan {
    let h = &st.cfg.home;
    let (tab, playing) = (tab(st), st.visible_track().is_some());
    // The air below the last part is that of the edge.
    let mut fixed = PAD + 50.0 + 12.0 + PAD - 10.0;
    if h.levels {
        fixed += levels(st, ctx) * (LEVEL + GAP) + GAP;
    }
    if h.timer {
        fixed += 52.0 + 10.0;
    }
    let room = crate::layout::room(st, ctx);
    let mut height = (fixed + if h.media { SONG } else { 0.0 } + if tab.is_some() { TABS + LIST } else { 0.0 }).min(room);
    let mut list = (height - fixed - TABS - if playing { SONG } else { 0.0 }).max(SHORT);
    if tab == Some(Tab::Notes) && st.unread() > 0 {
        let more = (notes_height(st).min(LONG) - list).min(room - height).max(0.0);
        list += more;
        height += more;
    }
    Plan { height, list, idle: tab.is_none() && h.media && !playing }
}

pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    (W, plan(st, ctx).height)
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let h = &st.cfg.home;
    let plan = plan(st, ui.ctx);
    let mut a = ui.p.area().inset(PAD, PAD);
    let mut head = a.cut_top(50.0);
    a.cut_top(12.0);
    let set = head.cut_right(36.0);
    ui.icon_button(set.center(34.0, 34.0), g::SETTINGS, "Settings", Act::Open(What::Settings(st.page)));
    head.cut_right(6.0);
    let time = st.clock(minutes(st.now));
    let w = ui.p.measure(&time, 30.0, 600) + 6.0;
    ui.right(&time, head.cut_right(w), 30.0, 600, c.text);
    head.cut_right(10.0);
    ui.text(&greeting(st), rect(head.x, head.y + 2.0, head.w, 26.0), 19.0, 600, c.text);
    ui.text(&long_date(st.today()), rect(head.x, head.y + 28.0, head.w, 18.0), 12.5, 400, c.dim);

    if h.levels {
        sliders(ui, &mut a, GAP);
        a.cut_top(GAP);
    }
    if st.visible_track().is_some() {
        ui.zone(rect(a.x, a.y, a.w, 116.0), Part::Music);
        media(ui, a.cut_top(116.0));
        a.cut_top(10.0);
    } else if plan.idle {
        let r = a.cut_top(116.0);
        ui.zone(r, Part::Music);
        ui.card(r);
        ui.center("Nothing is playing", r, 13.0, 400, c.dim);
        a.cut_top(10.0);
    }
    if h.timer {
        ui.zone(rect(a.x, a.y, a.w, 52.0), Part::Timer);
        timer(ui, a.cut_top(52.0));
        a.cut_top(10.0);
    }
    if let Some(on) = tab(st) {
        let items: Vec<_> = tabs(st)
            .into_iter()
            .map(|t| {
                let (name, n) = match t {
                    Tab::Stash => ("Stash", 0),
                    Tab::Notes => ("Notifications", st.unread()),
                };
                (if n > 0 { format!("{name}  {n}") } else { name.to_string() }, t == on, Act::Tab(t))
            })
            .collect();
        let part = match on {
            Tab::Stash => Part::Stash,
            Tab::Notes => Part::Notes,
        };
        ui.zone(rect(a.x, a.y, a.w, 46.0 + plan.list), part);
        ui.segments(a.cut_top(36.0), &items);
        a.cut_top(10.0);
        let list = a.cut_top(plan.list);
        a.cut_top(10.0);
        let rows = rows(st, on);
        if rows == 0 {
            match on {
                Tab::Stash => ui.empty(list, g::STASH, "Nothing here yet", "What you copy waits here for you"),
                Tab::Notes => no_notes(ui, list),
            }
        } else {
            let h = match on {
                Tab::Notes => notes_height(st),
                Tab::Stash => rows as f32 * row_height(on) + 34.0,
            };
            ui.out.body = Some((list, h));
        }
    }
}

fn player_target(st: &State, source: &str) -> Option<Act> {
    if source.is_empty() {
        return None;
    }
    let windows = st.wins.iter().filter_map(|w| Some((st.owner.get(&w.hwnd)?.as_str(), w.aumid.as_str(), w.exe.as_str())));
    if let Some(id) = bardeck_core::tasks::media_owner(source, windows) {
        return Some(Act::App(id.to_owned()));
    }
    let apps: Vec<(&str, &str)> = st.apps.iter().map(|a| (a.id.as_str(), a.target.as_str())).collect();
    let idx = bardeck_core::tasks::match_app(source, source, &apps)?;
    Some(Act::Launch(st.apps[idx].id.clone()))
}

pub fn media(ui: &mut Ui, r: Rect) {
    let (st, c) = (ui.st, ui.c);
    let Some(t) = st.visible_track() else { return };
    let tint = music_color(st);
    let open = player_target(st, &t.app);
    ui.p.fill_gradient(r, 10.0, &[(0.0, tint.alpha(0.26)), (1.0, tint.alpha(0.07))], true);
    let mut a = r.inset(12.0, 12.0);
    let cover = a.cut_left(92.0);
    match &st.cover {
        Some(k) => ui.p.image(&k.1, cover, 8.0, 1.0),
        None => {
            ui.p.fill(cover, 8.0, c.track);
            ui.picture(&IconRef::App(t.app.clone()), cover.center(44.0, 44.0));
        }
    }
    if let Some(act) = &open {
        let s = ui.spot(cover, "Open", 8.0, act.clone());
        s.detail = t.title.clone();
    }
    a.cut_left(14.0);
    let mut top = a.cut_top(40.0);
    if t.sources > 1 {
        let b = top.cut_right(30.0);
        ui.icon_button(rect(b.x, b.y, 28.0, 28.0), g::CAST, "Another player", Act::Media(bardeck_platform::media::Cmd::Other));
    }
    ui.text(&t.title, rect(top.x, top.y, top.w, 21.0), 14.5, 600, c.text);
    let from = if t.artist.is_empty() { st.app_name(&t.app) } else { t.artist.clone() };
    let from = if from.is_empty() { "Unknown artist" } else { &from };
    ui.text(from, rect(top.x, top.y + 20.0, top.w, 18.0), 12.5, 400, c.dim);
    if let Some(act) = open {
        let tw = ui.p.measure(&t.title, 14.5, 600).max(ui.p.measure(from, 12.5, 400));
        let hit = rect(top.x - 4.0, top.y, (tw + 8.0).min(top.w + 4.0), top.h);
        let s = ui.spot(hit, "Open", 8.0, act);
        s.detail = t.title.clone();
    }
    let mut keys = a.cut_bottom(32.0);
    let now = t.now();
    if t.duration > 0.0 {
        let line = rect(a.x, a.y + 3.0, a.w, 14.0);
        let bar = rect(line.x, line.cy() - 2.0, line.w, 4.0);
        let v = (now / t.duration) as f32;
        ui.p.fill(bar, 2.0, c.track);
        ui.p.fill(rect(bar.x, bar.y, (bar.w * v).max(4.0), 4.0), 2.0, tint);
        if t.can_seek {
            ui.p.circle(bar.x + bar.w * v, bar.cy(), 5.0, tint.mix(c.text, 0.3));
            let s = ui.spot(line, "Position", 0.0, Act::Slide(Slide::Seek));
            s.role = Role::Slider;
            s.glow = None;
            s.value = v;
        }
        let w = 56.0;
        ui.text(&countdown(now as i64), keys.cut_left(w), 11.5, 400, c.dim);
        ui.right(&countdown(t.duration as i64), keys.cut_right(w), 11.5, 400, c.dim);
    }
    let m = keys.center(128.0, 32.0);
    use bardeck_platform::media::Cmd;
    let [p, k, n] = [0.0, 48.0, 96.0].map(|x| rect(m.x + x, m.y, 32.0, 32.0));
    if t.can_prev {
        ui.icon_button(p, g::PREV, "Previous", Act::Media(Cmd::Prev));
    }
    ui.p.circle(k.cx(), k.cy(), 16.0, c.text);
    let ink = if c.dark { bardeck_core::color::rgb(0x111114) } else { bardeck_core::color::Color::WHITE };
    ui.p.icon(if t.playing { g::PAUSE } else { g::PLAY }, k, 14.0, ink);
    ui.spot(k, if t.playing { "Pause" } else { "Play" }, 16.0, Act::Media(Cmd::Toggle));
    if t.can_next {
        ui.icon_button(n, g::NEXT, "Next", Act::Media(Cmd::Next));
    }
}

fn timer(ui: &mut Ui, r: Rect) {
    let (st, c) = (ui.st, ui.c);
    ui.card(r);
    let mut a = r.inset(10.0, 9.0);
    if let Some(t) = &st.timer {
        let left = t.left().as_secs_f32();
        let ring = a.cut_left(34.0);
        ui.p.ring(ring.cx(), ring.cy(), 13.0, 3.2, left / t.total.max(1) as f32, c.accent, c.track);
        a.cut_left(10.0);
        ui.text(&countdown(left.ceil() as i64), a.cut_left(86.0), 20.0, 600, c.text);
        ui.icon_button(a.cut_right(34.0), g::CLOSE, "End", Act::TimerStop);
        a.cut_right(4.0);
        let (gl, l) = if t.paused.is_some() { (g::PLAY, "Resume") } else { (g::PAUSE, "Pause") };
        ui.icon_button(a.cut_right(34.0), gl, l, Act::TimerPause);
        ui.text(if t.focus { "Focus: alerts are quiet" } else { "Timer" }, a, 12.5, 400, c.dim);
        return;
    }
    let focus = a.cut_right(118.0);
    let m = st.cfg.home.focus_minutes;
    ui.button(focus, Some(g::FOCUS), &format!("Focus {m}"), Kind::Primary, Act::Focus);
    a.cut_right(8.0);
    for n in [15, 5] {
        ui.button(a.cut_right(if n > 9 { 62.0 } else { 55.0 }), None, &format!("{n} min"), Kind::Normal, Act::Timer(n * 60)).label = format!("Timer {n} min");
        a.cut_right(6.0);
    }
    ui.spot(a, "Set a timer", 8.0, Act::Field(Field::Timer)).role = Role::Field;
    a = a.inset(10.0, 0.0);
    ui.p.icon(g::TIMER, a.cut_left(16.0), 15.0, c.dim);
    a.cut_left(7.0);
    ui.edit(a, Field::Timer, "Timer: 1h 30…", 13.0);
}

/// How tall the list of notifications is, with the button below it.
pub fn notes_height(st: &State) -> f32 {
    st.notes_of(false).map(|n| note_height(st, n)).sum::<f32>() + 34.0
}
pub fn no_notes(ui: &mut Ui, a: Rect) {
    if ui.st.notes_denied {
        ui.empty(rect(a.x, a.y, a.w, a.h - 40.0), g::BELL, "Windows is not sharing notifications", "Allow access in Windows settings");
        let b = rect(a.cx() - 80.0, a.bottom() - 44.0, 160.0, 32.0);
        ui.button(b, None, "Open settings", Kind::Normal, Act::Url("ms-settings:privacy-notifications".into()));
    } else {
        ui.empty(a, g::BELL, "No notifications", "Enjoy the quiet");
    }
}
/// The place of a round button at the end of a row: as far from the edge as from above and below, within reason.
pub fn tail(r: &mut Rect, size: f32) -> Rect {
    r.cut_right(((r.h - size) / 2.0 - 1.0).clamp(4.0, 8.0));
    let b = r.cut_right(size).center(size, size);
    r.cut_right(6.0);
    b
}
fn rows(st: &State, t: Tab) -> usize {
    match t {
        Tab::Stash => st.stash.items.len(),
        Tab::Notes => st.unread(),
    }
}
fn row_height(t: Tab) -> f32 {
    match t {
        Tab::Stash => 46.0,
        Tab::Notes => NOTE,
    }
}
pub fn ago(st: &State, utc: i64) -> String {
    let s = (super::bar::utc(st) - utc).max(0);
    match s {
        0..=59 => "now".into(),
        60..=3599 => format!("{} min", s / 60),
        3600..=86399 => format!("{} h", s / 3600),
        _ => bardeck_core::words::plural((s / 86400) as u64, "day", "days"),
    }
}

pub fn body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let Some(t) = tab(st) else { return };
    let mut a = ui.p.area();
    let h = row_height(t);
    match t {
        Tab::Stash => {
            for i in &st.stash.items {
                let mut r = a.cut_top(h);
                let hit = rect(r.x, r.y + 1.0, r.w, h - 2.0);
                let title = super::clips::title(i);
                let sub = if matches!(i.kind, StashKind::Code { .. }) { super::clips::about(i) } else { String::new() };
                let s = ui.spot(hit, &format!("Copy: {title}"), 8.0, Act::StashCopy(i.id));
                s.alt = Act::Open(What::Menu(Menu::Stash(i.id)));
                s.take = Some(i.id);
                r.cut_left(6.0);
                super::clips::tile(ui, i, r.cut_left(34.0).center(34.0, 34.0), 8.0);
                r.cut_left(10.0);
                ui.icon_button(tail(&mut r, 28.0), g::CLOSE, "Delete", Act::StashDelete(i.id));
                if i.pinned {
                    ui.p.icon(g::PIN, r.cut_right(16.0), 12.0, c.accent);
                    r.cut_right(6.0);
                }
                ui.right(&ago(st, i.at), r.cut_right(58.0), 11.5, 400, c.faint);
                r.cut_right(8.0);
                if sub.is_empty() {
                    ui.text(&title, r, 13.0, 400, c.text);
                } else {
                    ui.text(&title, rect(r.x, r.y + 5.0, r.w, 20.0), 14.0, 600, c.text);
                    ui.text(&sub, rect(r.x, r.y + 24.0, r.w, 16.0), 11.5, 400, c.dim);
                }
            }
            let [more, clear] = a.center(a.w.min(340.0), 28.0).columns(2, 8.0)[..] else { return };
            ui.button(more, None, "Show everything", Kind::Quiet, Act::Open(What::Clips));
            ui.button(clear, None, "Clear everything", Kind::Quiet, Act::StashClear);
        }
        Tab::Notes => {
            notes(ui, a);
        }
    }
}

/// The notifications, for this panel and for the one of the bell.
pub fn notes(ui: &mut Ui, mut a: Rect) {
    let st = ui.st;
    for n in st.notes_of(false) {
        note(ui, n, a.cut_top(note_height(ui.st, n)));
    }
    ui.button(a.center(170.0, 28.0), None, "Clear everything", Kind::Quiet, Act::NotesClear(false));
}
const NOTE: f32 = 62.0;
/// The buttons of its app.
const BUTTONS: f32 = 36.0;
/// With room for an answer while one is being written, and else for its buttons.
pub fn note_height(st: &State, n: &bardeck_platform::notify::Note) -> f32 {
    NOTE + match st.buttons(n) {
        _ if st.replying == Some(n.id) => 46.0,
        [] => 0.0,
        _ => BUTTONS,
    }
}
/// One notification in a list.
pub fn note(ui: &mut Ui, n: &bardeck_platform::notify::Note, mut below: Rect) {
    let (st, c) = (ui.st, ui.c);
    let mut r = below.cut_top(NOTE);
    if st.replying == Some(n.id) {
        let mut line = below.cut_top(38.0).inset(9.0, 0.0);
        let ready = !st.draft(Field::Reply).trim().is_empty();
        ui.button(line.cut_right(74.0), None, "Send", if ready { Kind::Primary } else { Kind::Normal }, Act::Submit(Field::Reply));
        line.cut_right(8.0);
        ui.field(line, Field::Reply, &format!("Reply to {}", n.title), None, 13.0);
    } else if let all @ [_, ..] = st.buttons(n) {
        // From the picture to the cross: as much room on the left as on the right.
        let line = below.cut_top(BUTTONS - 6.0).inset(9.0, 0.0);
        for (r, (i, name)) in line.columns(all.len(), 6.0).into_iter().zip(all) {
            ui.button(r, None, name, Kind::Normal, Act::Press(n.id, *i));
        }
    }
    let hit = rect(r.x, r.y + 1.0, r.w, r.h - 2.0);
    ui.spot(hit, &format!("{}: {}. {}", n.app, n.title, n.body), 8.0, Act::NoteOpen(n.id)).alt = Act::Open(What::Menu(Menu::Note(n.id)));
    r.cut_left(8.0);
    ui.sender(n, r.cut_left(34.0).center(32.0, 32.0));
    r.cut_left(10.0);
    ui.icon_button(tail(&mut r, 28.0), g::CLOSE, "Dismiss", Act::NoteDismiss(n.id));
    if let Some((glyph, label, act)) = super::deck::answer(st, n) {
        ui.icon_button(r.cut_right(28.0).center(28.0, 28.0), glyph, &label, act);
        r.cut_right(4.0);
    }
    ui.right(&ago(st, n.at), rect(r.right() - 60.0, r.y + 8.0, 56.0, 16.0), 11.5, 400, c.faint);
    ui.text(&n.title, rect(r.x, r.y + 6.0, r.w - 64.0, 20.0), 13.0, 600, c.text);
    let body = if n.body.is_empty() { n.app.clone() } else { n.body.replace('\n', " ") };
    ui.p.text(&body, rect(r.x, r.y + 25.0, r.w, 32.0), bardeck_compose::TextStyle { size: 12.0, weight: 400, align: Align::Left, color: c.dim, wrap: true });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen() -> (State, Ctx) {
        let look = bardeck_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true };
        (State::new(Default::default(), look), Ctx { apps: 0, monitor: 0, w: 2182.0, h: 1227.0, ..Default::default() })
    }
    fn song() -> Option<bardeck_platform::media::Track> {
        let at = std::time::Instant::now();
        Some(bardeck_platform::media::Track {
            app: "a".into(),
            title: "b".into(),
            artist: String::new(),
            cover: None,
            playing: true,
            position: 0.0,
            duration: 9.0,
            at,
            can_next: true,
            can_prev: true,
            can_seek: true,
            sources: 1,
        })
    }

    #[test]
    fn the_panel_keeps_its_size() {
        let (mut st, ctx) = screen();
        let usual = size(&st, ctx);
        for track in [None, song()] {
            for tab in [Tab::Stash, Tab::Notes] {
                (st.track, st.tab) = (track.clone(), tab);
                assert_eq!(size(&st, ctx), usual, "song {}, {tab:?}", track.is_some());
                assert!(plan(&st, ctx).list >= LIST);
            }
        }
        // Without a list too.
        (st.cfg.home.stash, st.cfg.home.notifications, st.track) = (false, false, None);
        let usual = size(&st, ctx);
        assert!(plan(&st, ctx).idle);
        st.track = song();
        assert_eq!(size(&st, ctx), usual);
    }
    #[test]
    fn only_notifications_make_it_taller() {
        let (mut st, ctx) = screen();
        let usual = size(&st, ctx).1;
        st.track = song();
        let heights = [1, 3, 5, 50].map(|n| {
            st.notes = (0..n).map(|id| bardeck_platform::notify::Note { id, ..Default::default() }).collect();
            st.tab = Tab::Stash;
            assert_eq!(size(&st, ctx).1, usual);
            st.tab = Tab::Notes;
            size(&st, ctx).1
        });
        assert_eq!(heights[0], usual);
        assert!(heights[1] > usual && heights[2] > heights[1]);
        assert_eq!(heights[3], usual + LONG - LIST);
    }
}
