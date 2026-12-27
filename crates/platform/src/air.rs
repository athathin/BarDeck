//! Airplane mode, the hotspot of this computer, and connections through a VPN. Looked at only while they are shown.
#![allow(non_snake_case)] // The names of Windows.
use crate::util::{reg_u32, text};
use std::ffi::c_void;
use windows::core::*;
use windows::Networking::Connectivity::NetworkInformation;
use windows::Networking::NetworkOperators::*;
use windows::Win32::NetworkManagement::Rras::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::HKEY_LOCAL_MACHINE;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Air {
    pub airplane: bool,
    /// Whether it is on, if this computer can be one now.
    pub hotspot: Option<bool>,
    pub vpns: Vec<Vpn>,
    /// Whether the night light is on, if that can be told.
    pub night: Option<bool>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Vpn {
    pub name: String,
    pub on: bool,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Cmd {
    Airplane(bool),
    Hotspot(bool),
    Vpn(String, bool),
    Night(bool),
}

#[interface("db3afbfb-08e6-46c6-aa70-bf9a34c30ab7")]
unsafe trait IRadios: IUnknown {
    unsafe fn IsRMSupported(&self, yes: *mut u32) -> HRESULT;
    unsafe fn GetUIRadioInstances(&self, out: *mut Option<IUnknown>) -> HRESULT;
    unsafe fn GetSystemRadioState(&self, on: *mut i32, other: *mut i32, why: *mut i32) -> HRESULT;
    unsafe fn SetSystemRadioState(&self, on: i32) -> HRESULT;
}
const RADIOS: GUID = GUID::from_u128(0x581333F6_28DB_41BE_BC7A_FF201F12F3F6);

fn airplane(on: bool) -> Result<()> {
    unsafe {
        let r: IRadios = CoCreateInstance(&RADIOS, None, CLSCTX_ALL)?;
        // It asks for the state of the radios.
        r.SetSystemRadioState(!on as i32).ok()
    }
}
fn tethering() -> Result<NetworkOperatorTetheringManager> {
    NetworkOperatorTetheringManager::CreateFromConnectionProfile(&NetworkInformation::GetInternetConnectionProfile()?)
}
fn hotspot(on: bool) -> Result<()> {
    let m = tethering()?;
    let r = if on { m.StartTetheringAsync()?.join()? } else { m.StopTetheringAsync()?.join()? };
    if r.Status()? == TetheringOperationStatus::Success {
        Ok(())
    } else {
        Err(Error::new(windows::Win32::Foundation::E_FAIL, r.AdditionalErrorMessage()?.to_string()))
    }
}

/// Windows says how much room it needs. Lists of nothing are fine.
fn list<T: Clone>(empty: T, ask: impl Fn(*mut T, &mut u32, &mut u32) -> u32) -> Vec<T> {
    let (mut size, mut n) = (0, 0);
    ask(std::ptr::null_mut(), &mut size, &mut n);
    if size == 0 {
        return vec![];
    }
    let mut v = vec![empty; (size as usize).div_ceil(size_of::<T>())];
    size = (v.len() * size_of::<T>()) as u32;
    let ok = ask(v.as_mut_ptr(), &mut size, &mut n) == 0;
    v.truncate(if ok { n as usize } else { 0 });
    v
}
fn lines() -> Vec<RASCONNW> {
    let one = RASCONNW { dwSize: size_of::<RASCONNW>() as u32, ..Default::default() };
    list(one, |p, size, n| unsafe { RasEnumConnectionsW(Some(p), size, n) })
}
fn vpns() -> Vec<Vpn> {
    let one = RASENTRYNAMEW { dwSize: size_of::<RASENTRYNAMEW>() as u32, ..Default::default() };
    let on: Vec<String> = lines().iter().map(|l| text(&{ l.szEntryName })).collect();
    list(one, |p, size, n| unsafe { RasEnumEntriesW(None, None, Some(p), size, n) }).iter().map(|e| text(&{ e.szEntryName })).map(|name| Vpn { on: on.contains(&name), name }).collect()
}
fn vpn(name: &str, on: bool) -> Result<()> {
    unsafe {
        let check = |e: u32| if e == 0 { Ok(()) } else { Err(Error::from(HRESULT::from_win32(e))) };
        if !on {
            let line = lines().into_iter().find(|l| text(&{ l.szEntryName }) == name).map(|l| l.hrasconn);
            return line.map_or(Ok(()), |l| check(RasHangUpW(l)));
        }
        let mut p = RASDIALPARAMSW { dwSize: size_of::<RASDIALPARAMSW>() as u32, ..Default::default() };
        let mut to = [0u16; 257];
        for (a, b) in to.iter_mut().zip(name.encode_utf16().take(256)) {
            *a = b;
        }
        p.szEntryName = to;
        // With the name and password Windows keeps for it.
        let mut has = windows::core::BOOL(0);
        check(RasGetEntryDialParamsW(None, &mut p, &mut has))?;
        let mut line = HRASCONN::default();
        let r = check(RasDialW(None, None, &p, 0, None::<*const c_void>, &mut line));
        if r.is_err() && !line.is_invalid() {
            // Half a line would block the next try.
            let _ = RasHangUpW(line);
        }
        r
    }
}

/// Takes a while, like `tell`.
pub fn look() -> Air {
    let radios = reg_u32(HKEY_LOCAL_MACHINE, r"SYSTEM\CurrentControlSet\Control\RadioManagement\SystemRadioState", "");
    let m = tethering().ok();
    let state = m.as_ref().and_then(|m| m.TetheringOperationalState().ok());
    let on = state.map(|s| s == TetheringOperationalState::On);
    Air { airplane: radios == Some(1), hotspot: on, vpns: vpns(), night: crate::night::read() }
}
pub fn tell(c: &Cmd) -> Result<()> {
    match c {
        Cmd::Airplane(on) => airplane(*on),
        Cmd::Hotspot(on) => hotspot(*on),
        Cmd::Vpn(name, on) => vpn(name, *on),
        Cmd::Night(on) => crate::night::set(*on),
    }
}
