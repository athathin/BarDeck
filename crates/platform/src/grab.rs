//! A box drawn on the screen, and the picture that was in it. The screen stands still meanwhile.
use crate::image::Pixels;
use crate::util::{foreground, thread};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// What Win+Shift+S takes a picture of. In the order of the buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Box,
    Window,
    Free,
    Screen,
    /// A box, for the text in it.
    Text,
    /// A box to be filmed.
    Record,
}
/// Where buttons are. Without a mode it closes.
pub type Places = Vec<(Option<Mode>, RECT)>;
/// The buttons at the top while something is chosen. The shell draws them, so that they look like the rest of it.
pub struct Buttons {
    /// Three pictures of them, one above the other: as they are, under the pointer, and chosen.
    pub faces: Pixels,
    /// Where they are in each.
    pub places: Places,
    /// The middle of the upper edge, on the desktop.
    pub at: POINT,
    /// Of what is chosen, as `0xRRGGBB`.
    pub accent: u32,
}
/// What came of it.
pub enum Snip {
    Picture(Pixels),
    Text(Result<String>),
    Record,
    /// They thought better of it.
    Nothing,
    Failed(Error),
}

/// A picture with a device context to draw it from.
pub(crate) struct Sheet {
    pub dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
    w: i32,
    h: i32,
}
impl Sheet {
    pub unsafe fn new(like: HDC, w: i32, h: i32) -> Result<Sheet> {
        unsafe {
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            let bmp = CreateDIBSection(Some(like), &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
            let dc = CreateCompatibleDC(Some(like));
            let old = SelectObject(dc, bmp.into());
            Ok(Sheet { dc, bmp, old, bits: bits as *mut u8, w, h })
        }
    }
    pub fn bytes(&mut self) -> &mut [u8] {
        // SAFETY: a 32 bit section of that size, which lives as long as `self`.
        unsafe { std::slice::from_raw_parts_mut(self.bits, self.w as usize * self.h as usize * 4) }
    }
    fn cut(&mut self, r: RECT) -> Pixels {
        let (w, from) = (self.w as usize, r.left as usize * 4..r.right as usize * 4);
        let mut bgra: Vec<u8> = (r.top as usize..r.bottom as usize).flat_map(|y| self.bytes()[y * w * 4..][from.clone()].to_vec()).collect();
        bgra.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p[3] = 255);
        Pixels { w: (r.right - r.left) as u32, h: (r.bottom - r.top) as u32, bgra }
    }
}
impl Drop for Sheet {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bmp.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

struct Scene {
    bright: Sheet,
    dark: Sheet,
    from: Option<POINT>,
    to: POINT,
    done: Option<RECT>,
    /// The screens in the picture. With them a click without a box means the whole screen it was on.
    screens: Vec<RECT>,
    mode: Mode,
    accent: COLORREF,
    bar: Option<Bar>,
    /// What can be seen of the windows, front to back.
    windows: Vec<RECT>,
    /// The line drawn by hand.
    line: Vec<POINT>,
    /// Everything is put together here first, so nothing flickers.
    stage: Sheet,
}
struct Bar {
    faces: Sheet,
    places: Vec<(Option<Mode>, RECT)>,
    at: RECT,
    over: Option<usize>,
}
impl Bar {
    fn hit(&self, p: POINT) -> Option<usize> {
        self.places.iter().position(|b| inside(&b.1, POINT { x: p.x - self.at.left, y: p.y - self.at.top }))
    }
}
fn inside(r: &RECT, p: POINT) -> bool {
    p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom
}
impl Scene {
    /// What would be taken now.
    fn chosen(&self) -> Option<RECT> {
        let (w, h) = (self.bright.w, self.bright.h);
        match self.mode {
            Mode::Box | Mode::Text | Mode::Record => self.from.map(|f| between(f, self.to, w, h)),
            Mode::Window => self.windows.iter().find(|r| inside(r, self.to)).map(|r| between(POINT { x: r.left, y: r.top }, POINT { x: r.right, y: r.bottom }, w, h)),
            Mode::Screen => self.screens.iter().copied().find(|r| inside(r, self.to)),
            Mode::Free => None,
        }
        .filter(|r| r.right > r.left && r.bottom > r.top)
    }
    /// The buttons are in the way while something is drawn.
    fn bar(&self) -> Option<&Bar> {
        self.bar.as_ref().filter(|_| self.from.is_none())
    }
    /// Put this part of the screen together.
    unsafe fn paint(&self, r: RECT) {
        unsafe {
            let to = self.stage.dc;
            let copy = |from: HDC, r: RECT| {
                let _ = BitBlt(to, r.left, r.top, r.right - r.left, r.bottom - r.top, Some(from), r.left, r.top, SRCCOPY);
            };
            copy(self.dark.dc, r);
            if let Some(c) = self.chosen() {
                let brush = CreateSolidBrush(self.accent);
                FillRect(to, &grown(c, EDGE), brush);
                let _ = DeleteObject(brush.into());
                copy(self.bright.dc, c);
            }
            if self.line.len() > 1 {
                let pen = CreatePen(PS_SOLID, EDGE + 1, self.accent);
                let old = SelectObject(to, pen.into());
                let _ = Polyline(to, &self.line);
                SelectObject(to, old);
                let _ = DeleteObject(pen.into());
            }
            if let Some(b) = self.bar() {
                let h = b.faces.h / 3;
                let part = |row: i32, p: RECT| {
                    let f = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8, ..Default::default() };
                    let (w, high) = (p.right - p.left, p.bottom - p.top);
                    let _ = AlphaBlend(to, b.at.left + p.left, b.at.top + p.top, w, high, b.faces.dc, p.left, p.top + row * h, w, high, f);
                };
                part(0, RECT { left: 0, top: 0, right: b.faces.w, bottom: h });
                for (i, (mode, p)) in b.places.iter().enumerate() {
                    if *mode == Some(self.mode) {
                        part(2, *p);
                    } else if b.over == Some(i) {
                        part(1, *p);
                    }
                }
            }
        }
    }
    /// The pointer is here now. Returns what has to be painted again.
    fn moved(&mut self, at: POINT) -> Vec<RECT> {
        let old = (self.chosen(), self.bar.as_ref().and_then(|b| b.over));
        let last = std::mem::replace(&mut self.to, at);
        let mut again = vec![];
        if self.mode == Mode::Free && self.from.is_some() {
            self.line.push(at);
            again.push(grown(between(last, at, self.bright.w, self.bright.h), EDGE + 2));
        }
        let over = self.bar().and_then(|b| b.hit(at));
        if let Some(b) = &mut self.bar {
            b.over = over;
            if over != old.1 {
                again.push(b.at);
            }
        }
        let new = self.chosen();
        if new != old.0 {
            again.extend([old.0, new].into_iter().flatten().map(|r| grown(r, EDGE)));
        }
        again
    }
    /// The button was let go: is that it?
    fn finish(&mut self, at: POINT) -> bool {
        let Some(from) = self.from else { return false };
        self.to = at;
        let big = |r: &RECT| r.right - r.left > 4 && r.bottom - r.top > 4;
        let done = match self.mode {
            Mode::Free => {
                let (l, r) = (self.line.iter().map(|p| p.x), self.line.iter().map(|p| p.y));
                let ends = Option::zip(l.clone().min().zip(r.clone().min()), l.max().zip(r.max()));
                ends.map(|(a, b)| between(POINT { x: a.0, y: a.1 }, POINT { x: b.0, y: b.1 }, self.bright.w, self.bright.h)).filter(big)
            }
            Mode::Window | Mode::Screen => self.chosen(),
            // Otherwise a click without a box means nothing; the next one may.
            _ => Some(between(from, at, self.bright.w, self.bright.h)).filter(big).or_else(|| self.screens.iter().copied().find(|r| self.bar.is_none() && inside(r, at))),
        };
        self.from = None;
        if done.is_none() {
            self.line.clear();
        }
        self.done = done;
        done.is_some()
    }
}
/// Leave only what is inside of a line drawn by hand; the rest becomes clear. `line` is in pixels of the picture.
fn cut_out(p: &mut Pixels, line: &[POINT]) {
    let w = p.w as usize;
    for (y, row) in p.bgra.chunks_mut(w * 4).enumerate() {
        // Where the line crosses the middle of this row. Between two crossings is inside.
        let at = y as f32 + 0.5;
        let mut cross: Vec<f32> = line
            .iter()
            .zip(line.iter().cycle().skip(1))
            .filter(|(a, b)| (a.y as f32 <= at) != (b.y as f32 <= at))
            .map(|(a, b)| a.x as f32 + (at - a.y as f32) / (b.y - a.y) as f32 * (b.x - a.x) as f32)
            .collect();
        cross.sort_by(f32::total_cmp);
        let mut x = 0;
        for pair in cross.chunks(2) {
            let from = (pair[0].round().max(0.0) as usize).min(w);
            let to = pair.get(1).map_or(from, |e| (e.round().max(0.0) as usize).min(w));
            row[x * 4..from.max(x) * 4].fill(0);
            x = to.max(x);
        }
        row[x * 4..].fill(0);
    }
}
thread_local! {
    static SCENE: RefCell<Option<Scene>> = const { RefCell::new(None) };
}
static BUSY: AtomicBool = AtomicBool::new(false);
/// Only one box is drawn at a time.
pub(crate) fn begin() -> bool {
    !BUSY.swap(true, SeqCst)
}
pub(crate) fn end() {
    BUSY.store(false, SeqCst);
}
const EDGE: i32 = 2;

