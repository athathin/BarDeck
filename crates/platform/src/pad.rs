//! Fingers on a precision touchpad, read whichever program has the keyboard. All of it runs on a thread of its
//! own, which is there only while an edge has something to do and sleeps until a finger moves.
use crate::Post;
use bardeck_core::pad::{Contact, Edges, Setup, Slide};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::mpsc::channel;
use std::sync::Mutex;
use std::thread::JoinHandle;
use windows::core::*;
use windows::Win32::Devices::HumanInterfaceDevice::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::UI::Input::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const GENERIC: u16 = 0x01;
const X: u16 = 0x30;
const Y: u16 = 0x31;
const DIGITIZER: u16 = 0x0D;
const TOUCHPAD: u16 = 0x05;
const TIP: u16 = 0x42;
const CONFIDENCE: u16 = 0x47;
const ID: u16 = 0x51;
const COUNT: u16 = 0x54;
const BUTTONS: u16 = 0x09;

/// One place in a report that a finger can have.
struct Finger {
    link: u16,
    x: (i32, i32),
    y: (i32, i32),
    id: bool,
    confidence: bool,
}
struct Device {
    /// What Windows knows about its reports; words, so that it is aligned.
    data: Vec<u64>,
    fingers: Vec<Finger>,
    count: Option<u16>,
    aspect: f32,
}

impl Device {
    fn parsed(&self) -> PHIDP_PREPARSED_DATA {
        PHIDP_PREPARSED_DATA(self.data.as_ptr() as isize)
    }
    fn open(h: HANDLE) -> Option<Device> {
        unsafe {
            let mut size = 0;
            GetRawInputDeviceInfoW(Some(h), RIDI_PREPARSEDDATA, None, &mut size);
            if size == 0 {
                return None;
            }
            let mut data = vec![0u64; (size as usize).div_ceil(8)];
            if GetRawInputDeviceInfoW(Some(h), RIDI_PREPARSEDDATA, Some(data.as_mut_ptr() as _), &mut size) == u32::MAX {
                return None;
            }
            let mut d = Device { data, fingers: vec![], count: None, aspect: 0.0 };
            let mut caps = std::mem::zeroed::<HIDP_CAPS>();
            HidP_GetCaps(d.parsed(), &mut caps).ok().ok()?;
            let (mut n, mut k) = (caps.NumberInputValueCaps, caps.NumberInputButtonCaps);
            let mut values = vec![HIDP_VALUE_CAPS::default(); n as usize];
            let mut buttons = vec![HIDP_BUTTON_CAPS::default(); k as usize];
            if n == 0 || HidP_GetValueCaps(HidP_Input, values.as_mut_ptr(), &mut n, d.parsed()).is_err() {
                return None;
            }
            if k > 0 && HidP_GetButtonCaps(HidP_Input, buttons.as_mut_ptr(), &mut k, d.parsed()).is_err() {
                k = 0;
            }
            values.truncate(n as usize);
            buttons.truncate(k as usize);
            // The single usage lies where the first of a range does.
            let find = |link: u16, page: u16, usage: u16| values.iter().find(|v| v.LinkCollection == link && v.UsagePage == page && v.Anonymous.NotRange.Usage == usage);
            d.count = values.iter().find(|v| v.UsagePage == DIGITIZER && v.Anonymous.NotRange.Usage == COUNT).map(|v| v.LinkCollection);
            let mut links: Vec<u16> = values.iter().map(|v| v.LinkCollection).collect();
            links.sort_unstable();
            links.dedup();
            for link in links {
                let (Some(x), Some(y)) = (find(link, GENERIC, X), find(link, GENERIC, Y)) else { continue };
                let sure = buttons.iter().any(|b| {
                    let (from, to) = (b.Anonymous.Range.UsageMin, if b.IsRange { b.Anonymous.Range.UsageMax } else { b.Anonymous.Range.UsageMin });
                    b.LinkCollection == link && b.UsagePage == DIGITIZER && (from..=to).contains(&CONFIDENCE)
                });
                if d.aspect == 0.0 {
                    let real = ((x.PhysicalMax - x.PhysicalMin) as f32, (y.PhysicalMax - y.PhysicalMin) as f32);
                    let (w, h) = if real.0 > 0.0 && real.1 > 0.0 { real } else { ((x.LogicalMax - x.LogicalMin) as f32, (y.LogicalMax - y.LogicalMin) as f32) };
                    d.aspect = if w > 0.0 && h > 0.0 { w / h } else { 1.6 };
                }
                d.fingers.push(Finger { link, x: (x.LogicalMin, x.LogicalMax), y: (y.LogicalMin, y.LogicalMax), id: find(link, DIGITIZER, ID).is_some(), confidence: sure });
            }
            (!d.fingers.is_empty()).then_some(d)
        }
    }
    fn value(&self, page: u16, link: u16, usage: u16, report: &[u8]) -> Option<u32> {
        let mut v = 0;
        unsafe { HidP_GetUsageValue(HidP_Input, page, Some(link), usage, &mut v, self.parsed(), report) }.is_ok().then_some(v)
    }
}

