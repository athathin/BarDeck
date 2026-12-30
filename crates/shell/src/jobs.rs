//! Work done away from the interface: files, network, pictures. Each job sends its result back.
use crate::state::Deck;
use bardeck_core::agents::Agent;
use bardeck_core::color::Color;
use bardeck_core::config::DeckApp;
use bardeck_core::date::{self, Date};
use bardeck_core::feeds::{self, Town, Weather};
use bardeck_core::gif::{self, Gif};
use bardeck_core::ics::{self, Event};
use bardeck_core::removal::Remove;
use bardeck_core::stash::{is_shot, Picture, StashKind};
use bardeck_core::usage::{self, Plan};
use bardeck_platform as os;
use bardeck_platform::image::Pixels;
use bardeck_platform::util::{data_dir, hwnd, thread, to_local};
use bardeck_platform::Post;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering::SeqCst};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

/// Everything that arrives from other threads.
pub enum Msg {
    /// The screenshot is taken, or not.
    SnipOver,
    /// The picture for a to-do is saved.
    Pasted(Option<String>),
    /// The program of a notification was told of the click on it, by the app and whether it listened.
    Told(String, bool),
    Downloaded(os::downloads::Download),
    Key(os::keys::Key),
    Track(Option<os::media::Track>),
    Levels([f32; os::audio::BANDS]),
    Sound(os::audio::Sound),
    Net(os::net::Net),
    Cast(os::cast::Cast),
    Screens(os::power::Light),
    Pad(bardeck_core::pad::Slide),
    Schemes((Option<os::power::Mode>, Vec<os::power::Plan>)),
    InUse(os::privacy::InUse),
    Notes(os::notify::Event),
    Tray(os::tray::Event),
    Menus(os::menus::Event),
    /// The buttons a program has under the picture of its window.
    Thumbs(os::thumbs::Event),
    Windows(os::wins::Change),
    Stats(os::stats::Stats, Option<Vec<os::stats::Process>>),
    Copied(Copied),
    /// The pointer moves with something dragged out of the stash.
    Dragged,
    /// It has been let go; `true` when somebody took it.
    Taken(bool),
    Icon(String, Option<Pixels>),
    /// The id and the name of an app that is gone, or what went wrong.
    Uninstalled(String, String, Result<(), String>),
    Apps(Vec<os::apps::App>),
    /// Installed apps changed on this computer.
    AppsChanged,
    /// What is pinned to the Windows taskbar.
    Pins(Vec<bardeck_core::tasks::Shortcut>),
    Name(String, String),
    Recent(Vec<(String, String)>),
    Files(String, Vec<os::files::Hit>),
    /// The list of files is up to date.
    Listed,
    Weather(Option<Weather>),
    Towns(Vec<Town>),
    Events(Vec<Event>),
    Github(Vec<(Date, u8, u32)>),
    /// What came of looking for a new version.
    Release(crate::update::Answer),
    /// How much of it is here.
    Fetched(f32),
    /// It is next to the program and has been checked, or why not.
    Brought(Result<(), String>),
    Limits(Vec<Plan>, Found),
    /// The threads of T3 Code, if they could be read.
    Agents(Option<Vec<Agent>>),
    /// A small picture of the desktop, its colour, and blurred ones for glass, by screen.
    Wallpaper(Pixels, Option<Color>, Vec<(isize, Pixels)>),
    Wallpapers(Vec<String>),
    ChosenIcon(String, String),
    /// Colour under the pointer while picking; `true` when it was clicked.
    Picked(Option<(Color, i32, i32, bool)>),
    /// Text from the screen or a picture, or why there is none.
    Read(Result<String, String>),
    Record(os::record::Event),
    /// A screenshot, saved.
    Shot(Result<crate::snip::Shot, String>),
    /// A film of the screen was asked for instead.
    FilmScreen,
    /// A window could not be put where it was to go.
    Unmoved,
    /// What was heard by the listener with that number.
    Voice(u32, os::speech::Heard),
    /// GIFs for the search with that number, the pictures of one of them, and the file of one that was chosen.
    Gifs(u32, Result<Vec<Gif>, String>),
    Film(u32, usize, os::image::Film),
    Gif(u32, Result<String, String>),
    /// Tell the user: a title, and more about it.
    Say(String, String),
    Desktops(os::desktops::Desktops),
    /// A window went to another desktop.
    Moved,
    Air(os::air::Air),
    /// What the other Deck apps have, when something about it is different.
    Deck(Box<Deck>),
    /// Something in the folder of SyncDeck is new.
    DeckChanged,
}

