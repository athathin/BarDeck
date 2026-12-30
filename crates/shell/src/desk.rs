//! The windows on the desktop, one for each thing there. They lie below every other window and never take the keyboard.
use crate::acts::At;
use crate::app::App;
use crate::overlay::Slot;
use crate::state::*;
use crate::surface::{Cx, Place, Surface};
use crate::ui::Ctx;
use crate::views::{self, topic};
use crate::win::{self, Button, Ev};
use bardeck_compose::parts::Lens;
use bardeck_compose::{Backdrop, GlassStyle};
use bardeck_core::config::{Gadget, Glass};
use bardeck_core::desk::{inside, snap, Area};
use bardeck_core::rect;
use bardeck_platform::util::{self, Monitor};
use std::time::Instant;
use windows::core::{Interface, Result};
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::UI::Composition::Desktop::DesktopWindowTarget;

/// Around the glass, so that two of them side by side have room between them.
const MARGIN: f32 = 4.0;
/// So far and it is being dragged, not clicked.
const DRAG: i32 = 4;

struct Piece {
    g: Gadget,
    win: isize,
    _target: DesktopWindowTarget,
    s: Surface,
    scale: f32,
    area: Area,
    monitor: isize,
    at: (i32, i32),
    size: (i32, i32),
    /// What changed while nobody could see it.
    owed: u32,
}
impl Drop for Piece {
    fn drop(&mut self) {
        win::destroy(self.win);
    }
}
struct Drag {
    win: isize,
    place: Option<Place>,
    /// The pointer and the window when the button went down.
    from: ((i32, i32), (i32, i32)),
    moved: bool,
}
#[derive(Default)]
pub struct Desk {
    pieces: Vec<Piece>,
    drag: Option<Drag>,
    lens: Option<Lens>,
    monitors: Vec<Monitor>,
}

fn pixels(w: (f32, f32), k: f32) -> (i32, i32) {
    (((w.0 + 2.0 * MARGIN) * k).round() as i32, ((w.1 + 2.0 * MARGIN) * k).round() as i32)
}
fn area(m: &Monitor) -> Area {
    (m.x, m.y, m.x + m.w, m.y + m.h)
}

impl Desk {
    pub fn tick(&mut self, now: Instant) -> Option<Instant> {
        self.pieces.iter_mut().filter_map(|p| p.s.tick(now)).min()
    }
}

