//! Night light. Windows has no call for it, but it follows what it stores, and looks there again as soon as it changes.
use crate::util::{now, reg_bytes, reg_set_bytes};
use windows::core::*;
use windows::Win32::Foundation::E_UNEXPECTED;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;

const STATE: &str = r"Software\Microsoft\Windows\CurrentVersion\CloudStore\Store\DefaultAccount\Current\default$windows.data.bluelightreduction.bluelightreductionstate\windows.data.bluelightreduction.bluelightreductionstate";
/// Before the time, which is five bytes long and followed by the length of the rest.
const HEAD: [u8; 10] = [0x43, 0x42, 1, 0, 0x0A, 2, 1, 0, 0x2A, 6];
const LENGTH: usize = HEAD.len() + 5 + 3;
const INNER: [u8; 4] = [0x43, 0x42, 1, 0];
/// Only there while it is on.
const ON: [u8; 2] = [0x10, 0];
/// What follows in both cases: since when.
const REST: [u8; 2] = [0xD0, 0x0A];

/// `None` for anything but the form known here: then it is better left alone.
fn on(b: &[u8]) -> Option<bool> {
    let rest = b.strip_prefix(&HEAD)?.get(5..)?.strip_prefix(&[0x2A, 0x2B, 0x0E])?;
    let (&n, rest) = rest.split_first()?;
    // Four zeros end the whole, one of them inside.
    (rest.len() == n as usize + 3 && rest.ends_with(&[0; 4])).then_some(())?;
    let rest = rest.strip_prefix(&INNER)?;
    let on = rest.starts_with(&ON);
    rest[if on { 2 } else { 0 }..].starts_with(&REST).then_some(on)
}
fn with(b: &[u8], to: bool, time: i64) -> Option<Vec<u8>> {
    let is = on(b)?;
    let mut v = b.to_vec();
    // An older time than the one there would not count.
    let old = (0..5).fold(0i64, |t, i| t | ((b[HEAD.len() + i] & 0x7F) as i64) << (7 * i));
    let time = time.max(old + 1);
    for i in 0..5 {
        v[HEAD.len() + i] = (time >> (7 * i)) as u8 & 0x7F | if i < 4 { 0x80 } else { 0 };
    }
    let at = LENGTH + 1 + INNER.len();
    if to && !is {
        v[LENGTH] += 2;
        v.splice(at..at, ON);
    } else if !to && is {
        v[LENGTH] -= 2;
        v.drain(at..at + 2);
    }
    Some(v)
}

/// `None` if Windows has none here, or it was never used.
pub fn read() -> Option<bool> {
    on(&reg_bytes(HKEY_CURRENT_USER, STATE, "Data")?)
}
pub fn set(to: bool) -> Result<()> {
    let v = reg_bytes(HKEY_CURRENT_USER, STATE, "Data").and_then(|b| with(&b, to, now()));
    reg_set_bytes(HKEY_CURRENT_USER, STATE, "Data", &v.ok_or_else(|| Error::new(E_UNEXPECTED, "Windows keeps it in another way now"))?)
}

#[cfg(test)]
mod tests {
    use super::*;
    /// As Windows wrote it.
    const OFF: [u8; 41] = [
        0x43, 0x42, 1, 0, 0x0A, 2, 1, 0, 0x2A, 6, 0xDB, 0xBA, 0xC1, 0xD9, 6, 0x2A, 0x2B, 0x0E, 0x13, 0x43, 0x42, 1, 0, 0xD0, 0x0A, 2, 0xC6, 0x14, 0xF1, 0xA0, 0xAE, 0x90, 0xA3, 0xB3, 0xE5, 0xEE, 1, 0,
        0, 0, 0,
    ];
    #[test]
    fn switched_and_back() {
        assert_eq!(on(&OFF), Some(false));
        let lit = with(&OFF, true, 1_798_340_000).unwrap();
        assert_eq!((on(&lit), lit.len(), lit[LENGTH], &lit[23..27]), (Some(true), 43, 0x15, &[0x10, 0, 0xD0, 0x0A][..]));
        let dark = with(&lit, false, 0).unwrap();
        assert_eq!((on(&dark), &dark[15..]), (Some(false), &OFF[15..]));
        assert_ne!(dark[10..15], lit[10..15], "a clock that was put back must not hold it up");
        assert_eq!(on(&with(&lit, true, 0).unwrap()), Some(true));
    }
    #[test]
    fn what_is_unknown_is_left_alone() {
        for n in 0..OFF.len() {
            assert_eq!(with(&OFF[..n], true, 0), None);
        }
        let mut other = OFF;
        other[23] = 0x77;
        assert_eq!(on(&other), None);
    }
}
