//! What each piece of glass shows. Views only read the state; clicking returns an `Act`.
pub mod around;
pub mod bar;
pub mod clips;
pub mod clock;
pub mod colour;
pub mod deck;
pub mod emoji;
pub mod gadgets;
pub mod game;
pub mod home;
pub mod menu;
pub mod native;
pub mod quick;
pub mod run;
pub mod settings;
pub mod snap;
pub mod start;
pub mod switcher;
pub mod update;
pub mod voice;
pub mod welcome;
pub mod widgets;

use crate::state::*;
use crate::ui::{Ctx, Ui};
use bardeck_compose::painter::Shared;
use bardeck_core::config::Island;

/// Parts of the state. A view is painted again only when one of its parts changed.
pub mod topic {
    pub const CLOCK: u32 = 1;
    pub const MEDIA: u32 = 1 << 1;
    pub const SOUND: u32 = 1 << 2;
    pub const NET: u32 = 1 << 3;
    pub const POWER: u32 = 1 << 4;
    pub const STATS: u32 = 1 << 5;
    pub const APPS: u32 = 1 << 6;
    pub const ICONS: u32 = 1 << 7;
    pub const NOTES: u32 = 1 << 8;
    pub const TRAY: u32 = 1 << 9;
    pub const WEATHER: u32 = 1 << 10;
    pub const AGENDA: u32 = 1 << 11;
    pub const LISTS: u32 = 1 << 12;
    pub const TIMER: u32 = 1 << 13;
    pub const SEARCH: u32 = 1 << 14;
    pub const LIMITS: u32 = 1 << 15;
    pub const GITHUB: u32 = 1 << 16;
    pub const SCREEN: u32 = 1 << 17;
    pub const WALL: u32 = 1 << 18;
    pub const EDIT: u32 = 1 << 19;
    pub const PRIVACY: u32 = 1 << 20;
    pub const PILL: u32 = 1 << 21;
    pub const VIEW: u32 = 1 << 22;
    /// Disks and Recycle Bin, which change far less often than the other measurements.
    pub const STORE: u32 = 1 << 23;
    /// Titles and buttons of windows. Some programs change theirs every second, and the bar shows neither.
    pub const WINDOWS: u32 = 1 << 24;
    /// What the other Deck apps have.
    pub const DECK: u32 = 1 << 25;
    /// Moving pictures are at their next one.
    pub const FILM: u32 = 1 << 26;
    pub const VOICE: u32 = 1 << 27;
    pub const DESKTOPS: u32 = 1 << 28;
    /// Every second, where somebody wants to see them.
    pub const SECOND: u32 = 1 << 29;
    pub const UPDATE: u32 = 1 << 30;
    pub const ALL: u32 = u32::MAX;
}

/// What a surface is called, for those who cannot see it.
pub fn title(st: &State, w: &What) -> String {
    match w {
        What::Home => "Home".into(),
        What::Clock => "Calendar".into(),
        What::Start => "Start".into(),
        What::Code => "Login code".into(),
        What::Clips => "Clipboard".into(),
        What::Emoji => "Emoji".into(),
        What::Run => "Run".into(),
        What::Snap => "Snap".into(),
        What::Game => "Game".into(),
        What::Voice => "Voice typing".into(),
        What::Shot => "Screenshot".into(),
        What::Groups => "Window groups".into(),
        What::Colour => "Colour".into(),
        What::Update => "New version".into(),
        What::Quick(Quick::Notes) => "Notifications".into(),
        What::Quick(Quick::Tray) => "In the background".into(),
        What::Quick(Quick::Ease) => "Accessibility".into(),
        What::Quick(Quick::Vpn) => "VPN".into(),
        What::Quick(Quick::Cast) => "Cast".into(),
        What::Quick(Quick::Project) => "Project".into(),
        What::Quick(_) => "Quick settings".into(),
        What::Weather => "Weather".into(),
        What::Windows(id) => st.app_name(id),
        What::Carried(w) => st.wins.iter().find(|x| x.hwnd == *w).map_or(String::new(), |x| x.title.clone()),
        What::Settings(_) => "Settings".into(),
        What::Welcome(_) => bardeck_core::APP.into(),
        What::Switcher => "Switch windows".into(),
        What::Menu(Menu::Uninstall(id)) => menu::question(st, id),
        What::Gadget(g) => gadgets::name(*g).into(),
        What::Menu(_) => "Menu".into(),
        What::Tip(t) => t.clone(),
        What::Island(i) | What::Widget(i) => settings::island_name(*i).into(),
    }
}

