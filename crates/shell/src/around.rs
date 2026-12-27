//! What Windows keeps around its taskbar: desktops, the lists of apps, radios, drives, other time zones.
use crate::app::{App, Tick};
use crate::jobs::Msg;
use crate::overlay::Slot;
use crate::state::*;
use crate::views::topic;
use bardeck_core::config::Island;
use bardeck_core::edit::TextBox;
use bardeck_core::jumps::To;
use bardeck_core::tasks::{last_used, to_show, EXPLORER};
use bardeck_platform::{air, apps, desktops, ease, jumps, usb, util, wins};
use std::sync::mpsc::channel;
use std::time::Duration;

/// As long as this the menu of an app waits for what it has of its own. Mostly it takes a tenth of that.
const PATIENCE: Duration = Duration::from_millis(150);

impl App {
    // Lists of apps.

    /// Before the menu of an app opens, so that it does not grow under the pointer.
    pub fn load_jumps(&mut self, id: &str) {
        self.st.jumps.clear();
        if !self.st.cfg.bar.jumps || id.starts_with("steam:") {
            return;
        }
        let (tx, rx) = channel();
        let of = id.to_string();
        util::thread("jumps", move || drop(tx.send(jumps::read(&of))));
        self.st.jumps = rx.recv_timeout(PATIENCE).unwrap_or_default();
    }
    pub fn jump(&mut self, id: String, to: To) {
        self.expect();
        self.close(false);
        self.starts(&id);
        let link = self.link.clone();
        util::thread("jump", move || {
            if !jumps::go(&id, &to) {
                link.send(Msg::Say("That did not open".into(), "It may have been moved or deleted".into()));
            }
        });
    }

    // Files on an app.

    /// Something is being dragged over the bar: the app under it comes forward after a moment, as on the taskbar.
    pub fn over_app(&mut self, id: Option<String>) {
        if self.drop_on != id {
            self.cancel(Tick::Spring);
            if id.is_some() {
                self.after(Tick::Spring, 700);
            }
            self.drop_on = id;
        }
    }
    pub fn spring(&mut self) {
        let windows = self.drop_on.as_ref().and_then(|id| self.st.tasks.iter().find(|t| t.id == *id)).map(|t| &t.windows[..]);
        if let Some(h) = windows.and_then(|w| to_show(w, self.st.active)) {
            wins::activate(h);
        }
    }
    /// Whether the files went to an app. The File Explorer opens none by itself.
    pub fn dropped_on_app(&mut self, files: &[String]) -> bool {
        self.cancel(Tick::Spring);
        let Some(id) = self.drop_on.take().filter(|id| id != EXPLORER && !id.starts_with("steam:")) else { return false };
        let (name, files, link) = (self.st.app_name(&id), files.to_vec(), self.link.clone());
        self.expect();
        self.starts(&id);
        util::thread("drop", move || {
            if !apps::open_in(&id, &files) {
                link.send(Msg::Say(format!("{name} did not take it"), "This app does not open such files".into()));
            }
        });
        true
    }

    // The apps on the bar, with the keyboard.

    pub fn last_window(&mut self, n: usize) {
        let to = self.st.tasks.get(n).and_then(|t| last_used(&t.windows, self.st.active));
        match (to, self.st.tasks.get(n).map(|t| t.id.clone())) {
            (Some(h), _) => wins::activate(h),
            (None, Some(id)) => self.act(Act::App(id), self.keyboard()),
            _ => {}
        }
    }
    /// Win+T, once more for the next one.
    pub fn along_the_bar(&mut self) {
        if !self.on_bar {
            self.close(false);
            let here = self.here();
            let Some(h) = self.screen(here).map(|s| s.input) else { return };
            self.st.monitor = here;
            self.take_keyboard(h);
            self.on_bar = true;
        }
        self.step(1);
        // The first is Start.
        if self.focus_name == "Start" {
            self.step(1);
        }
    }
    /// Where the arrows go while no panel is open.
    pub fn bar_front(&self) -> Option<(usize, Slot)> {
        let n = self.screens.iter().position(|s| s.m.id == self.st.monitor).filter(|_| self.on_bar)?;
        Some((n, Slot::Bar(Island::Apps)))
    }
    pub fn leave_bar(&mut self, back: bool) {
        if std::mem::take(&mut self.on_bar) {
            self.show_focus(None);
            if back {
                self.give_back();
            }
        }
    }

