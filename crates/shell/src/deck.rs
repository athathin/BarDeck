//! What the shell does with the other Deck apps, with groups of windows, with text on the screen and with the battery.
use crate::app::{App, Tick};
use crate::jobs::{self, Msg};
use crate::state::*;
use crate::views::topic;
use bardeck_core::config::{DeckApp, Island};
use bardeck_core::edit::TextBox;
use bardeck_core::groups::{self, Group, Placed};
use bardeck_core::stash::StashKind;
use bardeck_platform::{apps, deck, util, wins};
use std::time::{Duration, Instant};

/// A group on its way back. Its apps may take a while to open their windows.
pub struct Bringing {
    windows: Vec<Placed>,
    /// Which window stands for which place, once there is one.
    found: Vec<Option<isize>>,
    until: Instant,
}
/// How long to wait for windows of a group.
const PATIENCE: Duration = Duration::from_secs(20);
/// Many programs put their window where it was last, a moment after it appeared.
const AGAIN: u64 = 800;

impl App {
    /// Look at what the other apps wrote down. Costs nothing when none of them is of interest.
    pub fn deck(&mut self) {
        let c = &self.st.cfg;
        let wanted: Vec<DeckApp> = DeckApp::ALL.iter().copied().filter(|a| c.deck.uses(*a)).collect();
        let phone = c.deck.uses(DeckApp::Sync) && (c.deck.calls || c.shows(Island::Phone));
        if phone != self.deck_watch.is_some() {
            // A ringing phone cannot wait for the next minute.
            let dir = deck::folder(DeckApp::Sync).filter(|_| phone);
            self.deck_watch = dir.and_then(|d| deck::Watch::new(&d, self.link.post(|()| Msg::DeckChanged)));
        }
        if wanted.is_empty() && self.st.deck.apps.is_empty() {
            return;
        }
        // One that was only downloaded is not in the list of Windows, but it may be pinned, by its path.
        let bar = &self.st.cfg.bar;
        let pins = self.st.pins().iter().chain(bar.start_pins.iter().flatten());
        let targets = self.st.apps.iter().map(|a| &a.target).chain(pins).filter(|t| DeckApp::ALL.iter().any(|a| a.is(t))).cloned().collect();
        jobs::deck(&self.link, wanted, targets, self.st.today());
    }
    pub fn deck_arrived(&mut self, d: Deck) {
        let calls = d.phones.call != self.st.deck.phones.call;
        let files = d.exe(DeckApp::Files).is_some() != self.st.deck.exe(DeckApp::Files).is_some();
        let events = d.planned != self.st.deck.planned;
        self.st.deck = d;
        if files {
            self.take_keys();
        }
        if events {
            self.st.merge_events();
        }
        if calls {
            if let Some(c) = self.st.call().filter(|c| !c.ongoing).map(|c| c.name.clone()) {
                crate::uia::announce(self, &format!("{c} is calling"));
            }
            self.cancel(Tick::Second);
            self.dirty |= topic::PILL;
        }
        self.dirty |= topic::DECK | topic::AGENDA;
    }
    /// Win+E: FileDeck, or the File Explorer where there is none.
    pub fn files(&mut self) {
        let ours = self.st.cfg.general.files_key && self.st.deck.exe(DeckApp::Files).is_some_and(|f| f.exe.is_file());
        if ours {
            return self.deck_open(DeckApp::Files, vec![]);
        }
        self.close(false);
        util::thread("open", || {
            util::run("explorer.exe", "", false);
        });
    }
    /// Start one of them, or have it open something.
    pub fn deck_open(&mut self, a: DeckApp, args: Vec<String>) {
        let Some(exe) = self.st.deck.exe(a).map(|f| f.exe.clone()) else { return };
        self.expect();
        self.close(false);
        util::thread("deck", move || {
            deck::ask(&exe, &args);
        });
    }
    /// Have one of them do something without showing itself. `done`: what the pill says about it.
    pub fn deck_tell(&mut self, a: DeckApp, args: Vec<String>, done: &str) {
        let Some(exe) = self.st.deck.exe(a).map(|f| f.exe.clone()) else { return };
        if deck::ask(&exe, &args) {
            if !done.is_empty() {
                self.say(done, a.name());
            }
        } else {
            self.say("That did not work", a.name());
        }
        // It has written down by then what is different now.
        self.later(Tick::Deck, 1500);
    }

    /// Let the user draw a box around some text.
    pub fn read_screen(&mut self) {
        // Our own panel should not be in the picture.
        let wait = if self.shown.panel.is_some() || self.shown.menu.is_some() { 350 } else { 0 };
        self.close(false);
        let link = self.link.clone();
        bardeck_platform::grab::text(Duration::from_millis(wait), move |t| link.send(Msg::Read(t.map_err(|e| e.message()))));
    }
    /// Text that was read from the screen or from a picture.
    pub fn read(&mut self, t: Result<String, String>) {
        match t {
            Ok(t) if t.trim().is_empty() => self.say("No text found there", ""),
            Ok(t) => {
                self.copy(&t);
                self.keep(StashKind::Text(t.clone()));
                self.say("Text copied", &t);
            }
            Err(e) => self.say("That did not work", &e),
        }
    }