/// The box between two corners, in whichever order they were drawn, inside the picture.
fn between(a: POINT, b: POINT, w: i32, h: i32) -> RECT {
    RECT { left: a.x.min(b.x).clamp(0, w), top: a.y.min(b.y).clamp(0, h), right: a.x.max(b.x).clamp(0, w), bottom: a.y.max(b.y).clamp(0, h) }
}
fn grown(r: RECT, by: i32) -> RECT {
    RECT { left: r.left - by, top: r.top - by, right: r.right + by, bottom: r.bottom + by }
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        let at = POINT { x: l.0 as i16 as i32, y: (l.0 >> 16) as i16 as i32 };
        let again = |all: Vec<RECT>| {
            for r in all {
                let _ = InvalidateRect(Some(h), Some(&r), false);
            }
        };
        let choose = |s: &mut Scene, mode: Mode| {
            (s.mode, s.from) = (mode, None);
            s.line.clear();
            let _ = InvalidateRect(Some(h), None, false);
        };
        match m {
            WM_LBUTTONDOWN => {
                let close = SCENE.with_borrow_mut(|s| {
                    let Some(s) = s else { return false };
                    // One finger may do without moving first.
                    again(s.moved(at));
                    if let Some(b) = s.bar().filter(|b| inside(&b.at, at)) {
                        let on = b.hit(at).map(|i| b.places[i].0);
                        match on {
                            Some(Some(Mode::Record)) => (s.mode, s.done) = (Mode::Record, Some(RECT::default())),
                            Some(Some(mode)) => {
                                choose(s, mode);
                                return false;
                            }
                            Some(None) => {}
                            None => return false,
                        }
                        return true;
                    }
                    (s.from, s.to) = (Some(at), at);
                    s.line = vec![at];
                    if let Some(b) = &s.bar {
                        again(vec![b.at]);
                    }
                    false
                });
                if close {
                    let _ = DestroyWindow(h);
                } else {
                    SetCapture(h);
                }
            }
            WM_MOUSEMOVE => SCENE.with_borrow_mut(|s| {
                if let Some(s) = s {
                    again(s.moved(at));
                }
            }),
            WM_LBUTTONUP => {
                let _ = ReleaseCapture();
                if SCENE.with_borrow_mut(|s| s.as_mut().is_some_and(|s| s.finish(at))) {
                    let _ = DestroyWindow(h);
                } else {
                    let _ = InvalidateRect(Some(h), None, false);
                }
            }
            WM_RBUTTONUP | WM_CLOSE => {
                let _ = DestroyWindow(h);
            }
            WM_KEYDOWN => {
                let k = VIRTUAL_KEY(w.0 as u16);
                if k == VK_ESCAPE {
                    let _ = DestroyWindow(h);
                    return LRESULT(0);
                }
                // The keyboard goes through the ways, and Enter takes what is marked.
                let done = SCENE.with_borrow_mut(|s| {
                    let Some(s) = s.as_mut().filter(|s| s.bar.is_some() && s.from.is_none()) else { return false };
                    const WAYS: [Mode; 5] = [Mode::Box, Mode::Window, Mode::Free, Mode::Screen, Mode::Text];
                    let now = WAYS.iter().position(|m| *m == s.mode).unwrap_or(0);
                    match k {
                        VK_TAB | VK_RIGHT => choose(s, WAYS[(now + 1) % WAYS.len()]),
                        VK_LEFT => choose(s, WAYS[(now + WAYS.len() - 1) % WAYS.len()]),
                        VK_RETURN if matches!(s.mode, Mode::Window | Mode::Screen) => s.done = s.chosen(),
                        _ => {}
                    }
                    s.done.is_some()
                });
                if done {
                    let _ = DestroyWindow(h);
                }
            }
            WM_SETCURSOR => {
                let mut p = POINT::default();
                let _ = GetCursorPos(&mut p);
                let _ = ScreenToClient(h, &mut p);
                let on = SCENE.with_borrow(|s| s.as_ref().and_then(|s| s.bar()).is_some_and(|b| inside(&b.at, p)));
                SetCursor(LoadCursorW(None, if on { IDC_ARROW } else { IDC_CROSS }).ok());
                return LRESULT(1);
            }
            // Whoever goes elsewhere does not want it any more.
            WM_ACTIVATE if w.0 as u32 & 0xffff == WA_INACTIVE => {
                let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
            WM_ERASEBKGND => return LRESULT(1),
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(h, &mut ps);
                SCENE.with_borrow(|s| {
                    let Some(s) = s else { return };
                    let r = ps.rcPaint;
                    let kept = SaveDC(s.stage.dc);
                    IntersectClipRect(s.stage.dc, r.left, r.top, r.right, r.bottom);
                    s.paint(r);
                    let _ = RestoreDC(s.stage.dc, kept);
                    let _ = BitBlt(dc, r.left, r.top, r.right - r.left, r.bottom - r.top, Some(s.stage.dc), r.left, r.top, SRCCOPY);
                });
                let _ = EndPaint(h, &ps);
            }
            WM_DESTROY => PostQuitMessage(0),
            _ => return DefWindowProcW(h, m, w, l),
        }
        LRESULT(0)
    }
}

