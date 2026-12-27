//! The buttons programs put under the picture of their window on the taskbar: previous, play and next, or mute in a
//! call. They hand them to the window that `Shell_TrayWnd` names in its property `TaskbandHWND`, so the tray host of
//! this app names one of its own. It keeps a copy, and passes every message on to Explorer's.
use crate::image::{self, Pixels};
use crate::util::{hwnd, text};
use crate::Post;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::Arc;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{VirtualQuery, MEMORY_BASIC_INFORMATION};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

windows::core::link!("shlwapi.dll" "system" fn SHLockShared(data: isize, pid: u32) -> *const u8);
windows::core::link!("shlwapi.dll" "system" fn SHUnlockShared(data: *const u8) -> i32);
windows::core::link!("shlwapi.dll" "system" fn SHAllocShared(data: *const u8, size: u32, pid: u32) -> isize);
windows::core::link!("shlwapi.dll" "system" fn SHFreeShared(data: isize, pid: u32) -> i32);

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Button {
    pub id: u32,
    pub tip: String,
    pub image: Option<Arc<Pixels>>,
    /// Which picture of the strip that belongs to the window, if it is one of those.
    pub of_strip: Option<u32>,
    pub enabled: bool,
    pub hidden: bool,
    /// The previews close when it is pressed.
    pub closes: bool,
}
/// What a program says about its window.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// The buttons it has now.
    Buttons(isize, Vec<Button>),
    /// How far it is with something, if it is at it.
    Progress(isize, Option<Progress>),
    /// A sign on its icon, such as the number of new messages.
    Sign(isize, Option<Arc<Pixels>>),
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Progress {
    /// 0–1; `None` when it does not know.
    pub done: Option<f32>,
    pub how: How,
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum How {
    #[default]
    Runs,
    Failed,
    Paused,
}
/// What was said last about how far something is. Windows sends the amount and the state one by one.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Told {
    done: f32,
    state: usize,
}
impl Told {
    /// Returns whether it looks different now.
    fn hear(&mut self, m: u32, v: usize) -> bool {
        let was = self.look();
        match m {
            VALUE => {
                // In steps nobody can tell apart: copying says it hundreds of times.
                self.done = (v.min(FULL) as f32 / FULL as f32 * 200.0).round() / 200.0;
                // An amount begins it, and ends not knowing how much there is.
                if self.state & 12 == 0 {
                    self.state = 2;
                }
            }
            _ => self.state = v,
        }
        self.look() != was
    }
    fn look(&self) -> Option<Progress> {
        let how = match self.state {
            4 => How::Failed,
            8 => How::Paused,
            1 | 2 => How::Runs,
            _ => return None,
        };
        Some(Progress { done: (self.state != 1).then_some(self.done), how })
    }
}
const VALUE: u32 = WM_USER + 64;
const STATE: u32 = WM_USER + 65;
const SIGN: u32 = WM_USER + 79;
/// All of it.
const FULL: usize = 0xFFFE;

const ADD: u32 = WM_USER + 76;
const UPDATE: u32 = WM_USER + 77;
/// Some programs send all their pictures in one strip.
const PICTURES: u32 = WM_USER + 78;
const TOOLTIP: u32 = WM_USER + 80;
const CLIP: u32 = WM_USER + 81;
const OVERLAY_NAME: u32 = WM_USER + 85;
/// More than Windows allows.
const MOST: usize = 7;
/// One button as it travels between processes.
const LONG: usize = 540;

