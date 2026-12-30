//! Draws any view into a file, without touching the screen: `bardeck --render home out.png`.
//! Used to look at the interface while working on it, and for the pictures in the docs.
use crate::state::*;
use crate::ui::*;
use crate::{layout, views};
use bardeck_compose::{Bitmap, Gfx, Painter};
use bardeck_core::agents::{Agent, Phase};
use bardeck_core::color::{rgb, Color, Palette};
use bardeck_core::config::{Agents, Config, Gadget, Glass, Island};
use bardeck_core::date::Date;
use bardeck_core::edit::TextBox;
use bardeck_core::feeds::{Sky, Town, Weather};
use bardeck_core::ics::Event;
use bardeck_core::release::{Note, Release, Version};
use bardeck_core::removal::{Entry, Remove};
use bardeck_core::stash::{Picture, Sort, StashKind};
use bardeck_core::store::{OwnEvent, Todo};
use bardeck_core::tasks::Task;
use bardeck_core::usage::{Plan, Window};
use bardeck_core::{rect, Rect};
use bardeck_platform as os;
use bardeck_platform::image::Pixels;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::Result;
use windows::Win32::System::WinRT::*;

/// With `spots`, everything that lights up under the pointer does so at once.
static SPOTS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
fn lights(p: &Painter, st: &State, spots: &[Spot]) {
    if SPOTS.load(std::sync::atomic::Ordering::Relaxed) {
        for (s, q) in spots.iter().filter_map(|s| Some((s, s.glow?))) {
            p.fill(s.r, q, st.pal.glow);
            p.stroke(s.r, q, 1.0, rgb(0x00ff80));
        }
    }
}

/// `what out.png [light] [spots] [scale=1.5] [wall=picture.jpg] [accent=#rrggbb]`; with an accent the
/// picture is used as it is, so that several views can be put back into one scene.
pub fn run(args: &[String]) -> Result<()> {
    unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        let _queue = CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?;
        let has = |f: &str| args.iter().any(|a| a == f);
        let val = |f: &str| args.iter().find_map(|a| a.strip_prefix(f)?.strip_prefix('='));
        SPOTS.store(has("spots"), std::sync::atomic::Ordering::Relaxed);
        let gfx = Gfx::new()?;
        let scale: f32 = val("scale").and_then(|s| s.parse().ok()).unwrap_or(1.0);
        let mut st = demo(!has("light"), val("wall"), val("accent").and_then(Color::parse));
        let name = args.first().map_or("bar", |s| s.as_str());
        let Some(list) = pick(&mut st, name) else {
            eprintln!("unknown view: {name}");
            std::process::exit(2);
        };
        let out = args.get(1).cloned().unwrap_or("out.png".into());
        if name == "snip" {
            // Its three states, one above the other.
            return os::image::save_png(std::path::Path::new(&out), &crate::snip::faces(&gfx, &st, scale)?.0);
        }
        // The first pass finds out which pictures are needed.
        for _ in 0..2 {
            let (w, h, px) = paint(&gfx, &st, &list, scale)?;
            let wanted: Vec<String> = st.wanted.borrow_mut().drain().collect();
            for k in wanted {
                let i = crate::icons::load(&k).map(|p| Bitmap::new(p.w, p.h, p.bgra));
                st.icons.borrow_mut().insert(k, i);
            }
            os::image::save_png(std::path::Path::new(&out), &Pixels { w, h, bgra: px })?;
        }
        Ok(())
    }
}