    /// Windows, their apps and titles, as groups want them.
    fn standing(&self) -> Vec<(isize, &str, &str)> {
        let of = |w: &wins::Win| self.st.owner.get(&w.hwnd).map(|o| o.as_str());
        self.st.wins.iter().filter_map(|w| Some((w.hwnd, of(w)?, w.title.as_str()))).collect()
    }
    pub fn group_keep(&mut self, name: &str) {
        let name = name.trim();
        let place = |(h, app, title): (isize, &str, &str)| {
            let s = wins::stand(h)?;
            Some(Placed { app: app.into(), title: title.into(), at: s.at, screen: s.screen, maximized: s.maximized, minimized: s.minimized })
        };
        let windows: Vec<Placed> = self.standing().into_iter().filter_map(place).collect();
        if name.is_empty() || windows.is_empty() {
            return;
        }
        groups::keep(&mut self.st.groups, Group { name: name.into(), windows });
        self.st.drafts.insert(Field::Group, TextBox::default());
        self.groups_changed();
    }
    pub fn group_delete(&mut self, name: &str) {
        self.st.groups.retain(|g| g.name != name);
        self.groups_changed();
    }
    fn groups_changed(&mut self) {
        self.unsaved.groups = true;
        self.after(Tick::Save, 300);
        self.dirty |= topic::VIEW | topic::EDIT;
    }
    /// Bring the windows of a group back to where they were, and open what is missing.
    pub fn group_open(&mut self, name: &str) {
        let Some(g) = self.st.groups.iter().find(|g| g.name == name).cloned() else { return };
        self.close(false);
        let found = vec![None; g.windows.len()];
        self.bringing = Some(Bringing { windows: g.windows, found, until: Instant::now() + PATIENCE });
        self.bring();
        let Some(b) = &self.bringing else { return };
        let mut missing: Vec<String> = b.windows.iter().zip(&b.found).filter(|x| x.1.is_none()).map(|x| x.0.app.clone()).collect();
        missing.sort();
        missing.dedup();
        for id in missing {
            self.starts(&id);
            util::thread("launch", move || {
                apps::launch(&id, false);
            });
        }
    }
    /// Put the windows that are there where they belong. Those that come later follow from `windows`.
    pub fn bring(&mut self) {
        let Some(mut b) = self.bringing.take() else { return };
        let left: Vec<usize> = (0..b.found.len()).filter(|i| b.found[*i].is_none()).collect();
        let open: Vec<_> = self.standing().into_iter().filter(|w| !b.found.contains(&Some(w.0))).collect();
        let slots: Vec<Placed> = left.iter().map(|i| b.windows[*i].clone()).collect();
        let mut fresh = false;
        for (i, w) in left.into_iter().zip(groups::pair(&slots, &open)) {
            b.found[i] = w;
            fresh |= w.is_some();
        }
        if fresh {
            put(&b);
            self.later(Tick::Bring, AGAIN);
        }
        if b.found.iter().any(|f| f.is_none()) && !self.waiting(Tick::Bring) {
            self.at(Tick::Bring, b.until);
        }
        self.bringing = Some(b);
    }
    /// They have settled down, or nobody waits for the rest any more.
    pub fn brought(&mut self) {
        let Some(b) = self.bringing.take() else { return };
        put(&b);
        if b.found.iter().any(|f| f.is_none()) && b.until > Instant::now() {
            self.at(Tick::Bring, b.until);
            self.bringing = Some(b);
        }
    }

    /// Say when a charging battery is as full as it needs to be: once, until it is unplugged.
    pub fn full_enough(&mut self) {
        let limit = self.st.cfg.alerts.unplug_at;
        let Some(b) = self.st.battery.as_ref().map(|b| (b.percent, b.plugged)) else { return };
        let full = b.1 && limit > 0 && b.0 >= limit;
        // At the start it may have been like that for hours.
        let told = self.full.replace(full);
        if full && told == Some(false) {
            if self.quiet() {
                self.full = Some(false);
            } else {
                self.say(&format!("The battery is at {}%", b.0), "You can unplug the charger");
            }
        }
    }
}
fn put(b: &Bringing) {
    let screens: Vec<[i32; 4]> = util::monitors().iter().map(|m| [m.x, m.y, m.w, m.h]).collect();
    for (p, w) in b.windows.iter().zip(&b.found) {
        if let Some(w) = w {
            let at = groups::fit(p, &screens);
            // One that stands right already is left in peace.
            if !wins::stand(*w).is_some_and(|s| s.maximized == p.maximized && s.minimized == p.minimized && s.at == [at.x, at.y, at.w, at.h].map(|v| v as i32)) {
                wins::place(*w, at, p.maximized, p.minimized);
            }
        }
    }
}
