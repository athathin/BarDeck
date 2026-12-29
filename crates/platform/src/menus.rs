//! The right-click menus of Windows and of the programs that belong to it, for showing them in our look. The real menu stays open, out of sight: it
//! has the keyboard, fills its second menus when they open, and does what is chosen. Only menus Windows itself draws
//! can be read, and one with a line that cannot be read is left as it is.
use crate::image::{from_hbitmap, Pixels};
use crate::util::{hwnd, id, process_path, text, thread};
use crate::wins::pid;
use crate::Post;
use crate::{clicks, commands};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::SeqCst};
use std::sync::mpsc::channel;
use std::sync::Mutex;
use windows::core::{BOOL, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::Xps::*;
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Lines of Windows itself on the desktop.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sign {
    View,
    Sort,
    Refresh,
    Paste,
    New,
    Display,
    Look,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Line {
    /// Empty for a line between others.
    pub label: String,
    /// The keys that do the same.
    pub keys: String,
    pub checked: bool,
    pub grey: bool,
    /// Opens another menu.
    pub more: bool,
    pub sign: Option<Sign>,
    /// What programs added to the menu of the desktop. It comes after what Windows has there.
    pub extra: bool,
    /// Not in the real menu: see `commands`.
    pub command: Option<u128>,
}
impl Line {
    fn new(words: &str, kind: MENU_ITEM_TYPE, state: MENU_ITEM_STATE, more: bool) -> Line {
        if kind.contains(MFT_SEPARATOR) {
            return Line::default();
        }
        let (label, keys) = words.split_once('\t').unwrap_or((words, ""));
        // Either of the two bits of `MFS_DISABLED` is enough. A single & marks the letter after it.
        let label = label.replace("&&", "\u{1}").replace('&', "").replace('\u{1}', "&");
        Line { label: label.trim().into(), keys: keys.trim().into(), checked: state.contains(MFS_CHECKED), grey: state.0 & MFS_DISABLED.0 != 0, more, ..Default::default() }
    }
}

#[derive(Debug)]
pub enum Event {
    /// A menu, or the second one of a line of the one before. `at`: where on the screens it belongs.
    Open { window: isize, level: usize, lines: Vec<Line>, at: (i32, i32) },
    /// The pictures in front of its lines, a moment later.
    Pictures(isize, Vec<(usize, Pixels)>),
    /// The keyboard is on that line.
    At(isize, usize),
    /// It has gone, and what it had opened with it.
    Closed(isize),
}
#[derive(Debug)]
enum Cmd {
    Choose(isize, usize),
    Open(isize, usize),
    /// Close what it has opened.
    Shut(isize),
    Dismiss(isize),
}

/// Longer ones would not fit on the screen.
const MOST: usize = 44;
const LOOK: u32 = WM_APP;
const GET_MENU: u32 = 0x1E1;
const OPEN_NEXT: u32 = 0x1E3;
const CLOSE_NEXT: u32 = 0x1E4;
const SELECT: u32 = 0x1E5;

static ON: AtomicBool = AtomicBool::new(false);
static THREAD: AtomicU32 = AtomicU32::new(0);
static CMDS: Mutex<Vec<Cmd>> = Mutex::new(vec![]);
/// The program whose tray icon was clicked, and until when a menu of it is expected.
static EXPECTED: AtomicU32 = AtomicU32::new(0);
static UNTIL: AtomicU64 = AtomicU64::new(0);

/// What is open, from the first menu on, and the window it belongs to.
struct Session {
    thread: u32,
    owner: HWND,
    open: Vec<isize>,
    keys: HWINEVENTHOOK,
    timer: usize,
}
thread_local! {
    static POST: RefCell<Option<Post<Event>>> = const { RefCell::new(None) };
    static SESSION: RefCell<Option<Session>> = const { RefCell::new(None) };
}

/// Whether menus are to be taken over from now on. For one thread only.
pub fn listen(on: bool, post: impl FnOnce() -> Post<Event>) {
    ON.store(on, SeqCst);
    if on && THREAD.load(SeqCst) == 0 {
        clicks::start();
        commands::refresh();
        let post = post();
        let (tx, rx) = channel();
        thread("menus", move || unsafe {
            let mut m = MSG::default();
            // From here on it has a queue.
            let _ = PeekMessageW(&mut m, None, 0, 0, PM_NOREMOVE);
            let _ = tx.send(GetCurrentThreadId());
            POST.set(Some(post));
            SetWinEventHook(EVENT_SYSTEM_MENUPOPUPSTART, EVENT_SYSTEM_MENUPOPUPEND, None, Some(hook), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
            while GetMessageW(&mut m, None, 0, 0).as_bool() {
                match m.message {
                    LOOK => {
                        let all = std::mem::take(&mut *CMDS.lock().unwrap());
                        all.into_iter().for_each(run);
                    }
                    // A program that ends does not say that its menu does.
                    WM_TIMER => {
                        let gone = SESSION.with_borrow(|s| s.as_ref().map(|s| s.open[0]).filter(|h| !IsWindow(Some(hwnd(*h))).as_bool()));
                        if let Some(h) = gone {
                            closed(h);
                        }
                    }
                    _ => {
                        DispatchMessageW(&m);
                    }
                }
            }
        });
        THREAD.store(rx.recv().unwrap_or(0), SeqCst);
    }
}
fn ask(c: Cmd) {
    CMDS.lock().unwrap().push(c);
    let _ = unsafe { PostThreadMessageW(THREAD.load(SeqCst), LOOK, WPARAM(0), LPARAM(0)) };
}
pub fn choose(menu: isize, line: usize) {
    ask(Cmd::Choose(menu, line));
}
pub fn open(menu: isize, line: usize) {
    ask(Cmd::Open(menu, line));
}
pub fn shut(menu: isize) {
    ask(Cmd::Shut(menu));
}
pub fn dismiss(menu: isize) {
    ask(Cmd::Dismiss(menu));
}
/// An icon of this program was clicked: the next menu is the one of the icon. Only a program of Windows is meant: many others
/// draw their menus themselves, and half of the icons in our look would be worse than none.
pub fn expect(program: u32) {
    if !process_path(program).is_some_and(|p| of_windows(&p, &std::env::var("SystemRoot").unwrap_or_default())) {
        EXPECTED.store(0, SeqCst);
        return;
    }
    UNTIL.store(unsafe { GetTickCount64() } + 3000, SeqCst);
    EXPECTED.store(program, SeqCst);
}

/// In the folder of Windows, or from the Store and by Microsoft: that is what the end of the name of such a folder says.
fn of_windows(exe: &str, windows: &str) -> bool {
    let (exe, windows) = (exe.to_lowercase(), windows.to_lowercase());
    let store = || exe.split_once("\\windowsapps\\").and_then(|p| p.1.split('\\').next()).is_some_and(|folder| folder.ends_with("__8wekyb3d8bbwe"));
    !windows.is_empty() && exe.strip_prefix(&windows).is_some_and(|rest| rest.starts_with('\\')) || store()
}

/// The menus and the like a program shows at the moment, whoever draws them.
pub fn popups(program: u32) -> Vec<isize> {
    unsafe extern "system" fn each(h: HWND, to: LPARAM) -> BOOL {
        unsafe {
            let (program, out) = &mut *(to.0 as *mut (u32, Vec<isize>));
            let style = WINDOW_STYLE(GetWindowLongW(h, GWL_STYLE) as u32);
            if pid(h) == *program && style.contains(WS_POPUP | WS_VISIBLE) && !style.contains(WS_CAPTION) {
                out.push(id(h));
            }
            true.into()
        }
    }
    let mut all = (program, vec![]);
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&mut all as *mut _ as isize)) };
    all.1
}
/// Close one of those, as a click beside it would.
pub fn close_popup(h: isize) {
    unsafe {
        let w = hwnd(h);
        if is_menu(w) {
            let _ = PostMessageW(Some(owner(w).0), WM_CANCELMODE, WPARAM(0), LPARAM(0));
        } else {
            let _ = PostMessageW(Some(w), WM_KEYDOWN, WPARAM(VK_ESCAPE.0 as usize), LPARAM(1));
            let _ = PostMessageW(Some(w), WM_KEYUP, WPARAM(VK_ESCAPE.0 as usize), LPARAM(0xC000_0001_u32 as i32 as isize));
        }
    }
}

