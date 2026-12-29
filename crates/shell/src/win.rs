//! Windows and their messages. A window procedure only writes down what happened; the program
//! reads it later, so nothing is ever called back in the middle of something else.
use bardeck_platform::util::{hwnd, id};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::*;
use windows::Win32::System::RemoteDesktop::*;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Right,
    Middle,
}

/// What happened, in the order it happened. The first number is the window, points are its pixels.
#[derive(Clone, Debug, PartialEq)]
pub enum Ev {
    Move(isize, i32, i32),
    Leave(isize),
    Press(isize, Button, i32, i32),
    Release(isize, Button, i32, i32),
    /// The mouse was taken away in the middle of a drag.
    Lost,
    Wheel(isize, i32, i32, i32),
    Key(u16),
    Char(char),
    Active(isize, bool),
    /// The window with a frame was closed by its cross, or moved or sized.
    Close(isize),
    Sized(isize),
    /// The shell hook: code and window.
    Shell(u32, isize),
    Clipboard,
    Settings(u32),
    Display,
    /// Woke up from sleep.
    Resumed,
    /// The screen went on or off, or the session was locked or unlocked.
    Visible(bool),
    Power,
    Explorer,
    /// Explorer reported that appbar positions changed (`ABN_POSCHANGED`).
    Strip,
    /// The session ends; keep what must be kept.
    Ending,
    /// Another instance was started with this request.
    Call(Call),
    /// Files or text dragged over a window; `None` when it leaves.
    Drag(isize, Option<(i32, i32)>),
    Drop(isize, Vec<String>, Option<String>),
    /// A screen reader or another tool wants something from the place with this number.
    Ask(isize, usize, crate::uia::Ask),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Call {
    Show = 1,
    Quit = 2,
}

thread_local! {
    static QUEUE: RefCell<VecDeque<Ev>> = const { RefCell::new(VecDeque::new()) };
    static TEXT_CURSOR: Cell<bool> = const { Cell::new(false) };
    static HIGH: Cell<u16> = const { Cell::new(0) };
    static CALLED: Cell<bool> = const { Cell::new(false) };
    static WATCHED: Cell<isize> = const { Cell::new(0) };
    static IDS: Cell<[u32; 3]> = const { Cell::new([0; 3]) };
    /// Windows itself reads the messages while a frame is dragged or its menu is open.
    static HELD: Cell<bool> = const { Cell::new(false) };
}

pub const WAKE: u32 = WM_APP + 1;
/// Callback of the reserved strips.
pub const STRIP: u32 = WM_APP + 2;

pub fn push(e: Ev) {
    QUEUE.with_borrow_mut(|q| {
        if let (Ev::Move(a, ..), Some(Ev::Move(b, ..))) = (&e, q.back()) {
            if a == b {
                q.pop_back();
            }
        }
        q.push_back(e);
    });
    // Many messages are sent, not posted, and `GetMessageW` handles those without returning. A
    // posted one makes it return, so that the event is not left until something else happens.
    if !CALLED.replace(true) {
        unsafe {
            let _ = PostThreadMessageW(GetCurrentThreadId(), WM_NULL, WPARAM(0), LPARAM(0));
        }
    }
}
pub fn next() -> Option<Ev> {
    let e = QUEUE.with_borrow_mut(|q| q.pop_front());
    if e.is_none() {
        CALLED.set(false);
    }
    e
}
/// The pointer over text: a text cursor.
pub fn text_cursor(on: bool) {
    if TEXT_CURSOR.replace(on) != on {
        unsafe {
            if let Ok(c) = LoadCursorW(None, if on { IDC_IBEAM } else { IDC_ARROW }) {
                SetCursor(Some(c));
            }
        }
    }
}

fn call_message() -> u32 {
    unsafe { RegisterWindowMessageW(w!("BarDeckShellCall")) }
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        let me = id(h);
        let (x, y) = ((l.0 & 0xffff) as i16 as i32, (l.0 >> 16 & 0xffff) as i16 as i32);
        let [shell, explorer, call] = IDS.get();
        match m {
            WM_MOUSEMOVE => {
                if WATCHED.replace(me) != me {
                    let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
                    let _ = TrackMouseEvent(&mut t);
                }
                push(Ev::Move(me, x, y));
            }
            // WM_MOUSELEAVE
            0x02A3 => {
                WATCHED.set(0);
                push(Ev::Leave(me));
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => push(Ev::Press(me, Button::Left, x, y)),
            // Two quick ones are two clicks for whatever has a menu.
            WM_RBUTTONDOWN | WM_RBUTTONDBLCLK => push(Ev::Press(me, Button::Right, x, y)),
            WM_MBUTTONDOWN | WM_MBUTTONDBLCLK => push(Ev::Press(me, Button::Middle, x, y)),
            WM_LBUTTONUP => push(Ev::Release(me, Button::Left, x, y)),
            WM_RBUTTONUP => push(Ev::Release(me, Button::Right, x, y)),
            WM_MBUTTONUP => push(Ev::Release(me, Button::Middle, x, y)),
            WM_CAPTURECHANGED => push(Ev::Lost),
            WM_MOUSEWHEEL => {
                let mut p = POINT { x, y };
                let _ = ScreenToClient(h, &mut p);
                push(Ev::Wheel(me, (w.0 >> 16) as i16 as i32, p.x, p.y));
            }
            WM_SETCURSOR => {
                if let Ok(c) = LoadCursorW(None, if TEXT_CURSOR.get() { IDC_IBEAM } else { IDC_ARROW }) {
                    SetCursor(Some(c));
                }
                return LRESULT(1);
            }
            WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                push(Ev::Key(w.0 as u16));
                // Alt+F4 must reach nobody, F10 must not open a menu.
                if m == WM_KEYDOWN {
                    return LRESULT(0);
                }
            }
            WM_SYSCOMMAND | WM_CLOSE => return LRESULT(0),
            WM_CHAR => {
                let u = w.0 as u16;
                if (0xD800..0xDC00).contains(&u) {
                    HIGH.set(u);
                } else {
                    let pair = [HIGH.take(), u];
                    let s = if (0xDC00..0xE000).contains(&u) { &pair[..] } else { &pair[1..] };
                    if let Some(Ok(c)) = char::decode_utf16(s.iter().copied()).next() {
                        push(Ev::Char(c));
                    }
                }
            }
            WM_ACTIVATE => {
                push(Ev::Active(me, w.0 & 0xffff != WA_INACTIVE as usize));
                // This is what gives the window the keyboard.
                return DefWindowProcW(h, m, w, l);
            }
            WM_CLIPBOARDUPDATE => push(Ev::Clipboard),
            WM_SETTINGCHANGE => push(Ev::Settings(w.0 as u32)),
            WM_DISPLAYCHANGE | WM_DPICHANGED => push(Ev::Display),
            WM_POWERBROADCAST => match w.0 as u32 {
                PBT_APMRESUMEAUTOMATIC => push(Ev::Resumed),
                PBT_POWERSETTINGCHANGE => {
                    let s = &*(l.0 as *const POWERBROADCAST_SETTING);
                    if s.PowerSetting == windows::Win32::System::SystemServices::GUID_CONSOLE_DISPLAY_STATE {
                        push(Ev::Visible(s.Data[0] != 0));
                    }
                }
                _ => push(Ev::Power),
            },
            WM_WTSSESSION_CHANGE => match w.0 as u32 {
                WTS_SESSION_LOCK => push(Ev::Visible(false)),
                WTS_SESSION_UNLOCK => push(Ev::Visible(true)),
                _ => {}
            },
            WM_QUERYENDSESSION => {
                push(Ev::Ending);
                return LRESULT(1);
            }
            // Nothing to give back: see `taskbar::session_ends`.
            WM_ENDSESSION => {}
            WM_GETOBJECT => {
                if let Some(r) = crate::uia::answer(h, w, l) {
                    return r;
                }
                return DefWindowProcW(h, m, w, l);
            }
            // ABN_POSCHANGED (1): Explorer recalculated the work area; check our strip.
            // ABN_FULLSCREENAPP (2) and friends: look at the windows again.
            STRIP if w.0 == 1 => push(Ev::Strip),
            STRIP => push(Ev::Shell(4, 0)),
            _ if m == shell && shell != 0 => push(Ev::Shell(w.0 as u32, l.0)),
            _ if m == explorer && explorer != 0 => push(Ev::Explorer),
            _ if m == call && call != 0 => push(Ev::Call(if w.0 == Call::Quit as usize { Call::Quit } else { Call::Show })),
            _ => return DefWindowProcW(h, m, w, l),
        }
        LRESULT(0)
    }
}

