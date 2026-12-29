//! Clicks on our picture of another program's menu (`menus.rs`). Windows closes the menu of the program in front as soon as a
//! button goes down on a window of anyone else, before that window hears of the click. So while such a menu is open, clicks
//! on its picture are taken out before Windows sees them, and handed to our window as messages.
use crate::util::{hwnd, thread};
use std::cell::Cell;
use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
use std::sync::mpsc::channel;
use std::sync::Mutex;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::*;

/// `left, top, right, bottom` on the desktop.
pub type Place = (i32, i32, i32, i32);
/// Where the pictures are, and which of our windows takes the clicks there.
static PLACES: Mutex<Vec<(isize, Place)>> = Mutex::new(vec![]);
static THREAD: AtomicU32 = AtomicU32::new(0);
const HOLD: u32 = WM_APP;
const FREE: u32 = WM_APP + 1;

/// The menus this window shows now.
pub fn places(window: isize, all: impl Iterator<Item = Place>) {
    let mut p = PLACES.lock().unwrap();
    p.retain(|x| x.0 != window);
    p.extend(all.map(|r| (window, r)));
}
fn at(all: &[(isize, Place)], x: i32, y: i32) -> Option<isize> {
    all.iter().find(|(_, r)| (r.0..r.2).contains(&x) && (r.1..r.3).contains(&y)).map(|p| p.0)
}

/// A thread that does nothing else: every movement of the mouse waits for it while a menu is open.
pub fn start() {
    let (tx, rx) = channel();
    thread("clicks", move || unsafe {
        let mut m = MSG::default();
        let _ = PeekMessageW(&mut m, None, 0, 0, PM_NOREMOVE);
        let _ = tx.send(GetCurrentThreadId());
        let mut on: Option<HHOOK> = None;
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            match m.message {
                HOLD if on.is_none() => on = SetWindowsHookExW(WH_MOUSE_LL, Some(hook), GetModuleHandleW(None).ok().map(|m| m.into()), 0).ok(),
                HOLD => {}
                // A button that went down for us also has to come up for us. The hook says when it has.
                FREE if HELD.get() == [0; 3] => {
                    if let Some(h) = on.take() {
                        let _ = UnhookWindowsHookEx(h);
                    }
                }
                _ => {}
            }
            // A new menu may have opened in the meantime.
            match m.message {
                HOLD => LEAVING.set(false),
                FREE => LEAVING.set(on.is_some()),
                _ => {}
            }
        }
    });
    THREAD.store(rx.recv().unwrap_or(0), SeqCst);
}
/// From when a menu is open until it is gone.
pub fn hold(on: bool) {
    let _ = unsafe { PostThreadMessageW(THREAD.load(SeqCst), if on { HOLD } else { FREE }, WPARAM(0), LPARAM(0)) };
}

thread_local! {
    /// Which window has the left, right and middle button down.
    static HELD: Cell<[isize; 3]> = const { Cell::new([0; 3]) };
    /// The menu is gone, and the hook goes with the last button.
    static LEAVING: Cell<bool> = const { Cell::new(false) };
}
unsafe extern "system" fn hook(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if code >= 0 {
            let p = (*(l.0 as *const MSLLHOOKSTRUCT)).pt;
            let m = w.0 as u32;
            let button = match m {
                WM_LBUTTONDOWN | WM_LBUTTONUP => Some(0),
                WM_RBUTTONDOWN | WM_RBUTTONUP => Some(1),
                WM_MBUTTONDOWN | WM_MBUTTONUP => Some(2),
                _ => None,
            };
            if let Some(b) = button {
                let mut held = HELD.get();
                let window = if matches!(m, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN) {
                    held[b] = at(&PLACES.lock().unwrap(), p.x, p.y).unwrap_or(0);
                    held[b]
                } else {
                    std::mem::take(&mut held[b])
                };
                HELD.set(held);
                if LEAVING.get() && held == [0; 3] {
                    let _ = PostThreadMessageW(GetCurrentThreadId(), FREE, WPARAM(0), LPARAM(0));
                }
                if window != 0 {
                    let mut q = p;
                    let _ = ScreenToClient(hwnd(window), &mut q);
                    let place = (q.y as u16 as usize) << 16 | q.x as u16 as usize;
                    let _ = PostMessageW(Some(hwnd(window)), m, WPARAM(0), LPARAM(place as isize));
                    return LRESULT(1);
                }
            }
        }
        CallNextHookEx(None, code, w, l)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_on_a_menu_and_for_its_own_window() {
        places(1, [(-1920, 0, -1800, 200), (-1800, 50, -1700, 150)].into_iter());
        places(2, [(10, 10, 20, 20)].into_iter());
        let on = |x, y| at(&PLACES.lock().unwrap(), x, y);
        assert_eq!((on(-1850, 10), on(-1750, 60), on(19, 19)), (Some(1), Some(1), Some(2)));
        assert_eq!((on(-1750, 10), on(20, 20), on(0, 0)), (None, None, None));
        places(1, std::iter::empty());
        assert_eq!((on(-1850, 10), on(19, 19)), (None, Some(2)), "a menu that has gone takes no clicks");
    }
}
