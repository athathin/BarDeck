//! The mouse and the keyboard.
use crate::acts::At;
use crate::app::{App, Tick};
use crate::overlay::{Cargo, Panel, Side, Slot};
use crate::state::*;
use crate::surface::{Place, Poke};
use crate::ui::Role;
use crate::uia::Ask;
use crate::views::topic;
use crate::win::{self, Button, Ev};
use bardeck_core::config::{Edging, Island};
use bardeck_core::edit::{Move, TextBox};
use bardeck_core::layout::{drop_index, move_item};
use bardeck_core::{pad, rect, Rect};
use bardeck_platform::media::Cmd;
use bardeck_platform::{audio, clipboard, keys, taskbar, util, wins};
use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, Instant};
use windows::Win32::UI::Input::KeyboardAndMouse::*;

/// What the held mouse button is doing. Screens are given by their input window.
pub enum Grab {
    None,
    /// Pressed on a place; it counts when released on the same one.
    Press {
        win: isize,
        slot: Slot,
        place: Place,
        label: String,
        button: Button,
        x: f32,
        y: f32,
        drag: Option<String>,
        take: Option<u64>,
    },
    /// The slider and its box, and whether it is one of the thick ones.
    Slide(Slide, Rect, bool),
    Text(Field, Slot),
    /// An app being moved along the bar.
    App(String, isize),
    /// The icon of a program in the background, in the panel it is on.
    Tray(String, Slot, isize),
    Island(Island),
    /// A window hanging on the pointer by its picture.
    Window,
}

/// A finger sliding on an edge of the touchpad.
pub struct EdgeSlide {
    slide: Slide,
    steps: pad::Steps,
    /// It has changed something, and knows better than Windows what the level is.
    pub moved: bool,
}
/// How long the pill shows the volume or the brightness.
pub const SHOWN: Duration = Duration::from_millis(1500);
/// So soon after its start a swipe back goes to the song before.
const AGAIN: Duration = Duration::from_secs(2);

/// Pointer travel that turns a click into a drag.
const APP_DRAG: f32 = 5.0;
const ISLAND_DRAG: f32 = 9.0;
const TAKE_DRAG: f32 = 6.0;
/// A click on a preview may be a hurried one.
const WINDOW_DRAG: f32 = 14.0;
/// How far one notch of the wheel scrolls.
const NOTCH: f32 = 92.0;

impl App {
    fn index(&self, win: isize) -> Option<usize> {
        self.screens.iter().position(|s| s.input == win)
    }

    pub fn input(&mut self, e: Ev) {
        match e {
            Ev::Move(h, x, y) => self.moved(h, x, y),
            Ev::Leave(h) => {
                // Automatic checks only pretend to have a pointer, so Windows says it is not here.
                if matches!(self.grab, Grab::None) && !self.run.hands_off {
                    if let Some(n) = self.index(h) {
                        self.point(n, None);
                    }
                }
            }
            Ev::Press(h, b, x, y) => self.press(h, b, x, y),
            Ev::Release(h, b, x, y) => self.release(h, b, x, y),
            // Letting go ourselves also reports this, perhaps after the next press.
            Ev::Lost if !win::captured() => self.let_go(),
            Ev::Wheel(h, d, x, y) => self.wheel(h, d, x, y),
            Ev::Key(k) => self.key_down(k),
            Ev::Char(c) => self.typed(c),
            _ => {}
        }
    }

    // The mouse.

    /// The pointer moved on screen `n`; if the bar is away, see whether it is being called.
    fn at_the_edge(&mut self, n: usize) {
        // What is full screen has the edge to itself: a video has buttons there, and in a game the
        // pointer goes anywhere without being seen.
        if self.screens[n].framed || self.screens[n].side == Side::Here || self.waiting(Tick::Reveal) || self.covered.contains(&self.screens[n].m.id) {
            return;
        }
        let x = self.screens[n].point(self.last.0 - self.screens[n].m.x, 0).0;
        self.screens[n].touched(&self.st, self.motion, x);
        self.after(Tick::Reveal, 30);
    }
    fn moved(&mut self, h: isize, x: i32, y: i32) {
        let Some(n) = self.index(h) else { return };
        let pos = (self.screens[n].m.x + x, self.screens[n].m.y + y);
        self.last = pos;
        if self.switch_cursor.is_some() && pointer_moved(&mut self.switch_cursor, pos) && matches!(self.hover, Some((_, Slot::Sheet, _))) {
            // Re-evaluate hover if a synthetic move already cached the spot under the still cursor.
            self.hover = None;
        }
        if matches!(self.grab, Grab::Window) {
            return self.haul();
        }
        self.at_the_edge(n);
        let (x, y) = self.screens[n].point(x, y);
        match &self.grab {
            Grab::None => {
                self.point(n, Some((x, y)));
                self.point_clip();
            }
            Grab::Press { slot, place, x: px, y: py, take: Some(id), button: Button::Left, .. } => {
                if (x - px).hypot(y - py) > TAKE_DRAG {
                    let (id, slot, place, scale) = (*id, *slot, *place, self.screens[n].scale);
                    self.grab = Grab::None;
                    self.squeeze(n, slot, false);
                    self.feel(n, slot, place, None);
                    self.point(n, None);
                    self.take_out(id, scale);
                }
            }
            Grab::Press { slot, place, x: px, y: py, drag, button, .. } => {
                let far = (x - px).hypot(y - py);
                if *button != Button::Left {
                    return;
                }
                match (slot, drag.clone()) {
                    (Slot::Bar(Island::Apps), Some(key)) if far > APP_DRAG => {
                        let place = *place;
                        self.hide_tip();
                        self.feel(n, Slot::Bar(Island::Apps), place, None);
                        self.grab = Grab::App(key, h);
                        self.drag_app(n, x);
                    }
                    // Only these have something to drag on a panel.
                    (Slot::Bar(_) | Slot::Pop, Some(key)) if far > APP_DRAG && !matches!(slot, Slot::Bar(Island::Apps)) => {
                        let (slot, place) = (*slot, *place);
                        self.squeeze(n, slot, false);
                        self.feel(n, slot, place, None);
                        self.point(n, None);
                        let _ = self.screens[n].with(&self.st, self.motion, slot, |_, s| s.page.pick_up(&key));
                        self.grab = Grab::Tray(key, slot, h);
                        self.drag_tray(n, x, y);
                    }
                    (Slot::Bar(i), None) if far > ISLAND_DRAG && *i != Island::Pill && self.shown.panel.is_none() => {
                        let i = *i;
                        let place = *place;
                        self.hide_tip();
                        self.squeeze(n, Slot::Bar(i), false);
                        self.feel(n, Slot::Bar(i), place, None);
                        self.grab = Grab::Island(i);
                        self.drag_island(n, i, x);
                    }
                    (Slot::Pop, None) if far > WINDOW_DRAG && matches!(self.panel(), Some(What::Windows(_))) => {
                        let (place, px, py) = (*place, *px, *py);
                        let Some((Act::Window(win), r)) = self.screens[n].spot(Slot::Pop, place).map(|(s, r)| (s.act.clone(), r)) else { return };
                        let home = self.screens[n].nest(&self.st).unwrap_or_default();
                        self.feel(n, Slot::Pop, place, None);
                        self.close(false);
                        self.point(n, None);
                        // An earlier press does not count.
                        util::pressed(VK_ESCAPE);
                        self.grab = Grab::Window;
                        self.shown.cargo = Some(Cargo { win, at: self.last, grip: (px - r.x, py - r.y), home, to: None });
                        self.haul();
                    }
                    _ => {}
                }
            }
            Grab::Slide(s, r, thick) => {
                let (s, r, thick) = (s.clone(), *r, *thick);
                self.slide(&s, r, thick, x);
            }
            Grab::Text(f, slot) => {
                let (f, slot) = (*f, *slot);
                self.place_caret(n, slot, f, x, true);
            }
            Grab::App(..) => self.drag_app(n, x),
            Grab::Tray(..) => self.drag_tray(n, x, y),
            Grab::Island(i) => {
                let i = *i;
                self.drag_island(n, i, x);
            }
            Grab::Window => {}
        }
    }

    /// The window on the pointer follows it, and where it would go is marked.
    pub fn haul(&mut self) {
        let Some(mut c) = self.shown.cargo else { return };
        // The keyboard belongs to another program, so nobody tells us about its keys.
        self.later(Tick::Haul, 60);
        if util::pressed(VK_ESCAPE) || !wins::exists(c.win) {
            win::capture(None);
            return self.let_go();
        }
        c.at = self.last;
        let (x, y) = c.at;
        let glass = |s: &crate::overlay::Overlay| {
            let (x, y) = s.point(x - s.m.x, y - s.m.y);
            s.hit(&self.st, x, y).is_some()
        };
        let back = c.home.contains(x as f32, y as f32) || self.bars().any(glass);
        c.to = if back { None } else { wins::landing(c.win, x, y) };
        self.shown.cargo = Some(c);
        if self.dirty == 0 {
            // Nothing else has changed, so there is no need to look at everything.
            self.aside();
            for s in &mut self.screens {
                if s.haul(&self.st, self.motion, Some(&c), 0).is_err() {
                    self.dirty |= topic::VIEW;
                }
            }
        }
    }
    fn drop_window(&mut self) {
        self.dirty |= topic::VIEW;
        let Some((win, to)) = self.shown.cargo.take().and_then(|c| Some((c.win, c.to?))) else { return };
        if wins::move_to(win, &to) {
            if !self.run.hands_off {
                wins::front(win);
            }
            self.after(Tick::Windows, 200);
        } else {
            self.say("This window stays where it is", "It runs as administrator, so Windows does not let others move it.");
        }
    }

