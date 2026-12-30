//! Settings. Each page is a list of rows; every change applies at once.
use super::bar::{limit, utc};
use crate::install::Link;
use crate::state::*;
use crate::ui::*;
use bardeck_core::color::Palette;
use bardeck_core::config::*;
use bardeck_core::date::minutes;
use bardeck_core::release::Version;
use bardeck_core::usage::seats;
use bardeck_core::words::plural;
use bardeck_core::{rect, Rect};
use std::rc::Rc;

/// The inside of the window when it opens, as in the other Deck apps.
pub const WINDOW: (f32, f32) = (1000.0, 700.0);
const NAV: f32 = 230.0;
const SOURCE: &str = "https://github.com/athathin/BarDeck";
/// The same for every Deck app.
const DONATE: &str = "https://www.paypal.com/paypalme/athathin";
const ROW_PAD: f32 = 16.0;
const ROW_RADIUS: f32 = 10.0;

fn page(p: Page) -> (char, &'static str) {
    match p {
        Page::General => (g::SETTINGS, "General"),
        Page::Look => (g::COLOURS, "Appearance"),
        Page::Bar => (g::APPS, "Bar"),
        Page::Home => (g::HOME, "Home panel"),
        Page::Search => (g::SEARCH, "Start and search"),
        Page::Alerts => (g::BELL, "Notifications"),
        Page::Keys => (g::KEYBOARD, "Shortcuts"),
        Page::Desktop => (g::MONITOR, "Desktop"),
        Page::Pad => (g::TOUCHPAD, "Touchpad"),
        Page::Ai => (g::BOLT, "AI limits"),
        Page::Feeds => (g::GLOBE, "Weather and accounts"),
        Page::Phone => (g::PHONE, "Phone"),
        Page::Deck => (g::LINK, "Deck apps"),
        Page::Privacy => (g::SHIELD, "Privacy"),
        Page::System => (g::SYSTEM, "System"),
        Page::Support => (g::HEART, "Support"),
    }
}

/// The words of a text, for comparing. "Win+V" are two.
fn words(s: &str) -> Vec<String> {
    let low: String = s.chars().flat_map(char::to_lowercase).map(bardeck_core::search::fold).collect();
    low.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect()
}
/// Every word looked for begins one of the text.
fn fits(looked: &[String], text: &str) -> bool {
    let all = words(text);
    looked.iter().all(|q| all.iter().any(|w| w.starts_with(q.as_str())))
}
pub fn searching(st: &State) -> bool {
    !words(st.draft(Field::Settings)).is_empty()
}

/// The name of something that may always be shown.
fn through_app(st: &State, app: &str) -> String {
    app.strip_prefix(Through::PHONE).map_or_else(|| st.app_name(app), str::to_string)
}

pub fn draw(ui: &mut Ui, p: Page) {
    let (c, searching) = (ui.c, searching(ui.st));
    let mut a = ui.p.area();
    // Places, sizes and colours are those of the settings of the other Deck apps.
    let mut nav = a.cut_left(NAV);
    nav.cut_top(24.0);
    ui.text("Settings", nav.cut_top(36.0).inset(28.0, 0.0), 24.0, 600, c.text);
    nav.cut_top(12.0);
    ui.field(nav.cut_top(36.0).inset(16.0, 0.0), Field::Settings, "Search settings", Some(g::SEARCH), 13.0);
    nav.cut_top(10.0);
    nav.cut_bottom(12.0);
    // They have few pages and we have many: on a low window the lines move together.
    let line = (nav.h / Page::ALL.len() as f32).min(43.0);
    for x in Page::ALL {
        let r = nav.cut_top(line).inset(0.0, 1.0);
        let on = x == p && !searching;
        let (gl, name) = page(x);
        if on {
            ui.p.fill(r, 0.0, c.card);
        }
        let s = ui.spot(r, name, 0.0, Act::Open(What::Settings(x)));
        (s.role, s.plain) = (Role::Radio(on), true);
        if on {
            s.glow = None;
        }
        let mut q = r;
        q.cut_left(28.0);
        q.cut_right(8.0);
        let colour = if on { c.text } else { c.dim };
        ui.p.classic_icon(gl, q.cut_left(16.0), 16.0, colour);
        q.cut_left(16.0);
        ui.text(name, q, 15.0, if on { 600 } else { 400 }, colour);
    }
    ui.p.fill(a, 0.0, c.ground);
    let mut a = a.inset(32.0, 0.0);
    a.cut_top(22.0);
    a.cut_bottom(12.0);
    let head = a.cut_top(40.0);
    ui.text(if searching { "Found" } else { page(p).1 }, head.inset(4.0, 0.0), 28.0, 600, c.text);
    a.cut_top(8.0);
    // Measure the page by laying it out without painting.
    let h = {
        let mut l = List::new(ui, rect(0.0, 0.0, a.w, 1e5), true);
        l.fill(p);
        1e5 - l.a.h
    };
    if h <= 0.0 {
        return ui.empty(a, g::SEARCH, "Nothing found", ui.st.draft(Field::Settings));
    }
    ui.out.body = Some((a, h + 12.0));
}

pub fn body(ui: &mut Ui, p: Page) {
    let a = ui.p.area();
    List::new(ui, a, false).fill(p);
}

struct List<'u, 'a, 'p> {
    ui: &'u mut Ui<'a, 'p>,
    a: Rect,
    dry: bool,
    /// What is looked for: only rows about it are there, from all pages.
    looked: Vec<String>,
    /// The page and the section the rows belong to, in words.
    page: &'static str,
    section: String,
    /// A page whose name does not stand above its rows yet.
    due: Option<Page>,
}

type Pick<'x> = (&'x str, bool, Change);

