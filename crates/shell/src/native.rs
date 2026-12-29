//! Menus of Windows in our look: see `platform/menus.rs`. The real one is open all the while, and says what happens to it.
use crate::app::App;
use crate::overlay::{Panel, Slot};
use crate::state::*;
use crate::views::topic;
use crate::win::Button;
use bardeck_compose::Bitmap;
use bardeck_core::rect;
use bardeck_platform::menus::{self, Event};
use bardeck_platform::{tray, wins};
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// Which of its lines are to be seen.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Fold {
    /// Those that programs added wait behind "More".
    #[default]
    Short,
    /// They came out where "More" was, so that no other line moves.
    Long(Instant),
    /// All in the order the keyboard goes through them.
    Whole,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Row {
    Line(usize),
    Gap,
    More,
}

/// One that is open. The first is the one of the right button, each other belongs to a line of the one before.
#[derive(Default)]
pub struct Native {
    pub window: isize,
    pub lines: Vec<menus::Line>,
    pub pictures: HashMap<usize, std::rc::Rc<Bitmap>>,
    /// The line the real one is on, and whether that is to be seen: the pointer shows its own.
    pub at: Option<usize>,
    pub keys: bool,
    /// The line whose menu is open, and the one whose menu is about to.
    pub open: Option<usize>,
    asked: Option<usize>,
    pub fold: Fold,
}
impl Native {
    pub fn new(window: isize, lines: Vec<menus::Line>) -> Native {
        Native { window, lines, ..Default::default() }
    }
    /// What is to be seen, from the top.
    pub fn rows(&self) -> Vec<Row> {
        let all = |extra: bool| self.lines.iter().enumerate().filter(move |(_, l)| l.label.is_empty() || l.extra == extra).map(|(i, l)| if l.label.is_empty() { Row::Gap } else { Row::Line(i) });
        let mut v: Vec<Row> = all(false).collect();
        if self.lines.iter().any(|l| l.extra) {
            match self.fold {
                Fold::Short => v.extend([Row::Gap, Row::More]),
                Fold::Long(_) => v.extend([Row::Gap].into_iter().chain(all(true))),
                Fold::Whole => v = self.lines.iter().enumerate().map(|(i, l)| if l.label.is_empty() { Row::Gap } else { Row::Line(i) }).collect(),
            }
        }
        // Whatever was between two gaps is elsewhere now.
        v.dedup_by(|a, b| *a == Row::Gap && *b == Row::Gap);
        if v.last() == Some(&Row::Gap) {
            v.pop();
        }
        v
    }
}