fn pick(st: &mut State, name: &str) -> Option<Vec<What>> {
    let page = |s: &str| Page::ALL.into_iter().find(|p| format!("{p:?}").to_lowercase() == s);
    if let Some(g) = Gadget::ALL.iter().find(|g| name.strip_prefix("desk-") == Some(g.name())) {
        return Some(vec![What::Gadget(*g)]);
    }
    let island = |s: &str| Island::ALL.iter().copied().find(|i| format!("{i:?}").to_lowercase() == s);
    Some(vec![match name {
        "bar" => return Some(vec![]),
        // A computer on a cable, without a battery, at three volumes.
        "status-low" | "status-mid" | "status-high" => {
            st.net.wireless = false;
            st.battery = None;
            st.sound.volume = if name == "status-low" {
                0.2
            } else if name == "status-mid" {
                0.5
            } else {
                0.9
            };
            What::Island(Island::Status)
        }
        // A message on the computer and one on the phone at the same time.
        "bar-both" => {
            pick(st, "phone-note")?;
            st.cfg.bar.order = vec![Island::Memory, Island::Cpu, Island::Pill, Island::Ai, Island::Apps, Island::Status, Island::Network, Island::Phone];
            (st.code, st.shot) = (None, None);
            // As many apps as a well-used bar has.
            let more: Vec<_> = st.tasks.iter().cycle().take(14 - st.tasks.len().min(14)).cloned().collect();
            st.tasks.extend(more);
            let mut n = st.notes[0].clone();
            n.body = "Shall we go to the harbour first and get the prints on the way back?".into();
            st.toast = Some(Toast { note: n, until: Instant::now() + Duration::from_secs(60), to: To::Sender });
            return Some(vec![]);
        }
        "home" => What::Home,
        "home-quiet" => {
            st.track = None;
            What::Home
        }
        "calendar" => What::Clock,
        "calendar-picture" => {
            let p = Some(r"C:\Windows\Web\Wallpaper\Windows\img0.jpg".to_string());
            (st.own[0].picture, st.todos[0].picture, st.pasted) = (p.clone(), p.clone(), p);
            What::Clock
        }
        "calendar-call" => {
            st.events[0].link = Some("https://meet.jit.si/a".into());
            What::Clock
        }
        "calendar-empty" => {
            (st.events, st.own, st.todos) = (vec![], vec![], vec![]);
            What::Clock
        }
        "calendar-later" => {
            st.day = st.day.add(2);
            st.todos[0].day = st.day;
            What::Clock
        }
        "calendar-reminder" | "pill-reminder" => {
            let start = st.now - 60;
            st.own[0] = OwnEvent { title: "Call mum".into(), start, remind: Some(start), picture: None };
            (st.track, st.code) = (None, None);
            if name.starts_with("pill") {
                What::Island(Island::Pill)
            } else {
                What::Clock
            }
        }
        "notes" | "notes-many" => {
            if name == "notes-many" {
                st.notes = st.notes.iter().cycle().take(9).cloned().collect();
            }
            st.tab = Tab::Notes;
            What::Home
        }
        "start" => What::Start,
        "search" => {
            st.drafts.insert(Field::Search, TextBox::new("no"));
            st.field = Some(Field::Search);
            st.results = crate::search::results(st, "no");
            What::Start
        }
        "code" => What::Code,
        "clips" | "clips-pictures" | "clips-search" | "clips-empty" | "shot" | "pill-shot" => {
            copy(st);
            if name.ends_with("pictures") {
                st.sort = Sort::Pictures;
            }
            if name.ends_with("search") {
                st.drafts.insert(Field::Clips, TextBox::new("the"));
            }
            if name.ends_with("empty") {
                st.stash = Default::default();
            }
            st.field = Some(Field::Clips);
            st.clips = st.stash.find(st.draft(Field::Clips), st.sort);
            st.selected = st.newest();
            match name {
                "shot" => What::Shot,
                "pill-shot" => {
                    (st.track, st.code) = (None, None);
                    What::Island(Island::Pill)
                }
                _ => What::Clips,
            }
        }
        "pill-recording" => {
            st.recording = Some(Instant::now() - Duration::from_secs(74));
            (st.track, st.code) = (None, None);
            What::Island(Island::Pill)
        }
        "pill-brightness" => {
            st.bright = Some((1, Instant::now() + Duration::from_secs(60)));
            What::Island(Island::Pill)
        }
        "project" | "project-none" => {
            st.project = os::project::Project { now: Some(if name == "project" { os::project::Way::Extend } else { os::project::Way::First }), second: name == "project" };
            What::Quick(Quick::Project)
        }
        "emoji" | "emoji-search" | "emoji-faces" | "emoji-signs" | "emoji-recent" | "emoji-people" => {
            let (group, q) = match name {
                "emoji-search" => (1, "heart"),
                "emoji-faces" => (10, ""),
                "emoji-signs" => (9, ""),
                "emoji-recent" => (0, ""),
                "emoji-people" => (2, ""),
                _ => (1, ""),
            };
            if name == "emoji-people" {
                st.emoji.used.tone = 3;
            }
            st.drafts.insert(Field::Emoji, TextBox::new(q));
            (st.field, st.emoji.group) = (Some(Field::Emoji), group);
            (st.emoji.found, st.selected) = (bardeck_core::emoji::find(q, group, &st.emoji.used), 0);
            What::Emoji
        }
        "run" | "run-first" => {
            if name == "run" {
                st.runs = ["notepad", "%APPDATA%", "cmd /k ipconfig", "services.msc"].map(String::from).into();
            }
            let mut line = TextBox::new(st.runs.first().map_or("", |l| l));
            line.select_all();
            st.drafts.insert(Field::Run, line);
            st.field = Some(Field::Run);
            What::Run
        }
        "snip" => return Some(vec![]),
        "snap" | "snap-layout" | "snap-next" | "snap-none" => {
            let area = rect(0.0, 0.0, 1920.0, 1034.0);
            let window = st.wins.first().map_or(0, |w| w.hwnd);
            st.snap = Snap { window, layouts: bardeck_core::zones::layouts(area.w, area.h), area, ..Default::default() };
            match name {
                "snap-layout" => st.snap.at = Some(3),
                "snap-next" => {
                    (st.snap.at, st.snap.next, st.snap.taken) = (Some(3), Some(1), vec![true, false, false]);
                    st.snap.others = st.wins.iter().skip(1).map(|w| w.hwnd).collect();
                }
                "snap-none" => st.snap.window = 0,
                _ => {}
            }
            What::Snap
        }
        "game" | "game-recording" => {
            if name == "game-recording" {
                (st.recording, st.track) = (Some(Instant::now()), None);
            }
            What::Game
        }
        "voice" | "voice-off" | "voice-private" | "voice-language" => {
            use os::speech::End;
            let end = match name {
                "voice" => None,
                "voice-off" => Some(End::Done),
                "voice-private" => Some(End::Private),
                _ => Some(End::Language),
            };
            let language = end.as_ref().is_none_or(|e| *e == End::Done).then(|| "English (United States)".to_string());
            st.voice = Voice { language, guess: if end.is_none() { "see you at the station at".into() } else { String::new() }, end, ..Default::default() };
            What::Voice
        }
        "gifs" | "gifs-key" | "gifs-trouble" => {
            use bardeck_core::gif::Gif;
            (st.emoji.group, st.field) = (GIFS, Some(Field::Emoji));
            if name == "gifs-key" {
                st.field = Some(Field::GifKey);
                return Some(vec![What::Emoji]);
            }
            st.cfg.general.gif_key = "0123456789abcdef".into();
            if name == "gifs-trouble" {
                st.gifs.trouble = Some("KLIPY does not know this key".into());
                return Some(vec![What::Emoji]);
            }
            for i in 0..14u32 {
                let (w, h) = (100, [60, 100, 75, 130, 90][i as usize % 5]);
                st.gifs.found.push(Gif { slug: String::new(), title: "Happy dance".into(), small: String::new(), w: w as f32, h: h as f32, full: String::new() });
                let c = Color::from_hsl(i as f32 * 26.0, 0.6, 0.55);
                let px = (0..w * h).flat_map(|p| [c.b, c.g, c.r].map(|v| (v * (120 + p / w) as f32) as u8).into_iter().chain([255])).collect();
                st.gifs.films.push(if i == 5 { vec![] } else { vec![(Bitmap::new(w, h, px), Duration::from_millis(100))] });
            }
            What::Emoji
        }
        "pill-language" => {
            st.spoken = Some(("Greek (Greece)".into(), Instant::now() + Duration::from_secs(60)));
            What::Island(Island::Pill)
        }
        "groups" => {
            st.field = Some(Field::Group);
            What::Groups
        }
        "update" | "updating" | "updated" | "stuck" => {
            st.renewal = new_version(name != "updated");
            match name {
                "updating" => st.renewal.stage = Stage::Fetching(0.46),
                "stuck" => st.renewal.stage = Stage::Failed("What arrived is not what was published".into()),
                _ => {}
            }
            What::Update
        }
        "colour" => {
            st.colour = Tone::of(bardeck_core::color::rgb(0xef68ff));
            st.colours = ["#ef68ff", "#1db954", "#5865f2", "#ffb900"].map(String::from).to_vec();
            What::Colour
        }
        "groups-empty" => {
            st.groups.clear();
            What::Groups
        }
        "phone-none" => {
            st.deck.phones = Default::default();
            What::Widget(Island::Phone)
        }
        "plan" => {
            st.drafts.insert(Field::Search, TextBox::new("plan water the plants friday"));
            st.field = Some(Field::Search);
            st.results = crate::search::results(st, "plan water the plants friday");
            st.selected = 0;
            What::Start
        }
        "about" => What::Settings(Page::System),
        "switcher" => What::Switcher,
        "windows" => What::Windows("Notes".into()),
        "carried" => What::Carried(61),
        "quick" => What::Quick(Quick::Main),
        "quick-update" => {
            use os::air::{Air, Vpn};
            st.update = true;
            st.air = Air { airplane: false, hotspot: Some(true), vpns: vec![Vpn { name: "Office".into(), on: true }], night: Some(true) };
            st.sound.mic_muted = true;
            What::Quick(Quick::Main)
        }
        "menu-power" => {
            st.update = true;
            What::Menu(Menu::Power)
        }
        "ease" => {
            st.eased = [true, false, false];
            What::Quick(Quick::Ease)
        }
        "vpn" => {
            st.air.vpns = [("Office", true), ("Home", false)].map(|(n, on)| os::air::Vpn { name: n.into(), on }).into();
            What::Quick(Quick::Vpn)
        }
        "overview" | "desktops" | "desktops-name" | "menu-window" | "menu-desktop" => {
            desktops(st);
            match name {
                "overview" => {
                    st.strip = true;
                    What::Switcher
                }
                "menu-window" => What::Menu(Menu::Window(61)),
                "menu-desktop" => What::Menu(Menu::Desktop(2)),
                _ => {
                    if name == "desktops-name" {
                        (st.renaming, st.field) = (Some(2), Some(Field::Desktop));
                        st.drafts.insert(Field::Desktop, TextBox::new("Travel"));
                    }
                    What::Widget(Island::Desktops)
                }
            }
        }
        "bar-signs" => {
            use os::thumbs::{How, Progress};
            desktops(st);
            st.cfg.bar.order.retain(|i| !matches!(i, Island::Github | Island::Ai));
            st.cfg.bar.order.insert(0, Island::Desktops);
            st.cfg.general.seconds = true;
            st.counts.insert("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App".into(), 12);
            for (h, done, how) in [(1, Some(0.6), How::Runs), (41, Some(0.35), How::Paused), (61, None, How::Runs)] {
                st.progress.insert(h, Progress { done, how });
            }
            return Some(vec![]);
        }
        "bar-early" => {
            // A short time.
            st.now -= 13 * 3600 - 60;
            return Some(vec![]);
        }
        "menu-jumps" => {
            use bardeck_core::jumps::{Group, Jump, To};
            let file = |t: &str| Jump { title: t.into(), to: To::File(format!(r"C:\{t}")) };
            let task = |t: &str| Jump { title: t.into(), to: To::App(String::new(), String::new()) };
            st.jumps = vec![
                Group { name: "Recent".into(), jumps: vec![file("Packing list.txt"), file("Recipes for the whole week and some more.txt")] },
                Group { name: "Tasks".into(), jumps: vec![task("New note"), task("New window")] },
            ];
            What::Menu(Menu::App("Notes".into()))
        }
        "clocks" => {
            st.clocks = vec![("New York".into(), -7 * 3600), ("Tokyo".into(), 8 * 3600)];
            What::Clock
        }
        "city" => {
            st.zones = os::util::zones();
            st.cfg.home.clocks = vec![bardeck_core::config::City { name: "Tokyo".into(), zone: "Tokyo Standard Time".into() }];
            st.drafts.insert(Field::City, TextBox::new("new"));
            What::Settings(Page::Home)
        }
        "disk-stick" => {
            let d = st.stats.disks[0].clone();
            st.stats.sticks = vec![os::stats::Disk { outside: true, letter: 'E', label: "USB stick".into(), ..d }];
            What::Widget(Island::Disk)
        }
        "bell" => What::Quick(Quick::Notes),
        "tray" => What::Quick(Quick::Tray),
        "wifi" | "wifi-refreshing" => {
            st.net.scanning = name == "wifi-refreshing";
            What::Quick(Quick::Wifi)
        }
        "bluetooth" => What::Quick(Quick::Bluetooth),
        "cast" => What::Quick(Quick::Cast),
        "cast-none" => {
            st.cast = Default::default();
            What::Quick(Quick::Cast)
        }
        "sound" => What::Quick(Quick::Sound),
        "power" => What::Quick(Quick::Power),
        "weather" => What::Weather,
        "weather-fog" => {
            if let Some(w) = &mut st.weather {
                w.sky = bardeck_core::feeds::Sky::Fog;
                w.hours.iter_mut().for_each(|h| h.2 = w.sky);
            }
            What::Weather
        }
        "menu" => What::Menu(Menu::App("Notes".into())),
        "menu-native" => {
            use bardeck_platform::menus::{Line, Sign};
            let l = |label: &str, keys: &str| Line { label: label.into(), keys: keys.into(), ..Default::default() };
            let more = |label: &str| Line { more: true, ..l(label, "") };
            let lines = vec![
                Line { sign: Some(Sign::View), ..more("View") },
                Line { sign: Some(Sign::Sort), ..more("Sort by") },
                Line { sign: Some(Sign::Refresh), ..l("Refresh", "F5") },
                l("", ""),
                Line { grey: true, sign: Some(Sign::Paste), ..l("Paste", "") },
                l("Undo Rename", "Ctrl+Z"),
                Line { checked: true, ..l("Show desktop icons", "") },
                l("", ""),
                Line { sign: Some(Sign::New), ..more("New") },
                Line { sign: Some(Sign::Display), ..l("Display settings", "") },
                Line { sign: Some(Sign::Look), ..l("Personalize", "") },
                l("", ""),
                Line { extra: true, ..l("Open Git Bash here", "") },
                Line { extra: true, ..l("NVIDIA App", "") },
            ];
            let mut n = crate::native::Native::new(1, lines);
            n.open = Some(1);
            n.pictures.extend(st.icon("tray:0:0").map(|b| (12, b)));
            st.native = vec![n];
            What::Menu(Menu::Native(1))
        }
        "menu-leave" => What::Menu(Menu::Leave),
        "menu-mark" => What::Menu(Menu::Start),
        "menu-note" => What::Menu(Menu::Note(st.notes[0].id)),
        "through" => {
            use bardeck_core::config::Through;
            st.cfg.alerts.through = vec![Through { app: "phone:Chat".into(), who: None }, Through { app: "phone:Chat".into(), who: Some("Ada Park".into()) }];
            What::Settings(Page::Alerts)
        }
        "menu-message" => {
            let n = &mut st.notes[0];
            n.phone = Some(bardeck_core::toast::Phone { tag: "a".into(), app: "Chat".into(), reply: true, ..Default::default() });
            What::Menu(Menu::Note(st.notes[0].id))
        }
        "menu-weather" => What::Menu(Menu::Part(Part::Weather)),
        "menu-music" => What::Menu(Menu::Part(Part::Music)),
        "menu-language" => What::Menu(Menu::Part(Part::Language)),
        "menu-quick" => What::Menu(Menu::Part(Part::Quick)),
        "menu-gpu" => What::Menu(Menu::Part(Part::Island(Island::Gpu))),
        "menu-disk" => What::Menu(Menu::Part(Part::Island(Island::Disk))),
        "menu-start" => What::Menu(Menu::StartApp("Notes".into())),
        "menu-uninstall" => What::Menu(Menu::Uninstall("Notes".into())),
        "tip" => What::Tip("Visual Studio Code".into()),
        "welcome0" => What::Welcome(0),
        "welcome1" => What::Welcome(1),
        "welcome2" => What::Welcome(2),
        _ => match name.split_once('-') {
            Some(("find", q)) => {
                st.drafts.insert(Field::Settings, TextBox::new(q));
                st.field = Some(Field::Settings);
                What::Settings(Page::General)
            }
            Some(("settings", p)) => What::Settings(page(p)?),
            Some(("widget", i)) => What::Widget(island(i)?),
            Some(("phone", mode)) => {
                use bardeck_core::deck::Call;
                let mut n = st.notes[0].clone();
                (n.id, n.app, n.aumid) = (9, "SyncDeck".into(), "Athathin.SyncDeck".into());
                n.phone = Some(bardeck_core::toast::Phone { tag: "a".into(), app: "Chat".into(), reply: true, buttons: vec![(1, "Like".into()), (2, "Mark as read".into())], ..Default::default() });
                st.notes.push(n.clone());
                let mut lost = n.clone();
                (lost.id, lost.title, lost.body) = (10, "Missed call".into(), "Ada Park".into());
                lost.phone = Some(bardeck_core::toast::Phone { tag: "b".into(), missed: true, number: Some("555 0134".into()), ..Default::default() });
                if matches!(mode, "missed" | "reply" | "lost") {
                    st.notes.push(lost.clone());
                }
                let call = |ongoing| Some(Call { name: "Ada Park".into(), number: "555 0134".into(), can_answer: !ongoing, ongoing, since: if ongoing { os::util::now() - 247 } else { 0 } });
                match mode {
                    "call" => st.deck.phones.call = call(false),
                    "lost" => st.phone_toast = Some(Toast { note: lost, until: Instant::now() + Duration::from_secs(60), to: To::Sender }),
                    "reply" => {
                        (st.replying, st.field) = (Some(9), Some(Field::Reply));
                        st.drafts.insert(Field::Reply, TextBox::new("Yes, see you at six"));
                    }
                    "talk" | "notes" => st.deck.phones.call = call(true),
                    "note" => st.phone_toast = Some(Toast { note: n, until: Instant::now() + Duration::from_secs(60), to: To::Sender }),
                    "rest" | "missed" => {}
                    _ => return None,
                }
                if matches!(mode, "notes" | "reply") {
                    What::Widget(Island::Phone)
                } else {
                    What::Island(Island::Phone)
                }
            }
            Some(("pill", mode)) => {
                // Without it, the pill speaks for the phone.
                st.cfg.bar.order.retain(|i| *i != Island::Phone);
                if mode != "music" {
                    st.track = None;
                }
                let soon = Instant::now() + Duration::from_secs(60);
                match mode {
                    "soon" => {
                        let note = os::notify::Note { title: "Design review".into(), body: format!("{}  Small room", st.clock(990)), ..Default::default() };
                        st.toast = Some(Toast { note, until: soon, to: To::Event(Some("https://meet.jit.si/a".into())) });
                    }
                    "download" => {
                        let note = os::notify::Note { title: "win.ini".into(), body: "Downloaded · 2.4 MB".into(), ..Default::default() };
                        st.toast = Some(Toast { note, until: soon, to: To::File(r"C:\Windows\win.ini".into()) });
                    }
                    "toast" => st.toast = st.notes.first().map(|n| Toast { note: n.clone(), until: soon, to: To::Sender }),
                    "agent" => st.agents = Some(vec![agent("Dark theme for the settings", Phase::Question)]),
                    "agents" => st.agents = Some(vec![agent("Dark theme for the settings", Phase::Working), agent("Release notes", Phase::Working)]),
                    "code" => {}
                    "call" => st.deck.phones.call = Some(bardeck_core::deck::Call { name: "Ada Park".into(), number: "555 0134".into(), can_answer: true, ..Default::default() }),
                    "oncall" => {
                        let since = os::util::now() - 247;
                        st.deck.phones.call = Some(bardeck_core::deck::Call { name: "Ada Park".into(), ongoing: true, since, ..Default::default() });
                    }
                    "volume" => st.volume_until = Some(soon),
                    "timer" => st.timer = Some(Timer { total: 1500, ends: Instant::now() + Duration::from_secs(1112), paused: None, focus: true }),
                    _ => {}
                }
                st.cfg.alerts.agents = Agents::All;
                if mode != "code" {
                    st.code = None;
                }
                if mode == "next" {
                    st.events[0].start = st.now + 720;
                }
                What::Island(Island::Pill)
            }
            _ => return None,
        },
    }])
}

