//! Panels that belong to the other Deck apps, and the one for groups of windows.
use super::home::ago;
use crate::state::*;
use crate::ui::*;
use bardeck_core::config::DeckApp;
use bardeck_core::deck::{self, Past, Phone, Way};
use bardeck_core::stash::StashKind;
use bardeck_core::words::plural;
use bardeck_core::{rect, Rect};

const PAD: f32 = 18.0;
const ROW: f32 = 52.0;
const GROUP: f32 = 64.0;
/// The card of a call.
const CALL: f32 = 60.0;
/// The list, with notifications in it.
const LIST: f32 = 370.0;
/// The line above a part of the list.
const HEAD: f32 = 30.0;
/// How many people the list has at most; whoever is not there is found by typing.
const PEOPLE: usize = 60;
/// How many of the last calls it has.
const CALLS: usize = 4;

pub fn phone_size(st: &State) -> (f32, f32) {
    let h = match st.deck.phones.first() {
        None => 150.0,
        Some(_) => {
            let call = if st.call().is_some() { CALL + 10.0 } else { 0.0 };
            let list = match (st.deck.contacts.is_empty(), st.notes_of(true).next().is_some() || !last(st).is_empty()) {
                (true, false) => 0.0,
                (true, true) => 12.0 + list_height(st).min(LIST),
                (false, notes) => 12.0 + 40.0 + 10.0 + if notes { LIST } else { 5.0 * ROW },
            };
            66.0 + call + list
        }
    };
    (340.0, PAD * 2.0 + h + 12.0 + 36.0)
}
pub fn groups_size(st: &State) -> (f32, f32) {
    (430.0, PAD * 2.0 + 32.0 + 10.0 + 40.0 + 12.0 + if st.groups.is_empty() { 110.0 } else { st.groups.len().min(6) as f32 * GROUP })
}

/// The colour of a charge.
pub fn charge(c: &bardeck_core::color::Palette, percent: u8, charging: bool) -> bardeck_core::color::Color {
    if percent <= 15 && !charging {
        c.bad
    } else {
        c.good
    }
}
pub fn how(st: &State, p: &Phone) -> String {
    match (p.connected, p.battery) {
        (true, Some(b)) => format!("{b}%{}", if p.charging { ", charging" } else { "" }),
        (true, None) => "Connected".into(),
        _ if p.seen > 0 => format!("Last here: {}", ago(st, p.seen).to_lowercase()),
        _ => "Not connected".into(),
    }
}

/// Who can be called with what has been typed, and what does it.
pub fn callable(st: &State) -> Vec<(&deck::Contact, Act)> {
    if !st.deck.can(deck::DIAL) {
        return vec![];
    }
    let q = st.draft(Field::Phone).trim();
    let all: Vec<&deck::Contact> = if q.is_empty() {
        st.deck.contacts.iter().take(PEOPLE).collect()
    } else {
        deck::find(&st.deck.contacts, q, PEOPLE, |c| vec![c.name.clone(), c.number.replace(' ', "")]).into_iter().map(|h| h.0).collect()
    };
    all.into_iter().map(|c| (c, dial(&c.name, &c.number))).collect()
}
pub fn dial(name: &str, number: &str) -> Act {
    Act::Tell(DeckApp::Sync, vec!["--dial".into(), number.into()], format!("Calling {name}"))
}
/// What a notification of the phone can be answered with: words, or a call.
pub fn answer(st: &State, n: &bardeck_platform::notify::Note) -> Option<(char, String, Act)> {
    if st.answerable(n) {
        return Some((g::REPLY, "Reply".into(), Act::Reply(n.id)));
    }
    let p = n.phone.as_ref().filter(|_| st.missed(n) && st.deck.can(deck::DIAL) && st.phone_connected())?;
    let (name, number) = caller(&st.deck.contacts, n, p.number.as_deref())?;
    Some((g::CALL, format!("Call {name} back"), dial(&name, &number)))
}
/// Whom to call back. Some phones only say the name: then it must be clear who that is.
fn caller(people: &[deck::Contact], n: &bardeck_platform::notify::Note, number: Option<&str>) -> Option<(String, String)> {
    let named = |c: &&deck::Contact| !c.name.is_empty() && (n.title.contains(&c.name) || n.body.lines().any(|l| l.trim() == c.name));
    if let Some(number) = number {
        let digits = |s: &str| s.chars().filter(char::is_ascii_digit).collect::<String>();
        let name = people.iter().find(|c| digits(&c.number) == digits(number)).map_or(number, |c| &c.name);
        return Some((name.into(), number.into()));
    }
    let mut all = people.iter().filter(named);
    let one = all.next()?;
    all.next().is_none().then(|| (one.name.clone(), one.number.clone()))
}
/// What was copied last, if it is something to send.
fn sendable(st: &State) -> Option<(&'static str, String)> {
    let i = st.stash.items.iter().max_by_key(|i| i.at)?;
    match &i.kind {
        StashKind::Files(f) if f.len() == 1 => Some(("Send the copied file", f[0].clone())),
        StashKind::Image(p) => Some((if i.shot() { "Send the screenshot" } else { "Send the copied picture" }, p.clone())),
        _ => None,
    }
}