/// A way back to the interface's thread, which it wakes up.
#[derive(Clone)]
pub struct Link {
    tx: Sender<Msg>,
    host: isize,
    woken: Arc<AtomicBool>,
}
impl Link {
    pub fn new(host: isize) -> (Link, Receiver<Msg>) {
        let (tx, rx) = channel();
        (Link { tx, host, woken: Default::default() }, rx)
    }
    pub fn send(&self, m: Msg) {
        let _ = self.tx.send(m);
        // One wake-up is enough for any number of messages.
        if !self.woken.swap(true, SeqCst) {
            unsafe {
                let _ = PostMessageW(Some(hwnd(self.host)), crate::win::WAKE, WPARAM(0), LPARAM(0));
            }
        }
    }
    /// Call before reading the messages.
    pub fn awake(&self) {
        self.woken.store(false, SeqCst);
    }
    pub fn post<T: 'static>(&self, wrap: fn(T) -> Msg) -> Post<T> {
        let me = Mutex::new(self.clone());
        Arc::new(move |v| me.lock().unwrap().send(wrap(v)))
    }
}

/// Loads pictures. Windows takes some 35 ms for one icon of a store app, hence several threads.
pub struct Loader(Sender<String>);
impl Loader {
    pub fn new(link: &Link) -> Loader {
        let (tx, rx) = channel::<String>();
        let rx = Arc::new(Mutex::new(rx));
        for _ in 0..4 {
            let (rx, link) = (rx.clone(), link.clone());
            thread("pictures", move || loop {
                let Ok(key) = rx.lock().unwrap().recv() else { return };
                let p = crate::icons::load(&key);
                link.send(Msg::Icon(key, p));
            });
        }
        Loader(tx)
    }
    pub fn load(&self, key: String) {
        let _ = self.0.send(key);
    }
}

pub struct Copied {
    pub kind: StashKind,
    pub picture: Option<Picture>,
    /// A small version of a screenshot, to show at once.
    pub small: Option<Pixels>,
}

/// Reads what was copied, when told that something was. Programs may take their time to hand it over,
/// and a big picture takes a while to save.
pub fn clips(link: &Link) -> Sender<()> {
    let (tx, rx) = channel::<()>();
    let link = link.clone();
    thread("clipboard", move || {
        let (mut sequence, reader) = (0, os::clipboard::reader());
        while rx.recv().is_ok() {
            // Of several in a row only the last is still there.
            while rx.try_recv().is_ok() {}
            // What we copied ourselves is already where it belongs.
            if os::clipboard::owner() == link.host {
                continue;
            }
            // Asked first: the program may be gone once its picture has been read.
            let from = os::clipboard::owner_program().unwrap_or_default();
            let plain = |kind| Some(Copied { kind, picture: None, small: None });
            let c = os::clipboard::read_changed(reader, &mut sequence).and_then(|c| match c {
                os::clipboard::Clip::Text(t) => plain(StashKind::Text(t)),
                os::clipboard::Clip::Files(f) => plain(StashKind::Files(f)),
                os::clipboard::Clip::Image(p) => keep_picture(&p, None, &from),
                os::clipboard::Clip::Png(b) => keep_picture(&os::image::decode(&b, 0).ok()?, Some(&b), &from),
            });
            if let Some(c) = c {
                link.send(Msg::Copied(c));
            }
        }
    });
    tx
}
/// The longer side of a picture that is looked at closely.
pub const BIG: u32 = 720;
/// A file that can be pasted as a picture.
pub fn is_picture(path: &str) -> bool {
    path.rsplit_once('.').is_some_and(|(_, e)| ["png", "jpg", "jpeg", "gif", "bmp", "webp"].iter().any(|x| e.eq_ignore_ascii_case(x)))
}
/// Where the pictures of to-dos and reminders are. They stay as long as what they belong to.
pub fn note_pictures() -> PathBuf {
    data_dir().join("notes")
}
/// Save a picture for a to-do.
pub fn keep_note_picture(c: os::clipboard::Clip) -> Option<String> {
    use os::clipboard::Clip;
    let dir = note_pictures();
    std::fs::create_dir_all(&dir).ok()?;
    let end = match &c {
        Clip::Files(f) => f.first()?.rsplit_once('.')?.1.to_ascii_lowercase(),
        _ => "png".into(),
    };
    let stamp = date::stamp(os::util::local_now());
    let path = (1..100).map(|n| dir.join(if n == 1 { format!("Picture {stamp}.{end}") } else { format!("Picture {stamp} ({n}).{end}") })).find(|p| !p.exists())?;
    match c {
        Clip::Image(p) => os::image::save_png(&path, &p).ok()?,
        Clip::Png(b) => bardeck_core::store::write_atomic(&path, &b).ok()?,
        Clip::Files(f) => std::fs::copy(f.first()?, &path).ok().map(drop)?,
        Clip::Text(_) => return None,
    }
    Some(path.to_string_lossy().into_owned())
}