pub fn topics(w: &What) -> u32 {
    use bardeck_core::config::{Gadget, Island as I};
    use topic::*;
    match w {
        What::Gadget(Gadget::Clock) => CLOCK,
        What::Gadget(Gadget::Network) => STATS | NET,
        What::Gadget(Gadget::System) => STATS,
        What::Gadget(Gadget::Disk | Gadget::Bin) => STORE,
        What::Island(I::Pill) => PILL | MEDIA | TIMER | NOTES | ICONS | AGENDA | CLOCK | SOUND | LISTS,
        What::Island(I::Status) => SECOND | CLOCK | NET | SOUND | POWER | WEATHER | PRIVACY | NOTES,
        What::Island(I::ShowDesktop) => 0,
        What::Island(I::Desktops) => DESKTOPS,
        What::Widget(I::Desktops) => DESKTOPS | EDIT | VIEW,
        What::Island(I::Apps) | What::Widget(I::Apps) => APPS | ICONS | NOTES,
        What::Island(I::Memory | I::Cpu | I::Gpu | I::Network) => STATS,
        What::Widget(I::Memory | I::Cpu | I::Gpu | I::Network) => STATS | ICONS,
        What::Island(I::Disk) | What::Widget(I::Disk) => STORE,
        What::Island(I::Ai) | What::Widget(I::Ai) => LIMITS | CLOCK,
        What::Island(I::Github) | What::Widget(I::Github) => GITHUB,
        What::Island(I::ScreenTime) | What::Widget(I::ScreenTime) => SCREEN | ICONS | VIEW,
        What::Island(I::Wallpaper) | What::Widget(I::Wallpaper) => WALL | ICONS,
        What::Island(I::Phone) => DECK | NOTES | PILL | TIMER | ICONS,
        What::Widget(I::Phone) => NOTES | TIMER | ICONS | DECK | LISTS | EDIT | VIEW | CLOCK,
        What::Groups => VIEW | EDIT | ICONS,
        What::Colour => VIEW,
        What::Update => UPDATE | VIEW,
        What::Quick(Quick::Power) => POWER | STATS | ICONS | DECK | VIEW,
        What::Widget(_) => VIEW,
        What::Home => MEDIA | SOUND | TIMER | NOTES | ICONS | CLOCK | LISTS | EDIT | VIEW,
        What::Clock => SECOND | CLOCK | AGENDA | LISTS | DECK | EDIT | VIEW | ICONS,
        What::Start => SEARCH | ICONS | APPS | EDIT | VIEW,
        What::Code => PILL | VIEW,
        What::Clips => LISTS | ICONS | EDIT | VIEW | CLOCK,
        What::Emoji => EDIT | VIEW | FILM,
        What::Run => EDIT | VIEW,
        What::Snap => VIEW | APPS | WINDOWS | ICONS,
        What::Game => STATS | SOUND | MEDIA | CLOCK | PILL | ICONS | VIEW,
        What::Voice => VOICE,
        What::Shot => PILL | LISTS | ICONS | VIEW,
        What::Switcher => VIEW | ICONS | EDIT,
        What::Quick(Quick::Tray) => TRAY | VIEW,
        What::Quick(Quick::Notes) => NOTES | ICONS | CLOCK | VIEW,
        What::Quick(_) => SOUND | NET | POWER | TRAY | ICONS | VIEW | EDIT | TIMER,
        What::Weather => WEATHER,
        What::Windows(_) | What::Carried(_) => APPS | WINDOWS | ICONS,
        What::Menu(_) => VIEW,
        What::Tip(_) => 0,
        What::Settings(_) | What::Welcome(_) => VIEW | EDIT | ICONS | DECK | UPDATE,
    }
}

/// What a surface is, in two parts: the panel around the list, and the list in it.
pub struct Key {
    shell: String,
    content: String,
}

/// How much of a surface a change replaces.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// The same list: paint in place.
    InPlace,
    /// The same panel, another list in it: the chrome stays, only the list cross-fades.
    Content,
    /// Another panel: the whole page cross-fades.
    Page,
}