impl App {
    /// Put them all where they belong, anew.
    pub fn build_desk(&mut self) {
        self.desk = Desk { monitors: util::monitors(), ..Default::default() };
        let mut below = None;
        for g in self.st.cfg.desk.shown() {
            if let Err(e) = self.add_piece(g, &mut below) {
                eprintln!("nothing on the desktop: {e}");
            }
        }
        self.dirty |= topic::STATS | topic::STORE | topic::CLOCK;
    }
    /// Screens may have come, gone or changed size.
    pub fn check_desk(&mut self) {
        if !self.desk.pieces.is_empty() && self.desk.monitors != util::monitors() {
            self.build_desk();
        }
    }
    fn add_piece(&mut self, g: Gadget, below: &mut Option<i32>) -> Result<()> {
        let kept = self.st.cfg.desk.places.get(g.name()).copied();
        // One that was on a screen that is gone waits on the main one.
        let on = |(x, y): (i32, i32)| self.desk.monitors.iter().find(|m| (m.x - 60..m.x + m.w).contains(&x) && (m.y - 60..m.y + m.h).contains(&y));
        let main = self.desk.monitors.iter().find(|m| m.primary).or(self.desk.monitors.first());
        let Some(m) = kept.and_then(on).or(main).cloned() else { return Ok(()) };
        let scale = m.scale * self.st.cfg.general.size.factor();
        let units = views::gadgets::size(&self.st, g);
        let size = pixels(units, scale);
        let at = kept.unwrap_or_else(|| {
            let y = below.unwrap_or(m.y);
            *below = Some(y + size.1);
            (m.x + m.w - size.0, y)
        });
        let at = inside(at, size, area(&m));
        let win = win::low(at, size, &format!("{} {}", bardeck_core::APP, g.name()))?;
        let made = (|| -> Result<_> {
            let c = &self.gfx.compositor;
            let target = unsafe { c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(util::hwnd(win), false)? };
            let root = c.CreateContainerVisual()?;
            target.SetRoot(&root)?;
            if self.desk.lens.is_none() {
                self.desk.lens = Some(Lens::new(&self.gfx)?);
            }
            let style = self.desk_style(scale)?;
            let cx = self.desk_cx(m.id, scale).unwrap();
            let r = rect(MARGIN, MARGIN, units.0, units.1);
            let s = Surface::new(&cx, &style, (size.0 as f32, size.1 as f32), &What::Gadget(g), r, (0.0, 0.0))?;
            root.Children()?.InsertAtTop(&s.glass.root)?;
            s.glass.show()?;
            Ok((target, s))
        })();
        let (target, s) = made.inspect_err(|_| win::destroy(win))?;
        win::visible(win, true);
        self.desk.pieces.push(Piece { g, win, _target: target, s, scale, area: area(&m), monitor: m.id, at, size, owed: 0 });
        Ok(())
    }
    /// The blurred wallpaper is made for whole screens; here a plain colour does.
    fn desk_style(&self, scale: f32) -> Result<GlassStyle> {
        let live = self.st.look.transparency && self.st.cfg.look.glass == Glass::Live && util::win11();
        // No shadow: it would end at the edge of the window.
        GlassStyle::new(&self.gfx, if live { Backdrop::Live } else { Backdrop::Solid }, scale, 0.0)
    }
    fn desk_cx(&self, monitor: isize, scale: f32) -> Option<Cx<'_>> {
        let ctx = Ctx { apps: 0, monitor, w: 1920.0, h: 1080.0, ..Default::default() };
        Some(Cx { gfx: &self.gfx, st: &self.st, motion: self.motion, ctx, scale, lens: self.desk.lens.as_ref()? })
    }
    /// Do something with one of them.
    fn with_piece(&mut self, n: usize, f: impl FnOnce(&Cx, &mut Piece) -> Result<()>) -> Result<()> {
        let mut p = self.desk.pieces.remove(n);
        let r = self.desk_cx(p.monitor, p.scale).map_or(Ok(()), |cx| f(&cx, &mut p));
        self.desk.pieces.insert(n, p);
        r
    }
    pub fn restyle_desk(&mut self) {
        for n in 0..self.desk.pieces.len() {
            let Ok(style) = self.desk_style(self.desk.pieces[n].scale) else { return };
            let _ = self.with_piece(n, |cx, p| p.s.redo(cx, &style));
        }
    }
    /// Returns whether that worked; the graphics device may be gone.
    pub fn refresh_desk(&mut self, dirty: u32) -> bool {
        let mut fine = true;
        for n in 0..self.desk.pieces.len() {
            let p = &mut self.desk.pieces[n];
            let what = What::Gadget(p.g);
            let dirty = (dirty | p.owed) & views::topics(&what);
            // Not worth painting where nobody can see it.
            let hidden = self.covered.contains(&p.monitor);
            p.owed = if hidden { dirty } else { 0 };
            if dirty == 0 || hidden {
                continue;
            }
            let units = views::gadgets::size(&self.st, p.g);
            let r = rect(MARGIN, MARGIN, units.0, units.1);
            if r != p.s.rect {
                // Another disk: the window is made anew.
                self.build_desk();
                return true;
            }
            fine &= self.with_piece(n, |cx, p| p.s.update(cx, &what, r, dirty, None)).is_ok();
        }
        fine
    }
    /// Is this to be seen, so that it has to be measured? One under something that is full screen is not.
    pub fn desk_shows(&self, g: Gadget) -> bool {
        self.desk.pieces.iter().any(|p| p.g == g && !self.covered.contains(&p.monitor))
    }

    /// Returns whether the event was for something on the desktop.
    pub fn desk_event(&mut self, e: &Ev) -> bool {
        let win = match e {
            Ev::Move(h, ..) | Ev::Leave(h) | Ev::Press(h, ..) | Ev::Release(h, ..) => *h,
            // Letting go ourselves also reports this, perhaps after the next press.
            Ev::Lost if self.desk.drag.is_some() && !win::captured() => {
                self.drop_piece();
                return true;
            }
            _ => return false,
        };
        let Some(n) = self.desk.pieces.iter().position(|p| p.win == win) else { return false };
        match *e {
            Ev::Move(_, x, y) => match &mut self.desk.drag {
                Some(d) => {
                    let (x, y) = util::cursor();
                    let by = (x - d.from.0 .0, y - d.from.0 .1);
                    d.moved |= by.0.abs().max(by.1.abs()) > DRAG && !self.st.cfg.desk.locked;
                    if d.moved {
                        let to = (d.from.1 .0 + by.0, d.from.1 .1 + by.1);
                        self.drag_piece(n, to, (x, y));
                    }
                }
                None => self.light(n, Some((x, y))),
            },
            Ev::Leave(_) => self.light(n, None),
            Ev::Press(_, b, x, y) => {
                if self.shown.menu.is_some() {
                    return true;
                }
                let place = self.piece_place(n, x, y);
                match b {
                    Button::Left => {
                        self.desk.drag = Some(Drag { win, place, from: (util::cursor(), self.desk.pieces[n].at), moved: false });
                        win::capture(Some(win));
                    }
                    Button::Right => self.desk_menu(n),
                    Button::Middle => {}
                }
            }
            Ev::Release(_, Button::Left, x, y) => {
                let was = self.desk.drag.as_ref().filter(|d| !d.moved && d.win == win).and_then(|d| d.place);
                self.drop_piece();
                if let Some(p) = was.filter(|_| self.piece_place(n, x, y) == was) {
                    let act = self.desk.pieces[n].s.page.spot(p).map(|s| s.act.clone());
                    let at = At { monitor: self.desk.pieces[n].monitor, slot: Slot::Sheet, from: rect(0.0, 0.0, 0.0, 0.0), x: 0.0, y: 0.0 };
                    if let Some(a) = act {
                        self.act(a, at);
                    }
                }
            }
            _ => {}
        }
        true
    }
    fn piece_place(&self, n: usize, x: i32, y: i32) -> Option<Place> {
        let p = &self.desk.pieces[n];
        let (x, y) = p.s.local(x as f32 / p.scale, y as f32 / p.scale)?;
        p.s.page.hit(x, y)
    }
    fn light(&mut self, n: usize, at: Option<(i32, i32)>) {
        let place = at.and_then(|(x, y)| self.piece_place(n, x, y));
        let _ = self.with_piece(n, |cx, p| p.s.page.hover(cx, place));
    }
    fn drag_piece(&mut self, n: usize, to: (i32, i32), pointer: (i32, i32)) {
        let here = util::monitor_at(pointer.0, pointer.1);
        if let Some(m) = self.desk.monitors.iter().find(|m| m.id == here) {
            (self.desk.pieces[n].area, self.desk.pieces[n].monitor) = (area(m), m.id);
        }
        let of = |p: &Piece| (p.at.0, p.at.1, p.at.0 + p.size.0, p.at.1 + p.size.1);
        let others: Vec<Area> = self.desk.pieces.iter().enumerate().filter(|(i, _)| *i != n).map(|(_, p)| of(p)).collect();
        let p = &mut self.desk.pieces[n];
        p.at = snap(to, p.size, &others, p.area);
        win::place(p.win, p.at);
    }
    fn drop_piece(&mut self) {
        let Some(d) = self.desk.drag.take() else { return };
        win::capture(None);
        if !d.moved {
            return;
        }
        // The first time one is moved the others stay where they are, too.
        let all: Vec<_> = self.desk.pieces.iter().map(|p| (p.g.name().to_string(), p.at)).collect();
        self.set(|c| c.desk.places.extend(all));
        // On a screen with another scale it has another size.
        let k = self.st.cfg.general.size.factor();
        let fits = |p: &Piece| self.desk.monitors.iter().any(|m| m.id == p.monitor && m.scale * k == p.scale);
        if !self.desk.pieces.iter().all(fits) {
            self.build_desk();
        }
    }
    fn desk_menu(&mut self, n: usize) {
        let g = self.desk.pieces[n].g;
        let here = self.here();
        let (x, y) = util::cursor();
        let Some(s) = self.screen(here) else { return };
        let (x, y) = s.point(x - s.m.x, y - s.m.y);
        self.open_menu(What::Menu(Menu::Gadget(g)), here, x, y);
    }
}
