//! The languages of the keyboard, and which one the window in front is using.
use crate::util::{hwnd, text};
use windows::Win32::Foundation::*;
use windows::Win32::Globalization::*;
use windows::Win32::UI::Input::Ime::ImmGetDefaultIMEWnd;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub id: isize,
    /// `EN`
    pub short: String,
    /// `English (United States)`
    pub name: String,
}

pub fn ids() -> Vec<isize> {
    unsafe {
        let mut v = vec![HKL::default(); GetKeyboardLayoutList(None).max(0) as usize];
        let n = GetKeyboardLayoutList(Some(&mut v)).max(0) as usize;
        v.iter().take(n).map(|h| h.0 as isize).collect()
    }
}
pub fn describe(id: isize) -> Layout {
    // The lower half is the language, the upper one the arrangement of the keys.
    let language = id as u32 & 0xffff;
    let ask = |what| unsafe {
        let mut b = [0u16; 128];
        GetLocaleInfoW(language, what, Some(&mut b));
        text(&b)
    };
    Layout { id, short: ask(LOCALE_SISO639LANGNAME).to_uppercase(), name: ask(LOCALE_SENGLISHDISPLAYNAME) }
}
/// Such as `en-US`.
pub fn tag(id: isize) -> String {
    let mut b = [0u16; 128];
    unsafe { GetLocaleInfoW(id as u32 & 0xffff, LOCALE_SNAME, Some(&mut b)) };
    text(&b)
}
/// The window that gets what is typed while `h` is in front.
fn typing(h: isize) -> HWND {
    unsafe {
        let top = hwnd(h);
        let mut class = [0u16; 32];
        GetClassNameW(top, &mut class);
        if text(&class) == "ConsoleWindowClass" {
            // It says that it belongs to the program in it, but another one reads the keys.
            let ime = ImmGetDefaultIMEWnd(top);
            return if ime.is_invalid() { top } else { ime };
        }
        // The frame of a Store app belongs to Windows; the app itself is inside.
        let mut i = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        let known = GetGUIThreadInfo(GetWindowThreadProcessId(top, None), &mut i).is_ok();
        if known && !i.hwndFocus.is_invalid() {
            i.hwndFocus
        } else {
            top
        }
    }
}
/// The one a window types in.
pub fn of(h: isize) -> Option<isize> {
    unsafe {
        let thread = GetWindowThreadProcessId(typing(h), None);
        (thread != 0).then(|| GetKeyboardLayout(thread).0 as isize).filter(|l| *l != 0)
    }
}
/// Let a window type in another one; `false` when it may not be asked, as with programs that run as administrator.
pub fn switch(h: isize, id: isize) -> bool {
    unsafe { PostMessageW(Some(typing(h)), WM_INPUTLANGCHANGEREQUEST, WPARAM(0), LPARAM(id)).is_ok() }
}
/// Type in another one here. Windows takes the language along to whatever comes to the front next.
pub fn here(id: isize) {
    unsafe {
        let _ = ActivateKeyboardLayout(HKL(id as _), KLF_SETFORPROCESS);
    }
}
/// The one after this, and around again.
pub fn next(all: &[Layout], now: isize) -> Option<isize> {
    turn(&all.iter().map(|l| l.id).collect::<Vec<_>>(), now, false)
}
pub fn turn(all: &[isize], now: isize, back: bool) -> Option<isize> {
    let n = all.len().max(1);
    let i = all.iter().position(|l| *l == now).map_or(0, |i| if back { i + n - 1 } else { i + 1 });
    all.get(i % n).copied().filter(|n| *n != now)
}
/// Is there more than one, and can we go through them? Chinese, Japanese and Korean have ways of typing that only Windows knows.
pub fn ours() -> bool {
    let all = ids();
    all.len() > 1 && !all.iter().any(|l| matches!(*l as u32 & 0x3ff, 0x04 | 0x11 | 0x12))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn languages_have_names() {
        let (en, el) = (describe(0x0409_0409), describe(0x0408_0408));
        assert_eq!((en.short.as_str(), el.short.as_str()), ("EN", "EL"));
        assert!(en.name.starts_with("English") && el.name.starts_with("Greek"));
    }
    #[test]
    fn they_go_around() {
        let all = [describe(0x0409_0409), describe(0x0408_0408)];
        assert_eq!(next(&all, all[0].id), Some(all[1].id));
        assert_eq!(next(&all, all[1].id), Some(all[0].id));
        assert_eq!(next(&all, 5), Some(all[0].id));
        assert_eq!(next(&all[..1], all[0].id), None);
        assert_eq!(next(&[], 5), None);
        assert_eq!((turn(&[1, 2, 3], 1, true), turn(&[1, 2, 3], 3, true), turn(&[], 1, true)), (Some(3), Some(2), None));
    }
}