/// Save a picture that was copied. It gets a name that says something wherever it is dragged to, in a
/// folder of its own.
pub fn keep_picture(p: &Pixels, png: Option<&[u8]>, from: &str) -> Option<Copied> {
    let shot = is_shot(from, os::keys::since_snip());
    let dir = data_dir().join("stash");
    // The same picture gets the same name, so copying it twice keeps it once.
    let sum = p.bgra.as_chunks::<8>().0.iter().fold(p.w as u64 * 31 + p.h as u64, |h, c| (h.rotate_left(5) ^ u64::from_le_bytes(*c)).wrapping_mul(0x517c_c1b7_2722_0a95));
    let own = dir.join(format!("{sum:016x}"));
    // Versions before 0.4 had no folders.
    let old = own.with_extension("png");
    let there = || std::fs::read_dir(&own).ok()?.flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|e| e == "png"));
    let path = match Some(old).filter(|o| o.exists()).or_else(there) {
        Some(p) => p,
        None => {
            std::fs::create_dir_all(&own).ok()?;
            let what = if shot { "Screenshot" } else { "Picture" };
            let path = own.join(format!("{what} {}.png", date::stamp(os::util::local_now())));
            match png {
                Some(b) => bardeck_core::store::write_atomic(&path, b).ok()?,
                None => os::image::save_png(&path, p).ok()?,
            }
            path
        }
    };
    let k = (BIG as f32 / p.w.max(p.h) as f32).min(1.0);
    Some(Copied {
        picture: Some(Picture { w: p.w, h: p.h, bytes: path.metadata().map_or(0, |m| m.len()), shot }),
        small: shot.then(|| p.shrink((p.w as f32 * k) as u32, (p.h as f32 * k) as u32)),
        kind: StashKind::Image(path.to_string_lossy().into_owned()),
    })
}

#[derive(Clone, Copy)]
pub struct Measure {
    /// The programs that take the most of it.
    pub top: Option<os::stats::By>,
    pub what: os::stats::Wanted,
}
/// Measures the computer when asked.
pub fn stats(link: &Link) -> Sender<Measure> {
    let (tx, rx) = channel::<Measure>();
    let link = link.clone();
    thread("stats", move || {
        let mut s = os::stats::Sampler::default();
        while let Ok(mut what) = rx.recv() {
            while let Ok(t) = rx.try_recv() {
                what = t;
            }
            let now = s.sample(what.what);
            link.send(Msg::Stats(now, what.top.map(|m| s.top(6, m))));
        }
    });
    tx
}