impl<'u, 'a, 'p> List<'u, 'a, 'p> {
    fn new(ui: &'u mut Ui<'a, 'p>, a: Rect, dry: bool) -> Self {
        let looked = words(ui.st.draft(Field::Settings));
        List { ui, a, dry, looked, page: "", section: String::new(), due: None }
    }
    fn fill(&mut self, p: Page) {
        if self.looked.is_empty() {
            return rows(self, p);
        }
        for p in Page::ALL {
            (self.due, self.page) = (Some(p), page(p).1);
            self.section.clear();
            rows(self, p);
        }
    }
    /// Is a row with these words wanted? The first one of a page brings the name of the page along, which leads there.
    fn wants(&mut self, text: &str) -> bool {
        if self.looked.is_empty() {
            return true;
        }
        if !fits(&self.looked, &format!("{} {} {text}", self.page, self.section)) {
            return false;
        }
        if let Some(p) = self.due.take() {
            self.a.cut_top(6.0);
            let r = self.a.cut_top(32.0);
            if !self.dry {
                let (gl, name) = page(p);
                let c = self.ui.c;
                let w = self.ui.p.measure(name, 13.0, 600) + 62.0;
                let mut q = rect(r.x, r.y, w, r.h);
                self.ui.spot(q.inset(0.0, 2.0), &format!("Open {name}"), 8.0, Act::Open(What::Settings(p)));
                q.cut_left(8.0);
                self.ui.p.classic_icon(gl, q.cut_left(16.0), 14.0, c.accent);
                q.cut_left(9.0);
                self.ui.p.icon(g::RIGHT, q.cut_right(22.0), 9.0, c.faint);
                self.ui.text(name, q, 13.0, 600, c.dim);
            }
        }
        true
    }
    fn section(&mut self, s: &str) {
        if !self.looked.is_empty() {
            self.section = s.into();
            return;
        }
        self.a.cut_top(8.0);
        let r = self.a.cut_top(28.0);
        if !self.dry {
            self.ui.text(s, r.inset(4.0, 0.0), 12.5, 600, self.ui.c.dim);
        }
    }
    /// Inline controls use the padded content area. A switch uses the entire card.
    fn row(&mut self, title: &str, sub: &str, ctl: f32) -> Option<Rect> {
        self.card(title, sub, ctl, "").map(|r| r.inset(ROW_PAD, 0.0))
    }
    /// `also`: what else is on it, for the search.
    fn card(&mut self, title: &str, sub: &str, ctl: f32, also: &str) -> Option<Rect> {
        if !self.wants(&format!("{title} {sub} {also}")) {
            return None;
        }
        let r = self.a.cut_top(if sub.is_empty() { 50.0 } else { 62.0 }).inset(0.0, 3.0);
        if self.dry {
            return None;
        }
        let c = self.ui.c;
        self.ui.p.fill(r, ROW_RADIUS, c.solid);
        self.ui.p.stroke(r, ROW_RADIUS, 1.0, c.line);
        let q = r.inset(ROW_PAD, 0.0);
        let w = q.w - ctl - 14.0;
        if sub.is_empty() {
            self.ui.text(title, rect(q.x, q.y, w, q.h), 13.5, 400, c.text);
        } else {
            self.ui.text(title, rect(q.x, q.y + 9.0, w, 20.0), 13.5, 400, c.text);
            self.ui.text(sub, rect(q.x, q.y + 29.0, w, 18.0), 12.0, 400, c.faint);
        }
        Some(r)
    }
    fn toggle(&mut self, title: &str, sub: &str, on: bool, f: fn(&mut Config)) {
        self.switch(title, sub, on, Act::Set(Rc::new(f)));
    }
    fn switch(&mut self, title: &str, sub: &str, on: bool, act: Act) {
        if let Some(r) = self.card(title, sub, 44.0, "") {
            self.ui.toggle(r, ROW_PAD, ROW_RADIUS, on, title, act);
        }
    }
    /// Is this island on the bar?
    fn island(&mut self, title: &str, sub: &str, i: Island) {
        let on = self.ui.st.cfg.shows(i);
        self.switch(title, sub, on, Act::Set(Rc::new(move |c| if on { c.bar.order.retain(|x| *x != i) } else { c.bar.order.push(i) })));
    }
    fn pick(&mut self, title: &str, sub: &str, items: &[Pick]) {
        self.choose(title, sub, &items.iter().map(|(l, on, f)| (l.to_string(), *on, Act::Set(f.clone()))).collect::<Vec<_>>());
    }
    fn choose(&mut self, title: &str, sub: &str, items: &[(String, bool, Act)]) {
        let w = items.iter().map(|i| self.ui.p.measure(&i.0, 12.5, 600)).fold(0.0, f32::max) + 26.0;
        let w = (w * items.len() as f32).min((self.a.w - 2.0 * ROW_PAD) * 0.62);
        let labels = items.iter().map(|i| i.0.as_str()).collect::<Vec<_>>().join(" ");
        let Some(q) = self.card(title, sub, w, &labels).map(|r| r.inset(ROW_PAD, 0.0)) else { return };
        let r = rect(q.right() - w, q.cy() - 17.0, w, 34.0);
        let from = self.ui.out.spots.len();
        self.ui.segments(r, items);
        // Whoever cannot see the row hears which one it is.
        self.ui.out.spots[from..].iter_mut().for_each(|s| s.detail = title.into());
    }
    fn button(&mut self, title: &str, sub: &str, label: &str, act: Act) {
        let w = self.ui.p.measure(label, 13.0, 600) + 32.0;
        if let Some(q) = self.card(title, sub, w, label).map(|r| r.inset(ROW_PAD, 0.0)) {
            self.ui.button(rect(q.right() - w, q.cy() - 16.0, w, 32.0), None, label, Kind::Normal, act).detail =
                [title, sub].iter().filter(|s| !s.is_empty()).map(|s| s.to_string()).collect::<Vec<_>>().join(", ");
        }
    }
    fn field(&mut self, title: &str, sub: &str, f: Field, hint: &str) {
        let w = (self.a.w - 2.0 * ROW_PAD) * 0.36;
        if let Some(q) = self.row(title, sub, w) {
            self.ui.field(rect(q.right() - w, q.cy() - 17.0, w, 34.0), f, hint, None, 13.0);
            if let Some(s) = self.ui.out.spots.last_mut() {
                s.detail = title.into();
            }
        }
    }
    fn note(&mut self, s: &str) {
        if !self.looked.is_empty() {
            return;
        }
        let w = self.a.w - 8.0;
        let h = self.ui.p.shared().measure(s, 12.5, 400, Some(w)).1;
        let r = self.a.cut_top(h + 12.0);
        if !self.dry {
            self.ui.para(s, rect(r.x + 4.0, r.y + 4.0, w, h), 12.5, self.ui.c.dim);
        }
    }
}