/// What is inside of the box, and where that was on the desktop. `whole`: a click takes the whole screen.
pub(crate) fn choose(title: &str, whole: bool) -> Result<Option<(RECT, Pixels)>> {
    Ok(ask(title, whole, None)?.map(|(_, r, p)| (r, p)))
}
fn ask(title: &str, whole: bool, buttons: Option<Buttons>) -> Result<Option<(Mode, RECT, Pixels)>> {
    unsafe {
        let [x, y, w, h] = [SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN].map(|m| GetSystemMetrics(m));
        let near = |r: RECT| RECT { left: r.left - x, top: r.top - y, right: r.right - x, bottom: r.bottom - y };
        let windows = if buttons.is_some() { crate::wins::outlines().into_iter().map(near).collect() } else { vec![] };
        let screen = GetDC(None);
        let sheets = (|| {
            let bright = Sheet::new(screen, w, h)?;
            BitBlt(bright.dc, 0, 0, w, h, Some(screen), x, y, SRCCOPY | CAPTUREBLT)?;
            let mut dark = Sheet::new(screen, w, h)?;
            BitBlt(dark.dc, 0, 0, w, h, Some(bright.dc), 0, 0, SRCCOPY)?;
            let _ = GdiFlush();
            dark.bytes().iter_mut().for_each(|b| *b = (*b as u16 * 5 / 9) as u8);
            let accent = buttons.as_ref().map_or(0x7aa2f7, |b| b.accent);
            let bar = match buttons {
                Some(b) => {
                    let mut faces = Sheet::new(screen, b.faces.w as i32, b.faces.h as i32)?;
                    faces.bytes().copy_from_slice(&b.faces.bgra);
                    let (left, top) = (b.at.x - x - faces.w / 2, b.at.y - y);
                    let at = RECT { left, top, right: left + faces.w, bottom: top + faces.h / 3 };
                    Some(Bar { faces, places: b.places, at, over: None })
                }
                None => None,
            };
            Result::Ok((bright, dark, Sheet::new(screen, w, h)?, bar, accent))
        })();
        ReleaseDC(None, screen);
        let (bright, dark, stage, bar, accent) = sheets?;
        let screens = if whole || bar.is_some() { crate::util::monitors() } else { vec![] };
        let screens = screens.iter().map(|m| RECT { left: m.x - x, top: m.y - y, right: m.x - x + m.w, bottom: m.y - y + m.h }).collect();
        let mut to = POINT::default();
        let _ = GetCursorPos(&mut to);
        let accent = COLORREF((accent & 0xff) << 16 | accent & 0xff00 | accent >> 16 & 0xff);
        let to = POINT { x: to.x - x, y: to.y - y };
        SCENE.set(Some(Scene { bright, dark, from: None, to, done: None, screens, mode: Mode::Box, accent, bar, windows, line: vec![], stage }));
        let me: HINSTANCE = GetModuleHandleW(None)?.into();
        let class = w!("BarDeckGrab");
        // Registering it again fails, and that is fine.
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: me, hCursor: LoadCursorW(None, IDC_CROSS)?, lpszClassName: class, ..Default::default() });
        let win = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW, class, &HSTRING::from(title), WS_POPUP, x, y, w, h, None, None, Some(me), None);
        if let Ok(win) = win {
            OPEN.store(true, SeqCst);
            let _ = ShowWindow(win, SW_SHOW);
            foreground(win);
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).as_bool() {
                DispatchMessageW(&m);
            }
        }
        OPEN.store(false, SeqCst);
        let scene = SCENE.take();
        win?;
        Ok(scene.and_then(|mut s| {
            let r = s.done?;
            if s.mode == Mode::Record {
                return Some((s.mode, r, Pixels { w: 0, h: 0, bgra: vec![] }));
            }
            let mut p = s.bright.cut(r);
            if s.mode == Mode::Free {
                let line: Vec<POINT> = s.line.iter().map(|p| POINT { x: p.x - r.left, y: p.y - r.top }).collect();
                cut_out(&mut p, &line);
            }
            Some((s.mode, RECT { left: r.left + x, top: r.top + y, right: r.right + x, bottom: r.bottom + y }, p))
        }))
    }
}
/// The darkened picture of the screen is there. Nothing may stand in front of it, bright and out of its place.
static OPEN: AtomicBool = AtomicBool::new(false);
pub fn open() -> bool {
    OPEN.load(SeqCst)
}