/// The least size of its inside, in units of the interface at normal size.
pub const LEAST: (f32, f32) = (720.0, 560.0);
const BEAT: usize = 2;

/// A window with a frame, as any program has. Everything inside it works as on the bar.
unsafe extern "system" fn frame_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        let hold = |on: bool| {
            HELD.set(on);
            if on {
                SetTimer(Some(h), BEAT, 15, None);
            } else {
                let _ = KillTimer(Some(h), BEAT);
            }
        };
        match m {
            WM_CLOSE => push(Ev::Close(id(h))),
            WM_SIZE | WM_MOVE => {
                push(Ev::Sized(id(h)));
                if HELD.get() {
                    crate::app::meanwhile();
                }
            }
            // The bar goes on living, and the page follows the frame.
            WM_ENTERSIZEMOVE | WM_ENTERMENULOOP => hold(true),
            WM_EXITSIZEMOVE | WM_EXITMENULOOP => hold(false),
            WM_TIMER if w.0 == BEAT => crate::app::meanwhile(),
            WM_GETMINMAXINFO => {
                let i = &mut *(l.0 as *mut MINMAXINFO);
                let (w, h) = outside(LEAST, dpi(h));
                i.ptMinTrackSize = POINT { x: w, y: h };
            }
            WM_DPICHANGED => {
                let r = &*(l.0 as *const RECT);
                let _ = SetWindowPos(h, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
                push(Ev::Sized(id(h)));
            }
            WM_ERASEBKGND => return LRESULT(1),
            WM_SETCURSOR if l.0 as u32 & 0xffff != HTCLIENT => return DefWindowProcW(h, m, w, l),
            WM_MOUSEACTIVATE | WM_SYSCOMMAND => return DefWindowProcW(h, m, w, l),
            WM_SYSKEYDOWN if w.0 != VK_F10.0 as usize => return DefWindowProcW(h, m, w, l),
            _ => return proc(h, m, w, l),
        }
        LRESULT(0)
    }
}
fn dpi(h: HWND) -> u32 {
    unsafe { windows::Win32::UI::HiDpi::GetDpiForWindow(h) }.max(96)
}
/// The whole window around an inside of this size.
fn outside(inside: (f32, f32), dpi: u32) -> (i32, i32) {
    let k = dpi as f32 / 96.0;
    let mut r = RECT { left: 0, top: 0, right: (inside.0 * k) as i32, bottom: (inside.1 * k) as i32 };
    let _ = unsafe { windows::Win32::UI::HiDpi::AdjustWindowRectExForDpi(&mut r, WS_OVERLAPPEDWINDOW, false, WS_EX_APPWINDOW, dpi) };
    (r.right - r.left, r.bottom - r.top)
}
/// A window with a frame in the middle of a part of the desktop (`left, top, width, height`), not shown yet.
pub fn framed(title: &str, inside: (f32, f32), room: (i32, i32, i32, i32), scale: f32) -> Result<isize> {
    unsafe {
        let hi = GetModuleHandleW(None)?;
        let (w, h) = outside(inside, (scale * 96.0) as u32);
        let (w, h) = (w.min(room.2), h.min(room.3));
        let (x, y) = (room.0 + (room.2 - w) / 2, room.1 + (room.3 - h) / 2);
        let win = CreateWindowExW(WS_EX_APPWINDOW | WS_EX_NOREDIRECTIONBITMAP, FRAME, &HSTRING::from(title), WS_OVERLAPPEDWINDOW, x, y, w, h, None, None, Some(hi.into()), None)?;
        Ok(id(win))
    }
}
/// The title bar in the colours of the page (`0xrrggbb`).
pub fn dress(h: isize, dark: bool, colour: u32) {
    use windows::Win32::Graphics::Dwm::*;
    let (dark, colour) = (BOOL(dark as i32), COLORREF((colour & 0xff) << 16 | colour & 0xff00 | colour >> 16 & 0xff));
    unsafe {
        let _ = DwmSetWindowAttribute(hwnd(h), DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as _, 4);
        let _ = DwmSetWindowAttribute(hwnd(h), DWMWA_CAPTION_COLOR, &colour as *const _ as _, 4);
    }
}
/// Its inside on the desktop (`left, top, width, height`) and its scale; `None` while it is minimised.
pub fn inside(h: isize) -> Option<(i32, i32, i32, i32, f32)> {
    unsafe {
        let (mut r, mut p) = (RECT::default(), POINT::default());
        GetClientRect(hwnd(h), &mut r).ok()?;
        let _ = ClientToScreen(hwnd(h), &mut p);
        (r.right > 0 && r.bottom > 0 && !IsIconic(hwnd(h)).as_bool()).then(|| (p.x, p.y, r.right, r.bottom, dpi(hwnd(h)) as f32 / 96.0))
    }
}
pub fn minimised(h: isize) -> bool {
    unsafe { IsIconic(hwnd(h)).as_bool() }
}
/// Bring it up, from wherever it is.
pub fn present(h: isize, take: bool) {
    unsafe {
        let how = if IsIconic(hwnd(h)).as_bool() { SW_RESTORE } else { SW_SHOW };
        let _ = ShowWindow(hwnd(h), if take { how } else { SW_SHOWNOACTIVATE });
    }
    if take {
        focus(h);
    }
}

