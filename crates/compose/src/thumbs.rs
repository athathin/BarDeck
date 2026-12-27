//! Live pictures of other windows, drawn by the window manager on top of everything else in ours.
use crate::gfx::Gfx;
use crate::painter::Painter;
use bardeck_motion::{Animated, Spring};
use bardeck_shapes::color::Color;
use bardeck_shapes::{rect, Rect};
use std::ffi::c_void;
use std::time::Instant;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::ID2D1DeviceContext;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::System::LibraryLoader::*;
use windows_numerics::Matrix3x2;

type Shared = unsafe extern "system" fn(HWND, HWND, u32, *const DWM_THUMBNAIL_PROPERTIES, *mut c_void, *mut *mut c_void, *mut isize) -> HRESULT;

/// Not in the documentation, but what the system's own window switcher is made of. Without it
/// the pictures still work, only their corners are square.
fn shared() -> Option<Shared> {
    unsafe {
        let f = GetProcAddress(GetModuleHandleW(w!("dwmapi.dll")).ok()?, PCSTR(147 as _))?;
        Some(std::mem::transmute::<unsafe extern "system" fn() -> isize, Shared>(f))
    }
}

struct Tree {
    dev: IDCompositionDesktopDevice,
    root: IDCompositionVisual2,
    /// The pictures; the ring is above it.
    host: IDCompositionVisual2,
    _target: IDCompositionTarget,
}

impl Tree {
    fn new(win: HWND) -> Result<Tree> {
        unsafe {
            let dev: IDCompositionDesktopDevice = DCompositionCreateDevice2(None)?;
            let _target = dev.CreateTargetForHwnd(win, true)?;
            let host = dev.CreateVisual()?;
            let root = dev.CreateVisual()?;
            root.AddVisual(&host, false, None)?;
            _target.SetRoot(&root)?;
            Ok(Tree { dev, root, host, _target })
        }
    }
    fn valid(&self) -> bool {
        self.dev.cast::<IDCompositionDevice>().map_or(true, |d| unsafe { d.CheckDeviceState() }.is_ok_and(|ok| ok.as_bool()))
    }
}

pub struct Thumbs {
    win: HWND,
    tree: Option<Tree>,
    shown: Vec<Pic>,
    /// The last list that was asked for, with the windows that cannot be shown.
    wanted: Vec<(isize, Rect)>,
    ring: Option<Ring>,
}

/// The frame of what is selected. That of the page would pass underneath the pictures.
struct Ring {
    visual: IDCompositionVisual2,
    look: Look,
    x: Animated,
    y: Animated,
}
/// What it was painted for: a surface of that size.
#[derive(Clone, Copy, PartialEq)]
struct Look {
    size: (i32, i32),
    radius: f32,
    line: f32,
    col: Color,
    generation: u64,
}

struct Pic {
    source: isize,
    /// The place it was given, and the part of it that it fills.
    at: Rect,
    fills: Rect,
    k: f32,
    id: isize,
    /// Only with rounded corners.
    page: Option<IDCompositionVisual2>,
}

