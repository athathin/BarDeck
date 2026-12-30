//! Hiding the Windows taskbar, and always being able to bring it back.
//!
//! Before anything is hidden the original state is written to a file. As long as that file
//! exists the taskbar is ours to restore: on exit, by the guard process, or on the next start.
use crate::util::{data_dir, reg_bytes, reg_set_bytes};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

fn note() -> PathBuf {
    data_dir().join("taskbar.txt")
}

/// Explorer's taskbars. The tray host of this app has the same class name and must not be touched.
pub fn explorer_bars() -> Vec<HWND> {
    let mut out = vec![];
    unsafe {
        for class in [w!("Shell_TrayWnd"), w!("Shell_SecondaryTrayWnd")] {
            let mut after = None;
            while let Ok(h) = FindWindowExW(None, after, class, None) {
                let mut pid = 0;
                GetWindowThreadProcessId(h, Some(&mut pid));
                if pid != GetCurrentProcessId() && crate::util::process_path(pid).is_some_and(|p| p.to_lowercase().ends_with("\\explorer.exe")) {
                    out.push(h);
                }
                after = Some(h);
            }
        }
    }
    out
}

/// The taskbar of the Explorer that is running now, 0 if there is none.
pub fn explorer_bar() -> isize {
    explorer_bars().first().map_or(0, |h| h.0 as isize)
}

// Commands of Explorer's taskbar. Microsoft does not document the numbers. The official ways look for the first taskbar and may find
// ours, or end in a message that no program can open this.
const RUN: usize = 401;
const SHOW_DESKTOP: usize = 407;

fn command(bar: HWND, id: usize) -> bool {
    unsafe { PostMessageW(Some(bar), WM_COMMAND, WPARAM(id), LPARAM(0)).is_ok() }
}
/// Hide all windows, or bring back those that were hidden. Explorer keeps track of them.
pub fn toggle_desktop() -> bool {
    explorer_bars().first().is_some_and(|b| command(*b, SHOW_DESKTOP))
}
/// Open the window that runs a command, and bring it to the front. Waits for it, so not for the interface.
pub fn run_dialog() -> bool {
    let Some(bar) = explorer_bars().first().copied() else { return false };
    let explorer = crate::wins::pid(bar);
    let dialogs = || {
        let (mut out, mut after) = (vec![], None);
        while let Ok(h) = unsafe { FindWindowExW(None, after, w!("#32770"), None) } {
            if crate::wins::pid(h) == explorer && unsafe { IsWindowVisible(h) }.as_bool() {
                out.push(h);
            }
            after = Some(h);
        }
        out
    };
    let before = dialogs();
    if !command(bar, RUN) {
        return false;
    }
    for _ in 0..50 {
        std::thread::sleep(Duration::from_millis(20));
        if let Some(h) = dialogs().into_iter().find(|h| !before.contains(h)) {
            crate::util::foreground(h);
            return true;
        }
    }
    false
}

fn data(h: HWND) -> APPBARDATA {
    APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: h, ..Default::default() }
}
/// What Explorer reads when it starts. It does not write a change down by itself, at least not soon.
const SAVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StuckRects3";
fn save_state(state: u32) {
    let hide = state & ABS_AUTOHIDE != 0;
    if let Some(b) = reg_bytes(HKEY_CURRENT_USER, SAVED, "Settings").and_then(|b| with_hiding(b, hide)) {
        let _ = reg_set_bytes(HKEY_CURRENT_USER, SAVED, "Settings", &b);
    }
}
/// The same settings with auto-hide on or off. `None` when there is nothing to change, or when they do not look as expected.
fn with_hiding(mut b: Vec<u8>, hide: bool) -> Option<Vec<u8>> {
    let sized = b.len() >= 40 && b[..4] == (b.len() as u32).to_le_bytes() && b[4..8] == [0xfe, 0xff, 0xff, 0xff];
    let now = b.get(8).copied().filter(|_| sized)?;
    b[8] = now & !1 | hide as u8;
    (b[8] != now).then_some(b)
}
fn set_state(state: u32) {
    save_state(state);
    if let Some(h) = explorer_bars().first() {
        let mut d = data(*h);
        d.lParam = LPARAM(state as isize);
        unsafe { SHAppBarMessage(ABM_SETSTATE, &mut d) };
    }
}