    /// The pointer is at a point of screen `n`, or has left it.
    pub fn point(&mut self, n: usize, at: Option<(f32, f32)>) {
        let win = self.screens[n].input;
        let hit = at.and_then(|(x, y)| self.screens[n].hit(&self.st, x, y)).map(|(s, p)| (win, s, p));
        self.pointer = at.map(|(x, y)| (win, x, y));
        let over_apps = matches!(hit, Some((_, Slot::Bar(Island::Apps), _)));
        if hit == self.hover {
            if let (true, Some((x, _))) = (over_apps, at) {
                self.screens[n].lens_to(x);
            }
            return;
        }
        let was = std::mem::replace(&mut self.hover, hit);
        // Another surface than before: that one loses its highlight.
        if let Some((w, slot, _)) = was.filter(|w| hit.is_none_or(|h| (h.0, h.1) != (w.0, w.1))) {
            if let Some(k) = self.index(w) {
                let _ = self.screens[k].with(&self.st, self.motion, slot, |cx, s| s.page.hover(cx, None));
                if let Slot::Bar(i) = slot {
                    self.screens[k].lift(&self.st, i, false, self.motion);
                }
                if slot == Slot::Bar(Island::Apps) {
                    self.screens[k].magnify(None, self.motion);
                }
            }
        }
        if let Some((_, slot, place)) = hit {
            let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| s.page.hover(cx, place));
            if let (Slot::Bar(i), true) = (slot, was.is_none_or(|w| (w.0, w.1) != (win, slot))) {
                self.screens[n].lift(&self.st, i, true, self.motion);
            }
            if over_apps && !matches!(was, Some((w, Slot::Bar(Island::Apps), _)) if w == win) {
                self.screens[n].magnify(at.map(|a| a.0), self.motion);
            }
        }
        let spot = hit.and_then(|(_, s, p)| self.screens[n].spot(s, p?)).map(|(s, _)| s.clone());
        win::text_cursor(spot.as_ref().is_some_and(|s| s.role == Role::Field));
        // Pointing chooses in the switcher only after the cursor has moved.
        if let (Some(What::Switcher), Some(Act::Window(w) | Act::CloseWindow(w))) = (self.panel(), spot.as_ref().map(|s| &s.act)) {
            if self.switch_cursor.is_none() {
                if let Some(i) = self.st.switch.iter().position(|x| x == w).filter(|i| *i != self.st.selected) {
                    self.st.selected = i;
                    self.dirty |= topic::VIEW;
                }
            }
        }
        self.previews(hit, spot.map(|s| (s.act, s.tip)));
    }

    /// Tooltips, and pictures of an app's windows when pointing at it.
    fn previews(&mut self, hit: Option<(isize, Slot, Option<Place>)>, spot: Option<(Act, Option<String>)>) {
        self.hide_tip();
        if matches!(hit, Some((_, Slot::Menu | Slot::Sub, Some(_)))) {
            self.point_native();
        }
        // On its way to the second menu the pointer may cross other lines of the first.
        if matches!(hit, Some((_, Slot::Menu, _))) {
            self.later(Tick::Sub, 220);
        } else {
            self.cancel(Tick::Sub);
        }
        // Whoever has just called the bar is still looking for something, not pointing at it.
        let calling = self.revealed.is_some() && self.screens.iter().any(|s| self.at_edge(s));
        let rest = if calling { 1000 } else { 450 };
        let windows = match &spot {
            Some((Act::App(id), _)) if matches!(hit, Some((_, Slot::Bar(_), _))) => self.st.tasks.iter().find(|t| t.id == *id).filter(|t| !t.windows.is_empty()).map(|t| t.id.clone()),
            _ => None,
        };
        if self.soft {
            let over_it =
                matches!(hit, Some((_, s, _)) if s == Slot::Pop || matches!(s, Slot::Bar(i) if self.shown.panel.as_ref().is_some_and(|p| crate::overlay::grows_from(&self.st, &p.what) == Some(i))));
            match (&windows, self.panel()) {
                (Some(a), Some(What::Windows(b))) if a == b => self.cancel(Tick::Unhover),
                // From one app to the next without waiting.
                (Some(_), Some(What::Windows(_))) => {
                    self.cancel(Tick::Unhover);
                    self.after(Tick::Tip, 60);
                }
                _ if over_it => self.cancel(Tick::Unhover),
                _ => self.after(Tick::Unhover, 260),
            }
            if windows.is_none() && spot.as_ref().is_some_and(|s| s.1.is_some()) {
                self.after(Tick::Tip, rest);
            }
        } else if self.shown.panel.is_none() && matches!(spot, Some((Act::Open(What::Shot), _))) {
            // Long enough for a pointer that only passes by.
            self.after(Tick::Tip, 140);
        } else if windows.is_some() && self.shown.panel.is_none() || windows.is_none() && spot.is_some_and(|s| s.1.is_some()) {
            self.after(Tick::Tip, rest);
        }
    }
    /// A line that has a second menu opens it, any other closes it.
    pub fn rest_on_menu(&mut self) {
        if !self.st.native.is_empty() {
            return self.rest_on_native();
        }
        let Some((_, Slot::Menu, Some(p))) = self.hover else { return };
        match self.sub_line() {
            Some((_, line)) if line == p => {
                if self.shown.sub.is_none() {
                    self.open_sub(false);
                }
            }
            _ => self.close_sub(),
        }
    }
    fn hide_tip(&mut self) {
        self.cancel(Tick::Tip);
        if self.shown.tip.take().is_some() {
            self.dirty |= topic::VIEW;
        }
    }
    /// The pointer has rested on something long enough.
    pub fn show_tip(&mut self) {
        let Some((win, slot, Some(place))) = self.hover else { return };
        let Some(n) = self.index(win) else { return };
        if !matches!(self.grab, Grab::None) || self.shown.menu.is_some() {
            return;
        }
        let Some((s, r)) = self.screens[n].spot(slot, place).map(|(s, r)| (s.clone(), r)) else { return };
        let mon = self.screens[n].m.id;
        if let (Act::App(id), Slot::Bar(_)) = (&s.act, slot) {
            if self.st.tasks.iter().any(|t| t.id == *id && !t.windows.is_empty()) {
                if self.soft || self.shown.panel.is_none() {
                    self.open_soft(What::Windows(id.clone()), mon, r);
                }
                return;
            }
        }
        if matches!(s.act, Act::Open(What::Shot)) && self.shown.panel.is_none() {
            return self.open_soft(What::Shot, mon, r);
        }
        if let Some(t) = s.tip.filter(|t| !t.is_empty()) {
            if self.soft {
                self.close(false);
            }
            self.shown.tip = Some(Panel { what: What::Tip(t), monitor: mon, from: r, over: None });
            self.dirty |= topic::VIEW;
        }
    }

    fn press(&mut self, h: isize, button: Button, x: i32, y: i32) {
        let Some(n) = self.index(h) else { return };
        if matches!(self.grab, Grab::Window | Grab::Tray(..)) {
            // Any other button means "never mind".
            win::capture(None);
            return self.let_go();
        }
        let (x, y) = self.screens[n].point(x, y);
        self.point(n, Some((x, y)));
        self.hide_tip();
        self.show_focus(None);
        let hit = self.screens[n].hit(&self.st, x, y);
        if self.close_popup(button) {
            // It only closed what was in the way, as with a menu of ours.
            return self.resume_tray_input(h);
        }
        if self.shown.menu.is_some() && !matches!(hit, Some((Slot::Menu | Slot::Sub, _))) {
            self.close_menu();
            // The menu was in the way of whatever is under it: this click only closed it. The right button asks for the
            // menu of what is there instead.
            if button != Button::Right {
                return self.resume_tray_input(h);
            }
        }
        let Some((slot, place)) = hit else {
            // Beside the bar. Like any other place outside, it only closes what is open.
            if self.shown.panel.is_some() {
                self.close(true);
            }
            return;
        };
        let Some((spot, r)) = place.and_then(|p| self.screens[n].spot(slot, p)).map(|(s, r)| (s.clone(), r)) else {
            // The right button still asks for what can be done with whatever this is.
            if let Some(m) = self.menu_at(n, slot, x, y).filter(|_| button == Button::Right) {
                let act = Act::Open(What::Menu(m));
                let mut at = At { monitor: self.screens[n].m.id, slot, from: rect(x, y, 0.0, 0.0), x, y };
                at.x = self.menu_x(n, slot, &act, &at);
                self.act(act, at);
            } else {
                // A click on nothing leaves a field, except where typing is all there is to do.
                let stays = matches!(self.panel(), Some(What::Start | What::Clips | What::Emoji | What::Run));
                self.set_field(self.home_field().filter(|_| stays));
            }
            return;
        };
        let place = place.unwrap();
        // A tray right-click hands focus over on release, after the click is confirmed.
        // And a menu of Windows would close if its program lost the keyboard.
        if self.st.native.is_empty() && (button != Button::Right || !matches!(spot.alt, Act::TrayMenu(_))) {
            self.resume_tray_input(h);
        }
        // Using a panel that opened by itself makes it stay, and gives it the keyboard.
        if self.soft && button == Button::Left && matches!(spot.act, Act::Field(_)) {
            self.keep_open(h);
        }
        win::capture(Some(h));
        self.grab = match (&spot.act, button) {
            (Act::Slide(s), Button::Left) => {
                let thick = spot.r.h > 26.0;
                self.slide(s, r, thick, x);
                Grab::Slide(s.clone(), r, thick)
            }
            (Act::Field(f), Button::Left) => {
                self.set_field(Some(*f));
                self.place_caret(n, slot, *f, x, win::held(VK_SHIFT));
                Grab::Text(*f, slot)
            }
            _ => {
                if button == Button::Left && matches!(slot, Slot::Bar(_)) {
                    self.squeeze(n, slot, true);
                }
                self.feel(n, slot, place, Some((x, y)));
                Grab::Press { win: h, slot, place, label: spot.label.clone(), button, x, y, drag: spot.drag.clone(), take: spot.take }
            }
        };
    }
    /// What was pressed gives way and lights up at that point; `None` when it is let go.
    fn feel(&mut self, n: usize, slot: Slot, place: Place, at: Option<(f32, f32)>) {
        let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| {
            s.page.press(cx, place, at.map(|(x, y)| (x - s.rect.x, y - s.rect.y)))?;
            match s.page.spot(place).and_then(|p| p.pic.as_ref()) {
                Some(key) => s.page.poke(cx, key, if at.is_some() { Poke::Down } else { Poke::Up }),
                None => Ok(()),
            }
        });
    }
    /// What the right button brings at a point where nothing in particular has a menu of its own.
    fn menu_at(&self, n: usize, slot: Slot, x: f32, y: f32) -> Option<Menu> {
        let s = self.screens[n].surface(slot)?;
        let zone = s.page.out.zones.iter().rev().find(|z| z.0.contains(x - s.rect.x, y - s.rect.y));
        zone.map(|z| Menu::Part(z.1)).or_else(|| crate::views::menu::about(&self.st, &s.what))
    }
    /// The glass gives way a little under the finger.
    fn squeeze(&mut self, n: usize, slot: Slot, down: bool) {
        let on = if down { self.motion.feedback() } else { self.motion.bounce() };
        let island = matches!(self.screens[n].surface(slot).map(|s| &s.what), Some(What::Island(i)) if *i != Island::Apps);
        // Letting go always counts, whatever the island has become since.
        if !down || island && !self.motion.reduced {
            let _ = self.screens[n].with(&self.st, self.motion, slot, |_, s| s.glass.press(down, on));
        }
    }

    fn on_tray_icon(&self, n: usize, x: f32, y: f32) -> bool {
        let s = &self.screens[n];
        s.hit(&self.st, x, y).and_then(|(slot, p)| s.spot(slot, p?)).is_some_and(|(s, _)| matches!(s.alt, Act::TrayMenu(_)))
    }
    fn release(&mut self, h: isize, button: Button, x: i32, y: i32) {
        let Some(n) = self.index(h) else { return };
        if matches!(self.grab, Grab::Window) {
            self.moved(h, x, y);
        }
        let at = (x, y);
        let (x, y) = self.screens[n].point(x, y);
        let monitor = self.screens[n].m.id;
        // The menu of a program that was open may have kept the press to itself. For the icon under the pointer it counts.
        if button == Button::Right && matches!(self.grab, Grab::None) && self.on_tray_icon(n, x, y) {
            self.press(h, button, at.0, at.1);
        }
        let grab = std::mem::replace(&mut self.grab, Grab::None);
        win::capture(None);
        match grab {
            Grab::Press { win, slot, place, label, button: b, .. } if win == h && b == button => {
                self.squeeze(n, slot, false);
                self.feel(n, slot, place, None);
                let hit = self.screens[n].hit(&self.st, x, y);
                let Some((spot, from)) = self.screens[n].spot(slot, place).map(|(s, r)| (s.clone(), r)) else { return };
                // The page may have changed in the meantime; then this is a different button.
                if hit != Some((slot, Some(place))) || spot.label != label {
                    return;
                }
                let at = At { monitor, slot, from, x, y };
                match button {
                    Button::Left => self.act(spot.act, at),
                    Button::Right => {
                        // The menu is about this one, so the card next to the results should be too.
                        if let Act::Result(i) = spot.act {
                            self.st.selected = i;
                            self.dirty |= topic::SEARCH;
                        }
                        let act = match (&spot.alt, slot) {
                            (Act::None, _) => self.menu_at(n, slot, x, y).map_or(Act::None, |m| Act::Open(What::Menu(m))),
                            (Act::TrayMenu(i), _) if win::held(VK_SHIFT) => match self.st.tray.get(*i).map(bardeck_platform::tray::owner_pid) {
                                Some(p) if !wins::is_shell(p) => Act::Open(What::Menu(Menu::Tray(p))),
                                _ => spot.alt,
                            },
                            _ => spot.alt,
                        };
                        let at = At { x: self.menu_x(n, slot, &act, &at), ..at };
                        self.act(act, at);
                    }
                    Button::Middle => match spot.act {
                        Act::App(id) => self.act(Act::NewWindow(id), at),
                        Act::Window(w) => self.act(Act::CloseWindow(w), at),
                        _ => {}
                    },
                }
            }
            Grab::Press { slot, place, .. } => {
                self.squeeze(n, slot, false);
                self.feel(n, slot, place, None);
            }
            Grab::Slide(s, ..) => self.slide_end(&s),
            Grab::App(id, _) => self.drop_app(n, &id),
            Grab::Tray(_, slot, _) => self.drop_tray(n, slot),
            Grab::Island(..) => {
                self.shown.held = None;
                self.dirty |= topic::VIEW;
            }
            Grab::Window => self.drop_window(),
            _ => {}
        }
        // What was pressed may have taken the bar off this screen.
        if let Some(n) = self.screens.iter().position(|s| s.m.id == monitor) {
            self.point(n, Some((x, y)));
        }
    }
    /// The button was released where we could not see it.
    pub fn let_go(&mut self) {
        match std::mem::replace(&mut self.grab, Grab::None) {
            Grab::None => {}
            Grab::Press { win, slot, place, .. } => {
                if let Some(n) = self.index(win) {
                    self.squeeze(n, slot, false);
                    self.feel(n, slot, place, None);
                }
            }
            Grab::Slide(s, ..) => self.slide_end(&s),
            Grab::App(id, win) => {
                if let Some(n) = self.index(win) {
                    self.drop_app(n, &id);
                }
            }
            Grab::Tray(_, slot, win) => {
                if let Some(n) = self.index(win) {
                    self.drop_tray(n, slot);
                }
            }
            Grab::Island(..) => {
                self.shown.held = None;
                self.dirty |= topic::VIEW;
            }
            Grab::Window => {
                self.shown.cargo = None;
                self.dirty |= topic::VIEW;
            }
            Grab::Text(..) => {}
        }
    }

    fn slide(&mut self, s: &Slide, r: Rect, thick: bool, x: f32) {
        let v = if thick { (x - r.x - r.h / 2.0) / (r.w - r.h) } else { (x - r.x) / r.w };
        self.slide_to(s, v.clamp(0.0, 1.0));
    }
    pub fn slide_to(&mut self, s: &Slide, v: f32) {
        match s {
            Slide::Volume => {
                if self.st.sound.muted && v > 0.0 {
                    let _ = self.to.audio.send(audio::Cmd::ToggleMute);
                }
                (self.st.sound.volume, self.st.sound.muted) = (v, false);
                let _ = self.to.audio.send(audio::Cmd::Volume(v));
                self.dirty |= topic::SOUND;
            }
            Slide::App(exe) => {
                for x in self.st.sound.sessions.iter_mut().filter(|x| x.exe == *exe) {
                    x.volume = v;
                }
                let _ = self.to.audio.send(audio::Cmd::Session(exe.clone(), v));
                self.dirty |= topic::SOUND;
            }
            Slide::Brightness(m) => {
                for x in self.st.screens.iter_mut().filter(|x| x.monitor == *m) {
                    x.level = v;
                }
                let _ = self.to.light.send(bardeck_platform::power::Cmd::Set(*m, v));
                self.dirty |= topic::SOUND;
            }
            Slide::Seek => {
                if let Some(t) = &mut self.st.track {
                    (t.position, t.at) = (t.duration * v as f64, Instant::now());
                    self.dirty |= topic::MEDIA;
                }
            }
            Slide::Tint => self.set(|c| c.look.tint = 0.3 + 0.65 * v),
            Slide::Colour(which) => {
                let c = &mut self.st.colour;
                match which {
                    0 => c.h = 360.0 * v,
                    1 => c.s = v,
                    _ => c.l = v,
                }
                c.exact = None;
                self.dirty |= topic::VIEW;
            }
        }
    }
    fn slide_end(&self, s: &Slide) {
        // A song is moved once, when the finger lifts.
        if let (Slide::Seek, Some(t)) = (s, &self.st.track) {
            let _ = self.to.media.send(Cmd::Seek(t.position));
        }
    }

    fn drag_app(&mut self, n: usize, x: f32) {
        let Grab::App(id, _) = &self.grab else { return };
        let id = id.clone();
        let scale = self.screens[n].scale;
        let _ = self.screens[n].with(&self.st, self.motion, Slot::Bar(Island::Apps), |_, s| {
            s.page.held = Some(id.clone());
            s.page.carry(&id, x - s.rect.x, None, scale)
        });
        // The others make room.
        let Some(s) = self.screens[n].surface(Slot::Bar(Island::Apps)) else { return };
        let centres: Vec<(String, f32)> = s.page.out.spots.iter().filter_map(|p| Some((p.drag.clone()?, p.r.cx() + s.rect.x))).collect();
        let Some(from) = centres.iter().position(|c| c.0 == id) else { return };
        let to = drop_index(&centres.iter().map(|c| c.1).collect::<Vec<_>>(), from, x);
        if to != from {
            let place = |st: &State, k: &str| st.order.iter().position(|o| o == k);
            if let (Some(a), Some(b)) = (place(&self.st, &id), place(&self.st, &centres[to].0)) {
                move_item(&mut self.st.order, a, b);
                self.windows();
            }
        }
    }
    fn drop_app(&mut self, n: usize, _id: &str) {
        let _ = self.screens[n].with(&self.st, self.motion, Slot::Bar(Island::Apps), |_, s| s.page.held = None);
        self.dirty |= topic::APPS;
        let pins: Vec<String> = self.st.order.iter().filter(|o| self.st.pins().contains(o)).cloned().collect();
        if pins != self.st.pins() {
            self.set(|c| c.bar.pins = Some(pins));
        }
    }
    fn drag_tray(&mut self, n: usize, x: f32, y: f32) {
        let Grab::Tray(key, slot, _) = &self.grab else { return };
        let (key, slot) = (key.clone(), *slot);
        let scale = self.screens[n].scale;
        let _ = self.screens[n].with(&self.st, self.motion, slot, |_, s| {
            // It does not leave the panel.
            let (x, y) = ((x - s.rect.x).clamp(12.0, s.rect.w - 12.0), (y - s.rect.y).clamp(12.0, s.rect.h - 12.0));
            s.page.carry(&key, x, Some(y), scale)
        });
        let Some(s) = self.screens[n].surface(slot) else { return };
        // The others make room: it goes to the place it is nearest to.
        let far = |r: Rect| (r.cx() + s.rect.x - x).hypot(r.cy() + s.rect.y - y);
        let places = s.page.out.spots.iter().filter(|p| matches!(p.act, Act::Tray(_))).map(|p| far(p.r));
        let Some((to, _)) = places.enumerate().min_by(|a, b| a.1.total_cmp(&b.1)) else { return };
        // The places are where they were painted; which icon is on which is known better here.
        let shown: Vec<usize> = self.st.background().collect();
        let (Some(from), Some(&b)) = (shown.iter().position(|i| self.st.tray[*i].key() == key), shown.get(to)) else { return };
        if from != to {
            move_item(&mut self.st.tray, shown[from], b);
            self.keep_tray_order();
        }
    }
    fn drop_tray(&mut self, n: usize, slot: Slot) {
        let _ = self.screens[n].with(&self.st, self.motion, slot, |_, s| s.page.held = None);
        self.dirty |= topic::TRAY;
    }
    fn drag_island(&mut self, n: usize, i: Island, x: f32) {
        self.shown.held = Some((i, x));
        self.dirty |= topic::VIEW;
        // The first island to the right of the pointer comes after it.
        let next = self.screens[n].bar.iter().filter(|b| b.0 != i && b.1.rect.cx() > x).min_by(|a, b| a.1.rect.x.total_cmp(&b.1.rect.x)).map(|b| b.0);
        let mut order = self.st.cfg.bar.order.clone();
        order.retain(|o| *o != i);
        let at = next.and_then(|k| order.iter().position(|o| *o == k)).unwrap_or(order.len());
        order.insert(at, i);
        if order != self.st.cfg.bar.order {
            self.set(|c| c.bar.order = order);
        }
    }

    fn wheel(&mut self, h: isize, delta: i32, x: i32, y: i32) {
        let Some(n) = self.index(h) else { return };
        let (x, y) = self.screens[n].point(x, y);
        // The loudspeaker may move while the volume takes the place of a notification: it goes on until the pointer moves.
        let now = Instant::now();
        let goes_on = self.louder.is_some_and(|l| same_turn(l, (h, x, y), now));
        let hit = self.screens[n].hit(&self.st, x, y);
        if goes_on || hit.is_some_and(|(slot, _)| self.on_volume(n, slot, x, y)) {
            let (_, from_x, from_y, _) = self.louder.filter(|_| goes_on).unwrap_or((h, x, y, now));
            self.louder = Some((h, from_x, from_y, now));
            // Fine wheels send many small steps.
            self.turned += delta;
            let steps = self.turned / 60;
            if steps != 0 {
                self.turned -= steps * 60;
                self.volume(steps);
            }
            return;
        }
        (self.louder, self.turned) = (None, 0);
        let Some((slot, _)) = hit else { return };
        // Nothing else on the bar listens to the wheel.
        if self.screens[n].surface(slot).is_some_and(|s| matches!(s.what, What::Island(_))) {
            return;
        }
        let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| {
            let what = s.what.clone();
            s.page.scroll(cx, &what, -delta as f32 / 120.0 * NOTCH)
        });
        self.hover = None;
        self.point(n, Some((x, y)));
        self.point_clip();
    }
    /// Whether this is the loudspeaker on the bar.
    fn on_volume(&self, n: usize, slot: Slot, x: f32, y: f32) -> bool {
        self.screens[n].surface(slot).is_some_and(|s| matches!(s.what, What::Island(_)) && s.page.out.zones.iter().any(|z| z.1 == Part::Sound && z.0.contains(x - s.rect.x, y - s.rect.y)))
    }
    /// Louder or quieter, and show how much.
    pub fn volume(&mut self, steps: i32) {
        let _ = self.to.audio.send(audio::Cmd::Step(steps));
        self.st.sound.volume = (self.st.sound.volume + steps as f32 / 100.0).clamp(0.0, 1.0);
        if steps > 0 {
            self.st.sound.muted = false;
        }
        self.volume_shown();
    }
    /// A finger on an edge of the touchpad.
    pub fn edge(&mut self, s: pad::Slide) {
        let cfg = &self.st.cfg.pad;
        let what = |s| if s == pad::Side::Left { cfg.left } else { cfg.right };
        let light = |a: &App| {
            let here = a.here();
            a.st.screens.iter().find(|s| s.monitor == here).or(a.st.screens.first()).map(|s| (s.monitor, s.level))
        };
        match s {
            // By the time it slides the answer is there.
            pad::Slide::Land(side) if what(side) == Edging::Brightness => {
                let _ = self.to.light.send(bardeck_platform::power::Cmd::Refresh);
            }
            pad::Slide::Land(_) => {}
            pad::Slide::Start(side) => {
                let (slide, step, level) = match what(side) {
                    Edging::Volume => (Slide::Volume, 2, self.st.sound.volume),
                    Edging::Brightness => match light(self) {
                        Some((m, level)) => (Slide::Brightness(m), 10, level),
                        None => return,
                    },
                    Edging::Nothing => return,
                };
                self.edge = Some(EdgeSlide { slide, steps: pad::Steps::new(step, (level * 100.0).round() as i32), moved: false });
                self.edge_shown();
                self.dirty |= topic::SOUND | topic::PILL;
            }
            pad::Slide::Move(up) => {
                let speed = cfg.speed as f32;
                let Some(e) = &mut self.edge else { return };
                if e.steps.add(up * speed) {
                    e.moved = true;
                    let (slide, v) = (e.slide.clone(), e.steps.level as f32 / 100.0);
                    self.slide_to(&slide, v);
                }
                // Reports come a hundred times a second; most of them only keep the pill out.
                self.edge_shown();
            }
            pad::Slide::End => self.edge = None,
            pad::Slide::Tap => self.music(Cmd::Toggle),
            pad::Slide::Swipe(way) => {
                let Some(t) = self.st.visible_track() else { return };
                // The player may not have told yet that a song has just begun.
                let begins = t.now() < AGAIN.as_secs_f64() || self.restarted.is_some_and(|r| r.elapsed() < AGAIN);
                let c = match way {
                    pad::Way::Left => Cmd::Next,
                    pad::Way::Right if begins || !t.can_seek => Cmd::Prev,
                    pad::Way::Right => Cmd::Seek(0.0),
                };
                self.restarted = Some(Instant::now());
                self.music(c);
            }
        }
    }
    /// Tell the player, and do not wait for its answer to show it.
    pub fn music(&mut self, c: Cmd) {
        if let Some(t) = &mut self.st.track {
            let playing = t.playing != (c == Cmd::Toggle);
            let position = if let Cmd::Seek(to) = c { to } else { t.now() };
            (t.position, t.at, t.playing) = (position, Instant::now(), playing);
            self.dirty |= topic::MEDIA;
        }
        let _ = self.to.media.send(c);
    }
    fn edge_shown(&mut self) {
        let until = Instant::now() + SHOWN;
        self.st.spoken = None;
        (self.st.volume_until, self.st.bright) = match self.edge.as_ref().map(|e| &e.slide) {
            Some(Slide::Brightness(m)) => (None, Some((*m, until))),
            _ => (Some(until), None),
        };
    }
    /// The keys of the laptop changed the brightness. A finger that slides goes on from there.
    pub fn turned(&mut self, m: isize, level: f32) {
        if let Some(e) = self.edge.as_mut().filter(|e| matches!(e.slide, Slide::Brightness(x) if x == m)) {
            e.steps = pad::Steps::new(10, (level * 100.0).round() as i32);
        }
        self.dirty |= topic::SOUND;
        if !self.st.cfg.general.media_keys {
            return;
        }
        self.st.spoken = None;
        (self.st.volume_until, self.st.bright) = (None, Some((m, Instant::now() + SHOWN)));
        self.dirty |= topic::PILL;
    }
    fn volume_shown(&mut self) {
        self.st.spoken = None;
        (self.st.volume_until, self.st.bright) = (Some(Instant::now() + SHOWN), None);
        self.dirty |= topic::SOUND | topic::PILL;
    }

    // Text.

    /// The field that has the caret when nothing else does.
    fn home_field(&self) -> Option<Field> {
        match &self.typed_panel()?.what {
            What::Start => Some(Field::Search),
            What::Clips => Some(Field::Clips),
            What::Clock => Some(Field::Agenda),
            What::Emoji if self.st.emoji.group == GIFS && bardeck_core::gif::key(&self.st.cfg.general.gif_key).is_none() => Some(Field::GifKey),
            What::Emoji => Some(Field::Emoji),
            What::Run => Some(Field::Run),
            What::Groups => Some(Field::Group),
            What::Widget(Island::Desktops) if self.st.renaming.is_some() => Some(Field::Desktop),
            What::Settings(_) => Some(Field::Settings),
            What::Widget(Island::Phone) if self.st.replying.is_some() => Some(Field::Reply),
            What::Widget(Island::Phone) => Some(Field::Phone),
            _ => None,
        }
    }
    pub fn set_field(&mut self, f: Option<Field>) {
        if self.st.field == f {
            return;
        }
        self.commit_field();
        self.st.field = f;
        if let Some(f) = f {
            self.st.drafts.entry(f).or_default();
        }
        self.dirty |= topic::EDIT;
    }
    fn place_caret(&mut self, n: usize, slot: Slot, f: Field, x: f32, select: bool) {
        let Some((left, size)) = self.screens[n].surface(slot).and_then(|s| s.page.edit(f).map(|(r, q)| (r.x + s.rect.x, q))) else { return };
        let sh = self.gfx.shared.clone();
        let Some(t) = self.st.drafts.get_mut(&f) else { return };
        let shown = if f == Field::WifiPassword { "•".repeat(t.len()) } else { t.text.clone() };
        t.place(sh.char_at(&shown, size, 400, x - left), select);
        self.dirty |= topic::EDIT;
    }
    /// Typing into a field; `true` when it changed the text.
    fn edit_key(&mut self, f: Field, k: VIRTUAL_KEY, ctrl: bool, shift: bool) -> bool {
        let host = self.link_host();
        let t = self.st.drafts.entry(f).or_default();
        let before = t.text.clone();
        match k {
            VK_LEFT => t.go(if ctrl { Move::WordLeft } else { Move::Left }, shift),
            VK_RIGHT => t.go(if ctrl { Move::WordRight } else { Move::Right }, shift),
            VK_HOME => t.go(Move::Start, shift),
            VK_END => t.go(Move::End, shift),
            VK_BACK => t.delete(if ctrl { Move::WordLeft } else { Move::Left }),
            VK_DELETE => t.delete(if ctrl { Move::WordRight } else { Move::Right }),
            VK_A if ctrl => t.select_all(),
            VK_C | VK_X | VK_INSERT if ctrl => {
                let s = t.selected();
                // A password is never copied out.
                if !s.is_empty() && f != Field::WifiPassword {
                    clipboard::write(host, &clipboard::Clip::Text(s));
                    if k == VK_X {
                        t.insert("");
                    }
                }
            }
            VK_V if ctrl => match clipboard::read(host) {
                Some(clipboard::Clip::Text(s)) => t.insert(&s),
                Some(c) if f == Field::Agenda => self.paste_picture(c),
                _ => {}
            },
            _ => return false,
        }
        self.dirty |= topic::EDIT;
        self.st.drafts[&f].text != before
    }
    pub fn typed(&mut self, c: char) {
        if self.key_used || c.is_control() || win::held(VK_CONTROL) && !win::held(VK_MENU) {
            return;
        }
        // The switcher reads the keys themselves.
        let sub = self.shown.sub.is_some();
        if let Some(Panel { what: What::Menu(m), monitor, from, .. }) = self.shown.sub.as_ref().or(self.shown.menu.as_ref()) {
            if let Some(a) = crate::views::menu::by_letter(&self.st, m, c) {
                let at = At { monitor: *monitor, slot: if sub { Slot::Sub } else { Slot::Menu }, from: *from, x: from.x, y: from.y };
                self.act(a, at);
                self.focus_sub = self.shown.sub.is_some();
            }
            return;
        }
        if self.overview {
            return;
        }
        if self.st.field.is_none() {
            self.set_field(self.home_field());
        }
        let Some(f) = self.st.field else { return };
        self.show_focus(None);
        self.st.drafts.entry(f).or_default().insert(c.encode_utf8(&mut [0; 4]));
        self.dirty |= topic::EDIT;
        self.edited(f);
    }
    /// The text of a field is different now.
    pub fn edited(&mut self, f: Field) {
        match f {
            Field::Search => {
                let before = std::mem::take(&mut self.st.results);
                (self.st.results, self.st.selected) = (crate::search::typed(&self.st, self.st.draft(f), &before), 0);
                self.later(Tick::Files, if self.st.cfg.search.own { 20 } else { 120 });
                self.dirty |= topic::SEARCH;
            }
            Field::Town => self.later(Tick::Towns, 350),
            Field::Filter => self.filter_switcher(),
            Field::Clips => self.first_clip(),
            Field::Emoji => self.list_emoji(),
            _ => {}
        }
    }

    // The keyboard.

    fn key_down(&mut self, k: u16) {
        let k = VIRTUAL_KEY(k);
        self.key_used = false;
        let (ctrl, shift) = (win::held(VK_CONTROL), win::held(VK_SHIFT));
        if self.typed_panel().is_none() && self.shown.menu.is_none() {
            return;
        }
        let menu = self.shown.menu.is_some();
        if self.on_bar && !menu && self.typed_panel().is_none() {
            match k {
                VK_ESCAPE => return self.leave_bar(true),
                VK_LEFT | VK_UP => return self.step(-1),
                VK_RIGHT | VK_DOWN => return self.step(1),
                _ => {}
            }
        }
        if self.overview && !menu {
            return self.switch_key(k);
        }
        let searching = self.panel() == Some(&What::Start) && !self.st.draft(Field::Search).trim().is_empty();
        match k {
            VK_ESCAPE | VK_LEFT if self.shown.sub.is_some() => {
                self.close_sub();
                if let Some((n, p)) = self.sub_line() {
                    self.focus_on(n, Slot::Menu, p);
                }
                return;
            }
            VK_RIGHT if menu && self.shown.sub.is_none() && self.focus.is_some_and(|f| self.sub_line().is_some_and(|l| l.1 == f.2)) => return self.open_sub(true),
            VK_ESCAPE if menu => return self.leave_menu(),
            VK_ESCAPE => {
                match self.st.field {
                    Some(f) if !self.st.draft(f).is_empty() && matches!(f, Field::Search | Field::Filter | Field::Clips | Field::Emoji | Field::Phone | Field::Settings) => {
                        self.st.drafts.insert(f, TextBox::default());
                        self.dirty |= topic::EDIT;
                        self.edited(f);
                    }
                    Some(Field::Desktop) => self.rename_desktop(None),
                    Some(Field::Reply) => {
                        self.st.replying = None;
                        self.set_field(None);
                        self.dirty |= topic::NOTES;
                    }
                    Some(Field::WifiPassword) => {
                        self.set_field(None);
                        self.forget_password();
                        self.dirty |= topic::VIEW;
                    }
                    _ => match self.typed_panel() {
                        Some(Panel { what: What::Settings(_), monitor, .. }) => self.close_settings(*monitor),
                        _ => self.close(true),
                    },
                }
                return;
            }
            _ if self.snap_key(k) || self.clips_key(k, ctrl) || self.emoji_key(k, ctrl) || self.run_key(k, ctrl, shift) => return,
            VK_TAB => return self.step(if shift { -1 } else { 1 }),
            VK_UP | VK_DOWN if menu => return self.step(if k == VK_UP { -1 } else { 1 }),
            VK_UP | VK_DOWN if searching && self.focus.is_none() => {
                let n = self.st.results.len().min(crate::views::start::ROWS);
                if n > 0 {
                    self.st.selected = (self.st.selected + if k == VK_UP { n - 1 } else { 1 }) % n;
                    self.dirty |= topic::SEARCH;
                }
                return;
            }
            VK_RETURN if self.focus.is_none() => {
                if searching {
                    let hit = self.st.results.get(self.st.selected).cloned();
                    if let Some(h) = hit {
                        let admin = h.more.iter().find(|m| ctrl && matches!(m.2, Act::Admin(_))).map(|m| m.2.clone());
                        self.act(admin.unwrap_or(h.act), self.keyboard());
                    }
                } else if let Some(f) = self.st.field {
                    self.submit(f);
                } else if let Some(What::Welcome(n)) = self.panel() {
                    let next = if *n < 2 { Act::Open(What::Welcome(n + 1)) } else { Act::Close };
                    self.act(next, self.keyboard());
                }
                return;
            }
            VK_RETURN | VK_SPACE if self.focus.is_some() => {
                self.key_used = true;
                return self.press_focus(false);
            }
            VK_APPS | VK_F10 if (k == VK_APPS || shift) && !menu => return self.press_focus(true),
            _ => {}
        }
        if k == VK_V && ctrl && self.st.field.is_none() && self.panel() == Some(&What::Clock) {
            // Pasting begins a line as typing does.
            self.focus = None;
            self.set_field(Some(Field::Agenda));
        }
        if let (Some(f), None) = (self.st.field, self.focus) {
            if self.edit_key(f, k, ctrl, shift) {
                self.edited(f);
            }
            if !matches!(k, VK_UP | VK_DOWN) {
                return;
            }
        }
        match k {
            VK_LEFT | VK_RIGHT if self.nudge(if k == VK_LEFT { -0.05 } else { 0.05 }) => {}
            VK_LEFT => self.go(-1.0, 0.0),
            VK_RIGHT => self.go(1.0, 0.0),
            VK_UP => self.go(0.0, -1.0),
            VK_DOWN => self.go(0.0, 1.0),
            _ => {}
        }
    }
    /// An action started from the keyboard happens on the open panel.
    pub fn keyboard(&self) -> At {
        let monitor = self.typed_panel().map_or(self.st.monitor, |p| p.monitor);
        let r = self.screens.iter().find(|s| s.m.id == monitor).and_then(|s| s.island(Island::Pill)).unwrap_or_default();
        At { monitor, slot: Slot::Pop, from: r, x: r.cx(), y: r.y }
    }
    /// The surface that has the keyboard.
    pub fn front(&self) -> Option<(usize, Slot)> {
        let Some(p) = self.shown.sub.as_ref().or(self.shown.menu.as_ref()).or(self.typed_panel()) else { return self.bar_front() };
        let n = self.screens.iter().position(|s| s.m.id == p.monitor)?;
        // One that is closing may still be there.
        let sub = self.shown.sub.is_some();
        let slot = [Slot::Sub, Slot::Menu, Slot::Sheet, Slot::Pop].into_iter().filter(|s| *s != Slot::Sub || sub).find(|s| self.screens[n].surface(*s).is_some());
        Some((n, slot.or_else(|| crate::overlay::grows_from(&self.st, &p.what).map(Slot::Bar))?))
    }
    /// Move the focus along the reading order.
    pub fn step(&mut self, by: isize) {
        let Some((n, slot)) = self.front() else { return };
        let Some(s) = self.screens[n].surface(slot) else { return };
        let all = s.page.order();
        if all.is_empty() {
            return;
        }
        let now = self.focus.filter(|f| f.1 == slot).and_then(|f| all.iter().position(|p| *p == f.2));
        let next = match now {
            Some(i) => (i as isize + by).rem_euclid(all.len() as isize) as usize,
            None if by < 0 => all.len() - 1,
            // From a field to what comes after it.
            None => {
                let field = self.st.field.and_then(|f| all.iter().position(|p| matches!(s.page.spot(*p).map(|s| &s.act), Some(Act::Field(g)) if *g == f)));
                field.map_or(0, |i| (i + 1) % all.len())
            }
        };
        self.focus_on(n, slot, all[next]);
    }
    /// Move the focus to the nearest place in a direction.
    fn go(&mut self, dx: f32, dy: f32) {
        let Some((n, slot)) = self.front() else { return };
        let Some(s) = self.screens[n].surface(slot) else { return };
        let all: Vec<(Place, Rect)> = s.page.order().into_iter().filter_map(|p| Some((p, s.page.place(p)?))).collect();
        let here = match self.focus.filter(|f| f.1 == slot).and_then(|f| s.page.place(f.2)) {
            Some(r) => r,
            None => match self.st.field.and_then(|f| s.page.edit(f)) {
                Some((r, _)) => r,
                None => return self.step(1),
            },
        };
        let best = all
            .into_iter()
            .filter_map(|(p, r)| {
                let (ox, oy) = (r.cx() - here.cx(), r.cy() - here.cy());
                let (along, across) = if dx != 0.0 { (ox * dx, (oy.abs() - (r.h + here.h) / 2.0).max(0.0)) } else { (oy * dy, (ox.abs() - (r.w + here.w) / 2.0).max(0.0)) };
                let edge = if dx != 0.0 { along - (r.w + here.w) / 2.0 } else { along - (r.h + here.h) / 2.0 };
                (edge > -4.0 && along > 1.0).then(|| (p, edge.max(0.0) + across * 3.0 + if dx != 0.0 { oy.abs() } else { ox.abs() } * 0.2))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((p, _)) = best {
            self.focus_on(n, slot, p);
        }
    }
    fn focus_on(&mut self, n: usize, slot: Slot, p: Place) {
        let act = self.screens[n].spot(slot, p).map(|s| s.0.act.clone());
        if let Some(Act::Field(f)) = act {
            // A field shows its own caret.
            self.show_focus(None);
            self.set_field(Some(f));
            return;
        }
        if self.st.field.is_some() && self.st.field != self.home_field() {
            self.set_field(None);
        }
        self.show_focus(Some((self.screens[n].input, slot, p)));
    }
    pub fn show_focus(&mut self, f: Option<(isize, Slot, Place)>) {
        if f.is_none() && self.focus.is_none() {
            return;
        }
        if let Some((w, slot, _)) = self.focus.filter(|o| f.is_none_or(|n| (n.0, n.1) != (o.0, o.1))) {
            if let Some(n) = self.index(w) {
                let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| s.page.focus(cx, &s.what.clone(), None));
            }
        }
        self.focus = f;
        if let Some((w, slot, p)) = f {
            if let Some(n) = self.index(w) {
                let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| s.page.focus(cx, &s.what.clone(), Some(p)));
                self.focus_name = self.screens[n].spot(slot, p).map(|s| s.0.label.clone()).unwrap_or_default();
            }
        }
        crate::uia::focused(self);
    }
    fn press_focus(&mut self, menu: bool) {
        let Some((w, slot, p)) = self.focus else { return };
        let Some(n) = self.index(w) else { return };
        let Some((s, r)) = self.screens[n].spot(slot, p).map(|(s, r)| (s.clone(), r)) else { return };
        // Shift+F10 opens the normal menu, never the Shift+right click action (End task).
        let act = match (menu, s.alt) {
            (false, _) => s.act,
            (true, Act::None) => self.menu_at(n, slot, r.cx(), r.cy()).map_or(Act::None, |m| Act::Open(What::Menu(m))),
            (true, alt) => alt,
        };
        let (x, y) = if matches!(act, Act::Tray(_) | Act::TrayMenu(_)) { r.center_point() } else { (r.x, r.bottom()) };
        let mut at = At { monitor: self.screens[n].m.id, slot, from: r, x, y };
        if menu {
            at.x = self.menu_x(n, slot, &act, &at);
        }
        self.act(act, at);
    }
    /// Where the menu of a right click goes: over the middle of its panel, wherever in it the pointer was.
    /// On the bar every app has a place of its own, Start too, and so has each part beside the clock.
    /// What was copied, what is in Start and the desktops have theirs at the pointer.
    fn menu_x(&self, n: usize, slot: Slot, act: &Act, at: &At) -> f32 {
        let (Act::Open(what @ What::Menu(_)), Some(s)) = (act, self.screens[n].surface(slot)) else { return at.x };
        if matches!(s.what, What::Island(Island::Apps | Island::Status)) && at.from.w > 0.0 {
            return at.from.cx();
        }
        if beside_pointer(&s.what, what) {
            return at.x;
        }
        let ctx = self.screens[n].ctx;
        if crate::layout::by_the_bar(&self.st, ctx, at.y) {
            s.rect.cx()
        } else {
            s.rect.cx() - crate::views::size(&self.st, &self.gfx.shared, ctx, what).0 / 2.0
        }
    }
    /// Arrow keys on a slider change it.
    fn nudge(&mut self, by: f32) -> bool {
        let Some((w, slot, p)) = self.focus else { return false };
        let Some(n) = self.index(w) else { return false };
        let Some((Act::Slide(s), v)) = self.screens[n].spot(slot, p).map(|(s, _)| (s.act.clone(), s.value)) else { return false };
        self.slide_to(&s, (v + by).clamp(0.0, 1.0));
        self.slide_end(&s);
        true
    }
    /// After repainting: places have new numbers or are gone, and pages may be new.
    pub fn check_focus(&mut self) {
        // A list changed under its chrome: a place kept by number would be another control.
        let swapped: Vec<(isize, Slot)> = self.screens.iter_mut().flat_map(|s| s.swapped().into_iter().map(move |slot| (s.input, slot))).collect();
        if let Some((w, slot, p)) = self.focus.filter(|f| swapped.contains(&(f.0, f.1))) {
            // The tab that was pressed is still there, and the keyboard goes on from it.
            let name = self.index(w).and_then(|n| self.screens[n].spot(slot, p)).map(|s| s.0.label.as_str());
            if name != Some(self.focus_name.as_str()) {
                self.show_focus(None);
            }
        }
        if self.hover.is_some_and(|h| swapped.contains(&(h.0, h.1))) {
            self.hover = None;
        }
        if std::mem::take(&mut self.focus_sub) && self.shown.sub.is_some() {
            self.step(1);
        } else if std::mem::take(&mut self.focus_tray) && self.panel() == Some(&What::Quick(Quick::Main)) && self.shown.menu.is_none() {
            if let Some((n, slot)) = self.front() {
                let p = self.screens[n].surface(slot).and_then(|s| first_tray(s.page.order().into_iter().filter_map(|p| Some((p, &s.page.spot(p)?.act)))));
                if let Some(p) = p {
                    self.focus_on(n, slot, p);
                }
            }
        } else if let Some((w, slot, p)) = self.focus {
            let there = self.index(w).is_some_and(|n| self.screens[n].spot(slot, p).is_some());
            self.show_focus(there.then_some((w, slot, p)));
        }
        if let (Some((w, x, y)), Grab::None) = (self.pointer, &self.grab) {
            if let Some(n) = self.index(w) {
                let over = self.hover;
                let hit = self.screens[n].hit(&self.st, x, y).map(|(s, p)| (w, s, p));
                if hit == over {
                    if let Some((_, slot, place)) = over {
                        let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| s.page.hover(cx, place));
                    }
                } else {
                    self.point(n, Some((x, y)));
                }
            }
        }
        if self.st.field.is_some() {
            if let Some((n, slot)) = self.front() {
                let s = &self.screens[n];
                if let Some(r) = s.surface(slot).and_then(|f| Some(f.page.caret()?.offset(f.rect.x, f.rect.y))) {
                    let r = crate::surface::px(r, s.scale);
                    win::caret(s.input, r.x as i32, r.y as i32, r.h as i32);
                }
            }
        }
    }

    // Keys pressed anywhere, from the hook.

    pub fn key(&mut self, k: keys::Key) {
        use keys::Key;
        let toggle = |a: &mut App, w: What| {
            if a.panel() == Some(&w) && !a.soft {
                a.close(true);
            } else {
                a.open(w, Some(a.here()), None);
            }
        };
        match k {
            Key::Win => {
                if self.shown.panel.is_some() && !self.soft && self.panel() != Some(&What::Start) {
                    self.close(true);
                } else {
                    toggle(self, What::Start);
                }
            }
            Key::Over(h) => self.over(h),
            Key::Search => toggle(self, What::Start),
            Key::Tools => self.tools(),
            Key::Clips => toggle(self, What::Clips),
            Key::Cast => toggle(self, What::Quick(Quick::Cast)),
            Key::Project => toggle(self, What::Quick(Quick::Project)),
            Key::Run => toggle(self, What::Run),
            Key::Home => toggle(self, What::Home),
            Key::Calendar => toggle(self, What::Clock),
            Key::Emoji if self.panel() == Some(&What::Emoji) => self.close(true),
            Key::Emoji => self.emoji_here(),
            Key::Files => self.files(),
            Key::Snip => self.snip(false),
            Key::Snap => toggle(self, What::Snap),
            Key::Game => toggle(self, What::Game),
            Key::Voice if self.panel() == Some(&What::Voice) => self.close(false),
            Key::Voice => {
                // Whoever had the keyboard before is to be written to.
                self.close(true);
                self.open(What::Voice, Some(self.here()), None);
            }
            Key::Language(back) => self.next_language(back),
            Key::Sound => toggle(self, What::Quick(Quick::Sound)),
            Key::Notifications => toggle(self, What::Quick(Quick::Notes)),
            Key::Text => self.read_screen(),
            Key::Record => self.record(false),
            Key::Colour => self.act(Act::ColorPicker, self.keyboard()),
            Key::Quick => toggle(self, What::Quick(Quick::Main)),
            Key::Tray => {
                self.open(What::Quick(Quick::Main), Some(self.here()), None);
                // The icons only have places once Quick settings has been painted.
                self.focus_tray = true;
            }
            Key::App(n, new) => {
                if let Some(id) = self.st.tasks.get(n).map(|t| t.id.clone()) {
                    self.act(if new { Act::NewWindow(id) } else { Act::App(id) }, self.keyboard());
                }
            }
            Key::Last(n) => self.last_window(n),
            Key::Bar => self.along_the_bar(),
            Key::VolumeUp => self.volume(2),
            Key::VolumeDown => self.volume(-2),
            Key::Mute => {
                let _ = self.to.audio.send(audio::Cmd::ToggleMute);
                self.st.sound.muted ^= true;
                self.volume_shown();
            }
            Key::Switch(back) => {
                if self.st.switch.is_empty() {
                    self.list_windows();
                    // A quick press switches at once, without showing anything.
                    self.after(Tick::Switcher, 90);
                }
                self.choose(if back { -1 } else { 1 });
            }
            Key::Overview => {
                if self.panel() == Some(&What::Switcher) {
                    self.close(true);
                } else {
                    self.list_windows();
                    (self.overview, self.st.strip) = (true, true);
                    self.open(What::Switcher, Some(self.here()), None);
                }
            }
            Key::Native(k, shift) => self.native(VIRTUAL_KEY(k), shift),
            Key::SwitchKey(k) => self.switch_key(VIRTUAL_KEY(k)),
            // Alt was let go to choose from the menu of a window: everything stays until that is done, as after Win+Tab.
            Key::SwitchDone if !self.overview && self.panel() == Some(&What::Switcher) && self.shown.menu.is_some() => {
                keys::SWITCHING.store(false, Relaxed);
                self.overview = true;
            }
            Key::SwitchDone => {
                let to = self.st.switch.get(self.st.selected).copied();
                if to.is_none() && self.overview {
                    return self.close(true);
                }
                self.end_switch(to.is_none());
                if let Some(h) = to {
                    wins::activate(h);
                }
            }
        }
    }
    /// What Windows does with Win and a letter. Only asked for when Windows did not get to see the keys.
    fn native(&mut self, k: VIRTUAL_KEY, shift: bool) {
        let program = match k {
            VK_L => return util::session::lock(),
            VK_UP | VK_DOWN => return wins::resize(wins::foreground(), k == VK_UP),
            VK_S if shift => "ms-screenclip:",
            VK_G => "ms-gamebar:",
            VK_I => "ms-settings:",
            VK_P => "DisplaySwitch.exe",
            VK_E => return self.files(),
            VK_R => {
                self.close(false);
                return util::thread("run", || {
                    taskbar::run_dialog();
                });
            }
            VK_D | VK_M => return self.show_desktop(),
            _ => return,
        };
        self.close(false);
        util::thread("open", move || {
            util::run(program, "", false);
        });
    }
    /// The menu for Win+X, at the Start button.
    fn tools(&mut self) {
        if matches!(self.shown.menu.as_ref().map(|p| &p.what), Some(What::Menu(Menu::Start))) {
            return self.leave_menu();
        }
        let before = self.before();
        self.close(false);
        let monitor = self.here();
        let start = self
            .screen(monitor)
            .and_then(|s| s.surface(Slot::Bar(Island::Apps)))
            .and_then(|s| Some(s.page.out.spots.iter().find(|p| matches!(p.act, Act::Toggle(What::Start)))?.r.offset(s.rect.x, s.rect.y)));
        let at = start.map_or_else(|| self.keyboard(), |r| At { monitor, slot: Slot::Pop, from: r, x: r.cx(), y: r.y });
        self.open_menu(What::Menu(Menu::Start), at.monitor, at.x, at.y);
        if self.before() == 0 {
            self.over(before);
        }
    }
    /// Close the menu from the keyboard. If there was nothing else, whoever had the keyboard gets it back.
    fn leave_menu(&mut self) {
        self.close_menu();
        if self.shown.panel.is_none() {
            self.give_back();
        }
    }
    fn choose(&mut self, by: isize) {
        let n = self.st.switch.len();
        if n > 0 {
            self.st.selected = (self.st.selected as isize + by).rem_euclid(n as isize) as usize;
            self.dirty |= topic::VIEW;
        }
    }
    /// What the switcher is going to show.
    fn list_windows(&mut self) {
        self.windows();
        self.switch_all = self.st.wins.iter().map(|w| w.hwnd).collect();
        self.st.switch = self.switch_all.clone();
        self.st.selected = 0;
        self.st.drafts.remove(&Field::Filter);
    }
    /// A window went to another desktop while all of them are shown.
    pub fn refresh_overview(&mut self) {
        self.windows();
        self.switch_all = self.st.wins.iter().map(|w| w.hwnd).collect();
        self.filter_switcher();
    }
    /// The next switcher starts with a list of its own.
    pub fn end_overview(&mut self) {
        self.st.strip = false;
        if std::mem::take(&mut self.overview) {
            self.st.switch.clear();
            self.switch_all.clear();
        }
    }
    pub fn open_switcher(&mut self) {
        if keys::SWITCHING.load(Relaxed) && !self.switch_all.is_empty() {
            self.open(What::Switcher, Some(self.here()), None);
        }
    }
    fn end_switch(&mut self, back: bool) {
        if self.panel() == Some(&What::Switcher) {
            self.close(back);
        } else {
            self.clear_switch();
        }
    }
    pub fn clear_switch(&mut self) {
        self.cancel(Tick::Switcher);
        keys::SWITCHING.store(false, Relaxed);
        self.st.switch.clear();
        self.switch_all.clear();
    }
    fn switch_key(&mut self, k: VIRTUAL_KEY) {
        let filter = !self.st.draft(Field::Filter).is_empty();
        match k {
            VK_ESCAPE if self.overview => return self.close(true),
            VK_ESCAPE => return self.end_switch(true),
            VK_TAB => return self.choose(if win::held(VK_SHIFT) { -1 } else { 1 }),
            VK_LEFT => return self.choose(-1),
            VK_RIGHT => return self.choose(1),
            VK_UP | VK_DOWN => return self.go_switcher(if k == VK_UP { -1.0 } else { 1.0 }),
            VK_DELETE => {
                if let Some(h) = self.st.switch.get(self.st.selected).copied() {
                    self.close_window(h);
                }
                return;
            }
            VK_RETURN => return self.key(keys::Key::SwitchDone),
            VIRTUAL_KEY(0x31..=0x39) if !filter => {
                let i = (k.0 - VK_1.0) as usize;
                if i < self.st.switch.len() {
                    self.st.selected = i;
                    self.key(keys::Key::SwitchDone);
                }
                return;
            }
            VK_BACK => self.st.drafts.entry(Field::Filter).or_default().delete(Move::Left),
            _ => {
                let c = unsafe { char::from_u32(MapVirtualKeyW(k.0 as u32, MAPVK_VK_TO_CHAR) & 0xffff) };
                let Some(c) = c.filter(|c| c.is_alphanumeric() || *c == ' ') else { return };
                self.st.drafts.entry(Field::Filter).or_default().insert(&c.to_lowercase().to_string());
            }
        }
        self.filter_switcher();
    }
    /// One row up or down.
    fn go_switcher(&mut self, dy: f32) {
        let Some((n, slot)) = self.front() else { return };
        let Some(s) = self.screens[n].surface(slot) else { return };
        let Some(here) = s.page.out.spots.get(self.st.selected).map(|s| s.r) else { return };
        // After the windows come the desktops.
        let best = s.page.out.spots.iter().take(self.st.switch.len()).enumerate().filter(|(_, s)| (s.r.y - here.y) * dy > 1.0).min_by(|a, b| {
            let d = |r: &Rect| (r.y - here.y).abs() * 10.0 + (r.cx() - here.cx()).abs();
            d(&a.1.r).total_cmp(&d(&b.1.r))
        });
        if let Some((i, _)) = best {
            self.st.selected = i;
            self.dirty |= topic::VIEW;
        }
    }
    fn filter_switcher(&mut self) {
        let q = self.st.draft(Field::Filter).trim().to_string();
        let st = &self.st;
        let fits = |h: &isize| {
            let Some(w) = st.wins.iter().find(|w| w.hwnd == *h) else { return false };
            let app = st.owner.get(h).map(|o| st.app_name(o)).unwrap_or_default();
            q.is_empty() || bardeck_core::search::score(&q, &app).max(bardeck_core::search::score(&q, &w.title)).is_some()
        };
        let v: Vec<isize> = self.switch_all.iter().filter(|h| fits(h)).copied().collect();
        self.st.switch = v;
        self.st.selected = 0;
        self.dirty |= topic::VIEW | topic::EDIT;
        if self.waiting(Tick::Switcher) {
            self.later(Tick::Switcher, 0);
        }
    }

    /// Put a panel that opened by itself under the user's control.
    fn keep_open(&mut self, h: isize) {
        self.soft = false;
        self.cancel(Tick::Unhover);
        if !self.run.hands_off {
            win::focus(h);
        }
    }

    // Dragging from other programs.

    pub fn dragged(&mut self, h: isize, at: Option<(i32, i32)>) {
        let Some(n) = self.index(h) else { return };
        match at {
            Some((x, y)) => {
                self.at_the_edge(n);
                let (x, y) = self.screens[n].point(x, y);
                let hit = self.screens[n].hit(&self.st, x, y);
                crate::drop::WANTED.store(hit.is_some(), Relaxed);
                let on_pill = matches!(hit, Some((Slot::Bar(Island::Pill), _)));
                let app = match hit {
                    Some((slot @ Slot::Bar(Island::Apps), Some(p))) => self.screens[n].spot(slot, p).and_then(|(s, _)| s.drag.clone()),
                    _ => None,
                };
                self.over_app(app);
                if on_pill && self.shown.panel.is_none() && self.st.cfg.home.stash {
                    self.st.tab = Tab::Stash;
                    if let (m, Some(r)) = (self.screens[n].m.id, self.screens[n].island(Island::Pill)) {
                        self.open_soft(What::Home, m, r);
                    }
                }
                self.cancel(Tick::Unhover);
            }
            None => {
                self.over_app(None);
                self.after(Tick::Unhover, 350);
            }
        }
    }
    pub fn dropped(&mut self, _h: isize, files: Vec<String>, text: Option<String>) {
        use bardeck_core::stash::StashKind;
        if !files.is_empty() && self.dropped_on_app(&files) {
            return;
        }
        self.over_app(None);
        if !files.is_empty() {
            self.keep(StashKind::Files(files));
        } else if let Some(t) = text.filter(|t| !t.trim().is_empty()) {
            self.keep(StashKind::Text(t));
        }
        self.after(Tick::Unhover, 1200);
    }
    /// Asked for by a screen reader.
    pub fn asked(&mut self, h: isize, id: usize, what: Ask) {
        let Some((slot, place)) = crate::uia::decode(id) else { return };
        let Some(n) = self.index(h) else { return };
        let Some((s, r)) = self.screens[n].spot(slot, place).map(|(s, r)| (s.clone(), r)) else { return };
        match (what, &s.act) {
            (Ask::Focus, _) => self.focus_on(n, slot, place),
            (Ask::Value(v), Act::Slide(x)) => {
                self.slide_to(x, v);
                self.slide_end(x);
            }
            (Ask::Text(t), Act::Field(f)) => {
                self.set_field(Some(*f));
                self.st.drafts.insert(*f, TextBox::new(&t));
                self.dirty |= topic::EDIT;
                self.edited(*f);
            }
            _ => self.act(s.act, At { monitor: self.screens[n].m.id, slot, from: r, x: r.x, y: r.bottom() }),
        }
    }

    /// Beside the pointer, far enough for its shadow not to change the colour being picked.
    pub fn cursor_tip(&mut self, text: String, x: i32, y: i32) {
        let id = util::monitor_at(x, y);
        let Some(s) = self.screens.iter().find(|s| s.m.id == id) else { return };
        let (ux, uy) = s.point(x - s.m.x, y - s.m.y);
        let side = if ux + 180.0 > s.ctx.w { -90.0 } else { 90.0 };
        self.shown.picker = Some(Panel { what: What::Tip(text), monitor: id, from: rect(ux + side - 20.0, uy + 10.0, 40.0, 20.0), over: None });
        self.dirty |= topic::VIEW;
    }
}