static APPS: Scans = Scans(Mutex::new((false, false, false)));
/// One scan of the apps at a time: whether one is running, whether another was asked for meanwhile, and whether any
/// list was delivered yet. Right after signing in a scan is slow and is asked for again before it is done.
struct Scans(Mutex<(bool, bool, bool)>);
impl Scans {
    /// Whether the caller has to do it. If not, the one that is running goes round again.
    fn begin(&self) -> bool {
        let mut s = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let mine = !s.0;
        (s.0, s.1) = (true, !mine);
        mine
    }
    /// A list is there: whether to deliver it, and whether to make another. An old one is better than none.
    fn end(&self) -> (bool, bool) {
        let mut s = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let again = std::mem::take(&mut s.1);
        let deliver = !again || !s.2;
        s.0 = again;
        s.2 |= deliver;
        (deliver, again)
    }
}
pub fn apps(link: &Link) {
    if !APPS.begin() {
        return;
    }
    let link = link.clone();
    thread("apps", move || loop {
        // Quick to read, so the bar does not wait for the list of apps to have its pins.
        link.send(Msg::Pins(os::apps::taskbar_pins()));
        let mut v = os::apps::installed();
        for g in os::apps::steam() {
            // Keep the Start shortcut and let the manifest supply the game folder.
            if let Some(a) = v.iter_mut().find(|a| bardeck_core::tasks::same_steam_game(&a.id, &a.name, &g.id, &g.name)) {
                if a.id == g.id && a.place.is_empty() {
                    a.place = g.place;
                }
            } else {
                v.push(g);
            }
        }
        v.sort_by_key(|a| a.name.chars().flat_map(|c| bardeck_core::search::fold(c).to_lowercase()).collect::<String>());
        let (deliver, again) = APPS.end();
        if deliver {
            link.send(Msg::Apps(v));
        }
        if !again {
            break;
        }
    });
}
/// Remove an app, and tell when it is gone. An uninstaller asks questions and starts others to do the
/// work, so what counts is the list of Windows. After ten minutes nobody waits any more.
pub fn uninstall(link: &Link, a: os::apps::App) {
    let link = link.clone();
    thread("uninstall", move || {
        let there = || match &a.remove {
            Remove::Entry(e) => os::apps::listed(e),
            Remove::Steam(_) => os::apps::steam().iter().any(|g| g.id == a.id),
            _ => false,
        };
        let done = match os::apps::uninstall(&a.remove) {
            Ok(false) => return,
            Ok(true) => {
                let mut turns = 0;
                while there() {
                    turns += 1;
                    if turns > 300 {
                        return;
                    }
                    std::thread::sleep(Duration::from_secs(2));
                }
                Ok(())
            }
            Err(e) => Err(e),
        };
        link.send(Msg::Uninstalled(a.id, a.name, done));
    });
}
pub fn describe(link: &Link, exe: String) {
    let link = link.clone();
    thread("name", move || {
        let name = os::wins::describe(&exe);
        link.send(Msg::Name(exe, name));
    });
}
pub fn recent(link: &Link) {
    let link = link.clone();
    thread("recent", move || link.send(Msg::Recent(os::apps::recent(6))));
}
pub fn wallpapers(link: &Link) {
    let link = link.clone();
    thread("wallpapers", move || link.send(Msg::Wallpapers(os::wallpaper::choices(60))));
}

static QUERY: AtomicU64 = AtomicU64::new(0);
/// Bring our list of files up to date, or make it.
pub fn names(link: &Link) {
    let link = link.clone();
    thread("names", move || {
        os::names::refresh();
        link.send(Msg::Listed);
    });
}
pub fn files(link: &Link, query: String, own: bool) {
    let link = link.clone();
    let turn = QUERY.fetch_add(1, SeqCst) + 1;
    thread("files", move || {
        const MAX: usize = 8;
        // Something else may be typed in the meantime.
        let current = || QUERY.load(SeqCst) == turn;
        if let Some(hits) = own.then(|| os::names::search(&query, MAX, current)).flatten() {
            if current() {
                link.send(Msg::Files(query, hits));
            }
            return;
        }
        let mut hits = os::files::search(&query, MAX).unwrap_or_default();
        if current() {
            link.send(Msg::Files(query.clone(), hits.clone()));
        }
        if hits.len() < MAX && current() {
            let more = os::files::elsewhere(&query, MAX - hits.len());
            if !more.is_empty() && current() {
                hits.extend(more);
                link.send(Msg::Files(query, hits));
            }
        }
    });
}