const FRAME: PCWSTR = w!("BarDeckWindow");
pub const CLASS: PCWSTR = w!("BarDeckShell");
const HOST: PCWSTR = w!("BarDeckShellHost");
const DESK: PCWSTR = w!("BarDeckDesk");

unsafe extern "system" fn low_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if m == WM_WINDOWPOSCHANGING {
            let p = &mut *(l.0 as *mut WINDOWPOS);
            // Also when only shown or moved, which would leave it where it is.
            p.hwndInsertAfter = HWND_BOTTOM;
            p.flags &= !SWP_NOZORDER;
            return LRESULT(0);
        }
        proc(h, m, w, l)
    }
}

pub fn register() -> Result<()> {
    unsafe {
        let hi = GetModuleHandleW(None)?;
        IDS.set([RegisterWindowMessageW(w!("SHELLHOOK")), RegisterWindowMessageW(w!("TaskbarCreated")), call_message()]);
        for (name, proc) in [(CLASS, proc as unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT), (HOST, proc), (DESK, low_proc), (FRAME, frame_proc)] {
            // The first icon of the program; Windows picks the sizes.
            let icon = if name == FRAME { LoadIconW(Some(hi.into()), PCWSTR(1 as _)).unwrap_or_default() } else { HICON::default() };
            let wc = WNDCLASSW { style: CS_DBLCLKS, lpfnWndProc: Some(proc), hInstance: hi.into(), lpszClassName: name, hCursor: LoadCursorW(None, IDC_ARROW)?, hIcon: icon, ..Default::default() };
            if RegisterClassW(&wc) == 0 {
                return Err(Error::from_thread());
            }
        }
        Ok(())
    }
}