fn post(e: Event) {
    POST.with_borrow(|p| {
        if let Some(p) = p {
            p(e);
        }
    });
}
fn class(h: HWND) -> String {
    let mut b = [0u16; 64];
    let n = unsafe { GetClassNameW(h, &mut b) }.max(0) as usize;
    String::from_utf16_lossy(&b[..n])
}
fn is_menu(h: HWND) -> bool {
    class(h) == "#32768"
}
fn send(h: isize, message: u32, w: usize) -> Option<isize> {
    let mut r = 0usize;
    let ok = unsafe { SendMessageTimeoutW(hwnd(h), message, WPARAM(w), LPARAM(0), SMTO_ABORTIFHUNG, 500, Some(&mut r)) };
    (ok.0 != 0).then_some(r as isize)
}
/// The window a menu belongs to, and whether it is one of the right button.
fn owner(menu: HWND) -> (HWND, bool) {
    let mut i = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
    unsafe {
        let ok = GetGUIThreadInfo(GetWindowThreadProcessId(menu, None), &mut i).is_ok();
        (i.hwndMenuOwner, ok && i.flags.contains(GUI_POPUPMENUMODE) && !i.flags.contains(GUI_SYSTEMMENUMODE))
    }
}

fn run(c: Cmd) {
    let known = |h: isize| SESSION.with_borrow(|s| s.as_ref().is_some_and(|s| s.open.contains(&h)));
    match c {
        Cmd::Choose(h, line) if known(h) => {
            send(h, CLOSE_NEXT, 0);
            if send(h, SELECT, line).is_some() {
                let _ = unsafe { PostMessageW(Some(hwnd(h)), WM_KEYDOWN, WPARAM(VK_RETURN.0 as usize), LPARAM(1)) };
            }
        }
        Cmd::Open(h, line) if known(h) => {
            send(h, CLOSE_NEXT, 0);
            send(h, SELECT, line);
            send(h, OPEN_NEXT, 0);
        }
        Cmd::Shut(h) if known(h) => {
            send(h, CLOSE_NEXT, 0);
        }
        Cmd::Dismiss(h) if known(h) => {
            let owner = SESSION.with_borrow(|s| s.as_ref().map(|s| s.owner));
            let _ = unsafe { PostMessageW(owner, WM_CANCELMODE, WPARAM(0), LPARAM(0)) };
        }
        _ => {}
    }
}