/// What a request says about one button; what it leaves out stays as it was.
#[derive(Debug, PartialEq)]
struct Wire {
    id: u32,
    icon: Option<isize>,
    of_strip: Option<u32>,
    tip: Option<String>,
    flags: Option<u32>,
}
fn parse(b: &[u8]) -> Vec<Wire> {
    let u = |b: &[u8], at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap());
    if b.len() < 4 {
        return vec![];
    }
    let one = |b: &[u8; LONG]| {
        let mask = THUMBBUTTONMASK(u(b, 0) as i32);
        let has = |m: THUMBBUTTONMASK| mask.0 & m.0 != 0;
        Wire {
            id: u(b, 4),
            // Handles travel as 32 bits and are sign-extended.
            icon: has(THB_ICON).then(|| u(b, 12) as i32 as isize),
            of_strip: has(THB_BITMAP).then(|| u(b, 8)),
            tip: has(THB_TOOLTIP).then(|| text(&b[16..536].as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect::<Vec<_>>())),
            flags: has(THB_FLAGS).then(|| u(b, 536)),
        }
    };
    b[4..].as_chunks::<LONG>().0.iter().take((u(b, 0) as usize).min(MOST)).map(one).collect()
}
/// The strip as programs send it: how long it is, and an image list as Windows writes it into a file.
fn strip(b: &[u8]) -> Vec<Arc<Pixels>> {
    let Some((head, rest)) = b.split_first_chunk::<4>() else { return vec![] };
    let Some(data) = rest.get(..u32::from_le_bytes(*head) as usize).filter(|d| d.starts_with(b"IL")) else { return vec![] };
    unsafe {
        let Some(stream) = SHCreateMemStream(Some(data)) else { return vec![] };
        let list = ImageList_Read(&stream);
        if list.is_invalid() {
            return vec![];
        }
        let one = |i| {
            let icon = ImageList_GetIcon(list, i, ILD_TRANSPARENT);
            let p = image::from_hicon(icon);
            let _ = DestroyIcon(icon);
            p.map(Arc::new)
        };
        let all = (0..ImageList_GetImageCount(list).min(64)).map_while(one).collect();
        let _ = ImageList_Destroy(Some(list));
        all
    }
}
/// Give the buttons their pictures of the strip. Returns whether anything changed.
fn dress(list: &mut [Button], strip: &[Arc<Pixels>]) -> bool {
    let mut changed = false;
    for b in list {
        let Some(p) = b.of_strip.and_then(|i| strip.get(i as usize)) else { continue };
        if b.image.as_ref() != Some(p) {
            b.image = Some(p.clone());
            changed = true;
        }
    }
    changed
}
/// `anew`: these are all there are. Returns whether anything changed.
fn apply(list: &mut Vec<Button>, wires: Vec<Wire>, anew: bool, image: impl Fn(isize) -> Option<Pixels>) -> bool {
    let before = list.clone();
    if anew {
        list.clear();
    }
    for w in wires {
        let at = list.iter().position(|b| b.id == w.id);
        let b = match at {
            Some(i) => &mut list[i],
            None if anew => {
                list.push(Button { id: w.id, enabled: true, ..Default::default() });
                list.last_mut().unwrap()
            }
            None => continue,
        };
        if let Some(i) = w.icon {
            let new = image(i);
            if b.image.as_deref() != new.as_ref() {
                b.image = new.map(Arc::new);
            }
            b.of_strip = None;
        }
        b.of_strip = w.of_strip.or(b.of_strip);
        if let Some(t) = w.tip {
            b.tip = t;
        }
        if let Some(f) = w.flags {
            let has = |x: THUMBBUTTONFLAGS| f as i32 & x.0 != 0;
            (b.enabled, b.hidden, b.closes) = (!has(THBF_DISABLED) && !has(THBF_NONINTERACTIVE), has(THBF_HIDDEN), has(THBF_DISMISSONCLICK));
        }
    }
    *list != before
}

struct Band {
    /// The buttons of each window, and its strip.
    windows: HashMap<isize, (Vec<Button>, Vec<Arc<Pixels>>)>,
    told: HashMap<isize, Told>,
    post: Post<Event>,
}
thread_local! {
    static BAND: RefCell<Option<Band>> = const { RefCell::new(None) };
    /// The window of Explorer's taskbar that all this was meant for.
    static EXPLORER: Cell<HWND> = const { Cell::new(HWND(std::ptr::null_mut())) };
}
const NAME: PCWSTR = w!("TaskbandHWND");