impl App {
    pub fn menus(&mut self, e: Event) {
        let place = |st: &State, w: isize| st.native.iter().position(|n| n.window == w);
        match e {
            Event::Open { window, level: 0, lines, at } => {
                let on = |s: &&crate::overlay::Overlay| (s.m.x..s.m.x + s.m.w).contains(&at.0) && (s.m.y..s.m.y + s.m.h).contains(&at.1);
                let Some(s) = self.screens.iter().find(on) else { return menus::dismiss(window) };
                let (x, y) = s.point(at.0 - s.m.x, at.1 - s.m.y);
                let monitor = s.m.id;
                s.raise();
                self.close_menu();
                self.shown.tip = None;
                self.st.native = vec![Native::new(window, lines)];
                self.shown.menu = Some(Panel { what: What::Menu(Menu::Native(window)), monitor, from: rect(x, y, 0.0, 0.0), over: None });
            }
            Event::Open { window, level, lines, .. } => {
                self.st.native.truncate(level);
                let Some(n) = self.st.native.last_mut().filter(|_| self.shown.menu.is_some()) else { return };
                let line = n.asked.take().or(n.at);
                n.open = line;
                let from_line = (n.window, line.unwrap_or(0));
                let monitor = self.shown.menu.as_ref().map_or(0, |m| m.monitor);
                // Third ones take the place of the second.
                let from = self.shown.sub.as_ref().filter(|_| level > 1).map(|s| s.from).or_else(|| {
                    let s = self.screen(monitor)?.surface(Slot::Menu)?;
                    Some(s.page.out.spots.iter().find(|p| matches!(p.act, Act::Native(w, l) if (w, l) == from_line))?.r.offset(s.rect.x, s.rect.y))
                });
                let Some(from) = from else { return };
                self.st.native.push(Native::new(window, lines));
                self.shown.sub = Some(Panel { what: What::Menu(Menu::Native(window)), monitor, from, over: None });
            }
            Event::Pictures(w, all) => {
                let Some(i) = place(&self.st, w) else { return };
                self.st.native[i].pictures = all.into_iter().map(|(n, p)| (n, Bitmap::new(p.w, p.h, p.bgra))).collect();
            }
            Event::At(w, line) => {
                let pointed = matches!(self.hover, Some((_, Slot::Menu | Slot::Sub, Some(_))));
                let Some(i) = place(&self.st, w) else { return };
                let n = &mut self.st.native[i];
                (n.at, n.keys) = (Some(line), !pointed);
                // The keyboard goes through all of them.
                if n.fold == Fold::Short && n.lines.get(line).is_some_and(|l| l.extra) {
                    n.fold = Fold::Whole;
                }
            }
            Event::Closed(w) => {
                let Some(i) = place(&self.st, w) else { return };
                self.st.native.truncate(i);
                match self.st.native.last_mut() {
                    None => self.close_menu(),
                    Some(n) => {
                        n.open = None;
                        let what = What::Menu(Menu::Native(n.window));
                        match &mut self.shown.sub {
                            Some(s) if i > 1 => s.what = what,
                            _ => self.close_sub(),
                        }
                    }
                }
            }
        }
        self.dirty |= topic::VIEW;
    }
    /// A line was clicked. What it does happens in its own program, which then closes the menu.
    pub fn choose_native(&mut self, w: isize, line: usize) {
        let Some(n) = self.st.native.iter_mut().find(|n| n.window == w) else { return };
        let Some(l) = n.lines.get(line).filter(|l| !l.grey) else { return };
        // The second click of a double one on "More" was not for what is there now.
        if matches!(n.fold, Fold::Long(since) if since.elapsed() < Duration::from_millis(400)) {
            return;
        }
        if !l.more {
            wins::let_forward();
            menus::choose(w, line);
        } else if n.open != Some(line) {
            n.asked = Some(line);
            menus::open(w, line);
        }
    }
    pub fn unfold_native(&mut self, w: isize) {
        if let Some(n) = self.st.native.iter_mut().find(|n| n.window == w) {
            n.fold = Fold::Long(Instant::now());
            menus::shut(w);
            self.dirty |= topic::VIEW;
        }
    }
    /// From a third menu to the one before.
    pub fn back_native(&self) {
        if let [.., n, _] = &self.st.native[..] {
            menus::shut(n.window);
        }
    }
    /// The pointer rests on a line of the first menu.
    pub fn rest_on_native(&mut self) {
        let Some((input, slot @ Slot::Menu, Some(p))) = self.hover else { return };
        let act = self.screens.iter().find(|s| s.input == input).and_then(|s| Some(s.spot(slot, p)?.0.act.clone()));
        let (w, line) = match act {
            Some(Act::Native(w, line)) => (w, line),
            Some(Act::NativeMore(w)) if self.st.native.len() > 1 => return menus::shut(w),
            _ => return,
        };
        let Some(n) = self.st.native.first() else { return };
        if n.open == Some(line) || n.asked == Some(line) {
            return;
        }
        if n.lines.get(line).is_some_and(|l| l.more) {
            self.choose_native(w, line);
        } else if self.st.native.len() > 1 {
            menus::shut(w);
        }
    }
    /// The pointer shows where it is itself.
    pub fn point_native(&mut self) {
        for n in self.st.native.iter_mut().filter(|n| n.keys) {
            n.keys = false;
            self.dirty |= topic::VIEW;
        }
    }
    /// Our menu goes, so the real one has to as well.
    pub fn drop_native(&mut self) {
        if let Some(n) = self.st.native.first() {
            menus::dismiss(n.window);
        }
        self.st.native.clear();
    }

    /// A tray icon is about to open its menu, in whatever look. `sure`: with the left button it may as well open its window,
    /// which nothing of ours is to close.
    pub fn expect_popup(&mut self, i: &tray::Icon, sure: bool) {
        let program = tray::owner_pid(i);
        if self.st.cfg.general.own_menus {
            menus::expect(program);
        }
        self.tray_popup = sure.then(|| (program, menus::popups(program)));
    }
    /// A click on us does not take the keyboard from a program, so its menu would stay. Returns whether the click was for that.
    pub fn close_popup(&mut self, button: Button) -> bool {
        if !self.st.native.is_empty() {
            return false;
        }
        let Some((program, before)) = self.tray_popup.take() else { return false };
        let ordinary = |h: isize| before.contains(&h) || self.st.wins.iter().any(|w| w.hwnd == h);
        let open: Vec<isize> = menus::popups(program).into_iter().filter(|h| !ordinary(*h)).collect();
        open.iter().for_each(|h| menus::close_popup(*h));
        !open.is_empty() && button == Button::Left
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn more_brings_the_rest_without_moving_a_line() {
        let l = |label: &str, extra| menus::Line { label: label.into(), extra, ..Default::default() };
        let mut n = Native::new(1, vec![l("View", false), l("", false), l("Paste", false), l("Git", true), l("", false), l("NVIDIA", true), l("", false), l("New", false)]);
        use Row::*;
        let short = [Line(0), Gap, Line(2), Gap, Line(7), Gap];
        assert_eq!(n.rows(), [&short[..], &[More]].concat());
        n.fold = Fold::Long(Instant::now());
        assert_eq!(n.rows(), [&short[..], &[Line(3), Gap, Line(5)]].concat());
        n.fold = Fold::Whole;
        assert_eq!(n.rows(), [Line(0), Gap, Line(2), Line(3), Gap, Line(5), Gap, Line(7)]);
        let plain = Native::new(1, vec![l("Open", false), l("", false), l("Delete", false)]);
        assert_eq!(plain.rows(), [Line(0), Gap, Line(2)]);
    }
}