unsafe extern "system" fn hook(_: HWINEVENTHOOK, event: u32, h: HWND, object: i32, child: i32, _: u32, _: u32) {
    match event {
        EVENT_SYSTEM_MENUPOPUPSTART => opened(h),
        EVENT_SYSTEM_MENUPOPUPEND => closed(id(h)),
        EVENT_OBJECT_FOCUS if object == OBJID_CLIENT.0 && child > 0 && is_menu(h) => post(Event::At(id(h), child as usize - 1)),
        _ => {}
    }
}
fn opened(h: HWND) {
    if !is_menu(h) {
        return;
    }
    let thread = unsafe { GetWindowThreadProcessId(h, None) };
    let level = SESSION.with_borrow(|s| s.as_ref().filter(|s| s.thread == thread).map_or(0, |s| s.open.len()));
    let (owner, right) = owner(h);
    if level == 0 && !(ON.load(SeqCst) && right && wanted(h, owner)) {
        return;
    }
    let mut place = RECT::default();
    let _ = unsafe { GetWindowRect(h, &mut place) };
    let mut mouse = POINT::default();
    let _ = unsafe { GetCursorPos(&mut mouse) };
    let menu = HMENU(send(id(h), GET_MENU, 0).unwrap_or(0) as _);
    let Some((mut lines, ids)) = read(menu) else {
        // As Windows draws it. The menu it belongs to may be far outside the screen, so it does not know where to go.
        if level > 0 {
            let _ = unsafe { SetWindowPos(h, None, mouse.x, mouse.y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE) };
        }
        return;
    };
    if !veil(h) {
        return;
    }
    if level == 0 {
        if let Some(old) = SESSION.with_borrow(|s| s.as_ref().map(|s| s.open[0])) {
            closed(old);
        }
        unsafe {
            let keys = SetWinEventHook(EVENT_OBJECT_FOCUS, EVENT_OBJECT_FOCUS, None, Some(hook), 0, thread, WINEVENT_OUTOFCONTEXT);
            clicks::hold(true);
            SESSION.set(Some(Session { thread, owner, open: vec![id(h)], keys, timer: SetTimer(None, 0, 700, None) }));
        }
    } else {
        SESSION.with_borrow_mut(|s| s.as_mut().unwrap().open.push(id(h)));
    }
    let near = (place.left - 4..=place.right + 4).contains(&mouse.x) && (place.top - 4..=place.bottom + 4).contains(&mouse.y);
    let at = if near { (mouse.x, mouse.y) } else { (place.left, place.top) };
    let mut plain: Vec<bool> = lines.iter().map(|l| l.label.is_empty() || l.checked).collect();
    let mut found = vec![];
    if level == 0 && of_desktop(owner) {
        mark(&mut lines, &ids);
        plain.iter_mut().zip(&lines).for_each(|(p, l)| *p |= l.sign.is_some());
        if lines.iter().any(|l| l.sign.is_some()) {
            for c in commands::known() {
                if !lines.iter().any(|l| l.label == c.title) {
                    found.extend(c.picture.map(|p| (lines.len(), p)));
                    lines.push(Line { label: c.title, extra: true, command: Some(c.id), ..Default::default() });
                }
            }
            commands::refresh();
        }
        // The keyboard goes through them in the order Windows has them.
        if !near {
            lines.iter_mut().for_each(|l| l.extra = false);
        }
    }
    post(Event::Open { window: id(h), level, lines, at });
    found.extend(pictures(h, menu, &plain));
    if !found.is_empty() {
        post(Event::Pictures(id(h), found));
    }
    // Far away, or a click on its program where it was would still choose something.
    let _ = unsafe { SetWindowPos(h, None, -20_000, -20_000, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE) };
}
fn closed(h: isize) {
    let was = SESSION.with_borrow_mut(|s| {
        let at = s.as_ref()?.open.iter().position(|o| *o == h)?;
        s.as_mut()?.open.truncate(at);
        Some(if at == 0 { s.take() } else { None })
    });
    let Some(ended) = was else { return };
    if let Some(s) = ended {
        unsafe {
            let _ = UnhookWinEvent(s.keys);
            let _ = KillTimer(None, s.timer);
        }
        clicks::hold(false);
    }
    post(Event::Closed(h));
}

