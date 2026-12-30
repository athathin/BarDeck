//! A piece of glass together with what is in it. Painting happens only here; everything that
//! moves is handed to the compositor.
use crate::state::{Field, State, What};
use crate::ui::{draw_sprite, Ctx, Drawn, Out, Spot, Sprite, Ui};
use crate::views;
use bardeck_compose::glass::{fade, go, scale, zoom};
use bardeck_compose::parts::{glide, soft_edges, Caret, Frame, Lens, Marquee, Scroller, Wave};
use bardeck_compose::play;
use bardeck_compose::{Gfx, Glass, GlassStyle, Layer, Shape};
use bardeck_core::color::Color;
use bardeck_core::config::Edge;
use bardeck_core::{rect, Rect};
use bardeck_motion::{Animated, Motion, Spring};
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

/// What painting needs to know.
pub struct Cx<'a> {
    pub gfx: &'a Rc<Gfx>,
    pub st: &'a State,
    pub motion: Motion,
    pub ctx: Ctx,
    pub scale: f32,
    pub lens: &'a Lens,
}

const TILE: f32 = 480.0;
/// The height of a strip that is a whole number of pixels. Otherwise two of them share a row, and what one can see through is
/// there twice: a light line across the page.
fn tile(k: f32) -> f32 {
    (TILE * k).round() / k
}
/// How much an icon grows right under the pointer.
const GROWTH: f32 = 1.4;

pub fn px(r: Rect, k: f32) -> Rect {
    let (x, y) = ((r.x * k).round(), (r.y * k).round());
    rect(x, y, (r.right() * k).round() - x, (r.bottom() * k).round() - y)
}

/// Whole pixels for a picture: always of the same size, wherever it stands.
fn px_picture(r: Rect, k: f32) -> Rect {
    let (w, h) = ((r.w * k).round(), (r.h * k).round());
    rect((r.cx() * k - w / 2.0).round(), (r.cy() * k - h / 2.0).round(), w, h)
}
/// Whole pixels for something exactly in the middle of a picture: as odd or even as that is, so that both sides are equal.
/// Only the directions in which it is meant to be in the middle.
fn px_around(r: Rect, pic: Rect, k: f32) -> Rect {
    let (mut to, on) = (px(r, k), px_picture(pic, k));
    let fit = |len: f32, like: f32| if (len.round() - like) % 2.0 == 0.0 { len.round() } else { like + ((len - like) / 2.0).round() * 2.0 };
    if (r.cx() - pic.cx()).abs() < 0.1 {
        to.w = fit(r.w * k, on.w);
        to.x = on.x + (on.w - to.w) / 2.0;
    }
    if (r.cy() - pic.cy()).abs() < 0.1 {
        to.h = fit(r.h * k, on.h);
        to.y = on.y + (on.h - to.h) / 2.0;
    }
    to
}

/// One of the clickable places of a page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Chrome(usize),
    Body(usize),
}

/// The scrolled part. It is painted in strips, and only the ones near the view exist.
struct Body {
    clip: ContainerVisual,
    scroller: ContainerVisual,
    glide: Scroller,
    strips: BTreeMap<i32, Layer>,
    hover: Frame,
    ring: Option<Frame>,
    focus: Option<Frame>,
    caret: Option<Caret>,
    thumb: SpriteVisual,
    area: Rect,
    total: f32,
    scroll: f32,
    /// Where it is on screen, on its way to `scroll`.
    seen: Animated,
    out: Out,
}

