//! The virtual desktops of Windows. Which there are is in the registry; the rest is known only to Explorer.
#![allow(non_snake_case)] // The names of Windows.
use crate::util::{hwnd, reg_bytes, reg_text, thread};
use crate::Post;
use std::ffi::c_void;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::*;

const PLACE: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\VirtualDesktops";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Desktops {
    pub all: Vec<Desktop>,
    pub at: usize,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Desktop {
    pub id: u128,
    pub name: String,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Cmd {
    Go(u128),
    New,
    Remove(u128),
    Rename(u128, String),
    /// Take a window there.
    Send(isize, u128),
}

/// Ids lie there one after the other, 16 bytes each.
fn ids(b: &[u8]) -> Vec<u128> {
    b.as_chunks::<16>().0.iter().map(|c| u128::from_le_bytes(*c)).collect()
}
/// An id as Windows writes it, from the bytes it is stored as.
fn guid(id: u128) -> GUID {
    let b = id.to_le_bytes();
    GUID { data1: u32::from_le_bytes([b[0], b[1], b[2], b[3]]), data2: u16::from_le_bytes([b[4], b[5]]), data3: u16::from_le_bytes([b[6], b[7]]), data4: b[8..].try_into().unwrap() }
}
pub fn read() -> Desktops {
    let bytes = |n| reg_bytes(HKEY_CURRENT_USER, PLACE, n).map(|b| ids(&b)).unwrap_or_default();
    let now = bytes("CurrentVirtualDesktop").first().copied();
    let name = |(i, id): (usize, &u128)| {
        let own = reg_text(HKEY_CURRENT_USER, &format!(r"{PLACE}\Desktops\{{{:?}}}", guid(*id)), "Name").filter(|n| !n.trim().is_empty());
        Desktop { id: *id, name: own.unwrap_or_else(|| format!("Desktop {}", i + 1)) }
    };
    let all: Vec<Desktop> = bytes("VirtualDesktopIDs").iter().enumerate().map(name).collect();
    Desktops { at: all.iter().position(|d| Some(d.id) == now).unwrap_or(0), all }
}
/// Tells about every change, beginning with how it is now.
pub fn watch(post: Post<Desktops>) {
    thread("desktops", move || unsafe {
        let mut k = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, &HSTRING::from(PLACE), None, KEY_NOTIFY | KEY_READ, &mut k).is_err() {
            return;
        }
        let mut last = Desktops::default();
        loop {
            let now = read();
            if now != last {
                last = now.clone();
                post(now);
            }
            // Waits. What changes between the look and this is seen with the next change; Explorer writes several values each time.
            if RegNotifyChangeKeyValue(k, true, REG_NOTIFY_CHANGE_NAME | REG_NOTIFY_CHANGE_LAST_SET, None, false).is_err() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(40));
        }
    });
}