pub fn phone(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(PAD, PAD);
    let mut foot = a.cut_bottom(36.0);
    a.cut_bottom(12.0);
    let open = Act::Deck(DeckApp::Sync, vec![]);
    let there = st.deck.exe(DeckApp::Sync).is_some();
    let Some(p) = st.deck.phones.first() else {
        if there {
            ui.button(foot, None, "Open SyncDeck", Kind::Primary, open);
        }
        let sub = if !there {
            "SyncDeck brings the phone here"
        } else if st.deck.can(deck::DIAL) {
            "Open SyncDeck to connect your phone"
        } else {
            "It needs a newer SyncDeck"
        };
        return ui.empty(a, g::PHONE, "No phone here", sub);
    };
    if let Some((label, path)) = sendable(st).filter(|_| p.connected) {
        ui.button(foot.cut_right(foot.w * 0.6), Some(g::SEND), label, Kind::Primary, Act::Tell(DeckApp::Sync, vec!["--send".into(), path], "Sending to the phone".into()));
        foot.cut_right(8.0);
    }
    ui.button(foot, None, "SyncDeck", Kind::Normal, open);
    let r = a.cut_top(66.0);
    ui.card(r);
    let mut r = r.inset(14.0, 0.0);
    let ring = r.cut_left(42.0);
    if let Some(b) = p.battery.filter(|_| p.connected) {
        ui.p.ring(ring.cx(), ring.cy(), 19.0, 3.6, b as f32 / 100.0, charge(&c, b, p.charging), c.track);
    }
    ui.p.icon(g::PHONE, ring, 17.0, if p.connected { c.text } else { c.faint });
    r.cut_left(12.0);
    ui.text(&p.name, rect(r.x, r.cy() - 21.0, r.w, 22.0), 14.5, 600, c.text);
    ui.text(&how(st, p), rect(r.x, r.cy() + 1.0, r.w, 18.0), 12.5, 400, c.dim);
    if let Some(call) = st.call() {
        a.cut_top(10.0);
        let r = a.cut_top(CALL);
        ui.card(r);
        let mut r = r.inset(14.0, 0.0);
        let who = super::bar::caller(st);
        crate::ui::letter(ui.p, &c, &who, r.cut_left(36.0).center(36.0, 36.0));
        r.cut_left(12.0);
        for (yes, glyph, label, col) in [(false, g::HANG_UP, if call.ongoing { "Hang up" } else { "Decline" }, c.bad), (true, g::CALL, "Answer", c.good)] {
            if yes && (call.ongoing || !call.can_answer) {
                continue;
            }
            let b = r.cut_right(36.0).center(36.0, 36.0);
            r.cut_right(8.0);
            ui.p.fill(b, 18.0, col.alpha(0.24));
            ui.p.icon(glyph, b, 14.0, col);
            ui.spot(b, label, 18.0, Act::Answer(yes));
        }
        let sub = match (call.ongoing, call.since) {
            (false, _) => "is calling".into(),
            (true, 0) => "Calling…".into(),
            (true, t) => bardeck_core::date::countdown((bardeck_platform::util::now() - t).max(0)),
        };
        ui.text(&who, rect(r.x, r.cy() - 20.0, r.w, 21.0), 13.5, 600, c.text);
        ui.text(&sub, rect(r.x, r.cy() + 1.0, r.w, 18.0), 12.5, 400, c.dim);
    }
    let n = list_height(st);
    if st.deck.contacts.is_empty() && n == 0.0 {
        return;
    }
    a.cut_top(12.0);
    if !st.deck.contacts.is_empty() {
        ui.field(a.cut_top(40.0), Field::Phone, "Call somebody", Some(g::SEARCH), 13.5);
        a.cut_top(10.0);
    }
    if n == 0.0 {
        ui.empty(a, g::PERSON, "Nobody found", st.draft(Field::Phone));
    } else {
        ui.out.body = Some((a, n));
    }
}
/// The phone's notifications stand above the people, until somebody is looked for.
fn listed(st: &State) -> usize {
    if st.draft(Field::Phone).trim().is_empty() {
        st.notes_of(true).count()
    } else {
        0
    }
}
fn last(st: &State) -> Vec<&Past> {
    st.deck.phones.first().filter(|_| st.cfg.deck.recent).map_or(vec![], |p| deck::recent(&p.calls, CALLS))
}
/// The last calls, until somebody is looked for.
fn recent(st: &State) -> Vec<&Past> {
    if st.draft(Field::Phone).trim().is_empty() {
        last(st)
    } else {
        vec![]
    }
}
fn list_height(st: &State) -> f32 {
    let part = |h: f32| if h > 0.0 { HEAD + h } else { 0.0 };
    let above = part(st.notes_of(true).take(listed(st)).map(|n| super::home::note_height(st, n)).sum()) + part(recent(st).len() as f32 * ROW);
    let people = callable(st).len() as f32 * ROW;
    above + if above > 0.0 { part(people) } else { people }
}
/// The list: notifications, the last calls, then people.
pub fn list(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    if listed(st) > 0 {
        let mut h = a.cut_top(HEAD);
        ui.button(h.cut_right(64.0).inset(0.0, 3.0), None, "Clear", Kind::Quiet, Act::NotesClear(true));
        ui.text("Notifications", h.inset(8.0, 0.0), 12.0, 600, c.dim);
        for n in st.notes_of(true) {
            super::home::note(ui, n, a.cut_top(super::home::note_height(st, n)));
        }
    }
    let (calls, people) = (recent(st), callable(st));
    if !calls.is_empty() {
        ui.text("Recent calls", a.cut_top(HEAD).inset(8.0, 0.0), 12.0, 600, c.dim);
    }
    for p in &calls {
        past(ui, p, a.cut_top(ROW).inset(0.0, 2.0));
    }
    if !people.is_empty() && (!calls.is_empty() || listed(st) > 0) {
        ui.text("People", a.cut_top(HEAD).inset(8.0, 0.0), 12.0, 600, c.dim);
    }
    for (p, act) in people {
        let r = a.cut_top(ROW).inset(0.0, 2.0);
        ui.spot(r, &format!("Call {}, {}", p.name, p.number), 8.0, act).alt = Act::Copy(p.number.clone());
        if !ui.p.sees(r) {
            continue;
        }
        let mut r = r.inset(10.0, 0.0);
        crate::ui::letter(ui.p, &c, &p.name, r.cut_left(32.0).center(32.0, 32.0));
        r.cut_left(12.0);
        ui.p.icon(g::CALL, r.cut_right(22.0), 14.0, c.accent);
        ui.text(&p.name, rect(r.x, r.y + 5.0, r.w, 20.0), 13.0, 600, c.text);
        let sub = if p.label.is_empty() { p.number.clone() } else { format!("{} · {}", p.label, p.number) };
        ui.text(&sub, rect(r.x, r.y + 24.0, r.w, 17.0), 11.5, 400, c.dim);
    }
}