/// Whoever asks Explorer for something waits for its answer, and on some computers that takes very long. So a thread
/// of its own does the asking, one thing after the other, and the interface never stands still for it.
fn ask(what: impl FnOnce() + Send + 'static) {
    type Job = Box<dyn FnOnce() + Send>;
    static ASKER: OnceLock<Sender<Job>> = OnceLock::new();
    let asker = ASKER.get_or_init(|| {
        let (tx, rx) = channel::<Job>();
        crate::util::thread("taskbar", move || rx.into_iter().for_each(|job| job()));
        tx
    });
    let _ = asker.send(Box::new(what));
}
/// Wait until all that was asked so far is done, but not for longer than that.
pub fn finish(time: Duration) -> bool {
    let (tx, rx) = channel();
    ask(move || {
        let _ = tx.send(());
    });
    let since = Instant::now();
    loop {
        match rx.recv_timeout(Duration::from_millis(5)) {
            Ok(()) => return true,
            Err(RecvTimeoutError::Timeout) if since.elapsed() < time => unsafe {
                // Explorer may be waiting for one of our windows itself. This lets them answer, and nothing else.
                let _ = PeekMessageW(&mut MSG::default(), None, 0, 0, PM_NOREMOVE | PM_QS_SENDMESSAGE);
            },
            Err(_) => return false,
        }
    }
}

/// It is being given back, so nobody may hide it again.
static RETURNED: AtomicBool = AtomicBool::new(false);

pub fn hidden() -> bool {
    note().exists()
}
pub fn hide() {
    ask(|| {
        let state = unsafe { SHAppBarMessage(ABM_GETSTATE, &mut data(HWND::default())) } as u32;
        // A note that is there already is from the last session, and knows how it was before all this.
        if !hidden() && bardeck_core::store::write_atomic(&note(), state.to_string().as_bytes()).is_err() {
            return;
        }
        RETURNED.store(false, SeqCst);
        // Out of sight first: that needs no answer.
        cover();
        if state & ABS_AUTOHIDE == 0 {
            set_state(ABS_AUTOHIDE);
            cover();
        } else {
            save_state(state);
        }
        sign_off();
    });
}
/// A taskbar that hides itself is known to every program: the maximised windows of browsers and of the terminal leave the
/// last two pixels at its edge free, for the pointer to call it, and what is behind them shows there. Ours needs no such
/// gap, so the hidden one gives up its edge. Explorer signs it up again now and then.
fn sign_off() {
    if RETURNED.load(SeqCst) || !hidden() {
        return;
    }
    for h in explorer_bars() {
        let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !unsafe { GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut m) }.as_bool() {
            continue;
        }
        for edge in [ABE_BOTTOM, ABE_TOP, ABE_LEFT, ABE_RIGHT] {
            let mut d = data(h);
            (d.uEdge, d.rc) = (edge, m.rcMonitor);
            unsafe {
                if SHAppBarMessage(ABM_GETAUTOHIDEBAREX, &mut d) == h.0 as usize {
                    d.hWnd = h;
                    SHAppBarMessage(ABM_SETAUTOHIDEBAREX, &mut d);
                }
            }
        }
    }
}
/// The same, whenever the screens may have changed.
pub fn free_edges() {
    ask(sign_off);
}
/// Right after signing in: wait until Explorer has its taskbar, and hide it at once if it was hidden the last time.
/// Before that our tray host would be in its way.
pub fn await_explorer(time: Duration) {
    let since = Instant::now();
    while explorer_bars().is_empty() && since.elapsed() < time {
        std::thread::sleep(Duration::from_millis(20));
    }
    cover();
}
/// Whether the user is signing out. The taskbar then stays as it is, on auto-hide, so that it is not in view when
/// the next session starts. It still comes to whoever points at the edge, should this program not start.
pub fn session_ends() -> bool {
    unsafe { GetSystemMetrics(SM_SHUTTINGDOWN) != 0 }
}
/// Hide what Explorer has shown again.
pub fn cover() {
    if RETURNED.load(SeqCst) || !hidden() {
        return;
    }
    for h in explorer_bars() {
        unsafe {
            if IsWindowVisible(h).as_bool() {
                // Not waiting: if Explorer hangs, the bar must not hang with it.
                let _ = ShowWindowAsync(h, SW_HIDE);
            }
        }
    }
}
/// After Explorer restarted: its new taskbar knows nothing of the old one.
pub fn cover_again() {
    cover();
    ask(|| {
        if !RETURNED.load(SeqCst) && hidden() {
            set_state(ABS_AUTOHIDE);
            cover();
            sign_off();
        }
    });
}
/// Put everything back, without waiting for Explorer longer than that. The guard does what is not done by then.
pub fn give_back(time: Duration) {
    ask(restore);
    if !time.is_zero() {
        finish(time);
    }
}
/// Put everything back. Safe to call at any time, from any process, but it waits for Explorer.
pub fn restore() {
    let Ok(t) = std::fs::read_to_string(note()) else { return };
    let bars = explorer_bars();
    if bars.is_empty() {
        // Explorer is not running; it will start with a visible taskbar and the note stays for later.
        return;
    }
    RETURNED.store(true, SeqCst);
    let show = || {
        for h in &bars {
            unsafe {
                let _ = ShowWindowAsync(*h, SW_SHOWNA);
            }
        }
    };
    show();
    let state: u32 = t.trim().parse().unwrap_or(ABS_ALWAYSONTOP);
    if state & ABS_AUTOHIDE != 0 {
        // One that hid itself before gets its edge back only when it starts to do so anew.
        set_state(state & !ABS_AUTOHIDE);
    }
    set_state(state);
    // Not before Explorer has answered. If it never does, there still is something for the guard to go by.
    let _ = std::fs::remove_file(note());
    // Another copy that is still running may have hidden it in the meantime.
    show();
}