/// Instances with different data are different programs.
fn home() -> HSTRING {
    bardeck_platform::util::data_dir().as_os_str().into()
}
/// The window that hears about the system. Never shown.
pub fn host() -> Result<isize> {
    unsafe {
        let hi = GetModuleHandleW(None)?;
        let h = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, HOST, &home(), WS_POPUP, 0, 0, 0, 0, None, None, Some(hi.into()), None)?;
        let _ = RegisterShellHookWindow(h);
        let _ = RegisterPowerSettingNotification(h.into(), &windows::Win32::System::SystemServices::GUID_CONSOLE_DISPLAY_STATE, DEVICE_NOTIFY_WINDOW_HANDLE);
        let _ = WTSRegisterSessionNotification(h, NOTIFY_FOR_THIS_SESSION);
        // Another instance may run without our rights, or with more.
        let _ = ChangeWindowMessageFilterEx(h, call_message(), MSGFLT_ALLOW, None);
        bardeck_platform::clipboard::watch(id(h));
        Ok(id(h))
    }
}

/// What is behind it may shine through. It does not show up in Win+Tab, and "show desktop" leaves it alone.
fn glassy(h: HWND) {
    use windows::Win32::Graphics::Dwm::*;
    let on = BOOL(1);
    for a in [DWMWA_USE_HOSTBACKDROPBRUSH, DWMWA_EXCLUDED_FROM_PEEK] {
        let _ = unsafe { DwmSetWindowAttribute(h, a, &on as *const _ as _, 4) };
    }
}

