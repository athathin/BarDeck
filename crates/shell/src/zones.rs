//! Win+Z: putting windows into parts of the screen. What they are is in `bardeck_core::zones`.
use crate::app::App;
use crate::jobs::Msg;
use crate::state::*;
use crate::views::topic;
use bardeck_core::zones::{layouts, part};
use bardeck_platform::{util, wins};
use windows::Win32::UI::Input::KeyboardAndMouse::*;

impl App {
    /// The window all this is about: the one in front before the panel came.
    pub fn open_snap(&mut self) {
        self.windows();
        let front = wins::foreground();
        let front = if self.screens.iter().any(|s| s.input == front) { self.before() } else { front };
        // A dialog goes with its program, and the desktop goes nowhere.
        let owner = wins::root_owner(front);
        let window = [front, owner].into_iter().find(|h| *h != 0 && self.st.wins.iter().any(|w| w.hwnd == *h)).unwrap_or(0);
        let monitor = self.shown.panel.as_ref().map_or(self.st.monitor, |p| p.monitor);
        let area = wins::room(monitor).unwrap_or_default();
        self.st.snap = Snap { window, layouts: layouts(area.w, area.h), area, ..Default::default() };
        self.st.selected = 0;
    }
    /// Put a window into a part of the screen. It takes its time, and may be refused.
    fn put_there(&mut self, window: isize, zone: usize) {
        let s = &mut self.st.snap;
        let Some(z) = s.at.and_then(|l| s.layouts[l].zones.get(zone)) else { return };
        let to = part(*z, s.area);
        if let Some(t) = s.taken.get_mut(zone) {
            *t = true;
        }
        s.used.push(window);
        if !self.run.hands_off {
            let link = self.link.clone();
            util::thread("snap", move || {
                if !wins::fill(window, to) {
                    link.send(Msg::Unmoved);
                }
            });
        }
    }
    pub fn snap(&mut self, layout: usize, zone: usize) {
        let s = &mut self.st.snap;
        let Some(l) = s.layouts.get(layout) else { return };
        (s.at, s.taken) = (Some(layout), vec![false; l.zones.len()]);
        self.put_there(self.st.snap.window, zone);
        self.next_zone();
    }
    pub fn snap_next(&mut self, window: isize) {
        if let Some(n) = self.st.snap.next {
            self.put_there(window, n);
            self.next_zone();
        }
    }
    pub fn snap_skip(&mut self) {
        if let Some(t) = self.st.snap.next.and_then(|n| self.st.snap.taken.get_mut(n)) {
            *t = true;
            self.next_zone();
        }
    }
    /// Ask what goes into the next free part, if there is one and something to put there.
    fn next_zone(&mut self) {
        let s = &mut self.st.snap;
        s.next = s.taken.iter().position(|t| !t);
        // The last used ones come first, and what was put away last.
        let mut others: Vec<_> = self.st.wins.iter().filter(|w| !s.used.contains(&w.hwnd)).map(|w| (w.minimized, w.hwnd)).collect();
        others.sort_by_key(|o| o.0);
        s.others = others.into_iter().map(|o| o.1).collect();
        if s.next.is_none() || s.others.is_empty() {
            return self.close(true);
        }
        self.show_focus(None);
        self.dirty |= topic::VIEW;
    }
    /// A digit chooses a layout, and the next one a part of it.
    pub fn snap_key(&mut self, k: VIRTUAL_KEY) -> bool {
        if self.panel() != Some(&What::Snap) || self.shown.menu.is_some() || self.st.snap.window == 0 {
            return false;
        }
        let n = match k.0 {
            0x31..=0x39 => k.0 - 0x31,
            0x61..=0x69 => k.0 - 0x61,
            _ => return false,
        } as usize;
        let s = &mut self.st.snap;
        match (s.next, s.at) {
            (Some(_), _) => {
                if let Some(w) = s.others.get(n).copied().filter(|_| n < crate::views::snap::SEEN) {
                    self.snap_next(w);
                }
            }
            (None, None) if n < s.layouts.len() => s.at = Some(n),
            (None, Some(l)) if n < s.layouts[l].zones.len() => self.snap(l, n),
            _ => {}
        }
        self.dirty |= topic::VIEW;
        true
    }
}