/// What the other Deck apps would have, and two groups of windows.
fn others(st: &mut State) {
    use bardeck_core::config::DeckApp;
    use bardeck_core::deck::{Contact, Past, Phone, Phones, Way};
    use bardeck_core::groups::{Group, Placed};
    st.deck.apps = DeckApp::ALL.iter().map(|a| os::deck::Found { app: *a, exe: format!("{}.exe", a.name()).into(), version: [9, 0, 0] }).collect();
    let past = |name: &str, number: &str, kind, ago| Past { name: name.into(), number: number.into(), kind, at: os::util::now() - ago };
    let calls = vec![past("Ada Park", "555 0134", Way::Missed, 300), past("Dentist", "555 0170", Way::Out, 7300), past("", "555 0191", Way::In, 90_000), past("", "", Way::Declined, 180_000)];
    st.deck.phones = Phones { phones: vec![Phone { id: "a".into(), name: "Pocket phone".into(), connected: true, battery: Some(64), charging: true, seen: 0, calls }], ..Default::default() };
    let person = |name: &str, number: &str, label: &str| Contact { name: name.into(), number: number.into(), label: label.into() };
    st.deck.contacts = Arc::new(vec![
        person("Ada Park", "555 0134", "Mobile"),
        person("Ben Moss", "555 0188", "Work"),
        person("Cleo Hart", "555 0102", "Mobile"),
        person("Dentist", "555 0170", ""),
        person("Eli Stone", "555 0119", "Home"),
    ]);
    st.deck.health = Some(0.91);
    let group = |name: &str, apps: &[usize]| Group { name: name.into(), windows: apps.iter().map(|i| Placed { app: st.apps[*i].id.clone(), ..Default::default() }).collect() };
    st.groups = vec![group("Writing", &[1, 5, 6]), group("Everything for the garden plan", &[0, 0, 2, 3, 4])];
    st.cfg.bar.order.push(Island::Phone);
}