/// One of the last calls. A click calls back.
fn past(ui: &mut Ui, p: &Past, r: Rect) {
    let (st, c) = (ui.st, ui.c);
    let who = match (p.name.as_str(), p.number.as_str()) {
        ("", "") => "Hidden number",
        ("", n) => n,
        (n, _) => n,
    };
    let (arrow, way) = match p.kind {
        Way::In => (g::CALL_IN, "Incoming"),
        Way::Out => (g::CALL, "Outgoing"),
        Way::Missed => (g::CALL_IN, "Missed"),
        Way::Declined => (g::HANG_UP, "Declined"),
    };
    let sub = format!("{way} · {}", ago(st, p.at));
    let back = !p.number.is_empty() && st.deck.can(deck::DIAL);
    if back {
        ui.spot(r, &format!("Call {who}. {sub}"), 8.0, dial(who, &p.number)).alt = Act::Copy(p.number.clone());
    }
    if !ui.p.sees(r) {
        return;
    }
    let col = if p.kind == Way::Missed { c.bad } else { c.dim };
    let mut r = r.inset(10.0, 0.0);
    crate::ui::letter(ui.p, &c, who, r.cut_left(32.0).center(32.0, 32.0));
    r.cut_left(12.0);
    let end = r.cut_right(22.0);
    if back {
        ui.p.icon(g::CALL, end, 14.0, c.accent);
    }
    ui.text(who, rect(r.x, r.y + 5.0, r.w, 20.0), 13.0, 600, if p.kind == Way::Missed { c.bad } else { c.text });
    ui.p.icon(arrow, rect(r.x, r.y + 24.0, 12.0, 17.0), 10.5, col);
    ui.text(&sub, rect(r.x + 17.0, r.y + 24.0, r.w - 17.0, 17.0), 11.5, 400, c.dim);
}