    // Desktops.

    pub fn desktop(&mut self, c: desktops::Cmd) {
        // The other desktop has windows of its own to go to.
        if matches!(c, desktops::Cmd::Go(_)) {
            self.close(false);
            self.after(Tick::Arrive, 450);
        }
        let link = self.link.clone();
        util::thread("desktop", move || match desktops::tell(&c) {
            Ok(()) if matches!(c, desktops::Cmd::Send(..)) => link.send(Msg::Moved),
            Ok(()) => {}
            Err(_) => link.send(Msg::Say("That did not work".into(), "This version of Windows keeps its desktops to itself. Win+Ctrl+D and Win+Ctrl+arrows still work".into())),
        });
    }
    /// The keyboard must not stay with nobody on a desktop one has just come to.
    pub fn arrive(&mut self) {
        self.windows();
        let ours = self.screens.iter().any(|s| s.input == wins::foreground());
        if ours && self.shown.panel.is_none() {
            if let Some(w) = self.st.wins.iter().find(|w| !w.minimized) {
                wins::activate(w.hwnd);
            }
        }
    }
    pub fn rename_desktop(&mut self, id: Option<u128>) {
        self.st.renaming = id;
        let name = id.and_then(|id| self.st.desktops.all.iter().find(|d| d.id == id)).map(|d| d.name.clone());
        self.st.drafts.insert(Field::Desktop, TextBox::new(&name.unwrap_or_default()));
        self.set_field(id.map(|_| Field::Desktop));
        self.dirty |= topic::VIEW;
    }

    // Radios.

    pub fn look_at_air(&self) {
        let post = self.link.post(Msg::Air);
        util::thread("air", move || post(air::look()));
    }
    pub fn air(&mut self, c: air::Cmd) {
        // Shown at once; the look afterwards says how it really is.
        let a = &mut self.st.air;
        match &c {
            air::Cmd::Airplane(on) => a.airplane = *on,
            air::Cmd::Hotspot(on) => a.hotspot = Some(*on),
            air::Cmd::Night(on) => a.night = Some(*on),
            air::Cmd::Vpn(name, on) => a.vpns.iter_mut().filter(|v| v.name == *name).for_each(|v| v.on = *on),
        }
        self.dirty |= topic::NET;
        let (link, post) = (self.link.clone(), self.link.post(Msg::Air));
        util::thread("air", move || {
            if let Err(e) = air::tell(&c) {
                let what = match c {
                    air::Cmd::Airplane(_) => "Airplane mode did not change",
                    air::Cmd::Hotspot(_) => "The hotspot did not change",
                    air::Cmd::Night(_) => "Night light did not change",
                    air::Cmd::Vpn(..) => "The VPN did not connect",
                };
                link.send(Msg::Say(what.into(), e.message().trim().into()));
            }
            post(air::look());
        });
    }

    // The rest.

    pub fn eject(&mut self, letter: char) {
        let link = self.link.clone();
        util::thread("eject", move || {
            link.send(match usb::eject(letter) {
                Ok(()) => Msg::Say("You can take it out now".into(), format!("Drive {letter}: is safe to remove")),
                Err(why) => Msg::Say(format!("Drive {letter}: cannot go yet"), why),
            })
        });
    }
    pub fn look_at_keys(&mut self) {
        self.st.eased = [ease::Keys::Sticky, ease::Keys::Filter, ease::Keys::Toggle].map(ease::on);
    }
    /// Other places were chosen.
    pub fn places(&mut self) {
        self.zones = self.st.cfg.home.clocks.iter().filter_map(|c| Some((c.name.clone(), util::zone(&c.zone)?))).collect();
        self.clocks();
    }
    /// How far their clocks are ahead. Changes with summer time, so every minute.
    pub fn clocks(&mut self) {
        let now = util::now();
        let v: Vec<_> = self.zones.iter().map(|(name, z)| (name.clone(), util::time_in(z, now) - util::to_local(now))).collect();
        if v != self.st.clocks {
            self.st.clocks = v;
            self.dirty |= topic::CLOCK;
        }
    }
}
