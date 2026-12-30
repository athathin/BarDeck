//! The program: one thread that waits, hears what happened, changes the state and repaints
//! what the change touched. Between events it sleeps.
use crate::icons::FACE;
use crate::jobs::{self, Link, Loader, Msg};
use crate::overlay::{belongs_to, in_the_middle, Overlay, Panel, Scene, Shown, Side, Slot};
use crate::snooze::{self, Later};
use crate::state::*;
use crate::surface::{Place, Poke, LEAP};
use crate::update::Answer;
use crate::views::topic;
use crate::win::{self, Call, Ev};
use bardeck_compose::{Bitmap, Gfx};
use bardeck_core::agents::{Agent, Phase};
use bardeck_core::color::{Color, Palette};
use bardeck_core::config::{Agents, Config, DeckApp, Edge, Gadget, Glass, Hide, Island, MotionSpeed, MotionStyle, Seat, Theme};
use bardeck_core::edit::TextBox;
use bardeck_core::release::{Memory, News, Version};
use bardeck_core::stash::StashKind;
use bardeck_core::store::{self, KeptTimer};
use bardeck_core::tray_menu::{self, Foreground, MenuFocus};
use bardeck_core::tray_order;
use bardeck_core::usage::{self, Turn};
use bardeck_core::{rect, Rect};
use bardeck_motion::{Motion, Speed, Style};
use bardeck_platform as os;
use bardeck_platform::{audio, cast, keys, language, media, net, notify, power, taskbar, tray, util, wins};
use os::stats::{By, Wanted};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::{Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::Result;
use windows::Win32::System::WinRT::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// A window that is about to type in another language.
struct Speaking {
    to: isize,
    id: isize,
    step: Step,
}
enum Step {
    /// It was asked to.
    Asked,
    /// We have its keyboard.
    Lent,
    /// It has it back, and needs a moment to notice.
    Settling,
}

/// How long between two looks for a new version.
const LOOK: u64 = 24 * 60 * 60_000;

/// Things that happen at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tick {
    Minute,
    /// Is the screenshot done, for which a panel stayed open?
    Pictured,
    Second,
    Stats,
    /// Something the pill shows has run out.
    Pill,
    Windows,
    /// Is anything covering a screen?
    Look,
    Cover,
    /// Do windows leave room for the bar on every screen?
    Strip,
    /// The language changed, or a window was asked to change it.
    Speak,
    Tip,
    /// The pointer rests on a line of a menu.
    Sub,
    /// The pointer left a preview.
    Unhover,
    /// Nothing has come of what was started.
    Passing,
    /// Put what was chosen where the user was writing.
    Paste,
    /// It is there: the panel has the keyboard again.
    Return,
    /// Look for GIFs, once nobody has typed for a moment.
    Gifs,
    /// They move on.
    Film,
    /// The picture of a screenshot reaches the pill.
    Land,
    /// What is being dragged hangs straight again.
    Level,
    Reveal,
    /// Look for a new version.
    Update,
    /// It takes the place of this one as soon as nobody is busy here.
    Swap,
    /// What an update has left behind can go.
    Clean,
    /// Is the window on the pointer still wanted there?
    Haul,
    /// Icons of what is being started hop again.
    Hop,
    Switcher,
    Apps,
    Files,
    /// Our own list of them, once the start is over.
    Names,
    Towns,
    Rescan,
    Weather,
    Calendars,
    Github,
    Limits,
    Agents,
    Save,
    Restyle,
    Display,
    Trim,
    /// The second click of a double click on a tray icon did not come.
    TrayClick,
    /// Give a tray app time to take focus or finish exiting.
    TrayMenu,
    /// What the other Deck apps have.
    Deck,
    /// The windows of a group stand where they belong, or will not come.
    Bring,
    /// Our Start takes the place of the one Windows opened.
    Instead,
    /// A file has been held over an app for a moment.
    Spring,
    /// Another desktop is there.
    Arrive,
    /// The song on the icon of its player has gone on.
    Song,
}

struct TrayMenu {
    window: isize,
    pid: u32,
    input: isize,
    focus: MenuFocus,
}

/// After this many failures the taskbar comes back while we keep trying.
const GIVE_BACK: u32 = 3;
/// How long a login code is offered.
const CODE: Duration = Duration::from_secs(45);

/// What must be written to disk.
#[derive(Default)]
pub struct Unsaved {
    pub config: bool,
    pub todos: bool,
    pub own: bool,
    pub stash: bool,
    pub screen: bool,
    pub groups: bool,
    /// Notifications that come back later.
    pub later: bool,
}

/// Something is being started. Until its window comes, the keyboard stays where it was, and that may be
/// with us. Windows lets the new window have it only sometimes: not after the next key, and that is
/// already the release of Enter; and not if a program hands the work to a copy that is running, as browsers do.
struct Passing {
    /// Who had the keyboard at the start, and who gets it back if nothing comes.
    holder: isize,
    before: isize,
    /// The windows that were open then.
    known: Vec<isize>,
}

pub struct Services {
    pub audio: Sender<audio::Cmd>,
    pub media: Sender<media::Cmd>,
    pub net: Sender<net::Cmd>,
    pub notes: Sender<notify::Cmd>,
    pub light: Sender<power::Cmd>,
    pub power: Sender<power::Pick>,
    pub stats: Sender<jobs::Measure>,
    pub clips: Sender<()>,
    pub loader: Loader,
}

/// How it was started.
#[derive(Clone, Copy, Default)]
pub struct Run {
    /// Beside the Windows taskbar: no keys taken, nothing hidden.
    pub trial: bool,
    /// Never take the keyboard; for automatic checks.
    pub hands_off: bool,
    /// Only on these screens: the first is bit 0. None of them means whatever the settings say.
    pub screens: u32,
    /// Windows is still starting.
    pub startup: bool,
}

pub struct App {
    pub gfx: Rc<Gfx>,
    pub st: State,
    pub motion: Motion,
    pub run: Run,
    pub link: Link,
    rx: Receiver<Msg>,
    host: isize,
    pub to: Services,
    pub screens: Vec<Overlay>,
    pub desk: crate::desk::Desk,
    /// A finger is on an edge of the touchpad.
    pub edge: Option<crate::input::EdgeSlide>,
    /// When a swipe on the touchpad last brought the start of a song.
    pub restarted: Option<Instant>,
    pub shown: Shown,
    pub dirty: u32,
    timers: Vec<(Tick, Instant)>,
    pub unsaved: Unsaved,
    lister: wins::Lister,
    walls: HashMap<isize, Rc<Bitmap>>,
    /// How full each limit was at the last look: account, limit, length.
    used_up: HashMap<(String, String, i64), f32>,
    /// When T3 Code last wrote something.
    agents_at: Option<(u64, std::time::SystemTime)>,
    // The pointer and the keyboard.
    pub hover: Option<(isize, Slot, Option<Place>)>,
    /// Where it is, on which input window.
    pub pointer: Option<(isize, f32, f32)>,
    /// Where the last event had it, on the desktop.
    pub last: (i32, i32),
    /// Cursor position when the switcher opened; hover selection waits until it moves.
    pub switch_cursor: Option<(i32, i32)>,
    /// Where on the loudspeaker the wheel began to turn, and when it last did.
    pub louder: Option<(isize, f32, f32, Instant)>,
    /// Up to when reminders have been announced, in local seconds.
    pub reminded: i64,
    /// Parts of a wheel step not used yet.
    pub turned: i32,
    pub grab: crate::input::Grab,
    pub focus_tray: bool,
    /// Put the keyboard on the first line of the second menu once it is there.
    pub focus_sub: bool,
    pub focus: Option<(isize, Slot, Place)>,
    /// What the place with the focus is called.
    pub focus_name: String,
    /// The last key pressed what has the focus, so the letter it makes is not for the field.
    pub key_used: bool,
    /// The panel was opened by pointing, so it leaves with the pointer and never takes the keyboard.
    pub soft: bool,
    /// The window of the settings has the keyboard.
    pub in_window: bool,
    /// Whose keyboard it was before a panel took it.
    /// The Start of Windows opened over this window, then.
    instead: Option<(isize, Instant)>,
    /// When our Start was closed, if it was what was open last.
    closed: Option<Instant>,
    before: isize,
    pub active: bool,
    tray_menu: Option<TrayMenu>,
    /// The program whose icon had the right button last, and what it showed before.
    pub tray_popup: Option<(u32, Vec<isize>)>,
    /// The program behind each window that has tray icons.
    tray_names: HashMap<isize, String>,
    passing: Option<Passing>,
    // The world outside.
    /// Screens covered by something that is full screen, and those where a window reaches the bar.
    pub covered: Vec<isize>,
    reached: Vec<isize>,
    /// The screen where the pointer called the bar back.
    pub revealed: Option<isize>,
    pub game: bool,
    visible: bool,
    listening: bool,
    speaking: Option<Speaking>,
    used: (String, i64),
    /// The last notification shown, and when.
    said: (String, Instant),
    /// How many times in a row the screens could not be set up.
    failed: u32,
    pub tray_click: Option<(usize, Instant)>,
    /// Looks for wireless screens while they are shown.
    cast: Option<cast::Watch>,
    /// Apps being started, how many windows each had before, and how many hops are left.
    starting: Vec<(String, usize, u32)>,
    pub switch_all: Vec<isize>,
    /// The switcher was opened with Win+Tab: it has the keyboard and stays until something is chosen.
    pub overview: bool,
    // What was copied; see `clips`.
    pub pasting: Option<crate::clips::Pasting>,
    /// The keyboard is with another window for a moment, to write there what was chosen in the open panel.
    pub away: bool,
    /// Our own tool for screenshots is open.
    pub snipping: bool,
    /// Enter was pressed before the pasted picture was saved.
    pub hurry: bool,
    /// Listens while Win+H is open.
    pub voice: Option<bardeck_platform::speech::Listening>,
    pub flight: Option<crate::clips::Flight>,
    pub shots: bardeck_core::stash::ShotOffers,
    /// The last version of a screenshot that is being drawn on.
    pub sketch: Option<u64>,
    /// What is being dragged into another program.
    pub taking: Option<crate::clips::Taking>,
    /// Bring what is selected into view after the next painting.
    pub reveal: bool,
    /// Tells about changes in the folder of SyncDeck.
    pub deck_watch: Option<os::deck::Watch>,
    pub bringing: Option<crate::deck::Bringing>,
    /// Whether the battery was as full as it needs to be at the last look.
    pub full: Option<bool>,
    apps_at: Option<Instant>,
    /// How long to wait before each further look at them, the next one last.
    apps_again: Vec<u64>,
    /// The pins the order of the apps was made for.
    pins_were: Vec<String>,
    /// The taskbar our strips were reserved with, to notice a new Explorer.
    explorer: isize,
    /// The time zones of the other places with a clock.
    pub zones: Vec<(String, util::Zone)>,
    /// The app a file is being held over.
    pub drop_on: Option<String>,
    /// About updates, from one run to the next.
    memory: Memory,
    /// The keyboard goes along the apps on the bar.
    pub on_bar: bool,
    quit: bool,
}

pub fn file(name: &str) -> PathBuf {
    util::data_dir().join(name)
}

fn power_source_changed(before: Option<power::Battery>, after: Option<power::Battery>) -> bool {
    before.map(|b| (b.plugged, b.saver)) != after.map(|b| (b.plugged, b.saver))
}

/// Who may be asked for the names of films and episodes.
fn whom(h: &bardeck_core::config::Home) -> os::shows::Ask {
    os::shows::Ask { netflix: h.netflix, list: h.netflix && h.episodes }
}

impl App {
    pub fn new(run: Run) -> Result<App> {
        let _ = std::fs::create_dir_all(util::data_dir());
        let cfg = Config::load(&file("config.toml"));
        let look = util::system_look();
        win::register()?;
        let host = win::host()?;
        let (link, rx) = Link::new(host);
        let gfx = Gfx::new()?;
        gfx.shared.set_family(&cfg.look.font);
        let mut st = State::new(cfg, look);
        st.user = util::user_name();
        st.todos = store::load(&file("todos.json"));
        st.own = store::load(&file("events.json"));
        // Those of a version without reminders. Whatever has been answered is not in the future.
        for e in st.own.iter_mut().filter(|e| e.start > st.now && e.remind.is_none() && e.start.rem_euclid(86400) != 0) {
            e.remind = Some(e.start);
        }
        st.groups = store::load(&file("groups.json"));
        st.colours = store::load(&file("colours.json"));
        if let Some(c) = st.colours.first().and_then(|h| bardeck_core::color::Color::parse(h)) {
            st.colour = Tone::of(c);
        }
        st.stash = crate::vault::load();
        st.later = crate::vault::later();
        st.screen = store::load(&file("screen.json"));
        st.battery = power::battery();
        st.claude_ready = crate::install::claude_ready();
        st.autostart = crate::install::autostart();
        st.full_menus = crate::install::full_menus();
        let to = Services {
            audio: audio::start(link.post(Msg::Sound)),
            media: media::start(link.post(Msg::Track), st.cfg.home.media, whom(&st.cfg.home)),
            net: net::start(link.post(Msg::Net)),
            notes: notify::start(link.post(Msg::Notes), st.cfg.wants_notes()),
            light: power::brightness(link.post(Msg::Screens)),
            power: power::schemes(link.post(Msg::Schemes)),
            stats: jobs::stats(&link),
            clips: jobs::clips(&link),
            loader: Loader::new(&link),
        };
        let mut a = App {
            gfx,
            st,
            motion: Motion::default(),
            run,
            link,
            rx,
            host,
            to,
            screens: vec![],
            desk: Default::default(),
            edge: None,
            restarted: None,
            shown: Shown::default(),
            dirty: topic::ALL,
            timers: vec![],
            unsaved: Unsaved::default(),
            lister: wins::Lister::default(),
            walls: HashMap::new(),
            used_up: HashMap::new(),
            agents_at: None,
            hover: None,
            pointer: None,
            last: (0, 0),
            switch_cursor: None,
            key_used: false,
            louder: None,
            reminded: util::local_now(),
            turned: 0,
            grab: crate::input::Grab::None,
            focus_tray: false,
            focus_sub: false,
            focus: None,
            focus_name: String::new(),
            soft: false,
            in_window: false,
            before: 0,
            instead: None,
            closed: None,
            passing: None,
            active: false,
            tray_menu: None,
            tray_popup: None,
            tray_names: HashMap::new(),
            covered: vec![],
            memory: store::load(&crate::update::memory_file()),
            reached: vec![],
            revealed: None,
            game: false,
            visible: true,
            listening: false,
            speaking: None,
            used: (String::new(), util::now()),
            said: (String::new(), Instant::now()),
            failed: 0,
            tray_click: None,
            cast: None,
            starting: vec![],
            switch_all: vec![],
            overview: false,
            pasting: None,
            away: false,
            snipping: false,
            hurry: false,
            voice: None,
            flight: None,
            shots: Default::default(),
            sketch: None,
            taking: None,
            reveal: false,
            deck_watch: None,
            bringing: None,
            full: None,
            apps_at: None,
            apps_again: vec![],
            pins_were: vec![],
            explorer: taskbar::explorer_bar(),
            zones: vec![],
            drop_on: None,
            on_bar: false,
            quit: false,
        };
        a.tidy();
        a.look();
        a.windows();
        a.build()?;
        a.build_desk();
        a.follow_bluetooth();
        a.take_over();
        a.listen_to_pad();
        // Everything else arrives while the bar is already there.
        wins::watch(a.link.post(Msg::Windows));
        os::privacy::watch(a.link.post(Msg::InUse));
        if a.st.cfg.alerts.downloads {
            os::downloads::watch(a.link.post(Msg::Downloaded));
        }
        os::desktops::watch(a.link.post(Msg::Desktops));
        a.count();
        a.places();
        os::apps::watch(a.link.post(|()| Msg::AppsChanged));
        a.refresh_apps();
        a.wallpaper();
        a.power();
        let now = Instant::now();
        a.after(Tick::Names, 30_000);
        for t in [Tick::Minute, Tick::Weather, Tick::Calendars, Tick::Github, Tick::Limits, Tick::Agents, Tick::Look, Tick::Deck] {
            a.at(t, now);
        }
        a.arrived();
        if run.startup {
            // The list of apps may not be complete yet.
            a.apps_changed(3000);
        }
        if !a.st.cfg.general.welcomed && !run.hands_off {
            a.open(What::Welcome(0), None, None);
        }
        Ok(a)
    }