/// A taskbar that hides itself can come back stuck in view, until the pointer passes over it.
/// Called once things have calmed down after `restore`.
pub fn settle() {
    let stuck = || unsafe {
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        explorer_bars().into_iter().any(|h| {
            let mut r = RECT::default();
            let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            let ok = IsWindowVisible(h).as_bool() && GetWindowRect(h, &mut r).is_ok() && GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut m).as_bool();
            let s = m.rcMonitor;
            let inside = (r.right.min(s.right) - r.left.max(s.left)).max(0) * (r.bottom.min(s.bottom) - r.top.max(s.top)).max(0);
            // In use, or meant to be there: not stuck.
            ok && inside * 2 > (r.right - r.left) * (r.bottom - r.top) && !PtInRect(&r, p).as_bool()
        })
    };
    let state = unsafe { SHAppBarMessage(ABM_GETSTATE, &mut data(HWND::default())) } as u32;
    if state & ABS_AUTOHIDE != 0 && !hidden() && stuck() {
        set_state(ABS_ALWAYSONTOP);
        set_state(state);
    }
}

/// The screen-edge rectangle a strip reserves on `m`.
pub fn strip_rect(m: &crate::util::Monitor, top: bool, height: i32) -> RECT {
    let h = height.max(0);
    let (from, to) = if top { (m.y, m.y + h) } else { (m.y + m.h - h, m.y + m.h) };
    RECT { left: m.x, top: from, right: m.x + m.w, bottom: to }
}

/// Do windows end inside the strip, instead of where it begins?
pub fn strip_uncovered(work: RECT, m: &crate::util::Monitor, top: bool, height: i32) -> bool {
    let strip = strip_rect(m, top, height);
    height > 0 && if top { work.top < strip.bottom } else { work.bottom > strip.top }
}

/// The part of a screen that is left for windows.
pub fn work_area(monitor: isize) -> Option<RECT> {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe { GetMonitorInfoW(HMONITOR(monitor as _), &mut info).as_bool() }.then_some(info.rcWork)
}

