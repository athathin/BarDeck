//! Right-click menus.
use crate::search;
use crate::snooze::Wait;
use crate::state::*;
use crate::ui::*;
use bardeck_compose::painter::Shared;
use bardeck_core::config::{Clock, Config, Count, DeckApp, Gadget, Island, Through, Units};
use bardeck_core::rect;
use bardeck_core::removal::{self, Remove};
use bardeck_core::stash::StashKind;
use std::rc::Rc;

struct Item {
    glyph: char,
    label: String,
    act: Act,
    bad: bool,
    /// The letter that chooses it, underlined in its name.
    key: Option<char>,
}
fn row(m: &Menu) -> f32 {
    // As long as the one of Windows, which has little room between the lines, too.
    if *m == Menu::Start {
        30.0
    } else {
        34.0
    }
}
const GAP: f32 = 9.0;
/// Marks a line that only says something.
const QUESTION: char = ' ';
/// The same, smaller: what the lines below it have in common.
const HEAD: char = '\u{1}';

/// The tools of Windows, as its own menu for Win+X has them, with the same letters.
fn system(st: &State) -> Vec<Option<Item>> {
    let i = |glyph, label: &str, key, act| Some(Item { glyph, label: label.into(), act, bad: false, key: Some(key) });
    let url = |glyph, label: &str, key, to: &str| i(glyph, label, key, Act::Url(to.into()));
    let app = |id: &str| st.apps.iter().find(|a| a.id.starts_with(id)).map(|a| a.id.clone());
    // Without the new terminal it is the old one.
    let shell = app("Microsoft.WindowsTerminal_").or_else(|| st.apps.iter().find(|a| a.target.to_lowercase().ends_with(r"\v1.0\powershell.exe")).map(|a| a.id.clone()));
    let mut v = vec![
        url(g::APPS, "Installed apps", 'p', "ms-settings:appsfeatures"),
        url(g::SCREEN, "Mobility Center", 'b', "mblctr.exe"),
        url(g::POWER, "Power Options", 'o', "ms-settings:powersleep"),
        url(g::FILE, "Event Viewer", 'v', "eventvwr.msc"),
        url(g::INFO, "System", 'y', "ms-settings:about"),
        url(g::CPU, "Device Manager", 'm', "devmgmt.msc"),
        url(g::NETWORK, "Network connections", 'w', "ms-settings:network"),
        url(g::DISK, "Disk Management", 'k', "diskmgmt.msc"),
        url(g::SETTINGS, "Computer Management", 'g', "compmgmt.msc"),
    ];
    if let Some(id) = shell {
        v.push(i(g::CODE, "Terminal", 'i', Act::Launch(id.clone())));
        v.push(i(g::SHIELD, "Terminal (Admin)", 'a', Act::Admin(id)));
    }
    v.extend([
        None,
        url(g::SPEED, "Task Manager", 't', "taskmgr.exe"),
        url(g::SETTINGS, "Settings", 'n', "ms-settings:"),
        i(g::FOLDER, "File Explorer", 'e', Act::NewWindow(bardeck_core::tasks::EXPLORER.into())),
        i(g::SEARCH, "Search", 's', Act::Open(What::Start)),
        url(g::RIGHT, "Run", 'r', r"shell:AppsFolder\Microsoft.Windows.Shell.RunDialog"),
        None,
        i(g::SIGN_OUT, "Shut down or sign out", 'u', Act::Open(What::Menu(Menu::Leave))),
        i(g::WINDOW, "Desktop", 'd', Act::ShowDesktop),
    ]);
    v
}
/// Whether it opens a second menu beside its line.
pub fn has_more(a: &Act) -> bool {
    matches!(a, Act::Open(What::Menu(Menu::Leave)))
}
/// What a letter does in a menu that has some.
pub fn by_letter(st: &State, m: &Menu, c: char) -> Option<Act> {
    let c = c.to_lowercase().next()?;
    items(st, m).into_iter().flatten().find(|i| i.key == Some(c)).map(|i| i.act)
}
/// Names what the uninstaller belongs to, which may be more than the app that was clicked.
pub fn question(st: &State, id: &str) -> String {
    let name = match st.app(id).map(|a| &a.remove) {
        Some(Remove::Entry(e)) => removal::title(&st.app_name(id), e),
        _ => st.app_name(id),
    };
    "Uninstall {}?".replace("{}", &name)
}
/// The menu of a whole piece of glass.
pub fn about(st: &State, w: &What) -> Option<Menu> {
    Some(match w {
        What::Island(Island::Pill) => match st.pill() {
            Pill::Toast => Menu::Note(st.toast.as_ref()?.note.id),
            Pill::Shot => Menu::Stash(st.shot?.id),
            Pill::Call | Pill::OnCall => Menu::Part(Part::Call),
            Pill::Media => Menu::Part(Part::Music),
            Pill::Timer => Menu::Part(Part::Timer),
            Pill::Language(_) => Menu::Part(Part::Language),
            Pill::Volume => Menu::Part(Part::Sound),
            Pill::Brightness(_) => Menu::Part(Part::Screen),
            Pill::Code | Pill::Agents => Menu::Part(Part::Notes),
            Pill::Next(..) | Pill::Reminder(_) => Menu::Part(Part::Clock),
            Pill::Idle | Pill::Recording => Menu::Part(Part::Home),
        },
        What::Island(Island::Apps) | What::Widget(Island::Apps) => Menu::Bar,
        What::Island(Island::Status) => Menu::Part(Part::Quick),
        What::Island(i) | What::Widget(i) => Menu::Part(Part::Island(*i)),
        What::Weather => Menu::Part(Part::Weather),
        // Its tiles and sliders have menus. One for the space between them would be about none of them.
        What::Quick(Quick::Main) => return None,
        What::Quick(q) => Menu::Part(super::quick::part(*q)),
        What::Home => Menu::Part(Part::Home),
        What::Clock => Menu::Part(Part::Clock),
        What::Start => Menu::Part(Part::Search),
        What::Clips => Menu::Part(Part::Stash),
        What::Groups | What::Colour | What::Emoji | What::Run | What::Snap | What::Game => Menu::Bar,
        What::Code => Menu::Part(Part::Notes),
        What::Windows(id) => Menu::App(id.clone()),
        What::Gadget(g) => Menu::Gadget(*g),
        _ => return None,
    })
}
fn part(st: &State, p: Part) -> Vec<Option<Item>> {
    let i = |glyph, label: &str, act| Some(Item { glyph, label: label.into(), act, bad: false, key: None });
    let url = |glyph, label: &str, to: &str| i(glyph, label, Act::Url(to.into()));
    let page = |p| i(g::SETTINGS, "Settings", Act::Open(What::Settings(p)));
    let mute = || i(if st.sound.muted { g::VOLUME[3] } else { g::MUTE }, if st.sound.muted { "Unmute" } else { "Mute" }, Act::Mute);
    let wifi = || st.net.wifi.map(|on| i(g::WIFI[4], if on { "Turn Wi-Fi off" } else { "Turn Wi-Fi on" }, Act::Wifi(!on)));
    let bluetooth = || st.net.bluetooth.map(|on| i(g::BLUETOOTH, if on { "Turn Bluetooth off" } else { "Turn Bluetooth on" }, Act::Bluetooth(!on)));
    // The way to the Deck app that knows more about it.
    let deck = |a: DeckApp, glyph| st.deck.exe(a).map(|_| i(glyph, a.name(), Act::Deck(a, vec![])));
    let mut v = vec![];
    match p {
        Part::Call => {
            v.extend(deck(DeckApp::Sync, g::PHONE));
            v.push(page(Page::Phone));
        }
        Part::Island(what) => {
            match what {
                Island::Memory | Island::Cpu => {
                    v.push(url(g::SPEED, "Task Manager", "taskmgr.exe"));
                    v.extend(deck(DeckApp::Sense, g::HEART));
                }
                Island::Gpu => {
                    v.extend([url(g::SPEED, "Task Manager", "taskmgr.exe"), url(g::SCREEN, "Graphics settings", "ms-settings:display-advancedgraphics")]);
                    v.extend(deck(DeckApp::Sense, g::HEART));
                }
                Island::Phone => {
                    v.push(i(g::WINDOW, "Open", Act::Open(What::Widget(what))));
                    if st.notes_of(true).next().is_some() {
                        v.push(i(g::DELETE, "Clear its notifications", Act::NotesClear(true)));
                    }
                    if st.waiting() > 0 {
                        v.push(i(g::CLOCK, &format!("Bring back snoozed ({})", st.waiting()), Act::BringBack));
                    }
                    v.extend(deck(DeckApp::Sync, g::PHONE));
                    v.push(page(Page::Phone));
                }
                Island::Disk => {
                    v.extend(st.stats.disks.iter().take(6).map(|d| url(g::DISK, &format!("Open {}:", d.letter), &format!("{}:\\", d.letter))));
                    v.extend(deck(DeckApp::Disk, g::SPEED));
                    v.push(url(g::DELETE, "Free up space", "ms-settings:storagesense"));
                }
                Island::Network => {
                    v.extend(deck(DeckApp::Net, g::SHIELD));
                    v.extend([url(g::NETWORK, "Network settings", "ms-settings:network"), url(g::INFO, "Data usage", "ms-settings:datausage")]);
                }
                Island::Ai => {
                    let left = st.cfg.ai.count == Count::Left;
                    let to = if left { Count::Used } else { Count::Left };
                    v.extend([i(g::BOLT, if left { "Show what is used" } else { "Show what is left" }, Act::Set(Rc::new(move |c| c.ai.count = to))), page(Page::Ai)]);
                }
                Island::Github => {
                    let user = &st.cfg.feeds.github;
                    if !user.is_empty() {
                        v.push(url(g::GLOBE, "Open profile", &format!("https://github.com/{user}")));
                    }
                    v.push(page(Page::Feeds));
                }
                Island::ScreenTime => v.push(i(g::WINDOW, "Open", Act::Open(What::Widget(what)))),
                Island::Wallpaper => v.push(url(g::BRUSH, "Personalisation", "ms-settings:personalization-background")),
                Island::Desktops => v.push(i(g::ADD, "New desktop", Act::Desktop(bardeck_platform::desktops::Cmd::New))),
                Island::ShowDesktop => v.push(i(g::WINDOW, "Show desktop", Act::ShowDesktop)),
                Island::Pill | Island::Status | Island::Apps => {}
            }
            v.extend([None, i(g::HIDE, "Remove from the bar", Act::Set(Rc::new(move |c| c.bar.order.retain(|x| *x != what)))), i(g::APPS, "What is on the bar", Act::Open(What::Settings(Page::Bar)))]);
        }
        Part::Weather => {
            let warm = st.cfg.weather.units == Units::Celsius;
            let to = if warm { Units::Fahrenheit } else { Units::Celsius };
            v.extend([
                i(g::SUN, if warm { "Show in °F" } else { "Show in °C" }, Act::Set(Rc::new(move |c| c.weather.units = to))),
                i(g::PLACE, "Weather settings", Act::Open(What::Settings(Page::Feeds))),
            ]);
        }
        Part::Tray => v.extend([i(g::HIDE, "Remove from the bar", Act::Set(Rc::new(|c| c.bar.tray = false))), i(g::APPS, "What is on the bar", Act::Open(What::Settings(Page::Bar)))]),
        Part::Language => {
            v.extend(st.layouts.iter().map(|l| i(if l.id == st.layout { g::CHECK } else { g::KEYBOARD }, &l.name, Act::Language(l.id))));
            v.extend([
                None,
                url(g::SETTINGS, "Language settings", "ms-settings:regionlanguage"),
                i(g::HIDE, "Remove from the bar", Act::Set(Rc::new(|c| c.bar.language = false))),
                i(g::APPS, "What is on the bar", Act::Open(What::Settings(Page::Bar))),
            ]);
        }
        Part::Quick => {
            v.extend(wifi());
            v.extend(bluetooth());
            v.extend([mute(), None, url(g::SETTINGS, "Windows settings", "ms-settings:")]);
        }
        Part::Wifi => {
            v.extend(wifi());
            v.extend(deck(DeckApp::Net, g::SHIELD));
            v.push(url(g::SETTINGS, "Network settings", "ms-settings:network"));
        }
        Part::Bluetooth => {
            v.extend(bluetooth());
            v.push(url(g::SETTINGS, "Bluetooth settings", "ms-settings:bluetooth"));
        }
        Part::Sound => v.extend([mute(), url(g::SPEAKER, "Volume mixer", "ms-settings:apps-volume"), url(g::SETTINGS, "Sound settings", "ms-settings:sound")]),
        Part::Energy => {
            v.extend(deck(DeckApp::Sense, g::HEART));
            v.push(url(g::SETTINGS, "Power settings", "ms-settings:powersleep"));
        }
        Part::Screen => v.extend([url(g::NIGHT, "Night light settings", "ms-settings:nightlight"), url(g::SETTINGS, "Display settings", "ms-settings:display")]),
        Part::Look => v.extend([page(Page::Look), url(g::BRUSH, "Personalisation", "ms-settings:personalization")]),
        Part::Notes => {
            if st.unread() > 0 {
                v.push(i(g::DELETE, "Clear everything", Act::NotesClear(false)));
            }
            if st.waiting() > 0 {
                v.push(i(g::CLOCK, &format!("Bring back snoozed ({})", st.waiting()), Act::BringBack));
            }
            let quiet = st.cfg.alerts.do_not_disturb;
            v.extend([
                i(g::BELL, if quiet { "Allow notifications" } else { "Do not disturb" }, Act::Set(Rc::new(|c| c.alerts.do_not_disturb ^= true))),
                None,
                page(Page::Alerts),
                url(g::WINDOW, "Windows settings", "ms-settings:notifications"),
            ]);
        }
        Part::Clock => {
            let h24 = st.h24();
            let to = if h24 { Clock::H12 } else { Clock::H24 };
            v.extend(deck(DeckApp::Plan, g::TODO));
            v.extend([
                i(g::CLOCK, if h24 { "Show 12 hours" } else { "Show 24 hours" }, Act::Set(Rc::new(move |c| c.general.clock = to))),
                url(g::SETTINGS, "Date and time", "ms-settings:dateandtime"),
                i(g::CALENDAR, "Calendars", Act::Open(What::Settings(Page::Feeds))),
            ]);
        }
        Part::Home => {
            v.extend(deck(DeckApp::Plan, g::TODO));
            v.extend(deck(DeckApp::Chat, g::CODE));
            v.push(page(Page::Home));
        }
        Part::Music => {
            use bardeck_platform::media::Cmd;
            if let Some(t) = &st.track {
                v.push(i(if t.playing { g::PAUSE } else { g::PLAY }, if t.playing { "Pause" } else { "Play" }, Act::Media(Cmd::Toggle)));
                if t.can_next {
                    v.push(i(g::NEXT, "Next", Act::Media(Cmd::Next)));
                }
                if t.can_prev {
                    v.push(i(g::PREV, "Previous", Act::Media(Cmd::Prev)));
                }
                if t.sources > 1 {
                    v.push(i(g::CAST, "Another player", Act::Media(Cmd::Other)));
                }
                v.push(None);
            }
            v.extend(deck(DeckApp::Music, g::SONG));
            v.push(page(Page::Home));
        }
        Part::Timer => {
            match &st.timer {
                Some(t) => {
                    let (glyph, label) = if t.paused.is_some() { (g::PLAY, "Resume") } else { (g::PAUSE, "Pause") };
                    v.extend([i(glyph, label, Act::TimerPause), i(g::CLOSE, "End", Act::TimerStop)]);
                }
                None => {
                    v.extend([5, 15, 30].map(|n| i(g::TIMER, &format!("{n} min"), Act::Timer(n * 60))));
                    v.push(i(g::FOCUS, "Focus", Act::Focus));
                }
            }
            v.extend([None, page(Page::Home)]);
        }
        Part::Stash => {
            v.push(i(g::STASH, "Show everything", Act::Open(What::Clips)));
            if !st.stash.items.is_empty() {
                v.push(i(g::DELETE, "Clear everything", Act::StashClear));
            }
            v.extend([None, page(Page::Privacy)]);
        }
        Part::Search => v.push(page(Page::Search)),
    }
    v
}
fn items(st: &State, m: &Menu) -> Vec<Option<Item>> {
    let i = |glyph, label: &str, act| Some(Item { glyph, label: label.into(), act, bad: false, key: None });
    let bad = |glyph, label: &str, act| Some(Item { glyph, label: label.into(), act, bad: true, key: None });
    match m {
        Menu::App(id) => {
            let t = st.tasks.iter().find(|t| t.id == *id);
            let open = t.is_some_and(|t| !t.windows.is_empty());
            let game = id.starts_with("steam:");
            let mut v = vec![i(QUESTION, &st.app_name(id), Act::None)];
            for group in &st.jumps {
                v.push(i(HEAD, &group.name, Act::None));
                v.extend(group.jumps.iter().map(|j| {
                    use bardeck_core::jumps::To;
                    let glyph = match &j.to {
                        To::File(p) if std::path::Path::new(p).extension().is_some() => g::FILE,
                        To::File(_) => g::FOLDER,
                        _ => g::BOLT,
                    };
                    i(glyph, &j.title, Act::Jump(id.clone(), j.to.clone()))
                }));
            }
            if !st.jumps.is_empty() {
                v.push(None);
            }
            // Many apps list that themselves, and then it is one that keeps to its profile.
            let has = st.jumps.iter().flat_map(|g| &g.jumps).any(|j| j.title.eq_ignore_ascii_case("New window"));
            if open && !game && !has {
                v.push(i(g::ADD, "New window", Act::NewWindow(id.clone())));
            }
            if !open {
                v.push(i(g::WINDOW, "Open", Act::Launch(id.clone())));
            }
            if !game {
                v.push(i(g::SHIELD, "Run as administrator", Act::Admin(id.clone())));
            }
            v.extend(search::place(st, id).map(|(glyph, label, act)| i(glyph, label, act)));
            if t.is_some_and(|t| t.windows.len() > 1) {
                // The way to them without a mouse to hover with.
                v.push(i(g::APPS, "All windows", Act::Windows(id.clone())));
            }
            v.push(None);
            v.push(if t.is_some_and(|t| t.pinned) { i(g::UNPIN, "Unpin from the bar", Act::Unpin(id.clone())) } else { i(g::PIN, "Pin to the bar", Act::Pin(id.clone())) });
            v.push(if st.cfg.bar.icons.contains_key(id) { i(g::RESTART, "Original icon", Act::ResetIcon(id.clone())) } else { i(g::PICTURE, "Change icon…", Act::ChooseIcon(id.clone())) });
            v.push(i(g::HIDE, "Hide from the bar", Act::HideApp(id.clone())));
            if open {
                v.push(None);
                let many = t.is_some_and(|t| t.windows.len() > 1);
                v.push(i(g::CLOSE, if many { "Close all windows" } else { "Close" }, Act::CloseApp(id.clone())));
                // Explorer is also the desktop.
                if !id.eq_ignore_ascii_case(bardeck_core::tasks::EXPLORER) {
                    v.push(bad(g::STOP, "End task", Act::EndTask(id.clone())));
                }
            }
            v
        }
        Menu::StartApp(id) => {
            let [run, pins, gone] = search::with_app(st, id);
            let mut v = vec![i(QUESTION, &st.app_name(id), Act::None), i(g::WINDOW, "Open", Act::Launch(id.clone()))];
            v.extend(run.into_iter().map(|(glyph, label, act)| i(glyph, label, act)));
            v.push(None);
            v.extend(pins.into_iter().map(|(glyph, label, act)| i(glyph, label, act)));
            if !gone.is_empty() {
                v.push(None);
                v.extend(gone.into_iter().map(|(glyph, label, act)| bad(glyph, label, act)));
            }
            v
        }
        Menu::Uninstall(id) => {
            // The question comes first, right under the pointer, so a second click hits nothing.
            let first = Item { glyph: QUESTION, label: question(st, id), act: Act::None, bad: false, key: None };
            vec![Some(first), None, bad(g::DELETE, "Uninstall", Act::Uninstall(id.clone())), i(g::CLOSE, "Cancel", Act::None)]
        }
        Menu::File(path) => {
            let mut v = vec![i(g::WINDOW, "Open", Act::Url(path.clone())), i(g::FOLDER, "Show in folder", Act::Reveal(path.clone())), i(g::COPY, "Copy the path", Act::Copy(path.clone()))];
            v.extend(search::with_file(st, path, std::path::Path::new(path).is_dir()).into_iter().map(|(glyph, label, act)| i(glyph, label, act)));
            v
        }
        Menu::Bar => {
            let mut v = vec![
                i(g::SETTINGS, "Settings", Act::Open(What::Settings(st.page))),
                i(g::APPS, "What is on the bar", Act::Open(What::Settings(Page::Bar))),
                None,
                i(g::SPEED, "Task Manager", Act::Url("taskmgr.exe".into())),
                i(g::RESTART, "Restart Explorer", Act::RestartExplorer),
                None,
                i(g::CLOSE, "Quit", Act::Quit),
            ];
            if st.cfg.general.groups {
                v.insert(2, i(g::WINDOW, "Window groups", Act::Open(What::Groups)));
            }
            v
        }
        Menu::Window(h) => {
            let Some(w) = st.wins.iter().find(|w| w.hwnd == *h) else { return vec![i(QUESTION, "It is closed", Act::None)] };
            use bardeck_platform::desktops::Cmd;
            let mut v = vec![i(QUESTION, &w.title, Act::None), i(g::WINDOW, "Open", Act::Window(*h))];
            let others = st.desktops.all.iter().enumerate().filter(|(n, _)| *n != st.desktops.at);
            v.extend(others.map(|(_, d)| i(g::SCREEN, &format!("Move to {}", d.name), Act::Desktop(Cmd::Send(*h, d.id)))));
            v.extend([None, i(g::CLOSE, "Close", Act::CloseWindow(*h))]);
            v
        }
        Menu::Desktop(id) => {
            use bardeck_platform::desktops::Cmd;
            let mut v = vec![i(g::SCREEN, "Go there", Act::Desktop(Cmd::Go(*id))), i(g::EDIT, "Rename", Act::DesktopName(Some(*id)))];
            if st.desktops.all.len() > 1 {
                v.push(i(g::CLOSE, "Remove", Act::Desktop(Cmd::Remove(*id))));
            }
            v
        }
        Menu::Power => {
            let mut v = vec![
                i(g::LOCK, "Lock", Act::Session(Session::Lock)),
                i(g::MOON, "Sleep", Act::Session(Session::Sleep)),
                i(g::SIGN_OUT, "Sign out", Act::Session(Session::SignOut)),
                None,
                i(g::RESTART, if st.update { "Restart and finish the update" } else { "Restart" }, Act::Session(Session::Restart)),
                i(g::POWER, "Shut down", Act::Session(Session::ShutDown)),
            ];
            if bardeck_platform::util::session::can_hibernate() {
                v.insert(2, i(g::DISK, "Hibernate", Act::Session(Session::Hibernate)));
            }
            v
        }
        Menu::Gadget(what) => {
            let what = *what;
            let mut v = vec![];
            if what == Gadget::Bin {
                v.extend([i(g::WINDOW, "Open", Act::Url("shell:RecycleBinFolder".into())), bad(g::DELETE, "Empty the Recycle Bin", Act::EmptyBin), None]);
            }
            let locked = st.cfg.desk.locked;
            v.extend([
                i(if locked { g::UNPIN } else { g::PIN }, if locked { "Allow moving" } else { "Keep in place" }, Act::Set(Rc::new(|c| c.desk.locked ^= true))),
                i(g::HIDE, "Remove from the desktop", Act::Set(Rc::new(move |c| c.desk.show.retain(|x| *x != what)))),
                None,
                i(g::SETTINGS, "Settings", Act::Open(What::Settings(Page::Desktop))),
            ]);
            v
        }
        Menu::Leave => {
            let key = |a: &Act| match a {
                Act::Session(Session::Lock) => Some('l'),
                Act::Session(Session::Sleep) => Some('s'),
                Act::Session(Session::Hibernate) => Some('h'),
                Act::Session(Session::SignOut) => Some('i'),
                Act::Session(Session::Restart) => Some('r'),
                Act::Session(Session::ShutDown) => Some('u'),
                _ => None,
            };
            items(st, &Menu::Power).into_iter().map(|i| i.map(|i| Item { key: key(&i.act), ..i })).collect()
        }
        Menu::Start => {
            // The rest of what the menu of the bar has is among the tools of Windows.
            let own = [
                i(g::SETTINGS, "BarDeck settings", Act::Open(What::Settings(st.page))),
                i(g::APPS, "What is on the bar", Act::Open(What::Settings(Page::Bar))),
                i(g::RESTART, "Restart Explorer", Act::RestartExplorer),
                i(g::CLOSE, "Quit BarDeck", Act::Quit),
                None,
            ];
            let groups = st.cfg.general.groups.then(|| i(g::WINDOW, "Window groups", Act::Open(What::Groups)));
            groups.into_iter().chain(own).chain(system(st)).collect()
        }
        Menu::Part(p) => part(st, *p),
        Menu::Note(id) => {
            let Some(n) = st.note(*id) else { return part(st, Part::Notes) };
            let mut v = vec![i(g::CLOSE, "Dismiss", Act::NoteDismiss(*id))];
            if !n.aumid.is_empty() || n.link.is_some() {
                v.insert(0, i(g::WINDOW, "Open", Act::NoteOpen(*id)));
            }
            if !n.aumid.is_empty() {
                let (who, quiet) = (n.aumid.clone(), st.cfg.alerts.muted.contains(&n.aumid));
                let change = move |c: &mut Config| {
                    c.alerts.muted.retain(|x| *x != who);
                    if !quiet {
                        c.alerts.muted.push(who.clone());
                    }
                };
                v.push(i(g::BELL, &if quiet { "Unmute {}" } else { "Mute {}" }.replace("{}", &n.app), Act::Set(Rc::new(change))));
            }
            if let Some(app) = State::through_name(n).filter(|_| st.cfg.alerts.let_through) {
                let named = n.phone.as_ref().map_or(&n.app, |p| &p.app);
                // Who wrote it is known only of a message.
                let person = !n.title.is_empty() && n.phone.as_ref().map_or(n.face.is_some(), |p| p.reply);
                for (who, name) in [Some((None, named)), person.then(|| (Some(n.title.clone()), &n.title))].into_iter().flatten() {
                    let glyph = if who.is_some() { g::PERSON } else { g::BELL };
                    let t = Through { app: app.clone(), who };
                    let on = st.cfg.alerts.through.contains(&t);
                    let label = if on { "Stop letting {} through" } else { "Always let {} through" }.replace("{}", name);
                    let change = move |c: &mut Config| {
                        c.alerts.through.retain(|x| *x != t);
                        if !on {
                            c.alerts.through.push(t.clone());
                        }
                    };
                    v.push(i(glyph, &label, Act::Set(Rc::new(change))));
                }
            }
            for (b, name) in st.buttons(n).iter().rev() {
                v.insert(0, i(g::PHONE, name, Act::Press(*id, *b)));
            }
            if let Some((glyph, label, act)) = super::deck::answer(st, n) {
                v.insert(0, i(glyph, &label, act));
            }
            if st.cfg.alerts.snooze && st.notes.iter().any(|n| n.id == *id) {
                v.push(None);
                v.extend([Wait::Minutes(10), Wait::Minutes(60), Wait::Tomorrow].map(|w| i(g::CLOCK, &format!("Remind me {}", w.words()), Act::Snooze(*id, w))));
            }
            v.push(None);
            v.extend(part(st, if st.of_phone(n) { Part::Island(Island::Phone) } else { Part::Notes }));
            v
        }
        // These have a view of their own.
        Menu::Native(_) => vec![],
        Menu::Tray(pid) => vec![bad(g::STOP, "End task", Act::EndProcess(*pid))],
        Menu::Stash(id) => {
            let Some(x) = st.stash.items.iter().find(|i| i.id == *id) else { return vec![] };
            let mut v = vec![
                i(g::PASTE, "Paste", Act::Paste(*id)),
                i(g::COPY, "Copy", Act::StashCopy(*id)),
                i(if x.pinned { g::UNPIN } else { g::PIN }, if x.pinned { "Unpin" } else { "Keep" }, Act::StashPin(*id)),
                None,
            ];
            match &x.kind {
                StashKind::Files(f) => {
                    if let Some(f) = f.first() {
                        v.push(i(g::WINDOW, "Open", Act::Url(f.clone())));
                        v.push(i(g::FOLDER, "Show in folder", Act::Reveal(f.clone())));
                        v.extend(search::with_file(st, f, std::path::Path::new(f).is_dir()).into_iter().map(|(glyph, label, act)| i(glyph, label, act)));
                    }
                }
                StashKind::Text(_) if x.link().is_some() => v.extend(x.link().map(|l| i(g::GLOBE, "Open link", Act::Url(l.into())))),
                StashKind::Image(p) => {
                    v.extend([
                        i(g::WINDOW, "Open", Act::Url(p.clone())),
                        i(g::EDIT, "Draw on it", Act::Edit(p.clone())),
                        i(g::TEXT, "Copy the text in it", Act::ReadPicture(p.clone())),
                        i(g::FOLDER, "Show in folder", Act::Reveal(p.clone())),
                    ]);
                    v.extend(search::to_phone(st, p).map(|(glyph, label, act)| i(glyph, label, act)));
                }
                _ => {}
            }
            if v.last().is_some_and(|l| l.is_some()) {
                v.push(None);
            }
            v.push(bad(g::DELETE, "Delete", Act::StashDelete(*id)));
            v
        }
    }
}