/// Somebody has been copying for a while; the pictures are the ones Windows comes with.
fn new_version(other: bool) -> Update {
    let own = Version::own();
    let item = |t: &str| Note::Item(t.into());
    let notes = vec![
        Note::Head("New".into()),
        item("BarDeck updates itself, while you are away for a moment."),
        item("Windows can be moved to another screen by dragging their preview."),
        Note::Head("Better".into()),
        item("Alt+Tab lays windows out wider than tall."),
    ];
    let version = if other { Version(own.0, own.1 + 1, 0) } else { own };
    let release = Release { version, notes, url: String::new(), size: 1, sum: String::new() };
    Update { release: Some(release), looked: Some(Date::new(2026, 5, 14).at(16 * 60)), ..Default::default() }
}

fn copy(st: &mut State) {
    let utc = os::util::now();
    let mut put = |k, ago, p| {
        st.stash.push(k, utc - ago, p);
    };
    let mut at = 86400 * 3;
    for (i, name) in [
        "Screen\\img105",
        "Wallpaper\\ThemeB\\img25",
        "Wallpaper\\ThemeC\\img30",
        "Screen\\img104",
        "Wallpaper\\ThemeD\\img33",
        "Wallpaper\\ThemeA\\img21",
        "Wallpaper\\Windows\\img19",
        "Screen\\img101",
    ]
    .into_iter()
    .enumerate()
    {
        let path = format!("C:\\Windows\\Web\\{name}.jpg");
        if let Ok(Pixels { w, h, .. }) = os::image::load(&path, 4096) {
            let bytes = std::fs::metadata(&path).map_or(0, |m| m.len());
            put(StashKind::Image(path), at, Some(Picture { w, h, bytes, shot: i % 2 == 1 }));
            at /= 3;
        }
    }
    put(StashKind::Text("#2f7cf6".into()), 400, None);
    put(
        StashKind::Text("The harbour office opens at eight. Bring the blue folder and both sets of keys, and ask for the tide table at the desk.\n\nThe boat leaves from the second pier.".into()),
        200,
        None,
    );
    put(StashKind::Files(vec![r"C:\Windows\notepad.exe".into(), r"C:\Windows\win.ini".into()]), 120, None);
    put(StashKind::Text("https://www.rust-lang.org/learn".into()), 50, None);
    if let Some(i) = st.stash.items.iter().find(|i| i.shot()) {
        st.shot = Some(Shot { id: i.id, until: Instant::now() + Duration::from_secs(60), away: false });
    }
}