pub fn weather(link: &Link, t: &Town) {
    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={:.3}&longitude={:.3}&current=temperature_2m,apparent_temperature,relative_humidity_2m,wind_speed_10m,weather_code,is_day&hourly=temperature_2m,weather_code,precipitation_probability&daily=weather_code,temperature_2m_max,temperature_2m_min&timezone=auto&forecast_days=7",
        t.lat, t.lon
    );
    let link = link.clone();
    thread("weather", move || link.send(Msg::Weather(os::web::get(&url).ok().and_then(|j| feeds::weather(&j)))));
}
pub fn towns(link: &Link, name: &str) {
    let url = format!("https://geocoding-api.open-meteo.com/v1/search?count=6&language=en&name={}", bardeck_core::search::encode(name));
    let link = link.clone();
    thread("towns", move || link.send(Msg::Towns(os::web::get(&url).map(|j| feeds::towns(&j)).unwrap_or_default())));
}
/// The number of the search that counts.
static GIFS: AtomicU32 = AtomicU32::new(0);
pub fn forget_gifs(n: u32) {
    GIFS.store(n, SeqCst);
}
fn service(e: os::Error) -> String {
    match e.code().0 as u32 {
        0x8019_0191 | 0x8019_0193 | 0x8019_0194 => "KLIPY does not know this key".into(),
        0x8019_01ad => "KLIPY was asked too often. Try again in a while".into(),
        _ => e.message(),
    }
}
/// First what there is, then the small pictures of each.
pub fn gifs(link: &Link, n: u32, url: String) {
    /// What was found in the last minutes: the service counts how often it is asked.
    static KEPT: Mutex<Vec<(String, Instant, Vec<Gif>)>> = Mutex::new(vec![]);
    GIFS.store(n, SeqCst);
    let link = link.clone();
    thread("gifs", move || {
        let kept = KEPT.lock().unwrap().iter().find(|k| k.0 == url && k.1.elapsed().as_secs() < 900).map(|k| k.2.clone());
        let found = match kept {
            Some(v) => Ok(v),
            None => os::web::get(&url).map_err(service).and_then(|j| gif::read(&j).ok_or_else(|| "KLIPY does not know this key".into())),
        };
        if let Ok(v) = &found {
            let mut kept = KEPT.lock().unwrap();
            kept.retain(|k| k.0 != url);
            kept.insert(0, (url, Instant::now(), v.clone()));
            kept.truncate(8);
        }
        let all = Arc::new(found.clone().unwrap_or_default());
        link.send(Msg::Gifs(n, found));
        let next = Arc::new(AtomicUsize::new(0));
        for _ in 0..4.min(all.len()) {
            let (all, next, link) = (all.clone(), next.clone(), link.clone());
            thread("gif", move || loop {
                let i = next.fetch_add(1, SeqCst);
                let Some(g) = all.get(i).filter(|_| GIFS.load(SeqCst) == n) else { return };
                if let Ok(f) = os::web::fetch(&g.small).and_then(|b| os::image::film(&b, 200, 20)) {
                    link.send(Msg::Film(n, i, f));
                }
            });
        }
    });
}
/// The large one, as a file that can be handed on. Those from before are cleared away.
pub fn whole_gif(link: &Link, n: u32, g: Gif) {
    let link = link.clone();
    thread("gif", move || {
        let work = || -> Result<String, String> {
            let bytes = os::web::fetch(&g.full).map_err(|e| e.message())?;
            if !bytes.starts_with(b"GIF8") {
                return Err("That was not a picture".into());
            }
            let dir = std::env::temp_dir().join("BarDeck GIFs");
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            for f in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
                let old = f.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|t| t.as_secs() > 3600));
                if old && f.path().extension().is_some_and(|e| e == "gif") {
                    let _ = std::fs::remove_file(f.path());
                }
            }
            let name: String = g.slug.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').take(60).collect();
            let path = dir.join(format!("{}.gif", if name.is_empty() { "gif" } else { &name }));
            std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
            Ok(path.to_string_lossy().into_owned())
        };
        link.send(Msg::Gif(n, work()));
    });
}
/// Calendars from last year to next year; a calendar that cannot be fetched keeps its last copy.
pub fn calendars(link: &Link, urls: Vec<String>) {
    let link = link.clone();
    thread("calendars", move || {
        let today = Date::of(os::util::local_now());
        let dir = data_dir().join("calendars");
        let _ = std::fs::create_dir_all(&dir);
        let mut all = vec![];
        for u in &urls {
            let copy = dir.join(format!("{:016x}.ics", hash(u)));
            let text = match os::web::get(u) {
                Ok(t) if t.contains("BEGIN:VCALENDAR") => {
                    let _ = bardeck_core::store::write_atomic(&copy, t.as_bytes());
                    t
                }
                _ => std::fs::read_to_string(&copy).unwrap_or_default(),
            };
            all.extend(ics::events(&text, today.add(-60), today.add(370), &to_local));
        }
        all.sort_by_key(|e| e.start);
        link.send(Msg::Events(all));
    });
}
fn hash(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
}
pub fn github(link: &Link, user: &str) {
    if user.is_empty() || !user.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return;
    }
    let url = format!("https://github.com/users/{user}/contributions");
    let link = link.clone();
    thread("github", move || {
        if let Ok(t) = os::web::get(&url) {
            link.send(Msg::Github(feeds::contributions(&t)));
        }
    });
}