impl Thumbs {
    pub fn new(win: isize) -> Thumbs {
        Thumbs { win: HWND(win as _), tree: None, shown: vec![], wanted: vec![], ring: None }
    }
    /// Whether the composition device, if there is one, is still valid.
    pub fn healthy(&self) -> bool {
        self.tree.as_ref().is_none_or(Tree::valid)
    }
    fn tree(&mut self) -> Option<&Tree> {
        if self.tree.is_none() {
            self.tree = Tree::new(self.win).ok();
        }
        self.tree.as_ref()
    }
    /// Whether exactly these are there already.
    pub fn shows(&self, list: &[(isize, Rect)]) -> bool {
        self.wanted == list && self.healthy()
    }
    /// Let go of the composition device: after a reset of the graphics driver nothing comes of it any more.
    pub fn recover(&mut self) {
        self.clear();
        (self.tree, self.ring) = (None, None);
    }
    /// Show exactly these windows at these places, in pixels of our window. Each is fitted inside its place.
    pub fn show(&mut self, list: &[(isize, Rect)], radius: f32) {
        if !self.healthy() {
            self.recover();
        }
        if self.wanted == list {
            return;
        }
        self.apply(list, radius, true);
        // A device that fails is made anew once. If that does not help, there are plain pictures.
        for rounded in [true, false] {
            if self.commit() {
                break;
            }
            self.recover();
            self.apply(list, radius, rounded);
        }
        self.wanted = list.to_vec();
    }
    fn apply(&mut self, list: &[(isize, Rect)], radius: f32, rounded: bool) {
        let mut old = std::mem::take(&mut self.shown);
        for (source, at) in list {
            // Starting over makes it blink, so one that has only moved is moved. Rounding to whole
            // pixels may have changed its size by one.
            let same = |p: &Pic| p.source == *source && (p.at.w - at.w).abs() < 1.5 && (p.at.h - at.h).abs() < 1.5;
            let pic = match old.iter().position(same) {
                Some(i) => Some(old.remove(i).moved(*at)),
                None => self.add(*source, *at, radius, rounded),
            };
            self.shown.extend(pic);
        }
        for p in old {
            self.drop_pic(p);
        }
    }
    pub fn clear(&mut self) {
        self.wanted.clear();
        if self.shown.is_empty() {
            return;
        }
        for p in std::mem::take(&mut self.shown) {
            self.drop_pic(p);
        }
        self.drop_ring();
        self.commit();
    }
    /// The frame around one of the pictures: it glides there when it is already showing. Returns whether it is above
    /// them now; without pictures, or if that is not possible, the page has to show its own.
    pub fn ring(&mut self, gfx: &Gfx, at: Option<(Rect, f32)>, line: f32, col: Color, on: Option<Spring>) -> bool {
        let (Some((r, radius)), false) = (at, self.shown.is_empty()) else {
            if self.drop_ring() {
                self.commit();
            }
            return false;
        };
        let Some(t) = &self.tree else { return false };
        let look = Look { size: (r.w.round() as i32, r.h.round() as i32), radius, line, col, generation: gfx.generation() };
        let now = Instant::now();
        if let Some(g) = self.ring.as_mut().filter(|g| g.look.fits(&look)) {
            if (g.x.target(), g.y.target()) == (r.x, r.y) {
                return true;
            }
            g.x.go(now, r.x, on);
            g.y.go(now, r.y, on);
            let done = g.place(&t.dev, now).is_ok();
            self.commit();
            return done;
        }
        let made = paint_ring(t, gfx, look).and_then(|visual| {
            let g = Ring { visual, look, x: Animated::new(r.x), y: Animated::new(r.y) };
            g.place(&t.dev, now)?;
            unsafe { t.root.AddVisual(&g.visual, true, &t.host)? };
            Ok(g)
        });
        self.drop_ring();
        self.ring = made.ok();
        self.commit();
        self.ring.is_some()
    }
    fn drop_ring(&mut self) -> bool {
        let (Some(g), Some(t)) = (self.ring.take(), &self.tree) else { return false };
        unsafe { t.root.RemoveVisual(&g.visual).is_ok() }
    }
    fn commit(&self) -> bool {
        self.tree.as_ref().is_none_or(|t| unsafe { t.dev.Commit() }.is_ok())
    }
    fn drop_pic(&self, p: Pic) {
        unsafe {
            let _ = DwmUnregisterThumbnail(p.id);
            if let (Some(v), Some(t)) = (p.page, &self.tree) {
                let _ = t.host.RemoveVisual(&v);
            }
        }
    }
    fn add(&mut self, src: isize, at: Rect, radius: f32, rounded: bool) -> Option<Pic> {
        let win = self.win;
        let source = HWND(src as _);
        unsafe {
            let plain = DwmRegisterThumbnail(win, source).ok()?;
            let size = DwmQueryThumbnailSourceSize(plain).unwrap_or_default();
            if size.cx <= 0 || size.cy <= 0 {
                let _ = DwmUnregisterThumbnail(plain);
                return None;
            }
            let (w, h) = (size.cx as f32, size.cy as f32);
            let k = (at.w / w).min(at.h / h).min(1.0);
            let q = at.center((w * k).round(), (h * k).round());
            let q = rect(q.x.round(), q.y.round(), q.w, q.h);
            let whole = RECT { left: 0, top: 0, right: size.cx, bottom: size.cy };
            if let (Some(f), Some(t)) = (shared().filter(|_| rounded), self.tree()) {
                const ENABLE_3D: u32 = 0x400_0000;
                let p = DWM_THUMBNAIL_PROPERTIES {
                    dwFlags: DWM_TNP_VISIBLE | DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_OPACITY | ENABLE_3D,
                    rcDestination: whole,
                    rcSource: whole,
                    opacity: 255,
                    fVisible: true.into(),
                    ..Default::default()
                };
                let (mut v, mut id) = (std::ptr::null_mut(), 0isize);
                if f(win, source, 2, &p, t.dev.as_raw(), &mut v, &mut id).is_ok() && !v.is_null() {
                    let v = IUnknown::from_raw(v);
                    if let Ok(page) = place(t, &v, q, k, (w, h), radius) {
                        let _ = DwmUnregisterThumbnail(plain);
                        return Some(Pic { source: src, at, fills: q, k, id, page: Some(page) });
                    }
                    let _ = DwmUnregisterThumbnail(id);
                }
            }
            let p = Pic { source: src, at, fills: q, k, id: plain, page: None };
            p.put();
            Some(p)
        }
    }
}

