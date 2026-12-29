//! What typing in Start finds.
use crate::state::*;
use crate::ui::g;
use bardeck_core::config::DeckApp;
use bardeck_core::deck::{self, Verb};
use bardeck_core::removal::Remove;
use bardeck_core::{calc, quickadd, search};

/// Pages of Windows settings people look for, with words they might type.
const PAGES: &[(&str, &str, char, &str)] = &[
    ("Display", "ms-settings:display", g::SCREEN, "screen resolution, brightness, monitor, refresh rate, scaling"),
    ("Sound", "ms-settings:sound", g::SPEAKER, "volume, audio"),
    ("Bluetooth and devices", "ms-settings:bluetooth", g::BLUETOOTH, ""),
    ("Wi-Fi", "ms-settings:network-wifi", g::WIFI[4], ""),
    ("Network and internet", "ms-settings:network", g::NETWORK, "vpn"),
    ("Wallpaper", "ms-settings:personalization-background", g::PICTURE, "desktop background"),
    ("Colours", "ms-settings:personalization-colors", g::BRUSH, "dark mode, colors, theme"),
    ("Installed apps", "ms-settings:appsfeatures", g::APPS, "uninstall apps"),
    ("Default apps", "ms-settings:defaultapps", g::APPS, "default browser"),
    ("Startup apps", "ms-settings:startupapps", g::APPS, ""),
    ("Windows Update", "ms-settings:windowsupdate", g::RESTART, ""),
    ("Power and sleep", "ms-settings:powersleep", g::POWER, "screen timeout, battery"),
    ("Storage", "ms-settings:storagesense", g::DISK, ""),
    ("Mouse", "ms-settings:mousetouchpad", g::SETTINGS, ""),
    ("Keyboard", "ms-settings:easeofaccess-keyboard", g::KEYBOARD, ""),
    ("Language and region", "ms-settings:regionlanguage", g::GLOBE, "keyboard layout"),
    ("Date and time", "ms-settings:dateandtime", g::CLOCK, "time zone"),
    ("Printers and scanners", "ms-settings:printers", g::FILE, ""),
    ("Accounts", "ms-settings:yourinfo", g::PERSON, ""),
    ("Privacy and security", "ms-settings:privacy", g::SHIELD, ""),
    ("Windows Security", "windowsdefender:", g::SHIELD, ""),
    ("Night light", "ms-settings:nightlight", g::NIGHT, ""),
    ("Taskbar", "ms-settings:taskbar", g::APPS, ""),
    ("About this PC", "ms-settings:about", g::INFO, "pc specs, rename pc"),
];
/// The same for the Control Panel and the tools that belong to Windows, by the name of their file.
const PANELS: &[(&str, &str, char, &str)] = &[
    ("Power plan", "powercfg.cpl", g::POWER, "power options, high performance, battery plan, energy plan"),
    ("Control Panel", "control.exe", g::SETTINGS, ""),
    ("Programs and Features", "appwiz.cpl", g::APPS, "uninstall a program, add or remove programs"),
    ("Windows features", "OptionalFeatures.exe", g::APPS, "turn windows features on or off, optional features"),
    ("Network connections", "ncpa.cpl", g::NETWORK, "network adapters, change adapter settings, ethernet, ip address"),
    ("Playback and recording devices", "mmsys.cpl", g::SPEAKER, "sound control panel, microphone, speakers"),
    ("Mouse properties", "main.cpl", g::SETTINGS, "pointer speed, cursor, double click"),
    ("System properties", "sysdm.cpl", g::INFO, "computer name, system protection, remote desktop"),
    ("Advanced system settings", "SystemPropertiesAdvanced.exe", g::SETTINGS, "environment variables, virtual memory, page file, performance options"),
    ("System Restore", "rstrui.exe", g::RESTART, "restore point"),
    ("Region formats", "intl.cpl", g::GLOBE, "date format, number format, decimal symbol"),
    ("Internet options", "inetcpl.cpl", g::GLOBE, "internet properties, proxy"),
    ("Windows Firewall", "Firewall.cpl", g::SHIELD, "defender firewall, allow an app"),
    ("User Account Control", "UserAccountControlSettings.exe", g::SHIELD, "uac"),
    ("User accounts", "netplwiz.exe", g::PERSON, "automatic sign in, users"),
    ("Game controllers", "joy.cpl", g::SETTINGS, "joystick, gamepad"),
    ("Device Manager", "devmgmt.msc", g::SETTINGS, "drivers, hardware"),
    ("Disk Management", "diskmgmt.msc", g::DISK, "partitions, drive letter, format a drive"),
    ("Disk Cleanup", "cleanmgr.exe", g::DISK, "temporary files, free up space"),
    ("Defragment and optimise drives", "dfrgui.exe", g::DISK, "optimize drives, trim"),
    ("Colour management", "colorcpl.exe", g::BRUSH, "color management, color profile"),
    ("ClearType text", "cttune.exe", g::SCREEN, "font smoothing, blurry text"),
    ("Services", "services.msc", g::SETTINGS, ""),
    ("Event Viewer", "eventvwr.msc", g::INFO, "event log, error log"),
    ("Task Scheduler", "taskschd.msc", g::CLOCK, "scheduled tasks"),
    ("Computer Management", "compmgmt.msc", g::SETTINGS, ""),
    ("Performance Monitor", "perfmon.msc", g::SPEED, ""),
    ("System Configuration", "msconfig.exe", g::SETTINGS, "msconfig, safe mode, boot options"),
    ("Registry Editor", "regedit.exe", g::SETTINGS, ""),
    ("Windows version", "winver.exe", g::INFO, "build number"),
];
/// Other words for apps, by their file or by the start of the name Windows knows them by.
const WORDS: &[(&str, &str)] = &[
    ("cmd.exe", "command line, console, dos prompt, shell"),
    ("powershell.exe", "windows command line, console, shell, pwsh"),
    ("Microsoft.WindowsTerminal_", "windows command line, console, shell, wt"),
    ("Microsoft.Windows.Explorer", "my computer, this pc, my files, folders, explorer.exe"),
    ("Microsoft.Paint_", "mspaint, drawing"),
    ("Microsoft.WindowsNotepad_", "text editor"),
    ("Microsoft.ScreenSketch_", "print screen"),
    ("Microsoft.WindowsAlarms_", "alarm, timer, stopwatch"),
    ("Microsoft.WindowsStore_", "app store"),
    ("Microsoft.SecHealthUI_", "antivirus"),
    ("Microsoft.VisualStudioCode", "vscode, vs code"),
];
/// By the other words for something. Loose matches are for names only, or half of the pages would turn up for any word.
fn words_score(q: &str, words: &str) -> Option<i32> {
    words.split(", ").filter_map(|w| search::score(q, w)).filter(|s| *s >= 400).max().map(|s| s - 20)
}
/// How well a page fits: by its name, by the other words for it, or by its file.
fn page_score(q: &str, name: &'static str, url: &str, words: &str) -> Option<i32> {
    let file = search::file_score(q, url).filter(|_| !url.contains(':'));
    search::score(q, name).max(words_score(q, words)).max(file)
}
/// The same for an app.
fn app_score(q: &str, a: &bardeck_platform::apps::App) -> Option<i32> {
    let is = |k: &str| a.id.starts_with(k) || a.target.rsplit('\\').next().is_some_and(|f| f.eq_ignore_ascii_case(k));
    let words = WORDS.iter().filter(|w| is(w.0)).filter_map(|w| words_score(q, w.1)).max();
    // Every web page that was made an app has the same program.
    let file = search::file_score(q, &a.target).filter(|_| a.target.contains(":\\") && !a.id.contains("._crx_"));
    search::score(q, &a.name).max(words).max(file)
}