macro_rules! picks {
    ($cur:expr, $a:ident . $b:ident; $($label:expr => $val:expr),+ $(,)?) => {
        &[$(($label, $cur == $val, Rc::new(|c: &mut Config| c.$a.$b = $val) as Change)),+]
    };
}

pub fn island_name(i: Island) -> &'static str {
    match i {
        Island::Status => "Clock and status",
        Island::Pill => "Pill",
        Island::Apps => "Apps",
        Island::Memory => "Memory",
        Island::Cpu => "Processor",
        Island::Gpu => "Graphics card",
        Island::Disk => "Disks",
        Island::Network => "Network",
        Island::Ai => "AI limits",
        Island::Github => "GitHub",
        Island::ScreenTime => "Screen time",
        Island::Wallpaper => "Wallpaper",
        Island::Phone => "Phone",
        Island::ShowDesktop => "Show desktop",
        Island::Desktops => "Desktops",
    }
}

fn rows(l: &mut List, p: Page) {
    let st = l.ui.st;
    let cfg = &st.cfg;
    match p {
        Page::General => {
            l.section("Basics");
            l.field("What to call you", "", Field::Name, st.user.split(' ').next().unwrap_or(""));
            l.pick("Size", "", picks!(cfg.general.size, general.size; "Small" => Size::Small, "Normal" => Size::Normal, "Large" => Size::Large, "Larger" => Size::Larger));
            l.pick("Clock", "", picks!(cfg.general.clock, general.clock; "Automatic" => Clock::Auto, "24 h" => Clock::H24, "12 h" => Clock::H12));
            l.toggle("Seconds", "On the clock of the bar", cfg.general.seconds, |c| c.general.seconds ^= true);
            l.toggle("Week starts on Monday", "", cfg.general.week_starts_monday, |c| c.general.week_starts_monday ^= true);
            l.section("Windows");
            l.switch("Start with Windows", "", st.autostart, Act::Autostart(!st.autostart));
            l.toggle("Replace the taskbar", "The Windows taskbar hides while this runs", cfg.general.replace_taskbar, |c| c.general.replace_taskbar ^= true);
            l.toggle("Switch to Bluetooth sound", "Headphones and speakers are used as soon as they connect", cfg.general.follow_bluetooth, |c| c.general.follow_bluetooth ^= true);
            l.toggle("Window groups", "Save the windows that are open and bring them back later", cfg.general.groups, |c| c.general.groups ^= true);
            l.toggle("Step aside for games", "Hides the bar while a game is full screen. Win and Alt+Tab do there what you chose under Shortcuts", cfg.games.step_aside, |c| {
                c.games.step_aside ^= true
            });
            l.section("Screen recording");
            l.toggle("Record the screen", "Type “record” in Start, then draw a box or click for the whole screen", cfg.record.on, |c| c.record.on ^= true);
            if cfg.record.on {
                l.toggle("With sound", "What the computer plays. A GIF has none", cfg.record.sound, |c| c.record.sound ^= true);
                l.note("A click on the pill stops it. Recordings are kept in Videos, Recordings.");
            }
        }
        Page::Look => {
            l.section("Glass");
            l.pick("Theme", "", picks!(cfg.look.theme, look.theme; "Dark" => Theme::Dark, "Light" => Theme::Light, "Like Windows" => Theme::Auto));
            l.pick(
                "Background",
                "Live blurs what is behind; wallpaper costs less",
                picks!(cfg.look.glass, look.glass; "Live" => Glass::Live, "Wallpaper" => Glass::Wallpaper, "Solid" => Glass::Solid),
            );
            // There is nothing to colour without glass.
            let tint = if cfg.look.glass == Glass::Solid { None } else { l.row("Tint", "How strongly the glass is coloured", 230.0) };
            if let Some(q) = tint {
                let r = rect(q.right() - 220.0, q.cy() - 15.0, 220.0, 30.0);
                l.ui.slider(r, (cfg.look.tint - 0.3) / 0.65, None, "Tint", Slide::Tint);
            }
            accent(l);
            l.field("Typeface", "Name of an installed font; empty for the system one", Field::Font, "Segoe UI");
            l.toggle("Menus of Windows", "In this look on the desktop, on files and for the tray icons of Windows. Other programs keep their own", cfg.general.own_menus, |c| {
                c.general.own_menus ^= true;
            });
            l.switch("Full menu at once", "The desktop and files skip the short menu of Windows 11 with \"Show more options\"", st.full_menus, Act::FullMenus(!st.full_menus));
            l.section("Motion");
            l.pick("Character", "", picks!(cfg.look.style, look.style; "Springy" => MotionStyle::Springy, "Calm" => MotionStyle::Calm));
            l.pick("Speed", "", picks!(cfg.look.speed, look.speed; "Relaxed" => MotionSpeed::Relaxed, "Normal" => MotionSpeed::Normal, "Snappy" => MotionSpeed::Snappy));
            l.toggle("Scroll long titles", "", cfg.look.marquee, |c| c.look.marquee ^= true);
            l.toggle("Music bars", "They dance beside the song in the pill", cfg.look.wave, |c| c.look.wave ^= true);
            l.toggle("Colour from the album cover", "", cfg.look.album_colour, |c| c.look.album_colour ^= true);
            if !st.look.animations {
                l.note("Animation effects are switched off in Windows, so everything appears at once here too.");
            }
        }
        Page::Bar => {
            l.section("Position");
            l.pick("Place on the screen", "", picks!(cfg.bar.edge, bar.edge; "Bottom" => Edge::Bottom, "Top" => Edge::Top));
            l.toggle("On every screen", "", cfg.bar.all_screens, |c| c.bar.all_screens ^= true);
            l.pick("Hide by itself", "Touch the edge to bring it back", picks!(cfg.bar.hide, bar.hide; "Never" => Hide::Never, "When in the way" => Hide::Covered, "Always" => Hide::Always));
            match cfg.bar.hide {
                Hide::Never => l.toggle("Keep space for the bar", "Maximised windows end above it", cfg.bar.reserve_space, |c| c.bar.reserve_space ^= true),
                Hide::Covered => l.note("The bar leaves while a window reaches it. The pill still comes out for notifications, codes and the volume."),
                Hide::Always => l.note("The pill still comes out for notifications, codes and the volume."),
            }
            l.section("Islands");
            l.note("Drag islands along the bar to arrange them.");
            for i in Island::ALL.iter().copied().filter(|i| !i.fixed()) {
                l.island(island_name(i), "", i);
            }
            l.toggle("Programs in the background", "An arrow for the tray icons. They are in the quick settings anyway", cfg.bar.tray, |c| c.bar.tray ^= true);
            l.toggle("Keyboard language", "Only with more than one. A click takes the next, the right button shows all", cfg.bar.language, |c| c.bar.language ^= true);
            l.toggle("Panels grow out of the bar", "Otherwise they open above it", cfg.bar.grow, |c| c.bar.grow ^= true);
            l.section("Apps");
            l.toggle("Magnify icons", "", cfg.bar.magnify, |c| c.bar.magnify ^= true);
            l.toggle("Show names while pointing", "", cfg.bar.labels, |c| c.bar.labels ^= true);
            l.toggle("Lists on the right button", "What an app opened last, and its own tasks. Recent files only if Windows remembers them", cfg.bar.jumps, |c| c.bar.jumps ^= true);
            l.toggle("Progress on icons", "While something is downloaded or copied", cfg.bar.progress, |c| c.bar.progress ^= true);
            l.toggle("Unread messages on icons", "As the app says, or as many as it has notifications", cfg.bar.counts, |c| c.bar.counts ^= true);
            for id in &cfg.bar.hidden_apps {
                let k = id.clone();
                l.button(&st.app_name(id), "Hidden from the bar", "Show again", Act::Set(Rc::new(move |c| c.bar.hidden_apps.retain(|x| *x != k))));
            }
        }
        Page::Home => {
            l.section("What the pill opens");
            l.toggle("Brightness and volume", "", cfg.home.levels, |c| c.home.levels ^= true);
            l.toggle("Music", "", cfg.home.media, |c| c.home.media ^= true);
            if cfg.home.media {
                l.toggle("Names and pictures from Netflix", "Asks its public page about what you watch, without your account", cfg.home.netflix, |c| c.home.netflix ^= true);
                if cfg.home.netflix {
                    l.toggle("Names of later episodes", "Netflix tells ten of each season. TVmaze has all, and learns which series it is", cfg.home.episodes, |c| c.home.episodes ^= true);
                }
            }
            l.toggle("Timer and focus", "", cfg.home.timer, |c| c.home.timer ^= true);
            l.toggle("Stash", "Remembers what you copied", cfg.home.stash, |c| c.home.stash ^= true);
            l.toggle("Notifications", "", cfg.home.notifications, |c| c.home.notifications ^= true);
            l.section("What the clock opens");
            l.toggle("Reminders", "What you add with a time shows up on the bar then, also during Do not disturb", cfg.home.remind, |c| c.home.remind ^= true);
            l.toggle("To do", "", cfg.home.todo, |c| c.home.todo ^= true);
            l.pick(
                "Before events of your calendars",
                "PlanDeck reminds of its own",
                picks!(cfg.feeds.remind_minutes, feeds.remind_minutes; "Never" => 0, "5 min" => 5, "10 min" => 10, "30 min" => 30),
            );
            l.section("Clocks of other places");
            for (n, x) in cfg.home.clocks.iter().enumerate() {
                l.button(&x.name, &x.zone, "Remove", Act::Set(Rc::new(move |c| drop(c.home.clocks.remove(n)))));
            }
            if cfg.home.clocks.len() < super::around::MOST {
                l.field("Add a place", "Its time stands above the calendar", Field::City, "Tokyo, New York…");
                for x in bardeck_core::cities::find(st.draft(Field::City), &st.zones, 5) {
                    l.button(&x.name.clone(), &x.zone.clone(), "Add", Act::AddCity(x));
                }
            }
            l.section("Focus");
            l.pick("Length", "", picks!(cfg.home.focus_minutes, home.focus_minutes; "15" => 15, "25" => 25, "45" => 45, "60" => 60, "90" => 90));
        }
        Page::Search => {
            l.section("Search");
            l.pick(
                "Search the web with",
                "",
                picks!(cfg.search.engine, search.engine; "Google" => Engine::Google, "DuckDuckGo" => Engine::DuckDuckGo, "Bing" => Engine::Bing, "Brave" => Engine::Brave),
            );
            l.toggle("Find files", "By their names", cfg.search.files, |c| c.search.files ^= true);
            if cfg.search.files {
                l.toggle("Everywhere on this PC", "With a list of our own. Without it only where Windows has looked, and slower", cfg.search.own, |c| c.search.own ^= true);
            }
            l.section("Start");
            l.toggle("Show recent files", "", cfg.search.recent, |c| c.search.recent ^= true);
            l.toggle("Show all apps", "Without them only the pinned ones; search still finds everything", cfg.search.all_apps, |c| c.search.all_apps ^= true);
            l.section("Good to know");
            l.note("Type a sum to calculate it, “timer 10” to start a timer, “yt”, “gh”, “wiki” or “maps” and a few words to search there.");
        }
        Page::Alerts => {
            l.section("Notifications");
            l.toggle("Do not disturb", "New ones wait quietly in the home panel", cfg.alerts.do_not_disturb, |c| c.alerts.do_not_disturb ^= true);
            l.toggle("Quiet while the screen is shared", "Or recorded, or shown the same by a projector", cfg.alerts.quiet_shared, |c| c.alerts.quiet_shared ^= true);
            l.toggle("Let some through", "Chosen with the right button on a notification", cfg.alerts.let_through, |c| c.alerts.let_through ^= true);
            if cfg.alerts.let_through && !cfg.alerts.through.is_empty() {
                l.toggle("Over full screen windows too", "Except games, if the bar steps aside for them", cfg.alerts.through_full, |c| c.alerts.through_full ^= true);
                for t in &cfg.alerts.through {
                    let (t, app) = (t.clone(), through_app(st, &t.app));
                    let (name, what) = t.who.clone().map_or((app.clone(), "Everything gets through".to_string()), |w| (w, format!("Gets through in {app}")));
                    l.button(&name, &what, "Remove", Act::Set(Rc::new(move |c| c.alerts.through.retain(|x| *x != t))));
                }
            }
            l.toggle("Show in the pill", "", cfg.alerts.in_pill, |c| c.alerts.in_pill ^= true);
            l.pick("For how long", "", picks!(cfg.alerts.seconds, alerts.seconds; "4 s" => 4, "6 s" => 6, "10 s" => 10, "20 s" => 20));
            l.toggle("Offer login codes", "A code from a message is one click from the clipboard", cfg.alerts.codes, |c| c.alerts.codes ^= true);
            l.toggle("Screenshots", "They wait in the pill for a moment, to be dragged where you need them", cfg.alerts.shots, |c| c.alerts.shots ^= true);
            l.toggle("Downloads", "A finished file shows in the pill, to open it", cfg.alerts.downloads, |c| c.alerts.downloads ^= true);
            l.toggle("Remind me later", "The right button on a notification sends it away until then", cfg.alerts.snooze, |c| c.alerts.snooze ^= true);
            l.pick("Say when to unplug", "A battery lasts longer when it is not always full", picks!(cfg.alerts.unplug_at, alerts.unplug_at; "Never" => 0, "80%" => 80, "90%" => 90, "100%" => 100));
            l.section("T3 Code");
            l.pick(
                "Agents",
                if st.found.t3.is_some() { "The pill tells, a click opens the thread" } else { "T3 Code is not on this computer" },
                picks!(cfg.alerts.agents, alerts.agents; "Off" => Agents::Off, "When needed" => Agents::Needed, "Also when done" => Agents::All),
            );
            l.section("From other programs");
            for id in &cfg.alerts.muted {
                let k = id.clone();
                l.button(&st.app_name(id), "Muted", "Unmute", Act::Set(Rc::new(move |c| c.alerts.muted.retain(|x| *x != k))));
            }
            if st.notes_denied {
                l.button("Windows is not sharing notifications", "Allow access in Windows settings", "Open settings", Act::Url("ms-settings:privacy-notifications".into()));
            }
            l.button("Windows shows its own banners too", "You can switch them off there", "Open settings", Act::Url("ms-settings:notifications".into()));
        }
        Page::Desktop => {
            l.toggle("Widgets on the desktop", "They lie below every window", cfg.desk.on, |c| c.desk.on ^= true);
            if cfg.desk.on {
                l.section("Widgets");
                for x in Gadget::ALL.iter().copied() {
                    let on = cfg.desk.show.contains(&x);
                    l.switch(super::gadgets::name(x), "", on, Act::Set(Rc::new(move |c| if on { c.desk.show.retain(|s| *s != x) } else { c.desk.show.push(x) })));
                }
                l.section("Position");
                l.toggle("Keep in place", "They cannot be dragged", cfg.desk.locked, |c| c.desk.locked ^= true);
                l.button("Line them up", "One below the other in the top right corner", "Line up", Act::Set(Rc::new(|c| c.desk.places.clear())));
                l.note("Drag them wherever you like; they snap to the edges and to each other. The right button shows what else they can do.");
            }
        }
        Page::Pad => {
            l.toggle("Slide on the edges", "Volume, brightness and music with one finger along an edge of the touchpad", cfg.pad.on, |c| c.pad.on ^= true);
            if cfg.pad.on {
                l.section("Edges");
                l.pick("Left edge", "", picks!(cfg.pad.left, pad.left; "Nothing" => Edging::Nothing, "Brightness" => Edging::Brightness, "Volume" => Edging::Volume));
                l.pick("Right edge", "", picks!(cfg.pad.right, pad.right; "Nothing" => Edging::Nothing, "Brightness" => Edging::Brightness, "Volume" => Edging::Volume));
                l.toggle("Music on the top edge", "Tap to play or pause, swipe left for the next song and right for the start or the one before", cfg.pad.top, |c| c.pad.top ^= true);
                l.section("Feel");
                l.pick("Width of the edges", "", picks!(cfg.pad.width, pad.width; "Narrow" => 6, "Normal" => 10, "Wide" => 15));
                l.pick("Speed", "", picks!(cfg.pad.speed, pad.speed; "Slow" => 60, "Normal" => 100, "Fast" => 150));
                l.pick("Sensitivity", "How soon a slide begins", picks!(cfg.pad.sensitivity, pad.sensitivity; "Low" => 2, "Normal" => 3, "High" => 4));
                l.toggle("Hold the pointer still", "It stays where it is while you slide", cfg.pad.hold_pointer, |c| c.pad.hold_pointer ^= true);
            }
        }
        Page::Keys => {
            l.section("Taken over from Windows");
            l.toggle("Windows key", "Start, and Win with 1–9, A, B, K, N, P, R, S, T, W, X or Space", cfg.general.win_key, |c| c.general.win_key ^= true);
            l.toggle("Alt+Tab, Win+Tab", "Live window switcher; type to filter, Del closes", cfg.general.alt_tab, |c| c.general.alt_tab ^= true);
            l.toggle("Volume and brightness keys", "The pill shows them instead of the Windows bubble", cfg.general.media_keys, |c| c.general.media_keys ^= true);
            l.toggle("Win+V", if cfg.feeds.clipboard { "What you copied, with pictures and a search" } else { "Needs “Remember what I copy”, under Privacy" }, cfg.general.clips_key, |c| {
                c.general.clips_key ^= true;
            });
            l.toggle("Win+.", "Emoji, signs and faces, with a search", cfg.general.emoji_key, |c| c.general.emoji_key ^= true);
            if !cfg.general.gif_key.is_empty() {
                l.button("GIFs", "From KLIPY, with your own key. What you look for there is sent to it", "Remove key", Act::Set(Rc::new(|c| c.general.gif_key.clear())));
            }
            l.toggle("Win+Shift+S", "Screenshots of a box, a window, any shape or a screen", cfg.general.snip_key, |c| c.general.snip_key ^= true);
            l.toggle("Win+Z", "Put the window into a part of the screen, and others beside it", cfg.general.snap_key, |c| c.general.snap_key ^= true);
            l.toggle("Win+G", "Load, volume, screenshots and recording, also in games", cfg.general.game_key, |c| c.general.game_key ^= true);
            l.toggle("Win+H", "Writes what you say, with the speech recognition of Windows", cfg.general.voice_key, |c| c.general.voice_key ^= true);
            if st.deck.exe(DeckApp::Files).is_some() {
                l.toggle("Win+E", "Files in FileDeck, instead of the File Explorer", cfg.general.files_key, |c| c.general.files_key ^= true);
            }
            l.toggle("Win+Shift+T", "Draw a box anywhere on the screen to copy the text in it", cfg.general.text_key, |c| c.general.text_key ^= true);
            l.toggle("Win+Shift+R", if cfg.record.on { "Record the screen, and stop again" } else { "Needs “Record the screen”, under General" }, cfg.general.record_key, |c| {
                c.general.record_key ^= true;
            });
            l.toggle("Win+Shift+C", "Pick a colour from the screen. PowerToys uses these keys too", cfg.general.colour_key, |c| c.general.colour_key ^= true);
            l.toggle("Show a picked colour", "With its shades, hues and codes. Otherwise it is only copied", cfg.general.colour_panel, |c| c.general.colour_panel ^= true);
            l.button("Swipes with three or four fingers", "Give one the custom shortcut Win+Tab to see all windows here", "Open settings", Act::Url("ms-settings:devices-touchpad".into()));
            l.section("All shortcuts");
            for (k, t) in [
                ("Win", "Start and search"),
                ("Ctrl + Esc", "The same"),
                ("Win + 1…9", "Open or switch to an app on the bar"),
                ("Win + Shift + 1…9", "New window of that app"),
                ("Win + Ctrl + 1…9", "Its window used last"),
                ("Win + T", "Go along the bar; arrows and ↵"),
                ("Win + A", "Quick settings"),
                ("Win + N", "Notifications"),
                ("Win + K", "Wireless screens"),
                ("Win + P", "What a second screen shows"),
                ("Win + R", "Run a command"),
                ("Win + W", "Home"),
                ("Win + Alt + D", "The calendar"),
                ("Win + .", "Emoji, signs and GIFs"),
                ("Win + Z", "Put the window into a part of the screen"),
                ("Win + G", "At hand while playing"),
                ("Win + H", "Write what you say"),
                ("Win + Shift + S", "Take a screenshot"),
                ("Win + Space", "Next keyboard language"),
                ("Win + B", "Apps in the background"),
                ("Win + V", "What you copied"),
                ("Win + Ctrl + V", "Volume of each app"),
                ("Win + Shift + T", "Copy text from the screen"),
                ("Win + Shift + R", "Record the screen, or stop"),
                ("Win + Shift + C", "Pick a colour, if switched on"),
                ("Alt + Tab", "Switch windows"),
                ("Win + Tab", "All windows"),
                ("Ctrl + Alt + Tab", "The same"),
                ("Ctrl + ↵", "Open a result as administrator"),
                ("Esc", "Close"),
            ] {
                if let Some(q) = l.row(t, "", 190.0) {
                    let w = l.ui.p.measure(k, 12.5, 600) + 20.0;
                    let r = rect(q.right() - w, q.cy() - 13.0, w, 26.0);
                    l.ui.p.fill(r, 8.0, l.ui.c.track);
                    l.ui.center(k, r, 12.5, 600, l.ui.c.dim);
                }
            }
            l.note("While a window that runs as administrator is in front, Windows keeps these keys to itself.");
        }
        Page::Ai => {
            l.section("Where the numbers come from");
            match st.found.t3 {
                Some(n) => {
                    let sub = format!("Found: {}", plural(n as u64, "account with limits", "accounts with limits"));
                    l.toggle("T3 Code", &sub, cfg.ai.t3, |c| c.ai.t3 ^= true);
                }
                None => {
                    l.row("T3 Code", "Not on this PC. It knows the limits of all accounts you use in it", 0.0);
                }
            }
            let (now, sub) = match (cfg.ai.claude, st.claude_ready, st.found.claude) {
                (true, true, _) => (Claude::Code, "Connected: limits update while you use it"),
                (true, _, true) => (Claude::App, "Claude Code also tells when limits start over"),
                (false, _, true) => (Claude::Off, "Nothing is read"),
                _ => (Claude::Off, "Reads your limits from Claude Code, never your account"),
            };
            let mut ways = vec![("Off", Claude::Off), ("App", Claude::App), ("Claude Code", Claude::Code)];
            ways.retain(|w| w.1 != Claude::App || st.found.claude);
            l.choose("Claude", sub, &ways.into_iter().map(|(n, c)| (n.to_string(), now == c, Act::Claude(c))).collect::<Vec<_>>());
            l.toggle("Codex", "Reads what it writes down on this PC", cfg.ai.codex, |c| c.ai.codex ^= true);
            for (i, s) in cfg.ai.sources.iter().enumerate() {
                let name = if s.starts_with("https://") { short_url(s) } else { bardeck_platform::util::file_stem(s) };
                let sub = match st.found.own.get(i) {
                    Some(0) => "No limits in there".to_string(),
                    Some(n) => plural(*n as u64, "account with limits", "accounts with limits"),
                    None => String::new(),
                };
                let gone = s.clone();
                l.button(&name, &sub, "Remove", Act::Set(Rc::new(move |c| c.ai.sources.retain(|x| *x != gone))));
            }
            l.field("Something else", "A JSON file or an https:// address", Field::Limits, "C:\\…\\limits.json");
            l.button("Example of such a file", "Any program or script can write one", "Copy", Act::Copy(EXAMPLE.into()));
            if !st.accounts.is_empty() {
                l.section("Accounts");
                for (p, seat) in st.accounts.iter().zip(seats(&cfg.ai, &st.accounts)) {
                    let used = p.main(cfg.ai.number, utc(st)).iter().map(|w| limit(&cfg.ai, w.used)).collect::<Vec<_>>().join(" and ");
                    let sub = if p.maker == p.name { used } else { format!("{}, {used}", p.maker) };
                    let to = |s: Seat| -> Change {
                        let id = p.id.clone();
                        Rc::new(move |c: &mut Config| {
                            c.ai.accounts.insert(id.clone(), s);
                        })
                    };
                    l.pick(&p.name, &sub, &[("On the bar", Seat::Bar), ("In the panel", Seat::Panel), ("Hidden", Seat::Hidden)].map(|(n, s)| (n, seat == s, to(s))));
                }
            }
            l.section("On the bar");
            l.pick("How much to show", "A click always shows everything", picks!(cfg.ai.detail, ai.detail; "Only rings" => Detail::Rings, "Numbers" => Detail::Numbers, "Names too" => Detail::Names));
            l.pick("Numbers and rings show", "", picks!(cfg.ai.count, ai.count; "What is left" => Count::Left, "What is used" => Count::Used));
            l.pick(
                "Which limit",
                "Both: the ring of the session is around the one of the week",
                picks!(cfg.ai.number, ai.number; "Both" => Number::Both, "The most used" => Number::Fullest, "Session" => Number::Session, "Week" => Number::Week),
            );
            l.island("Show this island", "", Island::Ai);
            l.section("Notifications");
            l.toggle("Tell me about my limits", "When one is nearly used up, and when it is back", cfg.ai.warn, |c| c.ai.warn ^= true);
        }
        Page::Feeds => {
            l.section("Weather");
            match &cfg.weather.town {
                Some(t) => l.button(&t.name, &t.region, "Remove", Act::Set(Rc::new(|c| c.weather.town = None))),
                None => {
                    l.field("Town", "Weather comes from Open-Meteo once you choose one", Field::Town, "Search for a town");
                    for t in st.towns.iter().take(6) {
                        l.button(&t.name, &t.region, "Choose", Act::Town(t.clone()));
                    }
                }
            }
            l.pick("Units", "", picks!(cfg.weather.units, weather.units; "°C" => Units::Celsius, "°F" => Units::Fahrenheit));
            l.section("Calendars");
            for (i, u) in cfg.feeds.calendars.iter().enumerate() {
                l.button(
                    &short_url(u),
                    "Refreshes every half hour",
                    "Remove",
                    Act::Set(Rc::new(move |c| {
                        if i < c.feeds.calendars.len() {
                            c.feeds.calendars.remove(i);
                        }
                    })),
                );
            }
            l.field("Add a calendar", "Private .ics address from Google, Outlook or Apple", Field::Calendar, "https://…");
            l.section("Accounts");
            l.field("GitHub", "Shows public contributions of this user", Field::Github, "User name");
        }
        Page::Phone => {
            if !cfg.deck.uses(DeckApp::Sync) {
                let on = |c: &mut Config| {
                    c.deck.on = true;
                    c.deck.off.retain(|a| *a != DeckApp::Sync);
                };
                l.button("SyncDeck is switched off here", "It brings the phone to this PC", "Switch on", Act::Set(Rc::new(on)));
                return;
            }
            l.section("Connection");
            let open = Act::Deck(DeckApp::Sync, vec![]);
            match st.deck.phones.first() {
                _ if st.deck.exe(DeckApp::Sync).is_none() => {
                    l.row("SyncDeck is not on this PC", "It brings the phone here", 0.0);
                }
                Some(p) => l.button(&p.name, &super::deck::how(st, p), "Open SyncDeck", open),
                None => l.button("No phone here", "Connect one in SyncDeck", "Open SyncDeck", open),
            }
            l.section("On the bar");
            l.island("Phone on the bar", "Its battery, calls and notifications. Without it, calls and notifications are in the pill", Island::Phone);
            l.toggle("Calls", "Answer, decline or hang up from here", cfg.deck.calls, |c| c.deck.calls ^= true);
            l.toggle("Missed calls", "Marked in red on the bar, with a button to call back", cfg.deck.missed, |c| c.deck.missed ^= true);
            l.toggle("Recent calls", "The last few, to call back with a click. SyncDeck on the phone has to be allowed to see them", cfg.deck.recent, |c| c.deck.recent ^= true);
            l.toggle("Buttons of the app", "Such as “Like” or “Mark as read”, on notifications of the phone", cfg.deck.buttons, |c| c.deck.buttons ^= true);
            l.toggle("Reply to messages", "A button on messages that can be answered", cfg.deck.replies, |c| c.deck.replies ^= true);
            l.section("Good to know");
            l.note("Click the phone on the bar for its notifications and to call somebody. Which notifications the phone sends is chosen in SyncDeck on the phone.");
        }
        Page::Deck => {
            l.toggle("Work with the other Deck apps", "Everything stays on this PC", cfg.deck.on, |c| c.deck.on ^= true);
            if cfg.deck.on {
                l.section("Apps");
                // HomeDeck cannot be had anywhere, so only those who have it see it.
                for a in DeckApp::ALL.iter().copied().filter(|a| *a != DeckApp::Home || st.deck.exe(*a).is_some()) {
                    let on = !cfg.deck.off.contains(&a);
                    let sub = if !on {
                        "Left alone"
                    } else if st.deck.exe(a).is_none() {
                        "Not on this PC"
                    } else if needs(a).is_some_and(|n| !st.deck.can(n)) {
                        "Can do more here once it is updated"
                    } else {
                        gives(a)
                    };
                    l.switch(a.name(), sub, on, Act::Set(Rc::new(move |c| if on { c.deck.off.push(a) } else { c.deck.off.retain(|x| *x != a) })));
                }
                l.section("Good to know");
                l.note("In Start: “plan buy milk tomorrow”, “note …”, “event dentist friday 15:00”, “play …”, “ask …”, “call …”, “wake …”, “turn on …”.");
            }
        }
        Page::Privacy => {
            l.section("What stays here");
            l.note("There is no account and no tracking. Notes, codes, clipboard, screen time and the list of your files live in one folder on this PC and are never sent anywhere.");
            l.toggle("Remember what I copy", "Passwords from password managers are always skipped", cfg.feeds.clipboard, |c| c.feeds.clipboard ^= true);
            if cfg.feeds.clipboard {
                l.toggle("Leave out passwords and keys", "What looks like a password, an access key or a token", cfg.feeds.skip_secrets, |c| c.feeds.skip_secrets ^= true);
            }
            l.section("What goes online");
            l.note("GitHub is asked once a day for a new version of BarDeck, unless you switch that off under System. The rest only if you switch it on: weather (Open-Meteo), calendars at the addresses you add, public contributions from GitHub, the names of what you watch on Netflix (and TVmaze). Web searches open in your browser.");
            l.button("Your data", "", "Open folder", Act::Url(bardeck_platform::util::data_dir().to_string_lossy().into_owned()));
        }
        Page::System => {
            l.section("Updates");
            let u = &st.renewal;
            let title = format!("Version {}", Version::own());
            match (&u.stage, u.other()) {
                (Stage::Fetching(_), _) => drop(l.row(&title, "Fetching the new version", 0.0)),
                (Stage::Ready, Some(r)) => l.button(&title, &format!("{} is installed as soon as you are away for a moment", r.version), "Install now", Act::Update),
                (Stage::Looking, _) => drop(l.row(&title, "Looking for a new version…", 0.0)),
                (Stage::Failed(e), _) => l.button(&title, e, "Look again", Act::LookForUpdate),
                (_, Some(r)) => l.button(&title, &format!("BarDeck {} is here", r.version), "See what is new", Act::Open(What::Update)),
                (_, None) => {
                    let when = u.looked.map_or("Looks once a day by itself, if you let it".into(), |t| format!("This is the newest version · looked at {}", st.clock(minutes(t))));
                    l.button(&title, &when, "Look for a new one", Act::LookForUpdate);
                }
            }
            if u.release.as_ref().is_some_and(|r| r.version == Version::own()) {
                l.button("What is new", "The changes in this version", "Show", Act::Open(What::Update));
            }
            l.toggle("Update by itself", "Asks GitHub once a day, and installs while you are away", cfg.general.updates, |c| c.general.updates ^= true);
            l.section("Where to find it");
            for (k, on) in Link::ALL.into_iter().zip(st.links) {
                let (title, sub) = match k {
                    Link::Desktop => ("Desktop shortcut", "Opens BarDeck, or its settings while it runs"),
                    Link::Start => ("Start menu shortcut", "In the list of apps of Start"),
                };
                l.switch(title, sub, on, Act::Shortcut(k, !on));
            }
            l.section("BarDeck itself");
            l.button("Quit", "The Windows taskbar comes back at once", "Quit", Act::Quit);
            l.button("Remove BarDeck from this PC", "Asks first. The Windows taskbar comes back", "Uninstall BarDeck…", Act::Remove);
        }
        Page::Support => {
            l.section("Enjoying BarDeck?");
            l.note("BarDeck is free, with no ads, no account and no tracking. If it makes your days a little easier, a donation helps keep it and the other Deck apps going.");
            l.button("Donate", "Opens PayPal in your browser. Any amount is welcome, and thank you!", "Donate with PayPal", Act::Url(DONATE.into()));
            l.section("About");
            l.button(&format!("{} {}", bardeck_core::APP, Version::own()), "Its code and its changes", "GitHub page", Act::Url(SOURCE.into()));
            l.button("Something is wrong?", "Tell about a problem, or wish for something", "Report a problem", Act::Url(format!("{SOURCE}/issues/new/choose")));
            l.note("Free software under the GPL 3.0 licence, without any warranty. An independent project, not connected with Microsoft.");
        }
    }
}

