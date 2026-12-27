//! The Recycle Bin.
use windows::core::*;
use windows::Win32::UI::Shell::*;

/// How many things are in it, and how many bytes.
pub fn look() -> Option<(u64, u64)> {
    let mut i = SHQUERYRBINFO { cbSize: size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
    unsafe { SHQueryRecycleBinW(PCWSTR::null(), &mut i) }.ok()?;
    Some((i.i64NumItems.max(0) as u64, i.i64Size.max(0) as u64))
}
/// Windows asks first.
pub fn empty() {
    let _ = unsafe { SHEmptyRecycleBinW(None, PCWSTR::null(), 0) };
}