impl Body {
    fn new(cx: &Cx, host: &ContainerVisual, area: Rect, total: f32) -> Result<Body> {
        let c = &cx.gfx.compositor;
        let k = cx.scale;
        let a = px(area, k);
        let clip = c.CreateContainerVisual()?;
        clip.SetOffset(Vector3 { X: a.x, Y: a.y, Z: 0.0 })?;
        clip.SetSize(Vector2 { X: a.w, Y: a.h })?;
        clip.SetClip(&c.CreateInsetClip()?)?;
        let scroller = c.CreateContainerVisual()?;
        clip.Children()?.InsertAtTop(&scroller)?;
        let glide = Scroller::new(cx.gfx, &scroller)?;
        let hover = Frame::new(cx.gfx, (a.w, total * k), 0.0, cx.st.pal.glow)?;
        scroller.Children()?.InsertAtTop(&hover.visual)?;
        let thumb = c.CreateSpriteVisual()?;
        thumb.SetBrush(&c.CreateColorBrushWithColor(bardeck_compose::glass::ui_color(cx.st.pal.faint))?)?;
        thumb.SetOpacity(0.0)?;
        clip.Children()?.InsertAtTop(&thumb)?;
        host.Children()?.InsertAtTop(&clip)?;
        Ok(Body { clip, scroller, glide, strips: BTreeMap::new(), hover, ring: None, focus: None, caret: None, thumb, area, total, scroll: 0.0, seen: Animated::new(0.0), out: Out::default() })
    }
    fn paint(&mut self, cx: &Cx, w: &What, again: bool) -> Result<()> {
        let k = cx.scale;
        let tile = tile(k);
        let last = ((self.total / tile).ceil() as i32 - 1).max(0);
        // While it glides, what is still on screen is needed as well. A jump across the whole page may leave a gap for a moment.
        let far = self.area.h * 1.5;
        let seen = self.seen.value(Instant::now()).clamp(self.scroll - far, self.scroll + far);
        let from = (((self.scroll.min(seen) - tile * 0.5) / tile).floor() as i32).clamp(0, last);
        let to = (((self.scroll.max(seen) + self.area.h + tile * 0.5) / tile).floor() as i32).clamp(0, last);
        let kids = self.scroller.Children()?;
        self.strips.retain(|i, l| {
            let keep = (from - !again as i32..=to + !again as i32).contains(i);
            if !keep {
                let _ = kids.Remove(&l.visual);
            }
            keep
        });
        for i in from..=to {
            if self.strips.contains_key(&i) && !again {
                continue;
            }
            let y = i as f32 * tile;
            let h = tile.min(self.total - y).max(1.0);
            let fresh = !self.strips.contains_key(&i);
            if fresh {
                self.strips.insert(i, cx.gfx.layer()?);
            }
            let l = &self.strips[&i];
            let out = &mut self.out;
            l.paint(self.area.w, h, k, |p| {
                p.inner(rect(0.0, -y, self.area.w, self.total), |p| {
                    let mut ui = Ui::new(p, cx.st, cx.ctx);
                    views::body(&mut ui, w);
                    *out = ui.out;
                });
            })?;
            if fresh {
                let top = (y * k).round();
                l.visual.SetOffset(Vector3 { X: 0.0, Y: top, Z: 0.0 })?;
                if self.limit() > 0.0 {
                    soft_edges(cx.gfx, l, &self.scroller.cast()?, top, self.area.h * k, self.total * k, 26.0 * k)?;
                }
                kids.InsertAtBottom(&l.visual)?;
            }
        }
        match self.out.ring {
            Some((r, q)) => {
                if self.ring.is_none() {
                    let f = Frame::new(cx.gfx, (self.area.w * k, self.total * k), (2.0 * k).round(), cx.st.pal.accent)?;
                    kids.InsertAtTop(&f.visual)?;
                    self.ring = Some(f);
                }
                self.ring.as_ref().unwrap().go(px(r, k), q * k, cx.motion.follow(), Duration::ZERO)?;
            }
            None => {
                if let Some(f) = self.ring.take() {
                    kids.Remove(&f.visual)?;
                }
            }
        }
        match (self.out.caret, &self.caret) {
            (Some(r), Some(c)) => c.place(px(r, k))?,
            (Some(r), None) => {
                let c = Caret::new(cx.gfx, cx.st.pal.accent)?;
                kids.InsertAtTop(&c.visual)?;
                c.place(px(r, k))?;
                self.caret = Some(c);
            }
            (None, _) => {
                if let Some(c) = self.caret.take() {
                    kids.Remove(&c.visual)?;
                }
            }
        }
        Ok(())
    }
    /// Scroll no further than it takes to see all of `r`.
    fn show(&mut self, cx: &Cx, w: &What, r: Rect) -> Result<()> {
        let spring = cx.motion.follow().map(|s| Spring::new(s.omega, 1.0));
        // Clear of the edges, where everything fades. At the top the heading above it comes along.
        const EDGE: f32 = 24.0;
        if r.y < 60.0 {
            self.go(cx, w, 0.0, spring)
        } else if r.y - EDGE < self.scroll {
            self.go(cx, w, r.y - EDGE, spring)
        } else if r.bottom() + EDGE > self.scroll + self.area.h {
            self.go(cx, w, r.bottom() + EDGE - self.area.h, spring)
        } else {
            Ok(())
        }
    }
    /// Be there at once.
    fn stand(&mut self, at: f32, k: f32) -> Result<()> {
        self.scroll = at.clamp(0.0, self.limit());
        self.seen.set(self.scroll);
        self.glide.go(-(self.scroll * k).round(), None)
    }
    fn limit(&self) -> f32 {
        (self.total - self.area.h).max(0.0)
    }
    /// Put the mark on the right edge where the scrolling has got to.
    fn mark(&self, k: f32, spring: Option<Spring>) -> Result<()> {
        let h = (self.area.h * self.area.h / self.total.max(1.0)).max(24.0);
        let y = (self.area.h - h) * self.scroll / self.limit().max(1.0);
        self.thumb.SetSize(Vector2 { X: (3.0 * k).round(), Y: h * k })?;
        glide(&self.thumb, ((self.area.w - 4.0) * k).round(), y * k, spring)
    }
    fn go(&mut self, cx: &Cx, w: &What, to: f32, spring: Option<Spring>) -> Result<()> {
        let to = to.clamp(0.0, self.limit());
        if to == self.scroll {
            return Ok(());
        }
        self.scroll = to;
        self.seen.go(Instant::now(), to, spring);
        self.paint(cx, w, false)?;
        self.glide.go(-(to * cx.scale).round(), spring)?;
        // Show for a moment where we are.
        self.mark(cx.scale, spring)?;
        let a = cx.gfx.compositor.CreateScalarKeyFrameAnimation()?;
        for (t, v) in [(0.1, 1.0), (0.6, 1.0), (1.0, 0.0)] {
            a.InsertKeyFrame(t, v)?;
        }
        a.SetDuration(bardeck_compose::glass::span(Duration::from_millis(900)))?;
        self.thumb.StartAnimation(h!("Opacity"), &a)
    }
}

/// A sprite on screen. A picture has two parts: the outer one glides to its place and grows under
/// the pointer, the picture inside gives way and hops.
struct Live {
    sprite: Sprite,
    pic: Option<(ContainerVisual, Layer)>,
    dot: Option<Frame>,
}

/// What can happen to a picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Poke {
    Down,
    Up,
    /// So many units high.
    Hop(f32),
    Dip,
}
/// How far a hop goes when something opens, and when it only comes to the front.
pub const LEAP: f32 = 15.0;
pub const STEP: f32 = 6.0;

/// One content of the glass. Another panel is a new page fading in; another list under the
/// same chrome keeps this page and cross-fades only the list.
pub struct Page {
    root: ContainerVisual,
    above: ContainerVisual,
    chrome: Layer,
    size: Rect,
    body: Option<Body>,
    hover: Option<Frame>,
    /// The highlight that is there now is a plain one.
    plain: bool,
    ring: Option<Frame>,
    focus: Option<Frame>,
    caret: Option<Caret>,
    wave: Option<(Rect, Color, Wave)>,
    marquee: Option<(Rect, String, Marquee)>,
    sprites: HashMap<String, Live>,
    /// On their way out: from where to take them, and when.
    gone: Vec<(ContainerVisual, Visual, Instant)>,
    lifted: bool,
    /// Follows the pointer, so it is not told where to be.
    pub held: Option<String>,
    pub out: Out,
}