/// Reserves a strip along the screen edge, so maximised windows do not go under the bar.
pub struct Strip {
    hwnd: isize,
    /// Where it is. Asking for the same again would have every maximised window move for nothing.
    at: std::cell::Cell<Option<(u32, RECT)>>,
}
impl Strip {
    pub fn new(hwnd: isize, message: u32) -> Strip {
        ask(move || {
            let mut d = data(crate::util::hwnd(hwnd));
            d.uCallbackMessage = message;
            unsafe { SHAppBarMessage(ABM_NEW, &mut d) };
        });
        Strip { hwnd, at: Default::default() }
    }
    pub fn set(&self, m: &crate::util::Monitor, top: bool, height: i32) {
        let rc = strip_rect(m, top, height);
        let edge = if top { ABE_TOP } else { ABE_BOTTOM };
        if self.at.replace(Some((edge, rc))) == Some((edge, rc)) {
            return;
        }
        let hwnd = self.hwnd;
        ask(move || {
            let mut d = data(crate::util::hwnd(hwnd));
            d.uEdge = edge;
            d.rc = rc;
            // No ABM_QUERYPOS: the bar's place is fixed, only the reservation matters.
            unsafe { SHAppBarMessage(ABM_SETPOS, &mut d) };
        });
    }
    /// Explorer has lost it, so the next `set` has to ask again.
    pub fn forget(&self) {
        self.at.set(None);
    }
}
impl Drop for Strip {
    fn drop(&mut self) {
        let h = self.hwnd;
        ask(move || {
            unsafe { SHAppBarMessage(ABM_REMOVE, &mut data(crate::util::hwnd(h))) };
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "shows the real desktop twice, run with BarDeck replacing the taskbar"]
    fn show_desktop_minimizes_and_restores_a_window() {
        unsafe {
            let h = CreateWindowExW(WS_EX_APPWINDOW, w!("STATIC"), w!("BarDeck test"), WS_OVERLAPPEDWINDOW | WS_VISIBLE, 80, 80, 240, 100, None, None, None, None).unwrap();
            let settle = || {
                let until = Instant::now() + Duration::from_millis(800);
                while Instant::now() < until {
                    let mut msg = MSG::default();
                    while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                        DispatchMessageW(&msg);
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
            };
            settle();
            for minimized in [true, false] {
                assert!(toggle_desktop());
                settle();
                assert_eq!(IsIconic(h).as_bool(), minimized);
            }
            DestroyWindow(h).unwrap();
        }
    }

    #[test]
    fn only_auto_hide_changes_in_what_explorer_reads() {
        let mut b = vec![0u8; 48];
        b[..4].copy_from_slice(&48u32.to_le_bytes());
        b[4..12].copy_from_slice(&[0xfe, 0xff, 0xff, 0xff, 2, 0, 0, 0]);
        let on = with_hiding(b.clone(), true).unwrap();
        assert_eq!(on[8], 3);
        assert_eq!(with_hiding(on.clone(), true), None);
        assert_eq!(with_hiding(on, false).unwrap(), b);
        assert_eq!(with_hiding(vec![1, 2, 3], true), None);
        assert_eq!(with_hiding(vec![0; 48], true), None, "not what we know");
    }
    #[test]
    fn strip_rect_and_work_area_check_top_and_bottom() {
        let m = crate::util::Monitor { id: 1, name: String::new(), x: -1920, y: 120, w: 1920, h: 1200, scale: 1.0, primary: false };
        let bottom = strip_rect(&m, false, 60);
        assert_eq!((bottom.left, bottom.top, bottom.right, bottom.bottom), (-1920, 1260, 0, 1320));
        let top = strip_rect(&m, true, 60);
        assert_eq!((top.left, top.top, top.right, top.bottom), (-1920, 120, 0, 180));

        let area = |left, top, right, bottom| RECT { left, top, right, bottom };
        // Full monitor work area leaves the strip uncovered.
        assert!(strip_uncovered(area(-1920, 120, 0, 1320), &m, false, 60));
        assert!(strip_uncovered(area(-1920, 120, 0, 1320), &m, true, 60));
        // Exact reservation or extra space reserved by another bar is covered.
        assert!(!strip_uncovered(area(-1920, 120, 0, 1260), &m, false, 60));
        assert!(!strip_uncovered(area(-1920, 120, 0, 1200), &m, false, 60));
        assert!(!strip_uncovered(area(-1920, 180, 0, 1320), &m, true, 60));
        assert!(!strip_uncovered(area(-1920, 220, 0, 1320), &m, true, 60));
        assert!(!strip_uncovered(area(-1920, 120, 0, 1320), &m, false, 0));
    }
    #[test]
    fn nobody_waits_for_an_explorer_that_does_not_answer() {
        let (tx, rx) = channel::<()>();
        let (done, order) = channel();
        let first = done.clone();
        ask(move || {
            let _ = rx.recv();
            let _ = first.send(1);
        });
        ask(move || {
            let _ = done.send(2);
        });
        assert!(!finish(Duration::from_millis(30)), "it is still busy, and we go on");
        drop(tx);
        assert!(finish(Duration::from_secs(5)));
        assert_eq!(order.iter().collect::<Vec<_>>(), [1, 2]);
    }
}