impl Pic {
    fn moved(mut self, at: Rect) -> Pic {
        self.fills = self.fills.offset(at.x - self.at.x, at.y - self.at.y);
        self.at = at;
        self.put();
        self
    }
    fn put(&self) {
        let q = self.fills;
        unsafe {
            let _ = match &self.page {
                Some(v) => v.SetTransform2(&Matrix3x2 { M11: self.k, M12: 0.0, M21: 0.0, M22: self.k, M31: q.x, M32: q.y }),
                None => {
                    let to = RECT { left: q.x as i32, top: q.y as i32, right: q.right() as i32, bottom: q.bottom() as i32 };
                    let p = DWM_THUMBNAIL_PROPERTIES { dwFlags: DWM_TNP_VISIBLE | DWM_TNP_RECTDESTINATION, rcDestination: to, fVisible: true.into(), ..Default::default() };
                    DwmUpdateThumbnailProperties(self.id, &p)
                }
            };
        }
    }
}

impl Look {
    /// Rounding to whole pixels may have changed the size by one.
    fn fits(&self, o: &Look) -> bool {
        let near = |a: i32, b: i32| (a - b).abs() <= 1;
        near(self.size.0, o.size.0) && near(self.size.1, o.size.1) && Look { size: o.size, ..*self } == *o
    }
}
impl Ring {
    fn place(&self, dev: &IDCompositionDesktopDevice, now: Instant) -> Result<()> {
        unsafe {
            match path(&self.x, now) {
                Some(p) => self.visual.SetOffsetX(&play(dev, &p, self.x.target())?)?,
                None => self.visual.SetOffsetX2(self.x.target())?,
            }
            match path(&self.y, now) {
                Some(p) => self.visual.SetOffsetY(&play(dev, &p, self.y.target())?),
                None => self.visual.SetOffsetY2(self.y.target()),
            }
        }
    }
}
/// A spring in pieces: when each starts, and its polynomial from there. The last one is where it ends.
type Piece = (f64, [f32; 4]);
const PIECE: f32 = 0.02;
fn path(a: &Animated, now: Instant) -> Option<Vec<Piece>> {
    if a.settled(now) || a.at(now) == (a.target(), 0.0) {
        return None;
    }
    let ((x, v), to) = (a.at(now), a.target());
    let n = (a.spring.settle(0.0005) / PIECE).ceil() as usize;
    let one = |i: usize| {
        let at = |i: usize| a.spring.sample(x, v, to, i as f32 * PIECE);
        // Position and speed fit at both ends.
        let ((p, u), (q, w), d) = (at(i), at(i + 1), PIECE);
        ((i as f32 * d) as f64, [p, u, (3.0 * (q - p) / d - 2.0 * u - w) / d, (2.0 * (p - q) / d + u + w) / (d * d)])
    };
    Some((0..n).map(one).collect())
}
fn play(dev: &IDCompositionDesktopDevice, p: &[Piece], to: f32) -> Result<IDCompositionAnimation> {
    unsafe {
        let a = dev.CreateAnimation()?;
        for (t, [k, l, q, c]) in p {
            a.AddCubic(*t, *k, *l, *q, *c)?;
        }
        a.End(p.len() as f64 * PIECE as f64, to)?;
        Ok(a)
    }
}
fn paint_ring(t: &Tree, gfx: &Gfx, l: Look) -> Result<IDCompositionVisual2> {
    unsafe {
        let from = t.dev.CreateSurfaceFactory(&gfx.device())?;
        let s = from.CreateSurface(l.size.0.max(1) as u32, l.size.1.max(1) as u32, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_ALPHA_MODE_PREMULTIPLIED)?;
        let mut at = POINT::default();
        let dc: ID2D1DeviceContext = s.BeginDraw(None, &mut at)?;
        dc.SetDpi(96.0, 96.0);
        let base = Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: at.x as f32, M32: at.y as f32 };
        dc.SetTransform(&base);
        dc.Clear(None);
        let p = Painter::new(&dc, gfx, base, 1.0, (l.size.0 as f32, l.size.1 as f32));
        p.stroke(p.area(), l.radius, l.line, l.col);
        s.EndDraw()?;
        let v = t.dev.CreateVisual()?;
        v.SetContent(&s)?;
        Ok(v)
    }
}