pub fn size(st: &State, sh: &Shared, m: &Menu) -> (f32, f32) {
    let v = items(st, m);
    let w = v.iter().flatten().map(|i| sh.measure(&i.label, 13.0, if i.glyph == QUESTION { 600 } else { 400 }, None).0 - if matches!(i.glyph, QUESTION | HEAD) { 28.0 } else { 0.0 });
    let w = w.fold(120.0, f32::max).min(320.0);
    (w.ceil() + if *m == Menu::Start { 84.0 } else { 68.0 }, v.iter().map(|i| if i.is_some() { row(m) } else { GAP }).sum::<f32>() + 14.0)
}

pub fn draw(ui: &mut Ui, m: &Menu) {
    let c = ui.c;
    let mut a = ui.p.area().inset(7.0, 7.0);
    for i in items(ui.st, m) {
        let Some(i) = i else {
            let r = a.cut_top(GAP);
            ui.p.fill(rect(r.x + 8.0, r.cy() - 0.5, r.w - 16.0, 1.0), 0.0, c.line);
            continue;
        };
        let r = a.cut_top(row(m));
        if i.glyph == QUESTION {
            ui.text(&i.label, r.inset(11.0, 0.0), 13.0, 600, c.text);
            continue;
        }
        if i.glyph == HEAD {
            ui.text(&i.label, r.inset(11.0, 0.0), 11.5, 600, c.faint);
            continue;
        }
        let more = has_more(&i.act);
        if more && ui.st.sub {
            ui.p.fill(r, 8.0, c.text.alpha(0.08));
        }
        ui.spot(r, &i.label, 8.0, i.act);
        let mut q = r.inset(11.0, 0.0);
        let col = if i.bad { c.bad } else { c.text };
        ui.p.icon(i.glyph, q.cut_left(16.0), 14.0, if i.bad { c.bad } else { c.dim });
        q.cut_left(12.0);
        if more {
            ui.p.icon(g::RIGHT, q.cut_right(12.0), 10.0, c.dim);
        }
        ui.text(&i.label, q, 13.0, 400, col);
        let letter = i.key.and_then(|k| i.label.char_indices().find(|(_, x)| x.to_lowercase().eq([k])));
        if let Some((at, x)) = letter {
            let end = ui.p.measure(&i.label[..at + x.len_utf8()], 13.0, 400);
            let w = ui.p.measure(x.encode_utf8(&mut [0; 4]), 13.0, 400);
            ui.p.fill(rect(q.x + end - w, q.cy() + 7.5, w, 1.0), 0.0, col.alpha(0.55));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn everything_on_the_bar_has_a_menu_of_its_own() {
        let look = bardeck_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true };
        let st = State::new(Default::default(), look);
        let mut all = vec![Menu::Bar, Menu::Start, Menu::Power, Menu::Leave, Menu::Note(7)];
        all.extend(Island::ALL.iter().filter_map(|i| about(&st, &What::Island(*i))));
        all.extend([What::Weather, What::Home, What::Start, What::Clips, What::Quick(Quick::Sound)].iter().filter_map(|w| about(&st, w)));
        assert_eq!(all.len(), 5 + Island::ALL.len() + 5);
        for m in all {
            let v = items(&st, &m);
            assert!(v.iter().flatten().count() > 0, "{m:?}");
            // Lines only between things.
            assert!(v[0].is_some() && v.last().unwrap().is_some() && !v.windows(2).any(|w| w[0].is_none() && w[1].is_none()), "{m:?}");
        }
        assert_eq!(about(&st, &What::Settings(Page::General)), None);
    }
    #[test]
    fn letters_choose_one_thing_each() {
        let look = bardeck_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true };
        let mut st = State::new(Default::default(), look);
        st.apps = vec![bardeck_platform::apps::App { id: "Microsoft.WindowsTerminal_8wekyb3d8bbwe!App".into(), name: "Terminal".into(), ..Default::default() }];
        for (m, n) in [(Menu::Start, 18), (Menu::Leave, 5 + bardeck_platform::util::session::can_hibernate() as usize)] {
            let all: Vec<_> = items(&st, &m).into_iter().flatten().collect();
            let mut keys: Vec<char> = all.iter().filter_map(|i| i.key).collect();
            assert!(all.iter().all(|i| i.key.is_none_or(|k| i.label.to_lowercase().contains(k))), "{m:?}");
            keys.sort_unstable();
            keys.dedup();
            assert_eq!(keys.len(), n, "{m:?}");
        }
        assert!(matches!(by_letter(&st, &Menu::Start, 'U'), Some(Act::Open(What::Menu(Menu::Leave)))));
        assert!(matches!(by_letter(&st, &Menu::Start, 'a'), Some(Act::Admin(_))));
        // Over Start letters are for the search, so its power menu has none.
        assert!(by_letter(&st, &Menu::Power, 's').is_none() && by_letter(&st, &Menu::Start, 'q').is_none());
    }
}