/// No strip is as large as this.
const MUCH: usize = 4 << 20;
/// What another program put there for this one. Only for messages known to carry such a thing: any other number
/// taken for one brings the program down.
fn shared(l: LPARAM) -> Option<Vec<u8>> {
    unsafe {
        if l.0 == 0 {
            return None;
        }
        let p = SHLockShared(l.0, GetCurrentProcessId());
        if p.is_null() {
            return None;
        }
        let mut m = MEMORY_BASIC_INFORMATION::default();
        let known = VirtualQuery(Some(p as _), &mut m, size_of_val(&m)) != 0;
        let n = if known { (m.BaseAddress as usize + m.RegionSize).saturating_sub(p as usize) } else { 0 };
        let b = std::slice::from_raw_parts(p, n.min(MUCH)).to_vec();
        SHUnlockShared(p);
        Some(b)
    }
}
/// Explorer has its own copy, for when its taskbar is back.
fn forward(m: u32, w: WPARAM, l: LPARAM, data: Option<&[u8]>) {
    unsafe {
        // Looking for it takes long, and a program that shows its progress sends a lot. It is another one when Explorer starts anew.
        if !IsWindow(Some(EXPLORER.get())).as_bool() {
            EXPLORER.set(crate::taskbar::explorer_bars().first().map_or(HWND::default(), |b| HWND(GetPropW(*b, NAME).0)));
        }
        let to = EXPLORER.get();
        if to.is_invalid() {
            return;
        }
        let Some(b) = data else {
            let _ = PostMessageW(Some(to), m, w, l);
            return;
        };
        let mut pid = 0;
        GetWindowThreadProcessId(to, Some(&mut pid));
        let copy = SHAllocShared(b.as_ptr(), b.len() as u32, pid);
        if copy != 0 {
            SendMessageTimeoutW(to, m, w, LPARAM(copy), SMTO_ABORTIFHUNG, 500, None);
            SHFreeShared(copy, pid);
        }
    }
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        ADD | UPDATE | PICTURES | TOOLTIP | CLIP | OVERLAY_NAME => {
            let data = shared(l);
            if let (ADD | UPDATE | PICTURES, Some(b)) = (m, &data) {
                let news = BAND.with_borrow_mut(|band| {
                    let band = band.as_mut()?;
                    let window = w.0 as isize;
                    let (list, pictures) = band.windows.entry(window).or_default();
                    // The pictures belong to the program and may be gone once it has its answer.
                    let changed = if m == PICTURES {
                        *pictures = strip(b);
                        false
                    } else {
                        apply(list, parse(b), m == ADD, |i| image::from_hicon(HICON(i as _)))
                    };
                    (dress(list, pictures) || changed).then(|| (band.post.clone(), Event::Buttons(window, list.clone())))
                });
                if let Some((post, e)) = news {
                    post(e);
                }
            }
            if data.is_some() || l.0 == 0 {
                forward(m, w, l, data.as_deref());
            }
            LRESULT(0)
        }
        VALUE | STATE | SIGN => {
            let window = w.0 as isize;
            let news = BAND.with_borrow_mut(|band| {
                let band = band.as_mut()?;
                let e = if m == SIGN {
                    // The picture belongs to the program and may be gone once it has its answer.
                    Event::Sign(window, image::from_hicon(HICON(l.0 as i32 as isize as _)).map(Arc::new))
                } else {
                    let t = band.told.entry(window).or_default();
                    t.hear(m, l.0 as usize).then_some(())?;
                    Event::Progress(window, t.look())
                };
                Some((band.post.clone(), e))
            });
            if let Some((post, e)) = news {
                post(e);
            }
            forward(m, w, l, None);
            LRESULT(0)
        }
        WM_USER..WM_APP => {
            forward(m, w, l, None);
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(h, m, w, l) },
    }
}

/// On the thread of the tray host, once it is in front.
pub(crate) fn start(tray: HWND, post: Post<Event>) {
    unsafe {
        let Ok(hi) = GetModuleHandleW(None) else { return };
        let class = w!("BarDeckTaskband");
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: hi.into(), lpszClassName: class, ..Default::default() });
        let Ok(h) = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, class, None, WS_POPUP, 0, 0, 0, 0, None, None, Some(hi.into()), None) else { return };
        BAND.set(Some(Band { windows: HashMap::new(), told: HashMap::new(), post }));
        if SetPropW(tray, NAME, Some(HANDLE(h.0))).is_err() {
            return stop(tray);
        }
        // Programs give their buttons when they are told that they have a place on the taskbar.
        let created = RegisterWindowMessageW(w!("TaskbarButtonCreated"));
        unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
            unsafe {
                let owned = GetWindow(h, GW_OWNER).is_ok_and(|o| !o.is_invalid());
                if IsWindowVisible(h).as_bool() && !owned && GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 == 0 {
                    let _ = PostMessageW(Some(h), l.0 as u32, WPARAM(0), LPARAM(0));
                }
            }
            TRUE
        }
        let _ = EnumWindows(Some(each), LPARAM(created as isize));
    }
}
/// Before the tray host goes.
pub(crate) fn stop(tray: HWND) {
    unsafe {
        if let Ok(h) = RemovePropW(tray, NAME) {
            let _ = DestroyWindow(HWND(h.0));
        }
    }
    BAND.set(None);
}
/// Forget the windows that are gone.
pub(crate) fn tidy() {
    BAND.with_borrow_mut(|b| {
        if let Some(b) = b {
            let there = |h: &isize| unsafe { IsWindow(Some(hwnd(*h))) }.as_bool();
            b.windows.retain(|h, _| there(h));
            b.told.retain(|h, _| there(h));
        }
    });
}