/// Where the status line command leaves what Claude Code told it.
pub fn claude_file() -> PathBuf {
    data_dir().join("claude.json")
}
fn age(p: &std::path::Path) -> Option<i64> {
    Some(p.metadata().ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64)
}
/// What the search for limits came upon.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    /// A change to local sign-in state can mean a different account.
    pub codex_since: Option<i64>,
    /// Accounts T3 Code knows; `None` when it is not on this PC.
    pub t3: Option<usize>,
    /// The Claude app writes its limits down here.
    pub claude: bool,
    /// Accounts in each source of one's own.
    pub own: Vec<usize>,
}

/// Where T3 Code keeps the state of its providers, one file for each.
fn t3_files() -> Option<Vec<PathBuf>> {
    let dir = std::fs::read_dir(os::agents::root()?.join("caches")).ok()?;
    let mut v: Vec<_> = dir.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "json")).collect();
    v.sort();
    Some(v)
}
pub fn agents(link: &Link) {
    let link = link.clone();
    thread("agents", move || {
        let rows = os::agents::root().and_then(|r| os::agents::read(&r));
        link.send(Msg::Agents(rows.map(|r| bardeck_core::agents::agents(&r))));
    });
}
/// Reads the limits the tools left on this computer, and whatever else the settings name.
pub fn limits(link: &Link, cfg: &bardeck_core::config::Ai) {
    let (link, cfg) = (link.clone(), cfg.clone());
    thread("limits", move || {
        let f = claude_file();
        let app = claude_app_file();
        let claude = app.is_some();
        let mut all = vec![];
        if cfg.claude {
            all.extend(std::fs::read_to_string(&f).ok().and_then(|t| usage::claude(&t, age(&f)?)));
            all.extend(app.and_then(claude_app));
        }
        let home = cfg.codex.then(codex_home).flatten();
        let codex_since = home.as_ref().and_then(|p| age(&p.join("auth.json")));
        if let Some(home) = &home {
            all.extend(codex(home.join("sessions"), codex_since));
        }
        let files = t3_files();
        let mut t3: Vec<Plan> = files.iter().flatten().filter_map(|f| usage::t3(&std::fs::read_to_string(f).ok()?)).collect();
        // It reads all accounts together, so one that stayed behind was removed there.
        let newest = t3.iter().map(|p| p.seen).max().unwrap_or(0);
        t3.retain(|p| p.seen > newest - 86400);
        let mut found = Found { codex_since, t3: files.map(|_| t3.len()), claude, own: vec![] };
        if cfg.t3 {
            all.extend(t3);
        }
        for s in &cfg.sources {
            let own = match s.starts_with("https://") {
                true => usage::own(&fetched(s), s, os::util::now()),
                false => std::fs::read_to_string(s).map(|t| usage::own(&t, s, age(s.as_ref()).unwrap_or(0))).unwrap_or_default(),
            };
            found.own.push(own.len());
            all.extend(own);
        }
        all = usage::merge(all);
        // Claude and Codex first, accounts of one service together.
        let maker: Vec<String> = all.iter().map(|p| p.maker.clone()).collect();
        all.sort_by_key(|p| match p.id.as_str() {
            "claude" => 0,
            "codex" => 1,
            _ => 2 + maker.iter().position(|m| *m == p.maker).unwrap_or(0),
        });
        // A slow custom source may have kept this worker alive across an account switch.
        if home.as_ref().and_then(|p| age(&p.join("auth.json"))) == codex_since {
            link.send(Msg::Limits(all, found));
        }
    });
}
/// A page, asked for at most every five minutes.
fn fetched(url: &str) -> String {
    static KEPT: Mutex<Vec<(String, Instant, String)>> = Mutex::new(vec![]);
    let mut kept = KEPT.lock().unwrap();
    if let Some(k) = kept.iter().find(|k| k.0 == url && k.1.elapsed().as_secs() < 290) {
        return k.2.clone();
    }
    let text = os::web::get(url).unwrap_or_default();
    kept.retain(|k| k.0 != url);
    kept.push((url.into(), Instant::now(), text.clone()));
    text
}
type Dated = (std::time::SystemTime, PathBuf);
/// In the folder of the Claude app: there is one for each edition of it.
fn claude_app_file() -> Option<Dated> {
    const NAME: &str = "plan-usage-history.json";
    let dir = |v: &str| std::env::var_os(v).map(PathBuf::from);
    let editions = std::fs::read_dir(dir("LOCALAPPDATA")?.join("Claude-Data")).into_iter().flatten().flatten().map(|e| e.path());
    let files = editions.chain(dir("APPDATA").map(|d| d.join("Claude"))).map(|d| d.join(NAME));
    files.filter_map(|f| Some((f.metadata().ok()?.modified().ok()?, f))).max_by_key(|f| f.0)
}
fn claude_app(f: Dated) -> Option<Plan> {
    // It is written a few times an hour and looked at more often.
    static KEPT: Mutex<Option<(Dated, String)>> = Mutex::new(None);
    let mut kept = KEPT.lock().unwrap();
    if kept.as_ref().is_none_or(|k| k.0 != f) {
        let text = std::fs::read_to_string(&f.1).ok()?;
        *kept = Some((f, text));
    }
    usage::claude_app(&kept.as_ref()?.1, os::util::now())
}
fn codex_home() -> Option<PathBuf> {
    std::env::var_os("CODEX_HOME").filter(|p| !p.is_empty()).map(PathBuf::from).or_else(|| Some(PathBuf::from(std::env::var_os("USERPROFILE")?).join(".codex")))
}
fn codex(root: PathBuf, since: Option<i64>) -> Option<Plan> {
    use std::io::{Read, Seek, SeekFrom};
    // Year, month, day: the newest folders are the last ones by name.
    let newest = |p: &PathBuf| {
        let mut v: Vec<PathBuf> = std::fs::read_dir(p).into_iter().flatten().flatten().map(|e| e.path()).collect();
        v.sort();
        v.reverse();
        v
    };
    let days = newest(&root).into_iter().take(2).flat_map(|y| newest(&y).into_iter().take(2)).flat_map(|m| newest(&m).into_iter().take(4));
    let mut files: Vec<_> = days.take(6).flat_map(|d| newest(&d)).filter_map(|f| Some((age(&f)?, f))).collect();
    files.sort_by_key(|f| std::cmp::Reverse(f.0));
    files.truncate(5);
    usage::newest_codex(&files, since, |f| {
        // The limits are repeated all the time, so the end of the file is enough.
        let mut f = std::fs::File::open(f).ok()?;
        let len = f.metadata().ok()?.len();
        f.seek(SeekFrom::Start(len.saturating_sub(512 << 10))).ok()?;
        let mut b = vec![];
        f.read_to_end(&mut b).ok()?;
        Some(b)
    })
}