fn agent(title: &str, phase: Phase) -> Agent {
    Agent { id: title.into(), title: title.into(), project: "Notes".into(), run: String::new(), phase }
}

fn glass(p: &mut Painter, st: &State, r: Rect, radius: f32) {
    for i in (1..=14).rev() {
        let g = i as f32 * 1.6;
        p.fill(rect(r.x - g, r.y - g + 5.0, r.w + 2.0 * g, r.h + 2.0 * g), radius + g, Color::BLACK.alpha(if st.pal.dark { 0.018 } else { 0.007 }));
    }
    p.fill(r, radius, if st.cfg.look.glass == Glass::Solid { st.pal.solid } else { st.pal.tint });
    p.stroke(r, radius, 1.0, st.pal.line);
}

/// One view the way the compositor would show it.
pub fn view(p: &mut Painter, st: &State, ctx: Ctx, w: &What, r: Rect) -> Out {
    let mut out = Out::default();
    p.inner(r, |p| {
        let mut ui = Ui::new(p, st, ctx);
        views::draw(&mut ui, w);
        out = ui.out;
        lights(p, st, &out.spots);
        if let Some((r, q)) = out.ring {
            p.stroke(r, q, 2.0, st.pal.accent);
        }
        for s in &out.sprites {
            draw_sprite(p, &st.pal, &s.draw, s.r);
        }
        if let Some((r, c)) = out.wave {
            for i in 0..5 {
                let h = r.h * [0.45, 0.8, 1.0, 0.6, 0.3][i];
                p.fill(rect(r.x + i as f32 * 5.6, r.cy() - h / 2.0, 3.4, h), 1.7, c);
            }
        }
        if let Some((r, t, s)) = &out.marquee {
            p.text(t, *r, *s);
        }
        if let Some(r) = out.caret {
            p.fill(r, 0.8, st.pal.accent);
        }
        for (_, r) in &out.thumbs {
            p.fill_gradient(*r, 9.0, &[(0.0, rgb(0x2b3350)), (1.0, rgb(0x10131f))], false);
        }
        if let Some((r, h)) = out.body {
            p.clip(r);
            p.inner(rect(r.x, r.y, r.w, h), |p| {
                let mut ui = Ui::new(p, st, ctx);
                views::body(&mut ui, w);
                let o = ui.out;
                lights(p, st, &o.spots);
                if let Some((r, q)) = o.ring {
                    p.stroke(r, q, 2.0, st.pal.accent);
                }
                if let Some(c) = o.caret {
                    p.fill(c, 0.8, st.pal.accent);
                }
            });
            p.unclip();
        }
    });
    out
}
fn paint(gfx: &Rc<Gfx>, st: &State, list: &[What], scale: f32) -> Result<(u32, u32, Vec<u8>)> {
    let sh = &gfx.shared;
    // The bar is drawn as wide as a screen of 1920 pixels is at this size.
    let mut ctx = Ctx { apps: 10, monitor: 1, w: if list.is_empty() && scale < 1.0 { 1920.0 / scale } else { 1920.0 }, h: 1080.0, ..Default::default() };
    let (w, h) = match list.first() {
        None => (ctx.w, 130.0),
        Some(x) => {
            let s = views::size(st, sh, ctx, x);
            (s.0 + 80.0, s.1 + 80.0)
        }
    };
    let (pw, ph) = ((w * scale) as u32, (h * scale) as u32);
    let px = gfx.offscreen(pw, ph, scale, |p| {
        match &st.wallpaper {
            Some(b) => p.image(b, p.area(), 0.0, 1.0),
            None => p.fill_gradient(p.area(), 0.0, &[(0.0, rgb(0x3a4a7a)), (1.0, rgb(0xb0688c))], true),
        }
        match list.first() {
            None => {
                let all = layout::islands(st, sh, &mut ctx, None);
                for (i, r) in all {
                    let r = r.offset(0.0, h - ctx.h);
                    let what = What::Island(i);
                    glass(p, st, r, views::radius(&what, r.h));
                    view(p, st, ctx, &what, r);
                }
            }
            Some(x) => {
                let r = rect(40.0, 40.0, w - 80.0, h - 80.0);
                glass(p, st, r, views::radius(x, r.h));
                view(p, st, ctx, x, r);
            }
        }
    })?;
    Ok((pw, ph, px))
}

