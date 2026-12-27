//! What the other Deck apps keep in their files, as far as it is of use here, and the words that reach them.
use crate::config::DeckApp;
use crate::date::Date;
use crate::ics::{self, Event};
use crate::search;
use serde::Deserialize;
use serde_json::Value;

/// Something typed in Start that belongs to one of them: `plan buy milk`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verb {
    Task,
    Note,
    Event,
    Play,
    Ask,
    Call,
    Wake,
    Switch,
}
impl Verb {
    const WORDS: &'static [(&'static str, Verb)] = &[
        ("plan", Verb::Task),
        ("task", Verb::Task),
        ("todo", Verb::Task),
        ("note", Verb::Note),
        ("event", Verb::Event),
        ("play", Verb::Play),
        ("ask", Verb::Ask),
        ("call", Verb::Call),
        ("wake", Verb::Wake),
        ("turn on", Verb::Switch),
        ("turn off", Verb::Switch),
        ("switch", Verb::Switch),
    ];
    pub fn app(self) -> DeckApp {
        match self {
            Verb::Task | Verb::Note | Verb::Event => DeckApp::Plan,
            Verb::Play => DeckApp::Music,
            Verb::Ask => DeckApp::Chat,
            Verb::Call => DeckApp::Sync,
            Verb::Wake => DeckApp::Net,
            Verb::Switch => DeckApp::Home,
        }
    }
    /// The verb and what follows it.
    pub fn of(q: &str) -> Option<(Verb, &str)> {
        Verb::WORDS.iter().find_map(|(w, v)| {
            let head = q.get(..w.len()).filter(|h| h.eq_ignore_ascii_case(w))?;
            let rest = q[head.len()..].strip_prefix(char::is_whitespace)?.trim();
            (!rest.is_empty()).then_some((*v, rest))
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Song {
    pub title: String,
    pub artist: String,
    pub file: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Contact {
    pub name: String,
    pub number: String,
    /// "Mobile", "Home".
    pub label: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Device {
    pub name: String,
    pub mac: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Game {
    pub name: String,
    pub target: String,
    pub source: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Note {
    pub id: String,
    pub title: String,
    pub text: String,
}
/// Something at home that can be switched.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Switch {
    pub id: String,
    pub name: String,
    pub on: bool,
}
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Phone {
    pub id: String,
    pub name: String,
    /// It is talking to this computer right now.
    pub connected: bool,
    pub battery: Option<u8>,
    pub charging: bool,
    /// In seconds since 1970.
    pub seen: i64,
    /// Its last calls, the newest first.
    pub calls: Vec<Past>,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Way {
    #[default]
    In,
    Out,
    Missed,
    Declined,
}
/// A call that is over. Without a name nobody knows whose number it is, without a number it was hidden.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Past {
    pub name: String,
    pub number: String,
    pub kind: Way,
    /// When it began, in seconds since 1970.
    pub at: i64,
}
/// The last few people there were calls with, each with the newest one.
pub fn recent(calls: &[Past], n: usize) -> Vec<&Past> {
    // `+30 210 1234567` and `210 1234567` are one.
    let end = |p: &Past| {
        let d: Vec<u8> = p.number.bytes().filter(u8::is_ascii_digit).collect();
        d[d.len().saturating_sub(9)..].to_vec()
    };
    let mut out: Vec<&Past> = vec![];
    for c in calls {
        if out.len() < n && !out.iter().any(|o| end(o) == end(c)) {
            out.push(c);
        }
    }
    out
}
/// Somebody is calling the phone, or being talked to.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Call {
    pub name: String,
    pub number: String,
    pub can_answer: bool,
    /// It does not ring (any more).
    pub ongoing: bool,
    /// Since when they have been talking, in seconds since 1970; 0 while nobody has picked up.
    pub since: i64,
}
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Phones {
    pub phones: Vec<Phone>,
    pub call: Option<Call>,
    /// The process that wrote it. When that is gone, none of it is true any more.
    pub pid: u32,
}
impl Phones {
    /// The one that is there, or was last.
    pub fn first(&self) -> Option<&Phone> {
        self.phones.iter().max_by_key(|p| (p.connected, p.seen))
    }
}

fn json(text: &str) -> Value {
    serde_json::from_str(text.trim_start_matches('\u{feff}')).unwrap_or_default()
}
fn list<'v>(v: &'v Value, key: &str) -> &'v [Value] {
    v.get(key).and_then(Value::as_array).map_or(&[], |a| a)
}
fn text(v: &Value, key: &str) -> String {
    v.get(key).and_then(Value::as_str).unwrap_or("").trim().to_string()
}
fn yes(v: &Value, key: &str) -> bool {
    v.get(key).and_then(Value::as_bool).unwrap_or(false)
}

/// What PlanDeck has between two days: its events, repeated ones too, and the open tasks that are due.
pub fn plan(file: &str, from: Date, to: Date) -> Vec<Event> {
    let all = json(file);
    // Written as a calendar, whose rules for repeating are the same, and read by what reads calendars already.
    let mut out = String::from("BEGIN:VCALENDAR\r\n");
    let esc = |s: String| s.replace('\\', "\\\\").replace(',', "\\,").replace(';', "\\;").replace('\r', "").replace('\n', "\\n");
    // `2026-12-24T15:00:00` → `20261224T150000`
    let stamp = |s: &str| s.chars().take(19).filter(|c| *c != '-' && *c != ':').collect::<String>();
    for e in list(&all, "Events") {
        let day = yes(e, "AllDay");
        let time = |k: &str| if day { stamp(&text(e, k)).chars().take(8).collect() } else { stamp(&text(e, k)) };
        out += &format!("BEGIN:VEVENT\r\nSUMMARY:{}\r\nLOCATION:{}\r\nDTSTART:{}\r\nDTEND:{}\r\n", esc(text(e, "Title")), esc(text(e, "Location")), time("Start"), time("End"));
        if let Some(r) = e.get("Repeat").and_then(rule) {
            out += &format!("RRULE:{r}\r\n");
        }
        for s in list(e, "Skip").iter().filter_map(Value::as_str) {
            let s = stamp(s);
            out += &format!("EXDATE:{}\r\n", if day { &s[..s.len().min(8)] } else { &s });
        }
        out += "END:VEVENT\r\n";
    }
    for t in list(&all, "Tasks").iter().filter(|t| !yes(t, "Done")) {
        let due = stamp(&text(t, "Due"));
        if due.is_empty() {
            continue;
        }
        let at = stamp(&text(t, "RemindAt"));
        let start = if at.len() >= 6 { format!("{due}T{}", &at[..6]) } else { due };
        out += &format!("BEGIN:VEVENT\r\nSUMMARY:{}\r\nLOCATION:Task\r\nDTSTART:{start}\r\nEND:VEVENT\r\n", esc(text(t, "Title")));
    }
    out += "END:VCALENDAR\r\n";
    ics::events(&out, from, to, &|u| u)
}
/// A repeat of PlanDeck as calendars write it.
fn rule(r: &Value) -> Option<String> {
    let n = |k: &str| r.get(k).and_then(Value::as_i64);
    let every = ["DAILY", "WEEKLY", "MONTHLY", "YEARLY"].get(usize::try_from(n("Every")? - 1).ok()?)?;
    let mut s = format!("FREQ={every};INTERVAL={}", n("Interval").unwrap_or(1).max(1));
    let days: Vec<&str> = list(r, "Days").iter().filter_map(|d| ["SU", "MO", "TU", "WE", "TH", "FR", "SA"].get(d.as_u64()? as usize).copied()).collect();
    match n("WeekOfMonth") {
        Some(nth) if !days.is_empty() => s += &format!(";BYDAY={nth}{}", days[0]),
        _ if *every == "WEEKLY" && !days.is_empty() => s += &format!(";BYDAY={}", days.join(",")),
        _ => {}
    }
    if let Some(u) = r.get("Until").and_then(Value::as_str) {
        s += &format!(";UNTIL={}T235959", u.chars().take(10).filter(|c| *c != '-').collect::<String>());
    } else if let Some(c) = n("Count") {
        s += &format!(";COUNT={c}");
    }
    Some(s)
}
pub fn notes(file: &str) -> Vec<Note> {
    let all = json(file);
    let note = |n: &Value| {
        let t = text(n, "Text");
        let title = t.lines().next().unwrap_or("").trim().to_string();
        (!title.is_empty()).then(|| Note { id: text(n, "Id"), title, text: t })
    };
    list(&all, "Notes").iter().filter_map(note).collect()
}
pub fn songs(file: &str) -> Vec<Song> {
    let song = |s: &Value| {
        let s = Song { title: text(s, "Title"), artist: text(s, "Artist"), file: text(s, "Id") };
        // Whatever is not a file on this computer cannot be handed over.
        (!s.title.is_empty() && s.file.contains('\\')).then_some(s)
    };
    json(file).as_array().map_or(vec![], |a| a.iter().filter_map(song).collect())
}
pub fn contacts(file: &str) -> Vec<Contact> {
    let all = json(file);
    let mut out: Vec<Contact> = vec![];
    for c in all.get("Phones").and_then(Value::as_object).into_iter().flat_map(|p| p.values()).filter_map(Value::as_array).flatten() {
        for n in list(c, "Numbers") {
            let k = Contact { name: text(c, "Name"), number: text(n, "N"), label: text(n, "Label") };
            if !k.number.is_empty() && !out.iter().any(|o| o.name == k.name && o.number == k.number) {
                out.push(k);
            }
        }
    }
    out
}
/// Those that can be woken: all with an address, but this computer.
pub fn devices(file: &str) -> Vec<Device> {
    let device = |d: &Value| {
        let name = ["Name", "HostName", "Vendor", "Ip"].iter().map(|k| text(d, k)).find(|t| !t.is_empty())?;
        let mac = text(d, "Mac");
        (mac_bytes(&mac).is_some() && !yes(d, "Self") && !yes(d, "Router")).then_some(Device { name, mac })
    };
    list(&json(file), "Devices").iter().filter_map(device).collect()
}
pub fn games(file: &str) -> Vec<Game> {
    let game = |g: &Value| {
        let g = Game { name: text(g, "Name"), target: text(g, "LaunchTarget"), source: text(g, "Source") };
        (!g.name.is_empty() && !g.target.is_empty()).then_some(g)
    };
    json(file).as_array().map_or(vec![], |a| a.iter().filter_map(game).collect())
}
pub fn switches(file: &str) -> Vec<Switch> {
    serde_json::from_value(json(file)).unwrap_or_default()
}
pub fn phones(file: &str) -> Phones {
    serde_json::from_value(json(file)).unwrap_or_default()
}
/// How much of what the battery could hold when it was new it still holds, 0–1, as SenseDeck saw it last.
pub fn battery_health(file: &str) -> Option<f32> {
    let all = json(file);
    let n = |d: &Value, k: &str| d.get(k).and_then(Value::as_f64).filter(|v| *v > 0.0);
    list(&all, "Days").iter().rev().find_map(|d| Some((n(d, "Full")? / n(d, "Designed")?).min(1.0) as f32))
}

fn mac_bytes(mac: &str) -> Option<[u8; 6]> {
    let hex: String = mac.chars().filter(|c| !matches!(c, ':' | '-' | '.')).collect();
    if hex.len() != 12 || !hex.is_ascii() || hex.bytes().all(|b| b == b'0') {
        return None;
    }
    let mut out = [0; 6];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(out)
}
/// What wakes a computer: six times 255, then its address sixteen times.
pub fn magic(mac: &str) -> Option<Vec<u8>> {
    let m = mac_bytes(mac)?;
    Some([[255; 6]].into_iter().chain(std::iter::repeat_n(m, 16)).flatten().collect())
}

/// The best few for some words; all of the words have to be in one of the texts, in any order.
pub fn find<'t, T>(all: &'t [T], words: &str, n: usize, texts: impl Fn(&T) -> Vec<String>) -> Vec<(&'t T, i32)> {
    let fold = |s: &str| s.chars().flat_map(char::to_lowercase).map(search::fold).collect::<String>();
    let parts: Vec<String> = words.split_whitespace().map(fold).collect();
    let mut hits: Vec<(&T, i32)> = all
        .iter()
        .filter_map(|x| {
            let t = texts(x);
            let one = t.iter().filter_map(|t| search::score(words, t)).max();
            let joined = fold(&t.join(" "));
            let every = (!parts.is_empty() && parts.iter().all(|p| joined.contains(p.as_str()))).then_some(300);
            one.max(every).map(|s| (x, s))
        })
        .collect();
    hits.sort_by_key(|h| -h.1);
    hits.truncate(n);
    hits
}

/// What they have learnt for this one's sake, and since when.
pub const ADD: (DeckApp, Version) = (DeckApp::Plan, [0, 3, 7]);
pub const ASK: (DeckApp, Version) = (DeckApp::Chat, [0, 2, 6]);
pub const TOGGLE: (DeckApp, Version) = (DeckApp::Tidy, [0, 3, 6]);
pub const SWITCH: (DeckApp, Version) = (DeckApp::Home, [0, 4, 1]);
pub const DIAL: (DeckApp, Version) = (DeckApp::Sync, [0, 4, 4]);
pub const REPLY: (DeckApp, Version) = (DeckApp::Sync, [0, 4, 6]);
pub const PRESS: (DeckApp, Version) = (DeckApp::Sync, [0, 4, 7]);

/// `0.3.7` → numbers that can be compared.
pub type Version = [u16; 3];

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_program_is_known_by_either_name() {
        for f in [r"C:\Programs\GameDeck-win-x64.exe", r"C:\a b\GameDeck.exe", "gamedeck-win-x86.exe"] {
            assert!(DeckApp::Game.is(f), "{f}");
        }
        for f in [r"C:\a\GameDeckBeta.exe", r"C:\a\GameDeckBeta-portable-x64.exe", r"C:\GameDeck\Other.exe", "GameDeck.lnk", "MusicDeck.exe", ""] {
            assert!(!DeckApp::Game.is(f), "{f}");
        }
    }
    #[test]
    fn a_verb_needs_something_to_follow() {
        assert_eq!(Verb::of("plan buy milk tomorrow"), Some((Verb::Task, "buy milk tomorrow")));
        assert_eq!(Verb::of("Play  Daft Punk"), Some((Verb::Play, "Daft Punk")));
        assert_eq!(Verb::of("turn off lamp"), Some((Verb::Switch, "lamp")));
        for q in ["plan", "plan ", "planet earth", "players", "τραγούδι", ""] {
            assert_eq!(Verb::of(q), None, "{q}");
        }
    }
    #[test]
    fn the_plan_of_a_day() {
        let f = r#"{"Events":[
            {"Title":"Dentist, again","Start":"2026-12-24T15:00:00","End":"2026-12-24T16:00:00","AllDay":false,"Location":"Town; 2nd floor","Repeat":null,"Skip":[]},
            {"Title":"Gym","Start":"2026-12-01T18:00:00","End":"2026-12-01T19:00:00","AllDay":false,"Repeat":{"Every":2,"Interval":1,"Days":[2,4],"WeekOfMonth":null,"Until":null,"Count":null},"Skip":["2026-12-22T18:00:00"]},
            {"Title":"Holiday","Start":"2026-12-25T00:00:00","End":"2026-12-26T00:00:00","AllDay":true,"Skip":[]},
            {"Title":"Last Friday","Start":"2026-11-27T09:00:00","End":"2026-11-27T10:00:00","Repeat":{"Every":3,"Interval":1,"Days":[5],"WeekOfMonth":-1}}],
          "Tasks":[{"Title":"Pay rent","Due":"2026-12-24","RemindAt":"09:30:00","Done":false},{"Title":"Done one","Due":"2026-12-24","Done":true},
                   {"Title":"Some day","Due":null,"Done":false},{"Title":"Call","Due":"2026-12-23","RemindAt":null,"Done":false}]}"#;
        let on = |d: u8| {
            let a = Date::new(2026, 12, d);
            plan(f, a, a.add(1)).into_iter().map(|e| (e.title, (e.start - a.at(0)) / 60, e.all_day)).collect::<Vec<_>>()
        };
        let e = |t: &str, m: i64, d: bool| (t.to_string(), m, d);
        let mut v = on(24);
        v.sort_by_key(|x| x.1);
        assert_eq!(v, [e("Pay rent", 570, false), e("Dentist, again", 900, false), e("Gym", 1080, false)]);
        assert_eq!(on(22), [], "that one was skipped");
        assert_eq!(on(23), [e("Call", 0, true)]);
        assert!(on(25).contains(&e("Holiday", 0, true)) && on(25).contains(&e("Last Friday", 540, false)));
        assert_eq!(plan("{ broken", Date::new(2026, 1, 1), Date::new(2027, 1, 1)), []);
    }
    #[test]
    fn what_the_others_wrote_down() {
        let s = songs(r#"[{"Title":"One","Artist":"A","Id":"C:\\m\\one.mp3","IsStream":false},{"Title":"Two","Artist":"B","IsStream":true,"StreamId":"abc","Id":"x"},{"Title":"","Id":"y"}]"#);
        assert_eq!(s.iter().map(|s| s.file.as_str()).collect::<Vec<_>>(), [r"C:\m\one.mp3"]);
        let c = contacts(r#"{"Phones":{"p":[{"Name":"Ada","Numbers":[{"N":"+30 123","Label":"Mobile"},{"N":"456"}]}],"q":[{"Name":"Ada","Numbers":[{"N":"456"}]}]}}"#);
        assert_eq!(c.iter().map(|c| c.number.as_str()).collect::<Vec<_>>(), ["+30 123", "456"]);
        let d = devices(r#"{"Devices":[{"Name":null,"HostName":"nas","Mac":"AA:BB:CC:00:11:22"},{"HostName":"me","Mac":"AA:BB:CC:00:11:23","Self":true},{"Name":"x","Mac":""}]}"#);
        assert_eq!(d, [Device { name: "nas".into(), mac: "AA:BB:CC:00:11:22".into() }]);
        assert_eq!(battery_health(r#"{"Days":[{"Full":50,"Designed":60},{"Full":45,"Designed":60},{"Full":0,"Designed":0}]}"#), Some(0.75));
        assert_eq!(battery_health(""), None);
        let p = phones(
            r#"{"Phones":[{"Id":"a","Name":"Old","Connected":false,"Seen":9},{"Id":"b","Name":"New","Connected":true,"Battery":63,"Charging":true,"Seen":5}],"Call":{"Name":"Ada","Number":"1","CanAnswer":true,"Ongoing":true,"Since":7}}"#,
        );
        assert_eq!((p.first().map(|p| (p.name.as_str(), p.battery)), p.call.as_ref().map(|c| c.can_answer)), (Some(("New", Some(63))), Some(true)));
        assert_eq!(p.call.map(|c| (c.ongoing, c.since)), Some((true, 7)));
        assert_eq!(phones("[]"), Phones::default());
        assert_eq!(notes("{\"Notes\":[{\"Id\":\"1\",\"Text\":\"Keys\\nunder the mat\"},{\"Text\":\"  \"}]}").len(), 1);
    }
    #[test]
    fn everybody_is_once_among_the_last_calls() {
        let p = phones(
            r#"{"Phones":[{"Id":"a","Calls":[{"Name":"Ada","Number":"+30 210 123 4567","Kind":"missed","At":9},{"Name":"","Number":"","Kind":"in","At":8},
            {"Name":"Ada","Number":"2101234567","Kind":"out","At":7},{"Name":"","Number":"","Kind":"missed","At":6},{"Name":"Taxi","Number":"18222","Kind":"declined","At":5}]}]}"#,
        );
        let all = &p.first().unwrap().calls;
        assert_eq!(recent(all, 4).iter().map(|c| (c.at, c.kind)).collect::<Vec<_>>(), [(9, Way::Missed), (8, Way::In), (5, Way::Declined)]);
        assert_eq!(recent(all, 1).len(), 1);
    }
    #[test]
    fn songs_are_found_by_any_of_their_words() {
        let all = [Song { title: "Around the World".into(), artist: "Daft Punk".into(), ..Default::default() }, Song { title: "World".into(), artist: "Else".into(), ..Default::default() }];
        let f = |q: &str| find(&all, q, 5, |s| vec![s.title.clone(), s.artist.clone()]).iter().map(|h| h.0.title.as_str()).collect::<Vec<_>>();
        assert_eq!(f("daft world"), ["Around the World"]);
        assert_eq!(f("world")[0], "World");
        assert!(f("zzz").is_empty());
    }
    #[test]
    fn waking_a_computer() {
        let m = magic("aa-bb-cc-00-11-22").unwrap();
        assert_eq!((m.len(), &m[..7], &m[96..]), (102, &[255, 255, 255, 255, 255, 255, 0xaa][..], &[0xaa, 0xbb, 0xcc, 0, 0x11, 0x22][..]));
        assert!(magic("00:00:00:00:00:00").is_none() && magic("nonsense").is_none() && magic("ααααββββγγγγ").is_none());
    }
}