/// `screens`: the ones that need a blurred picture, as id, x, y, width, height.
pub fn wallpaper(link: &Link, main: (i32, i32), screens: Vec<(isize, i32, i32, i32, i32)>) {
    let link = link.clone();
    thread("wallpaper", move || {
        let small = os::wallpaper::pixels(&os::wallpaper::current(main.0, main.1), 320, 180);
        let accent = bardeck_core::color::accent(&small.rgba());
        let blurred = screens
            .into_iter()
            .map(|(id, x, y, w, h)| {
                let mut p = os::wallpaper::pixels(&os::wallpaper::current(x + w / 2, y + h / 2), (w / 8).max(1) as u32, (h / 8).max(1) as u32);
                p.blur(9);
                (id, p)
            })
            .collect();
        link.send(Msg::Wallpaper(small, accent, blurred));
    });
}

/// Read the text in a picture.
pub fn read(link: &Link, picture: String) {
    let link = link.clone();
    thread("read", move || {
        let text = os::image::load(&picture, 0).and_then(|p| os::ocr::read(&p));
        link.send(Msg::Read(text.map_err(|e| e.message())));
    });
}

/// When a file was written, how long it is, and on which day it was read: another day has other events.
type Stamp = Option<(std::time::SystemTime, u64, Date)>;
#[derive(Default)]
struct Kept {
    stamps: HashMap<(DeckApp, &'static str), Stamp>,
    deck: Deck,
}
impl Kept {
    /// What `of` finds in a file of an app, if the file is another one than last time. Without the app there is nothing in it.
    fn file<T>(&mut self, app: DeckApp, on: bool, name: &'static str, day: Date, of: impl FnOnce(&str) -> T) -> Option<T> {
        let path = os::deck::folder(app).filter(|_| on)?.join(name);
        let now = path.metadata().ok().and_then(|m| Some((m.modified().ok()?, m.len(), day)));
        self.changed((app, name), now).then(|| of(&std::fs::read_to_string(&path).unwrap_or_default()))
    }
    fn changed(&mut self, name: (DeckApp, &'static str), now: Stamp) -> bool {
        self.stamps.insert(name, now).unwrap_or_default() != now
    }
}
/// Which of the other Deck apps are here, and what is new in what they wrote down.
pub fn deck(link: &Link, wanted: Vec<DeckApp>, targets: Vec<String>, today: Date) {
    static KEPT: Mutex<Option<Kept>> = Mutex::new(None);
    use bardeck_core::deck as read;
    let link = link.clone();
    thread("deck", move || {
        let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
        let k = kept.get_or_insert_default();
        let mut apps = os::deck::find(&targets);
        apps.retain(|a| wanted.contains(&a.app));
        let mut new = apps != k.deck.apps;
        if new {
            // Those that went take what they had with them; the others are read once more, which is quick.
            *k = Kept { deck: Deck { apps, ..Default::default() }, ..Default::default() };
        }
        let on = |k: &Kept, a: DeckApp| k.deck.exe(a).is_some();
        macro_rules! take {
            ($app:ident, $file:literal, $read:expr => $($set:tt)+) => {
                let there = on(k, DeckApp::$app);
                if let Some(v) = k.file(DeckApp::$app, there, $file, today, $read) {
                    #[allow(clippy::redundant_closure_call)]
                    ($($set)+)(&mut k.deck, v);
                    new = true;
                }
            };
        }
        take!(Plan, "plan.json", |t| (read::plan(t, today.add(-60), today.add(370)), read::notes(t)) => |d: &mut Deck, v: (Vec<Event>, _)| (d.planned, d.notes) = (Arc::new(v.0), Arc::new(v.1)));
        take!(Music, "library.json", read::songs => |d: &mut Deck, v| d.songs = Arc::new(v));
        take!(Sync, "contacts.json", read::contacts => |d: &mut Deck, v| d.contacts = Arc::new(v));
        take!(Net, "devices.json", read::devices => |d: &mut Deck, v| d.devices = Arc::new(v));
        take!(Game, "library.json", read::games => |d: &mut Deck, v| d.games = Arc::new(v));
        take!(Home, "switches.json", read::switches => |d: &mut Deck, v| d.switches = Arc::new(v));
        take!(Sense, "battery.json", read::battery_health => |d: &mut Deck, v| d.health = v);
        take!(Sync, "status.json", read::phones => |d: &mut Deck, v| d.phones = v);
        // A program that was ended has no time to say goodbye.
        let p = &mut k.deck.phones;
        if p.pid != 0 && !os::util::process_path(p.pid).is_some_and(|e| DeckApp::Sync.is(&e)) {
            *p = Default::default();
            new = true;
        }
        if new {
            link.send(Msg::Deck(Box::new(k.deck.clone())));
        }
    });
}

/// Let the user choose a picture for an app.
pub fn choose_icon(link: &Link, id: String) {
    let link = link.clone();
    thread("icon", move || {
        if let Some(p) = crate::pick::file() {
            link.send(Msg::ChosenIcon(id, p));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_slow_scan_of_the_apps_is_not_lost() {
        let s = Scans(Mutex::new((false, false, false)));
        assert!(s.begin());
        assert!(!s.begin() && !s.begin(), "one at a time");
        assert_eq!(s.end(), (true, true), "the first list counts, and a newer one follows");
        assert_eq!(s.end(), (true, false));
        assert!(s.begin() && !s.begin());
        assert_eq!(s.end(), (false, true), "there is a list already, so only the newest");
        assert_eq!(s.end(), (true, false));
        assert!(s.begin());
    }
    #[test]
    fn a_file_is_read_once() {
        let mut k = Kept::default();
        let day = Date::new(2026, 12, 26);
        let at = |n| Some((std::time::SystemTime::UNIX_EPOCH, n, day));
        let f = (DeckApp::Plan, "plan.json");
        assert!(!k.changed(f, None), "there never was one");
        assert!(k.changed(f, at(1)) && !k.changed(f, at(1)) && k.changed(f, at(2)));
        assert!(!k.changed((DeckApp::Music, "plan.json"), None) && k.changed(f, None), "it is gone");
    }
}
