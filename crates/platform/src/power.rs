//! Battery, power modes and plans, screen brightness.
use crate::Post;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Devices::Display::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::HMONITOR;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::Power::*;
use windows::Win32::System::SystemServices::{GUID_POWERSCHEME_PERSONALITY, NO_SUBGROUP_GUID};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::UI::WindowsAndMessaging::DEVICE_NOTIFY_CALLBACK;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Battery {
    pub percent: u8,
    pub charging: bool,
    pub plugged: bool,
    pub saver: bool,
    pub minutes: Option<u32>,
}
pub fn battery() -> Option<Battery> {
    let mut s = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut s).ok()? };
    // 128: no battery; 255: unknown.
    (s.BatteryFlag & 128 == 0 && s.BatteryFlag != 255 && s.BatteryLifePercent <= 100).then_some(Battery {
        percent: s.BatteryLifePercent,
        charging: s.BatteryFlag & 8 != 0,
        plugged: s.ACLineStatus == 1,
        saver: s.SystemStatusFlag == 1,
        minutes: (s.BatteryLifeTime != u32::MAX).then_some(s.BatteryLifeTime / 60),
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Efficiency,
    Balanced,
    Performance,
}
const EFFICIENCY: GUID = GUID::from_u128(0x961cc777_2547_4f9d_8174_7d86181b8a7a);
const BETTER: GUID = GUID::from_u128(0x3af9b8d9_7c97_431d_ad78_34a8bfea439f);
const BEST: GUID = GUID::from_u128(0xded574b5_45a0_4f42_8737_46345c09c238);

fn powrprof(name: PCSTR) -> Option<unsafe extern "system" fn() -> isize> {
    static DLL: OnceLock<Option<isize>> = OnceLock::new();
    let h = (*DLL.get_or_init(|| unsafe { LoadLibraryExW(w!("powrprof.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok().map(|h| h.0 as isize) }))?;
    unsafe { GetProcAddress(HMODULE(h as _), name) }
}
type Read = unsafe extern "system" fn(*mut GUID) -> u32;
type Write = unsafe extern "system" fn(*const GUID) -> u32;
/// What reads and writes the mode, belonging together. Newer versions of Windows remember one for the mains and one for
/// the battery, and what is in effect may be another: reading that would undo every choice in the interface.
fn modes() -> Option<(Read, Write)> {
    let own = match ac_plugged().unwrap_or(true) {
        true => (s!("PowerGetUserConfiguredACPowerMode"), s!("PowerSetUserConfiguredACPowerMode")),
        false => (s!("PowerGetUserConfiguredDCPowerMode"), s!("PowerSetUserConfiguredDCPowerMode")),
    };
    let set = s!("PowerSetActiveOverlayScheme");
    [own, (s!("PowerGetActualOverlayScheme"), set), (s!("PowerGetEffectiveOverlayScheme"), set)].into_iter().find_map(|(get, set)| unsafe {
        Some((std::mem::transmute::<unsafe extern "system" fn() -> isize, Read>(powrprof(get)?), std::mem::transmute::<unsafe extern "system" fn() -> isize, Write>(powrprof(set)?)))
    })
}
/// The slider in Windows' power settings. `None` when the current plan has no modes.
pub fn mode() -> Option<Mode> {
    let mut g = GUID::zeroed();
    (active_plan().is_none_or(|p| has_modes(&p)) && unsafe { modes()?.0(&mut g) } == 0).then_some(match g {
        EFFICIENCY => Mode::Efficiency,
        BEST | BETTER => Mode::Performance,
        _ => Mode::Balanced,
    })
}
fn set_mode(m: Mode) {
    let g = match m {
        Mode::Efficiency => EFFICIENCY,
        Mode::Balanced => GUID::zeroed(),
        Mode::Performance => BEST,
    };
    if let Some((_, write)) = modes() {
        unsafe { write(&g) };
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub id: u128,
    pub name: String,
    pub active: bool,
}
fn active_plan() -> Option<GUID> {
    unsafe {
        let mut p = std::ptr::null_mut();
        if PowerGetActiveScheme(None, &mut p).is_err() || p.is_null() {
            return None;
        }
        let g = *p;
        let _ = LocalFree(Some(HLOCAL(p as _)));
        Some(g)
    }
}
/// Every plan is of one of three kinds, also those of its maker: saving, fast or balanced. Only the last has modes, but
/// asked for the mode of another one Windows says "balanced".
fn has_modes(plan: &GUID) -> bool {
    let mut kind = 2;
    let _ = unsafe { PowerReadACValueIndex(None, Some(plan), Some(&NO_SUBGROUP_GUID), Some(&GUID_POWERSCHEME_PERSONALITY), &mut kind) };
    kind == 2
}
pub fn plans() -> Vec<Plan> {
    unsafe {
        let active = active_plan();
        let mut out = vec![];
        for i in 0.. {
            let (mut g, mut n) = (GUID::zeroed(), 16u32);
            if PowerEnumerate(None, None, None, ACCESS_SCHEME, i, Some(&mut g as *mut _ as _), &mut n).is_err() {
                break;
            }
            let (mut b, mut n) = ([0u16; 256], 512u32);
            if PowerReadFriendlyName(None, Some(&g), None, None, Some(b.as_mut_ptr() as _), &mut n).is_ok() {
                out.push(Plan { id: g.to_u128(), name: crate::util::text(&b), active: Some(g) == active });
            }
        }
        out
    }
}
fn set_plan(id: u128) {
    let _ = unsafe { PowerSetActiveScheme(None, Some(&GUID::from_u128(id))) };
}

#[derive(Clone, Copy, Debug)]
pub enum Pick {
    Refresh,
    Mode(Mode),
    Plan(u128),
}
/// Sets and tells the mode and the plans away from the interface: Windows takes a third of a second to say which mode is on.
pub fn schemes(post: Post<(Option<Mode>, Vec<Plan>)>) -> Sender<Pick> {
    let (tx, rx) = channel::<Pick>();
    crate::util::thread("schemes", move || {
        let mut next = rx.recv().ok();
        while let Some(first) = next {
            for p in std::iter::once(first).chain(rx.try_iter()) {
                match p {
                    Pick::Refresh => {}
                    Pick::Mode(m) => set_mode(m),
                    Pick::Plan(id) => set_plan(id),
                }
            }
            let now = (mode(), plans());
            // What was picked meanwhile makes this answer an old one.
            next = rx.try_recv().ok();
            if next.is_none() {
                post(now);
                next = rx.recv().ok();
            }
        }
    });
    tx
}

/// One screen whose brightness can be changed, 0–1.
#[derive(Clone, Debug, PartialEq)]
pub struct Screen {
    pub monitor: isize,
    pub level: f32,
}
#[derive(Clone, Copy, Debug)]
pub enum Cmd {
    Refresh,
    Set(isize, f32),
    /// Windows says how bright the panel is now, 0–100.
    Told(u32),
}
/// How bright the screens are.
#[derive(Clone, Debug, PartialEq)]
pub struct Light {
    pub screens: Vec<Screen>,
    /// This one was changed by somebody else: the keys of the laptop, or Windows.
    pub turned: Option<isize>,
}
/// Every change of the panel's brightness, also those by its keys, and once at the beginning.
fn listen(tx: Sender<Cmd>) {
    unsafe extern "system" fn told(tx: *const c_void, _: u32, s: *const c_void) -> u32 {
        unsafe {
            let (tx, s) = (&*(tx as *const Sender<Cmd>), &*(s as *const POWERBROADCAST_SETTING));
            if s.DataLength >= 4 {
                let level = (s.Data.as_ptr() as *const u32).read_unaligned();
                crate::bubble::told(level);
                let _ = tx.send(Cmd::Told(level));
            }
        }
        0
    }
    const BRIGHTNESS: GUID = GUID::from_u128(0xaded5e82_b909_4619_9949_f5d71dac0bcb);
    // For as long as the program runs.
    let tx = Box::into_raw(Box::new(tx));
    let to = DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS { Callback: Some(told), Context: tx as _ };
    let mut handle = std::ptr::null_mut();
    unsafe {
        let _ = PowerSettingRegisterNotification(&BRIGHTNESS, DEVICE_NOTIFY_CALLBACK, HANDLE(&to as *const _ as _), &mut handle);
    }
}
/// Tells what Windows says about our own changes from what somebody else did. Windows does not always say things in their
/// order: what was a moment ago may come once more after what is now.
#[derive(Default)]
struct Heard {
    /// How bright the panel is, or is about to be. The panel itself may take some milliseconds to say so.
    level: Option<u32>,
    /// Windows has said so too. If not, the driver may have lost what it was told.
    sure: bool,
    plugged: Option<bool>,
    /// What it was lately, whoever wanted it.
    lately: Vec<(u32, Instant)>,
}
#[derive(Debug, PartialEq)]
enum News {
    No,
    /// Somebody else turned it.
    Turned,
    /// An old word, or somebody has gone back to where it was. The panel knows.
    Unsure,
}
impl Heard {
    fn set(&mut self, level: u32) {
        let was = self.level.replace(level);
        self.sure &= was == Some(level);
        self.lately.retain(|l| l.1.elapsed() < ECHO && l.0 != level && Some(l.0) != was);
        self.lately.extend(was.into_iter().chain([level]).map(|l| (l, Instant::now())));
    }
    fn hear(&mut self, level: u32, plugged: Option<bool>) -> News {
        let first = self.level.is_none();
        // Each source of power has a brightness of its own.
        let source = std::mem::replace(&mut self.plugged, plugged) != plugged;
        let news = match () {
            _ if self.level == Some(level) => News::No,
            _ if first || source => News::No,
            _ if self.lately.iter().any(|l| l.0 == level && l.1.elapsed() < ECHO) => return News::Unsure,
            _ => News::Turned,
        };
        self.set(level);
        self.sure = true;
        news
    }
    /// What the panel says when all is quiet. Whether that is something new.
    fn settle(&mut self, level: u32) -> bool {
        let new = self.sure && self.level != Some(level);
        if new {
            self.set(level);
            self.sure = true;
        }
        new
    }
}
/// By then Windows has said everything about a change.
const ECHO: Duration = Duration::from_millis(1000);
/// By then the panel says how bright it is, also after a slider.
const QUIET: Duration = Duration::from_millis(300);

const QUERY: u32 = 0x23_0498;
const SET: u32 = 0x23_049C;
fn ac_plugged() -> Option<bool> {
    let mut s = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut s).ok()? };
    match s.ACLineStatus {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}
fn panel_level(b: [u8; 3], plugged: Option<bool>) -> f32 {
    let raw = match b[0] {
        1 => b[1],
        2 => b[2],
        _ if plugged == Some(false) => b[2],
        _ => b[1],
    };
    raw.min(100) as f32 / 100.0
}
/// The laptop's own panel.
fn panel(set: Option<f32>) -> Option<f32> {
    unsafe {
        let h = CreateFileW(w!(r"\\.\LCD"), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, Default::default(), None).ok()?;
        let mut n = 0u32;
        let r = if let Some(v) = set {
            let v = v.clamp(0.0, 1.0);
            let p = (v * 100.0).round() as u8;
            let b = [3u8, p, p];
            DeviceIoControl(h, SET, Some(b.as_ptr() as _), 3, None, 0, Some(&mut n), None).ok().map(|_| v)
        } else {
            let mut b = [0u8; 3];
            DeviceIoControl(h, QUERY, None, 0, Some(b.as_mut_ptr() as _), 3, Some(&mut n), None).ok().filter(|_| n == 3).map(|_| panel_level(b, ac_plugged()))
        };
        let _ = CloseHandle(h);
        r
    }
}
/// A monitor on a cable, through DDC/CI. Each call takes tens of milliseconds.
fn external(m: isize, set: Option<f32>) -> Option<f32> {
    unsafe {
        let m = HMONITOR(m as _);
        let mut n = 0;
        GetNumberOfPhysicalMonitorsFromHMONITOR(m, &mut n).ok()?;
        let mut v = vec![PHYSICAL_MONITOR::default(); n as usize];
        GetPhysicalMonitorsFromHMONITOR(m, &mut v).ok()?;
        let mut out = None;
        for p in &v {
            let h = p.hPhysicalMonitor;
            let (mut lo, mut now, mut hi) = (0, 0, 0);
            if GetMonitorBrightness(h, &mut lo, &mut now, &mut hi) != 0 && hi > lo {
                out = Some((now.saturating_sub(lo)) as f32 / (hi - lo) as f32);
                if let Some(x) = set {
                    SetMonitorBrightness(h, lo + ((hi - lo) as f32 * x).round() as u32);
                    out = set;
                }
            }
        }
        let _ = DestroyPhysicalMonitors(&v);
        out
    }
}

/// Is a screen wired into the computer itself, going by how Windows says it is connected?
fn built_in(t: DISPLAYCONFIG_VIDEO_OUTPUT_TECHNOLOGY) -> bool {
    [DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL, DISPLAYCONFIG_OUTPUT_TECHNOLOGY_LVDS, DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EMBEDDED, DISPLAYCONFIG_OUTPUT_TECHNOLOGY_UDI_EMBEDDED].contains(&t)
}
/// The names (`\\.\DISPLAY1`) of the screens in use that are built in. `None` when Windows does not say.
fn built_in_names() -> Option<Vec<String>> {
    unsafe {
        let (mut np, mut nm) = (0, 0);
        GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut np, &mut nm).ok().ok()?;
        let (mut paths, mut modes) = (vec![DISPLAYCONFIG_PATH_INFO::default(); np as usize], vec![DISPLAYCONFIG_MODE_INFO::default(); nm as usize]);
        QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut np, paths.as_mut_ptr(), &mut nm, modes.as_mut_ptr(), None).ok().ok()?;
        paths.truncate(np as usize);
        let mut out = vec![];
        for p in paths.iter().filter(|p| built_in(p.targetInfo.outputTechnology)) {
            let mut n = DISPLAYCONFIG_SOURCE_DEVICE_NAME::default();
            n.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME;
            n.header.size = size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32;
            n.header.adapterId = p.sourceInfo.adapterId;
            n.header.id = p.sourceInfo.id;
            if DisplayConfigGetDeviceInfo(&mut n.header) == 0 {
                out.push(crate::util::text(&n.viewGdiDeviceName));
            }
        }
        Some(out)
    }
}
/// The monitor that is the laptop's own panel. It need not be the main one: with a big screen on the desk it seldom is.
fn own_panel(all: &[crate::util::Monitor], names: Option<&[String]>) -> Option<isize> {
    match names {
        Some(n) => all.iter().find(|m| n.contains(&m.name)).map(|m| m.id),
        None => all.iter().find(|m| m.primary || all.len() == 1).map(|m| m.id),
    }
}

/// Windows counts the brightness of ordinary content on an HDR screen in thousandths of 80 nits.
/// Its own slider has a hundred steps, from 80 to 480 nits.
const DIMMEST: u32 = 1000;
const STEP: u32 = 50;
fn level_of(white: u32) -> f32 {
    (white.saturating_sub(DIMMEST) as f32 / STEP as f32 / 100.0).min(1.0)
}
fn white_of(level: f32) -> u32 {
    DIMMEST + STEP * (level.clamp(0.0, 1.0) * 100.0).round() as u32
}

/// `DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO_2`, which tells HDR from a wide range of colours.
#[repr(C)]
struct ColorInfo {
    header: DISPLAYCONFIG_DEVICE_INFO_HEADER,
    flags: u32,
    encoding: u32,
    bits: u32,
    mode: u32,
}
#[repr(C)]
struct SetWhite {
    header: DISPLAYCONFIG_DEVICE_INFO_HEADER,
    white: u32,
    last: u8,
}
const COLOR_INFO: i32 = 15;
const HDR: u32 = 2;
/// Not documented, though Twinkle Tray uses it too. So the answer is always checked.
const SET_WHITE: i32 = 0xFFFF_FFEE_u32 as i32;
static REFUSED: AtomicBool = AtomicBool::new(false);

fn header<T>(kind: i32, t: &DISPLAYCONFIG_PATH_TARGET_INFO) -> DISPLAYCONFIG_DEVICE_INFO_HEADER {
    DISPLAYCONFIG_DEVICE_INFO_HEADER { r#type: DISPLAYCONFIG_DEVICE_INFO_TYPE(kind), size: size_of::<T>() as u32, adapterId: t.adapterId, id: t.id }
}
/// Whether a target shows HDR right now. Versions of Windows without the newer question only know "advanced colour".
fn shows_hdr(t: &DISPLAYCONFIG_PATH_TARGET_INFO) -> bool {
    unsafe {
        let mut c = ColorInfo { header: header::<ColorInfo>(COLOR_INFO, t), flags: 0, encoding: 0, bits: 0, mode: 0 };
        if DisplayConfigGetDeviceInfo(&mut c.header) == 0 {
            return c.mode == HDR;
        }
        let kind = DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO.0;
        let mut c = DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO { header: header::<DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO>(kind, t), ..Default::default() };
        DisplayConfigGetDeviceInfo(&mut c.header) == 0 && c.Anonymous.value & 2 != 0
    }
}
/// The targets behind a screen on a cable that shows HDR; more than one when it is duplicated.
fn hdr_targets(m: isize) -> Vec<DISPLAYCONFIG_PATH_TARGET_INFO> {
    let Some(screen) = crate::util::monitors().into_iter().find(|s| s.id == m) else { return vec![] };
    unsafe {
        let (mut n, mut k) = (0, 0);
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut n, &mut k) != ERROR_SUCCESS {
            return vec![];
        }
        let (mut paths, mut modes) = (vec![DISPLAYCONFIG_PATH_INFO::default(); n as usize], vec![DISPLAYCONFIG_MODE_INFO::default(); k as usize]);
        if QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut n, paths.as_mut_ptr(), &mut k, modes.as_mut_ptr(), None) != ERROR_SUCCESS {
            return vec![];
        }
        paths.truncate(n as usize);
        let here = |p: &DISPLAYCONFIG_PATH_INFO| {
            let header = DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                size: size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
                adapterId: p.sourceInfo.adapterId,
                id: p.sourceInfo.id,
            };
            let mut s = DISPLAYCONFIG_SOURCE_DEVICE_NAME { header, ..Default::default() };
            DisplayConfigGetDeviceInfo(&mut s.header) == 0 && crate::util::text(&s.viewGdiDeviceName) == screen.name
        };
        // The panel of a laptop keeps its own brightness, with HDR too.
        paths.iter().filter(|p| here(p)).map(|p| p.targetInfo).filter(|t| !built_in(t.outputTechnology) && shows_hdr(t)).collect()
    }
}
/// A screen that shows HDR. Some of them take a brightness over the cable and then do nothing with it, so
/// this is the one Windows has for ordinary content, as in Settings → Display → HDR.
fn hdr(m: isize, set: Option<f32>) -> Option<f32> {
    if REFUSED.load(Ordering::Relaxed) {
        return None;
    }
    let mut out = None;
    for t in hdr_targets(m) {
        unsafe {
            if let Some(v) = set {
                let s = SetWhite { header: header::<SetWhite>(SET_WHITE, &t), white: white_of(v), last: 1 };
                if DisplayConfigSetDeviceInfo(&s.header) != 0 {
                    REFUSED.store(true, Ordering::Relaxed);
                    return None;
                }
                out = set;
            } else {
                let kind = DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL.0;
                let mut w = DISPLAYCONFIG_SDR_WHITE_LEVEL { header: header::<DISPLAYCONFIG_SDR_WHITE_LEVEL>(kind, &t), ..Default::default() };
                if DisplayConfigGetDeviceInfo(&mut w.header) == 0 {
                    out = Some(level_of(w.SDRWhiteLevel));
                }
            }
        }
    }
    out
}

/// The laptop panel is asked as such first; everything else only by way of its own cable, never by way of the panel.
fn level(m: isize, own: Option<isize>, set: Option<f32>) -> Option<f32> {
    (own == Some(m)).then(|| panel(set)).flatten().or_else(|| hdr(m, set)).or_else(|| external(m, set))
}

/// Between two brightnesses of the panel, and until the last is repeated.
const PACE: Duration = Duration::from_millis(80);
const REST: Duration = Duration::from_millis(500);
/// So long after a brightness of ours Windows may slip back.
const SLIP: Duration = Duration::from_millis(250);

pub fn brightness(post: Post<Light>) -> Sender<Cmd> {
    let (tx, rx) = channel::<Cmd>();
    listen(tx.clone());
    crate::util::thread("brightness", move || {
        let own = |all: &[crate::util::Monitor]| own_panel(all, built_in_names().as_deref());
        // Some graphics drivers fade towards a brightness and lose what they are told meanwhile, so the last
        // word is said once more when the slider rests.
        let mut again: Option<(f32, Instant)> = None;
        // When to ask the panel. Until then nothing is said again: it may be what somebody has just changed.
        let mut ask: Option<Instant> = None;
        let mut heard = Heard::default();
        loop {
            let first = match ask.or(again.map(|a| a.1)) {
                None => rx.recv().ok(),
                Some(t) => match rx.recv_timeout(t.saturating_duration_since(Instant::now())) {
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => None,
                    r => r.ok(),
                },
            };
            let (mut look, mut turned, mut set) = (false, false, vec![]);
            if first.is_none() {
                if ask.take().is_some() {
                    if panel(None).is_some_and(|v| heard.settle((v * 100.0).round() as u32)) {
                        (turned, look, again) = (true, true, None);
                    }
                } else if let Some((v, _)) = again.take() {
                    panel(Some(v));
                } else {
                    break;
                }
            }
            // A dragged slider sends many values; only the last one for each screen matters.
            for c in first.into_iter().chain(rx.try_iter()) {
                match c {
                    Cmd::Refresh => look = true,
                    Cmd::Told(v) => match heard.hear(v, ac_plugged()) {
                        News::No => {}
                        // Right after ours Windows may go back to the one before it. Ours will be repeated.
                        News::Unsure if again.is_some_and(|a| a.1 > Instant::now() + REST - SLIP) => {}
                        News::Unsure => ask = Some(Instant::now() + QUIET),
                        News::Turned => {
                            // Whoever pressed the keys had the last word.
                            (turned, look, again, ask) = (true, true, None, None);
                            set.clear();
                        }
                    },
                    Cmd::Set(m, v) => {
                        set.retain(|s: &(isize, f32)| s.0 != m);
                        set.push((m, v.clamp(0.0, 1.0)));
                    }
                }
            }
            let mine = if set.is_empty() { None } else { own(&crate::util::monitors()) };
            for (m, v) in set {
                if mine == Some(m) {
                    heard.set((v * 100.0).round() as u32);
                }
                if level(m, mine, Some(v)).is_some() && mine == Some(m) {
                    again = Some((v, Instant::now() + REST));
                    ask = ask.map(|_| Instant::now() + QUIET);
                    std::thread::sleep(PACE);
                }
            }
            if look {
                let all = crate::util::monitors();
                let mine = own(&all);
                let screens = all
                    .iter()
                    .filter_map(|m| level(m.id, mine, None).map(|level| Screen { monitor: m.id, level: heard.level.filter(|_| mine == Some(m.id)).map_or(level, |v| v.min(100) as f32 / 100.0) }))
                    .collect();
                post(Light { screens, turned: mine.filter(|_| turned) });
            }
        }
    });
    tx
}

#[cfg(test)]
mod tests {
    use super::*;
    fn screen(id: isize, name: &str, primary: bool) -> crate::util::Monitor {
        crate::util::Monitor { id, name: name.into(), x: 0, y: 0, w: 1920, h: 1200, scale: 1.0, primary }
    }
    #[test]
    fn there_is_a_way_to_read_the_mode() {
        let (read, _) = modes().unwrap();
        assert_eq!(unsafe { read(&mut GUID::zeroed()) }, 0);
    }
    #[test]
    fn the_keys_are_told_from_our_own_slider() {
        let on = Some(true);
        let mut h = Heard::default();
        assert_eq!(h.hear(30, on), News::No, "how it is at the beginning");
        assert_eq!(h.hear(40, on), News::Turned);
        assert_eq!(h.hear(40, on), News::No);
        for v in [50, 60, 70] {
            h.set(v);
        }
        assert_eq!((h.hear(60, on), h.hear(70, on)), (News::Unsure, News::No), "our own, one of them late");
        assert_eq!(h.level, Some(70), "an old word changes nothing");
        assert!(!h.settle(70));
        assert_eq!(h.hear(60, on), News::Unsure);
        assert!(h.settle(60), "a key did go back there");
        assert_eq!(h.hear(80, on), News::Turned);
        h.set(90);
        assert_eq!(h.hear(80, on), News::Unsure, "what it was before the finger came");
        assert!(!h.settle(80) && h.level == Some(90), "the driver has lost it, and will be told again");
        assert_eq!((h.hear(20, Some(false)), h.level), (News::No, Some(20)), "the plug was pulled");
        assert_eq!(h.hear(10, Some(false)), News::Turned);
    }
    #[test]
    fn the_laptop_panel_need_not_be_the_main_screen() {
        let desk = [screen(1, "D2", true), screen(2, "D1", false)];
        assert_eq!(own_panel(&desk, Some(&["D1".to_string()])), Some(2));
        assert_eq!(own_panel(&desk, Some(&[])), None, "lid shut, or a desktop computer");
        assert_eq!(own_panel(&desk, None), Some(1));
        assert_eq!(own_panel(&desk[1..], None), Some(2));
    }
    #[test]
    fn brightness_of_an_hdr_screen_is_that_of_the_windows_slider() {
        assert_eq!((level_of(1000), level_of(3500), level_of(6000)), (0.0, 0.5, 1.0));
        assert_eq!((white_of(0.0), white_of(0.5), white_of(1.0)), (1000, 3500, 6000));
        assert_eq!((level_of(0), level_of(9000), white_of(-1.0), white_of(2.0)), (0.0, 1.0, 1000, 6000));
        for n in 0..=100 {
            assert_eq!(white_of(level_of(1000 + 50 * n)), 1000 + 50 * n);
        }
    }
    #[test]
    fn panel_brightness_follows_policy_and_power_source() {
        assert_eq!((panel_level([1, 30, 70], Some(true)), panel_level([1, 30, 70], Some(false)), panel_level([1, 30, 70], None)), (0.3, 0.3, 0.3));
        assert_eq!((panel_level([2, 30, 70], Some(true)), panel_level([2, 30, 70], Some(false)), panel_level([2, 30, 70], None)), (0.7, 0.7, 0.7));
        assert_eq!((panel_level([3, 30, 70], Some(true)), panel_level([3, 30, 70], Some(false)), panel_level([3, 30, 70], None)), (0.3, 0.7, 0.3));
        assert_eq!((panel_level([1, 150, 20], Some(false)), panel_level([2, 20, 255], Some(true))), (1.0, 1.0));
        assert_eq!((panel_level([3, 200, 120], Some(true)), panel_level([3, 200, 120], Some(false)), panel_level([3, 200, 120], None)), (1.0, 1.0, 1.0));
    }
    #[test]
    fn structures_have_the_size_windows_expects() {
        assert_eq!((size_of::<ColorInfo>(), size_of::<SetWhite>()), (36, 28));
    }
}