/// Where a finger is between the ends of its range, 0–1.
fn part(v: u32, (from, to): (i32, i32)) -> f32 {
    ((v as i32).saturating_sub(from) as f32 / to.saturating_sub(from).max(1) as f32).clamp(0.0, 1.0)
}

#[derive(Default)]
struct Reader {
    /// `None` for one that cannot be read, so that it is not asked again.
    devices: HashMap<isize, Option<Device>>,
    /// More fingers than fit into one report come in several; only the first of them says how many there are.
    frame: Vec<Option<Contact>>,
    expected: usize,
    edges: Edges,
    post: Option<Post<Slide>>,
    /// The pointer when the finger landed.
    pointer: Option<POINT>,
    hook: Option<HHOOK>,
    window: HWND,
    /// The touchpad itself was pressed down since the finger landed, which is a click and no tap.
    pressed: bool,
}

/// What the hook swallows now.
#[derive(Clone, Copy, Default)]
struct Swallow {
    moves: bool,
    /// The click that Windows makes of a tap, until then.
    click: u64,
    /// It was pressed, and the release goes with it.
    release: bool,
}
/// How long after a tap its click may come, in milliseconds.
const CLICK: u32 = 400;

impl Reader {
    fn input(&mut self, l: LPARAM) {
        unsafe {
            let (raw, head) = (HRAWINPUT(l.0 as _), size_of::<RAWINPUTHEADER>());
            let mut size = 0;
            GetRawInputData(raw, RID_INPUT, None, &mut size, head as u32);
            if (size as usize) < head + 8 {
                return;
            }
            let mut buf = vec![0u64; (size as usize).div_ceil(8)];
            if GetRawInputData(raw, RID_INPUT, Some(buf.as_mut_ptr() as _), &mut size, head as u32) != size {
                return;
            }
            let h = *(buf.as_ptr() as *const RAWINPUTHEADER);
            if h.dwType != RIM_TYPEHID.0 {
                return;
            }
            let bytes = std::slice::from_raw_parts_mut(buf.as_mut_ptr() as *mut u8, size as usize);
            let (sizes, reports) = bytes[head..].split_at_mut(8);
            let long = u32::from_le_bytes([sizes[0], sizes[1], sizes[2], sizes[3]]) as usize;
            let many = u32::from_le_bytes([sizes[4], sizes[5], sizes[6], sizes[7]]) as usize;
            if long == 0 {
                return;
            }
            let key = h.hDevice.0 as isize;
            // Taken out meanwhile: reading a frame needs the rest of us.
            let Some(d) = self.devices.remove(&key).unwrap_or_else(|| Device::open(h.hDevice)) else {
                self.devices.insert(key, None);
                return;
            };
            for r in reports.chunks_exact_mut(long).take(many) {
                self.report(&d, r);
            }
            self.devices.insert(key, Some(d));
        }
    }
    fn report(&mut self, d: &Device, report: &mut [u8]) {
        let count = match d.count {
            Some(link) => d.value(DIGITIZER, link, COUNT, report).unwrap_or(0) as usize,
            None => d.fingers.len(),
        };
        if count > 0 {
            self.frame.clear();
            self.expected = count;
        }
        let (mut down, mut n) = ([0u16; 4], 4u32);
        let read = unsafe { HidP_GetUsages(HidP_Input, BUTTONS, None, down.as_mut_ptr(), &mut n, d.parsed(), report) };
        self.pressed = read.is_ok() && n > 0 || self.pressed && !self.edges.idle();
        for f in &d.fingers {
            if self.frame.len() >= self.expected {
                break;
            }
            let (mut usages, mut n) = ([0u16; 16], 16u32);
            if unsafe { HidP_GetUsages(HidP_Input, DIGITIZER, Some(f.link), usages.as_mut_ptr(), &mut n, d.parsed(), report) }.is_err() {
                n = 0;
            }
            let on = |u| usages[..(n as usize).min(16)].contains(&u);
            let (Some(x), Some(y)) = (d.value(GENERIC, f.link, X, report), d.value(GENERIC, f.link, Y, report)) else { continue };
            let id = if f.id { d.value(DIGITIZER, f.link, ID, report).unwrap_or(0) } else { 0 };
            // One that was lifted is told once more, without touching.
            let there = on(TIP) && (!f.confidence || on(CONFIDENCE));
            self.frame.push(there.then(|| Contact { id, x: part(x, f.x), y: part(y, f.y) }));
        }
        if self.expected > 0 && self.frame.len() >= self.expected {
            let fingers: Vec<Contact> = self.frame.drain(..).flatten().collect();
            self.expected = 0;
            self.fingers(&fingers, d.aspect);
        }
    }
    fn fingers(&mut self, fingers: &[Contact], aspect: f32) {
        let Some(setup) = *SETUP.lock().unwrap() else { return };
        let (idle, was_top, was_swiping) = (self.edges.idle(), self.edges.on_top(), self.edges.swiping());
        let mut slide = self.edges.next(fingers, &setup, aspect, unsafe { GetTickCount64() });
        if self.pressed && slide == Some(Slide::Tap) {
            slide = None;
        }
        let (top, swiping) = (self.edges.on_top(), self.edges.swiping());
        if idle && !self.edges.idle() {
            let mut p = POINT::default();
            self.pointer = unsafe { GetCursorPos(&mut p) }.is_ok().then_some(p);
        }
        match slide {
            Some(Slide::Start(_)) if setup.hold => self.hold(),
            Some(Slide::End) => self.free(),
            Some(Slide::Tap) => self.no_click(),
            _ if swiping && !was_swiping && setup.hold => self.hold(),
            // Ready before the finger lifts: the click may be faster than the news of it.
            _ if top && !was_top => self.watch(),
            _ if was_top && !top || was_swiping && !swiping => self.free(),
            _ => {}
        }
        if let (Some(s), Some(post)) = (slide, &self.post) {
            post(s);
        }
    }
    /// Keep the pointer where it was when the finger landed. The hook is there only during a slide.
    fn hold(&mut self) {
        unsafe {
            if let Some(p) = self.pointer.take() {
                let _ = SetCursorPos(p.x, p.y);
            }
        }
        self.watch();
        SWALLOW.set(Swallow { moves: true, ..Default::default() });
    }
    fn watch(&mut self) {
        if self.hook.is_none() {
            self.hook = unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(still), GetModuleHandleW(None).ok().map(|m| m.into()), 0) }.ok();
        }
    }
    /// A tap was for the music, and not for what is under the pointer.
    fn no_click(&mut self) {
        self.watch();
        unsafe {
            SWALLOW.set(Swallow { click: GetTickCount64() + CLICK as u64, ..Default::default() });
            SetTimer(Some(self.window), 1, CLICK, None);
        }
    }
    fn free(&mut self) {
        SWALLOW.take();
        if let Some(h) = self.hook.take() {
            unsafe {
                let _ = UnhookWindowsHookEx(h);
            }
        }
    }
}
impl Drop for Reader {
    fn drop(&mut self) {
        self.free();
    }
}