impl Page {
    fn new(cx: &Cx, glass: &Glass) -> Result<Page> {
        let c = &cx.gfx.compositor;
        let (root, above) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?);
        let chrome = cx.gfx.layer()?;
        root.Children()?.InsertAtTop(&chrome.visual)?;
        glass.content.Children()?.InsertAtTop(&root)?;
        glass.above.Children()?.InsertAtTop(&above)?;
        Ok(Page {
            root,
            above,
            chrome,
            size: Rect::default(),
            body: None,
            hover: None,
            plain: false,
            ring: None,
            focus: None,
            caret: None,
            wave: None,
            marquee: None,
            sprites: HashMap::new(),
            gone: vec![],
            lifted: false,
            held: None,
            out: Out::default(),
        })
    }

    fn drop_part(&self, v: &impl Interface) {
        if let Ok(v) = v.cast::<Visual>() {
            let _ = self.root.Children().and_then(|c| c.Remove(&v));
        }
    }

    /// The list that was there fades out under the new one, then goes.
    fn retire(&mut self, cx: &Cx, old: Body) -> Result<()> {
        let out = cx.motion.content_out();
        fade(&old.clip, None, 0.0, out, Duration::ZERO)?;
        self.gone.push((self.root.clone(), old.clip.cast()?, Instant::now() + out));
        Ok(())
    }

    /// `at`: the glass' target in units of the interface. `swap`: another list under the same
    /// chrome, so the list cross-fades and starts at its top, however alike the two lists are.
    fn paint(&mut self, cx: &Cx, glass: &Glass, w: &What, at: Rect, swap: bool) -> Result<()> {
        let k = cx.scale;
        let p = px(at, k);
        if (p.w, p.h) != (self.size.w, self.size.h) {
            self.size = p;
            glass.pin(&self.root, p.w, p.h)?;
            glass.pin(&self.above, p.w, p.h)?;
            // These are as large as the page.
            for f in [self.hover.take(), self.ring.take(), self.focus.take()].into_iter().flatten() {
                self.drop_part(&f.visual);
            }
        }
        let mut out = Out::default();
        self.chrome.paint(at.w, at.h, k, |p| {
            let mut ui = Ui::new(p, cx.st, cx.ctx);
            views::draw(&mut ui, w);
            out = ui.out;
        })?;
        self.out = out;
        self.parts(cx)?;
        self.sprites(cx)?;
        match self.out.body {
            Some((area, total)) => {
                if swap || self.body.as_ref().is_none_or(|b| b.area != area || b.total != total) {
                    let was = self.body.take();
                    let mut b = Body::new(cx, &self.root, area, total)?;
                    if swap {
                        b.scroll = 0.0;
                        fade(&b.clip, Some(0.0), 1.0, cx.motion.content_in(), Duration::ZERO)?;
                        if let Some(old) = was {
                            self.retire(cx, old)?;
                        }
                    } else if let Some(old) = was {
                        self.drop_part(&old.clip);
                        b.stand(old.scroll, k)?;
                    } else if let Some((_, y)) = cx.st.scrolled.borrow_mut().take_if(|s| s.0 == *w) {
                        b.stand(y, k)?;
                    }
                    // It must be in its place before it is seen for the first time.
                    b.mark(k, None)?;
                    self.body = Some(b);
                }
                self.body.as_mut().unwrap().paint(cx, w, true)?;
            }
            None => {
                if let Some(b) = self.body.take() {
                    if swap {
                        self.retire(cx, b)?;
                    } else {
                        self.drop_part(&b.clip);
                    }
                }
            }
        }
        if swap {
            // Places have new numbers: no frame may stay on the place it had.
            self.hover(cx, None)?;
            self.focus(cx, w, None)?;
        }
        Ok(())
    }

    /// Something else shows the selection frame, or no longer does.
    pub fn veil(&self, on: bool) -> Result<()> {
        self.ring.as_ref().map_or(Ok(()), |f| f.veil(on))
    }
    fn parts(&mut self, cx: &Cx) -> Result<()> {
        let (k, pal, kids) = (cx.scale, &cx.st.pal, self.root.Children()?);
        let area = (self.size.w, self.size.h);
        match self.out.ring {
            Some((r, q)) => {
                if self.ring.is_none() {
                    let f = Frame::new(cx.gfx, area, (2.0 * k).round(), pal.accent)?;
                    kids.InsertAtTop(&f.visual)?;
                    self.ring = Some(f);
                }
                self.ring.as_ref().unwrap().go(px(r, k), q * k, cx.motion.follow(), Duration::ZERO)?;
            }
            None => {
                if let Some(f) = self.ring.take() {
                    self.drop_part(&f.visual);
                }
            }
        }
        match self.out.wave {
            Some((r, c)) => {
                let r = px(r, k);
                match &mut self.wave {
                    Some((at, col, w)) if *at == r => {
                        if *col != c {
                            *col = c;
                            w.color(cx.gfx, c)?;
                        }
                    }
                    _ => {
                        if let Some(w) = self.wave.take() {
                            self.drop_part(&w.2.visual);
                        }
                        let w = Wave::new(cx.gfx, r, c)?;
                        kids.InsertAtTop(&w.visual)?;
                        self.wave = Some((r, c, w));
                    }
                }
            }
            None => {
                if let Some(w) = self.wave.take() {
                    self.drop_part(&w.2.visual);
                }
            }
        }
        match self.out.marquee.clone() {
            Some((r, t, s)) => {
                let r = px(r, k);
                if self.marquee.as_ref().is_none_or(|m| m.0 != r || m.1 != t) {
                    if let Some(m) = self.marquee.take() {
                        self.drop_part(&m.2.visual);
                    }
                    let m = Marquee::new(cx.gfx, r, k, &t, s)?;
                    kids.InsertAtTop(&m.visual)?;
                    self.marquee = Some((r, t, m));
                }
            }
            None => {
                if let Some(m) = self.marquee.take() {
                    self.drop_part(&m.2.visual);
                }
            }
        }
        match self.out.caret {
            Some(r) => {
                if self.caret.is_none() {
                    let c = Caret::new(cx.gfx, pal.accent)?;
                    kids.InsertAtTop(&c.visual)?;
                    self.caret = Some(c);
                }
                self.caret.as_ref().unwrap().place(px(r, k))?;
            }
            None => {
                if let Some(c) = self.caret.take() {
                    self.drop_part(&c.visual);
                }
            }
        }
        Ok(())
    }

    /// Match the sprites on screen with the ones the view declared: move, change, add, remove.
    fn sprites(&mut self, cx: &Cx) -> Result<()> {
        let k = cx.scale;
        let kids = self.above.Children()?;
        let list = std::mem::take(&mut self.out.sprites);
        let first = self.sprites.is_empty();
        let mut old = std::mem::take(&mut self.sprites);
        for s in &list {
            let r = match s.draw {
                // The dot under an app: exactly under it.
                Drawn::Dot(_) => s.key.strip_prefix("dot:").and_then(|id| list.iter().find(|i| i.key == id)).map_or(px(s.r, k), |i| px_around(s.r, i.r, k)),
                _ => px_picture(s.r, k),
            };
            let was = old.remove(&s.key);
            let fresh = was.is_none();
            let mut live = was.unwrap_or(Live { sprite: s.clone(), pic: None, dot: None });
            let q = r.h / 2.0;
            match &s.draw {
                Drawn::Dot(col) => {
                    if live.dot.is_none() {
                        let f = Frame::new(cx.gfx, (self.size.w * 4.0, self.size.h * 2.0), 0.0, *col)?;
                        kids.InsertAtBottom(&f.visual)?;
                        live.dot = Some(f);
                    }
                    let d = live.dot.as_ref().unwrap();
                    if live.sprite.draw != s.draw {
                        d.color(cx.gfx, *col)?;
                    }
                    d.go(r, q, cx.motion.follow(), cx.motion.content_in())?;
                }
                _ => {
                    let changed = live.sprite.draw != s.draw || live.sprite.r.w != s.r.w;
                    if live.pic.is_none() {
                        let (holder, l) = (cx.gfx.compositor.CreateContainerVisual()?, cx.gfx.layer()?);
                        holder.Children()?.InsertAtTop(&l.visual)?;
                        kids.InsertAtTop(&holder)?;
                        live.pic = Some((holder, l));
                    }
                    let (holder, l) = live.pic.as_ref().unwrap();
                    if fresh || changed || l.stale() {
                        // Twice the pixels where the picture may grow.
                        let more = if s.magnify { 2.0 } else { 1.0 };
                        l.paint(s.r.w, s.r.h, k * more, |p| {
                            let a = p.area();
                            draw_sprite(p, &cx.st.pal, &s.draw, a);
                        })?;
                        l.stretch()?;
                        l.visual.SetSize(Vector2 { X: r.w, Y: r.h })?;
                        holder.SetSize(Vector2 { X: r.w, Y: r.h })?;
                    }
                    if fresh {
                        // It stands on the edge of the screen; the mark grows from its middle.
                        let ground = if s.draw == Drawn::Mark { r.h / 2.0 } else { Self::ground(cx, r.h) };
                        l.visual.SetCenterPoint(Vector3 { X: r.w / 2.0, Y: ground, Z: 0.0 })?;
                    }
                    if fresh && s.magnify {
                        holder.SetCenterPoint(Vector3 { X: r.w / 2.0, Y: Self::ground(cx, r.h), Z: 0.0 })?;
                        if cx.st.cfg.bar.magnify && !cx.motion.reduced {
                            cx.lens.attach(&holder.cast()?, 92.0 * k, GROWTH)?;
                        }
                    }
                    if self.held.as_deref() != Some(&s.key) {
                        glide(holder, r.x, r.y, cx.motion.follow().filter(|_| !fresh))?;
                    }
                    if fresh && !first {
                        fade(holder, Some(0.0), 1.0, cx.motion.content_in(), Duration::ZERO)?;
                        scale(&l.visual, Some(0.35), 1.0, cx.motion.bounce(), Duration::ZERO)?;
                    }
                }
            }
            live.sprite = s.clone();
            self.sprites.insert(s.key.clone(), live);
        }
        let out = cx.motion.popover();
        for (_, l) in old {
            let v: Visual = match (&l.pic, &l.dot) {
                (Some((holder, l)), _) => {
                    zoom(&l.visual, None, 0.4, out)?;
                    holder.cast()?
                }
                (_, Some(d)) => d.visual.cast()?,
                _ => continue,
            };
            fade(&v, None, 0.0, out, Duration::ZERO)?;
            self.gone.push((self.above.clone(), v, Instant::now() + out));
        }
        self.out.sprites = list;
        Ok(())
    }
    /// Put a held sprite under the pointer. Without `y` it stays in its row.
    pub fn carry(&self, key: &str, x: f32, y: Option<f32>, k: f32) -> Result<()> {
        if let Some((l, s)) = self.sprites.get(key).and_then(|l| Some((l.pic.as_ref()?, &l.sprite))) {
            let y = y.map_or(s.r.y, |y| y - s.r.h / 2.0);
            glide(&l.0, ((x - s.r.w / 2.0) * k).round(), (y * k).round(), None)?;
        }
        Ok(())
    }
    /// From now on it follows the pointer, above the others.
    pub fn pick_up(&mut self, key: &str) -> Result<()> {
        self.held = Some(key.into());
        if let Some((holder, _)) = self.sprites.get(key).and_then(|l| l.pic.as_ref()) {
            let kids = self.above.Children()?;
            kids.Remove(holder)?;
            kids.InsertAtTop(holder)?;
        }
        Ok(())
    }

    /// The side of a picture that is towards the edge of the screen.
    fn ground(cx: &Cx, h: f32) -> f32 {
        if cx.st.cfg.bar.edge == Edge::Bottom {
            h
        } else {
            0.0
        }
    }
    /// Let a picture feel what happened to it.
    pub fn poke(&self, cx: &Cx, key: &str, p: Poke) -> Result<()> {
        let Some((_, l)) = self.sprites.get(key).and_then(|l| l.pic.as_ref()) else { return Ok(()) };
        let up = if cx.st.cfg.bar.edge == Edge::Bottom { cx.scale } else { -cx.scale };
        let v: Visual = l.visual.cast()?;
        match p {
            _ if cx.motion.reduced => Ok(()),
            Poke::Down => scale(&v, None, 0.8, cx.motion.feedback(), Duration::ZERO),
            Poke::Up => scale(&v, None, 1.0, cx.motion.bounce(), Duration::ZERO),
            Poke::Hop(_) if cx.motion.hop().is_zero() => scale(&v, None, 1.0, cx.motion.bounce(), Duration::ZERO),
            // A smaller hop takes less time.
            Poke::Hop(high) => play::hop(&v, high * up, cx.motion.hop().mul_f32((high / LEAP).sqrt().min(1.0))),
            Poke::Dip => play::dip(&v, 7.0 * up, cx.motion.bounce()),
        }
    }
    /// The pictures come out one after another, starting at the pointer. `x` is where that is on the page.
    pub fn emerge(&self, cx: &Cx, x: f32, after: Duration) -> Result<()> {
        let down = if cx.st.cfg.bar.edge == Edge::Bottom { 30.0 } else { -30.0 } * cx.scale;
        for l in self.sprites.values().filter(|l| l.sprite.magnify) {
            let Some((_, p)) = &l.pic else { continue };
            let far = (l.sprite.r.cx() - x).abs();
            let after = after + cx.motion.wave(far * 2.2);
            let on = cx.motion.emerge((1.0 - far / 400.0).max(0.0));
            go(&p.visual, h!("Offset.Y"), on.map(|_| down), 0.0, on, after)?;
            scale(&p.visual, on.map(|_| 0.3), 1.0, on, after)?;
        }
        Ok(())
    }
    /// The mark is larger while Start is open.
    pub fn lift(&mut self, cx: &Cx, on: bool) -> Result<()> {
        if std::mem::replace(&mut self.lifted, on) == on {
            return Ok(());
        }
        match self.sprites.values().find(|l| l.sprite.draw == Drawn::Mark).and_then(|l| l.pic.as_ref()) {
            Some((_, l)) => scale(&l.visual, None, if on { 1.18 } else { 1.0 }, cx.motion.panel(), Duration::ZERO),
            None => Ok(()),
        }
    }

    /// A place gives way under the finger and lights up from there; `None` when it is let go.
    pub fn press(&mut self, cx: &Cx, p: Place, at: Option<(f32, f32)>) -> Result<()> {
        if self.spot(p).is_some_and(|s| s.plain) {
            return Ok(());
        }
        let k = cx.scale;
        let frame = match p {
            Place::Chrome(_) => self.hover.as_ref(),
            Place::Body(_) => self.body.as_ref().map(|b| &b.hover),
        };
        if let Some(f) = frame {
            let (by, on) = if at.is_some() { (2.0 * k, cx.motion.feedback()) } else { (0.0, cx.motion.bounce()) };
            f.squeeze(by, on)?;
        }
        let time = cx.motion.bloom();
        let Some(((x, y), (r, q))) = at.zip(self.spot(p).and_then(|s| Some((self.lit(s, k), s.glow?)))).filter(|_| !time.is_zero()) else { return Ok(()) };
        let c = cx.st.pal.glow;
        let light = c.alpha((c.a * 3.2).min(0.5));
        // Above what is painted, below what moves.
        let (host, above, x, y): (_, Visual, _, _) = match (p, &self.body) {
            (Place::Body(_), Some(b)) => (b.scroller.clone(), b.hover.visual.cast()?, x - b.area.x, y - b.area.y + b.scroll),
            _ => (self.root.clone(), self.chrome.visual.cast()?, x, y),
        };
        let v = play::bloom(cx.gfx, r, q * k, (x * k, y * k), light, time)?;
        host.Children()?.InsertAbove(&v, &above)?;
        self.gone.push((host, v.cast()?, Instant::now() + time));
        Ok(())
    }

    pub fn levels(&self, v: &[f32; 5], time: Duration) {
        if let Some(w) = &self.wave {
            let _ = w.2.set(v, time);
        }
    }
    pub fn has_wave(&self) -> bool {
        self.wave.is_some()
    }

    /// What is at a point of the page. Later spots lie on top of earlier ones.
    pub fn hit(&self, x: f32, y: f32) -> Option<Place> {
        if let Some(b) = self.body.as_ref().filter(|b| b.area.contains(x, y)) {
            let (bx, by) = (x - b.area.x, y - b.area.y + b.scroll);
            return b.out.spots.iter().rposition(|s| s.r.contains(bx, by)).map(Place::Body);
        }
        self.out.spots.iter().rposition(|s| s.r.contains(x, y)).map(Place::Chrome)
    }
    pub fn spot(&self, p: Place) -> Option<&Spot> {
        match p {
            Place::Chrome(i) => self.out.spots.get(i),
            Place::Body(i) => self.body.as_ref()?.out.spots.get(i),
        }
    }
    /// Where a spot is on the page, scrolling included.
    pub fn place(&self, p: Place) -> Option<Rect> {
        let r = self.spot(p)?.r;
        Some(match (p, &self.body) {
            (Place::Body(_), Some(b)) => r.offset(b.area.x, b.area.y - b.scroll),
            _ => r,
        })
    }
    pub fn scrolled(&self) -> f32 {
        self.body.as_ref().map_or(0.0, |b| b.scroll)
    }
    /// Whether something in the scrolled part can be seen.
    pub fn in_view(&self, r: Rect) -> bool {
        self.body.as_ref().is_none_or(|b| r.bottom() > b.area.y + 2.0 && r.y < b.area.bottom() - 2.0)
    }
    /// All places in reading order: what is above the scrolled part, the part itself, the rest.
    pub fn order(&self) -> Vec<Place> {
        let chrome = (0..self.out.spots.len()).map(Place::Chrome);
        let Some(b) = &self.body else { return chrome.collect() };
        let (top, bottom): (Vec<_>, Vec<_>) = chrome.partition(|p| matches!(p, Place::Chrome(i) if self.out.spots[*i].r.y < b.area.y));
        top.into_iter().chain((0..b.out.spots.len()).map(Place::Body)).chain(bottom).collect()
    }
    /// The place of a field's text on the page and the size of its letters.
    pub fn edit(&self, f: Field) -> Option<(Rect, f32)> {
        let find = |o: &Out| o.edits.iter().find(|e| e.0 == f).map(|e| (e.1, e.2));
        find(&self.out).or_else(|| {
            let b = self.body.as_ref()?;
            find(&b.out).map(|(r, s)| (r.offset(b.area.x, b.area.y - b.scroll), s))
        })
    }
    /// The caret on the page, for input methods.
    pub fn caret(&self) -> Option<Rect> {
        self.out.caret.or_else(|| {
            let b = self.body.as_ref()?;
            b.out.caret.map(|r| r.offset(b.area.x, b.area.y - b.scroll))
        })
    }

    /// The pixels a spot lights up, around its picture if it has one.
    fn lit(&self, s: &Spot, k: f32) -> Rect {
        match s.pic.as_ref().and_then(|p| self.sprites.get(p)) {
            Some(l) => px_around(s.r, l.sprite.r, k),
            None => px(s.r, k),
        }
    }
    pub fn hover(&mut self, cx: &Cx, p: Option<Place>) -> Result<()> {
        let k = cx.scale;
        let glow = p.and_then(|p| self.spot(p).and_then(|s| Some((p, self.lit(s, k), s.glow?))));
        let plain = p.and_then(|p| self.spot(p)).is_some_and(|s| s.plain);
        let still = std::mem::replace(&mut self.plain, plain) || plain;
        let (time, spring) = if still { (Duration::ZERO, None) } else { (cx.motion.content_in().mul_f32(0.6), cx.motion.feedback()) };
        // Within a list the highlight slides, across the page it does not.
        let near = |f: &Frame, r: Rect| {
            spring.filter(|_| {
                f.at().is_some_and(|a| (a.w - r.w).abs() < 1.0 && (a.cx() - r.cx()).abs().min((a.cy() - r.cy()).abs()) < 1.0 && (a.cx() - r.cx()).hypot(a.cy() - r.cy()) < r.w.max(r.h) * 1.6)
            })
        };
        let mut done = [false; 2];
        match glow {
            Some((Place::Chrome(_), r, q)) => {
                if self.hover.is_none() {
                    let f = Frame::new(cx.gfx, (self.size.w, self.size.h), 0.0, cx.st.pal.glow)?;
                    self.root.Children()?.InsertAbove(&f.visual, &self.chrome.visual)?;
                    self.hover = Some(f);
                }
                let f = self.hover.as_ref().unwrap();
                f.color(cx.gfx, if plain { cx.st.pal.solid.veil(cx.st.pal.raised) } else { cx.st.pal.glow })?;
                f.go(r, q * k, near(f, r), time)?;
                done[0] = true;
            }
            Some((Place::Body(_), r, q)) => {
                if let Some(b) = &self.body {
                    b.hover.go(r, q * k, near(&b.hover, r), time)?;
                    done[1] = true;
                }
            }
            None => {}
        }
        if let Some(f) = self.hover.as_ref().filter(|_| !done[0]) {
            f.hide(time)?;
        }
        if let Some(b) = self.body.as_ref().filter(|_| !done[1]) {
            b.hover.hide(time)?;
        }
        Ok(())
    }

    /// The frame that shows where the keyboard is.
    pub fn focus(&mut self, cx: &Cx, w: &What, p: Option<Place>) -> Result<()> {
        if let Some(f) = &self.focus {
            f.hide(Duration::ZERO)?;
        }
        if let Some(f) = self.body.as_ref().and_then(|b| b.focus.as_ref()) {
            f.hide(Duration::ZERO)?;
        }
        let Some((p, r, q)) = p.and_then(|p| self.spot(p).map(|s| (p, s.r, s.glow.unwrap_or(10.0)))) else { return Ok(()) };
        let k = cx.scale;
        let lit = self.spot(p).map_or(px(r, k), |s| self.lit(s, k));
        let make = |w: f32, h: f32| Frame::new(cx.gfx, (w, h), (2.0 * k).round(), cx.st.pal.text);
        match p {
            Place::Chrome(_) => {
                if self.focus.is_none() {
                    let f = make(self.size.w, self.size.h)?;
                    self.root.Children()?.InsertAtTop(&f.visual)?;
                    self.focus = Some(f);
                }
                self.focus.as_ref().unwrap().go(lit, q * k, None, Duration::ZERO)
            }
            Place::Body(_) => {
                let Some(b) = &mut self.body else { return Ok(()) };
                if b.focus.is_none() {
                    let f = make(b.area.w * k, b.total * k)?;
                    b.scroller.Children()?.InsertAtTop(&f.visual)?;
                    b.focus = Some(f);
                }
                b.focus.as_ref().unwrap().go(px(r, k), q * k, None, Duration::ZERO)?;
                b.show(cx, w, r)
            }
        }
    }

    /// Bring what is selected in the scrolled part into view.
    pub fn reveal(&mut self, cx: &Cx, w: &What) -> Result<()> {
        match self.body.as_mut().and_then(|b| Some((b.out.ring?.0, b))) {
            Some((r, b)) => b.show(cx, w, r),
            None => Ok(()),
        }
    }
    /// Returns whether there was anything to scroll. The pointer may be anywhere on the page.
    pub fn scroll(&mut self, cx: &Cx, w: &What, by: f32) -> Result<bool> {
        let spring = cx.motion.scroll();
        match self.body.as_mut().filter(|b| b.limit() > 0.0) {
            Some(b) => b.go(cx, w, b.scroll + by, spring).map(|_| true),
            None => Ok(false),
        }
    }

    fn leave(&self, time: Duration) -> Result<()> {
        fade(&self.root, None, 0.0, time, Duration::ZERO)?;
        fade(&self.above, None, 0.0, time, Duration::ZERO)
    }
    fn remove(&self, glass: &Glass) {
        let _ = glass.content.Children().and_then(|c| c.Remove(&self.root));
        let _ = glass.above.Children().and_then(|c| c.Remove(&self.above));
    }
    fn tick(&mut self, now: Instant) -> Option<Instant> {
        // Touching the compositor without need would wake this thread again, forever.
        self.gone.retain(|(host, v, t)| {
            if now >= *t {
                let _ = host.Children().and_then(|c| c.Remove(v));
            }
            now < *t
        });
        self.gone.iter().map(|g| g.2).min()
    }
}