    // Time.

    /// Do this at `when`; an earlier appointment is kept.
    pub fn at(&mut self, t: Tick, when: Instant) {
        match self.timers.iter_mut().find(|x| x.0 == t) {
            Some(x) => x.1 = x.1.min(when),
            None => self.timers.push((t, when)),
        }
    }
    pub fn after(&mut self, t: Tick, ms: u64) {
        self.at(t, Instant::now() + Duration::from_millis(ms));
    }
    /// Do this `ms` from now, however often it was asked for before.
    pub fn later(&mut self, t: Tick, ms: u64) {
        self.cancel(t);
        self.after(t, ms);
    }
    pub fn cancel(&mut self, t: Tick) {
        self.timers.retain(|x| x.0 != t);
    }
    pub fn waiting(&self, t: Tick) -> bool {
        self.timers.iter().any(|x| x.0 == t)
    }

    /// Deal with everything that has happened.
    fn round(&mut self) {
        while let Some(e) = win::next() {
            self.event(e);
        }
        self.link.awake();
        while let Ok(m) = self.rx.try_recv() {
            self.message(m);
        }
        let now = Instant::now();
        let due: Vec<Tick> = self.timers.iter().filter(|t| t.1 <= now).map(|t| t.0).collect();
        for t in due {
            self.cancel(t);
            self.tick(t);
        }
    }

    /// Repaint what changed and find out when something happens next.
    fn settle(&mut self) -> Option<Instant> {
        if self.dirty != 0 {
            self.aside();
            let dirty = std::mem::take(&mut self.dirty);
            self.refresh(dirty);
        }
        let now = Instant::now();
        let mut next = self.desk.tick(now);
        for s in &mut self.screens {
            if let Some(t) = s.tick(now) {
                next = Some(next.map_or(t, |n| n.min(t)));
            }
        }
        self.timers.iter().map(|t| t.1).chain(next).min()
    }