#[interface("6d5140c1-7436-11ce-8034-00aa006009fa")]
unsafe trait IProvider: IUnknown {
    unsafe fn QueryService(&self, service: *const GUID, id: *const GUID, out: *mut *mut c_void) -> HRESULT;
}
/// Changes with versions of Windows, and gets another id each time. So with this one it is what is written here.
#[interface("53f5ca0b-158f-4124-900c-057158060b27")]
unsafe trait IManager: IUnknown {
    unsafe fn GetCount(&self, n: *mut i32) -> HRESULT;
    unsafe fn MoveViewToDesktop(&self, view: *mut c_void, to: *mut c_void) -> HRESULT;
    unsafe fn CanViewMoveDesktops(&self, view: *mut c_void, can: *mut i32) -> HRESULT;
    unsafe fn GetCurrentDesktop(&self, out: *mut Option<IUnknown>) -> HRESULT;
    unsafe fn GetDesktops(&self, out: *mut Option<IUnknown>) -> HRESULT;
    unsafe fn GetAdjacentDesktop(&self, from: *mut c_void, way: i32, out: *mut Option<IUnknown>) -> HRESULT;
    unsafe fn SwitchDesktop(&self, to: *mut c_void) -> HRESULT;
    unsafe fn SwitchDesktopAndMoveForegroundView(&self, to: *mut c_void) -> HRESULT;
    unsafe fn CreateDesktop(&self, out: *mut Option<IUnknown>) -> HRESULT;
    unsafe fn MoveDesktop(&self, which: *mut c_void, to: i32) -> HRESULT;
    unsafe fn RemoveDesktop(&self, which: *mut c_void, then: *mut c_void) -> HRESULT;
    unsafe fn FindDesktop(&self, id: *const GUID, out: *mut Option<IUnknown>) -> HRESULT;
    unsafe fn GetDesktopSwitchIncludeExcludeViews(&self, which: *mut c_void, a: *mut Option<IUnknown>, b: *mut Option<IUnknown>) -> HRESULT;
    unsafe fn SetDesktopName(&self, which: *mut c_void, name: *mut c_void) -> HRESULT;
}
#[interface("1841c6d7-4f9d-42c0-af41-8747538f10e5")]
unsafe trait IViews: IUnknown {
    unsafe fn GetViews(&self, out: *mut Option<IUnknown>) -> HRESULT;
    unsafe fn GetViewsByZOrder(&self, out: *mut Option<IUnknown>) -> HRESULT;
    unsafe fn GetViewsByAppUserModelId(&self, id: PCWSTR, out: *mut Option<IUnknown>) -> HRESULT;
    unsafe fn GetViewForHwnd(&self, h: HWND, out: *mut Option<IUnknown>) -> HRESULT;
}
const SHELL: GUID = GUID::from_u128(0xC2F03A33_21F5_47FA_B4BB_156362A2F239);
const MANAGER: GUID = GUID::from_u128(0xC5E0CDCA_7B6E_41B2_9FC4_D93975CC467B);

unsafe fn service<T: Interface>(p: &IProvider, of: &GUID) -> Result<T> {
    unsafe {
        let mut out = std::ptr::null_mut();
        p.QueryService(of, &T::IID, &mut out).ok()?;
        Ok(T::from_raw(out))
    }
}
/// Slow, so not on the thread of the interface. An error on versions of Windows that do it in another way.
pub fn tell(c: &Cmd) -> Result<()> {
    unsafe {
        let p: IProvider = CoCreateInstance(&SHELL, None, CLSCTX_LOCAL_SERVER)?;
        let m: IManager = service(&p, &MANAGER)?;
        let got = |f: &dyn Fn(*mut Option<IUnknown>) -> HRESULT| {
            let mut out = None;
            f(&mut out).ok()?;
            out.ok_or(Error::from(E_FAIL))
        };
        let find = |id: u128| got(&|out| m.FindDesktop(&guid(id), out));
        match c {
            Cmd::Go(id) => m.SwitchDesktop(find(*id)?.as_raw()).ok(),
            Cmd::New => got(&|out| m.CreateDesktop(out)).map(drop),
            Cmd::Remove(id) => {
                let all = read().all;
                let at = all.iter().position(|d| d.id == *id).ok_or(Error::from(E_FAIL))?;
                // Its windows go to the one before, as with Windows itself. The last one stays.
                let then = all.get(if at == 0 { 1 } else { at - 1 }).ok_or(Error::from(E_FAIL))?;
                m.RemoveDesktop(find(*id)?.as_raw(), find(then.id)?.as_raw()).ok()
            }
            Cmd::Rename(id, name) => {
                let name = HSTRING::from(name.trim());
                m.SetDesktopName(find(*id)?.as_raw(), std::mem::transmute_copy(&name)).ok()
            }
            Cmd::Send(h, id) => {
                let views: IViews = service(&p, &IViews::IID)?;
                let view = got(&|out| views.GetViewForHwnd(hwnd(*h), out))?;
                m.MoveViewToDesktop(view.as_raw(), find(*id)?.as_raw()).ok()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ids_come_as_windows_writes_them() {
        let b = [0x1E, 0x45, 0x69, 0x0C, 0x2A, 0xAA, 0xFE, 0x46, 0x8A, 0x4E, 0x8F, 0x04, 0x41, 0x41, 0x2D, 0xC0];
        let v = ids(&[&b[..], &b, &[1, 2]].concat());
        assert_eq!((v.len(), format!("{:?}", guid(v[0]))), (2, "0C69451E-AA2A-46FE-8A4E-8F0441412DC0".to_string()));
    }
}