const COMMON: WINDOW_EX_STYLE = WINDOW_EX_STYLE(WS_EX_NOREDIRECTIONBITMAP.0 | WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0 | WS_EX_TOPMOST.0);

fn ours(h: HWND) {
    glassy(h);
    // They cover the whole screen, but are not a program in full screen. Without this mark Windows takes them for one,
    // turns on "do not disturb" by itself, and notifications arrive without a sound.
    let _ = unsafe { SetPropW(h, w!("NonRudeHWND"), Some(HANDLE(1 as _))) };
}
/// A window that shows things and lets every click through.
pub fn pane(x: i32, y: i32, w: i32, h: i32) -> Result<isize> {
    unsafe {
        let hi = GetModuleHandleW(None)?;
        let show = CreateWindowExW(COMMON | WS_EX_TRANSPARENT | WS_EX_LAYERED, CLASS, w!(""), WS_POPUP, x, y, w, h, None, None, Some(hi.into()), None)?;
        let _ = SetLayeredWindowAttributes(show, COLORREF(0), 255, LWA_ALPHA);
        ours(show);
        Ok(id(show))
    }
}
/// A pair of windows covering one screen: one that shows things and lets every click through,
/// and one that is invisible and takes the clicks, but only where something is shown.
pub fn pair(x: i32, y: i32, w: i32, h: i32) -> Result<(isize, isize)> {
    unsafe {
        let hi = GetModuleHandleW(None)?;
        let show = pane(x, y, w, h)?;
        let input = CreateWindowExW(COMMON, CLASS, &HSTRING::from(bardeck_core::APP), WS_POPUP, x, y, w, h, None, None, Some(hi.into()), None).inspect_err(|_| destroy(show))?;
        SetWindowRgn(input, Some(CreateRectRgn(0, 0, 0, 0)), false);
        ours(input);
        Ok((show, id(input)))
    }
}
/// A window that stays below all others and takes clicks without coming forward.
pub fn low(at: (i32, i32), size: (i32, i32), name: &str) -> Result<isize> {
    unsafe {
        let hi = GetModuleHandleW(None)?;
        let style = WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        let h = CreateWindowExW(style, DESK, &HSTRING::from(name), WS_POPUP, at.0, at.1, size.0, size.1, None, None, Some(hi.into()), None)?;
        glassy(h);
        Ok(id(h))
    }
}
pub fn place(h: isize, at: (i32, i32)) {
    unsafe {
        let _ = SetWindowPos(hwnd(h), None, at.0, at.1, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    }
}
/// Let the window take clicks in these rounded boxes (`left, top, right, bottom, radius`) only.
pub fn region(input: isize, boxes: &[(i32, i32, i32, i32, i32)]) {
    unsafe {
        let all = CreateRectRgn(0, 0, 0, 0);
        for (l, t, r, b, q) in boxes {
            let one = CreateRoundRectRgn(*l, *t, *r + 1, *b + 1, *q * 2, *q * 2);
            CombineRgn(Some(all), Some(all), Some(one), RGN_OR);
            let _ = DeleteObject(one.into());
        }
        SetWindowRgn(hwnd(input), Some(all), false);
    }
}
pub fn visible(h: isize, on: bool) {
    unsafe {
        let _ = ShowWindow(hwnd(h), if on { SW_SHOWNOACTIVATE } else { SW_HIDE });
    }
}
pub fn raise(h: isize) {
    unsafe {
        let _ = SetWindowPos(hwnd(h), Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
    }
}
pub fn destroy(h: isize) {
    unsafe {
        let _ = DestroyWindow(hwnd(h));
    }
}
/// Make the thread that owns a window look at the list of events.
pub fn nudge(h: isize) {
    unsafe {
        let _ = PostMessageW(Some(hwnd(h)), WM_NULL, WPARAM(0), LPARAM(0));
    }
}
/// Does one of our windows hold the mouse?
pub fn captured() -> bool {
    unsafe { !GetCapture().is_invalid() }
}
pub fn capture(h: Option<isize>) {
    unsafe {
        match h {
            Some(h) => {
                SetCapture(hwnd(h));
            }
            None => {
                let _ = ReleaseCapture();
            }
        }
    }
}
/// Does somebody keep the pointer inside a part of the screen?
pub fn cursor_confined() -> bool {
    unsafe {
        let mut r = RECT::default();
        GetClipCursor(&mut r).is_ok() && (r.right - r.left < GetSystemMetrics(SM_CXVIRTUALSCREEN) || r.bottom - r.top < GetSystemMetrics(SM_CYVIRTUALSCREEN))
    }
}
pub fn release_cursor() {
    unsafe {
        let _ = ClipCursor(None);
        if let Ok(arrow) = LoadCursorW(None, IDC_ARROW) {
            SetCursor(Some(arrow));
        }
    }
}
/// Take the keyboard.
pub fn focus(h: isize) {
    unsafe {
        bardeck_platform::util::foreground(hwnd(h));
        let _ = SetFocus(Some(hwnd(h)));
    }
}
pub fn held(k: VIRTUAL_KEY) -> bool {
    unsafe { GetKeyState(k.0 as i32) < 0 }
}
/// Tell the input method where the caret is, so its window opens next to it.
pub fn caret(h: isize, x: i32, y: i32, height: i32) {
    use windows::Win32::UI::Input::Ime::*;
    unsafe {
        let c = ImmGetContext(hwnd(h));
        if !c.is_invalid() {
            let p = POINT { x, y };
            let _ = ImmSetCompositionWindow(c, &COMPOSITIONFORM { dwStyle: CFS_POINT, ptCurrentPos: p, rcArea: Default::default() });
            let _ = ImmSetCandidateWindow(c, &CANDIDATEFORM { dwIndex: 0, dwStyle: CFS_EXCLUDE, ptCurrentPos: p, rcArea: RECT { left: x, top: y, right: x + 1, bottom: y + height } });
            let _ = ImmReleaseContext(hwnd(h), c);
        }
    }
}

/// Whether an instance is running and has come far enough to be spoken to.
pub fn there() -> bool {
    unsafe { FindWindowW(HOST, &home()).is_ok() }
}
/// Send a request to the instance that is already running.
pub fn call(c: Call) -> Option<u32> {
    unsafe {
        let h = FindWindowW(HOST, &home()).ok()?;
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        PostMessageW(Some(h), call_message(), WPARAM(c as usize), LPARAM(0)).ok().map(|_| pid)
    }
}
