//! Help with seeing, hearing and typing. The keys are switched here; the rest are programs of Windows.
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keys {
    /// Shift, Ctrl and Alt stay down until the next key.
    Sticky,
    /// Short and repeated presses are ignored.
    Filter,
    /// Caps Lock and the like make a sound.
    Toggle,
}
const ON: u32 = 1;

/// The size, and the flags, which come first in all three.
macro_rules! ask {
    ($t:ty, $get:ident, $set:ident, $f:expr) => {{
        let mut v = <$t>::default();
        v.cbSize = size_of::<$t>() as u32;
        let ok = SystemParametersInfoW($get, v.cbSize, Some(&mut v as *mut _ as _), Default::default()).is_ok();
        // For one of them the bindings have a type of their own.
        let flags = &raw mut v.dwFlags as *mut u32;
        if ok && $f(&mut *flags) {
            let _ = SystemParametersInfoW($set, v.cbSize, Some(&mut v as *mut _ as _), SPIF_UPDATEINIFILE | SPIF_SENDCHANGE);
        }
        ok && *flags & ON != 0
    }};
}
fn with(k: Keys, f: impl Fn(&mut u32) -> bool) -> bool {
    unsafe {
        match k {
            Keys::Sticky => ask!(STICKYKEYS, SPI_GETSTICKYKEYS, SPI_SETSTICKYKEYS, f),
            Keys::Filter => ask!(FILTERKEYS, SPI_GETFILTERKEYS, SPI_SETFILTERKEYS, f),
            Keys::Toggle => ask!(TOGGLEKEYS, SPI_GETTOGGLEKEYS, SPI_SETTOGGLEKEYS, f),
        }
    }
}
pub fn on(k: Keys) -> bool {
    with(k, |_| false)
}
pub fn set(k: Keys, on: bool) {
    with(k, |f| {
        *f = if on { *f | ON } else { *f & !ON };
        true
    });
}
