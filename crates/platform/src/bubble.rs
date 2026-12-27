//! The bubble Windows shows when the keys of a laptop change its brightness. No program is asked before, and one that
//! hides it comes a moment late. So it is made transparent beforehand, and only what is not about the brightness is
//! made visible again.
use crate::util::thread;
use std::cell::Cell;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::SeqCst};
use std::sync::mpsc::channel;
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::*;

/// The news of the brightness comes within a few milliseconds of the bubble, before or after it.
const BEFORE: u64 = 400;
const AFTER: u32 = 150;
const LOOK: u32 = WM_APP;
const NEWS: u32 = WM_APP + 1;
/// The thread that looks after it, 0 without one.
static THREAD: AtomicU32 = AtomicU32::new(0);
static LEVEL: AtomicU32 = AtomicU32::new(50);
static TOLD: AtomicU64 = AtomicU64::new(0);

/// Whether the bubble is to be kept away. Called again it looks for a new Explorer. For one thread only.
pub fn keep_away(on: bool) {
    let id = THREAD.load(SeqCst);
    if id != 0 {
        let _ = unsafe { PostThreadMessageW(id, if on { LOOK } else { WM_QUIT }, WPARAM(0), LPARAM(0)) };
        if !on {
            THREAD.store(0, SeqCst);
            restore();
        }
    } else if on {
        let (tx, rx) = channel();
        thread("bubble", move || unsafe {
            let mut m = MSG::default();
            // From here on it has a queue.
            let _ = PeekMessageW(&mut m, None, 0, 0, PM_NOREMOVE);
            let _ = tx.send(GetCurrentThreadId());
            run();
        });
        THREAD.store(rx.recv().unwrap_or(0), SeqCst);
    }
}
/// Windows says how bright the panel is, 0–100.
pub(crate) fn told(level: u32) {
    LEVEL.store(level, SeqCst);
    TOLD.store(unsafe { GetTickCount64() }, SeqCst);
    let id = THREAD.load(SeqCst);
    if id != 0 {
        let _ = unsafe { PostThreadMessageW(id, NEWS, WPARAM(0), LPARAM(0)) };
    }
}
/// As Windows made it. Safe to call at any time, from any process.
pub fn restore() {
    each(|h| unsafe {
        let ex = GetWindowLongW(h, GWL_EXSTYLE);
        if ex & WS_EX_LAYERED.0 as i32 != 0 {
            fade(h, 255);
            SetWindowLongW(h, GWL_EXSTYLE, ex & !(WS_EX_LAYERED.0 as i32));
        }
    });
}

thread_local! {
    /// Runs out when a bubble turns out to be about something else.
    static WAIT: Cell<usize> = const { Cell::new(0) };
}
fn run() {
    unsafe {
        let (mut explorer, mut hooked) = (0, None);
        let mut look = || {
            let pid = crate::taskbar::explorer_bars().first().map_or(0, |h| crate::wins::pid(*h));
            if pid != explorer {
                if let Some(old) = hooked.take() {
                    let _ = UnhookWinEvent(old);
                }
                if pid != 0 {
                    hooked = Some(SetWinEventHook(EVENT_OBJECT_SHOW, EVENT_OBJECT_HIDE, None, Some(hook), pid, 0, WINEVENT_OUTOFCONTEXT));
                }
                explorer = pid;
            }
            each(|h| {
                if is_bubble(h) && !IsWindowVisible(h).as_bool() {
                    veil(h);
                }
            });
        };
        look();
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            match m.message {
                LOOK => look(),
                NEWS => each(|h| {
                    if is_bubble(h) && IsWindowVisible(h).as_bool() {
                        put_away(h);
                    }
                }),
                WM_TIMER if m.wParam.0 == WAIT.get() => {
                    stop_waiting();
                    each(|h| {
                        if IsWindowVisible(h).as_bool() {
                            fade(h, 255);
                        }
                    });
                }
                _ => {
                    DispatchMessageW(&m);
                }
            }
        }
        stop_waiting();
        if let Some(h) = hooked {
            let _ = UnhookWinEvent(h);
        }
        // It may have been at work when `keep_away` restored them.
        if THREAD.load(SeqCst) == 0 {
            restore();
        }
    }
}
unsafe extern "system" fn hook(_: HWINEVENTHOOK, event: u32, h: HWND, object: i32, _: i32, _: u32, _: u32) {
    unsafe {
        let mut class = [0u16; 64];
        let n = GetClassNameW(h, &mut class).max(0) as usize;
        if object != OBJID_WINDOW.0 || class[..n] != *w!("XamlExplorerHostIslandWindow").as_wide() {
            return;
        }
        if !is_bubble(h) {
            // Something else that uses a window of this kind.
            fade(h, 255);
        } else if event == EVENT_OBJECT_HIDE {
            veil(h);
        } else {
            veil(h);
            // At either end a press changes nothing, so there is no news either.
            if matches!(LEVEL.load(SeqCst), 0 | 100) || GetTickCount64() - TOLD.load(SeqCst) < BEFORE {
                put_away(h);
            } else {
                stop_waiting();
                WAIT.set(SetTimer(None, 0, AFTER, None));
            }
        }
    }
}
fn stop_waiting() {
    let t = WAIT.take();
    if t != 0 {
        let _ = unsafe { KillTimer(None, t) };
    }
}
fn put_away(h: HWND) {
    stop_waiting();
    veil(h);
    // Or it would be in the way of the pointer, though nobody sees it.
    let _ = unsafe { ShowWindowAsync(h, SW_HIDE) };
}
fn veil(h: HWND) {
    unsafe {
        let ex = GetWindowLongW(h, GWL_EXSTYLE);
        if ex & WS_EX_LAYERED.0 as i32 == 0 {
            SetWindowLongW(h, GWL_EXSTYLE, ex | WS_EX_LAYERED.0 as i32);
        }
        fade(h, 0);
    }
}
/// Does nothing to a window that is not veiled.
fn fade(h: HWND, alpha: u8) {
    let _ = unsafe { SetLayeredWindowAttributes(h, COLORREF(0), alpha, LWA_ALPHA) };
}
/// It is Explorer's, who keeps it from one time to the next.
fn each(mut f: impl FnMut(HWND)) {
    let mut last = None;
    while let Ok(h) = unsafe { FindWindowExW(None, last, w!("XamlExplorerHostIslandWindow"), None) } {
        last = Some(h);
        f(h);
    }
}
fn is_bubble(h: HWND) -> bool {
    let mut r = RECT::default();
    let scale = unsafe { GetDpiForWindow(h) } as f32 / 96.0;
    unsafe { GetWindowRect(h, &mut r) }.is_ok() && small((r.right - r.left) as f32 / scale, (r.bottom - r.top) as f32 / scale)
}
/// An icon and a line, 212 × 61 in units of the interface, and narrower while it comes. The list of windows and the parts
/// of the screen that Windows offers are larger.
fn small(w: f32, h: f32) -> bool {
    (60.0..=320.0).contains(&w) && (30.0..=100.0).contains(&h)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_the_small_one_goes() {
        assert!(small(212.0, 61.0) && small(169.0, 61.0));
        assert!(!small(1.0, 1.0) && !small(1920.0, 1080.0) && !small(300.0, 240.0) && !small(900.0, 80.0));
    }
}