/// Swallows what the touchpad moves; what programs move goes on.
unsafe extern "system" fn still(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if code >= 0 && (*(l.0 as *const MSLLHOOKSTRUCT)).flags & LLMHF_INJECTED == 0 {
            let m = w.0 as u32;
            if m == WM_LBUTTONDOWN {
                // That the finger has lifted may still be waiting to be read.
                let mut i = MSG::default();
                while PeekMessageW(&mut i, None, WM_INPUT, WM_INPUT, PM_REMOVE).as_bool() {
                    DispatchMessageW(&i);
                }
            }
            let s = SWALLOW.get();
            let eat = match m {
                WM_MOUSEMOVE => s.moves,
                WM_LBUTTONDOWN if GetTickCount64() < s.click => {
                    SWALLOW.set(Swallow { release: true, ..s });
                    true
                }
                WM_LBUTTONUP if s.release => {
                    SWALLOW.set(Swallow { release: false, ..s });
                    true
                }
                _ => false,
            };
            if eat {
                return LRESULT(1);
            }
        }
        CallNextHookEx(None, code, w, l)
    }
}

thread_local! {
    static READER: RefCell<Reader> = RefCell::default();
    static SWALLOW: Cell<Swallow> = const { Cell::new(Swallow { moves: false, click: 0, release: false }) };
}
static SETUP: Mutex<Option<Setup>> = Mutex::new(None);
static THREAD: Mutex<Option<(isize, JoinHandle<()>)>> = Mutex::new(None);

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_INPUT => READER.with(|r| {
            if let Ok(mut r) = r.try_borrow_mut() {
                r.input(l);
            }
        }),
        // GIDC_REMOVAL: forget it, and whatever it was in the middle of.
        WM_INPUT_DEVICE_CHANGE if w.0 == 2 => READER.with(|r| {
            if let Ok(mut r) = r.try_borrow_mut() {
                if r.devices.remove(&l.0).is_some() {
                    r.fingers(&[], 1.6);
                }
            }
        }),
        // Long enough after a tap: nothing is left to swallow, unless its button is still down or a finger is back.
        WM_TIMER => READER.with(|r| {
            if let Ok(mut r) = r.try_borrow_mut() {
                let s = SWALLOW.get();
                if !s.release {
                    unsafe {
                        let _ = KillTimer(Some(h), 1);
                    }
                    if r.edges.idle() && !s.moves {
                        r.free();
                    }
                }
            }
        }),
        WM_CLOSE => unsafe { PostQuitMessage(0) },
        _ => {}
    }
    unsafe { DefWindowProcW(h, if m == WM_CLOSE { WM_NULL } else { m }, w, l) }
}