pub fn change(old: &Key, new: &Key) -> Change {
    if old.shell != new.shell {
        Change::Page
    } else if old.content != new.content {
        Change::Content
    } else {
        Change::InPlace
    }
}

pub fn key(st: &State, w: &What) -> Key {
    use bardeck_core::config::Island as I;
    let (shell, content) = match w {
        What::Island(I::Pill) => (
            match st.pill() {
                Pill::Media => format!("m{}", st.track.as_ref().map_or("", |t| t.title.as_str())),
                Pill::Shot => format!("s{}", st.shot.map_or(0, |s| s.id)),
                Pill::Toast => st.toast.as_ref().map_or(String::new(), |t| format!("t{}{}", t.note.id, t.note.title)),
                Pill::Brightness(_) => "b".into(),
                p => format!("{p:?}"),
            },
            String::new(),
        ),
        What::Island(I::Phone) => {
            let of = st.phone_toast.as_ref().filter(|_| st.phone() == OnPhone::Note).map_or(0, |t| t.note.id);
            (format!("p{:?}{of}", st.phone()), String::new())
        }
        What::Island(i) => (format!("{i:?}"), String::new()),
        What::Home => ("home".into(), format!("{:?}", st.tab)),
        What::Clock => ("clock".into(), format!("{:?}", st.day)),
        What::Clips => ("clips".into(), format!("{:?}", st.sort)),
        What::Emoji => ("emoji".into(), format!("{}", st.emoji.group)),
        What::Update => (format!("update{:?}", std::mem::discriminant(&st.renewal.stage)), String::new()),
        What::Snap => (format!("snap{:?}", st.snap.next), String::new()),
        // The results are chrome, not a list, and the panel changes size: a page change.
        What::Start => (format!("start{}", st.draft(Field::Search).is_empty()), String::new()),
        What::Settings(p) => ("settings".into(), if settings::searching(st) { "search".into() } else { format!("{p:?}") }),
        w => (format!("{w:?}"), String::new()),
    };
    Key { shell, content }
}

/// Size in units of the interface, before scaling.
pub fn size(st: &State, sh: &Shared, ctx: Ctx, w: &What) -> (f32, f32) {
    match w {
        What::Island(i) => bar::size(st, sh, ctx, *i),
        What::Gadget(g) => gadgets::size(st, *g),
        What::Home => home::size(st, ctx),
        What::Clock => clock::size(st, ctx),
        What::Start => start::size(st, ctx),
        What::Code => bar::CODE_SIZE,
        What::Clips => clips::size(st, ctx),
        What::Emoji => emoji::size(st, ctx),
        What::Run => run::size(st),
        What::Snap => snap::size(st),
        What::Game => game::size(st, ctx),
        What::Voice => voice::SIZE,
        What::Shot => clips::shot_size(st),
        What::Groups => deck::groups_size(st),
        What::Colour => colour::size(st, ctx),
        What::Update => update::size(st, sh, ctx),
        What::Widget(Island::Phone) => deck::phone_size(st),
        What::Widget(Island::Desktops) => around::desktops_size(st, ctx),
        What::Switcher => switcher::size(st, ctx),
        What::Quick(q) => quick::size(st, ctx, *q),
        What::Widget(_) | What::Weather | What::Windows(_) => widgets::size(st, ctx, w),
        What::Carried(_) => widgets::PREVIEW,
        What::Menu(Menu::Native(w)) => native::size(st, sh, ctx, *w),
        What::Menu(m) => menu::size(st, sh, m),
        What::Tip(t) => (sh.measure(t, 12.5, 400, None).0.min(420.0).ceil() + 22.0 + if swatch(t).is_some() { 22.0 } else { 0.0 }, 30.0),
        What::Settings(_) => (settings::WINDOW.0.min(ctx.w), settings::WINDOW.1.min(ctx.h)),
        What::Welcome(_) => welcome::SIZE,
    }
}

/// Whether one simply takes the place of the other, as colours under a moving pointer do.
pub fn flows(a: &What, b: &What) -> bool {
    matches!((a, b), (What::Tip(a), What::Tip(b)) if swatch(a).is_some() && swatch(b).is_some())
}
/// A tip that names a colour shows it too.
fn swatch(t: &str) -> Option<bardeck_core::color::Color> {
    t.starts_with('#').then(|| bardeck_core::color::Color::parse(t)).flatten()
}