/// Tell the program that its button was pressed.
pub fn press(window: isize, button: u32) {
    unsafe {
        let h = hwnd(window);
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        let _ = AllowSetForegroundWindow(pid);
        let _ = PostMessageW(Some(h), WM_COMMAND, WPARAM((THBN_CLICKED as usize) << 16 | (button as usize & 0xFFFF)), LPARAM(0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn wire(buttons: &[(u32, u32, &str, u32)]) -> Vec<u8> {
        let mut b = (buttons.len() as u32).to_le_bytes().to_vec();
        for (mask, id, tip, flags) in buttons {
            let mut one = [0u8; LONG];
            for (at, v) in [(0, *mask), (4, *id), (12, 77), (536, *flags)] {
                one[at..at + 4].copy_from_slice(&v.to_le_bytes());
            }
            for (i, c) in tip.encode_utf16().enumerate() {
                one[16 + i * 2..][..2].copy_from_slice(&c.to_le_bytes());
            }
            b.extend(one);
        }
        b.resize(b.len() + 100, 0);
        b
    }
    #[test]
    fn buttons_come_and_change() {
        let mut l = vec![];
        assert!(apply(&mut l, parse(&wire(&[(14, 1, "Previous", 0), (14, 2, "Play", 1), (14, 3, "", 8)])), true, |_| None));
        assert_eq!((l.len(), l[1].tip.as_str(), l[1].enabled, l[2].hidden), (3, "Play", false, true));
        assert!(apply(&mut l, parse(&wire(&[(12, 2, "Pause", 0)])), false, |_| None));
        assert_eq!((l[1].tip.as_str(), l[1].enabled, l[0].tip.as_str()), ("Pause", true, "Previous"));
        assert!(!apply(&mut l, parse(&wire(&[(4, 2, "Pause", 9), (4, 9, "?", 0)])), false, |_| None), "nothing new, and one nobody knows");
    }
    #[test]
    fn pictures_from_a_strip() {
        let picture = |v: u8| Arc::new(Pixels { w: 1, h: 1, bgra: vec![v; 4] });
        let mut l = vec![];
        apply(&mut l, parse(&wire(&[(13, 1, "Play", 0)])), true, |_| None);
        l[0].of_strip = Some(1);
        assert!(!dress(&mut l, &[picture(1)]) && l[0].image.is_none(), "no such picture");
        assert!(dress(&mut l, &[picture(1), picture(2)]) && l[0].image == Some(picture(2)));
        assert!(!dress(&mut l, &[picture(1), picture(2)]));
        apply(&mut l, parse(&wire(&[(2, 1, "", 0)])), false, |_| None);
        assert_eq!(l[0].of_strip, None, "one of its own takes its place");
    }
    #[test]
    fn how_far_it_is() {
        let mut t = Told::default();
        assert!(t.hear(VALUE, 0x4000) && t.look() == Some(Progress { done: Some(0.25), how: How::Runs }));
        assert!(!t.hear(VALUE, 0x4001), "nobody sees that");
        assert!(t.hear(STATE, 4) && t.hear(VALUE, FULL));
        assert_eq!(t.look(), Some(Progress { done: Some(1.0), how: How::Failed }), "it stays red");
        assert!(t.hear(STATE, 1) && t.look() == Some(Progress { done: None, how: How::Runs }));
        assert!(t.hear(STATE, 0) && t.look().is_none() && !t.hear(STATE, 0));
    }
    #[test]
    fn rubbish_is_refused() {
        assert!(parse(&[]).is_empty() && parse(&[9, 0]).is_empty());
        assert!(parse(&[255; 300]).is_empty());
        assert!(strip(&[]).is_empty() && strip(&[255; 40]).is_empty() && strip(b"\x04\0\0\0IL\x01\x01").is_empty());
        assert_eq!(parse(&vec![255; 4 + 20 * LONG]).len(), MOST);
    }
}