/// Whether the menu belongs beside the pointer: what was copied, what is in Start and the desktops over all windows
/// fill a wide panel, and over its middle the menu would stand far from the one thing it is about.
fn beside_pointer(panel: &What, menu: &What) -> bool {
    let What::Menu(menu) = menu else { return false };
    matches!((panel, menu), (What::Clips, Menu::Stash(_)) | (What::Start, Menu::StartApp(_) | Menu::File(_)) | (What::Switcher, Menu::Desktop(_)))
}

fn first_tray<'a>(mut spots: impl Iterator<Item = (Place, &'a Act)>) -> Option<Place> {
    spots.find_map(|(p, a)| matches!(a, Act::Tray(_)).then_some(p))
}

/// Whether the wheel goes on where it began: soon after the last turn, and with the pointer still there.
fn same_turn((window, x, y, last): (isize, f32, f32, Instant), at: (isize, f32, f32), now: Instant) -> bool {
    window == at.0 && (at.1 - x).abs().max((at.2 - y).abs()) <= 12.0 && now.duration_since(last) < Duration::from_secs(3)
}

fn pointer_moved(origin: &mut Option<(i32, i32)>, at: (i32, i32)) -> bool {
    match *origin {
        Some(start) if (at.0 - start.0).abs().max((at.1 - start.1).abs()) <= 4 => false,
        Some(_) => {
            *origin = None;
            true
        }
        None => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn win_b_skips_controls_and_hidden_icons() {
        let controls = [(Place::Chrome(0), &Act::Wifi(true))];
        assert_eq!(first_tray(controls.into_iter()), None);
        let icons = [(Place::Chrome(1), &Act::Tray(3)), (Place::Chrome(2), &Act::Tray(6))];
        assert_eq!(first_tray(controls.into_iter().chain(icons)), Some(Place::Chrome(1)));
    }

    #[test]
    fn menu_of_a_copied_thing_opens_at_the_pointer() {
        let menu = What::Menu(Menu::Stash(1));
        assert!(beside_pointer(&What::Clips, &menu));
        // Everything else keeps its menu over the middle.
        assert!(!beside_pointer(&What::Quick(Quick::Main), &menu));
        assert!(!beside_pointer(&What::Clips, &What::Menu(Menu::Start)));
    }

    #[test]
    fn the_wheel_goes_on_until_the_pointer_moves() {
        let t = Instant::now();
        let begun = (1, 100.0, 20.0, t);
        let soon = t + Duration::from_millis(500);
        assert!(same_turn(begun, (1, 103.0, 18.0), soon));
        assert!(!same_turn(begun, (1, 130.0, 20.0), soon));
        assert!(!same_turn(begun, (2, 100.0, 20.0), soon));
        assert!(!same_turn(begun, (1, 100.0, 20.0), t + Duration::from_secs(4)));
    }

    #[test]
    fn menu_of_an_app_or_file_in_start_opens_at_the_pointer() {
        for menu in [Menu::StartApp("a".into()), Menu::File("b".into())] {
            assert!(beside_pointer(&What::Start, &What::Menu(menu)));
        }
        assert!(!beside_pointer(&What::Start, &What::Menu(Menu::Part(Part::Search))));
    }

    #[test]
    fn menu_of_a_desktop_opens_at_the_pointer() {
        assert!(beside_pointer(&What::Switcher, &What::Menu(Menu::Desktop(1))));
        // The menu of a window there stays over the middle.
        assert!(!beside_pointer(&What::Switcher, &What::Menu(Menu::Window(1))));
    }

    #[test]
    fn switcher_ignores_still_cursor_until_it_moves() {
        let mut origin = Some((500, 300));
        assert!(!pointer_moved(&mut origin, (500, 300)));
        assert!(!pointer_moved(&mut origin, (504, 297)));
        assert_eq!(origin, Some((500, 300)));
        assert!(pointer_moved(&mut origin, (505, 300)));
        assert_eq!(origin, None);
        assert!(pointer_moved(&mut origin, (500, 300)));
    }
}