/// Of the desktop and of files, and the one of a tray icon that was just clicked.
fn wanted(menu: HWND, owner: HWND) -> bool {
    let program = pid(menu);
    if program != 0 && program == EXPECTED.load(SeqCst) && unsafe { GetTickCount64() } < UNTIL.load(SeqCst) {
        EXPECTED.store(0, SeqCst);
        return true;
    }
    of_desktop(owner) || root(owner) == "CabinetWClass"
}
fn root(h: HWND) -> String {
    class(unsafe { GetAncestor(h, GA_ROOT) })
}
fn of_desktop(owner: HWND) -> bool {
    matches!(root(owner).as_str(), "Progman" | "WorkerW")
}
/// Mark the lines of Windows in the menu of the desktop, and what programs added to it. Its own have the same numbers in every
/// language: these, and the separators around "New", after which only two settings follow. In any other menu nothing is marked.
fn mark(lines: &mut [Line], ids: &[u32]) {
    const FIXED: [(u32, Sign); 4] = [(0x7909, Sign::View), (0x7904, Sign::Sort), (0x7903, Sign::Refresh), (0x7902, Sign::Paste)];
    let place = |id| ids.iter().position(|i| *i == id);
    let (Some(_), Some(_), Some(new), Some(end)) = (place(FIXED[0].0), place(FIXED[2].0), place(0x7AFD), place(0x7AFE)) else { return };
    let settings = lines.len() == end + 3;
    for (i, l) in lines.iter_mut().enumerate().filter(|(_, l)| !l.label.is_empty()) {
        l.sign = match i {
            _ if i > end => settings.then(|| if i == end + 1 { Sign::Display } else { Sign::Look }),
            _ if i > new => Some(Sign::New).filter(|_| i == new + 1),
            _ => FIXED.iter().find(|f| f.0 == ids[i]).map(|f| f.1),
        };
        l.extra = i < new && l.sign.is_none();
    }
}
/// Make it transparent. Programs that run as administrator do not allow that.
fn veil(h: HWND) -> bool {
    unsafe {
        let ex = GetWindowLongW(h, GWL_EXSTYLE);
        SetWindowLongW(h, GWL_EXSTYLE, ex | (WS_EX_LAYERED | WS_EX_TRANSPARENT).0 as i32);
        SetLayeredWindowAttributes(h, COLORREF(0), 0, LWA_ALPHA).is_ok()
    }
}