/// What an app adds here.
fn gives(a: DeckApp) -> &'static str {
    match a {
        DeckApp::Plan => "Tasks and events in the calendar; “plan”, “note” and “event” in Start",
        DeckApp::Music => "Your songs in Start: “play …”",
        DeckApp::Sync => "The phone on the bar, calls, and files sent from anywhere",
        DeckApp::Chat => "“ask …” in Start",
        DeckApp::Home => "Switches at home in Start: “turn on …”",
        DeckApp::Net => "“wake …” in Start; from the network menu",
        DeckApp::Sense => "Health of the battery; from the menus of processor and memory",
        DeckApp::Game => "Your games in Start",
        DeckApp::Tidy => "Show or hide the desktop icons from Start",
        DeckApp::Pack => "Zip and unzip what you find",
        DeckApp::Disk => "What takes the space in a folder",
        DeckApp::Clean => "Look up an app from its menu",
        DeckApp::Files => "Your files with Win+E; folders found in Start",
    }
}
fn needs(a: DeckApp) -> Option<(DeckApp, bardeck_core::deck::Version)> {
    use bardeck_core::deck::*;
    [ADD, ASK, TOGGLE, SWITCH, DIAL].into_iter().find(|n| n.0 == a)
}

/// Limits from anywhere, in the format of `usage::own`.
const EXAMPLE: &str = r#"{"name": "Budget", "windows": [{"label": "Tokens", "used": 40, "of": 200, "resets_at": "2027-02-01", "minutes": 43200}]}"#;