pub struct Surface {
    pub what: What,
    key: views::Key,
    /// The list under the chrome changed since anyone asked: places have new numbers.
    pub swapped: bool,
    pub glass: Glass,
    pub page: Page,
    old: Vec<(Page, Instant)>,
    /// Where it is or is heading, in units of the interface.
    pub rect: Rect,
}

impl Surface {
    /// `anchor`: the point that stays while the glass grows.
    pub fn new(cx: &Cx, style: &GlassStyle, overlay: (f32, f32), what: &What, r: Rect, anchor: (f32, f32)) -> Result<Surface> {
        let glass = Glass::new(cx.gfx, overlay)?;
        if matches!(what, What::Menu(_)) {
            glass.over()?;
        }
        glass.style(style, &cx.st.pal)?;
        glass.set_anchor(anchor.0, anchor.1)?;
        let mut s = Surface { what: what.clone(), key: views::key(cx.st, what), swapped: false, page: Page::new(cx, &glass)?, glass, old: vec![], rect: r };
        s.glass.move_to(s.shape(cx, r), None)?;
        s.page.paint(cx, &s.glass, what, r, false)?;
        Ok(s)
    }
    fn shape(&self, cx: &Cx, r: Rect) -> Shape {
        Shape { rect: px(r, cx.scale), radius: views::radius(&self.what, r.h) * cx.scale }
    }
    /// Show `what` at `r`. Paints only when `dirty` touches what is shown.
    pub fn update(&mut self, cx: &Cx, what: &What, r: Rect, dirty: u32, spring: Option<Spring>) -> Result<()> {
        let key = views::key(cx.st, what);
        let mut change = views::change(&self.key, &key);
        let other = self.what != *what;
        if change == views::Change::InPlace && other && !views::flows(&self.what, what) {
            change = views::Change::Page;
        }
        self.what = what.clone();
        let sized = (px(r, cx.scale).w, px(r, cx.scale).h) != (self.page.size.w, self.page.size.h);
        if change == views::Change::Content {
            // The chrome is painted again where it stands; only the list cross-fades.
            self.key = key;
            self.swapped = true;
            self.page.paint(cx, &self.glass, what, r, true)?;
        } else if change == views::Change::Page {
            self.key = key;
            let ring = self.page.ring.as_ref().and_then(|f| f.at());
            let mut next = Page::new(cx, &self.glass)?;
            // The selection frame crosses over from the old page.
            if let Some(at) = ring {
                let f = Frame::new(cx.gfx, (px(r, cx.scale).w, px(r, cx.scale).h), (2.0 * cx.scale).round(), cx.st.pal.accent)?;
                f.go(at, 12.0 * cx.scale, None, Duration::ZERO)?;
                next.root.Children()?.InsertAtTop(&f.visual)?;
                next.size = px(r, cx.scale);
                self.glass.pin(&next.root, next.size.w, next.size.h)?;
                self.glass.pin(&next.above, next.size.w, next.size.h)?;
                next.ring = Some(f);
            }
            next.paint(cx, &self.glass, what, r, false)?;
            let (out, into) = (cx.motion.content_out(), cx.motion.content_in());
            if !into.is_zero() {
                let (ax, ay) = self.glass.anchor();
                for v in [&next.root, &next.above] {
                    fade(v, Some(0.0), 1.0, into, out.mul_f32(0.5))?;
                    // It opens up together with the glass.
                    v.SetCenterPoint(Vector3 { X: next.size.w * ax, Y: next.size.h * ay, Z: 0.0 })?;
                    zoom(v, Some(0.95), 1.0, into * 3)?;
                }
            }
            let was = std::mem::replace(&mut self.page, next);
            was.leave(out)?;
            self.old.push((was, Instant::now() + out));
        } else if sized || other || dirty & views::topics(what) != 0 {
            self.page.paint(cx, &self.glass, what, r, false)?;
        }
        self.rect = r;
        self.glass.move_to(self.shape(cx, r), spring)
    }
    /// Colours or sizes changed: start over, without a transition.
    pub fn redo(&mut self, cx: &Cx, style: &GlassStyle) -> Result<()> {
        self.glass.style(style, &cx.st.pal)?;
        for (p, _) in self.old.drain(..) {
            p.remove(&self.glass);
        }
        *cx.st.scrolled.borrow_mut() = Some((self.what.clone(), self.page.scrolled()));
        let mut next = Page::new(cx, &self.glass)?;
        let painted = next.paint(cx, &self.glass, &self.what, self.rect, false);
        cx.st.scrolled.take();
        painted?;
        std::mem::replace(&mut self.page, next).remove(&self.glass);
        Ok(())
    }
    /// A point of the overlay as a point of the page, if it is on this glass.
    pub fn local(&self, x: f32, y: f32) -> Option<(f32, f32)> {
        self.rect.contains(x, y).then_some((x - self.rect.x, y - self.rect.y))
    }
    pub fn tick(&mut self, now: Instant) -> Option<Instant> {
        let glass = &self.glass;
        self.old.retain(|(p, t)| {
            if now >= *t {
                p.remove(glass);
            }
            now < *t
        });
        let a = self.glass.tick(now).ok().flatten();
        let b = self.page.tick(now);
        self.old.iter().map(|o| o.1).chain(a).chain(b).min()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Whatever a view needs to be painted for real.
    fn stage(st: State, f: impl FnOnce(&Cx, &GlassStyle)) {
        use windows::Win32::System::WinRT::*;
        let _queue = unsafe {
            RoInitialize(RO_INIT_SINGLETHREADED).unwrap();
            let o = DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA };
            CreateDispatcherQueueController(o).unwrap()
        };
        let gfx = Gfx::new().unwrap();
        let lens = Lens::new(&gfx).unwrap();
        let ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0, ..Default::default() };
        let cx = Cx { gfx: &gfx, st: &st, motion: Motion::default(), ctx, scale: 1.0, lens: &lens };
        f(&cx, &GlassStyle::new(&gfx, bardeck_compose::Backdrop::Solid, 1.0, 0.3).unwrap());
    }
    fn state() -> State {
        State::new(Default::default(), bardeck_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true })
    }
    #[test]
    fn a_long_list_can_be_clicked_from_top_to_bottom() {
        use bardeck_core::config::{DeckApp, Island};
        use bardeck_core::deck::{Contact, Phone, Phones};
        let mut st = state();
        st.cfg.bar.order.push(Island::Phone);
        st.deck.apps = vec![bardeck_platform::deck::Found { app: DeckApp::Sync, exe: "a.exe".into(), version: [9, 0, 0] }];
        st.deck.phones = Phones { phones: vec![Phone { id: "a".into(), name: "Phone".into(), connected: true, battery: None, ..Default::default() }], ..Default::default() };
        st.deck.contacts = std::sync::Arc::new((0..60).map(|i| Contact { name: format!("P{i}"), number: format!("{i}"), label: String::new() }).collect());
        st.notes = (1..4).map(|id| bardeck_platform::notify::Note { id, aumid: bardeck_platform::notify::SYNC.into(), title: "Hello".into(), ..Default::default() }).collect();
        let people = views::deck::callable(&st).len();
        stage(st, |cx, style| {
            let s = Surface::new(cx, style, (1920.0, 1080.0), &What::Widget(Island::Phone), rect(100.0, 100.0, 340.0, 500.0), (0.5, 0.5)).unwrap();
            let b = s.page.body.as_ref().unwrap();
            assert!(b.strips.len() > 1, "long enough to tell");
            // Clear, two for every notification, and everybody.
            assert_eq!(b.out.spots.len(), 1 + 3 * 2 + people);
        });
    }
    #[test]
    fn the_panel_of_the_phone_keeps_its_size_while_somebody_is_looked_for() {
        use bardeck_core::deck::{Contact, Past, Phone, Phones};
        let mut st = state();
        st.deck.contacts = std::sync::Arc::new(vec![Contact { name: "Ada".into(), number: "1".into(), ..Default::default() }]);
        let alone = views::deck::phone_size(&st);
        st.deck.phones = Phones { phones: vec![Phone { calls: vec![Past { number: "1".into(), ..Default::default() }], ..Default::default() }], ..Default::default() };
        let size = views::deck::phone_size(&st);
        assert!(size.1 > alone.1);
        st.drafts.insert(Field::Phone, bardeck_core::edit::TextBox::new("ad"));
        assert_eq!(views::deck::phone_size(&st), size);
    }
    #[test]
    fn music_bars_are_only_there_when_wanted() {
        use bardeck_core::config::Island;
        for on in [true, false] {
            let mut st = state();
            st.cfg.look.wave = on;
            st.track = Some(bardeck_platform::media::Track {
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
            stage(st, |cx, style| {
                let s = Surface::new(cx, style, (1920.0, 1080.0), &What::Island(Island::Pill), rect(100.0, 100.0, 260.0, 40.0), (0.5, 0.5)).unwrap();
                assert_eq!(s.page.wave.is_some(), on);
            });
        }
    }
    #[test]
    fn a_change_of_colours_leaves_a_list_where_it_was() {
        stage(state(), stays);
    }
    fn stays(cx: &Cx, style: &GlassStyle) {
        let st = cx.st;
        let what = What::Settings(crate::state::Page::Bar);
        let place = rect(100.0, 100.0, 700.0, 400.0);
        let open = || Surface::new(cx, style, (1920.0, 1080.0), &what, place, (0.5, 0.5)).unwrap();
        let mut s = open();
        s.page.body.as_mut().unwrap().go(cx, &what, 120.0, None).unwrap();
        assert_eq!(s.page.scrolled(), 120.0);
        let steps = |s: &Surface| s.page.body.as_ref().unwrap().glide.target();
        for to in 1..40 {
            s.page.body.as_mut().unwrap().go(cx, &what, 120.0 + (to % 7) as f32, cx.motion.scroll()).unwrap();
            assert!((steps(&s) + 120.0 + (to % 7) as f32).abs() < 0.01);
        }
        s.page.body.as_mut().unwrap().go(cx, &what, 120.0, None).unwrap();
        assert_eq!(steps(&s), -120.0);
        s.redo(cx, style).unwrap();
        assert_eq!(s.page.scrolled(), 120.0);
        // Built anew after a change of size, but only once.
        st.scrolled.replace(Some((what.clone(), 90.0)));
        assert_eq!(open().page.scrolled(), 90.0);
        assert_eq!(open().page.scrolled(), 0.0);
    }
    #[test]
    fn strips_meet_without_sharing_a_row() {
        for k in [0.88f32, 1.0, 1.1, 1.12, 1.25, 1.32, 1.4, 1.5, 1.54, 1.68, 1.75, 1.96, 2.0, 2.2, 2.25, 2.64] {
            // As `Layer::paint` and `Body::paint` do it.
            let high = ((tile(k) - 0.001) * k).ceil();
            for i in 0..12 {
                let top = |i: i32| (i as f32 * tile(k) * k).round();
                assert_eq!(top(i) + high, top(i + 1), "{k} {i}");
                assert!((top(i) - i as f32 * tile(k) * k).abs() < 0.01);
            }
        }
    }
    #[test]
    fn the_highlight_of_an_app_is_the_same_on_all_sides() {
        use crate::views::bar::{app_dot, app_icon, app_spot, SLOT};
        for k in [0.88f32, 1.0, 1.12, 1.25, 1.1, 1.32, 1.5, 1.68, 1.75, 2.0, 2.25, 2.64] {
            for i in 0..24 {
                let slot = rect(5.0 + i as f32 * SLOT, 0.0, SLOT, 40.0);
                let icon = px_picture(app_icon(slot), k);
                let lit = px_around(app_spot(slot), app_icon(slot), k);
                assert_eq!((icon.x - lit.x, icon.y - lit.y), (lit.right() - icon.right(), lit.bottom() - icon.bottom()), "{k} {i}");
                assert_eq!((lit.w, lit.x.fract(), lit.y.fract()), (px_around(app_spot(rect(5.0, 0.0, SLOT, 40.0)), app_icon(rect(5.0, 0.0, SLOT, 40.0)), k).w, 0.0, 0.0));
                for w in [4.0, 9.0, 16.0] {
                    let dot = px_around(app_dot(slot, w), app_icon(slot), k);
                    assert_eq!(dot.x - lit.x, lit.right() - dot.right(), "{k} {i} {w}");
                    assert!(dot.y >= icon.bottom() && dot.bottom() < lit.bottom() && dot.w > 0.0, "{k} {i} {w}");
                }
            }
        }
    }
}