/// Its lines and their numbers.
fn read(menu: HMENU) -> Option<(Vec<Line>, Vec<u32>)> {
    let n = unsafe { GetMenuItemCount(Some(menu)) };
    if !(1..=MOST as i32).contains(&n) {
        return None;
    }
    let all = (0..n as u32).map(|i| {
        let mut b = [0u16; 512];
        let mut x = MENUITEMINFOW {
            cbSize: size_of::<MENUITEMINFOW>() as u32,
            fMask: MIIM_FTYPE | MIIM_ID | MIIM_STATE | MIIM_STRING | MIIM_SUBMENU,
            dwTypeData: PWSTR(b.as_mut_ptr()),
            cch: b.len() as u32,
            ..Default::default()
        };
        unsafe { GetMenuItemInfoW(menu, i, true, &mut x) }.ok()?;
        let l = Line::new(&text(&b), x.fType, x.fState, !x.hSubMenu.is_invalid());
        (x.fType.contains(MFT_SEPARATOR) || !l.label.is_empty()).then_some((l, x.wID))
    });
    all.collect()
}

/// Bitmaps of another program cannot be read, but it paints its menu for whoever asks.
fn pictures(h: HWND, menu: HMENU, plain: &[bool]) -> Vec<(usize, Pixels)> {
    unsafe {
        let mut all = RECT::default();
        if GetWindowRect(h, &mut all).is_err() {
            return vec![];
        }
        let screen = GetDC(None);
        let (dc, bitmap) = (CreateCompatibleDC(Some(screen)), CreateCompatibleBitmap(screen, all.right - all.left, all.bottom - all.top));
        ReleaseDC(None, screen);
        let was = SelectObject(dc, bitmap.into());
        let painted = PrintWindow(h, dc, PRINT_WINDOW_FLAGS(0)).as_bool();
        SelectObject(dc, was);
        let page = from_hbitmap(bitmap).filter(|_| painted);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(dc);
        let Some(page) = page else { return vec![] };
        let one = |i: usize| {
            let mut r = RECT::default();
            GetMenuItemRect(None, menu, i as u32, &mut r).ok()?;
            let high = r.bottom - r.top;
            cut(&page, (r.left - all.left, r.top - all.top, high + high / 6, high))
        };
        plain.iter().enumerate().filter(|p| !p.1).filter_map(|(i, _)| Some((i, one(i)?))).collect()
    }
}
/// What stands out from the ground in this box, without the ground: `left, top, width, height`.
fn cut(page: &Pixels, (x, y, w, h): (i32, i32, i32, i32)) -> Option<Pixels> {
    if x < 0 || y < 0 || w < 3 || h < 3 || x + w > page.w as i32 || y + h > page.h as i32 {
        return None;
    }
    let at = |x: i32, y: i32| -> [u8; 4] { page.bgra[((y * page.w as i32 + x) * 4) as usize..][..4].try_into().unwrap() };
    let ground = at(x + 1, y + 1);
    let mut bgra = Vec::with_capacity((w * h * 4) as usize);
    let (mut left, mut top, mut right, mut bottom) = (w, h, 0, 0);
    for j in 0..h {
        for i in 0..w {
            let p = at(x + i, y + j);
            let far = (0..3).map(|c| p[c].abs_diff(ground[c])).max().unwrap_or(0) as u32;
            // At the soft edge of a picture some of the ground is mixed in.
            let a = (far * 6).min(255);
            if a > 60 {
                (left, top, right, bottom) = (left.min(i), top.min(j), right.max(i + 1), bottom.max(j + 1));
            }
            bgra.extend([p[0], p[1], p[2]].map(|c| (c as u32 * a / 255) as u8));
            bgra.push(a as u8);
        }
    }
    let (wide, high) = (right - left, bottom - top);
    // Anything smaller is no picture, and what touches the right side is the text.
    if wide < 8 || high < 8 || right >= w {
        return None;
    }
    let side = wide.max(high);
    let (x0, y0) = ((left + right - side) / 2, (top + bottom - side) / 2);
    let mut out = vec![0; (side * side * 4) as usize];
    for j in 0..side {
        for i in 0..side {
            let (sx, sy) = (x0 + i, y0 + j);
            if (0..w).contains(&sx) && (0..h).contains(&sy) {
                out[((j * side + i) * 4) as usize..][..4].copy_from_slice(&bgra[((sy * w + sx) * 4) as usize..][..4]);
            }
        }
    }
    Some(Pixels { w: side as u32, h: side as u32, bgra: out })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn words_of_a_line() {
        let l = |s| Line::new(s, MFT_STRING, MFS_ENABLED, false);
        assert_eq!((l("&Undo Rename\tCtrl+Z").label.as_str(), l("&Undo Rename\tCtrl+Z").keys.as_str()), ("Undo Rename", "Ctrl+Z"));
        assert_eq!(l("Cut && &paste").label, "Cut & paste");
        assert_eq!(Line::new("x", MFT_SEPARATOR | MFT_OWNERDRAW, MFS_DISABLED, false), Line::default());
        let on = Line::new("Medium", MFT_RADIOCHECK, MFS_CHECKED | MFS_DISABLED, true);
        assert!(on.checked && on.grey && on.more);
    }
    #[test]
    fn the_lines_of_windows_on_the_desktop() {
        let marked = |all: &[(&str, u32)]| {
            let mut lines: Vec<Line> = all.iter().map(|l| Line { label: l.0.into(), ..Default::default() }).collect();
            mark(&mut lines, &all.iter().map(|l| l.1).collect::<Vec<_>>());
            lines
        };
        // As on a real desktop, the names in another language.
        let desktop = [
            ("Προβολή", 0x7909),
            ("S", 0x7904),
            ("R", 0x7903),
            ("", u32::MAX),
            ("P", 0x7902),
            ("Git", 0x7959),
            ("", u32::MAX),
            ("NVIDIA", 0x7912),
            ("", 0x7AFD),
            ("N", 0x7913),
            ("", 0x7AFE),
            ("D", 0x795C),
            ("L", 0x795E),
        ];
        let v = marked(&desktop);
        assert_eq!(v.iter().filter(|l| l.extra).map(|l| l.label.as_str()).collect::<Vec<_>>(), ["Git", "NVIDIA"]);
        use Sign::*;
        assert_eq!(v.iter().filter_map(|l| l.sign).collect::<Vec<_>>(), [View, Sort, Refresh, Paste, New, Display, Look]);
        assert!(marked(&desktop[..10]).iter().all(|l| !l.extra && l.sign.is_none()), "not the menu we know");
    }
    #[test]
    fn only_programs_of_windows() {
        let ours = |p| of_windows(p, r"C:\WINDOWS");
        assert!(ours(r"C:\Windows\Explorer.EXE") && ours(r"C:\Windows\System32\SecurityHealthSystray.exe"));
        assert!(ours(r"C:\Program Files\WindowsApps\Microsoft.YourPhone_1.2.3.0_x64__8wekyb3d8bbwe\PhoneExperienceHost.exe"));
        assert!(!ours(r"C:\Program Files\WindowsApps\SpotifyAB.SpotifyMusic_1.3.0.0_x64__zpdnekdrzrea0\Spotify.exe"));
        assert!(!ours(r"C:\Users\x\AppData\Local\PowerToys\PowerToys.exe") && !ours(r"C:\WindowsTools\a.exe"));
        assert!(!of_windows(r"C:\a.exe", ""));
    }
    #[test]
    fn a_picture_is_cut_from_its_ground() {
        let mut p = Pixels { w: 60, h: 24, bgra: [40, 40, 40, 0].repeat(60 * 24) };
        assert!(cut(&p, (0, 0, 28, 24)).is_none());
        for y in 4..20 {
            for x in 8..24 {
                p.bgra[(y * 60 + x) * 4..][..3].copy_from_slice(&[200, 100, 50]);
            }
        }
        let c = cut(&p, (0, 0, 28, 24)).unwrap();
        assert_eq!((c.w, c.h, &c.bgra[..4]), (16, 16, &[200, 100, 50, 255][..]));
        assert!(cut(&p, (0, 0, 20, 24)).is_none(), "cut off on the right: words, not a picture");
        assert!(cut(&p, (50, 0, 28, 24)).is_none());
    }
    #[test]
    fn a_menu_can_be_read() {
        unsafe {
            let (m, sub) = (CreatePopupMenu().unwrap(), CreatePopupMenu().unwrap());
            AppendMenuW(m, MF_STRING | MF_CHECKED, 1, windows::core::w!("&One\tF2")).unwrap();
            AppendMenuW(m, MF_SEPARATOR, 0, None).unwrap();
            AppendMenuW(m, MF_STRING | MF_GRAYED, 4, windows::core::w!("Grey")).unwrap();
            AppendMenuW(m, MF_POPUP, sub.0 as usize, windows::core::w!("More")).unwrap();
            let (v, ids) = read(m).unwrap();
            assert_eq!((ids[0], ids[2]), (1, 4));
            assert!(v[0].checked && v[0].keys == "F2" && v[1].label.is_empty() && v[2].grey && v[3].more && !v[0].grey);
            // One that draws itself and does not say what: better as it is.
            AppendMenuW(m, MF_OWNERDRAW, 3, None).unwrap();
            assert!(read(m).is_none());
            let _ = DestroyMenu(m);
        }
    }
}