fn accent(l: &mut List) {
    let st = l.ui.st;
    let cur = st.cfg.look.accent.clone();
    let Some(q) = l.row("Accent", "Automatic follows the wallpaper", 321.0) else { return };
    let c = l.ui.c;
    let choices = ["", Palette::DECK, "#7aa2f7", "#a78bfa", "#f472b6", "#fb7185", "#fb923c", "#facc15", "#4ade80", "#2dd4bf"];
    let mut x = q.right();
    for hex in choices.iter().rev() {
        let r = rect(x - 28.0, q.cy() - 13.0, 26.0, 26.0);
        x -= 31.0;
        let col = bardeck_core::color::Color::parse(hex).unwrap_or(st.accent);
        l.ui.p.circle(r.cx(), r.cy(), 10.0, col);
        if hex.is_empty() {
            l.ui.center("A", r, 11.0, 600, bardeck_core::color::rgb(0x101014));
        }
        if *hex == cur {
            l.ui.p.ring(r.cx(), r.cy(), 12.6, 1.8, 1.0, c.text, c.text);
        }
        let v = hex.to_string();
        let name = if hex.is_empty() { "Automatic" } else { hex };
        l.ui.spot(r, name, 13.0, Act::Set(Rc::new(move |c| c.look.accent = v.clone()))).role = Role::Radio(*hex == cur);
    }
}

fn short_url(u: &str) -> String {
    let host = u.split("//").nth(1).unwrap_or(u).split('/').next().unwrap_or(u);
    format!("{host}/…")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_last_pages_are_those_of_every_deck_app() {
        let names: Vec<_> = Page::ALL.iter().map(|p| page(*p).1).collect();
        assert_eq!(names[names.len() - 3..], ["Appearance", "System", "Support"]);
        assert_eq!(names.iter().collect::<std::collections::HashSet<_>>().len(), names.len());
    }
    #[test]
    fn settings_are_found_by_the_beginnings_of_their_words() {
        let found = |q: &str, text: &str| fits(&words(q), text);
        assert!(found("win v", "Shortcuts Win+V What you copied"));
        assert!(found("Win+V", "Shortcuts Win+V What you copied"));
        assert!(found("glass dark", "Appearance Glass Theme  Dark Light Like Windows"));
        assert!(!found("ai", "Bar Keep space for the bar again"), "not in the middle of a word");
        assert!(!found("dark phone", "Appearance Glass Theme  Dark Light Like Windows"));
        assert!(words(" + ").is_empty());
    }
}