/// Corner radius of the glass.
pub fn radius(w: &What, h: f32) -> f32 {
    match w {
        What::Island(_) => (h / 2.0).min(10.0),
        What::Menu(_) | What::Gadget(_) | What::Carried(_) => 10.0,
        What::Tip(_) => 6.0,
        // It fills its window, and Windows rounds that.
        What::Settings(_) => 0.0,
        _ => 12.0,
    }
}

pub fn draw(ui: &mut Ui, w: &What) {
    match w {
        What::Island(i) => bar::draw(ui, *i),
        What::Gadget(g) => gadgets::draw(ui, *g),
        What::Home => home::draw(ui),
        What::Clock => clock::draw(ui),
        What::Start => start::draw(ui),
        What::Code => bar::code(ui),
        What::Clips => clips::draw(ui),
        What::Emoji => emoji::draw(ui),
        What::Run => run::draw(ui),
        What::Snap => snap::draw(ui),
        What::Game => game::draw(ui),
        What::Voice => voice::draw(ui),
        What::Shot => clips::shot(ui),
        What::Groups => deck::groups(ui),
        What::Colour => colour::draw(ui),
        What::Update => update::draw(ui),
        What::Widget(Island::Phone) => deck::phone(ui),
        What::Widget(Island::Desktops) => around::desktops(ui),
        What::Switcher => switcher::draw(ui),
        What::Quick(q) => quick::draw(ui, *q),
        What::Widget(_) | What::Weather | What::Windows(_) | What::Carried(_) => widgets::draw(ui, w),
        What::Menu(Menu::Native(w)) => native::draw(ui, *w),
        What::Menu(m) => menu::draw(ui, m),
        What::Tip(t) => {
            let mut a = ui.p.area();
            if let Some(c) = swatch(t) {
                a.cut_left(9.0);
                ui.p.fill(a.cut_left(16.0).center(16.0, 16.0), 5.0, c);
            }
            ui.center(t, a.inset(6.0, 0.0), 12.5, 400, ui.c.text);
        }
        What::Settings(p) => settings::draw(ui, *p),
        What::Welcome(n) => welcome::draw(ui, *n),
    }
}

/// The scrolled part, if `draw` declared one. The area is as wide as the window onto it.
pub fn body(ui: &mut Ui, w: &What) {
    match w {
        What::Home => home::body(ui),
        What::Clock => clock::body(ui),
        What::Start => start::body(ui),
        What::Clips => clips::body(ui),
        What::Emoji => emoji::body(ui),
        What::Groups => deck::group_list(ui),
        What::Colour => colour::list(ui),
        What::Update => update::body(ui),
        What::Widget(Island::Phone) => deck::list(ui),
        What::Widget(Island::Desktops) => around::desktop_list(ui),
        What::Quick(q) => quick::body(ui, *q),
        What::Settings(p) => settings::body(ui, *p),
        What::Widget(_) | What::Weather | What::Windows(_) => widgets::body(ui, w),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_the_list_changes_under_the_same_chrome() {
        let look = bardeck_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true };
        let mut st = State::new(Default::default(), look);
        let home = key(&st, &What::Home);
        st.tab = Tab::Notes;
        let notes = key(&st, &What::Home);
        assert_eq!(change(&home, &notes), Change::Content);
        assert_eq!(change(&notes, &key(&st, &What::Home)), Change::InPlace);
        let today = key(&st, &What::Clock);
        st.day = st.day.add(1);
        assert_eq!(change(&today, &key(&st, &What::Clock)), Change::Content);
        assert_eq!(change(&key(&st, &What::Settings(Page::General)), &key(&st, &What::Settings(Page::Look))), Change::Content);
        let clips = key(&st, &What::Clips);
        st.sort = bardeck_core::stash::Sort::Pictures;
        assert_eq!(change(&clips, &key(&st, &What::Clips)), Change::Content);
        assert_eq!(change(&key(&st, &What::Quick(Quick::Main)), &key(&st, &What::Quick(Quick::Wifi))), Change::Page);
        assert_eq!(change(&key(&st, &What::Welcome(0)), &key(&st, &What::Welcome(1))), Change::Page);
        assert_eq!(change(&home, &key(&st, &What::Settings(Page::General))), Change::Page);
    }
}