fn register(flags: RAWINPUTDEVICE_FLAGS, to: HWND) -> Result<()> {
    unsafe { RegisterRawInputDevices(&[RAWINPUTDEVICE { usUsagePage: DIGITIZER, usUsage: TOUCHPAD, dwFlags: flags, hwndTarget: to }], size_of::<RAWINPUTDEVICE>() as u32) }
}
fn window() -> Result<HWND> {
    unsafe {
        let hi = GetModuleHandleW(None)?;
        let class = w!("BarDeckTouchpad");
        // It stays registered when the thread was there before.
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: hi.into(), lpszClassName: class, ..Default::default() });
        let h = CreateWindowExW(Default::default(), class, w!(""), Default::default(), 0, 0, 0, 0, Some(HWND_MESSAGE), None, Some(hi.into()), None)?;
        register(RIDEV_INPUTSINK | RIDEV_DEVNOTIFY, h).inspect_err(|_| {
            let _ = DestroyWindow(h);
        })?;
        Ok(h)
    }
}

/// Listen to the edges like this from now on, or not at all.
pub fn listen(setup: Option<Setup>, post: Post<Slide>) {
    *SETUP.lock().unwrap() = setup;
    let mut thread = THREAD.lock().unwrap();
    if setup.is_none() {
        if let Some((h, t)) = thread.take() {
            unsafe {
                let _ = PostMessageW(Some(crate::util::hwnd(h)), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
            // The next one may only come when this one has let go of the touchpad.
            let _ = t.join();
        }
        return;
    }
    if thread.is_some() {
        return;
    }
    let (tx, rx) = channel();
    let run = move || unsafe {
        let h = window();
        let _ = tx.send(h.as_ref().ok().map(|h| crate::util::id(*h)));
        let Ok(h) = h else { return };
        READER.with_borrow_mut(|r| (r.post, r.window) = (Some(post), h));
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            DispatchMessageW(&m);
        }
        let _ = register(RIDEV_REMOVE, HWND::default());
        READER.with_borrow_mut(|r| {
            r.fingers(&[], 1.6);
            r.free();
        });
        let _ = DestroyWindow(h);
    };
    if let Ok(t) = std::thread::Builder::new().name("touchpad".into()).stack_size(256 * 1024).spawn(run) {
        if let Ok(Some(h)) = rx.recv() {
            *thread = Some((h, t));
        }
    }
}

/// Is there a touchpad whose fingers can be read?
pub fn there() -> bool {
    unsafe {
        let (mut n, size) = (0, size_of::<RAWINPUTDEVICELIST>() as u32);
        GetRawInputDeviceList(None, &mut n, size);
        let mut list = vec![RAWINPUTDEVICELIST::default(); n as usize];
        let n = GetRawInputDeviceList(Some(list.as_mut_ptr()), &mut n, size);
        if n == u32::MAX {
            return false;
        }
        list.truncate(n as usize);
        list.iter().filter(|d| d.dwType == RIM_TYPEHID).any(|d| {
            let mut i = RID_DEVICE_INFO { cbSize: size_of::<RID_DEVICE_INFO>() as u32, ..Default::default() };
            let mut size = i.cbSize;
            let r = GetRawInputDeviceInfoW(Some(d.hDevice), RIDI_DEVICEINFO, Some(&mut i as *mut _ as _), &mut size);
            r != u32::MAX && r != 0 && (i.Anonymous.hid.usUsagePage, i.Anonymous.hid.usUsage) == (DIGITIZER, TOUCHPAD)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn places_are_parts_of_the_range() {
        assert_eq!((part(100, (100, 300)), part(200, (100, 300)), part(900, (100, 300))), (0.0, 0.5, 1.0));
        assert_eq!(part(5, (7, 7)), 0.0);
    }
    #[test]
    fn it_can_be_switched_on_and_off_again() {
        let s = Setup { left: true, right: true, top: true, width: 0.1, start: 0.03, hold: true };
        for _ in 0..3 {
            listen(Some(s), std::sync::Arc::new(|_| {}));
            assert!(THREAD.lock().unwrap().is_some());
            listen(None, std::sync::Arc::new(|_| {}));
            assert!(THREAD.lock().unwrap().is_none());
        }
        println!("touchpad: {}", there());
    }
}