/// Three of them, the second in use.
fn desktops(st: &mut State) {
    let all = ["Desktop 1", "Travel", "Work"].iter().enumerate().map(|(i, n)| os::desktops::Desktop { id: i as u128 + 1, name: n.to_string() }).collect();
    st.desktops = os::desktops::Desktops { all, at: 1 };
}

/// A made-up day, so that every view has something to show.
fn demo(dark: bool, wall: Option<&str>, accent: Option<Color>) -> State {
    let mut cfg = Config::default();
    cfg.general.name = "Ada".into();
    cfg.bar.order = vec![Island::Wallpaper, Island::Github, Island::Cpu, Island::Gpu, Island::Memory, Island::Status, Island::Pill, Island::Apps, Island::Ai, Island::Disk, Island::ShowDesktop];
    cfg.weather.town = Some(Town { name: "Kraków".into(), region: "Małopolskie, Polska".into(), lat: 50.0, lon: 20.0 });
    cfg.feeds.github = "ada".into();
    cfg.bar.hidden_apps = vec!["Hidden".into()];
    let mut st = State::new(cfg, os::util::SystemLook { dark, transparency: true, animations: true, h24: true });
    let day = Date::new(2026, 5, 14);
    (st.now, st.day) = (day.at(16 * 60 + 29), day);
    st.user = "Ada Nowak".into();
    let picture = match wall {
        Some(f) => os::image::load(f, if accent.is_some() { 4096 } else { 480 }).ok(),
        None => None,
    };
    if let (None, Some(a)) = (&picture, accent) {
        st.accent = a;
        st.cfg.bar.order.retain(|i| *i != Island::Wallpaper);
    }
    if let Some(mut p) = picture {
        match accent {
            Some(a) => {
                st.accent = a;
                st.cfg.bar.order.retain(|i| *i != Island::Wallpaper);
            }
            None => {
                st.accent = bardeck_core::color::accent(&p.rgba()).unwrap_or(st.accent);
                p.blur(9);
            }
        }
        st.wallpaper = Some(Bitmap::new(p.w, p.h, p.bgra));
    }
    let own = Color::parse(&st.cfg.look.accent).filter(|_| accent.is_none());
    st.pal = Palette::new(dark, own.unwrap_or(st.accent), st.cfg.look.tint);
    let app = |id: &str, name: &str, t: &str| os::apps::App { id: id.into(), name: name.into(), target: t.into(), ..Default::default() };
    st.apps = vec![
        app("Microsoft.Windows.Explorer", "Explorer", ""),
        app("Microsoft.WindowsNotepad_8wekyb3d8bbwe!App", "Notepad", ""),
        app("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App", "Calculator", ""),
        app("Microsoft.Paint_8wekyb3d8bbwe!App", "Paint", ""),
        app("Microsoft.WindowsTerminal_8wekyb3d8bbwe!App", "Terminal", ""),
        app("MSEdge", "Microsoft Edge", ""),
        app("Notes", "Notes", ""),
        app("windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel", "Settings", ""),
    ];
    let notes = &mut st.apps[6];
    (notes.target, notes.remove) = (r"C:\Program Files\Notes\notes.exe".into(), Remove::Entry(Entry { name: "Notes".into(), ..Default::default() }));
    let ids: Vec<String> = st.apps.iter().map(|a| a.id.clone()).collect();
    st.taskbar_pins = ids[..5].to_vec();
    st.tasks = ids
        .iter()
        .enumerate()
        .map(|(i, id)| Task { id: id.clone(), windows: if i % 2 == 0 { (0..1 + i as isize / 3).map(|k| (i * 10) as isize + k + 1).collect() } else { vec![] }, pinned: i < 5 })
        .collect();
    for t in &st.tasks {
        for w in &t.windows {
            st.owner.insert(*w, t.id.clone());
            let title = match w {
                1 => "Pictures",
                21 => "Calculator",
                41 => "cargo build",
                42 => "~/projects",
                61 => "Packing list",
                62 => "Recipes",
                _ => "Ideas for the garden",
            };
            st.wins.push(os::wins::Win { hwnd: *w, title: title.into(), aumid: t.id.clone(), exe: String::new(), pid: 1, minimized: w % 4 == 3, monitor: 1 });
        }
    }
    st.active = 21;
    st.attention.insert(61);
    st.switch = st.wins.iter().map(|w| w.hwnd).collect();
    st.selected = 1;
    let mut cover = vec![];
    for y in 0..96u32 {
        for x in 0..96u32 {
            let d = ((x as f32 - 60.0).hypot(y as f32 - 38.0) / 26.0).min(1.0);
            cover.extend_from_slice(&[(150.0 - 70.0 * d) as u8, (120.0 + 60.0 * (1.0 - d)) as u8, (240.0 - 60.0 * d - y as f32 * 0.6) as u8, 255]);
        }
    }
    let cover = Arc::new(Pixels { w: 96, h: 96, bgra: cover });
    let tint = bardeck_core::color::accent(&cover.rgba());
    st.cover = Some((cover.clone(), Bitmap::new(96, 96, cover.bgra.clone()), tint));
    st.track = Some(os::media::Track {
        app: "MSEdge".into(),
        title: "Northern Lights".into(),
        artist: "The Quiet Hours".into(),
        cover: Some(cover),
        playing: true,
        position: 83.0,
        duration: 214.0,
        at: Instant::now(),
        can_next: true,
        can_prev: true,
        can_seek: true,
        sources: 2,
    });
    let dev = |id: &str, name: &str, h| os::audio::Device { id: id.into(), name: name.into(), headphones: h, ..Default::default() };
    let ses = |exe: &str, volume, muted| os::audio::Session { exe: exe.into(), volume, muted, playing: true };
    st.sound = os::audio::Sound {
        volume: 0.62,
        muted: false,
        device: "a".into(),
        devices: vec![dev("a", "Headphones", true), dev("b", "Desk speakers", false)],
        mics: vec![dev("m", "Microphone Array", false), dev("n", "Headset", true)],
        mic: "m".into(),
        mic_muted: false,
        sessions: vec![ses(r"C:\Windows\explorer.exe", 0.8, false), ses(r"C:\Windows\notepad.exe", 0.4, true), ses("", 0.5, false)],
    };
    let wifi = |s: &str, signal, secure, known, connected| os::net::Wifi { ssid: s.into(), signal, secure, known, connected, profile: String::new() };
    let bt = |n: &str, connected, battery| os::net::Bluetooth { name: n.into(), connected, battery };
    st.layouts = vec![os::language::describe(0x0409_0409), os::language::describe(0x0408_0408)];
    st.layout = st.layouts[0].id;
    st.net = os::net::Net {
        scanning: false,
        online: true,
        name: "Lighthouse".into(),
        wireless: true,
        bars: 3,
        wifi: Some(true),
        bluetooth: Some(true),
        networks: vec![wifi("Lighthouse", 90, true, true, true), wifi("Harbour Guest", 70, false, false, false), wifi("Library", 40, true, false, false)],
        blocked: false,
        failed: Some("Harbour Guest".into()),
        devices: vec![bt("Headphones", true, Some(80)), bt("Keyboard", false, None)],
    };
    st.cast.displays = [("Living room TV", true), ("Beamer", false)].map(|(n, connected)| os::cast::Display { name: n.into(), connected }).into();
    st.wifi_ask = Some("Library".into());
    st.battery = Some(os::power::Battery { percent: 78, charging: false, plugged: false, saver: false, minutes: Some(312) });
    st.screens = vec![os::power::Screen { monitor: 1, level: 0.7 }];
    st.mode = Some(os::power::Mode::Balanced);
    st.plans = vec![os::power::Plan { id: 1, name: "Balanced".into(), active: true }, os::power::Plan { id: 2, name: "High performance".into(), active: false }];
    others(&mut st);
    const GB: u64 = 1 << 30;
    let disk = |letter, label: &str, free, total| os::stats::Disk { outside: false, letter, label: label.into(), free: free * GB, total: total * GB };
    st.stats = os::stats::Stats {
        cpu: 0.41,
        mem_used: 27 * GB,
        mem_total: 32 * GB,
        swap: 0.38,
        bin: Some((12, 340 << 20)),
        disks: vec![disk('C', "", 296, 953), disk('D', "Games", 120, 1862)],
        sticks: vec![],
        gpus: [("Intel Iris Xe Graphics", 0.12, 2, 16), ("NVIDIA GeForce RTX 3060 Laptop GPU", 0.47, 3, 6)]
            .map(|g| os::gpu::Gpu { name: g.0.into(), load: g.1, used: g.2 * GB, total: g.3 * GB })
            .into(),
        down: 1.4e6,
        up: 9.2e4,
    };
    st.cpu = (0..60).map(|i| 0.25 + 0.2 * (i as f32 * 0.35).sin().abs() + if i % 13 == 0 { 0.25 } else { 0.0 }).collect();
    st.gpu = (0..60).map(|i| 0.4 + 0.15 * (i as f32 * 0.21).sin()).collect();
    st.traffic = (0..60).map(|i| (6e5 + 5e5 * (i as f32 * 0.3).sin(), 1e5 + 8e4 * (i as f32 * 0.5).cos())).collect();
    st.top = [("explorer", 0.12, 900), ("notepad", 0.06, 420), ("regedit", 0.02, 300), ("write", 0.01, 210), ("hh", 0.01, 120), ("splwow64", 0.0, 80)]
        .iter()
        .map(|p| os::stats::Process { exe: format!(r"C:\Windows\{}.exe", p.0), cpu: p.1, memory: p.2 << 20 })
        .collect();
    let utc = os::util::now();
    let note = |id, app: &str, aumid: &str, title: &str, body: &str, ago| os::notify::Note {
        id,
        app: app.into(),
        aumid: aumid.into(),
        title: title.into(),
        body: body.into(),
        at: utc - ago,
        ..Default::default()
    };
    for (i, tint) in [[230u8, 120, 60, 255], [90, 200, 110, 255], [70, 90, 235, 255]].into_iter().enumerate() {
        let p = Pixels { w: 16, h: 16, bgra: tint.repeat(256) };
        let bitmap = Bitmap::new(p.w, p.h, p.bgra.clone());
        let mut icon = os::tray::Icon::sample("App in the background", Arc::new(p));
        icon.uid = i as u32;
        st.icons.borrow_mut().insert(icon.key(), Some(bitmap));
        st.tray.push(icon);
    }
    let notes: Vec<isize> = st.wins.iter().filter(|w| w.aumid == "Notes").map(|w| w.hwnd).collect();
    for h in notes {
        let sign = |inside: fn(i32, i32) -> bool| Pixels { w: 16, h: 16, bgra: (0..256).flat_map(|i| [if inside(i % 16, i / 16) { 255 } else { 0 }; 4]).collect() };
        let button = |id, tip: &str, p, enabled| Control::new(os::thumbs::Button { id, tip: tip.into(), image: Some(Arc::new(p)), enabled, ..Default::default() });
        let all = vec![
            button(1, "Previous", sign(|x, y| x == 2 || x > 3 && x < 14 && (y - 8).abs() <= (x - 3) / 2), false),
            button(2, "Pause", sign(|x, y| (2..14).contains(&y) && (matches!(x, 3..=6) || matches!(x, 9..=12))), true),
            button(3, "Next", sign(|x, y| x == 13 || x > 1 && x < 12 && (y - 8).abs() <= (12 - x) / 2), true),
        ];
        st.controls.insert(h, all);
    }
    st.notes = vec![
        note(1, "Mail", "MSEdge", "Olek Kowal", "Are we still on for tomorrow? I can bring the prints.", 240),
        note(2, "Calendar", "Microsoft.WindowsNotepad_8wekyb3d8bbwe!App", "Design review", "Starts in 15 minutes in the small room", 3000),
    ];
    st.code = Some(Code { digits: "482913".into(), from: "Messages".into(), copied: false, until: Instant::now() + Duration::from_secs(60) });
    for (t, k) in [
        (500, StashKind::Text("https://www.rust-lang.org/learn".into())),
        (90, StashKind::Files(vec![r"C:\Windows\notepad.exe".into(), "b".into()])),
        (40, StashKind::Text("Meet at the north entrance, 13:00".into())),
        (5, StashKind::Code { code: "482913".into(), from: "Messages".into() }),
    ] {
        st.stash.push(k, utc - t, None);
    }
    st.stash.items[1].pinned = true;
    st.todos = [("Send the invoice", false), ("Water the plants", false), ("Book train tickets", true)].iter().map(|t| Todo { text: t.0.into(), done: t.1, day, picture: None }).collect();
    let ev = |t: &str, place: &str, d: i64, m: i64, len: i64| Event { title: t.into(), place: place.into(), start: day.add(d).at(m), end: day.add(d).at(m + len), all_day: false, link: None };
    st.events = vec![ev("Design review", "Small room", 0, 990, 45), ev("Dinner with Ola", "", 0, 1140, 90), ev("Dentist", "", 2, 600, 30), ev("Release day", "", 4, 540, 60)];
    st.own = vec![OwnEvent { title: "Call the bank".into(), start: day.at(17 * 60 + 30), remind: Some(day.at(17 * 60 + 30)), picture: None }];
    st.weather = Some(Weather {
        temp: 17.0,
        feels: 15.4,
        wind: 14.0,
        humidity: 62.0,
        sky: Sky::Partly,
        day: true,
        hours: (0..24).map(|i| (((16 + i) % 24) as u8, 17.0 - i as f32 * 0.4, if i % 5 == 3 { Sky::Rain } else { Sky::Partly }, i as f32 * 7.0 % 60.0)).collect(),
        days: (0..7).map(|i| (day.add(i), 6.0 + i as f32, 15.0 + (i % 3) as f32 * 2.0, [Sky::Partly, Sky::Fog, Sky::Rain, Sky::Snow, Sky::Storm][i as usize % 5])).collect(),
    });
    let win = |label: &str, used, left, length| Window { label: label.into(), used, resets_at: utc + left, length };
    let plan = |id: &str, name: &str, maker: &str, windows, ago| Plan { id: id.into(), name: name.into(), maker: maker.into(), windows, seen: utc - ago, spare: 0 };
    st.accounts = vec![
        plan("claude", "Claude", "Claude", vec![win("", 58.0, 7200, 18000), win("", 34.0, 4 * 86400, 7 * 86400)], 0),
        plan("codex", "Codex", "Codex", vec![win("", 81.0, 9000, 18000), win("", 61.0, 2 * 86400, 7 * 86400)], 4000),
    ];
    st.found = crate::jobs::Found { t3: Some(2), claude: true, ..Default::default() };
    st.github = (0..200).map(|i| (day.add(i - 199), [0, 2, 1, 3, 4, 0, 1][(i * i) as usize % 7], (i * i) as u32 % 7 * 2)).map(|(d, l, n)| (d, l, if l == 0 { 0 } else { n.max(1) })).collect();
    for d in 0..7 {
        for (i, a) in ids.iter().enumerate().take(5) {
            st.screen.add(day.add(-d), a, 900 * (5 - i as i64) + d * 700);
        }
    }
    st.recent = vec![("notepad.exe".into(), r"C:\Windows\notepad.exe".into()), ("win.ini".into(), r"C:\Windows\win.ini".into())];
    st.wallpapers = os::wallpaper::choices(12);
    st.towns = vec![];
    st
}
