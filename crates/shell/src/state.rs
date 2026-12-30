//! Everything the interface can show, and everything it can ask for.
use bardeck_compose::Bitmap;
use bardeck_core::agents::{Agent, Phase};
use bardeck_core::color::{Color, Palette};
use bardeck_core::config::{Agents, Config, DeckApp, Gadget, Island, Through};
use bardeck_core::date::{minutes, Date};
use bardeck_core::deck::{Call, Contact, Device, Game, Note, Phones, Song, Switch, Version};
use bardeck_core::edit::TextBox;
use bardeck_core::feeds::{Town, Weather};
use bardeck_core::groups::Group;
use bardeck_core::ics::Event;
use bardeck_core::release::{self, Release};
use bardeck_core::stash::{Sort, Stash};
use bardeck_core::store::{OwnEvent, ScreenTime, Todo};
use bardeck_core::tasks::Task;
use bardeck_core::usage::Plan;
use bardeck_platform as os;
use bardeck_platform::image::Pixels;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Something that can be shown in a piece of glass.
#[derive(Clone, Debug, PartialEq)]
pub enum What {
    Island(Island),
    /// Something on the desktop.
    Gadget(Gadget),
    Home,
    /// The date and time, the calendar, and what is planned or to be done.
    Clock,
    Start,
    Code,
    /// What was copied, to choose from.
    Clips,
    /// Win+.: emoji and signs.
    Emoji,
    /// Win+R: a line to run.
    Run,
    /// Win+Z: parts of the screen for a window.
    Snap,
    /// A new version, and what is new in it.
    Update,
    /// Win+G: at hand while playing.
    Game,
    /// Win+H: what is being said. The only panel that leaves the keyboard where it is.
    Voice,
    /// The screenshot that was just taken.
    Shot,
    /// Windows that were saved together.
    Groups,
    /// The colour that was picked.
    Colour,
    Switcher,
    Quick(Quick),
    Widget(Island),
    Weather,
    /// The windows of one app.
    Windows(String),
    /// One of them, taken from there by the pointer.
    Carried(isize),
    Menu(Menu),
    Tip(String),
    Settings(Page),
    Welcome(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quick {
    Main,
    /// Programs that have only an icon.
    Tray,
    Notes,
    Wifi,
    Bluetooth,
    /// Wireless screens.
    Cast,
    /// What a second screen shows.
    Project,
    Sound,
    Power,
    /// Help with seeing, hearing and typing.
    Ease,
    Vpn,
}

/// A colour as the sliders move it: a grey or a black still remembers its hue.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tone {
    pub h: f32,
    pub s: f32,
    pub l: f32,
    /// Exactly as it was picked, until a slider moves.
    pub exact: Option<bardeck_core::color::Color>,
}
impl Tone {
    pub fn of(c: bardeck_core::color::Color) -> Tone {
        let (h, s, l) = c.hsl();
        Tone { h, s, l, exact: Some(c) }
    }
    pub fn rgb(&self) -> bardeck_core::color::Color {
        self.exact.unwrap_or_else(|| bardeck_core::color::Color::from_hsl(self.h, self.s, self.l))
    }
}
/// How many picked colours are remembered.
pub const COLOURS: usize = 10;

/// What a right click can be about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Island(Island),
    Weather,
    Tray,
    Quick,
    Language,
    Wifi,
    Bluetooth,
    Sound,
    Energy,
    Screen,
    Look,
    Notes,
    Clock,
    Home,
    Music,
    Timer,
    Stash,
    Search,
    Call,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Menu {
    App(String),
    StartApp(String),
    /// Asks first: many uninstallers do not.
    Uninstall(String),
    File(String),
    Bar,
    Power,
    /// The same as `Power`, with letters, from the one of the Start button.
    Leave,
    /// Of the Start button and Win+X: about all of this, and the tools of Windows.
    Start,
    /// Of one thing on the bar or in a panel.
    Part(Part),
    Note(u32),
    Stash(u64),
    /// A program that may have nothing but its icon in the notification area.
    Tray(u32),
    /// One of Windows, by its window.
    Native(isize),
    Gadget(Gadget),
    /// One window, among all of them.
    Window(isize),
    /// A desktop of Windows.
    Desktop(u128),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    General,
    Look,
    Bar,
    Home,
    Search,
    Alerts,
    Keys,
    Desktop,
    Pad,
    Ai,
    Feeds,
    Phone,
    Deck,
    Privacy,
    System,
    Support,
}
impl Page {
    /// Its own ones first, then those every Deck app has, in the same order everywhere.
    pub const ALL: [Page; 16] = [
        Page::General,
        Page::Bar,
        Page::Home,
        Page::Search,
        Page::Alerts,
        Page::Keys,
        Page::Desktop,
        Page::Pad,
        Page::Ai,
        Page::Feeds,
        Page::Phone,
        Page::Deck,
        Page::Privacy,
        Page::Look,
        Page::System,
        Page::Support,
    ];
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Stash,
    Notes,
}

/// Something on the calendar.
#[derive(Clone, Debug, PartialEq)]
pub struct Planned {
    /// Local seconds. What has no time takes the whole day.
    pub start: i64,
    pub end: i64,
    pub title: String,
    pub place: String,
    /// The address, if it is a video call.
    pub link: Option<String>,
    pub picture: Option<String>,
    pub from: Origin,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    Calendar,
    /// By its number among the own events, or the to-dos.
    Own(usize),
    Todo(usize),
}
impl Planned {
    fn own(i: usize, e: &OwnEvent) -> Planned {
        Planned { start: e.start, end: e.start, title: e.title.clone(), place: String::new(), link: None, picture: e.picture.clone(), from: Origin::Own(i) }
    }
    fn todo(i: usize, t: &Todo) -> Planned {
        Planned { start: t.day.at(0), end: t.day.add(1).at(0), title: t.text.clone(), place: String::new(), link: None, picture: t.picture.clone(), from: Origin::Todo(i) }
    }
    pub fn all_day(&self) -> bool {
        self.end - self.start >= 86400 || minutes(self.start) == 0 && (self.from != Origin::Calendar || self.end > self.start && minutes(self.end) == 0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Field {
    Search,
    /// Takes appointments, reminders and to-dos.
    Agenda,
    Timer,
    WifiPassword,
    Town,
    Github,
    Calendar,
    /// A file or address with limits.
    Limits,
    Name,
    Font,
    Filter,
    /// The search in what was copied.
    Clips,
    Emoji,
    /// The user's key for KLIPY.
    GifKey,
    /// What Win+R is to run.
    Run,
    /// The name of a group of windows.
    Group,
    /// Whom to call.
    Phone,
    /// The search through all the settings.
    Settings,
    /// An answer to a message.
    Reply,
    /// The new name of a desktop.
    Desktop,
    /// A place for another clock.
    City,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Slide {
    Volume,
    Brightness(isize),
    App(String),
    Seek,
    Tint,
    /// Hue, saturation or lightness of the picked colour.
    Colour(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Session {
    Lock,
    Sleep,
    Hibernate,
    SignOut,
    Restart,
    ShutDown,
}

/// A change to the settings.
pub type Change = Rc<dyn Fn(&mut Config)>;

/// Which programs of Claude tell its limits. Claude Code has to be connected; the app is read as well then.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Claude {
    Off,
    App,
    Code,
}

/// What happens when something is clicked.
#[derive(Clone)]
pub enum Act {
    None,
    /// A new window of FileDeck, or of the File Explorer.
    Files,
    Open(What),
    Toggle(What),
    Close,
    App(String),
    Windows(String),
    Launch(String),
    Admin(String),
    NewWindow(String),
    Pin(String),
    Unpin(String),
    StartPin(String, bool),
    Uninstall(String),
    HideApp(String),
    ChooseIcon(String),
    ResetIcon(String),
    CloseApp(String),
    EndTask(String),
    EndProcess(u32),
    Window(isize),
    CloseWindow(isize),
    Media(os::media::Cmd),
    /// A button of a program under the picture of its window.
    Control(isize, u32),
    Timer(i64),
    Focus,
    TimerPause,
    TimerStop,
    Tab(Tab),
    /// Copy it and put it where the user was writing.
    Paste(u64),
    StashCopy(u64),
    StashPin(u64),
    StashDelete(u64),
    StashClear,
    Sort(Sort),
    /// Draw on a picture.
    Edit(String),
    TodoDone(usize),
    TodoDelete(usize),
    NoteOpen(u32),
    /// Go to a video call.
    Join(String),
    /// Show a thread of T3 Code.
    Agent(String),
    NoteDismiss(u32),
    /// Take the pasted picture away again.
    Unpaste,
    /// Those of the phone, or all the others.
    NotesClear(bool),
    CopyCode,
    Day(Date),
    EventDelete(usize),
    /// The user has seen that it is time.
    Reminded(usize),
    /// Say it again a little later.
    RemindLater(usize),
    Field(Field),
    Submit(Field),
    Slide(Slide),
    Result(usize),
    Session(Session),
    Wifi(bool),
    RefreshWifi,
    /// Type it where the user was: a place for `emoji::get`.
    Emoji(usize),
    EmojiGroup(usize),
    EmojiTone(u8),
    /// Put this one of the GIFs where the user was.
    Gif(usize),
    /// Put the window into that part of that layout, another one into the next part, or nothing.
    Snap(usize, usize),
    SnapNext(isize),
    SnapSkip,
    LookForUpdate,
    /// Install the version that was found.
    Update,
    /// Take a screenshot.
    Snip,
    /// Listen, or stop it; or leave it to Windows.
    Listen,
    WindowsVoice,
    /// Run this line; as administrator?
    Run(String, bool),
    /// Do not offer that one again.
    RunForget(usize),
    Project(os::project::Way),
    /// Show the desktop on the wireless screen with that name, or open the page of Windows for it.
    Cast(Option<String>),
    Bluetooth(bool),
    Connect(String, bool),
    Disconnect,
    Output(String),
    Mute,
    MuteApp(String, bool),
    Mode(os::power::Mode),
    Plan(u128),
    Tray(usize),
    TrayMenu(usize),
    /// A line of a menu of Windows.
    Native(isize, usize),
    NativeBack,
    Wallpaper(String),
    ScreenDay(i64),
    Url(String),
    Reveal(String),
    Copy(String),
    Town(Town),
    Set(Change),
    Autostart(bool),
    /// A shortcut to BarDeck, there or not.
    Shortcut(crate::install::Link, bool),
    /// Take BarDeck off this PC. Whoever does it asks first.
    Remove,
    Claude(Claude),
    ColorPicker,
    Colour(bardeck_core::color::Color),
    ColourCopy(&'static str),
    /// What picking copies from now on.
    ColourCode(&'static str),
    /// Type in this language.
    Language(isize),
    /// Record the screen, as a GIF if so; or stop.
    Record(bool),
    /// Write an answer to a message of the phone.
    Reply(u32),
    /// Press a button of a notification of the phone.
    Press(u32, u32),
    Snooze(u32, crate::snooze::Wait),
    /// All that was told to come later, now.
    BringBack,
    /// Read the text in a part of the screen, or in a picture.
    ReadScreen,
    ReadPicture(String),
    /// Bring a group of windows back, save one under a name, forget one.
    Group(String),
    GroupKeep(String),
    GroupDelete(String),
    /// Open another Deck app, perhaps with something for it.
    Deck(DeckApp, Vec<String>),
    /// Have it do something without showing itself, and what the pill says then.
    Tell(DeckApp, Vec<String>, String),
    /// Wake a device: name and address.
    Wake(String, String),
    /// Take the call, or not.
    Answer(bool),
    Quit,
    RestartExplorer,
    FullMenus(bool),
    ShowDesktop,
    EmptyBin,
    /// Something out of the list of an app.
    Jump(String, bardeck_core::jumps::To),
    Desktop(os::desktops::Cmd),
    /// Give a desktop another name, or leave it.
    DesktopName(Option<u128>),
    Air(os::air::Cmd),
    MuteMic(bool),
    Ease(os::ease::Keys, bool),
    /// Make a drive ready to be taken out.
    Eject(char),
    AddCity(bardeck_core::config::City),
}

/// One of the buttons under the picture of a window.
pub struct Control {
    pub button: os::thumbs::Button,
    /// Its picture on a dark and on a light background.
    pub faces: Option<[Rc<Bitmap>; 2]>,
}
impl Control {
    pub fn new(button: os::thumbs::Button) -> Control {
        let faces = button.image.as_ref().map(|p| {
            // Most are white signs made for a dark taskbar; those are drawn dark on a light one. A black one the other way round.
            let sign = p.bgra.as_chunks::<4>().0.iter().all(|q| q[0].abs_diff(q[1]).max(q[1].abs_diff(q[2])) < 12);
            let face = |v: u32| {
                let of = |q: &[u8; 4]| if sign { [0, 1, 2].map(|_| (v * q[3] as u32 / 255) as u8) } else { [q[0], q[1], q[2]] };
                Bitmap::new(
                    p.w,
                    p.h,
                    p.bgra
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .flat_map(|q| {
                            let [b, g, r] = of(q);
                            [b, g, r, q[3]]
                        })
                        .collect(),
                )
            };
            [face(255), face(32)]
        });
        Control { button, faces }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum IconRef {
    Glyph(char),
    App(String),
    File(String),
}

#[derive(Clone)]
pub struct Hit {
    pub title: String,
    pub sub: String,
    pub icon: IconRef,
    pub act: Act,
    pub kind: &'static str,
    /// Further things to do: glyph, name, action.
    pub more: Vec<(char, &'static str, Act)>,
    pub score: i32,
}

#[derive(Clone, Debug)]
pub struct Timer {
    pub total: i64,
    pub ends: Instant,
    pub paused: Option<Duration>,
    pub focus: bool,
}
impl Timer {
    pub fn left(&self) -> Duration {
        self.paused.unwrap_or_else(|| self.ends.saturating_duration_since(Instant::now()))
    }
}

/// Something the pill says for a few seconds.
#[derive(Clone, Debug)]
pub struct Toast {
    pub note: os::notify::Note,
    pub until: Instant,
    /// Where a click leads.
    pub to: To,
}
#[derive(Clone, Debug, PartialEq)]
pub enum To {
    /// Whoever sent it.
    Sender,
    /// A thread of T3 Code.
    Thread(String),
    /// Something in a calendar, with the address if it is a video call.
    Event(Option<String>),
    /// A file that was downloaded.
    File(String),
    /// What is new in this version.
    Update,
}

/// New versions.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Update {
    /// The newest one GitHub has; it may be the one that is running.
    pub release: Option<Release>,
    pub stage: Stage,
    /// When GitHub answered last.
    pub looked: Option<i64>,
    /// The user asked for it, and does not want to wait for a quiet moment.
    pub by_hand: bool,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Stage {
    #[default]
    Rest,
    Looking,
    Fetching(f32),
    /// Checked, and next to the program; it takes its place in a quiet moment.
    Ready,
    Failed(String),
}
impl Update {
    /// Another version than this one.
    pub fn other(&self) -> Option<&Release> {
        self.release.as_ref().filter(|r| r.version != release::Version::own())
    }
    pub fn busy(&self) -> bool {
        matches!(self.stage, Stage::Fetching(_) | Stage::Ready)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Code {
    pub digits: String,
    pub from: String,
    pub copied: bool,
    pub until: Instant,
}

/// A screenshot the pill has on offer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shot {
    pub id: u64,
    pub until: Instant,
    /// Its picture is still on the way there.
    pub away: bool,
}

/// The page of the emoji panel after all the groups.
pub const GIFS: usize = bardeck_core::emoji::GROUPS.len();
/// Its GIFs.
#[derive(Default)]
pub struct Gifs {
    /// Goes up with every search, so late answers to an old one are known.
    pub n: u32,
    pub looking: bool,
    pub trouble: Option<String>,
    pub found: Vec<bardeck_core::gif::Gif>,
    /// The pictures of each, once they are there, and for how long each is seen.
    pub films: Vec<Vec<(Rc<Bitmap>, std::time::Duration)>>,
    pub since: Option<Instant>,
    /// This one is on its way to where the user is writing.
    pub sending: Option<usize>,
}
/// Win+Z.
#[derive(Default)]
pub struct Snap {
    /// 0 if there is none.
    pub window: isize,
    pub layouts: Vec<bardeck_core::zones::Layout>,
    /// The part of the screen for windows.
    pub area: bardeck_core::Rect,
    /// The layout that was chosen.
    pub at: Option<usize>,
    /// Which of its parts are full, and the one that is asked for now.
    pub taken: Vec<bool>,
    pub next: Option<usize>,
    pub used: Vec<isize>,
    pub others: Vec<isize>,
}
/// Win+H.
#[derive(Default)]
pub struct Voice {
    pub n: u32,
    /// Known once it listens.
    pub language: Option<String>,
    pub guess: String,
    pub said: String,
    /// It does not listen any more.
    pub end: Option<os::speech::End>,
}
/// The panel for emoji.
#[derive(Default)]
pub struct Emojis {
    pub group: usize,
    /// Where the user is writing, on that screen: the panel comes up beside it.
    pub near: Option<bardeck_core::Rect>,
    pub found: Vec<usize>,
    pub used: bardeck_core::emoji::Used,
}

/// What the pill is showing while closed; the first that applies.
#[derive(Clone, Debug, PartialEq)]
pub enum Pill {
    /// The phone rings.
    Call,
    /// Somebody is talking on it.
    OnCall,
    /// The screen is being recorded.
    Recording,
    /// Agents that wait or work, when there is nothing else to tell.
    Agents,
    /// The language the keyboard has now.
    Language(String),
    Volume,
    Brightness(f32),
    Toast,
    /// It is time for this one of the own events.
    Reminder(usize),
    Shot,
    Code,
    Timer,
    Media,
    /// When it starts, and its title.
    Next(i64, String),
    Idle,
}

/// What the phone has to say on the bar; the first that applies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnPhone {
    /// It rings.
    Call,
    /// One of its notifications has just come.
    Note,
    /// Somebody is talking on it.
    Talk,
    Rest,
}

/// What the other Deck apps have to offer.
#[derive(Clone, Default)]
pub struct Deck {
    pub apps: Vec<os::deck::Found>,
    /// Out of PlanDeck, for the calendar.
    pub planned: Arc<Vec<Event>>,
    pub notes: Arc<Vec<Note>>,
    pub songs: Arc<Vec<Song>>,
    pub contacts: Arc<Vec<Contact>>,
    pub devices: Arc<Vec<Device>>,
    pub games: Arc<Vec<Game>>,
    pub switches: Arc<Vec<Switch>>,
    pub phones: Phones,
    /// How much the battery still holds, 0–1.
    pub health: Option<f32>,
}
impl Deck {
    pub fn exe(&self, a: DeckApp) -> Option<&os::deck::Found> {
        self.apps.iter().find(|f| f.app == a)
    }
    /// Is it there, and new enough for this?
    pub fn can(&self, (a, since): (DeckApp, Version)) -> bool {
        self.exe(a).is_some_and(|f| f.version >= since)
    }
}

pub struct State {
    pub cfg: Config,
    pub look: os::util::SystemLook,
    pub pal: Palette,
    /// Taken from the wallpaper.
    pub accent: Color,
    /// Local time in seconds.
    pub now: i64,
    pub user: String,

    pub apps: Vec<os::apps::App>,
    pub wins: Vec<os::wins::Win>,
    /// Window → app id.
    pub owner: HashMap<isize, String>,
    pub names: HashMap<String, String>,
    pub active: isize,
    pub attention: HashSet<isize>,
    pub tasks: Vec<Task>,
    pub order: Vec<String>,
    pub taskbar_pins: Vec<String>,
    /// The same pins as Windows keeps them.
    pub shortcuts: Vec<bardeck_core::tasks::Shortcut>,
    pub icons: RefCell<HashMap<String, Option<Rc<Bitmap>>>>,
    pub wanted: RefCell<HashSet<String>>,
    /// How far a list was scrolled that is about to be built anew, so that it does not jump to its top.
    pub scrolled: RefCell<Option<(What, f32)>>,

    pub track: Option<os::media::Track>,
    pub cover: Option<(Arc<Pixels>, Rc<Bitmap>, Option<Color>)>,
    pub sound: os::audio::Sound,
    pub net: os::net::Net,
    pub cast: os::cast::Cast,
    pub project: os::project::Project,
    pub emoji: Emojis,
    pub gifs: Gifs,
    pub snap: Snap,
    pub voice: Voice,
    /// What was run with Win+R, the last one first.
    pub runs: Vec<String>,
    /// The language that was just chosen, and until when to say so.
    pub spoken: Option<(String, Instant)>,
    pub battery: Option<os::power::Battery>,
    pub screens: Vec<os::power::Screen>,
    pub mode: Option<os::power::Mode>,
    pub plans: Vec<os::power::Plan>,
    pub in_use: os::privacy::InUse,

    pub stats: os::stats::Stats,
    pub cpu: VecDeque<f32>,
    pub gpu: VecDeque<f32>,
    pub traffic: VecDeque<(f32, f32)>,
    pub top: Vec<os::stats::Process>,

    pub notes: Vec<os::notify::Note>,
    pub notes_denied: bool,
    pub toast: Option<Toast>,
    /// The same from the phone, which has a place of its own.
    pub phone_toast: Option<Toast>,
    /// The languages of the keyboard, and the one in use.
    pub layouts: Vec<os::language::Layout>,
    pub layout: isize,
    /// What Windows has; `notes` is what is shown.
    pub heard: Vec<os::notify::Note>,
    pub later: Vec<crate::snooze::Later>,
    /// The message that is being answered.
    pub replying: Option<u32>,
    /// Since when.
    pub recording: Option<Instant>,
    /// The threads of T3 Code, once they are known.
    pub agents: Option<Vec<Agent>>,
    pub code: Option<Code>,
    pub shot: Option<Shot>,
    pub volume_until: Option<Instant>,
    /// The brightness of this screen is being changed from the touchpad.
    pub bright: Option<(isize, Instant)>,
    pub tray: Vec<os::tray::Icon>,
    /// Window → the buttons its program puts under its picture.
    pub controls: HashMap<isize, Vec<Control>>,
    /// Window → how far it is with something, and the sign its program puts on its icon.
    pub progress: HashMap<isize, os::thumbs::Progress>,
    /// The menus of Windows that are open, the first one first.
    pub native: Vec<crate::native::Native>,
    pub signs: HashMap<isize, Rc<Bitmap>>,
    /// App → how many messages wait in it, by its own word.
    pub counts: HashMap<String, u32>,
    /// What the menu of the app that is open now has of its own.
    pub jumps: Vec<bardeck_core::jumps::Group>,
    pub desktops: os::desktops::Desktops,
    /// All windows are shown, with the desktops above them.
    pub strip: bool,
    pub renaming: Option<u128>,
    pub air: os::air::Air,
    /// Sticky, filter and toggle keys.
    pub eased: [bool; 3],
    /// Place → how many seconds its clock is ahead.
    pub clocks: Vec<(String, i64)>,
    /// The time zones of Windows, once somebody looks for one.
    pub zones: Vec<(String, String)>,
    /// An update waits for a restart.
    pub update: bool,

    pub weather: Option<Weather>,
    pub towns: Vec<Town>,
    /// Those of the calendars, and with what PlanDeck has.
    pub feeds: Vec<Event>,
    pub events: Vec<Event>,
    pub deck: Deck,
    pub groups: Vec<Group>,
    pub colour: Tone,
    /// The code of it that was copied last, as long as its panel is open.
    pub colour_copied: String,
    /// Picked before, the newest first.
    pub colours: Vec<String>,
    pub own: Vec<OwnEvent>,
    /// A picture for what is being written in the panel of the clock; empty while it is saved.
    pub pasted: Option<String>,
    /// Others see the screen, as of the last minute.
    pub shared: bool,
    pub todos: Vec<Todo>,
    pub stash: Stash,
    pub screen: ScreenTime,
    pub accounts: Vec<Plan>,
    pub found: crate::jobs::Found,
    pub github: Vec<(Date, u8, u32)>,
    pub renewal: Update,
    pub wallpaper: Option<Rc<Bitmap>>,
    pub wallpapers: Vec<String>,
    pub recent: Vec<(String, String)>,
    pub timer: Option<Timer>,

    // The interface itself.
    pub tab: Tab,
    pub day: Date,
    pub drafts: BTreeMap<Field, TextBox>,
    pub field: Option<Field>,
    pub results: Vec<Hit>,
    /// What the list of copied things shows, and which part of them.
    pub clips: Vec<u64>,
    pub sort: Sort,
    /// Which of them, in search, in that list and in the switcher.
    pub selected: usize,
    /// The second menu is open, beside its line.
    pub sub: bool,
    pub screen_day: i64,
    pub wifi_ask: Option<String>,
    pub switch: Vec<isize>,
    pub monitor: isize,
    pub claude_ready: bool,
    pub autostart: bool,
    /// The desktop and files open the full menu at once.
    pub full_menus: bool,
    /// The page of the settings seen last: that is where they open.
    pub page: Page,
    /// On the desktop, and in the Start menu.
    pub links: [bool; 2],
}

impl State {
    pub fn new(cfg: Config, look: os::util::SystemLook) -> State {
        let accent = bardeck_core::color::rgb(0x7aa2f7);
        let now = os::util::local_now();
        State {
            native: vec![],
            pal: Palette::new(true, accent, cfg.look.tint),
            cfg,
            look,
            accent,
            now,
            user: String::new(),
            apps: vec![],
            wins: vec![],
            owner: Default::default(),
            names: Default::default(),
            active: 0,
            attention: Default::default(),
            agents: None,
            tasks: vec![],
            order: vec![],
            taskbar_pins: vec![],
            shortcuts: vec![],
            icons: Default::default(),
            wanted: Default::default(),
            scrolled: Default::default(),
            track: None,
            cover: None,
            sound: Default::default(),
            net: Default::default(),
            cast: Default::default(),
            project: Default::default(),
            emoji: Default::default(),
            gifs: Default::default(),
            snap: Default::default(),
            voice: Default::default(),
            runs: vec![],
            spoken: None,
            battery: None,
            screens: vec![],
            mode: None,
            plans: vec![],
            in_use: Default::default(),
            stats: Default::default(),
            cpu: Default::default(),
            gpu: Default::default(),
            traffic: Default::default(),
            top: vec![],
            notes: vec![],
            notes_denied: false,
            toast: None,
            phone_toast: None,
            layouts: vec![],
            layout: 0,
            heard: vec![],
            later: vec![],
            replying: None,
            recording: None,
            code: None,
            shot: None,
            volume_until: None,
            bright: None,
            tray: vec![],
            controls: HashMap::new(),
            progress: HashMap::new(),
            signs: HashMap::new(),
            counts: HashMap::new(),
            jumps: vec![],
            desktops: Default::default(),
            strip: false,
            renaming: None,
            air: Default::default(),
            eased: [false; 3],
            clocks: vec![],
            zones: vec![],
            update: false,
            weather: None,
            towns: vec![],
            feeds: vec![],
            events: vec![],
            deck: Default::default(),
            groups: vec![],
            colour: Tone::of(bardeck_core::color::rgb(0x3b82f6)),
            colour_copied: String::new(),
            colours: vec![],
            own: vec![],
            pasted: None,
            shared: false,
            todos: vec![],
            stash: Default::default(),
            screen: Default::default(),
            accounts: vec![],
            found: Default::default(),
            github: vec![],
            renewal: Update::default(),
            wallpaper: None,
            wallpapers: vec![],
            recent: vec![],
            timer: None,
            tab: Tab::Stash,
            day: Date::of(now),
            drafts: Default::default(),
            field: None,
            results: vec![],
            clips: vec![],
            sort: Sort::All,
            selected: 0,
            sub: false,
            screen_day: 0,
            wifi_ask: None,
            switch: vec![],
            monitor: 0,
            claude_ready: false,
            autostart: false,
            full_menus: false,
            page: Page::General,
            links: [false; 2],
        }
    }
    pub fn today(&self) -> Date {
        Date::of(self.now)
    }
    pub fn h24(&self) -> bool {
        use bardeck_core::config::Clock;
        match self.cfg.general.clock {
            Clock::Auto => self.look.h24,
            Clock::H24 => true,
            Clock::H12 => false,
        }
    }
    pub fn clock(&self, minutes: i64) -> String {
        bardeck_core::date::clock(minutes, self.h24())
    }
    pub fn draft(&self, f: Field) -> &str {
        self.drafts.get(&f).map_or("", |t| t.text.as_str())
    }
    /// Which of the listed clips to begin with: the one copied last. Those kept for good stand above
    /// it. In a search the best is always the first.
    pub fn newest(&self) -> usize {
        let kept = |id: &u64| self.stash.get(*id).is_some_and(|i| i.pinned);
        self.clips.iter().position(|id| !kept(id)).filter(|_| self.draft(Field::Clips).trim().is_empty()).unwrap_or(0)
    }
    /// The picture for an app or file, or nothing yet; a missing one is asked for.
    pub fn icon(&self, key: &str) -> Option<Rc<Bitmap>> {
        let icons = self.icons.borrow();
        match icons.get(key) {
            Some(i) => i.clone(),
            None => {
                self.wanted.borrow_mut().insert(key.to_string());
                None
            }
        }
    }
    /// The app behind a notification. Some programs send theirs under a name of their own.
    pub fn sender(&self, n: &os::notify::Note) -> String {
        let (id, name) = (&n.aumid, &n.app);
        let under = |a: &str| id.strip_prefix(a).is_some_and(|r| r.starts_with('.'));
        let app = self.apps.iter().find(|a| a.id == *id).or_else(|| self.apps.iter().filter(|a| under(&a.id)).max_by_key(|a| a.id.len()));
        app.or_else(|| self.apps.iter().find(|a| !name.is_empty() && a.name == *name)).map_or(id, |a| &a.id).clone()
    }
    pub fn app_name(&self, id: &str) -> String {
        if let Some(a) = self.app(id) {
            return a.name.clone();
        }
        self.names.get(id).cloned().unwrap_or_else(|| os::util::file_stem(id))
    }
    pub fn app(&self, id: &str) -> Option<&os::apps::App> {
        self.apps.iter().find(|a| a.id == id)
    }
    pub fn pins(&self) -> &[String] {
        self.cfg.bar.pins.as_deref().unwrap_or(&self.taskbar_pins)
    }
    pub fn visible_track(&self) -> Option<&os::media::Track> {
        self.track.as_ref().filter(|_| self.cfg.home.media)
    }
    pub fn pill(&self) -> Pill {
        let track = self.visible_track();
        let now = Instant::now();
        let toast = self.toast.as_ref().map(|t| t.until).filter(|t| *t > now);
        let shot = self.shot.map(|s| s.until).filter(|t| *t > now);
        let call = self.call().filter(|_| !self.phone_here()).map(|c| c.ongoing);
        if call == Some(false) {
            Pill::Call
        } else if let Some((l, _)) = self.spoken.as_ref().filter(|s| s.1 > now) {
            Pill::Language(l.clone())
        } else if self.volume_until.is_some_and(|t| t > now) {
            Pill::Volume
        } else if let Some(s) = self.bright.filter(|b| b.1 > now).and_then(|b| self.screens.iter().find(|s| s.monitor == b.0)) {
            Pill::Brightness(s.level)
        } else if shot.is_some() && shot > toast {
            // Of these two whichever came last.
            Pill::Shot
        } else if toast.is_some() {
            Pill::Toast
        } else if self.code.as_ref().is_some_and(|c| c.until > now) {
            Pill::Code
        } else if let Some(i) = self.due() {
            Pill::Reminder(i)
        } else if self.recording.is_some() {
            Pill::Recording
        } else if call.is_some() {
            Pill::OnCall
        } else if self.timer.is_some() {
            Pill::Timer
        } else if track.is_some_and(|t| t.playing) {
            Pill::Media
        } else if let Some((start, title)) = self.next_event() {
            Pill::Next(start, title.into())
        } else if !self.busy_agents().is_empty() {
            Pill::Agents
        } else if track.is_some() {
            Pill::Media
        } else {
            Pill::Idle
        }
    }
    /// Who is on the phone, if that is of interest. Also during do not disturb: that is for notifications.
    pub fn call(&self) -> Option<&Call> {
        self.deck.phones.call.as_ref().filter(|_| self.cfg.deck.calls)
    }
    /// Is the phone on the bar? Then its calls and notifications are there, and nowhere else.
    pub fn phone_here(&self) -> bool {
        self.cfg.shows(Island::Phone) && self.cfg.deck.uses(DeckApp::Sync)
    }
    pub fn phone(&self) -> OnPhone {
        if !self.phone_here() {
            return OnPhone::Rest;
        }
        match self.call() {
            Some(c) if !c.ongoing => OnPhone::Call,
            _ if self.phone_toast.as_ref().is_some_and(|t| t.until > Instant::now()) => OnPhone::Note,
            Some(_) => OnPhone::Talk,
            None => OnPhone::Rest,
        }
    }
    /// Does this belong to the phone's place on the bar? SyncDeck shows its notifications under its own name.
    pub fn of_phone(&self, n: &os::notify::Note) -> bool {
        n.aumid.starts_with(os::notify::SYNC) && self.phone_here()
    }
    /// One of the notifications, in the list or shown just now.
    pub fn note(&self, id: u32) -> Option<&os::notify::Note> {
        self.notes.iter().chain(self.toast.iter().chain(&self.phone_toast).map(|t| &t.note)).find(|n| n.id == id)
    }
    pub fn phone_connected(&self) -> bool {
        self.deck.phones.first().is_some_and(|p| p.connected)
    }
    /// What an app is called in the list of those that may always be shown.
    pub fn through_name(n: &os::notify::Note) -> Option<String> {
        match &n.phone {
            Some(p) if !p.app.is_empty() => Some(format!("{}{}", Through::PHONE, p.app)),
            _ => Some(n.aumid.clone()).filter(|a| !a.is_empty() && !a.starts_with(os::notify::SYNC)),
        }
    }
    /// May it be shown although nothing else is?
    pub fn lets_through(&self, n: &os::notify::Note) -> bool {
        let a = &self.cfg.alerts;
        a.let_through && !a.through.is_empty() && Self::through_name(n).is_some_and(|app| a.through.iter().any(|t| t.fits(&app, &n.title)))
    }
    /// The notifications of the phone, or all the others.
    pub fn notes_of(&self, phone: bool) -> impl Iterator<Item = &os::notify::Note> {
        self.notes.iter().filter(move |n| self.of_phone(n) == phone)
    }
    /// Can it be answered from here?
    pub fn answerable(&self, n: &os::notify::Note) -> bool {
        n.phone.as_ref().is_some_and(|p| p.reply) && self.cfg.deck.replies && self.deck.can(bardeck_core::deck::REPLY) && self.phone_connected()
    }
    /// The buttons of its app. A missed call has a better one of ours.
    pub fn buttons<'a>(&self, n: &'a os::notify::Note) -> &'a [(u32, String)] {
        let there = self.cfg.deck.buttons && self.deck.can(bardeck_core::deck::PRESS) && self.phone_connected();
        n.phone.as_ref().filter(|_| there && !self.missed(n)).map_or(&[], |p| &p.buttons)
    }
    pub fn missed(&self, n: &os::notify::Note) -> bool {
        self.cfg.deck.missed && n.phone.as_ref().is_some_and(|p| p.missed)
    }
    /// How many wait for their time.
    pub fn waiting(&self) -> usize {
        self.later.iter().filter(|l| !l.back).count()
    }
    pub fn merge_events(&mut self) {
        self.events = self.feeds.iter().chain(self.deck.planned.iter()).cloned().collect();
        self.events.sort_by_key(|e| e.start);
    }
    /// T3 Code, if it is installed.
    pub fn t3(&self) -> Option<&os::apps::App> {
        self.apps.iter().find(|a| a.name.starts_with("T3 Code"))
    }
    /// The agents that wait for the user, or else those at work, if that is of interest.
    pub fn busy_agents(&self) -> Vec<&Agent> {
        let all = || self.agents.iter().flatten();
        let waiting: Vec<_> = all().filter(|a| a.phase.waits()).collect();
        if waiting.is_empty() && self.cfg.alerts.agents == Agents::All {
            all().filter(|a| a.phase == Phase::Working).collect()
        } else {
            waiting
        }
    }
    /// How far an app is with something: the window that has most of it still to do.
    pub fn progress_of(&self, t: &Task) -> Option<os::thumbs::Progress> {
        let all = t.windows.iter().filter_map(|w| self.progress.get(w)).filter(|_| self.cfg.bar.progress);
        let mut p = all.min_by(|a, b| a.done.unwrap_or(2.0).total_cmp(&b.done.unwrap_or(2.0))).copied()?;
        // A player shows its song there, but tells how far it is only now and then.
        if let Some(song) = self.song().filter(|s| t.windows.contains(&s.0)) {
            p.done = Some(song.1);
        }
        Some(p)
    }
    /// A window of the player with progress on its icon, how far the song is, and when that is next seen to move.
    pub fn song(&self) -> Option<(isize, f32, Duration)> {
        /// As many steps as can be told apart on an icon.
        const STEPS: f64 = 56.0;
        let t = self.track.as_ref().filter(|t| self.cfg.bar.progress && t.playing && t.duration > 0.0 && !bardeck_core::tasks::is_browser(&t.app))?;
        let windows = self.wins.iter().filter_map(|w| Some((self.owner.get(&w.hwnd)?.as_str(), w.aumid.as_str(), w.exe.as_str())));
        let owner = bardeck_core::tasks::media_owner(&t.app, windows)?;
        let h = self.progress.keys().find(|h| self.owner.get(h).is_some_and(|o| o == owner))?;
        let step = (t.now() / t.duration * STEPS).floor();
        let next = ((step + 1.0) / STEPS * t.duration - t.now()).clamp(0.2, 60.0);
        Some((*h, (step / STEPS) as f32, Duration::from_secs_f64(next)))
    }
    /// How many messages wait in an app: by its own word, or else as many as it has notifications.
    pub fn count_of(&self, t: &Task) -> u32 {
        if !self.cfg.bar.counts || !self.cfg.wants_notes() {
            return 0;
        }
        let own = self.counts.iter().find(|c| c.0.eq_ignore_ascii_case(&t.id)).map(|c| *c.1);
        own.unwrap_or_else(|| self.notes.iter().filter(|n| !self.of_phone(n) && n.aumid.eq_ignore_ascii_case(&t.id)).count() as u32)
    }
    pub fn sign_of(&self, t: &Task) -> Option<&Rc<Bitmap>> {
        t.windows.iter().filter(|_| self.cfg.bar.counts).find_map(|w| self.signs.get(w))
    }
    /// Does a program want the user?
    pub fn alert(&self, t: &Task) -> bool {
        t.windows.iter().any(|w| self.attention.contains(w)) || !t.windows.is_empty() && self.t3().is_some_and(|a| a.id == t.id) && self.agents.iter().flatten().any(|a| a.phase.waits())
    }
    /// The first event starting within the hour, own ones included.
    fn next_event(&self) -> Option<(i64, &str)> {
        let events = self.events.iter().filter(|e| !e.all_day).map(|e| (e.start, e.title.as_str()));
        // Without a time they are kept at midnight.
        let own = self.own.iter().filter(|e| minutes(e.start) != 0).map(|e| (e.start, e.title.as_str()));
        events.chain(own).filter(|e| (self.now - 300..=self.now + 3600).contains(&e.0)).min_by_key(|e| e.0)
    }
    /// The first reminder that waits for an answer. One of yesterday has missed its time.
    pub fn due(&self) -> Option<usize> {
        let waits = |r: &i64| (self.now - 12 * 3600..=self.now).contains(r);
        let all = self.own.iter().enumerate().filter(|_| self.cfg.home.remind && !self.shared).filter_map(|(i, e)| Some((e.remind.filter(waits)?, i)));
        all.min().map(|x| x.1)
    }
    /// To-dos of a later day are planned for it.
    fn later_todos(&self) -> impl Iterator<Item = (usize, &Todo)> {
        let today = self.today();
        self.todos.iter().enumerate().filter(move |(_, t)| self.cfg.home.todo && !t.done && t.day > today)
    }
    /// What is planned on one day, in order.
    pub fn agenda(&self, day: Date) -> Vec<Planned> {
        let (a, b) = (day.at(0), day.add(1).at(0));
        let mut v: Vec<_> = self
            .events
            .iter()
            .filter(|e| e.start < b && e.end.max(e.start + 1) > a)
            .map(|e| Planned {
                start: if e.all_day { a } else { e.start },
                end: if e.all_day { b } else { e.end },
                title: e.title.clone(),
                place: e.place.clone(),
                link: e.link.clone(),
                picture: None,
                from: Origin::Calendar,
            })
            .collect();
        v.extend(self.own.iter().enumerate().filter(|(_, e)| e.start >= a && e.start < b).map(|(i, e)| Planned::own(i, e)));
        v.extend(self.later_todos().filter(|(_, t)| t.day == day).map(|(i, t)| Planned::todo(i, t)));
        v.sort_by(|a, b| a.start.cmp(&b.start).then_with(|| a.title.cmp(&b.title)));
        v
    }
    /// The first things after that day.
    pub fn upcoming(&self, day: Date, most: usize) -> Vec<Planned> {
        let from = day.add(1).at(0);
        let event = |e: &Event| Planned { start: e.start, end: e.end, title: e.title.clone(), place: e.place.clone(), link: e.link.clone(), picture: None, from: Origin::Calendar };
        let mut v: Vec<_> = self.events.iter().filter(|e| e.start >= from).map(event).collect();
        v.extend(self.own.iter().enumerate().filter(|(_, e)| e.start >= from).map(|(i, e)| Planned::own(i, e)));
        v.extend(self.later_todos().filter(|(_, t)| t.day > day).map(|(i, t)| Planned::todo(i, t)));
        v.sort_by(|a, b| a.start.cmp(&b.start).then_with(|| a.title.cmp(&b.title)));
        v.truncate(most);
        v
    }
    /// Which icons of the notification area belong to programs in the background.
    pub fn background(&self) -> impl Iterator<Item = usize> + '_ {
        self.tray.iter().enumerate().filter(|(_, i)| !i.hidden && !i.of_windows() && i.image.is_some()).map(|(i, _)| i)
    }
    pub fn unread(&self) -> usize {
        self.notes_of(false).count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn music_switch_controls_playing_and_paused_tracks_in_the_pill() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true });
        st.track = Some(os::media::Track {
            app: "Player".into(),
            title: "Song".into(),
            artist: "Artist".into(),
            cover: None,
            playing: true,
            position: 0.0,
            duration: 90.0,
            at: Instant::now(),
            can_next: true,
            can_prev: true,
            can_seek: true,
            sources: 1,
        });
        assert_eq!(st.pill(), Pill::Media);
        st.cfg.home.media = false;
        assert_eq!(st.pill(), Pill::Idle);
        st.events.push(Event { title: "Meeting".into(), place: String::new(), start: st.now + 60, end: st.now + 600, all_day: false, link: None });
        assert_eq!(st.pill(), Pill::Next(st.now + 60, "Meeting".into()));
        st.cfg.home.media = true;
        assert_eq!(st.pill(), Pill::Media);
        st.track.as_mut().unwrap().playing = false;
        assert_eq!(st.pill(), Pill::Next(st.now + 60, "Meeting".into()));
        st.events.clear();
        assert_eq!(st.pill(), Pill::Media);
        st.cfg.home.media = false;
        assert_eq!(st.pill(), Pill::Idle);
        st.cfg.home.media = true;
        assert_eq!(st.pill(), Pill::Media);
    }
    #[test]
    fn a_call_comes_before_everything() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true });
        st.volume_until = Some(Instant::now() + Duration::from_secs(60));
        st.deck.phones.call = Some(Call { name: "Ada".into(), ..Default::default() });
        assert_eq!(st.pill(), Pill::Call);
        st.cfg.alerts.do_not_disturb = true;
        assert_eq!(st.pill(), Pill::Call);
        st.cfg.deck.calls = false;
        assert_eq!(st.pill(), Pill::Volume);
        // One that was picked up makes way for what is short.
        st.cfg.deck.calls = true;
        st.deck.phones.call.as_mut().unwrap().ongoing = true;
        assert_eq!(st.pill(), Pill::Volume);
        st.volume_until = None;
        assert_eq!(st.pill(), Pill::OnCall);
        st.cfg.deck.calls = false;
        assert_eq!(st.pill(), Pill::Idle);
    }
    #[test]
    fn the_phone_keeps_to_its_own_place() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true });
        let note = |id, aumid: &str| os::notify::Note { id, aumid: aumid.into(), title: "Hello".into(), ..Default::default() };
        st.notes = vec![note(1, "Mail"), note(2, "Athathin.SyncDeck")];
        st.deck.phones.call = Some(Call { name: "Ada".into(), ..Default::default() });
        // Not on the bar: the pill has it all.
        assert_eq!((st.pill(), st.phone(), st.unread()), (Pill::Call, OnPhone::Rest, 2));
        st.cfg.bar.order.push(Island::Phone);
        assert_eq!((st.pill(), st.phone(), st.unread()), (Pill::Idle, OnPhone::Call, 1));
        assert_eq!(st.notes_of(true).map(|n| n.id).collect::<Vec<_>>(), [2]);
        // A message during a call is shown for a moment.
        st.deck.phones.call.as_mut().unwrap().ongoing = true;
        assert_eq!(st.phone(), OnPhone::Talk);
        st.phone_toast = Some(Toast { note: note(2, "Athathin.SyncDeck"), until: Instant::now() + Duration::from_secs(60), to: To::Sender });
        assert_eq!((st.pill(), st.phone()), (Pill::Idle, OnPhone::Note));
        st.cfg.deck.off.push(DeckApp::Sync);
        assert_eq!((st.phone(), st.unread()), (OnPhone::Rest, 2));
    }
    #[test]
    fn the_plan_is_part_of_the_calendar() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true });
        let at = |title: &str, start| Event { title: title.into(), place: String::new(), start, end: start + 60, all_day: false, link: None };
        st.feeds = vec![at("Second", st.now + 900)];
        st.deck.planned = Arc::new(vec![at("First", st.now + 600)]);
        st.merge_events();
        assert_eq!((st.events.len(), st.pill()), (2, Pill::Next(st.now + 600, "First".into())));
        assert_eq!(st.events[0].title, "First");
    }
    #[test]
    fn a_holiday_lasts_all_day() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true });
        let d = Date::new(2026, 12, 24);
        st.events = vec![Event { title: "Holiday".into(), place: String::new(), start: d.at(0), end: d.add(2).at(0), all_day: true, link: None }];
        for day in [d, d.add(1)] {
            let v = st.agenda(day);
            assert_eq!((v.len(), v[0].start, v[0].end), (1, day.at(0), day.add(1).at(0)));
        }
        assert!(st.agenda(d.add(2)).is_empty());
    }

    #[test]
    fn only_the_chosen_ones_get_through() {
        let look = os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true };
        let mut st = State::new(Default::default(), look);
        let of = |app: &str, title: &str| os::notify::Note {
            aumid: os::notify::SYNC.into(),
            title: title.into(),
            phone: Some(bardeck_core::toast::Phone { tag: "a".into(), app: app.into(), ..Default::default() }),
            ..Default::default()
        };
        let mail = os::notify::Note { aumid: "Mail".into(), title: "Anna".into(), ..Default::default() };
        assert!(!st.lets_through(&of("Viber", "Anna")));
        st.cfg.alerts.through = vec![Through { app: "phone:Viber".into(), who: Some("Anna ".into()) }, Through { app: "Mail".into(), who: None }];
        assert!(st.lets_through(&of("Viber", "anna")) && st.lets_through(&mail));
        assert!(!st.lets_through(&of("Viber", "Ben")) && !st.lets_through(&of("Mail", "Anna")));
        // SyncDeck speaking for itself is nobody's app.
        assert!(!st.lets_through(&os::notify::Note { aumid: os::notify::SYNC.into(), title: "Anna".into(), ..Default::default() }));
        st.cfg.alerts.let_through = false;
        assert!(!st.lets_through(&mail));
    }
    #[test]
    fn a_reminder_waits_for_an_answer() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true });
        let d = Date::new(2026, 12, 24);
        let own = |title: &str, start| OwnEvent { title: title.into(), start, remind: Some(start), picture: None };
        st.own = vec![own("Second", d.at(905)), own("First", d.at(900))];
        st.now = d.at(899);
        assert_eq!((st.due(), st.pill()), (None, Pill::Next(d.at(900), "First".into())));
        st.now = d.at(910);
        assert_eq!(st.pill(), Pill::Reminder(1));
        st.own[1].remind = None;
        assert_eq!(st.pill(), Pill::Reminder(0));
        st.cfg.home.remind = false;
        assert_eq!(st.due(), None);
        st.cfg.home.remind = true;
        st.now = d.add(1).at(600);
        assert_eq!(st.due(), None, "too late to be of use");
    }
    #[test]
    fn what_comes_after_a_day() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true });
        let d = Date::new(2026, 12, 24);
        st.now = d.at(600);
        st.events = [("Today", 0, 700), ("Party", 1, 1200), ("Trip", 9, 480)]
            .map(|(t, n, m)| Event { title: t.into(), place: String::new(), start: d.add(n).at(m), end: d.add(n).at(m + 60), all_day: false, link: None })
            .to_vec();
        st.own = vec![OwnEvent { title: "Dentist".into(), start: d.add(2).at(540), remind: None, picture: None }];
        let todo = |t: &str, n, done| Todo { text: t.into(), done, day: d.add(n), picture: None };
        st.todos = vec![todo("Milk", 0, false), todo("Pack", 2, false), todo("Done", 2, true)];
        let names = |v: Vec<Planned>| v.into_iter().map(|p| p.title).collect::<Vec<_>>();
        assert_eq!(names(st.upcoming(d, 9)), ["Party", "Pack", "Dentist", "Trip"]);
        assert_eq!(names(st.upcoming(d.add(2), 9)), ["Trip"]);
        assert_eq!(st.upcoming(d, 2).len(), 2);
        // One of today is among the to-dos already.
        assert_eq!(names(st.agenda(d)), ["Today"]);
        assert_eq!(names(st.agenda(d.add(2))), ["Pack", "Dentist"]);
        st.cfg.home.todo = false;
        assert_eq!(names(st.agenda(d.add(2))), ["Dentist"]);
    }
    #[test]
    fn the_pill_shows_events_of_your_own() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true });
        let d = Date::new(2026, 12, 24);
        let own = |title: &str, start| OwnEvent { title: title.into(), start, remind: None, picture: None };
        st.now = d.at(14 * 60 + 30);
        st.own = vec![own("Later", d.at(16 * 60)), own("Dentist", d.at(15 * 60))];
        assert_eq!(st.pill(), Pill::Next(d.at(15 * 60), "Dentist".into()));
        st.events = vec![Event { title: "Call".into(), place: String::new(), start: d.at(14 * 60 + 45), end: d.at(15 * 60), all_day: false, link: None }];
        assert_eq!(st.pill(), Pill::Next(d.at(14 * 60 + 45), "Call".into()));
        // One without a time is kept at midnight, and does not start then.
        st.now = d.at(23 * 60 + 30);
        st.own = vec![own("Birthday", d.add(1).at(0))];
        assert_eq!(st.next_event(), None);
    }
}