pub fn groups(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(PAD, PAD);
    let mut h = a.cut_top(32.0);
    ui.icon_button(h.cut_right(30.0).center(30.0, 30.0), g::CLOSE, "Close", Act::Close);
    ui.text("Window groups", h, 15.0, 600, c.text);
    a.cut_top(10.0);
    let mut line = a.cut_top(40.0);
    let name = st.draft(Field::Group).trim();
    let known = st.groups.iter().any(|g| g.name.to_lowercase() == name.to_lowercase());
    ui.button(line.cut_right(94.0), None, if known { "Replace" } else { "Save" }, if name.is_empty() { Kind::Normal } else { Kind::Primary }, Act::Submit(Field::Group));
    line.cut_right(8.0);
    ui.field(line, Field::Group, "Name for the windows open now", Some(g::ADD), 13.5);
    a.cut_top(12.0);
    if st.groups.is_empty() {
        ui.empty(a, g::WINDOW, "Nothing saved yet", "Everything comes back to the same place later");
    } else {
        ui.out.body = Some((a, st.groups.len() as f32 * GROUP));
    }
}
pub fn group_list(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    for x in &st.groups {
        let q = a.cut_top(GROUP).inset(0.0, 3.0);
        ui.card(q);
        ui.spot(q, &format!("Bring back {}", x.name), 10.0, Act::Group(x.name.clone()));
        let mut r = q.inset(14.0, 0.0);
        ui.icon_button(r.cut_right(30.0).center(30.0, 30.0), g::DELETE, &format!("Delete {}", x.name), Act::GroupDelete(x.name.clone())).tip = Some("Delete".into());
        let save = ui.icon_button(r.cut_right(32.0).center(30.0, 30.0), g::RESTART, &format!("Save the windows open now as {}", x.name), Act::GroupKeep(x.name.clone()));
        save.tip = Some("Replace with the windows open now".into());
        r.cut_right(8.0);
        let ids = apps(x);
        let shown = ids.len().min(5);
        let mut pics: Rect = r.cut_right(shown as f32 * 26.0);
        for id in &ids[..shown] {
            ui.picture(&IconRef::App(id.to_string()), pics.cut_left(26.0).center(22.0, 22.0));
        }
        r.cut_right(8.0);
        ui.text(&x.name, rect(r.x, r.cy() - 20.0, r.w, 20.0), 13.5, 600, c.text);
        ui.text(&plural(x.windows.len() as u64, "window", "windows"), rect(r.x, r.cy() + 1.0, r.w, 17.0), 12.0, 400, c.dim);
    }
}
/// The apps of a group, each once.
fn apps(x: &bardeck_core::groups::Group) -> Vec<&str> {
    let mut v: Vec<&str> = vec![];
    for w in &x.windows {
        if !v.contains(&w.app.as_str()) {
            v.push(&w.app);
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use bardeck_platform::notify::Note;
    #[test]
    fn a_missed_call_goes_back_to_whoever_it_was() {
        let person = |name: &str, number: &str| deck::Contact { name: name.into(), number: number.into(), label: String::new() };
        let people = [person("Ada", "+30 210 1"), person("Bo", "5"), person("Bo", "6")];
        let from = |title: &str, body: &str| Note { title: title.into(), body: body.into(), ..Default::default() };
        let is = |a: &str, b: &str| Some((a.to_string(), b.to_string()));
        assert_eq!(caller(&people, &from("Missed call", "x"), Some("+302101")), is("Ada", "+302101"));
        assert_eq!(caller(&people, &from("Missed call", "x"), Some("77")), is("77", "77"));
        assert_eq!(caller(&people, &from("Missed call", "Ada"), None), is("Ada", "+30 210 1"));
        assert_eq!(caller(&people, &from("Missed call", "Bo"), None), None, "there are two");
        assert_eq!(caller(&people, &from("Missed call", "Adam"), None), None);
    }
}
