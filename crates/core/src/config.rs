//! Settings. One TOML file; anything missing or wrong falls back to its default.
use crate::color::Color;
use crate::feeds::Town;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

macro_rules! choice {
    ($(#[$m:meta])* $n:ident { $($v:ident),+ }) => {
        $(#[$m])*
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
        #[serde(rename_all = "kebab-case")]
        pub enum $n { #[default] $($v),+ }
        impl $n { pub const ALL: &'static [$n] = &[$($n::$v),+]; }
    };
}

choice!(Edge { Bottom, Top });
choice!(
    /// When the bar leaves by itself.
    Hide { Never, Covered, Always }
);
choice!(
    /// Which limits of an account stand for all of them. Both: the session and the week.
    Number { Both, Fullest, Session, Week }
);
choice!(
    /// What the numbers and rings of the AI limits stand for.
    Count { Left, Used }
);
choice!(
    /// How much of the AI limits the bar shows: only rings, one inside the other, or also words.
    Detail { Rings, Numbers, Names }
);
choice!(
    /// Which news of the agents in T3 Code the pill tells: none, only when one cannot go on alone, or also when one is done.
    Agents { Off, Needed, All }
);
choice!(
    /// Where an AI account is shown.
    Seat { Bar, Panel, Hidden }
);
choice!(
    /// What a finger on an edge of the touchpad changes.
    Edging { Nothing, Brightness, Volume }
);
choice!(
    /// The things on the desktop.
    Gadget { Clock, System, Network, Disk, Bin }
);
choice!(
    /// The other Deck apps this one knows how to talk to.
    DeckApp { Plan, Music, Sync, Chat, Home, Net, Sense, Game, Tidy, Pack, Disk, Clean, Files }
);
choice!(Glass { Live, Wallpaper, Solid });
choice!(Theme { Dark, Light, Auto });
choice!(MotionStyle { Springy, Calm });
choice!(MotionSpeed { Normal, Relaxed, Snappy });
choice!(Clock { Auto, H24, H12 });
choice!(Units { Celsius, Fahrenheit });
choice!(Size { Normal, Small, Large, Larger });
choice!(Engine { Google, DuckDuckGo, Bing, Brave });

impl DeckApp {
    /// The name of the program, its folder and its file.
    pub fn name(self) -> &'static str {
        match self {
            DeckApp::Plan => "PlanDeck",
            DeckApp::Music => "MusicDeck",
            DeckApp::Sync => "SyncDeck",
            DeckApp::Chat => "ChatDeck",
            DeckApp::Home => "HomeDeck",
            DeckApp::Net => "NetDeck",
            DeckApp::Sense => "SenseDeck",
            DeckApp::Game => "GameDeck",
            DeckApp::Tidy => "TidyDeck",
            DeckApp::Pack => "PackDeck",
            DeckApp::Disk => "DiskDeck",
            DeckApp::Clean => "CleanDeck",
            DeckApp::Files => "FileDeck",
        }
    }
    /// Whether this is its program: under its own name, or the one it is downloaded with ("GameDeck-win-x64.exe").
    pub fn is(self, exe: &str) -> bool {
        let file = exe.rsplit('\\').next().unwrap_or(exe);
        let Some((name, rest)) = file.split_at_checked(self.name().len()) else { return false };
        let Some((kind, end)) = rest.len().checked_sub(4).and_then(|n| rest.split_at_checked(n)) else { return false };
        name.eq_ignore_ascii_case(self.name()) && end.eq_ignore_ascii_case(".exe") && (kind.is_empty() || kind.starts_with("-win-"))
    }
}
impl Size {
    pub fn factor(self) -> f32 {
        match self {
            Size::Small => 0.88,
            Size::Normal => 1.0,
            Size::Large => 1.14,
            Size::Larger => 1.3,
        }
    }
}

impl Engine {
    pub fn url(self, q: &str) -> String {
        let base = match self {
            Engine::Google => "https://www.google.com/search?q=",
            Engine::DuckDuckGo => "https://duckduckgo.com/?q=",
            Engine::Bing => "https://www.bing.com/search?q=",
            Engine::Brave => "https://search.brave.com/search?q=",
        };
        format!("{base}{}", crate::search::encode(q))
    }
    pub fn name(self) -> &'static str {
        match self {
            Engine::Google => "Google",
            Engine::DuckDuckGo => "DuckDuckGo",
            Engine::Bing => "Bing",
            Engine::Brave => "Brave",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Island {
    Status,
    Pill,
    Apps,
    Memory,
    Cpu,
    Gpu,
    Disk,
    Network,
    Ai,
    Github,
    ScreenTime,
    Wallpaper,
    Phone,
    ShowDesktop,
    Desktops,
}

impl Island {
    pub const ALL: &'static [Island] = &[
        Island::Status,
        Island::Pill,
        Island::Apps,
        Island::Memory,
        Island::Cpu,
        Island::Gpu,
        Island::Disk,
        Island::Network,
        Island::Ai,
        Island::Github,
        Island::ScreenTime,
        Island::Wallpaper,
        Island::Phone,
        Island::ShowDesktop,
        Island::Desktops,
    ];
    /// The pill and the apps are the bar itself; the rest can be switched off.
    pub fn fixed(self) -> bool {
        matches!(self, Island::Pill | Island::Apps | Island::Status)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub general: General,
    pub look: Look,
    pub bar: Bar,
    pub home: Home,
    pub weather: WeatherCfg,
    pub search: SearchCfg,
    pub alerts: Alerts,
    pub games: Games,
    pub feeds: Feeds,
    pub ai: Ai,
    pub desk: Desk,
    pub pad: Pad,
    pub deck: Deck,
    pub record: Record,
}

/// Films of the screen.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Record {
    pub on: bool,
    /// What the computer plays is in them.
    pub sound: bool,
}
impl Default for Record {
    fn default() -> Self {
        Self { on: true, sound: true }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct General {
    pub name: String,
    pub size: Size,
    pub replace_taskbar: bool,
    pub win_key: bool,
    pub alt_tab: bool,
    pub media_keys: bool,
    /// Win+V opens our list of copied things.
    pub clips_key: bool,
    /// Win+. opens emoji and signs.
    pub emoji_key: bool,
    /// Win+Shift+S takes a screenshot, Win+Z puts a window into a part of the screen, Win+G shows what one needs while playing, and
    /// Win+H writes what is said.
    pub snip_key: bool,
    pub snap_key: bool,
    pub game_key: bool,
    pub voice_key: bool,
    /// Win+E opens FileDeck, where that is installed.
    pub files_key: bool,
    /// The right-click menus of Windows are shown in our look, those of other programs as they are.
    pub own_menus: bool,
    /// The user's own key for KLIPY, where the GIFs come from. Without one nothing is asked there.
    pub gif_key: String,
    /// Win+Shift+T reads text from the screen.
    pub text_key: bool,
    /// Win+Shift+R records the screen.
    pub record_key: bool,
    /// Win+Shift+C picks a colour. Other programs like these keys too.
    pub colour_key: bool,
    /// What a picked colour is copied as: one of `tints::CODES`.
    pub colour_code: String,
    /// Show the colour with its relatives and codes after picking.
    pub colour_panel: bool,
    /// Windows can be saved together and brought back.
    pub groups: bool,
    /// Play through Bluetooth headphones and speakers as soon as they connect.
    pub follow_bluetooth: bool,
    pub clock: Clock,
    /// The clock on the bar shows them too.
    pub seconds: bool,
    pub week_starts_monday: bool,
    /// New versions are looked for on GitHub and installed. Off: nothing is asked there.
    pub updates: bool,
    pub welcomed: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    pub theme: Theme,
    pub glass: Glass,
    /// 0.3 (clear) – 0.95 (nearly solid).
    pub tint: f32,
    /// `#rrggbb`; empty follows the wallpaper.
    pub accent: String,
    pub font: String,
    pub style: MotionStyle,
    pub speed: MotionSpeed,
    pub marquee: bool,
    pub album_colour: bool,
    /// Bars that dance to the music in the pill.
    pub wave: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Bar {
    pub edge: Edge,
    pub order: Vec<Island>,
    pub all_screens: bool,
    pub hide: Hide,
    /// Only while the bar never hides.
    pub reserve_space: bool,
    pub magnify: bool,
    /// Panels grow out of the bar instead of floating above it.
    pub grow: bool,
    pub labels: bool,
    /// A button for the programs in the background, beside the quick settings.
    pub tray: bool,
    /// The icons of those programs, in the order they were dragged into: see `tray_order`.
    pub tray_order: Vec<String>,
    /// The language of the keyboard, when there is more than one.
    pub language: bool,
    /// App ids. `None` until the first change: then the taskbar's own pins are used.
    pub pins: Option<Vec<String>>,
    pub hidden_apps: Vec<String>,
    pub icons: BTreeMap<String, String>,
    /// The menu of an app has what was opened with it, and its own tasks.
    pub jumps: bool,
    /// Icons show how far a program is with something.
    pub progress: bool,
    /// Icons show how many messages wait.
    pub counts: bool,
    pub start_pins: Option<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Home {
    /// Brightness and volume.
    pub levels: bool,
    pub media: bool,
    /// Ask netflix.com what is playing there.
    pub netflix: bool,
    /// Ask tvmaze.com for the names of episodes that netflix.com leaves out.
    pub episodes: bool,
    pub timer: bool,
    pub stash: bool,
    /// In the panel of the clock, as is the next one.
    pub todo: bool,
    /// Say when something the user added begins.
    pub remind: bool,
    pub notifications: bool,
    pub focus_minutes: i64,
    /// The time in other places.
    pub clocks: Vec<City>,
}

/// A place, and the time zone it is in, as Windows calls it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct City {
    pub name: String,
    pub zone: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WeatherCfg {
    pub town: Option<Town>,
    pub units: Units,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SearchCfg {
    pub engine: Engine,
    pub files: bool,
    /// With our own list of them, instead of the one Windows keeps of some.
    pub own: bool,
    pub recent: bool,
    /// Every app below the pins in Start; without it the search still finds them.
    pub all_apps: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Alerts {
    pub do_not_disturb: bool,
    /// Quiet while others can see the screen.
    pub quiet_shared: bool,
    /// Some are shown while the others wait: those in `through`.
    pub let_through: bool,
    pub through: Vec<Through>,
    /// Even over a window that is full screen.
    pub through_full: bool,
    pub in_pill: bool,
    pub codes: bool,
    pub seconds: u32,
    pub agents: Agents,
    /// Screenshots wait in the pill for a moment, to be dragged somewhere.
    pub shots: bool,
    /// A file that was downloaded can be opened from the pill.
    pub downloads: bool,
    /// A notification can be told to come back later.
    pub snooze: bool,
    pub muted: Vec<String>,
    /// Say when a charging battery reaches this, in percent; 0 for never.
    pub unplug_at: u8,
}

/// An app, or one person in it, that may be shown while nothing else is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Through {
    /// What Windows calls it; on the phone its name, after [`Through::PHONE`].
    pub app: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub who: Option<String>,
}
impl Through {
    pub const PHONE: &str = "phone:";
    pub fn fits(&self, app: &str, title: &str) -> bool {
        self.app == app && self.who.as_ref().is_none_or(|w| w.trim().to_lowercase() == title.trim().to_lowercase())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Games {
    pub step_aside: bool,
    pub exes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Feeds {
    pub github: String,
    pub calendars: Vec<String>,
    /// So many minutes before something in them begins the pill tells; 0 for never.
    pub remind_minutes: i64,
    pub clipboard: bool,
    /// Leave out what looks like a password, a key or a token.
    pub skip_secrets: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ai {
    /// Read what T3 Code knows.
    pub t3: bool,
    /// Read what the Claude app and Claude Code tell.
    pub claude: bool,
    pub codex: bool,
    /// Files and https addresses with numbers of one's own.
    pub sources: Vec<String>,
    pub number: Number,
    pub count: Count,
    pub detail: Detail,
    pub warn: bool,
    /// By account. For the others see `usage::seats`.
    pub accounts: BTreeMap<String, Seat>,
}

/// The other Deck apps.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Deck {
    pub on: bool,
    /// These are left alone.
    pub off: Vec<DeckApp>,
    /// A ringing phone shows in the pill.
    pub calls: bool,
    /// Messages can be answered from here.
    pub replies: bool,
    /// Notifications of the phone have the buttons of their app.
    pub buttons: bool,
    /// Missed calls are marked on the bar, with a button to call back.
    pub missed: bool,
    /// The last calls stand above the people in the panel of the phone.
    pub recent: bool,
}
impl Default for Deck {
    fn default() -> Self {
        Self { on: true, off: vec![], calls: true, replies: true, buttons: true, missed: true, recent: true }
    }
}
impl Deck {
    pub fn uses(&self, a: DeckApp) -> bool {
        self.on && !self.off.contains(&a)
    }
}

/// What lies on the desktop.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Desk {
    pub on: bool,
    pub show: Vec<Gadget>,
    /// They cannot be dragged.
    pub locked: bool,
    /// Where each was dragged to, in pixels of the desktop: `clock = [1710, 0]`. The others stand in a column on the right.
    pub places: BTreeMap<String, (i32, i32)>,
    /// Shown as the address; empty shows the name of the network instead.
    pub network_text: String,
    /// What a click on "Network" opens; empty for the settings of Windows.
    pub network_link: String,
}
impl Default for Desk {
    fn default() -> Self {
        Self { on: true, show: Gadget::ALL.to_vec(), locked: false, places: BTreeMap::new(), network_text: String::new(), network_link: String::new() }
    }
}
impl Desk {
    /// In their order from the top.
    pub fn shown(&self) -> Vec<Gadget> {
        Gadget::ALL.iter().copied().filter(|g| self.on && self.show.contains(g)).collect()
    }
}
impl Gadget {
    pub fn name(self) -> &'static str {
        match self {
            Gadget::Clock => "clock",
            Gadget::System => "system",
            Gadget::Network => "network",
            Gadget::Disk => "disk",
            Gadget::Bin => "bin",
        }
    }
}

/// The edges of the touchpad.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pad {
    pub on: bool,
    pub left: Edging,
    pub right: Edging,
    /// Swipes and taps along the top are for the music.
    pub top: bool,
    /// In percent of the width of the touchpad.
    pub width: u32,
    /// How much of the range the whole height is, in percent.
    pub speed: u32,
    /// How soon it answers, 1–5.
    pub sensitivity: u32,
    pub hold_pointer: bool,
}
impl Default for Pad {
    fn default() -> Self {
        Self { on: true, left: Edging::Brightness, right: Edging::Volume, top: true, width: 10, speed: 100, sensitivity: 3, hold_pointer: true }
    }
}
impl Pad {
    /// `None` when there is nothing to do, and then nothing is read either. `music`: there is some to control.
    pub fn setup(&self, music: bool) -> Option<crate::pad::Setup> {
        let (left, right) = (self.left != Edging::Nothing, self.right != Edging::Nothing);
        let top = self.top && music;
        let start = [0.08, 0.05, 0.03, 0.02, 0.01][self.sensitivity.clamp(1, 5) as usize - 1];
        (self.on && (left || right || top)).then_some(crate::pad::Setup { left, right, top, width: self.width as f32 / 100.0, start, hold: self.hold_pointer })
    }
}

impl Default for General {
    fn default() -> Self {
        Self {
            name: String::new(),
            size: Size::Normal,
            replace_taskbar: true,
            win_key: true,
            alt_tab: true,
            media_keys: true,
            clips_key: true,
            emoji_key: true,
            snip_key: true,
            snap_key: true,
            game_key: true,
            voice_key: true,
            files_key: true,
            own_menus: true,
            gif_key: String::new(),
            text_key: true,
            record_key: true,
            colour_key: false,
            colour_code: "HEX".into(),
            colour_panel: true,
            groups: true,
            follow_bluetooth: true,
            clock: Clock::Auto,
            seconds: false,
            week_starts_monday: true,
            updates: true,
            welcomed: false,
        }
    }
}
impl Default for Look {
    fn default() -> Self {
        Self {
            theme: Theme::Auto,
            glass: Glass::Solid,
            tint: 0.62,
            accent: crate::color::Palette::DECK.into(),
            font: String::new(),
            style: MotionStyle::Springy,
            speed: MotionSpeed::Normal,
            marquee: true,
            album_colour: true,
            wave: true,
        }
    }
}
impl Default for Bar {
    fn default() -> Self {
        use Island::*;
        Self {
            edge: Edge::Bottom,
            order: vec![Disk, Memory, Cpu, Status, Pill, Apps, Ai],
            all_screens: true,
            hide: Hide::Never,
            reserve_space: true,
            magnify: true,
            grow: false,
            labels: true,
            tray: false,
            tray_order: vec![],
            language: true,
            pins: None,
            hidden_apps: vec![],
            icons: BTreeMap::new(),
            jumps: true,
            progress: true,
            counts: true,
            start_pins: None,
        }
    }
}
impl Default for Home {
    fn default() -> Self {
        Self { levels: true, media: true, netflix: false, episodes: false, timer: true, stash: true, todo: true, remind: true, notifications: true, focus_minutes: 25, clocks: vec![] }
    }
}
impl Default for WeatherCfg {
    fn default() -> Self {
        Self { town: None, units: Units::Celsius }
    }
}
impl Default for SearchCfg {
    fn default() -> Self {
        Self { engine: Engine::Google, files: true, own: true, recent: true, all_apps: true }
    }
}
impl Default for Alerts {
    fn default() -> Self {
        Self {
            do_not_disturb: false,
            quiet_shared: true,
            let_through: true,
            through: vec![],
            through_full: false,
            in_pill: true,
            codes: true,
            seconds: 6,
            agents: Agents::Off,
            shots: true,
            downloads: true,
            snooze: true,
            muted: vec![],
            unplug_at: 80,
        }
    }
}
impl Default for Games {
    fn default() -> Self {
        Self { step_aside: true, exes: vec![] }
    }
}
impl Default for Feeds {
    fn default() -> Self {
        Self { github: String::new(), calendars: vec![], remind_minutes: 10, clipboard: true, skip_secrets: true }
    }
}

impl Default for Ai {
    fn default() -> Self {
        Self { t3: true, claude: true, codex: true, sources: vec![], number: Number::Both, count: Count::Left, detail: Detail::Rings, warn: true, accounts: BTreeMap::new() }
    }
}
impl Ai {
    /// What to show for a limit of which this share, 0–1, is used.
    pub fn shown(&self, used: f32) -> f32 {
        match self.count {
            Count::Left => 1.0 - used,
            Count::Used => used,
        }
    }
}
/// What is switched off must not only be out of sight but do nothing at all. Where that takes more than one switch:
impl Config {
    pub fn shows(&self, i: Island) -> bool {
        self.bar.order.contains(&i)
    }
    /// Does anything look at the notifications?
    pub fn wants_notes(&self) -> bool {
        self.home.notifications || self.alerts.in_pill || self.alerts.codes
    }
    /// Does anything look at the limits of the AI accounts?
    pub fn wants_limits(&self) -> bool {
        self.shows(Island::Ai) || self.ai.warn
    }
    /// The calendars to fetch.
    pub fn calendars(&self) -> &[String] {
        &self.feeds.calendars
    }
    /// The GitHub account to ask about; empty for none.
    pub fn github(&self) -> &str {
        if self.shows(Island::Github) {
            &self.feeds.github
        } else {
            ""
        }
    }
}
impl Config {
    /// One bad value must not throw away the whole file, so each section is read on its own.
    pub fn parse(text: &str) -> Config {
        let Ok(t) = text.parse::<toml::Table>() else { return Config::default() };
        fn section<T: for<'a> Deserialize<'a> + Default + Serialize>(t: &toml::Table, k: &str) -> T {
            let Some(v) = t.get(k) else { return T::default() };
            if let Ok(x) = v.clone().try_into() {
                return x;
            }
            // Drop the keys that do not parse, keep the rest.
            let mut good = toml::Table::new();
            for (key, val) in v.as_table().into_iter().flatten() {
                let mut one = toml::Table::new();
                one.insert(key.clone(), val.clone());
                if toml::Value::Table(one).try_into::<T>().is_ok() {
                    good.insert(key.clone(), val.clone());
                }
            }
            toml::Value::Table(good).try_into().unwrap_or_default()
        }
        let mut c = Config {
            general: section(&t, "general"),
            look: section(&t, "look"),
            bar: section(&t, "bar"),
            home: section(&t, "home"),
            weather: section(&t, "weather"),
            search: section(&t, "search"),
            alerts: section(&t, "alerts"),
            games: section(&t, "games"),
            feeds: section(&t, "feeds"),
            ai: section(&t, "ai"),
            desk: section(&t, "desk"),
            pad: section(&t, "pad"),
            deck: section(&t, "deck"),
            record: section(&t, "record"),
        };
        c.repair();
        c
    }
    pub fn repair(&mut self) {
        let mut seen = std::collections::HashSet::new();
        self.bar.order.retain(|i| seen.insert(*i));
        for (must, at) in [(Island::Pill, self.bar.order.len() / 2), (Island::Status, 0), (Island::Apps, usize::MAX)] {
            if !self.bar.order.contains(&must) {
                self.bar.order.insert(at.min(self.bar.order.len()), must);
            }
        }
        self.look.tint = if self.look.tint.is_finite() { self.look.tint.clamp(0.3, 0.95) } else { 0.62 };
        if !self.look.accent.is_empty() && Color::parse(&self.look.accent).is_none() {
            self.look.accent.clear();
        }
        self.pad.width = self.pad.width.clamp(4, 25);
        self.pad.speed = self.pad.speed.clamp(25, 300);
        self.pad.sensitivity = self.pad.sensitivity.clamp(1, 5);
        self.alerts.unplug_at = self.alerts.unplug_at.min(100);
        self.alerts.seconds = self.alerts.seconds.clamp(2, 60);
        self.home.focus_minutes = self.home.focus_minutes.clamp(1, 240);
    }
    pub fn load(path: &Path) -> Config {
        let Some(t) = crate::store::read(path) else { return Config::default() };
        if t.parse::<toml::Table>().is_err() {
            // A slip made by hand would otherwise be lost for good with the next change.
            let _ = std::fs::copy(path, path.with_extension("broken.toml"));
        }
        Config::parse(&t)
    }
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let text = toml::to_string_pretty(self).map_err(std::io::Error::other)?;
        crate::store::write_atomic(path, text.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_desktop_and_the_touchpad_survive_a_file() {
        let mut c = Config::default();
        c.desk.places.insert(Gadget::Clock.name().into(), (1710, -5));
        c.desk.show.retain(|g| *g != Gadget::Bin);
        c.pad.right = Edging::Nothing;
        assert_eq!(Config::parse(&toml::to_string(&c).unwrap()), c);
        assert_eq!(c.desk.shown(), [Gadget::Clock, Gadget::System, Gadget::Network, Gadget::Disk]);
        assert!(c.pad.setup(false).is_some_and(|s| s.left && !s.right && !s.top));
        (c.desk.on, c.pad.on) = (false, false);
        assert!(c.desk.shown().is_empty() && c.pad.setup(true).is_none());
        assert_eq!(Config::parse("[pad]\nwidth = 90\nsensitivity = 0").pad.setup(true).map(|s| (s.width, s.start)), Some((0.25, 0.08)));
    }
    #[test]
    fn what_is_switched_off_is_not_asked_for() {
        let mut c = Config::default();
        c.feeds.calendars = vec!["https://a".into()];
        c.feeds.github = "me".into();
        assert_eq!((c.calendars().len(), c.github()), (1, ""), "the island is not on the bar");
        c.bar.order.push(Island::Github);
        assert_eq!(c.github(), "me");
        assert!(c.wants_notes() && c.wants_limits());
        (c.home.notifications, c.alerts.in_pill) = (false, false);
        assert!(c.wants_notes(), "login codes come from them");
        c.alerts.codes = false;
        assert!(!c.wants_notes());
        c.bar.order.retain(|i| *i != Island::Ai);
        assert!(c.wants_limits(), "it still warns");
        c.ai.warn = false;
        assert!(!c.wants_limits());
    }
    #[test]
    fn a_deck_app_can_be_left_alone() {
        let mut c = Config::parse("[deck]\noff = [\"chat\"]\n[general]\nlanguage = \"pl\"\nname = \"Ola\"");
        assert!(c.deck.uses(DeckApp::Plan) && !c.deck.uses(DeckApp::Chat));
        assert_eq!(c.general.name, "Ola", "what older versions wrote does no harm");
        c.deck.on = false;
        assert!(DeckApp::ALL.iter().all(|a| !c.deck.uses(*a)));
    }
    #[test]
    fn round_trip() {
        let mut c = Config::default();
        c.bar.icons.insert("app".into(), "C:\\x.png".into());
        c.weather.town = Some(Town { name: "Łódź".into(), region: "PL".into(), lat: 51.7, lon: 19.4 });
        c.bar.pins = Some(vec!["a".into()]);
        assert!(!c.bar.order.contains(&Island::ShowDesktop));
        c.bar.order.push(Island::ShowDesktop);
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
    }
    #[test]
    fn one_bad_value_costs_one_value() {
        let c = Config::parse("[look]\ntint = \"lots\"\nglass = \"solid\"\n[general]\nname = \"Ola\"\nsize = \"gigantic\"\n[bar]\norder = [\"cpu\", \"cpu\"]\n");
        assert_eq!((c.look.glass, c.look.tint, c.general.name.as_str(), c.general.size), (Glass::Solid, 0.62, "Ola", Size::Normal));
        for must in [Island::Pill, Island::Apps, Island::Status] {
            assert_eq!(c.bar.order.iter().filter(|i| **i == must).count(), 1);
        }
        assert_eq!(Config::parse("not toml ["), Config::default());
    }
    #[test]
    fn limits_count_down_unless_told_otherwise() {
        let ai = |s: &str| Config::parse(s).ai;
        assert_eq!((ai("").shown(0.25), ai("[ai]\ncount = \"used\"\n").shown(0.25)), (0.75, 0.25));
    }
    #[test]
    fn a_broken_file_is_kept() {
        let p = std::env::temp_dir().join(format!("bardeck-{}.toml", std::process::id()));
        std::fs::write(&p, "[look\ntint = 0.5").unwrap();
        assert_eq!(Config::load(&p), Config::default());
        let copy = p.with_extension("broken.toml");
        assert_eq!(std::fs::read_to_string(&copy).unwrap(), "[look\ntint = 0.5");
        let _ = (std::fs::remove_file(p), std::fs::remove_file(copy));
    }
    #[test]
    fn values_are_clamped() {
        let c = Config::parse("[look]\ntint = 9.0\naccent = \"red\"\n[alerts]\nseconds = 0\n");
        assert_eq!((c.look.tint, c.look.accent.as_str(), c.alerts.seconds), (0.95, "", 2));
    }
}