/// Lets the user take a picture of a part of the screen. `false` if somebody is choosing one already.
pub fn snip(wait: std::time::Duration, buttons: Buttons, post: impl FnOnce(Snip) + Send + 'static) -> bool {
    if !begin() {
        return false;
    }
    thread("snip", move || {
        std::thread::sleep(wait);
        let got = ask("Take a screenshot", false, Some(buttons));
        end();
        match got {
            Ok(Some((Mode::Text, _, p))) => post(Snip::Text(crate::ocr::read(&p))),
            Ok(Some((Mode::Record, ..))) => post(Snip::Record),
            Ok(Some((_, _, p))) => post(Snip::Picture(p)),
            Ok(None) => post(Snip::Nothing),
            Err(e) => post(Snip::Failed(e)),
        }
    });
    true
}

/// Lets the user draw a box and reads what is in it. Hears nothing back when they think better of it.
pub fn text(wait: std::time::Duration, post: impl FnOnce(Result<String>) + Send + 'static) {
    if !begin() {
        return;
    }
    thread("grab", move || {
        std::thread::sleep(wait);
        let picture = choose("Copy text from the screen", false);
        end();
        match picture {
            Ok(Some((_, p))) => post(crate::ocr::read(&p)),
            Ok(None) => {}
            Err(e) => post(Err(e)),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_box_can_be_drawn_from_any_corner() {
        let (a, b) = (POINT { x: 50, y: 80 }, POINT { x: 10, y: -20 });
        let r = RECT { left: 10, top: 0, right: 50, bottom: 60 };
        assert_eq!((between(a, b, 100, 60), between(b, a, 100, 60)), (r, r));
    }
    #[test]
    fn a_line_by_hand_leaves_only_what_is_in_it() {
        let p = |x, y| POINT { x, y };
        let mut all = Pixels { w: 6, h: 4, bgra: vec![255; 96] };
        // A box from 1 to 5 with a notch cut into its top.
        cut_out(&mut all, &[p(1, 0), p(2, 0), p(2, 2), p(4, 2), p(4, 0), p(5, 0), p(5, 3), p(1, 3)]);
        let kept: Vec<String> = all.bgra.chunks(24).map(|r| r.chunks(4).map(|p| if p == [255; 4] { '#' } else { '.' }).collect()).collect();
        assert_eq!(kept, [".#..#.", ".#..#.", ".####.", "......"]);
    }
    /// A scene without a window, 100 × 60, with a window on it and one behind that.
    fn scene(mode: Mode) -> Scene {
        unsafe {
            let screen = GetDC(None);
            let sheet = |w, h| Sheet::new(screen, w, h).unwrap();
            let r = |left, top, right, bottom| RECT { left, top, right, bottom };
            let places = vec![(Some(Mode::Box), r(2, 2, 10, 10)), (Some(Mode::Window), r(10, 2, 18, 10)), (None, r(18, 2, 26, 10))];
            let bar = Some(Bar { faces: sheet(28, 36), places, at: r(36, 4, 64, 16), over: None });
            let windows = vec![r(-10, 20, 40, 50), r(0, 0, 100, 60)];
            let s = Scene {
                bright: sheet(100, 60),
                dark: sheet(100, 60),
                from: None,
                to: POINT::default(),
                done: None,
                screens: vec![r(0, 0, 100, 60)],
                mode,
                accent: COLORREF(0),
                bar,
                windows,
                line: vec![],
                stage: sheet(100, 60),
            };
            ReleaseDC(None, screen);
            s
        }
    }
    #[test]
    fn the_window_under_the_pointer_is_marked_and_taken() {
        let mut s = scene(Mode::Window);
        s.moved(POINT { x: 20, y: 30 });
        assert_eq!(s.chosen(), Some(RECT { left: 0, top: 20, right: 40, bottom: 50 }), "the front one, as far as it is on the screen");
        assert!(!s.moved(POINT { x: 90, y: 30 }).is_empty());
        assert!(s.moved(POINT { x: 91, y: 30 }).is_empty(), "nothing changed, so nothing is painted");
        s.from = Some(s.to);
        assert!(s.finish(POINT { x: 91, y: 30 }) && s.done == Some(RECT { left: 0, top: 0, right: 100, bottom: 60 }));
    }
    #[test]
    fn what_is_marked_is_bright_and_the_buttons_lie_on_top() {
        let mut s = scene(Mode::Window);
        s.bright.bytes().fill(200);
        s.dark.bytes().fill(90);
        s.bar.as_mut().unwrap().faces.bytes().fill(255);
        s.moved(POINT { x: 20, y: 30 });
        unsafe {
            s.paint(RECT { left: 0, top: 0, right: 100, bottom: 60 });
            let _ = GdiFlush();
        }
        let mut at = |x: usize, y: usize| s.stage.bytes()[(y * 100 + x) * 4];
        assert_eq!([at(20, 30), at(80, 40), at(41, 30), at(50, 8)], [200, 90, 0, 255], "inside, outside, its edge, a button");
    }
    #[test]
    fn a_click_is_no_box_and_buttons_leave_while_drawing() {
        let mut s = scene(Mode::Box);
        s.moved(POINT { x: 47, y: 8 });
        assert_eq!(s.bar().and_then(|b| b.over), Some(1));
        (s.from, s.to) = (Some(POINT { x: 5, y: 5 }), POINT { x: 5, y: 5 });
        assert!(s.bar().is_none());
        assert!(!s.finish(POINT { x: 6, y: 6 }), "too small");
        s.from = Some(POINT { x: 5, y: 5 });
        assert!(s.finish(POINT { x: 45, y: 25 }));
    }
}