fn hit(title: &str, sub: &str, icon: IconRef, kind: &'static str, act: Act, score: i32) -> Hit {
    Hit { title: title.into(), sub: sub.into(), icon, act, kind, more: vec![], score }
}

pub fn app_hit(st: &State, id: &str, score: i32) -> Hit {
    let key = st.cfg.bar.icons.get(id).cloned().unwrap_or(id.into());
    let game = id.starts_with("steam:");
    let mut h = hit(&st.app_name(id), "", IconRef::App(key), if game { "Game" } else { "App" }, Act::Launch(id.into()), score);
    h.more = with_app(st, id).concat();
    h
}
/// Where the program of an app is.
pub fn place(st: &State, id: &str) -> Option<(char, &'static str, Act)> {
    let a = st.app(id);
    let act = match a {
        // A pinned program goes by its path.
        None if id.contains(":\\") => Act::Reveal(id.into()),
        Some(a) if a.target.contains(":\\") => Act::Reveal(a.target.clone()),
        Some(a) if !a.place.is_empty() => Act::Url(a.place.clone()),
        _ => return None,
    };
    Some((g::FOLDER, "Open file location", act))
}
/// What else can be done with an app: to run it, to have it at hand, to be rid of it.
pub fn with_app(st: &State, id: &str) -> [Vec<(char, &'static str, Act)>; 3] {
    let mut run = vec![];
    if !id.starts_with("steam:") {
        run.push((g::SHIELD, "Run as administrator", Act::Admin(id.into())));
    }
    run.extend(place(st, id));
    if let Some((family, _)) = id.split_once('!') {
        run.push((g::SETTINGS, "App settings", Act::Url(format!("ms-settings:appsfeatures-app?{family}"))));
    }
    if let Some(a) = st.app(id).filter(|a| a.target.contains(":\\") && st.deck.exe(DeckApp::Clean).is_some()) {
        run.push((g::SEARCH, "Look up in CleanDeck", Act::Deck(DeckApp::Clean, vec!["--which".into(), a.target.clone()])));
    }
    let mut v = vec![];
    let start = crate::views::start::pinned(st).iter().any(|p| p == id);
    v.push(if start { (g::UNPIN, "Unpin from Start", Act::StartPin(id.into(), false)) } else { (g::PIN, "Pin to Start", Act::StartPin(id.into(), true)) });
    let bar = st.pins().iter().any(|p| p == id);
    v.push(if bar { (g::UNPIN, "Unpin from the bar", Act::Unpin(id.into())) } else { (g::PIN, "Pin to the bar", Act::Pin(id.into())) });
    let gone = match st.app(id).map_or(&Remove::No, |a| &a.remove) {
        Remove::No => vec![],
        // Steam asks by itself, and the list of Windows has a button of its own.
        Remove::Steam(_) => vec![(g::DELETE, "Uninstall…", Act::Uninstall(id.into()))],
        Remove::List => vec![(g::DELETE, "Uninstall…", Act::Url("ms-settings:appsfeatures".into()))],
        Remove::Package(_) | Remove::Entry(_) => vec![(g::DELETE, "Uninstall…", Act::Open(What::Menu(Menu::Uninstall(id.into()))))],
    };
    [run, v, gone]
}
/// After something was pinned or unpinned, with the results still on the screen.
pub fn pins_changed(st: &mut State) {
    let more: Vec<_> = st.results.iter().map(|h| if let Act::Launch(id) = &h.act { Some(with_app(st, id).concat()) } else { None }).collect();
    for (h, more) in st.results.iter_mut().zip(more) {
        h.more = more.unwrap_or(std::mem::take(&mut h.more));
    }
}
type More = (char, &'static str, Act);
pub fn to_phone(st: &State, path: &str) -> Option<More> {
    let there = st.deck.exe(DeckApp::Sync).is_some();
    there.then(|| (g::PHONE, "Send to the phone", Act::Tell(DeckApp::Sync, vec!["--send".into(), path.into()], "Sending to the phone".into())))
}
/// What the other Deck apps can do with a file.
pub fn with_file(st: &State, path: &str, folder: bool) -> Vec<More> {
    const PACKED: [&str; 11] = ["zip", "7z", "rar", "tar", "gz", "tgz", "xz", "bz2", "zst", "iso", "cab"];
    let has = |a| st.deck.exe(a).is_some();
    let mut v = vec![];
    if folder && has(DeckApp::Files) {
        v.push((g::FOLDER, "Open in FileDeck", Act::Deck(DeckApp::Files, vec![path.into()])));
    }
    if folder && has(DeckApp::Disk) {
        v.push((g::DISK, "What takes the space", Act::Deck(DeckApp::Disk, vec![path.into()])));
    }
    if !folder {
        v.extend(to_phone(st, path));
    }
    if has(DeckApp::Pack) {
        let packed = !folder && path.rsplit_once('.').is_some_and(|x| PACKED.iter().any(|p| x.1.eq_ignore_ascii_case(p)));
        let (label, arg) = if packed { ("Extract here", "--extract-here") } else { ("Make a zip of it", "--add-zip") };
        v.push((g::ZIP, label, Act::Deck(DeckApp::Pack, vec![arg.into(), path.into()])));
    }
    v
}
/// What was typed for one of them: `plan buy milk`.
fn told(st: &State, q: &str) -> Vec<Hit> {
    let Some((verb, rest)) = Verb::of(q) else { return vec![] };
    let app = verb.app();
    let icon = |glyph| IconRef::Glyph(glyph);
    let tell = |args: [&str; 3], done: String| Act::Tell(app, args.iter().map(|a| a.to_string()).collect(), done);
    let mut v = vec![];
    match verb {
        Verb::Task | Verb::Note | Verb::Event if st.deck.can(deck::ADD) => {
            let (kind, sub, glyph) = match verb {
                Verb::Note => ("note", "New note in PlanDeck", g::NOTE),
                Verb::Event => ("event", "New event in PlanDeck", g::CALENDAR),
                _ => ("task", "New task in PlanDeck", g::TODO),
            };
            v.push(hit(&bardeck_core::words::capital(rest), sub, icon(glyph), "PlanDeck", tell(["--add", kind, rest], format!("Added: {rest}")), 985));
        }
        Verb::Play => v.extend(deck::find(&st.deck.songs, rest, 6, |s| vec![s.title.clone(), s.artist.clone()]).into_iter().map(|(s, n)| song(s, 900 + n / 20))),
        Verb::Ask if st.deck.can(deck::ASK) => {
            v.push(hit(rest, "Ask ChatDeck", icon(g::CODE), "ChatDeck", Act::Deck(app, vec!["--ask".into(), rest.into()]), 985));
        }
        Verb::Call if st.deck.can(deck::DIAL) => {
            v.extend(deck::find(&st.deck.contacts, rest, 6, |c| vec![c.name.clone(), c.number.replace(' ', "")]).into_iter().map(|(c, n)| person(c, 900 + n / 20)));
            let number: String = rest.chars().filter(|c| !matches!(c, ' ' | '-' | '(' | ')')).collect();
            if number.len() >= 3 && number.strip_prefix('+').unwrap_or(&number).bytes().all(|b| b.is_ascii_digit()) {
                v.push(hit(rest, "Call with the phone", icon(g::CALL), "Phone", crate::views::deck::dial(rest, &number), 890));
            }
        }
        Verb::Wake => {
            let all = deck::find(&st.deck.devices, rest, 6, |d| vec![d.name.clone()]);
            v.extend(all.into_iter().map(|(d, n)| hit(&format!("Wake {}", d.name), &d.mac, icon(g::POWER), "NetDeck", Act::Wake(d.name.clone(), d.mac.clone()), 900 + n / 20)));
        }
        Verb::Switch if st.deck.can(deck::SWITCH) => {
            let to = [("turn on", Some(true)), ("turn off", Some(false))].iter().find(|x| q.to_ascii_lowercase().starts_with(x.0)).and_then(|x| x.1);
            v.extend(deck::find(&st.deck.switches, rest, 6, |s| vec![s.name.clone()]).into_iter().map(|(s, n)| switch(s, to.unwrap_or(!s.on), 900 + n / 20)));
        }
        _ => {}
    }
    v
}
fn song(s: &deck::Song, score: i32) -> Hit {
    hit(&s.title, &s.artist, IconRef::Glyph(g::SONG), "Song", Act::Deck(DeckApp::Music, vec![s.file.clone()]), score)
}
fn person(c: &deck::Contact, score: i32) -> Hit {
    let mut h = hit(&c.name, &c.number, IconRef::Glyph(g::CALL), "Call", crate::views::deck::dial(&c.name, &c.number), score);
    h.more = vec![(g::COPY, "Copy the number", Act::Copy(c.number.clone()))];
    h
}
fn switch(s: &deck::Switch, on: bool, score: i32) -> Hit {
    let (title, to) = if on { (format!("Turn on {}", s.name), "on") } else { (format!("Turn off {}", s.name), "off") };
    let done = format!("{} is {to}", s.name);
    hit(&title, "", IconRef::Glyph(g::LAMP), "HomeDeck", Act::Tell(DeckApp::Home, vec!["--switch".into(), s.id.clone(), to.into()], done), score)
}
/// What they know that fits, without having been asked for by name. A few of each, below the apps.
fn known(st: &State, q: &str) -> Vec<Hit> {
    if q.chars().count() < 3 {
        return vec![];
    }
    const FEW: usize = 3;
    // Something in the middle of a word is no reason to turn up here.
    let good = |s: i32| s >= 400;
    let d = &st.deck;
    let mut v = vec![];
    for (x, s) in deck::find(&d.games, q, FEW, |x| vec![x.name.clone()]) {
        // Those of Steam are among the apps.
        if !st.apps.iter().any(|a| a.name.eq_ignore_ascii_case(&x.name)) {
            v.push(hit(&x.name, &x.source, IconRef::Glyph(g::GAME), "Game", Act::Url(x.target.clone()), s - 10));
        }
    }
    v.extend(deck::find(&d.songs, q, FEW, |s| vec![s.title.clone(), s.artist.clone()]).into_iter().filter(|x| good(x.1)).map(|(x, s)| song(x, s - 90)));
    if d.can(deck::DIAL) {
        v.extend(deck::find(&d.contacts, q, FEW, |c| vec![c.name.clone()]).into_iter().filter(|x| good(x.1)).map(|(c, s)| person(c, s - 60)));
    }
    if d.can(deck::SWITCH) {
        v.extend(deck::find(&d.switches, q, FEW, |x| vec![x.name.clone()]).into_iter().filter(|x| good(x.1)).map(|(x, s)| switch(x, !x.on, s - 50)));
    }
    for (n, s) in deck::find(&d.notes, q, FEW, |n| vec![n.title.clone()]).into_iter().filter(|x| good(x.1)) {
        let mut h = hit(&n.title, "In PlanDeck", IconRef::Glyph(g::NOTE), "Note", Act::Deck(DeckApp::Plan, vec![]), s - 80);
        h.more = vec![(g::COPY, "Copy the note", Act::Copy(n.text.clone()))];
        v.push(h);
    }
    v
}
/// `nth`: they come best first, and stay that way.
pub fn file_hit(st: &State, f: &bardeck_platform::files::Hit, nth: usize) -> Hit {
    let dir = std::path::Path::new(&f.path).parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    let mut h = hit(&f.name, &dir, IconRef::File(f.path.clone()), if f.folder { "Folder" } else { "File" }, Act::Url(f.path.clone()), 60 - nth.min(19) as i32);
    h.more = vec![(g::FOLDER, "Show in folder", Act::Reveal(f.path.clone())), (g::COPY, "Copy the path", Act::Copy(f.path.clone()))];
    h.more.extend(with_file(st, &f.path, f.folder));
    h
}

/// Everything that can be answered at once. Files arrive later, from `file_hit`.
pub fn results(st: &State, query: &str) -> Vec<Hit> {
    let q = query.trim();
    if q.is_empty() {
        return vec![];
    }
    let mut v = vec![];
    if let Some(x) = calc::eval(q, bardeck_platform::util::decimal_comma()) {
        let s = calc::show(x);
        v.push(hit(&s, q, IconRef::Glyph(g::CALC), "Result", Act::Copy(s.replace(' ', "")), 1000));
    }
    let words: Vec<&str> = q.split_whitespace().collect();
    if st.cfg.home.timer && words.len() > 1 && words[0].eq_ignore_ascii_case("timer") {
        if let Some(s) = quickadd::duration(&words[1..].join(" ")) {
            v.push(hit(&format!("Timer {}", bardeck_core::date::exact(s)), "", IconRef::Glyph(g::TIMER), "Command", Act::Timer(s), 990));
        }
    }
    if let Some((name, url)) = search::shortcut(q) {
        v.push(hit(&format!("{}: {}", name, words[1..].join(" ")), "", IconRef::Glyph(g::GLOBE), "Web", Act::Url(url), 950));
    }
    v.extend(told(st, q));
    v.extend(known(st, q));
    if st.cfg.general.groups {
        for x in &st.groups {
            if let Some(s) = search::score(q, &x.name) {
                let sub = bardeck_core::words::plural(x.windows.len() as u64, "window", "windows");
                v.push(hit(&x.name, &sub, IconRef::Glyph(g::WINDOW), "Window group", Act::Group(x.name.clone()), s + 10));
            }
        }
    }
    for a in &st.apps {
        if let Some(s) = app_score(q, a) {
            // Something already open or pinned is more likely to be meant.
            let known = st.tasks.iter().any(|t| t.id == a.id) as i32 * 25;
            v.push(app_hit(st, &a.id, s + known));
        }
    }
    let commands: [(&'static str, char, Act); 29] = [
        ("Settings", g::SETTINGS, Act::Open(What::Settings(Page::General))),
        ("Lock", g::LOCK, Act::Session(Session::Lock)),
        ("Sleep", g::MOON, Act::Session(Session::Sleep)),
        ("Hibernate", g::DISK, Act::Session(Session::Hibernate)),
        ("Restart", g::RESTART, Act::Session(Session::Restart)),
        ("Shut down", g::POWER, Act::Session(Session::ShutDown)),
        ("Sign out", g::SIGN_OUT, Act::Session(Session::SignOut)),
        ("Focus", g::FOCUS, Act::Focus),
        ("Quick settings", g::SETTINGS, Act::Open(What::Quick(Quick::Main))),
        ("Screenshot", g::PICTURE, Act::Snip),
        ("Clipboard", g::STASH, Act::Open(What::Clips)),
        ("Calendar and to-dos", g::CALENDAR, Act::Open(What::Clock)),
        ("Emoji and signs", g::SMILE, Act::Open(What::Emoji)),
        ("Snap the window", g::WINDOW, Act::Open(What::Snap)),
        ("Game", g::GAME, Act::Open(What::Game)),
        ("Voice typing", g::MIC, Act::Open(What::Voice)),
        ("Run a command", g::RIGHT, Act::Open(What::Run)),
        ("Project to a second screen", g::SCREEN, Act::Open(What::Quick(Quick::Project))),
        ("Cast", g::CAST, Act::Open(What::Quick(Quick::Cast))),
        ("Colour picker", g::PICKER, Act::ColorPicker),
        ("Colours picked before", g::BRUSH, Act::Open(What::Colour)),
        ("Task Manager", g::SPEED, Act::Url("taskmgr.exe".into())),
        ("Recycle Bin", g::DELETE, Act::Url("shell:RecycleBinFolder".into())),
        ("Weather", g::SUN, Act::Open(What::Weather)),
        ("Copy text from the screen", g::TEXT, Act::ReadScreen),
        ("Record the screen", g::FILM, Act::Record(false)),
        ("Record a GIF", g::FILM, Act::Record(true)),
        ("Window groups", g::WINDOW, Act::Open(What::Groups)),
        ("Desktop icons", g::MONITOR, Act::Tell(DeckApp::Tidy, vec!["--toggle".into()], String::new())),
    ];
    // Some of the tools of Windows are in the list of apps already.
    let listed = |name: &'static str| st.apps.iter().any(|a| a.name.eq_ignore_ascii_case(name) && app_score(q, a).is_some());
    for (name, glyph, act) in commands {
        let off = match name {
            "Hibernate" => !bardeck_platform::util::session::can_hibernate(),
            "Weather" => st.weather.is_none(),
            "Focus" => !st.cfg.home.timer,
            "Clipboard" => !st.cfg.feeds.clipboard,
            "Colours picked before" => st.colours.is_empty(),
            "Record the screen" | "Record a GIF" => !st.cfg.record.on,
            "Window groups" => !st.cfg.general.groups,
            "Desktop icons" => !st.deck.can(deck::TOGGLE),
            "Task Manager" => listed(name),
            _ => false,
        };
        if off {
            continue;
        }
        if let Some(s) = search::score(q, name) {
            v.push(hit(name, bardeck_core::APP, IconRef::Glyph(glyph), "Command", act, s - 30));
        }
    }
    for (list, sub) in [(PAGES, "Windows settings"), (PANELS, "Control Panel")] {
        for (name, url, glyph, words) in list {
            if let Some(s) = page_score(q, name, url, words).filter(|_| !listed(name)) {
                v.push(hit(name, sub, IconRef::Glyph(*glyph), "Settings", Act::Url(url.to_string()), s - 45));
            }
        }
    }
    for w in &st.wins {
        if q.chars().count() >= 3 {
            if let Some(s) = search::score(q, &w.title).filter(|s| *s > 100) {
                let id = st.owner.get(&w.hwnd).cloned().unwrap_or_default();
                v.push(hit(&w.title, &st.app_name(&id), IconRef::App(id), "Open window", Act::Window(w.hwnd), s - 70));
            }
        }
    }
    if let Some(u) = search::as_url(q) {
        v.push(hit(q, "Open in the browser", IconRef::Glyph(g::GLOBE), "Web", Act::Url(u), 940));
    }
    let e = st.cfg.search.engine;
    v.push(hit(q, &format!("Search with {}", e.name()), IconRef::Glyph(g::GLOBE), "Web", Act::Url(e.url(q)), 40));
    sort(&mut v);
    v
}
pub fn sort(v: &mut [Hit]) {
    v.sort_by(|a, b| b.score.cmp(&a.score).then(a.title.len().cmp(&b.title.len())));
}
/// The results for what is typed now. The files found for a letter less stay until the new ones are here, if they still fit.
pub fn typed(st: &State, query: &str, before: &[Hit]) -> Vec<Hit> {
    let words: Vec<String> = query.split_whitespace().map(bardeck_core::names::plain).collect();
    let fits = |h: &&Hit| {
        let name = bardeck_core::names::plain(&h.title);
        words.iter().all(|w| name.contains(w.as_str()))
    };
    refresh(st, query, &before.iter().filter(fits).cloned().collect::<Vec<_>>())
}
/// Recompute search results after the app list changed, keeping file hits that arrived earlier.
pub fn refresh(st: &State, query: &str, previous: &[Hit]) -> Vec<Hit> {
    let mut v = results(st, query);
    if !v.is_empty() {
        v.extend(previous.iter().filter(|h| matches!(h.icon, IconRef::File(_))).cloned());
        sort(&mut v);
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    fn state() -> State {
        let look = bardeck_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true };
        let mut st = State::new(Default::default(), look);
        st.apps = ["Notepad", "Notion", "Steam", "Calculator"].iter().map(|n| bardeck_platform::apps::App { id: n.to_lowercase(), name: n.to_string(), ..Default::default() }).collect();
        st
    }
    #[test]
    fn the_obvious_answer_comes_first() {
        let st = state();
        let first = |q: &str| results(&st, q)[0].title.clone();
        assert_eq!(first("notep"), "Notepad");
        assert_eq!(first("2+2*3"), "8");
        assert_eq!(first("timer 10"), "Timer 10m");
        assert_eq!(first("yt lofi beats"), "YouTube: lofi beats");
        assert_eq!(first("rust-lang.org"), "rust-lang.org");
        assert_eq!(first("shut"), "Shut down");
        assert_eq!(first("how tall is the eiffel tower"), "how tall is the eiffel tower");
        assert!(results(&st, "  ").is_empty());
    }
    #[test]
    fn the_control_panel_can_be_found() {
        let st = state();
        let first = |q: &str| match &results(&st, q)[0].act {
            Act::Url(u) => u.clone(),
            _ => String::new(),
        };
        for q in ["powerplan", "power plan", "Power Plan", "powerpl", "power options", "poweroptions", "high performance"] {
            assert_eq!(first(q), "powercfg.cpl", "{q}");
        }
        assert_eq!(first("device manager"), "devmgmt.msc");
        assert_eq!(first("devicemanager"), "devmgmt.msc");
        assert_eq!(first("environment variables"), "SystemPropertiesAdvanced.exe");
        assert_eq!(first("wifi"), "ms-settings:network-wifi");
        assert_eq!(first("nightlight"), "ms-settings:nightlight");
        assert!(first("powerplan vs balanced for laptops").starts_with("http"), "a question still goes to the web");
        let mut st = state();
        st.apps.push(bardeck_platform::apps::App { id: "ev".into(), name: "Event Viewer".into(), ..Default::default() });
        assert_eq!(results(&st, "event viewer").iter().filter(|h| h.title == "Event Viewer").count(), 1);
        let windows = std::path::PathBuf::from(std::env::var("SystemRoot").unwrap());
        for p in PANELS {
            assert!(windows.join("System32").join(p.1).exists() || windows.join(p.1).exists(), "{}", p.1);
        }
    }
    #[test]
    fn apps_are_found_by_their_program_and_by_other_words() {
        let mut st = state();
        let app = |id: &str, name: &str, target: &str| bardeck_platform::apps::App { id: id.into(), name: name.into(), target: target.into(), ..Default::default() };
        st.apps.extend([
            app("git", "Git CMD", r"C:\Git\git-cmd.exe"),
            app("cmd", "Command Prompt", r"C:\WINDOWS\system32\cmd.exe"),
            app("vs", "Developer Command Prompt for VS", ""),
            app("Microsoft.WindowsTerminal_8wekyb3d8bbwe!App", "Terminal", ""),
            app("word", "Word", r"C:\Office\WINWORD.EXE"),
            app("tm", "Task Manager", ""),
            app("Brave._crx_abc", "YouTube", r"C:\Brave\chrome_proxy.exe"),
            app("vsi", "Visual Studio Installer", r"C:\VS\setup.exe"),
        ]);
        let titles = |q: &str| results(&st, q).into_iter().map(|h| h.title).collect::<Vec<_>>();
        assert_eq!(titles("cmd")[..2], ["Command Prompt", "Git CMD"]);
        for q in ["command line", "commandline", "console"] {
            assert!(titles(q)[..2].contains(&"Command Prompt".into()) && titles(q)[..2].contains(&"Terminal".into()), "{q}: {:?}", titles(q));
        }
        assert_eq!(titles("command line")[0], "Command Prompt");
        assert_eq!(titles("winword")[0], "Word");
        assert_eq!(titles("devmgmt")[0], "Device Manager");
        assert_eq!(titles("services.msc")[0], "Services");
        assert_eq!(titles("recycle bin")[0], "Recycle Bin");
        assert_eq!(titles("task manager").iter().filter(|t| *t == "Task Manager").count(), 1);
        assert!(!titles("chrome").contains(&"YouTube".into()));
        assert!(!titles("setup").contains(&"Visual Studio Installer".into()));
    }
    fn with_deck() -> State {
        let mut st = state();
        let there = |app: DeckApp| bardeck_platform::deck::Found { app, exe: format!("{}.exe", app.name()).into(), version: [9, 0, 0] };
        st.deck.apps = DeckApp::ALL.iter().map(|a| there(*a)).collect();
        st.deck.songs = std::sync::Arc::new(vec![deck::Song { title: "Around the World".into(), artist: "Daft Punk".into(), file: r"C:\m\a.mp3".into() }]);
        st.deck.contacts = std::sync::Arc::new(vec![deck::Contact { name: "Ada Notley".into(), number: "+30 123".into(), label: String::new() }]);
        st.deck.switches = std::sync::Arc::new(vec![deck::Switch { id: "l".into(), name: "Lamp".into(), on: true }]);
        st.groups = vec![bardeck_core::groups::Group { name: "Work".into(), windows: vec![Default::default()] }];
        st
    }
    #[test]
    fn the_deck_apps_do_as_they_are_told() {
        let st = with_deck();
        let first = |q: &str| match results(&st, q)[0].act.clone() {
            Act::Tell(a, args, _) | Act::Deck(a, args) => format!("{} {}", a.name(), args.join(" ")),
            Act::Group(n) => format!("group {n}"),
            Act::Launch(a) => a,
            _ => String::new(),
        };
        assert_eq!(first("plan buy milk tomorrow"), "PlanDeck --add task buy milk tomorrow");
        assert_eq!(first("event dentist friday 15:00"), "PlanDeck --add event dentist friday 15:00");
        assert_eq!(first("play daft world"), r"MusicDeck C:\m\a.mp3");
        assert_eq!(first("ask why is the sky blue"), "ChatDeck --ask why is the sky blue");
        assert_eq!(first("call ada"), "SyncDeck --dial +30 123");
        assert_eq!(first("call 210 555-01"), "SyncDeck --dial 21055501");
        assert_eq!(first("turn off lamp"), "HomeDeck --switch l off");
        assert_eq!(first("work"), "group Work");
        assert_eq!(first("notepad"), "notepad", "apps stay on top");
    }
    #[test]
    fn what_is_not_there_is_not_offered() {
        let mut st = with_deck();
        let ours = |st: &State, q: &str| results(st, q).iter().any(|h| matches!(h.act, Act::Tell(..) | Act::Deck(..)));
        for a in &mut st.deck.apps {
            a.version = [0, 1, 0];
        }
        for q in ["plan buy milk", "ask why", "call ada", "turn on lamp", "desktop icons"] {
            assert!(!ours(&st, q), "{q}");
        }
        assert!(ours(&st, "play daft"), "that always worked");
        let zip = |st: &State, p: &str| with_file(st, p, false).iter().map(|m| m.1).collect::<Vec<_>>();
        assert_eq!(zip(&st, r"C:\a.ZIP"), ["Send to the phone", "Extract here"]);
        assert_eq!(zip(&st, r"C:\a.txt"), ["Send to the phone", "Make a zip of it"]);
        st.deck = Default::default();
        assert!(zip(&st, r"C:\a.zip").is_empty() && !ours(&st, "play daft"));
    }
    #[test]
    fn pinning_from_the_results_can_be_taken_back() {
        let mut st = state();
        st.results = results(&st, "notep");
        let can = |st: &State, on: bool| st.results[0].more.iter().any(|m| matches!(&m.2, Act::StartPin(id, x) if id == "notepad" && *x == on));
        assert!(can(&st, true) && !can(&st, false));
        st.cfg.bar.start_pins = Some(vec!["notepad".into()]);
        pins_changed(&mut st);
        assert!(can(&st, false) && !can(&st, true));
        assert!(st.results.iter().filter(|h| !matches!(h.act, Act::Launch(_))).all(|h| h.more.is_empty()));
    }
    #[test]
    fn an_app_can_be_found_and_removed() {
        let mut st = state();
        let what = |st: &State, id: &str| with_app(st, id).concat().iter().map(|m| m.1).collect::<Vec<_>>();
        let (at, off) = ("Open file location", "Uninstall…");
        assert!(![at, off].iter().any(|t| what(&st, "notepad").contains(t)));
        (st.apps[0].target, st.apps[0].remove) = (r"C:\Notes\n.exe".into(), Remove::Entry(Default::default()));
        assert!([at, off].iter().all(|t| what(&st, "notepad").contains(t)));
        // Nothing goes without a question.
        assert!(with_app(&st, "notepad")[2].iter().all(|m| matches!(&m.2, Act::Open(What::Menu(Menu::Uninstall(id))) if id == "notepad")));
        (st.apps[1].id, st.apps[1].place) = ("Notion_x!App".into(), r"C:\Apps\Notion".into());
        assert!([at, "App settings"].iter().all(|t| what(&st, "Notion_x!App").contains(t)));
        assert!(what(&st, r"D:\tool.exe").contains(&at));
    }
    #[test]
    fn the_web_is_always_an_option() {
        assert!(results(&state(), "zzzz").iter().any(|h| matches!(&h.act, Act::Url(u) if u.contains("zzzz"))));
    }
    #[test]
    fn refresh_drops_uninstalled_apps_and_keeps_files() {
        let mut st = state();
        let mut prev = results(&st, "notep");
        prev.push(file_hit(&st, &bardeck_platform::files::Hit { name: "notes.txt".into(), path: r"C:\notes.txt".into(), folder: false }, 0));
        st.apps.retain(|a| a.id != "notepad");
        let after = refresh(&st, "notep", &prev);
        assert!(!after.iter().any(|h| matches!(&h.act, Act::Launch(id) if id == "notepad")));
        assert!(after.iter().any(|h| matches!(&h.icon, IconRef::File(p) if p == r"C:\notes.txt")));
    }
}