    fn refresh(&mut self, dirty: u32) {
        let mut failed = false;
        for s in &mut self.screens {
            failed |= s.refresh(&self.st, self.motion, &self.shown, dirty).is_err();
        }
        failed |= !self.refresh_desk(dirty);
        // The graphics device can be taken away at any time: a driver update, a crash, sleep.
        if failed && self.gfx.recover() {
            for s in &mut self.screens {
                s.recover_thumbs();
            }
            self.restyle();
            for s in &mut self.screens {
                let _ = s.refresh(&self.st, self.motion, &self.shown, topic::ALL);
            }
            self.refresh_desk(topic::ALL);
        }
        let wanted: Vec<String> = self.st.wanted.borrow_mut().drain().collect();
        self.take_off();
        if std::mem::take(&mut self.reveal) {
            if let Some((n, slot)) = self.front() {
                let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| {
                    let what = s.what.clone();
                    s.page.reveal(cx, &what)
                });
            }
        }
        if !wanted.is_empty() {
            self.thin_out();
        }
        for k in wanted {
            // Remember that it is on its way, or it would be asked for with every repaint.
            if self.st.icons.borrow_mut().insert(k.clone(), None).is_none() {
                self.to.loader.load(k);
            }
        }
        self.check_focus();
        self.demand();
        crate::uia::publish(self);
    }

    /// Start and stop whatever costs something, depending on what is on show.
    fn demand(&mut self) {
        let bar = self.visible && !self.game && self.screens.iter().any(|s| s.side == Side::Here);
        let widget = match self.shown.panel.as_ref().map(|p| &p.what) {
            Some(What::Widget(i)) => Some(*i),
            _ => None,
        };
        let measured = |i: &Island| matches!(i, Island::Memory | Island::Cpu | Island::Gpu | Island::Disk | Island::Network);
        // What uses the most power is said there.
        let power = matches!(self.panel(), Some(What::Quick(Quick::Power) | What::Game));
        let desk = self.visible && !self.game && [Gadget::System, Gadget::Network, Gadget::Disk, Gadget::Bin].into_iter().any(|g| self.desk_shows(g));
        let stats = desk || power || widget.is_some_and(|i| measured(&i)) || bar && self.st.cfg.bar.order.iter().any(measured);
        if stats && !self.waiting(Tick::Stats) {
            // Real numbers as soon as possible: the processor's load needs two looks.
            self.after(
                Tick::Stats,
                if self.st.cpu.len() < 2 || self.st.gpu.len() == 1 {
                    250
                } else if widget.is_some() || power {
                    1000
                } else {
                    2000
                },
            );
        } else if !stats {
            self.cancel(Tick::Stats);
        }
        // The second hand: a running timer, or a song that is being looked at.
        let home = self.shown.panel.as_ref().is_some_and(|p| p.what == What::Home);
        let playing = self.st.visible_track().is_some_and(|t| t.playing);
        let running = self.st.timer.as_ref().filter(|t| t.paused.is_none()).map(|t| t.left());
        if let Some(left) = running {
            let ms = left.subsec_millis() as u64 + 2;
            self.after(Tick::Second, if ms > 990 || left.is_zero() { 1 } else { ms });
        } else if self.st.recording.is_some() || home && playing || (self.st.pill() == Pill::OnCall || self.st.phone() == OnPhone::Talk) && self.st.call().is_some_and(|c| c.since > 0) {
            self.after(Tick::Second, 1000);
        } else if self.st.cfg.general.seconds && self.visible && !self.game {
            // With the clock, not beside it.
            let past = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_millis());
            self.after(Tick::Second, 1002 - past as u64);
        }
        if let Some((.., next)) = self.st.song().filter(|_| self.visible && !self.game) {
            self.later(Tick::Song, next.as_millis() as u64 + 20);
        }
        // When does what the pill shows run out?
        let now = Instant::now();
        let ends = [
            self.st.volume_until,
            self.st.bright.map(|b| b.1),
            self.st.spoken.as_ref().map(|s| s.1),
            self.st.toast.as_ref().map(|t| t.until),
            self.st.phone_toast.as_ref().map(|t| t.until),
            self.st.code.as_ref().map(|c| c.until),
            self.st.shot.map(|s| s.until),
        ];
        if let Some(t) = ends.into_iter().flatten().filter(|t| *t > now).min() {
            self.cancel(Tick::Pill);
            self.at(Tick::Pill, t);
        }
        let dance = self.visible && !self.game && playing && !self.motion.reduced && self.screens.iter().any(|s| s.has_wave());
        if dance != self.listening {
            self.listening = dance;
            if dance {
                audio::listen(self.link.post(Msg::Levels));
            } else {
                audio::stop_listening();
                for s in &self.screens {
                    s.levels(&[0.0; 5], Duration::from_millis(250));
                }
            }
        }
    }

    fn tick(&mut self, t: Tick) {
        match t {
            Tick::Minute => {
                self.st.now = util::local_now();
                self.dirty |= topic::CLOCK | topic::AGENDA;
                self.power();
                self.screen_time();
                self.deck();
                self.wake_notes();
                self.remind();
                self.clocks();
                self.st.update = util::restart_wanted();
                self.after(Tick::Minute, (60 - self.st.now.rem_euclid(60)) as u64 * 1000 + 20);
            }
            Tick::Second => {
                if self.st.timer.as_ref().is_some_and(|t| t.paused.is_none() && t.left().is_zero()) {
                    self.timer_done();
                }
                if self.st.cfg.general.seconds {
                    self.st.now = util::local_now();
                    self.dirty |= topic::SECOND;
                }
                self.dirty |= topic::TIMER | if self.shown.panel.as_ref().is_some_and(|p| p.what == What::Home) { topic::MEDIA } else { 0 };
            }
            Tick::Stats => {
                let top = match self.shown.panel.as_ref().map(|p| &p.what) {
                    Some(What::Widget(Island::Memory)) => Some(By::Memory),
                    Some(What::Widget(Island::Cpu) | What::Quick(Quick::Power)) => Some(By::Cpu),
                    Some(What::Widget(Island::Gpu)) => Some(By::Gpu),
                    _ => None,
                };
                let on = |i| self.st.cfg.shows(i);
                let what = Wanted {
                    disks: on(Island::Disk) || self.desk_shows(Gadget::Disk),
                    sticks: self.panel() == Some(&What::Widget(Island::Disk)),
                    net: on(Island::Network) || self.desk_shows(Gadget::Network),
                    bin: self.desk_shows(Gadget::Bin),
                    gpu: on(Island::Gpu) || self.panel() == Some(&What::Game),
                };
                let _ = self.to.stats.send(jobs::Measure { top, what });
            }
            Tick::Pill => {
                let now = Instant::now();
                for t in [&mut self.st.toast, &mut self.st.phone_toast] {
                    if t.as_ref().is_some_and(|t| t.until <= now) {
                        *t = None;
                    }
                }
                if self.st.code.as_ref().is_some_and(|c| c.until <= now) {
                    self.st.code = None;
                    if self.soft && self.panel() == Some(&What::Code) {
                        self.close(false);
                    }
                }
                self.shot_expires();
                self.dirty |= topic::PILL | topic::NOTES;
            }
            Tick::Paste => self.go_on_pasting(),
            Tick::Return => self.come_back(),
            Tick::Gifs if self.on_gifs() => self.find_gifs(),
            Tick::Gifs => {}
            Tick::Film => self.film(),
            Tick::Land => self.land(),
            Tick::Level => self.level(),
            Tick::Windows => {
                self.windows();
                self.look_around();
            }
            Tick::Passing => {
                if let Some(p) = self.passing.take() {
                    let ours = self.ours(p.holder);
                    if ours && wins::foreground() == p.holder && self.shown.panel.is_none() && wins::exists(p.before) {
                        wins::activate(p.before);
                    }
                }
            }
            Tick::Haul => self.haul(),
            Tick::Look => {
                self.look_around();
                self.after(Tick::Look, 2000);
            }
            Tick::Cover => taskbar::cover(),
            Tick::Strip => self.check_strips(),
            Tick::Pictured => self.after_picture(),
            Tick::Instead => self.start_instead(),
            Tick::Spring => self.spring(),
            Tick::Arrive => self.arrive(),
            Tick::Song => self.dirty |= topic::APPS,
            Tick::Speak => self.speak(),
            Tick::Tip => self.show_tip(),
            Tick::Sub => self.rest_on_menu(),
            Tick::Unhover => {
                if self.soft {
                    self.close(false);
                }
            }
            Tick::Reveal => {
                if let Some(s) = self.screens.iter().find(|s| s.side != Side::Here && !self.covered.contains(&s.m.id) && self.at_edge(s)) {
                    self.revealed = Some(s.m.id);
                    self.look_around();
                }
            }
            Tick::Hop => self.hop(),
            Tick::Switcher => self.open_switcher(),
            Tick::Apps => {
                self.apps_at = None;
                self.refresh_apps();
                if let Some(ms) = self.apps_again.pop() {
                    self.after(Tick::Apps, ms);
                }
            }
            Tick::Files => {
                let q = self.st.draft(Field::Search).trim().to_string();
                if self.st.cfg.search.files && q.chars().count() >= 2 {
                    jobs::files(&self.link, q, self.st.cfg.search.own);
                }
            }
            Tick::Names => self.list_files(),
            Tick::Towns => {
                let q = self.st.draft(Field::Town).trim().to_string();
                if q.chars().count() >= 2 {
                    jobs::towns(&self.link, &q);
                }
            }
            Tick::Rescan => {
                let cmd = match self.panel() {
                    Some(What::Quick(Quick::Wifi)) => net::Cmd::Scan,
                    Some(What::Quick(Quick::Bluetooth)) => net::Cmd::Devices,
                    _ => return,
                };
                let _ = self.to.net.send(cmd);
                self.after(Tick::Rescan, 10_000);
            }
            Tick::Weather => {
                if let Some(t) = &self.st.cfg.weather.town {
                    jobs::weather(&self.link, t);
                    self.after(Tick::Weather, 30 * 60_000);
                }
            }
            Tick::Calendars => {
                let urls = self.st.cfg.calendars().to_vec();
                if !urls.is_empty() {
                    jobs::calendars(&self.link, urls);
                    self.after(Tick::Calendars, 30 * 60_000);
                }
            }
            Tick::Github => {
                if !self.st.cfg.github().is_empty() {
                    jobs::github(&self.link, self.st.cfg.github());
                    self.after(Tick::Github, 60 * 60_000);
                }
            }
            Tick::Update => {
                if self.st.cfg.general.updates && crate::update::possible() {
                    self.look_for_update(false);
                    self.later(Tick::Update, LOOK);
                }
            }
            Tick::Swap => self.swap_update(),
            Tick::Clean if self.st.renewal.busy() => {}
            Tick::Clean => crate::update::clean(),
            Tick::Limits => {
                let wanted = self.st.cfg.wants_limits();
                // The settings list the accounts.
                if wanted || self.settings() == Some(Page::Ai) {
                    jobs::limits(&self.link, &self.st.cfg.ai);
                }
                if wanted {
                    self.after(Tick::Limits, if self.st.cfg.shows(Island::Ai) { 60_000 } else { 600_000 });
                }
            }
            Tick::Agents if self.st.cfg.alerts.agents != Agents::Off => {
                let now = bardeck_platform::agents::root().and_then(|r| bardeck_platform::agents::stamp(&r));
                if now != self.agents_at {
                    self.agents_at = now;
                    jobs::agents(&self.link);
                }
                self.after(Tick::Agents, 2000);
            }
            Tick::Agents => {
                (self.agents_at, self.st.agents) = (None, None);
                self.dirty |= topic::APPS | topic::PILL;
            }
            Tick::Deck => self.deck(),
            Tick::Bring => self.brought(),
            Tick::Save => self.save(),
            Tick::Restyle => self.restyle(),
            Tick::Display => self.rebuild(),
            Tick::Trim => {
                if self.shown.panel.is_none() {
                    self.thin_out();
                    self.gfx.trim();
                    os::names::rest();
                    util::give_back();
                }
            }
            Tick::TrayClick => {
                let icon = self.tray_click.take().and_then(|(i, _)| self.st.tray.get(i)).map(|t| (t.hwnd, tray::owner_pid(t)));
                let front = wins::foreground();
                // Some open their menu with the left button too. It stays, and so does the panel below it.
                if let Some((window, pid)) = icon.filter(|i| i.1 == wins::pid(util::hwnd(front)) && (!self.st.native.is_empty() || wins::in_menu(front))) {
                    if let Some(input) = self.shown.panel.as_ref().and_then(|p| self.screen(p.monitor)).map(|s| s.input).filter(|_| self.tray_menu.is_none()) {
                        self.tray_menu = Some(TrayMenu { window, pid, input, focus: MenuFocus::App });
                    }
                    return;
                }
                let ours = self.ours(front);
                if !ours && !self.soft && self.tray_menu.is_none() && self.panel().is_some_and(|p| matches!(p, What::Quick(_))) {
                    self.close(false);
                }
            }
            Tick::TrayMenu => self.tray_foreground(true),
        }
    }

    // What the system says.

    fn event(&mut self, e: Ev) {
        match e {
            Ev::Close(h) => self.close_settings(h),
            Ev::Sized(h) => self.fit_window(h),
            Ev::Active(h, on) if self.window() == Some(h) => {
                self.in_window = on;
                self.shown.tip = None;
                if !on && (self.shown.panel.is_none() || self.soft) {
                    // What was typed counts, as when a panel closes.
                    self.set_field(None);
                    self.show_focus(None);
                }
                self.dirty |= topic::VIEW;
            }
            Ev::Active(h, on) => {
                if !self.ours(h) {
                    return;
                }
                self.active = on;
                if !on {
                    self.leave_bar(false);
                }
                if !on && self.away {
                    return;
                }
                if !on && !self.soft && self.shown.panel.is_some() && self.pictured() {
                    if !self.snipping {
                        self.later(Tick::Pictured, 300);
                    }
                    return;
                }
                if !on && self.instead.is_some_and(|i| i.0 == wins::foreground()) && self.panel() == Some(&What::Start) {
                    // Nobody clicked there: closing, the Start of Windows gave the keyboard back once more.
                    return self.later(Tick::Instead, 0);
                }
                if self.tray_menu.is_some() {
                    self.tray_foreground(false);
                    return;
                }
                // The first click on an icon may bring its program forward; the second one still needs the icon.
                if !on && self.tray_click.is_some() {
                    return;
                }
                // Clicking anywhere else closes what is open.
                if !on && !self.soft && self.shown.panel.is_some() && (self.overview || !matches!(self.panel(), Some(What::Switcher | What::Welcome(_)))) {
                    self.close(false);
                } else if !on {
                    self.close_menu();
                }
            }
            Ev::Shell(code, h) => self.shell(code, h),
            Ev::Clipboard => {
                if self.st.cfg.feeds.clipboard {
                    let _ = self.to.clips.send(());
                }
            }
            Ev::Settings(what) => {
                // SPI_SETDESKWALLPAPER
                if what == 0x14 {
                    self.wallpaper();
                }
                let look = util::system_look();
                if look != self.st.look {
                    self.st.look = look;
                    self.look();
                    self.restyle();
                    self.wallpaper();
                }
                self.after(Tick::Display, 400);
            }
            Ev::Display => self.after(Tick::Display, 400),
            Ev::Resumed => {
                self.after(Tick::Display, 800);
                self.after(Tick::Minute, 0);
                for t in [Tick::Weather, Tick::Calendars, Tick::Github] {
                    self.later(t, 8000);
                }
                let _ = self.to.net.send(net::Cmd::Refresh);
                self.power();
                self.refresh_power();
            }
            Ev::Visible(on) => {
                self.screen_time();
                self.visible = on;
                self.dirty |= topic::CLOCK;
            }
            Ev::Power => {
                if self.power() {
                    self.refresh_power();
                }
            }
            Ev::Explorer => {
                // A new taskbar knows nothing about the old one, nor about our strips.
                // Our own tray host says the same when it starts, to every window. Then all is still as it was, and giving
                // the strips up for a moment would have every maximised window move twice.
                let bar = taskbar::explorer_bar();
                if std::mem::replace(&mut self.explorer, bar) != bar {
                    if !self.run.trial {
                        taskbar::cover_again();
                        self.take_keys();
                    }
                    for s in &mut self.screens {
                        s.forget_strip();
                    }
                    self.reserve();
                }
                self.after(Tick::Cover, 1500);
            }
            Ev::Strip => {
                self.check_strips();
            }
            Ev::Ending => {
                self.screen_time();
                self.save();
                self.keep_timer();
            }
            Ev::Call(Call::Quit) => self.quit(),
            Ev::Call(Call::Show) => self.open(What::Settings(self.st.page), None, None),
            Ev::Drop(h, files, text) => self.dropped(h, files, text),
            Ev::Drag(h, at) => self.dragged(h, at),
            Ev::Ask(h, n, a) => self.asked(h, n, a),
            e => {
                if !self.desk_event(&e) {
                    self.input(e);
                }
            }
        }
    }

    fn shell(&mut self, code: u32, h: isize) {
        const ACTIVATED: [u32; 2] = [4, 0x8004];
        const FLASH: u32 = 0x8006;
        const LANGUAGE: u32 = 8;
        if code == LANGUAGE {
            // It is said a moment before it is so. If it is our doing, we look anyway.
            if self.speaking.is_none() {
                self.later(Tick::Speak, 60);
            }
            return;
        }
        if code == FLASH && self.pass_to(h) {
            return;
        }
        if code == FLASH {
            if h != self.st.active && self.st.attention.insert(h) {
                self.dirty |= topic::APPS;
                if let Some(id) = self.st.owner.get(&h).cloned() {
                    self.poke(&id, Poke::Hop(LEAP));
                }
            }
            return;
        }
        if ACTIVATED.contains(&code) {
            self.activated();
            // Who takes a picture of the screen darkens all of it, us too.
            let covered = os::grab::open() || wins::snipping(wins::foreground());
            for s in self.bars().filter(|_| !covered) {
                // A tray app's own popup must be free to appear over Quick settings.
                if !self.tray_menu.as_ref().is_some_and(|menu| menu.input == s.input) {
                    s.raise();
                }
            }
        }
        self.after(Tick::Windows, 40);
    }
    /// Something is about to be started: its window is to have the keyboard.
    pub fn expect(&mut self) {
        let known = self.st.wins.iter().filter(|w| !w.minimized).map(|w| w.hwnd).collect();
        let holder = wins::foreground();
        self.passing = Some(Passing { holder, before: self.before, known });
        // Started from the bar, the keyboard is with another program, where somebody may go on typing.
        let ours = self.ours(holder);
        self.later(Tick::Passing, if ours { 15_000 } else { 5000 });
        wins::let_forward();
    }
    /// This is the window that was started, or one that wants to come forward and may not.
    fn pass_to(&mut self, h: isize) -> bool {
        let Some(p) = self.passing.take() else { return false };
        self.cancel(Tick::Passing);
        // Somebody else has the keyboard by now, most likely the right one.
        let still = wins::foreground() == p.holder && h != p.holder;
        if still {
            wins::activate(h);
        }
        still
    }
    /// Let the icon of an app feel something, wherever it can be seen.
    pub fn poke(&mut self, id: &str, p: Poke) {
        for s in self.screens.iter_mut().filter(|s| s.side == Side::Here) {
            let _ = s.with(&self.st, self.motion, Slot::Bar(Island::Apps), |cx, s| s.page.poke(cx, id, p));
        }
    }
    /// The icon hops until the app has a new window, or it takes too long.
    pub fn starts(&mut self, id: &str) {
        let had = self.open_windows(id);
        self.starting.retain(|s| s.0 != id);
        // An app that is open already may only come to the front.
        self.starting.push((id.into(), had, if had > 0 { 2 } else { 8 }));
        self.later(Tick::Hop, 0);
    }
    fn open_windows(&self, id: &str) -> usize {
        self.st.tasks.iter().find(|t| t.id == id).map_or(0, |t| t.windows.len())
    }
    fn hop(&mut self) {
        let mut list = std::mem::take(&mut self.starting);
        list.retain_mut(|(id, had, left)| {
            let on = *left > 0 && self.open_windows(id) <= *had;
            if on {
                *left -= 1;
                self.poke(id, Poke::Hop(LEAP));
            }
            on
        });
        self.starting = list;
        let time = self.motion.hop();
        if !self.starting.is_empty() && !time.is_zero() {
            self.after(Tick::Hop, time.as_millis() as u64 + 40);
        }
    }
    /// Another window came to the front.
    fn activated(&mut self) {
        let h = wins::root_owner(wins::foreground());
        if self.ours(h) || h == 0 {
            return;
        }
        if self.st.active != h {
            self.screen_time();
            self.st.active = h;
            self.st.attention.remove(&h);
            self.dirty |= topic::APPS;
        }
        self.used.0 = self.st.owner.get(&h).cloned().unwrap_or_default();
    }

    pub fn message(&mut self, m: Msg) {
        let st = &mut self.st;
        match m {
            Msg::Key(k) => self.key(k),
            Msg::Track(t) => {
                // The last word of a player may come after music was switched off.
                let t = t.filter(|_| st.cfg.home.media);
                let new = t.as_ref().and_then(|t| t.cover.clone());
                match new {
                    Some(p) => {
                        if !st.cover.as_ref().is_some_and(|c| std::sync::Arc::ptr_eq(&c.0, &p)) {
                            let tint = bardeck_core::color::accent(&p.rgba());
                            st.cover = Some((p.clone(), Bitmap::new(p.w, p.h, p.bgra.clone()), tint));
                        }
                    }
                    None => st.cover = None,
                }
                let came = st.track.is_some() != t.is_some();
                st.track = t;
                self.dirty |= topic::MEDIA | if st.progress.is_empty() { 0 } else { topic::APPS };
                if came {
                    self.listen_to_pad();
                }
            }
            // One may still be on its way after the music stopped.
            Msg::Levels(_) if !self.listening => {}
            Msg::Levels(v) => {
                for s in self.screens.iter().filter(|s| s.has_wave()) {
                    s.levels(&v, Duration::from_millis(60));
                }
            }
            Msg::Sound(s) => {
                // While a slider is being dragged it knows better.
                let mine = matches!(&self.grab, crate::input::Grab::Slide(Slide::Volume | Slide::App(_), ..));
                let mine = mine || self.edge.as_ref().is_some_and(|e| e.moved);
                if !mine && st.sound != s {
                    st.sound = s;
                    self.dirty |= topic::SOUND;
                }
            }
            Msg::Cast(c) => {
                if self.cast.is_some() && st.cast != c {
                    st.cast = c;
                    self.dirty |= topic::NET;
                }
            }
            Msg::Net(n) => {
                if st.net != n {
                    st.net = n;
                    self.dirty |= topic::NET;
                }
            }
            Msg::Screens(os::power::Light { screens: v, turned }) => {
                if let Some(m) = turned {
                    let level = v.iter().find(|s| s.monitor == m).map_or(0.0, |s| s.level);
                    st.screens = v;
                    return self.turned(m, level);
                }
                let mine = matches!(&self.grab, crate::input::Grab::Slide(Slide::Brightness(_), ..)) || self.edge.as_ref().is_some_and(|e| e.moved);
                if !mine && st.screens != v {
                    st.screens = v;
                    self.dirty |= topic::SOUND;
                }
            }
            Msg::Pad(s) => self.edge(s),
            Msg::Thumbs(os::thumbs::Event::Buttons(h, buttons)) => {
                self.st.controls.insert(h, buttons.into_iter().map(Control::new).collect());
                self.dirty |= topic::WINDOWS;
            }
            Msg::Thumbs(os::thumbs::Event::Progress(h, p)) => {
                match p {
                    Some(p) => st.progress.insert(h, p),
                    None => st.progress.remove(&h),
                };
                if st.cfg.bar.progress {
                    self.dirty |= topic::APPS;
                }
            }
            Msg::Thumbs(os::thumbs::Event::Sign(h, p)) => {
                match p {
                    Some(p) => st.signs.insert(h, Bitmap::new(p.w, p.h, p.bgra.clone())),
                    None => st.signs.remove(&h),
                };
                if st.cfg.bar.counts {
                    self.dirty |= topic::APPS;
                }
            }
            Msg::Desktops(d) => {
                let went = st.desktops.at != d.at;
                st.desktops = d;
                self.dirty |= topic::VIEW | topic::DESKTOPS;
                if went {
                    self.after(Tick::Windows, 40);
                }
            }
            Msg::Moved => {
                self.after(Tick::Windows, 40);
                if self.overview {
                    self.refresh_overview();
                }
            }
            Msg::Air(a) => {
                if st.air != a {
                    st.air = a;
                    self.dirty |= topic::NET;
                }
            }
            Msg::Say(title, more) => self.say(&title, &more),
            Msg::Schemes((mode, plans)) => {
                if (st.mode, &st.plans) != (mode, &plans) {
                    (st.mode, st.plans) = (mode, plans);
                    self.dirty |= topic::POWER;
                }
            }
            Msg::InUse(v) => {
                st.in_use = v;
                self.dirty |= topic::PRIVACY;
            }
            Msg::Notes(e) => self.notes(e),
            Msg::Tray(e) => self.tray(e),
            Msg::Menus(e) => self.menus(e),
            Msg::Windows(wins::Change::List) => self.after(Tick::Windows, 40),
            Msg::Windows(wins::Change::Foreground) => {
                self.tray_foreground(false);
                if self.game {
                    self.after(Tick::Windows, 40);
                }
            }
            Msg::Windows(wins::Change::Start(over)) => {
                self.tray_foreground(false);
                if !self.run.trial && !self.game && self.st.cfg.general.win_key {
                    // Theirs does not give the keyboard away while it is open.
                    if wins::start_in_front() {
                        keys::escape();
                    }
                    // When ours has only just been closed, nobody wants either.
                    if self.closed.is_none_or(|t| t.elapsed() > Duration::from_millis(800)) {
                        self.instead = Some((over, Instant::now()));
                        self.later(Tick::Instead, 10);
                    }
                }
            }
            Msg::Windows(wins::Change::Moved) => self.after(Tick::Look, 60),
            Msg::Windows(wins::Change::Taskbar) => {
                if !self.run.trial {
                    taskbar::cover();
                    self.after(Tick::Cover, 300);
                }
            }
            Msg::Stats(s, top) => {
                st.cpu.push_back(s.cpu);
                if s.gpus.is_empty() {
                    st.gpu.clear();
                } else {
                    st.gpu.push_back(s.gpu());
                }
                while st.gpu.len() > 60 {
                    st.gpu.pop_front();
                }
                st.traffic.push_back((s.down as f32, s.up as f32));
                while st.cpu.len() > 60 {
                    st.cpu.pop_front();
                }
                while st.traffic.len() > 60 {
                    st.traffic.pop_front();
                }
                if (&st.stats.disks, &st.stats.sticks, st.stats.bin) != (&s.disks, &s.sticks, s.bin) {
                    self.dirty |= topic::STORE;
                }
                st.stats = s;
                if let Some(t) = top {
                    st.top = t;
                }
                self.dirty |= topic::STATS;
            }
            Msg::Copied(c) => self.copied(c),
            Msg::Dragged => self.drag_on(),
            Msg::Taken(yes) => self.taken(yes),
            Msg::Icon(k, p) => {
                // Whatever is still in use will be asked for again.
                if st.icons.borrow().len() > 500 {
                    st.icons.borrow_mut().retain(|k, _| k.starts_with("tray:"));
                }
                st.icons.borrow_mut().insert(k, p.map(|p| Bitmap::new(p.w, p.h, p.bgra)));
                self.dirty |= topic::ICONS;
            }
            Msg::Apps(v) => {
                if st.apps == v {
                    return;
                }
                if v.is_empty() {
                    // Windows did not answer. Better the list from before.
                    return self.later(Tick::Apps, 3000);
                }
                let gone: Vec<String> = st.apps.iter().map(|a| a.id.clone()).filter(|id| !v.iter().any(|a| a.id == *id)).collect();
                if !gone.is_empty() {
                    let mut icons = st.icons.borrow_mut();
                    for id in &gone {
                        icons.remove(id);
                    }
                    self.dirty |= topic::ICONS;
                }
                st.apps = v;
                self.mend_pins();
                self.windows();
                self.refresh_search();
                self.deck();
                self.dirty |= topic::APPS | topic::SEARCH;
            }
            Msg::AppsChanged => {
                self.apps_changed(1200);
            }
            Msg::Uninstalled(_, name, Err(e)) => self.say(&format!("That did not work: {name}"), &e),
            Msg::Uninstalled(id, name, Ok(())) => {
                st.apps.retain(|a| a.id != id);
                st.icons.borrow_mut().remove(&id);
                let start = st.cfg.bar.start_pins.clone().filter(|v| v.contains(&id));
                let bar = Some(st.pins().to_vec()).filter(|v| v.contains(&id));
                if start.is_some() || bar.is_some() {
                    let without = |v: Vec<String>| v.into_iter().filter(|p| *p != id).collect::<Vec<_>>();
                    let (start, bar) = (start.map(without), bar.map(without));
                    self.set(|c| {
                        c.bar.start_pins = start.or(c.bar.start_pins.take());
                        c.bar.pins = bar.or(c.bar.pins.take());
                    });
                }
                self.windows();
                self.refresh_search();
                self.dirty |= topic::APPS | topic::SEARCH | topic::ICONS;
                // Its shortcut may go a moment later, so rescan once it has settled.
                self.apps_changed(2000);
                self.say(&"{} is uninstalled".replace("{}", &name), "");
            }
            Msg::Pins(v) => {
                st.taskbar_pins = v.iter().map(|p| p.id.clone()).collect();
                st.shortcuts = v;
                self.mend_pins();
                self.windows();
            }
            Msg::Name(exe, name) => {
                st.names.insert(exe, name);
                self.dirty |= topic::APPS | topic::STATS;
            }
            Msg::Recent(v) => {
                st.recent = v;
                self.dirty |= topic::SEARCH;
            }
            Msg::Files(q, v) => {
                if st.draft(Field::Search).trim() == q {
                    st.results.retain(|h| !matches!(h.icon, IconRef::File(_)));
                    let hits: Vec<_> = v.iter().enumerate().map(|(i, f)| crate::search::file_hit(st, f, i)).collect();
                    st.results.extend(hits);
                    crate::search::sort(&mut st.results);
                    self.dirty |= topic::SEARCH;
                }
            }
            // What has just been added may be what is being looked for.
            Msg::Listed if self.shown.panel.as_ref().is_some_and(|p| p.what == What::Start) => self.later(Tick::Files, 0),
            Msg::Listed => os::names::rest(),
            Msg::Weather(w) => match w {
                Some(w) => {
                    st.weather = Some(w);
                    self.dirty |= topic::WEATHER;
                }
                // Perhaps there is no network yet.
                None => self.later(Tick::Weather, 60_000),
            },
            Msg::Towns(v) => {
                st.towns = v;
                self.dirty |= topic::VIEW;
            }
            Msg::Events(v) if !st.cfg.calendars().is_empty() => {
                st.feeds = v;
                st.merge_events();
                self.dirty |= topic::AGENDA;
            }
            Msg::Events(_) => {}
            Msg::Downloaded(d) => self.downloaded(d),
            // A window that stayed where it was has to be brought. A program that is only starting would open twice.
            Msg::Told(id, heard) => {
                let own = self.windows_of(&id);
                if !heard || !own.is_empty() && !own.contains(&wins::foreground()) {
                    self.show(&id);
                }
            }
            Msg::Github(v) => {
                st.github = v;
                self.dirty |= topic::GITHUB;
            }
            Msg::Release(a) => self.newest(a),
            Msg::Fetched(v) => {
                if st.renewal.busy() {
                    st.renewal.stage = Stage::Fetching(v);
                    self.dirty |= topic::UPDATE;
                }
            }
            Msg::Brought(Ok(())) => {
                st.renewal.stage = Stage::Ready;
                self.dirty |= topic::UPDATE;
                self.swap_update();
            }
            Msg::Brought(Err(e)) => self.update_failed(e),
            Msg::Limits(accounts, found) => {
                if st.found.codex_since != found.codex_since {
                    // A new account's lower usage is not a reset of the previous plan.
                    self.used_up.retain(|(id, _, _), _| id != "codex");
                }
                if st.accounts != accounts || st.found != found {
                    (st.accounts, st.found) = (accounts, found);
                    self.dirty |= topic::LIMITS;
                }
                self.limits();
            }
            Msg::Agents(now) => {
                if now != st.agents {
                    self.agents(now);
                }
            }
            Msg::Wallpaper(small, accent, blurred) => {
                st.wallpaper = Some(Bitmap::new(small.w, small.h, small.bgra));
                self.walls = blurred.into_iter().map(|(id, p)| (id, Bitmap::new(p.w, p.h, p.bgra))).collect();
                let accent = accent.unwrap_or(bardeck_core::color::rgb(0x7aa2f7));
                let glass = !self.walls.is_empty();
                if accent != st.accent || glass {
                    st.accent = accent;
                    self.look();
                    self.restyle();
                }
                self.dirty |= topic::WALL;
            }
            Msg::Wallpapers(v) => {
                st.wallpapers = v;
                self.dirty |= topic::WALL;
            }
            Msg::ChosenIcon(id, path) => self.set(move |c| {
                c.bar.icons.insert(id, path);
            }),
            Msg::Picked(p) => self.picked(p),
            Msg::Read(t) => self.read(t),
            Msg::Record(e) => self.recorded(e),
            Msg::Shot(s) => self.snipped(s),
            Msg::FilmScreen => {
                self.close(true);
                self.record(false);
            }
            Msg::SnipOver => self.snip_over(),
            Msg::Pasted(p) => self.pasted(p),
            Msg::Unmoved => self.say("That window stays where it is", "Windows does not let others move a program that runs as administrator"),
            Msg::Voice(n, h) => self.heard(n, h),
            Msg::Gifs(n, r) => self.got_gifs(n, r),
            Msg::Film(n, i, f) => self.got_film(n, i, f),
            Msg::Gif(n, r) => self.got_gif(n, r),
            Msg::Deck(d) => self.deck_arrived(*d),
            Msg::DeckChanged => self.deck(),
        }
    }

    // The desktop around.

    /// Everything about how it looks: colours, motion.
    pub fn look(&mut self) {
        let (cfg, sys) = (&self.st.cfg, self.st.look);
        let dark = match cfg.look.theme {
            Theme::Dark => true,
            Theme::Light => false,
            Theme::Auto => sys.dark,
        };
        let accent = Color::parse(&cfg.look.accent).unwrap_or(self.st.accent);
        self.motion = Motion {
            style: if cfg.look.style == MotionStyle::Calm { Style::Calm } else { Style::Springy },
            speed: match cfg.look.speed {
                MotionSpeed::Relaxed => Speed::Relaxed,
                MotionSpeed::Normal => Speed::Normal,
                MotionSpeed::Snappy => Speed::Snappy,
            },
            reduced: !sys.animations,
        };
        self.st.pal = Palette::new(dark, accent, cfg.look.tint);
    }
    /// Without transparency in Windows there is nothing to blur.
    fn solid(&self) -> bool {
        !self.st.look.transparency || self.st.cfg.look.glass == Glass::Solid
    }
    fn wallpaper_glass(&self) -> bool {
        self.st.cfg.look.glass == Glass::Wallpaper || (self.st.cfg.look.glass == Glass::Live && !util::win11())
    }
    pub fn restyle(&mut self) {
        let solid = self.solid();
        let use_wall = self.wallpaper_glass();
        for s in &mut self.screens {
            let wall = self.walls.get(&s.m.id).filter(|_| use_wall);
            let _ = s.restyle(&self.st, self.motion, solid || s.framed, wall);
            if s.framed {
                dress(s.input, &self.st);
            }
        }
        self.restyle_desk();
        self.dirty = topic::ALL;
    }
    pub fn wallpaper(&self) {
        let v = if self.wallpaper_glass() { self.bars().map(|s| (s.m.id, s.m.x, s.m.y, s.m.w, s.m.h)).collect() } else { vec![] };
        let main = self.bars().next().map_or((0, 0), |s| (s.m.x + s.m.w / 2, s.m.y + s.m.h / 2));
        jobs::wallpaper(&self.link, main, v);
    }

    fn monitors(&self) -> Vec<util::Monitor> {
        let all = util::monitors();
        match self.run.screens {
            0 if self.st.cfg.bar.all_screens => all,
            0 => all.into_iter().take(1).collect(),
            bits => all.into_iter().enumerate().filter(|(n, _)| bits >> n & 1 == 1).map(|m| m.1).collect(),
        }
    }
    /// The strips are not reserved yet: they do not outlast the hiding of the taskbar, so that has to come first.
    fn build(&mut self) -> Result<()> {
        let window = self.screens.pop_if(|s| s.framed);
        self.screens.clear();
        let made = self.monitors().iter().try_for_each(|m| Overlay::new(&self.gfx, &self.st, m).map(|s| self.screens.push(s)));
        self.screens.extend(window);
        made?;
        for s in self.bars() {
            crate::drop::accept(s.input);
        }
        let main = self.bars().next().map_or(0, |s| s.m.id);
        self.st.monitor = main;
        let px = if self.screens.iter().any(|s| s.scale > 1.55) { 96 } else { 64 };
        if crate::icons::SIZE.swap(px, Relaxed) != px {
            self.st.icons.borrow_mut().retain(|k, _| k.starts_with("tray:"));
        }
        self.restyle();
        // Both take a while to answer, and the panel that shows them should open complete.
        let _ = self.to.light.send(power::Cmd::Refresh);
        let _ = self.to.power.send(power::Pick::Refresh);
        Ok(())
    }
    /// Screens came, went or changed size.
    fn rebuild(&mut self) {
        if let Some(c) = &self.cast {
            c.again();
        }
        self.check_desk();
        let same = {
            let now = self.monitors();
            now.len() == self.bars().count() && now.iter().zip(self.bars()).all(|(a, b)| *a == b.m)
        };
        if same {
            if self.gfx.recover() {
                for s in &mut self.screens {
                    s.recover_thumbs();
                }
                self.restyle();
            } else {
                for s in &mut self.screens {
                    s.check_thumbs();
                }
            }
            self.check_strips();
            return;
        }
        self.start_over();
    }
    pub fn start_over(&mut self) {
        self.end_overview();
        // The settings stay where they are, only their size may be another.
        let window = self.shown.window.take();
        (self.shown, self.hover, self.pointer, self.focus, self.switch_cursor) = (Shown { window, ..Default::default() }, None, None, None, None);
        for s in self.screens.iter_mut().filter(|s| s.framed) {
            s.fit(&self.st);
        }
        self.grab = crate::input::Grab::None;
        self.gfx.recover();
        if self.build().is_ok() {
            if self.failed >= GIVE_BACK {
                self.take_over();
            } else {
                self.reserve();
            }
            self.failed = 0;
        } else {
            self.after(Tick::Display, 2000);
            self.failed += 1;
            if self.failed == GIVE_BACK && !self.run.trial {
                // Nothing to show, so nobody should have to do without the real one.
                keys::stop();
                os::bubble::keep_away(false);
                tray::stop();
                taskbar::give_back(Duration::ZERO);
            }
        }
        self.wallpaper();
        self.look_around();
    }

    /// The keyboard was taken from this window; it gets it back when what is opened next is closed.
    pub fn over(&mut self, h: isize) {
        self.before = h;
    }
    /// Open Start once that of Windows is gone, and keep it open until things have calmed down.
    fn start_instead(&mut self) {
        const PATIENCE: Duration = Duration::from_millis(1200);
        let Some((over, since)) = self.instead else { return };
        let front = wins::foreground();
        let ours = self.ours(front);
        if since.elapsed() > PATIENCE || !(ours || front == 0 || front == over || wins::start_in_front()) {
            // Done, or the user has gone somewhere else.
            self.instead = None;
            return;
        }
        if front == over {
            self.open(What::Start, Some(self.here()), None);
            self.before = over;
        }
        self.after(Tick::Instead, 15);
    }
    fn follow_bluetooth(&self) {
        audio::FOLLOW_BLUETOOTH.store(self.st.cfg.general.follow_bluetooth && !self.run.trial, Relaxed);
    }
    fn listen_to_pad(&self) {
        let setup = self.st.cfg.pad.setup(self.st.visible_track().is_some());
        os::pad::listen(setup.filter(|_| !self.run.trial), self.link.post(Msg::Pad));
    }
    /// Take the keys that are wanted. During a game that is Win on its own and Alt+Tab, and while the screen is recorded the
    /// keys that end it.
    pub fn take_keys(&self) {
        let c = &self.st.cfg;
        let g = &c.general;
        let on = !self.run.trial && !self.game;
        let playing = !self.run.trial && self.game;
        // The list of Windows does the job when ours has nothing to show.
        let clips = g.clips_key && c.feeds.clipboard;
        let record = g.record_key && c.record.on;
        let wanted = [
            (&keys::WIN_ONLY, playing && g.win_key),
            (&keys::WIN, on && g.win_key),
            (&keys::ALT_TAB, (on || playing) && g.alt_tab),
            (&keys::VOLUME, on && g.media_keys),
            (&keys::CLIPS, on && clips),
            (&keys::EMOJI, on && g.emoji_key),
            (&keys::TEXT, on && g.text_key),
            (&keys::SNIP, on && g.snip_key),
            (&keys::SNAP, on && g.snap_key),
            (&keys::GAME, (on || playing) && g.game_key),
            (&keys::VOICE, on && g.voice_key),
            (&keys::FILES, on && g.files_key && self.st.deck.exe(DeckApp::Files).is_some()),
            (&keys::RECORD, record && (on || playing && self.st.recording.is_some())),
            (&keys::COLOUR, on && g.colour_key),
        ];
        for (k, on) in wanted {
            k.store(on, Relaxed);
        }
        os::bubble::keep_away(on && g.media_keys && !self.run.hands_off);
        os::menus::listen(on && g.own_menus, || self.link.post(Msg::Menus));
        // One of the keys that come with Win.
        keys::NOTES.store(on && c.home.notifications, Relaxed);
        if wanted.iter().any(|w| w.1) {
            keys::start(self.link.post(Msg::Key));
        } else {
            keys::stop();
        }
    }
    /// Hide the taskbar, take the keys: whatever the settings say.
    pub fn take_over(&mut self) {
        self.take_keys();
        let g = &self.st.cfg.general;
        let on = !self.run.trial;
        if on && g.replace_taskbar {
            taskbar::hide();
            self.after(Tick::Cover, 500);
            // Better before there is a tray host of ours in between, but not at any price.
            taskbar::finish(Duration::from_millis(300));
            tray::start(self.link.post(Msg::Tray), self.link.post(Msg::Thumbs));
        } else if on {
            tray::stop();
            taskbar::give_back(Duration::ZERO);
            self.st.tray.clear();
            self.dirty |= topic::TRAY | topic::PRIVACY;
            self.st.controls.clear();
            self.st.progress.clear();
            self.st.signs.clear();
        }
        self.reserve();
    }
    /// Keep maximised windows off the bar, or keep an eye on whether they reach it.
    fn reserve(&mut self) {
        let c = &self.st.cfg;
        wins::FOLLOW.store(c.bar.hide == Hide::Covered, Relaxed);
        let on = c.bar.reserve_space && c.bar.hide == Hide::Never && c.general.replace_taskbar && !self.run.trial;
        for s in self.screens.iter_mut().filter(|s| !s.framed) {
            s.reserve(&self.st, on);
        }
        self.check_strips();
    }
    fn check_strips(&mut self) {
        if self.st.cfg.general.replace_taskbar && !self.run.trial {
            taskbar::free_edges();
        }
        let mut again = false;
        for s in &mut self.screens {
            again |= s.check_strip(&self.st);
        }
        if again {
            self.later(Tick::Strip, 1050);
        }
    }

    pub fn refresh_apps(&mut self) {
        if self.apps_at.is_none_or(|t| t.elapsed().as_secs() > 600) {
            self.apps_at = Some(Instant::now());
            jobs::apps(&self.link);
        }
    }
    /// Look at the apps again in `ms`, and twice more: Windows takes some seconds to put a new shortcut into its own
    /// list, or to drop one, and does not say when it has.
    fn apps_changed(&mut self, ms: u64) {
        self.apps_at = None;
        self.apps_again = vec![10_000, 4000];
        self.later(Tick::Apps, ms);
    }
    fn refresh_search(&mut self) {
        if self.panel() != Some(&What::Start) {
            return;
        }
        let q = self.st.draft(Field::Search).to_string();
        if q.trim().is_empty() {
            return;
        }
        self.st.results = crate::search::refresh(&self.st, &q, &self.st.results);
        self.st.selected = self.st.selected.min(self.st.results.len().saturating_sub(1));
    }

    /// Exchange pins that cannot be started for the apps they stand for.
    fn mend_pins(&mut self) {
        let st = &mut self.st;
        let apps: Vec<(&str, &str)> = st.apps.iter().map(|a| (a.id.as_str(), a.target.as_str())).collect();
        let mend = |v: &[String]| bardeck_core::tasks::mend(v, &st.shortcuts, &apps);
        let (bar, start) = (st.cfg.bar.pins.as_deref().map(mend), st.cfg.bar.start_pins.as_deref().map(mend));
        st.taskbar_pins = mend(&st.taskbar_pins);
        self.set(|c| (c.bar.pins, c.bar.start_pins) = (bar, start));
    }

    /// Read the list of windows and match them with apps.
    pub fn windows(&mut self) {
        let list = self.lister.list();
        let st = &mut self.st;
        let apps: Vec<(&str, &str)> = st.apps.iter().map(|a| (a.id.as_str(), a.target.as_str())).collect();
        let mut owner = HashMap::new();
        for w in &list {
            let own = bardeck_core::tasks::own_shortcut(&w.aumid, &st.shortcuts, &apps).map(str::to_string);
            let app = || bardeck_core::tasks::match_app(&w.aumid, &w.exe, &apps).map(|i| st.apps[i].id.clone());
            let id = own.or_else(app).unwrap_or_else(|| {
                // A pinned program that is not in the app list goes by its path.
                if !w.exe.is_empty() {
                    w.exe.clone()
                } else {
                    w.aumid.clone()
                }
            });
            owner.insert(w.hwnd, id);
        }
        let pairs: Vec<(isize, String)> = list.iter().map(|w| (w.hwnd, owner[&w.hwnd].clone())).collect();
        let pins = st.pins().to_vec();
        if st.cfg.bar.pins.is_none() && self.pins_were != pins {
            // The taskbar's pins arrive after the first look at the windows, and again with better ids. An arrangement
            // of one's own is in the settings.
            bardeck_core::tasks::pins_first(&mut st.order, &pins);
            self.pins_were.clone_from(&pins);
        }
        let tasks = bardeck_core::tasks::arrange(&mut st.order, &pins, &pairs, &st.cfg.bar.hidden_apps);
        for id in owner.values() {
            if id.contains(":\\") && !st.apps.iter().any(|a| a.id == *id) && !st.names.contains_key(id) {
                st.names.insert(id.clone(), util::file_stem(id));
                jobs::describe(&self.link, id.clone());
            }
        }
        if tasks != st.tasks {
            self.dirty |= topic::APPS;
        }
        if list != st.wins {
            self.dirty |= topic::WINDOWS;
        }
        st.attention.retain(|h| owner.contains_key(h));
        // A window that is only put away keeps its buttons.
        st.controls.retain(|h, _| wins::exists(*h));
        st.progress.retain(|h, _| wins::exists(*h));
        st.signs.retain(|h, _| wins::exists(*h));
        (st.wins, st.owner, st.tasks) = (list, owner, tasks);
        self.activated();
        if let Some(p) = &self.passing {
            if let Some(h) = self.st.wins.iter().find(|w| !w.minimized && !p.known.contains(&w.hwnd)).map(|w| w.hwnd) {
                self.pass_to(h);
            }
        }
        self.bring();
    }

    /// The window that is being typed in, also while one of ours has the keyboard for a moment.
    fn typed_in(&self) -> isize {
        let front = wins::foreground();
        let ours = self.ours(front);
        if ours && wins::exists(self.before) {
            self.before
        } else {
            front
        }
    }
    /// Which language the keyboard has now.
    fn language(&mut self) {
        let ids = if self.st.cfg.bar.language { language::ids() } else { vec![] };
        if !ids.iter().eq(self.st.layouts.iter().map(|l| &l.id)) {
            self.st.layouts = ids.into_iter().map(language::describe).collect();
            self.dirty |= topic::NET;
        }
        // On the way to another one, the window still has the old.
        if self.st.layouts.len() > 1 && self.speaking.is_none() {
            if let Some(now) = language::of(self.typed_in()).filter(|l| *l != self.st.layout) {
                self.st.layout = now;
                self.dirty |= topic::NET;
            }
        }
    }
    /// The language that is being typed in, or is about to be.
    pub fn speaking_of(&self) -> Option<isize> {
        self.speaking.as_ref().map(|s| s.id).or_else(|| language::of(self.typed_in()))
    }
    pub fn type_in(&mut self, id: isize) {
        if self.run.hands_off {
            return;
        }
        // The last change may still be on its way.
        let to = self.speaking.take().map_or_else(|| self.typed_in(), |s| s.to);
        // The icon does not wait for the window; if it was wrong, the last look puts that right.
        self.st.layout = id;
        self.dirty |= topic::NET;
        self.speaking = Some(Speaking { to, id, step: Step::Asked });
        if language::switch(to, id) {
            self.later(Tick::Speak, 50);
        } else {
            self.speak();
        }
    }
    /// A window that did not listen, such as one of a program that runs as administrator, gets the language another way:
    /// we take the keyboard for a moment, change it here, and Windows carries it over when the window has it back.
    fn speak(&mut self) {
        let Some(s) = self.speaking.take() else { return self.language() };
        let front = wins::foreground();
        let ours = self.ours(front);
        let (step, wait) = match s.step {
            Step::Asked if language::of(s.to) != Some(s.id) && (ours || front == s.to) => {
                let Some(me) = self.bars().next().map(|x| x.input) else { return };
                win::focus(me);
                language::here(s.id);
                (Step::Lent, 15)
            }
            Step::Lent => {
                // Unless the user has gone elsewhere in the meantime.
                if ours && wins::exists(s.to) {
                    win::focus(s.to);
                }
                (Step::Settling, 200)
            }
            Step::Asked | Step::Settling => return self.language(),
        };
        self.speaking = Some(Speaking { step, ..s });
        self.later(Tick::Speak, wait);
    }
    /// Step aside on screens where something covers everything. In games only the keys for Start and the switcher are kept, if wanted.
    pub fn look_around(&mut self) {
        self.language();
        keys::INPUT.store(self.bars().next().map_or(0, |s| s.input), Relaxed);
        let foreground = wins::foreground();
        // Start takes the keyboard from the game, which is what counts all the same.
        let ours = self.game && self.shown.panel.is_some() && self.before != 0 && self.ours(foreground);
        let front = if ours { self.before } else { foreground };
        let mut covered: Vec<isize> = vec![];
        let mut reached = vec![];
        for s in self.bars() {
            let reaches = |w: &wins::Win| !w.minimized && wins::reaches(w.hwnd, s.m.id, s.area(&self.st));
            if self.st.cfg.bar.hide == Hide::Covered && self.st.wins.iter().any(reaches) {
                reached.push(s.m.id);
            }
            // What is in front on that screen decides, not only what has the keyboard.
            let top = self.st.wins.iter().find(|w| w.monitor == s.m.id && !w.minimized).map(|w| w.hwnd);
            if [Some(front), top].into_iter().flatten().any(|h| wins::fullscreen(h) == Some(s.m.id)) {
                covered.push(s.m.id);
            }
        }
        self.reached = reached;
        let front_is_game = !covered.is_empty() && {
            let exe = self.st.wins.iter().find(|w| w.hwnd == front).map(|w| w.exe.to_lowercase()).unwrap_or_default();
            let known = exe.contains("\\steamapps\\common\\") || self.st.cfg.games.exes.iter().any(|e| exe.ends_with(&e.to_lowercase())) || wins::listed_game(&exe);
            wins::fullscreen(front).is_some() && known || wins::game_running()
        };
        let front_is_shell_overlay = self.game && !front_is_game && wins::shell_overlay(front);
        let game = step_aside_game(self.st.cfg.games.step_aside, self.game, !covered.is_empty(), front_is_game, front_is_shell_overlay);
        if game != self.game {
            self.game = game;
            if game {
                self.close(false);
                self.take_keys();
            } else {
                self.take_over();
            }
            for s in self.bars() {
                s.vanish(game);
            }
            self.dirty |= topic::CLOCK;
        }
        if let Some(m) = self.revealed {
            // Shown by the pointer at the edge; hidden again once the pointer is elsewhere.
            let near = !covered.contains(&m) && self.screens.iter().any(|s| s.m.id == m && self.near(s));
            let busy = self.shown.panel.is_some() || self.shown.menu.is_some() || !matches!(self.grab, crate::input::Grab::None) || self.in_tray_menu();
            if !near && !busy {
                self.revealed = None;
            } else {
                self.after(Tick::Look, 400);
            }
        }
        self.covered = covered;
        self.aside();
    }
    /// Show as much of the bar on each screen as is wanted there.
    pub fn aside(&mut self) {
        for n in 0..self.screens.len() {
            if self.screens[n].framed {
                continue;
            }
            let id = self.screens[n].m.id;
            let full = self.covered.contains(&id) || self.game && self.covered.is_empty();
            self.screens[n].keep_off(&self.st, full);
            let s = &self.screens[n];
            let away = full || self.st.cfg.bar.hide == Hide::Always || self.reached.contains(&id);
            // It does not leave from under the pointer, except for something that is full screen.
            if away && !full && s.side == Side::Here && self.revealed.is_none() && self.near(s) {
                self.revealed = Some(id);
                self.after(Tick::Look, 400);
            }
            let s = &self.screens[n];
            let panel = self.shown.panel.as_ref().filter(|p| p.monitor == id).map(|p| in_the_middle(&p.what));
            let cargo = self.shown.cargo.as_ref().is_some_and(|c| s.concerns(c)) || self.taking.as_ref().is_some_and(|t| s.touches(t.size, t.at));
            let menu = self.shown.menu.as_ref().is_some_and(|p| p.monitor == id);
            // One of the desktop is no reason for the bar to come.
            let (menu, native) = (menu && self.st.native.is_empty(), menu && !self.st.native.is_empty());
            // The card of a screenshot is the pill still, and the rest of the bar stays away.
            let shot = panel.is_some() && self.panel() == Some(&What::Shot);
            // Nor does the pill, while it is pointed at.
            let pointed = |side, i| s.side == side && matches!(self.hover, Some((w, Slot::Bar(on), _)) if w == s.input && on == i);
            let (phone, pointed) = (pointed(Side::Phone, Island::Phone), pointed(Side::Pill, Island::Pill));
            let side = Side::of(Scene {
                away,
                revealed: self.revealed == Some(id),
                used: panel == Some(false) && !shot || panel.is_none() && menu,
                middle: panel == Some(true) || cargo || native || self.shown.picker.as_ref().is_some_and(|p| p.monitor == id),
                news: pointed || shot || self.news(full),
                phone: phone || self.rings(full),
            });
            if s.side != side {
                let from = self.along(&self.screens[n]);
                self.screens[n].step_aside(&self.st, self.motion, side, from);
                self.dirty |= topic::CLOCK;
            }
            if pointed || phone {
                self.after(Tick::Look, 400);
            }
        }
    }
    /// Has the pill something to say that is worth coming out for? Over a video only the volume is.
    fn news(&self, full: bool) -> bool {
        let (st, now) = (&self.st, Instant::now());
        let secs = Duration::from_secs(st.cfg.alerts.seconds as u64);
        // A code is offered for longer than anyone wants the pill in the way.
        let code = st.code.as_ref().is_some_and(|c| c.until > now && (c.copied || c.until - now + secs > CODE));
        let shot = st.shot.is_some_and(|s| s.until > now);
        st.pill() == Pill::Call
            || st.spoken.as_ref().is_some_and(|s| s.1 > now)
            || st.volume_until.or(st.bright.map(|b| b.1)).is_some_and(|t| t > now)
            || st.toast.as_ref().is_some_and(|t| t.until > now && self.may_show(full, t))
            || !full && (shot || code || matches!(st.pill(), Pill::Reminder(_)))
    }
    /// Only a few notifications may be shown over a window that is full screen, if any.
    fn may_show(&self, full: bool, t: &Toast) -> bool {
        !full || self.st.cfg.alerts.through_full && self.st.lets_through(&t.note)
    }
    /// The same about the phone. A call one is in is no news.
    fn rings(&self, full: bool) -> bool {
        match self.st.phone() {
            OnPhone::Call => true,
            OnPhone::Note => self.st.phone_toast.as_ref().is_some_and(|t| self.may_show(full, t)),
            OnPhone::Talk | OnPhone::Rest => false,
        }
    }
    /// Where the pointer is on the desktop. Automatic checks only pretend to have one.
    pub fn pointer(&self) -> (i32, i32) {
        if self.run.hands_off {
            self.last
        } else {
            util::cursor()
        }
    }
    /// How far the pointer is from the edge the bar is at, if it is on that screen.
    pub fn depth(&self, s: &Overlay) -> Option<i32> {
        let (x, y) = self.pointer();
        (util::monitor_at(x, y) == s.m.id).then_some(if self.st.cfg.bar.edge == Edge::Bottom { s.m.y + s.m.h - y } else { y - s.m.y })
    }
    /// Where along the bar the pointer is, if it is on that screen.
    fn along(&self, s: &Overlay) -> Option<f32> {
        let (x, y) = self.pointer();
        (util::monitor_at(x, y) == s.m.id).then(|| s.point(x - s.m.x, 0).0)
    }
    pub fn at_edge(&self, s: &Overlay) -> bool {
        self.depth(s).is_some_and(|d| (d as f32) <= (6.0 * s.scale).max(4.0))
    }
    fn near(&self, s: &Overlay) -> bool {
        self.depth(s).is_some_and(|d| (d as f32) < 80.0 * s.scale)
    }

    fn power(&mut self) -> bool {
        let before = self.st.battery;
        let b = power::battery();
        if b != before {
            self.st.battery = b;
            self.dirty |= topic::POWER;
        }
        self.full_enough();
        power_source_changed(before, b)
    }
    fn refresh_power(&self) {
        let _ = self.to.power.send(power::Pick::Refresh);
        let _ = self.to.light.send(power::Cmd::Refresh);
    }
    /// Give the time since the last look to the app that was in front, unless nobody was there.
    fn screen_time(&mut self) {
        let now = util::now();
        let secs = now - self.used.1;
        self.used.1 = now;
        if self.st.cfg.shows(Island::ScreenTime) && self.visible && (1..=300).contains(&secs) && util::idle_seconds() < 180 && !self.used.0.is_empty() {
            let id = self.used.0.clone();
            self.st.screen.add(self.st.today(), &id, secs);
            self.unsaved.screen = true;
            self.after(Tick::Save, 60_000);
            self.dirty |= topic::SCREEN;
        }
    }

    // Panels.

    pub fn panel(&self) -> Option<&What> {
        self.shown.panel.as_ref().map(|p| &p.what)
    }
    /// What the keyboard is for: a panel, or the settings in their window.
    pub fn typed_panel(&self) -> Option<&Panel> {
        self.shown.typed_in(self.in_window, self.soft)
    }
    /// The screens with a bar, without the window of the settings.
    pub fn bars(&self) -> impl Iterator<Item = &Overlay> {
        self.screens.iter().filter(|s| !s.framed)
    }
    /// Is this window part of the bar? That of the settings is one like those of other programs.
    pub fn ours(&self, h: isize) -> bool {
        self.bars().any(|s| s.input == h)
    }
    fn window(&self) -> Option<isize> {
        self.shown.window.as_ref().map(|p| p.monitor)
    }
    /// The page of the settings, if they are open.
    fn settings(&self) -> Option<Page> {
        match self.shown.window.as_ref()?.what {
            What::Settings(p) => Some(p),
            _ => None,
        }
    }
    /// The settings are a window like that of any other program: a second request only brings it up.
    fn open_settings(&mut self, p: Page, monitor: Option<isize>) {
        if self.shown.panel.is_some() {
            self.close(false);
        }
        let what = What::Settings(p);
        self.st.page = p;
        // A page was asked for, and not what the search found.
        self.st.drafts.insert(Field::Settings, TextBox::default());
        self.set_field(None);
        self.show_focus(None);
        self.prepare(&what);
        self.dirty |= topic::VIEW;
        if let Some(w) = &mut self.shown.window {
            w.what = what;
            let h = w.monitor;
            return win::present(h, !self.run.hands_off);
        }
        let on = monitor.filter(|m| self.bars().any(|s| s.m.id == *m)).unwrap_or_else(|| self.here());
        let Some(on) = self.bars().find(|s| s.m.id == on).map(|s| s.m.clone()) else { return };
        let title = format!("{} Settings", bardeck_core::APP);
        let made = Overlay::window(&self.gfx, &self.st, &on, &title).and_then(|mut o| {
            let (h, st) = (o.input, &self.st);
            o.restyle(st, self.motion, true, None)?;
            self.shown.window = Some(Panel { what, monitor: h, from: Rect::default(), over: None });
            o.refresh(st, self.motion, &self.shown, topic::ALL)?;
            dress(h, st);
            Ok((h, o))
        });
        match made {
            Ok((h, o)) => {
                self.screens.push(o);
                win::present(h, !self.run.hands_off);
            }
            Err(e) => {
                self.shown.window = None;
                self.say("The settings did not open", &e.message());
            }
        }
    }
    pub fn close_settings(&mut self, h: isize) {
        if self.window() != Some(h) {
            return;
        }
        let used = self.in_window;
        if used {
            self.set_field(None);
        }
        self.commit_field();
        self.show_focus(None);
        self.shown.tip.take_if(|t| t.monitor == h);
        if self.hover.is_some_and(|x| x.0 == h) {
            self.hover = None;
        }
        self.pointer.take_if(|p| p.0 == h);
        self.grab = crate::input::Grab::None;
        (self.shown.window, self.in_window) = (None, false);
        self.screens.retain(|s| !s.framed);
        if used {
            // Windows gives the keyboard to the next window of the same program: the bar, which has no use for it.
            self.arrive();
        }
        self.dirty |= topic::VIEW;
        self.later(Tick::Trim, 5000);
    }
    fn fit_window(&mut self, h: isize) {
        let Some(s) = self.screens.iter_mut().find(|s| s.framed && s.input == h) else { return };
        if s.fit(&self.st) {
            let _ = s.restyle(&self.st, self.motion, true, None);
        }
        if win::minimised(h) {
            self.arrive();
        }
        self.dirty |= topic::VIEW;
    }
    /// The screen to open something on when nobody said which.
    pub fn here(&self) -> isize {
        let (x, y) = util::cursor();
        let m = util::monitor_at(x, y);
        if self.bars().any(|s| s.m.id == m) {
            m
        } else {
            self.st.monitor
        }
    }
    pub fn screen(&self, id: isize) -> Option<&Overlay> {
        self.screens.iter().find(|s| s.m.id == id)
    }

    /// Open a panel. `from`: what it belongs to; found out when not given.
    pub fn open(&mut self, what: What, monitor: Option<isize>, from: Option<Rect>) {
        self.clear_tray_menu();
        self.close_menu();
        if let What::Settings(p) = what {
            return self.open_settings(p, monitor);
        }
        self.cancel(Tick::Unhover);
        // A screen that has just lost its bar cannot show anything.
        let monitor = monitor.filter(|m| self.bars().any(|s| s.m.id == *m)).unwrap_or_else(|| match &self.shown.panel {
            Some(p) => p.monitor,
            None => self.here(),
        });
        let island = match &what {
            What::Windows(_) => Island::Apps,
            w => belongs_to(w).unwrap_or(Island::Pill),
        };
        let from = from.or_else(|| {
            let s = self.screen(monitor)?;
            s.island(island).or_else(|| s.island(Island::Pill))
        });
        if self.game {
            if let Some(s) = self.screen(monitor) {
                s.vanish(false);
            }
        }
        let fresh = self.panel() != Some(&what);
        if what != What::Switcher {
            self.end_overview();
        }
        let was = std::mem::take(&mut self.soft);
        self.shown.panel = Some(Panel { what: what.clone(), monitor, from: from.unwrap_or(rect(0.0, 0.0, 0.0, 0.0)), over: None });
        self.passing = None;
        self.shown.tip = None;
        self.st.monitor = monitor;
        self.focus = None;
        self.set_field(None);
        if fresh {
            self.switch_cursor = matches!(what, What::Switcher).then(|| self.pointer());
        }
        if fresh || was {
            self.prepare(&what);
        }
        self.dirty |= topic::VIEW;
        // A game may keep the pointer to itself for as long as it is in front.
        let switcher = what == What::Switcher;
        let holds = || self.game || wins::fullscreen(wins::foreground()).is_some() || win::cursor_confined();
        if !self.run.hands_off && what != What::Voice && (!switcher || self.overview || holds()) {
            if let Some(h) = self.screen(monitor).map(|s| s.input) {
                let front = wins::foreground();
                if front != h {
                    if !self.ours(front) {
                        self.before = front;
                    }
                    win::focus(h);
                }
                if switcher && wins::foreground() == h {
                    win::release_cursor();
                    self.switch_cursor = Some(self.pointer());
                }
            }
        }
    }
    /// Open by pointing: no keyboard, and it leaves with the pointer.
    pub fn open_soft(&mut self, what: What, monitor: isize, from: Rect) {
        self.shown.panel = Some(Panel { what, monitor, from, over: None });
        self.shown.tip = None;
        self.soft = true;
        self.dirty |= topic::VIEW;
    }
    fn list_files(&self) {
        if self.st.cfg.search.files && self.st.cfg.search.own && !self.run.hands_off {
            jobs::names(&self.link);
        }
    }
    /// Have ready what a panel is going to show.
    fn prepare(&mut self, w: &What) {
        let watch = matches!(w, What::Quick(Quick::Sound));
        let _ = self.to.audio.send(audio::Cmd::Watch(watch));
        self.cast = None;
        self.voice = None;
        self.away = false;
        match w {
            What::Start => {
                self.st.drafts.insert(Field::Search, TextBox::default());
                (self.st.results, self.st.selected) = (vec![], 0);
                self.set_field(Some(Field::Search));
                self.refresh_apps();
                self.deck();
                if self.st.cfg.search.recent {
                    jobs::recent(&self.link);
                }
                self.list_files();
            }
            What::Clips => self.open_clips(),
            What::Emoji => self.open_emoji(),
            What::Run => self.open_run(),
            What::Snap => self.open_snap(),
            What::Game => {
                self.st.now = util::local_now();
                let _ = self.to.light.send(power::Cmd::Refresh);
                self.later(Tick::Stats, 0);
            }
            What::Voice => self.listen(),
            What::Clock => {
                self.st.now = util::local_now();
                self.st.day = self.st.today();
                self.deck();
            }
            What::Home => {
                self.st.now = util::local_now();
                self.deck();
                if self.st.cfg.home.levels {
                    let _ = self.to.light.send(power::Cmd::Refresh);
                }
            }
            What::Quick(q) => {
                let _ = self.to.power.send(power::Pick::Refresh);
                let _ = self.to.light.send(power::Cmd::Refresh);
                match q {
                    Quick::Wifi | Quick::Bluetooth => {
                        self.forget_password();
                        self.after(Tick::Rescan, 0);
                    }
                    Quick::Cast => {
                        self.st.cast = cast::Cast { looking: true, ..Default::default() };
                        self.cast = cast::Watch::new(self.link.post(Msg::Cast)).ok();
                        self.st.cast.looking = self.cast.is_some();
                        let _ = self.to.net.send(net::Cmd::Refresh);
                    }
                    Quick::Project => self.st.project = bardeck_platform::project::look(),
                    Quick::Power => {
                        self.st.top.clear();
                        self.later(Tick::Stats, 0);
                    }
                    Quick::Ease => self.look_at_keys(),
                    Quick::Vpn => self.look_at_air(),
                    Quick::Main => {
                        self.look_at_air();
                        let _ = self.to.net.send(net::Cmd::Refresh);
                    }
                    _ => {}
                }
            }
            What::Widget(Island::Wallpaper) => jobs::wallpapers(&self.link),
            What::Widget(Island::Phone) => {
                self.st.drafts.insert(Field::Phone, TextBox::default());
                self.st.replying = None;
                // It is in the list there.
                self.st.phone_toast = None;
                self.deck();
            }
            What::Colour => self.st.colour_copied.clear(),
            What::Update if self.st.renewal.release.is_none() => self.look_for_update(true),
            What::Groups => {
                self.st.drafts.insert(Field::Group, TextBox::default());
            }
            What::Widget(Island::Ai) => self.after(Tick::Limits, 0),
            What::Widget(Island::Desktops) => self.st.renaming = None,
            What::Widget(Island::ScreenTime) => {
                self.st.screen_day = 0;
                self.screen_time();
            }
            What::Widget(Island::Memory | Island::Cpu | Island::Gpu | Island::Disk | Island::Network) => {
                self.st.top.clear();
                self.later(Tick::Stats, 0);
            }
            What::Settings(p) => {
                if *p == Page::Ai {
                    self.after(Tick::Limits, 0);
                }
                let c = &self.st.cfg;
                for (f, t) in [(Field::Name, &c.general.name), (Field::Font, &c.look.font), (Field::Github, &c.feeds.github)] {
                    self.st.drafts.insert(f, TextBox::new(t));
                }
                if self.st.zones.is_empty() {
                    self.st.zones = util::zones();
                }
                self.st.autostart = crate::install::autostart();
                self.st.full_menus = crate::install::full_menus();
                self.st.claude_ready = crate::install::claude_ready();
                self.st.links = crate::install::Link::ALL.map(crate::install::linked);
            }
            _ => {}
        }
    }
    /// Close what is open. `back`: return the keyboard to whoever had it.
    pub fn close(&mut self, back: bool) {
        self.clear_tray_menu();
        self.close_menu();
        self.shown.tip = None;
        let Some(p) = self.shown.panel.take() else { return };
        self.instead = None;
        self.closed = (p.what == What::Start).then(Instant::now);
        self.end_overview();
        if p.what == What::Switcher {
            self.clear_switch();
        }
        self.commit_field();
        self.set_field(None);
        self.forget_password();
        if matches!(p.what, What::Welcome(_)) && !self.st.cfg.general.welcomed {
            self.set(|c| c.general.welcomed = true);
        }
        let _ = self.to.audio.send(audio::Cmd::Watch(false));
        self.cast = None;
        self.voice = None;
        self.away = false;
        self.st.emoji.near = None;
        if p.what == What::Emoji {
            self.forget_gifs();
        }
        self.focus = None;
        self.soft = false;
        self.switch_cursor = None;
        self.dirty |= topic::VIEW;
        self.later(Tick::Trim, 5000);
        if back {
            self.give_back();
        }
        self.before = 0;
        if self.game {
            if let Some(s) = self.screen(p.monitor) {
                s.vanish(true);
            }
        }
    }
    /// Give the keyboard back to the window it was taken from.
    pub fn give_back(&mut self) {
        let mine = wins::foreground();
        let to = std::mem::take(&mut self.before);
        if to != 0 && self.ours(mine) && wins::exists(to) {
            wins::activate(to);
        }
    }
    pub fn forget_password(&mut self) {
        self.st.wifi_ask = None;
        self.st.drafts.remove(&Field::WifiPassword);
    }
    pub fn close_menu(&mut self) {
        self.drop_native();
        self.close_sub();
        if self.shown.menu.take().is_some() {
            self.focus = None;
            self.dirty |= topic::VIEW;
        }
    }
    /// Open the second menu beside its line of the first. `keys`: the keyboard goes there, too.
    pub fn open_sub(&mut self, keys: bool) {
        let Some((n, p)) = self.sub_line() else { return };
        let Some((spot, from)) = self.screens[n].spot(Slot::Menu, p) else { return };
        let Act::Open(what) = spot.act.clone() else { return };
        self.cancel(Tick::Sub);
        if keys {
            self.show_focus(None);
            self.focus_sub = true;
        }
        self.shown.sub = Some(Panel { what, monitor: self.screens[n].m.id, from, over: None });
        self.st.sub = true;
        self.dirty |= topic::VIEW;
    }
    pub fn close_sub(&mut self) {
        self.cancel(Tick::Sub);
        self.focus_sub = false;
        if self.shown.sub.take().is_some() {
            self.show_focus(None);
            self.st.sub = false;
            self.dirty |= topic::VIEW;
        }
    }
    /// The line of the open menu that has a second one.
    pub fn sub_line(&self) -> Option<(usize, Place)> {
        let m = self.shown.menu.as_ref()?.monitor;
        let n = self.screens.iter().position(|s| s.m.id == m)?;
        let s = self.screens[n].surface(Slot::Menu)?;
        let p = s.page.order().into_iter().find(|p| s.page.spot(*p).is_some_and(|s| crate::views::menu::has_more(&s.act)))?;
        Some((n, p))
    }
    pub fn open_menu(&mut self, what: What, monitor: isize, x: f32, y: f32) {
        if let What::Menu(Menu::App(id)) = &what {
            self.load_jumps(id);
        }
        self.shown.tip = None;
        self.cancel(Tick::Tip);
        self.drop_native();
        self.close_sub();
        self.focus = None;
        self.shown.menu = Some(Panel { what, monitor, from: rect(x, y, 0.0, 0.0), over: None });
        self.dirty |= topic::VIEW;
        if !self.run.hands_off {
            if let Some(h) = self.screen(monitor).map(|s| s.input) {
                if wins::foreground() != h {
                    self.before = wins::foreground();
                    win::focus(h);
                }
            }
        }
    }
    /// The keyboard for our window, and whose it was.
    pub fn take_keyboard(&mut self, h: isize) {
        let front = wins::foreground();
        if !self.run.hands_off && front != h {
            self.before = front;
            win::focus(h);
        }
    }
    /// Whether this is already open, in any of its variants.
    pub fn is_open(&self, w: &What, monitor: isize) -> bool {
        self.shown.panel.as_ref().is_some_and(|p| p.monitor == monitor && (p.what == *w || matches!((&p.what, w), (What::Quick(_), What::Quick(_)))))
    }

    // Things that happen to the user.

    fn notes(&mut self, e: notify::Event) {
        if !self.st.cfg.wants_notes() {
            return;
        }
        match e {
            notify::Event::Denied => self.st.notes_denied = true,
            notify::Event::Counts(v) => self.st.counts = v.into_iter().collect(),
            notify::Event::All(v, new) => {
                self.st.notes_denied = false;
                self.st.heard = v;
                self.sort_notes();
                // Pictures of people go when their messages do.
                let notes = &self.st.notes;
                self.st.icons.borrow_mut().retain(|k, _| k.strip_prefix(FACE).is_none_or(|p| notes.iter().any(|n| n.face.as_ref().is_some_and(|f| f.path == p))));
                let fresh: Vec<_> = self.st.notes.iter().filter(|n| new.contains(&n.id) && !self.st.cfg.alerts.muted.contains(&n.aumid)).cloned().collect();
                for n in fresh.into_iter().rev() {
                    self.toast(n);
                }
            }
        }
        self.dirty |= topic::NOTES;
    }
    /// What there is to show, from what Windows has and what waits.
    pub fn sort_notes(&mut self) {
        let n = self.st.later.len();
        self.st.notes = snooze::merge(&self.st.heard, &mut self.st.later);
        self.dirty |= topic::NOTES;
        if n != self.st.later.len() {
            self.later_changed();
        }
    }
    fn later_changed(&mut self) {
        self.unsaved.later = true;
        self.after(Tick::Save, 500);
    }
    pub fn snooze(&mut self, id: u32, wait: snooze::Wait) {
        let Some(note) = self.st.notes.iter().find(|n| n.id == id).cloned() else { return };
        let due = wait.due(util::now(), util::local_now());
        self.st.later.retain(|l| l.note.id != id);
        self.hush(id);
        let title = if note.title.is_empty() { note.app.clone() } else { note.title.clone() };
        self.st.later.push(Later { note, due, back: false });
        self.later_changed();
        self.sort_notes();
        self.say(&format!("Comes back {}", wait.words()), &title);
    }
    /// Is it time for one of them?
    fn wake_notes(&mut self) {
        if !self.st.cfg.wants_notes() {
            return;
        }
        let due = snooze::wake(&mut self.st.later, util::now());
        if !due.is_empty() {
            self.later_changed();
            self.sort_notes();
        }
        for n in due {
            self.toast(n);
        }
    }
    /// All of them, now and without a word.
    pub fn bring_back(&mut self) {
        snooze::wake(&mut self.st.later, i64::MAX);
        self.later_changed();
        self.sort_notes();
    }
    /// They are done with, copies included.
    pub fn forget_notes(&mut self, gone: &[u32]) {
        self.st.heard.retain(|n| !gone.contains(&n.id));
        self.st.notes.retain(|n| !gone.contains(&n.id));
        let n = self.st.later.len();
        self.st.later.retain(|l| !(l.back && gone.contains(&l.note.id)));
        if n != self.st.later.len() {
            self.later_changed();
        }
    }
    /// If this one is being shown, it has been seen.
    pub fn hush(&mut self, id: u32) {
        for t in [&mut self.st.toast, &mut self.st.phone_toast] {
            t.take_if(|t| t.note.id == id);
        }
    }
    /// Do others see the screen? Asked when there is something to tell, so nobody has to watch for it.
    fn shared(&self) -> bool {
        self.st.cfg.alerts.quiet_shared && (self.st.recording.is_some() || os::privacy::shared())
    }
    pub fn quiet(&self) -> bool {
        self.st.cfg.alerts.do_not_disturb || self.st.timer.as_ref().is_some_and(|t| t.focus && t.paused.is_none()) || self.shared()
    }
    /// Let the pill say something.
    pub fn toast(&mut self, n: notify::Note) {
        // The same thing said twice: by a program and by the phone, or as a balloon that Windows
        // turns into a notification.
        let text = format!("{}\n{}", n.title, n.body);
        let again = self.said.0 == text && self.said.1.elapsed() < Duration::from_secs(4);
        self.said = (text, Instant::now());
        if again || self.told_by_shot(&n.aumid) {
            return;
        }
        // The agents of T3 Code are told about by `agents`, which knows the thread.
        if self.st.cfg.alerts.agents != Agents::Off && self.st.t3().is_some_and(|a| a.id == self.st.sender(&n)) {
            return;
        }
        let secs = Duration::from_secs(self.st.cfg.alerts.seconds as u64);
        if self.st.cfg.alerts.codes {
            if let Some(d) = bardeck_core::codes::find(&format!("{}\n{}", n.title, n.body)) {
                let from = if n.title.is_empty() { n.app } else { n.title };
                self.keep(StashKind::Code { code: d.clone(), from: from.clone() });
                if self.shared() {
                    return;
                }
                self.st.code = Some(Code { digits: d, from, copied: false, until: Instant::now() + CODE });
                self.dirty |= topic::PILL;
                return;
            }
        }
        let phone = self.st.of_phone(&n);
        // SyncDeck also has a notification for the phone that rings.
        if phone && self.st.phone() == OnPhone::Call {
            return;
        }
        if self.st.cfg.alerts.in_pill && (!self.quiet() || self.st.lets_through(&n) && !self.shared()) {
            *(if phone { &mut self.st.phone_toast } else { &mut self.st.toast }) = Some(Toast { note: n, until: Instant::now() + secs, to: To::Sender });
            self.dirty |= topic::NOTES;
        }
    }
    /// A message of our own.
    pub fn say(&mut self, title: &str, body: &str) {
        self.tell(notify::Note { app: bardeck_core::APP.into(), title: title.into(), body: body.into(), at: util::now(), ..Default::default() });
    }
    pub fn tell(&mut self, n: notify::Note) {
        let words = format!("{} {}", n.title, n.body);
        self.st.toast = Some(Toast { note: n, until: Instant::now() + Duration::from_secs(self.st.cfg.alerts.seconds as u64), to: To::Sender });
        crate::uia::announce(self, &words);
        self.dirty |= topic::NOTES;
    }
    /// A tray app can only take focus for its menu if the foreground app grants it.
    pub fn begin_tray_menu(&mut self, input: isize, window: isize, pid: u32) {
        if pid == 0 || self.run.hands_off {
            return;
        }
        if wins::foreground() != input {
            win::focus(input);
        }
        self.tray_menu = Some(TrayMenu { window, pid, input, focus: MenuFocus::Waiting });
        self.after(Tick::TrayMenu, 500);
    }

    pub fn resume_tray_input(&self, input: isize) {
        if !self.run.hands_off && self.tray_menu.as_ref().is_some_and(|menu| menu.input == input) && wins::foreground() != input {
            win::focus(input);
        }
    }

    /// Is the menu of a tray icon open, or about to be? The bar does not leave from under it.
    fn in_tray_menu(&self) -> bool {
        self.tray_menu.as_ref().is_some_and(|m| matches!(m.focus, MenuFocus::Waiting) || wins::menu_of(m.pid, |h| self.st.wins.iter().any(|w| w.hwnd == h)))
    }
    fn clear_tray_menu(&mut self) {
        self.tray_menu = None;
        self.cancel(Tick::TrayMenu);
    }

    /// Is the pointer on something of ours there?
    fn pointed(&self, input: isize) -> bool {
        let (x, y) = self.pointer();
        self.screens.iter().find(|s| s.input == input).is_some_and(|s| {
            let (x, y) = s.point(x - s.m.x, y - s.m.y);
            s.hit(&self.st, x, y).is_some()
        })
    }
    fn tray_foreground(&mut self, settled: bool) {
        let front = wins::foreground();
        let returned = settled && front != 0 && front == self.before && self.tray_menu.as_ref().is_some_and(|m| self.pointed(m.input));
        let Some(menu) = &mut self.tray_menu else { return };
        let foreground = if front == menu.input {
            Foreground::Panel
        } else if wins::pid(util::hwnd(front)) == menu.pid {
            Foreground::Owner
        } else {
            Foreground::Elsewhere
        };
        match menu.focus.change(foreground, settled, wins::exists(menu.window), returned) {
            tray_menu::Action::KeepWaiting => {}
            tray_menu::Action::TrackOwner => {
                menu.focus = MenuFocus::App;
                self.cancel(Tick::TrayMenu);
            }
            tray_menu::Action::WaitForExit => self.later(Tick::TrayMenu, 120),
            tray_menu::Action::Clear => self.clear_tray_menu(),
            tray_menu::Action::Close => self.close(false),
            tray_menu::Action::Restore => {
                let input = menu.input;
                self.clear_tray_menu();
                win::focus(input);
            }
        }
    }

    fn tray(&mut self, e: tray::Event) {
        match e {
            tray::Event::Icons(mut v) => {
                self.tray_names.retain(|h, _| v.iter().any(|t| t.hwnd == *h));
                for t in &v {
                    self.tray_names.entry(t.hwnd).or_insert_with(|| {
                        let path = util::process_path(tray::owner_pid(t)).unwrap_or_default();
                        path.rsplit('\\').next().unwrap_or_default().to_lowercase()
                    });
                }
                v.sort_by_cached_key(|t| tray_order::rank(&self.st.cfg.bar.tray_order, &self.tray_id(t)));
                let mut icons = self.st.icons.borrow_mut();
                let keys: Vec<String> = v.iter().map(tray::Icon::key).collect();
                icons.retain(|k, _| !k.starts_with("tray:") || keys.contains(k));
                for (t, key) in v.iter().zip(keys) {
                    // Most news is about one icon, or only its words. A picture that stays is not painted again.
                    let same = |p: &Arc<_>| self.st.tray.iter().any(|o| o.image.as_ref().is_some_and(|q| Arc::ptr_eq(p, q)));
                    if !icons.contains_key(&key) || !t.image.as_ref().is_some_and(same) {
                        icons.insert(key, t.image.as_ref().map(|p| Bitmap::new(p.w, p.h, p.bgra.clone())));
                    }
                }
                drop(icons);
                let button = self.st.background().next().is_some();
                self.st.tray = v;
                self.dirty |= topic::TRAY;
                // Icons change all the time; the bar only cares whether there are any.
                if button != self.st.background().next().is_some() {
                    self.dirty |= topic::PRIVACY;
                }
            }
            tray::Event::Balloon { hwnd, title, body } => {
                let exe = self.st.tray.iter().find(|i| i.hwnd == hwnd).and_then(|i| util::process_path(tray::owner_pid(i))).unwrap_or_default();
                let id = self.st.apps.iter().find(|a| a.target.eq_ignore_ascii_case(&exe)).map_or(exe, |a| a.id.clone());
                if !self.st.cfg.alerts.muted.contains(&id) {
                    let app = self.st.app_name(&id);
                    self.toast(notify::Note { app, aumid: id, title, body, at: util::now(), ..Default::default() });
                }
            }
        }
    }
    /// What an icon is called in the settings: the same after the next start of its program.
    fn tray_id(&self, t: &tray::Icon) -> String {
        format!("{}#{}", self.tray_names.get(&t.hwnd).map_or("", |n| n), t.mark())
    }
    /// The icons were moved: remember it.
    pub fn keep_tray_order(&mut self) {
        let shown: Vec<String> = self.st.background().map(|i| self.tray_id(&self.st.tray[i])).collect();
        self.set(|c| tray_order::keep(&mut c.bar.tray_order, &shown));
        self.dirty |= topic::TRAY;
    }
    /// Say when a limit is nearly used up, and when it is back.
    fn limits(&mut self) {
        let now = util::now();
        let seats = usage::seats(&self.st.cfg.ai, &self.st.accounts);
        let mut news = vec![];
        for (p, seat) in self.st.accounts.iter().zip(seats) {
            for w in &p.windows {
                let is = w.current(now);
                let was = self.used_up.insert((p.id.clone(), w.label.clone(), w.length), is.used);
                if let Some(t) = was.and_then(|was| usage::turn(was, is.used)).filter(|_| seat != Seat::Hidden) {
                    news.push((p.name.clone(), t, is));
                }
            }
        }
        if self.st.cfg.ai.warn && !self.quiet() {
            for (name, t, w) in news {
                let what = crate::views::widgets::window_name(&w);
                let limit = |used| crate::views::bar::limit(&self.st.cfg.ai, used);
                match t {
                    Turn::NearlyOut if w.resets_at > now => {
                        self.say(&format!("{name}: limit nearly used up"), &format!("{what}: {}, resets in {}", limit(w.used), bardeck_core::date::span(w.resets_at - now)));
                    }
                    Turn::NearlyOut => self.say(&format!("{name}: limit nearly used up"), &format!("{what}: {}", limit(w.used))),
                    Turn::Fresh => self.say(&format!("{name}: limit is back"), &what),
                }
            }
        }
    }
    /// Agents have moved on. What matters most is told, unless the user is looking at T3 Code anyway.
    fn agents(&mut self, now: Option<Vec<Agent>>) {
        let was = std::mem::replace(&mut self.st.agents, now);
        self.dirty |= topic::APPS | topic::PILL;
        let (Some(was), Some(now)) = (was, &self.st.agents) else { return };
        let mut news = bardeck_core::agents::news(&was, now);
        news.retain(|a| a.phase.wanted(self.st.cfg.alerts.agents));
        let Some(a) = news.into_iter().max_by_key(|a| (a.phase.waits(), a.phase == Phase::Failed)).cloned() else { return };
        let app = self.st.t3().map_or(String::new(), |a| a.id.clone());
        let looking = !app.is_empty() && self.st.owner.get(&self.st.active) == Some(&app);
        if looking || self.quiet() {
            return;
        }
        let body = [crate::views::bar::doing(a.phase), a.project.as_str()].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" · ");
        self.say(&a.title, &body);
        if let Some(t) = &mut self.st.toast {
            (t.note.app, t.note.aumid, t.to) = ("T3 Code".into(), app, To::Thread(a.id));
        }
    }

    /// The first moments of this copy: a timer goes on, and *Installed apps* shows the right version.
    fn arrived(&mut self) {
        let kept = file("timer.json");
        if kept.exists() {
            let t: KeptTimer = store::load(&kept);
            let _ = std::fs::remove_file(kept);
            if let Some(ms) = t.now(util::now()).filter(|_| self.st.cfg.home.timer) {
                let left = Duration::from_millis(ms as u64);
                self.st.timer = Some(Timer { total: t.total, ends: Instant::now() + left, paused: t.paused.then_some(left), focus: t.focus });
            }
        }
        crate::install::refresh();
        self.after_update();
    }

    // New versions.

    /// If this copy is an update, or the one before because the update did not start, that is worth a word.
    fn after_update(&mut self) {
        let was = self.memory.clone();
        let own = Version::own();
        let news = self.memory.begin(own);
        if self.memory != was {
            let _ = store::save(&crate::update::memory_file(), &self.memory);
        }
        // Whoever has just updated may ask at once what is new. Otherwise there is no hurry, and maybe no network yet.
        self.after(Tick::Update, if news == Some(News::Updated) { 1000 } else { 40_000 });
        // By then the old copy has seen that this one is well.
        self.after(Tick::Clean, 50_000);
        let (title, body) = match news {
            Some(News::Updated) => (format!("BarDeck is now {own}"), "Click to see what is new".to_string()),
            Some(News::Failed(v)) => (format!("BarDeck {v} did not start"), format!("So this is {own} again")),
            None => return,
        };
        self.say(&title, &body);
        if let Some(t) = &mut self.st.toast {
            t.to = To::Update;
            t.until += Duration::from_secs(6);
        }
    }
    pub fn look_for_update(&mut self, by_hand: bool) {
        if self.st.renewal.busy() || self.st.renewal.stage == Stage::Looking {
            return;
        }
        (self.st.renewal.stage, self.st.renewal.by_hand) = (Stage::Looking, by_hand);
        self.dirty |= topic::UPDATE;
        crate::update::look(&self.link);
    }
    fn newest(&mut self, a: Answer) {
        let failed = self.memory.failed.clone();
        let u = &mut self.st.renewal;
        if u.busy() {
            return;
        }
        u.stage = Stage::Rest;
        self.dirty |= topic::UPDATE;
        match a {
            Answer::Newest(r) if r.version == Version::own() || r.wanted(Version::own(), &failed) => (u.release, u.looked) = (Some(r), Some(util::local_now())),
            Answer::Newest(_) | Answer::Nothing => (u.release, u.looked) = (None, Some(util::local_now())),
            Answer::Unsigned(v) => return self.update_failed(format!("Version {v} is not signed by the developer, so it is not installed")),
            Answer::Silence => {
                self.later(Tick::Update, 30 * 60_000);
                return self.update_failed("GitHub does not answer".into());
            }
        }
        // Asked for by hand, the panel shows what is new and has the button.
        if !self.st.renewal.by_hand && self.st.cfg.general.updates {
            self.bring_update();
        }
    }
    /// Fetch what was found.
    pub fn bring_update(&mut self) {
        let u = &mut self.st.renewal;
        if u.stage == Stage::Ready {
            return self.swap_update();
        }
        let Some(r) = u.other().cloned().filter(|_| !u.busy() && crate::update::possible()) else { return };
        u.stage = Stage::Fetching(0.0);
        self.dirty |= topic::UPDATE;
        crate::update::fetch(&self.link, r);
    }
    /// The checked new version takes the place of this one: at once when asked for, otherwise when nobody would notice.
    fn swap_update(&mut self) {
        let u = &self.st.renewal;
        let Some(r) = u.other().cloned().filter(|_| u.stage == Stage::Ready) else { return };
        if !u.by_hand {
            if !self.st.cfg.general.updates {
                self.st.renewal.stage = Stage::Rest;
                self.dirty |= topic::UPDATE;
                return crate::update::clean();
            }
            let now = crate::update::Now {
                panel: self.shown.panel.is_some() || self.shown.window.is_some() || self.tray_menu.is_some(),
                full: self.game || !self.covered.is_empty(),
                busy: self.st.recording.is_some() || self.st.deck.phones.call.is_some(),
                idle: util::idle_seconds(),
            };
            if !now.calm() {
                return self.later(Tick::Swap, 30_000);
            }
        }
        match crate::update::swap(&r, self.run.trial) {
            Ok(()) => self.quit(),
            Err(e) => self.update_failed(e),
        }
    }
    /// Said only to whoever asked. By itself it is tried again the next time.
    fn update_failed(&mut self, e: String) {
        self.dirty |= topic::UPDATE;
        self.st.renewal.stage = if self.st.renewal.by_hand { Stage::Failed(e.clone()) } else { Stage::Rest };
        let seen = self.panel() == Some(&What::Update) || self.settings().is_some();
        if self.st.renewal.by_hand && !seen {
            self.say("That did not work", &e);
        }
    }
    /// A timer goes on in the next copy.
    fn keep_timer(&self) {
        if let Some(t) = &self.st.timer {
            let t = KeptTimer { total: t.total, left: t.left().as_millis() as i64, at: util::now(), paused: t.paused.is_some(), focus: t.focus };
            let _ = store::save(&file("timer.json"), &t);
        } else {
            // One from a sign-out that did not happen after all.
            let _ = std::fs::remove_file(file("timer.json"));
        }
    }

    /// Say what has become due since the last look. The pill shows it by itself.
    fn remind(&mut self) {
        let (from, to) = (std::mem::replace(&mut self.reminded, self.st.now), self.st.now);
        // Only asked when there is a reminder it could hide.
        self.st.shared = false;
        self.st.shared = self.st.due().is_some() && self.shared();
        self.dirty |= topic::PILL;
        self.coming_up(from);
        let due = |e: &&bardeck_core::store::OwnEvent| e.remind.is_some_and(|t| t > from && t <= to);
        let words: Vec<_> = self.st.own.iter().filter(due).map(|e| e.title.clone()).collect();
        if words.is_empty() || !self.st.cfg.home.remind {
            return;
        }
        if !self.quiet() {
            unsafe {
                let _ = windows::Win32::System::Diagnostics::Debug::MessageBeep(MB_ICONASTERISK);
            }
        }
        crate::uia::announce(self, &words.join(", "));
    }
    /// Tell what will begin in the calendars. PlanDeck reminds of its own things itself.
    fn coming_up(&mut self, last: i64) {
        let (st, before) = (&self.st, self.st.cfg.feeds.remind_minutes * 60);
        let next = st.feeds.iter().filter(|e| before > 0 && !e.all_day && bardeck_core::date::soon(e.start, before, last, st.now)).min_by_key(|e| e.start);
        let Some(e) = next.cloned() else { return };
        if self.shared() {
            return;
        }
        if !self.quiet() {
            unsafe {
                let _ = windows::Win32::System::Diagnostics::Debug::MessageBeep(MB_ICONASTERISK);
            }
        }
        let when = [self.st.clock(bardeck_core::date::minutes(e.start)), e.place].join("  ");
        self.say(&e.title, when.trim_end());
        if let Some(t) = &mut self.st.toast {
            // Long enough to come back to the desk.
            (t.to, t.until) = (To::Event(e.link), Instant::now() + Duration::from_secs(60));
        }
    }
    fn timer_done(&mut self) {
        let Some(t) = self.st.timer.take() else { return };
        unsafe {
            let _ = windows::Win32::System::Diagnostics::Debug::MessageBeep(MB_ICONASTERISK);
        }
        let len = bardeck_core::date::exact(t.total);
        self.say(if t.focus { "Focus is over" } else { "Time is up" }, &len);
        self.dirty |= topic::TIMER;
    }

    // Settings and files.

    /// Change the settings and do whatever follows from the change.
    pub fn set(&mut self, f: impl FnOnce(&mut Config)) {
        let was = self.st.cfg.clone();
        f(&mut self.st.cfg);
        self.st.cfg.repair();
        let now = self.st.cfg.clone();
        if was == now {
            return;
        }
        self.unsaved.config = true;
        self.after(Tick::Save, 400);
        if now.general.updates && !was.general.updates {
            self.later(Tick::Update, 1000);
        }
        if was.look != now.look {
            if was.look.font != now.look.font {
                self.gfx.shared.set_family(&now.look.font);
            }
            self.look();
            if was.look.glass != now.look.glass {
                self.wallpaper();
            }
            self.after(Tick::Restyle, 25);
        }
        if was.general.size != now.general.size || was.bar.edge != now.bar.edge || was.bar.all_screens != now.bar.all_screens {
            let open = self.shown.panel.clone();
            let at = self.front().filter(|f| !self.screens[f.0].framed).and_then(|(n, slot)| self.screens[n].surface(slot)).map(|s| (s.what.clone(), s.page.scrolled()));
            self.start_over();
            self.build_desk();
            self.st.scrolled.replace(at);
            // Stay in the settings while trying things out.
            if let Some(p) = open {
                self.open(p.what, Some(p.monitor), None);
            }
        }
        self.follow_bluetooth();
        let g = |c: &Config| {
            let g = &c.general;
            (
                g.replace_taskbar,
                g.win_key,
                g.alt_tab,
                g.media_keys,
                g.clips_key && c.feeds.clipboard,
                c.home.notifications,
                (g.snip_key, g.snap_key, g.game_key, g.voice_key),
                (g.emoji_key, g.text_key, g.record_key && c.record.on, g.colour_key),
                c.bar.reserve_space,
                c.bar.hide,
            )
        };
        if g(&was) != g(&now) {
            self.take_over();
            self.look_around();
        }
        if was.desk.shown() != now.desk.shown() || now.desk.places.is_empty() && !was.desk.places.is_empty() {
            self.build_desk();
        }
        if was.pad.setup(true) != now.pad.setup(true) || was.home.media != now.home.media {
            self.edge = None;
            self.listen_to_pad();
        }
        if !now.alerts.shots || !now.feeds.clipboard {
            self.drop_shot();
        }
        let own = |c: &Config| c.search.files && c.search.own;
        if own(&was) && !own(&now) {
            os::names::forget();
        } else if own(&now) && !own(&was) {
            self.list_files();
        }
        if was.weather.town != now.weather.town {
            self.st.weather = None;
            self.st.towns.clear();
            self.later(Tick::Weather, 0);
        }
        if whom(&was.home) != whom(&now.home) {
            let _ = self.to.media.send(media::Cmd::Shows(whom(&now.home)));
        }
        if was.home.media != now.home.media {
            (self.st.track, self.st.cover) = (None, None);
            let _ = self.to.media.send(media::Cmd::On(now.home.media));
        }
        if was.wants_notes() != now.wants_notes() {
            self.st.notes.clear();
            self.st.heard.clear();
            self.st.phone_toast = None;
            self.st.notes_denied = false;
            let _ = self.to.notes.send(notify::Cmd::On(now.wants_notes()));
        }
        if !now.alerts.snooze && !self.st.later.is_empty() {
            self.bring_back();
        }
        if !now.home.timer {
            self.st.timer = None;
        }
        if was.calendars() != now.calendars() {
            self.st.feeds.clear();
            self.st.merge_events();
            self.later(Tick::Calendars, 0);
        }
        if was.deck != now.deck || was.shows(Island::Phone) != now.shows(Island::Phone) {
            self.dirty |= topic::PILL | topic::NOTES;
            self.deck();
        }
        if was.alerts.downloads != now.alerts.downloads {
            os::downloads::stop();
            if now.alerts.downloads {
                os::downloads::watch(self.link.post(Msg::Downloaded));
            }
        }
        if was.alerts.agents != now.alerts.agents {
            self.after(Tick::Agents, 0);
        }
        if was.ai != now.ai || was.shows(Island::Ai) != now.shows(Island::Ai) {
            self.after(Tick::Limits, 0);
        }
        if was.github() != now.github() {
            self.st.github.clear();
            self.later(Tick::Github, 0);
        }
        if was.bar.language != now.bar.language {
            self.language();
        }
        self.count();
        if was.home.clocks != now.home.clocks {
            self.places();
        }
        if was.bar.pins != now.bar.pins || was.bar.hidden_apps != now.bar.hidden_apps {
            self.windows();
        }
        if was.bar.pins != now.bar.pins || was.bar.start_pins != now.bar.start_pins {
            crate::search::pins_changed(&mut self.st);
        }
        if was.bar.icons != now.bar.icons || was.bar.magnify != now.bar.magnify {
            self.after(Tick::Restyle, 0);
        }
        self.dirty = topic::ALL;
    }

    /// Whether anybody looks at how many messages wait.
    fn count(&self) {
        notify::COUNTS.store(self.st.cfg.bar.counts, Relaxed);
    }
    pub fn save(&mut self) {
        let u = std::mem::take(&mut self.unsaved);
        let st = &self.st;
        let mut ok = true;
        if u.config {
            ok &= st.cfg.save(&file("config.toml")).is_ok();
        }
        if u.todos {
            ok &= store::save(&file("todos.json"), &st.todos).is_ok();
        }
        if u.own {
            ok &= store::save(&file("events.json"), &st.own).is_ok();
        }
        if u.stash {
            ok &= crate::vault::save(&st.stash).is_ok();
        }
        if u.later {
            ok &= crate::vault::save_later(&st.later).is_ok();
        }
        if u.screen {
            ok &= store::save(&file("screen.json"), &st.screen).is_ok();
        }
        if u.groups {
            ok &= store::save(&file("groups.json"), &st.groups).is_ok();
        }
        if !ok {
            // The disk may be full or busy; what is not written yet is not forgotten.
            self.unsaved = u;
            self.later(Tick::Save, 30_000);
        }
    }

    pub fn quit(&mut self) {
        self.quit = true;
    }
    fn leave(&mut self) {
        // What is being recorded should be whole.
        os::record::finish(Duration::from_secs(5));
        self.screen_time();
        self.drop_native();
        self.unpaste();
        self.save();
        self.keep_timer();
        audio::stop_listening();
        keys::stop();
        os::bubble::keep_away(false);
        tray::stop();
        if !self.run.trial {
            // Before the strips go, or maximised windows would grow and shrink again.
            taskbar::give_back(Duration::ZERO);
        }
        self.screens.clear();
        self.desk = Default::default();
        os::pad::listen(None, self.link.post(Msg::Pad));
        if !self.run.trial {
            taskbar::finish(Duration::from_secs(2));
        }
    }

    // For the parts of the program that live in other files.

    pub fn link_host(&self) -> isize {
        self.host
    }
    /// Whose keyboard it was before a panel took it, or 0.
    pub fn before(&self) -> isize {
        self.before
    }
}