fn place(t: &Tree, v: &IUnknown, at: Rect, k: f32, size: (f32, f32), radius: f32) -> Result<IDCompositionVisual2> {
    unsafe {
        let v: IDCompositionVisual2 = v.cast()?;
        let clip = t.dev.CreateRectangleClip()?;
        clip.SetLeft2(0.0)?;
        clip.SetTop2(0.0)?;
        clip.SetRight2(size.0)?;
        clip.SetBottom2(size.1)?;
        let q = radius / k;
        clip.SetTopLeftRadiusX2(q)?;
        clip.SetTopLeftRadiusY2(q)?;
        clip.SetTopRightRadiusX2(q)?;
        clip.SetTopRightRadiusY2(q)?;
        clip.SetBottomLeftRadiusX2(q)?;
        clip.SetBottomLeftRadiusY2(q)?;
        clip.SetBottomRightRadiusX2(q)?;
        clip.SetBottomRightRadiusY2(q)?;
        let page = t.dev.CreateVisual()?;
        page.SetTransform2(&Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: at.x, M32: at.y })?;
        page.SetClip(&clip)?;
        page.AddVisual(&v, false, None)?;
        t.host.AddVisual(&page, false, None)?;
        Ok(page)
    }
}

impl Drop for Thumbs {
    fn drop(&mut self) {
        self.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    #[test]
    fn a_pixel_more_is_no_reason_to_start_over() {
        let a = Look { size: (283, 202), radius: 16.0, line: 2.0, col: Color::WHITE, generation: 1 };
        assert!(a.fits(&Look { size: (282, 203), ..a }));
        for other in [Look { size: (285, 202), ..a }, Look { col: Color::BLACK, ..a }, Look { generation: 2, ..a }] {
            assert!(!a.fits(&other));
        }
    }
    #[test]
    fn the_ring_goes_where_the_spring_goes() {
        let start = Instant::now();
        let mut a = Animated::new(100.0);
        assert!(path(&a, start).is_none(), "nothing runs when nothing moves");
        a.go(start, 430.0, Some(Spring::new(22.0, 0.82)));
        // Sent elsewhere on the way: it goes on from there, just as fast.
        let turn = start + Duration::from_millis(60);
        let was = a.at(turn);
        a.go(turn, 100.0, Some(Spring::new(22.0, 0.82)));
        let p = path(&a, turn).unwrap();
        assert!((p[0].1[0] - was.0).abs() < 0.1 && (p[0].1[1] - was.1).abs() < 1.0);
        for ms in (0..p.len() * 20).step_by(3) {
            let t = ms as f32 / 1000.0;
            let (from, k) = p[ms / 20];
            let d = t - from as f32;
            let x = k[0] + d * (k[1] + d * (k[2] + d * k[3]));
            let want = a.at(turn + Duration::from_millis(ms as u64)).0;
            assert!((x - want).abs() < 0.3, "{ms}: {x} for {want}");
        }
        assert!(path(&a, turn + Duration::from_secs(2)).is_none());
    }
}