/// Whether BarDeck should step aside for a game.
/// While already stepped aside, keep hands off as long as a native Windows shell overlay (Start
/// menu, Search, Task View) holds foreground focus so a second `Win` press closes the native menu
/// instead of opening BarDeck's bar and Start menu underneath it.
fn step_aside_game(enabled: bool, was_game: bool, covered: bool, front_is_game: bool, front_is_shell_overlay: bool) -> bool {
    enabled && (covered && front_is_game || was_game && front_is_shell_overlay)
}

thread_local! {
    static RUNNING: RefCell<Weak<RefCell<App>>> = const { RefCell::new(Weak::new()) };
}
/// Windows reads the messages itself while a frame is dragged: go on in between. Does nothing when we are at work already.
pub fn meanwhile() {
    let Some(app) = RUNNING.with_borrow(Weak::upgrade) else { return };
    let Ok(mut a) = app.try_borrow_mut() else { return };
    a.round();
    a.settle();
}
/// The title bar of the settings goes on where the list of pages ends.
fn dress(h: isize, st: &State) {
    let c = st.pal.solid;
    let part = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
    win::dress(h, st.pal.dark, part(c.r) << 16 | part(c.g) << 8 | part(c.b));
}

fn main_loop(app: App) {
    let host = app.host;
    let app = Rc::new(RefCell::new(app));
    RUNNING.set(Rc::downgrade(&app));
    while !app.borrow().quit {
        let next = app.borrow_mut().settle();
        // The compositor sends what was changed from inside `GetMessageW`. Waiting in any
        // other way, however similar, leaves its changes lying around until something else happens.
        let mut quit = false;
        unsafe {
            let mut m = MSG::default();
            let due = next.is_some_and(|t| t <= Instant::now());
            if !due {
                let ms = next.map_or(60_000, |t| t.saturating_duration_since(Instant::now()).as_millis().min(60_000) as u32 + 1);
                SetTimer(Some(util::hwnd(host)), 1, ms, None);
                quit |= !GetMessageW(&mut m, None, 0, 0).as_bool();
                // Without this the key that wakes us up types nothing.
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                quit |= m.message == WM_QUIT;
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }
        let mut a = app.borrow_mut();
        a.quit |= quit;
        a.round();
    }
    app.borrow_mut().leave();
}

/// Start the interface and stay in it until the end.
pub fn start(run: Run) -> Result<()> {
    unsafe { RoInitialize(RO_INIT_SINGLETHREADED)? };
    // Animations need it for as long as the thread runs.
    let _queue =
        unsafe { CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })? };
    // For dragging things onto the bar.
    unsafe { windows::Win32::System::Ole::OleInitialize(None)? };
    main_loop(App::new(run)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn step_aside_survives_native_start_menu_until_focus_leaves() {
        // Enter game mode when a fullscreen game covers a screen.
        assert!(step_aside_game(true, false, true, true, false));
        // Native Start opens over a borderless fullscreen game (still covered) -> stay stepped aside.
        assert!(step_aside_game(true, true, true, false, true));
        // Native Start opens after an exclusive fullscreen game minimizes (not covered) -> stay stepped aside.
        assert!(step_aside_game(true, true, false, false, true));
        // Focus leaves native Start for the desktop or a regular app -> exit game mode.
        assert!(!step_aside_game(true, true, false, false, false));
        assert!(!step_aside_game(true, true, true, false, false));
        // Native Start opened outside a game (or over a non-game fullscreen video) -> never enter game mode.
        assert!(!step_aside_game(true, false, false, false, true));
        assert!(!step_aside_game(true, false, true, false, true));
        // Disabling the setting exits game mode immediately even while native Start is open.
        assert!(!step_aside_game(false, true, true, true, false));
        assert!(!step_aside_game(false, true, true, false, true));
    }
    fn bat(percent: u8, charging: bool, plugged: bool, saver: bool, minutes: Option<u32>) -> power::Battery {
        power::Battery { percent, charging, plugged, saver, minutes }
    }

    #[test]
    fn power_source_changed_tracks_ac_saver_and_presence() {
        let dc = Some(bat(80, false, false, false, Some(240)));
        let ac = Some(bat(80, false, true, false, Some(240)));
        assert!(power_source_changed(dc, ac));
        assert!(power_source_changed(ac, dc));

        let dc_saver = Some(bat(80, false, false, true, Some(240)));
        assert!(power_source_changed(dc, dc_saver));
        assert!(power_source_changed(dc_saver, dc));

        assert!(power_source_changed(None, dc));
        assert!(power_source_changed(dc, None));
    }

    #[test]
    fn power_source_changed_ignores_level_charging_or_none() {
        let base = Some(bat(80, false, false, false, Some(240)));
        assert!(!power_source_changed(base, Some(bat(79, false, false, false, Some(240)))));
        assert!(!power_source_changed(base, Some(bat(80, false, false, false, Some(230)))));
        assert!(!power_source_changed(base, Some(bat(80, true, false, false, Some(240)))));
        assert!(!power_source_changed(base, Some(bat(81, true, false, false, None))));
        assert!(!power_source_changed(None, None));
    }
}
