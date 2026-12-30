//! Small helpers shared by the other modules.
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::*;
use windows::Win32::System::Time::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub fn hwnd(h: isize) -> HWND {
    HWND(h as _)
}
pub fn id(h: HWND) -> isize {
    h.0 as isize
}
/// Text of a fixed-size, zero-terminated buffer.
pub fn text(buf: &[u16]) -> String {
    String::from_utf16_lossy(&buf[..buf.iter().position(|c| *c == 0).unwrap_or(buf.len())])
}
/// Take over a string allocated by COM.
pub fn take(p: PWSTR) -> String {
    unsafe {
        if p.is_null() {
            return String::new();
        }
        let s = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as _));
        s
    }
}

/// `%LOCALAPPDATA%\BarDeck`, or `BARDECK_HOME` for tests and portable use.
pub fn data_dir() -> PathBuf {
    if let Some(p) = std::env::var_os("BARDECK_HOME") {
        return p.into();
    }
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join(bardeck_core::APP)
}

/// The desktop's folder, which may be in OneDrive.
pub fn desktop() -> Option<std::path::PathBuf> {
    use windows::Win32::UI::Shell::{FOLDERID_Desktop, SHGetKnownFolderPath, KF_FLAG_DEFAULT};
    unsafe { SHGetKnownFolderPath(&FOLDERID_Desktop, KF_FLAG_DEFAULT, None) }.ok().map(|p| take(p).into())
}
/// Where Windows keeps screenshots.
pub fn screenshots() -> windows::core::Result<PathBuf> {
    use windows::Win32::UI::Shell::{FOLDERID_Screenshots, SHGetKnownFolderPath, KF_FLAG_CREATE};
    unsafe { SHGetKnownFolderPath(&FOLDERID_Screenshots, KF_FLAG_CREATE, None) }.map(|p| take(p).into())
}

/// Windows has put an update in place that waits for a restart.
pub fn restart_wanted() -> bool {
    let mut k = HKEY::default();
    let path = w!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\WindowsUpdate\Auto Update\RebootRequired");
    unsafe {
        let there = RegOpenKeyExW(HKEY_LOCAL_MACHINE, path, None, KEY_READ, &mut k).is_ok();
        if there {
            let _ = RegCloseKey(k);
        }
        there
    }
}

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}
const EPOCH: i64 = 11_644_473_600;
/// Seconds of local time for a moment in UTC, daylight saving included.
pub fn to_local(utc: i64) -> i64 {
    converted(utc, |s, l| unsafe { SystemTimeToTzSpecificLocalTime(None, s, l) })
}
fn converted(utc: i64, how: impl Fn(&SYSTEMTIME, &mut SYSTEMTIME) -> Result<()>) -> i64 {
    unsafe {
        let t = ((utc + EPOCH) * 10_000_000) as u64;
        let ft = FILETIME { dwLowDateTime: t as u32, dwHighDateTime: (t >> 32) as u32 };
        let (mut s, mut l, mut out) = (SYSTEMTIME::default(), SYSTEMTIME::default(), FILETIME::default());
        if FileTimeToSystemTime(&ft, &mut s).is_err() || how(&s, &mut l).is_err() || SystemTimeToFileTime(&l, &mut out).is_err() {
            return utc;
        }
        ((out.dwHighDateTime as u64) << 32 | out.dwLowDateTime as u64) as i64 / 10_000_000 - EPOCH
    }
}
/// The rules of a time zone.
pub type Zone = DYNAMIC_TIME_ZONE_INFORMATION;
/// The time zones of Windows: how it calls them, and the names it shows.
pub fn zones() -> Vec<(String, String)> {
    let mut out = vec![];
    let mut z = Zone::default();
    for i in 0.. {
        if unsafe { EnumDynamicTimeZoneInformation(i, &mut z) } != 0 {
            break;
        }
        let id = text(&z.TimeZoneKeyName);
        let name = reg_text(HKEY_LOCAL_MACHINE, &format!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Time Zones\{id}"), "Display").unwrap_or_else(|| id.clone());
        out.push((id, name));
    }
    out
}
/// The rules of one of them, for [`time_in`].
pub fn zone(id: &str) -> Option<Zone> {
    let mut z = Zone::default();
    (0..).take_while(|i| unsafe { EnumDynamicTimeZoneInformation(*i, &mut z) } == 0 && text(&z.TimeZoneKeyName) != id).count();
    (text(&z.TimeZoneKeyName) == id).then_some(z)
}
/// Seconds of local time there.
pub fn time_in(z: &Zone, utc: i64) -> i64 {
    converted(utc, |s, l| unsafe { SystemTimeToTzSpecificLocalTimeEx(Some(z), s, l) })
}
pub fn local_now() -> i64 {
    to_local(now())
}

pub fn reg_u32(root: HKEY, path: &str, name: &str) -> Option<u32> {
    let (mut v, mut n) = (0u32, 4u32);
    unsafe { RegGetValueW(root, &HSTRING::from(path), &HSTRING::from(name), RRF_RT_REG_DWORD, None, Some(&mut v as *mut _ as _), Some(&mut n)) }.is_ok().then_some(v)
}
pub fn reg_bytes(root: HKEY, path: &str, name: &str) -> Option<Vec<u8>> {
    let (path, name) = (HSTRING::from(path), HSTRING::from(name));
    unsafe {
        let mut n = 0u32;
        RegGetValueW(root, &path, &name, RRF_RT_ANY, None, None, Some(&mut n)).ok().ok()?;
        let mut v = vec![0u8; n as usize];
        RegGetValueW(root, &path, &name, RRF_RT_ANY, None, Some(v.as_mut_ptr() as _), Some(&mut n)).ok().ok()?;
        v.truncate(n as usize);
        Some(v)
    }
}
/// The names of the keys under a key.
pub fn reg_keys(root: HKEY, path: &str) -> Vec<String> {
    let mut out = vec![];
    unsafe {
        let mut k = HKEY::default();
        if RegOpenKeyExW(root, &HSTRING::from(path), None, KEY_READ, &mut k).is_ok() {
            // No key has a longer name.
            let (mut b, mut n) = ([0u16; 256], 256);
            while RegEnumKeyExW(k, out.len() as u32, Some(PWSTR(b.as_mut_ptr())), &mut n, None, None, None, None).is_ok() {
                out.push(String::from_utf16_lossy(&b[..n as usize]));
                n = 256;
            }
            let _ = RegCloseKey(k);
        }
    }
    out
}
pub fn reg_text(root: HKEY, path: &str, name: &str) -> Option<String> {
    let b = reg_bytes(root, path, name)?;
    Some(text(&b.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect::<Vec<_>>()))
}
/// Live host backdrop blur requires Windows 11 (build 22000+).
pub fn win11() -> bool {
    reg_text(HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", "CurrentBuildNumber").and_then(|s| s.parse::<u32>().ok()).is_some_and(|b| b >= 22000)
}
pub fn reg_set_text(root: HKEY, path: &str, name: &str, value: &str) -> Result<()> {
    let v: Vec<u16> = value.encode_utf16().chain([0]).collect();
    unsafe { RegSetKeyValueW(root, &HSTRING::from(path), &HSTRING::from(name), REG_SZ.0, Some(v.as_ptr() as _), v.len() as u32 * 2).ok() }
}
pub fn reg_set_u32(root: HKEY, path: &str, name: &str, value: u32) -> Result<()> {
    unsafe { RegSetKeyValueW(root, &HSTRING::from(path), &HSTRING::from(name), REG_DWORD.0, Some(&value as *const _ as _), 4).ok() }
}
pub fn reg_set_bytes(root: HKEY, path: &str, name: &str, value: &[u8]) -> Result<()> {
    unsafe { RegSetKeyValueW(root, &HSTRING::from(path), &HSTRING::from(name), REG_BINARY.0, Some(value.as_ptr() as _), value.len() as u32).ok() }
}
pub fn reg_delete(root: HKEY, path: &str, name: &str) {
    unsafe {
        let _ = RegDeleteKeyValueW(root, &HSTRING::from(path), &HSTRING::from(name));
    }
}

/// Removes a key and everything in it.
pub fn reg_delete_tree(root: HKEY, path: &str) {
    unsafe {
        let _ = RegDeleteTreeW(root, &HSTRING::from(path));
    }
}
/// The old eight-letter form of a path, which has no spaces; the path itself where there is none.
pub fn short_path(p: &std::path::Path) -> String {
    let mut b = [0u16; 1024];
    let n = unsafe { windows::Win32::Storage::FileSystem::GetShortPathNameW(&HSTRING::from(p.as_os_str()), Some(&mut b)) } as usize;
    let long = p.to_string_lossy();
    if n == 0 || n >= b.len() || !long.contains(' ') {
        long.into_owned()
    } else {
        text(&b[..n])
    }
}

/// Whether decimals are written with a comma, as the region settings of Windows have it.
pub fn decimal_comma() -> bool {
    reg_text(HKEY_CURRENT_USER, r"Control Panel\International", "sDecimal").is_some_and(|d| d == ",")
}

/// Choices the user made in Windows that the shell follows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SystemLook {
    pub dark: bool,
    pub transparency: bool,
    pub animations: bool,
    pub h24: bool,
}
pub fn system_look() -> SystemLook {
    const P: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
    unsafe {
        let mut anim = BOOL(1);
        let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut anim as *mut _ as _), Default::default());
        let h24 = reg_text(HKEY_CURRENT_USER, r"Control Panel\International", "sShortTime").is_none_or(|f| f.contains('H'));
        SystemLook {
            dark: reg_u32(HKEY_CURRENT_USER, P, "SystemUsesLightTheme") != Some(1),
            transparency: reg_u32(HKEY_CURRENT_USER, P, "EnableTransparency") != Some(0),
            animations: anim.as_bool(),
            h24,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Monitor {
    pub id: isize,
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub scale: f32,
    pub primary: bool,
}
pub fn monitors() -> Vec<Monitor> {
    unsafe extern "system" fn add(m: HMONITOR, _: HDC, _: *mut RECT, l: LPARAM) -> BOOL {
        unsafe {
            let out = &mut *(l.0 as *mut Vec<Monitor>);
            let mut i = MONITORINFOEXW::default();
            i.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
            if GetMonitorInfoW(m, &mut i as *mut _ as _).as_bool() {
                let (mut dx, mut dy) = (96, 96);
                let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
                let r = i.monitorInfo.rcMonitor;
                out.push(Monitor {
                    id: m.0 as isize,
                    name: text(&i.szDevice),
                    x: r.left,
                    y: r.top,
                    w: r.right - r.left,
                    h: r.bottom - r.top,
                    scale: dx as f32 / 96.0,
                    primary: i.monitorInfo.dwFlags & 1 != 0,
                });
            }
            true.into()
        }
    }
    let mut v: Vec<Monitor> = vec![];
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(add), LPARAM(&mut v as *mut _ as isize));
    }
    v.sort_by_key(|m| (!m.primary, m.x, m.y));
    v
}
pub fn cursor() -> (i32, i32) {
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    (p.x, p.y)
}
/// Whether a key was pressed since this was last asked, whoever has the keyboard.
pub fn pressed(k: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(k.0 as i32) != 0 }
}
pub fn monitor_at(x: i32, y: i32) -> isize {
    unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST).0 as isize }
}

/// Open anything the shell can open: a path, a link, `ms-settings:` pages.
pub fn open(target: &str) -> bool {
    start(target, "", false)
}
/// Start something the way the Start menu of Windows does: Explorer is asked to. Programs that guard themselves, such as
/// virus scanners, refuse to be started by one they do not know. Where Explorer cannot be asked, we start it ourselves.
pub fn start(target: &str, args: &str, admin: bool) -> bool {
    match ask_explorer(target, args, admin) {
        Ok(()) => true,
        Err(_) => run(target, args, admin),
    }
}
/// The same, in a folder of one's choice.
pub fn start_in(target: &str, args: &str, dir: &str) -> bool {
    let dir = if dir.is_empty() { folder(target) } else { dir.into() };
    ask_explorer_in(target, args, &dir, false).is_ok() || run_in(target, args, &dir, false)
}
/// Names may only say where the words are: `@shell32.dll,-4`.
pub fn indirect(s: &str) -> String {
    let mut b = [0; 1024];
    if s.starts_with('@') && unsafe { SHLoadIndirectString(&HSTRING::from(s), &mut b, None) }.is_ok() {
        text(&b)
    } else {
        s.into()
    }
}
/// Run a line that was typed, the way Win+R does.
pub fn command(line: &str, admin: bool) -> bool {
    let line = expand(line);
    let (target, args) = bardeck_core::command::split(&line, |p| std::path::Path::new(p).exists());
    // Most of what is typed there has no folder of its own, and then it begins at home.
    let dir = Some(folder(&target)).filter(|d| !d.is_empty()).unwrap_or_else(|| expand("%USERPROFILE%"));
    ask_explorer_in(&target, &args, &dir, admin).is_ok() || run_in(&target, &args, &dir, admin)
}
/// `%APPDATA%` and the like.
pub fn expand(s: &str) -> String {
    let mut b = vec![0u16; 4096];
    let n = unsafe { windows::Win32::System::Environment::ExpandEnvironmentStringsW(&HSTRING::from(s), Some(&mut b)) } as usize;
    if (1..=b.len()).contains(&n) {
        text(&b)
    } else {
        s.into()
    }
}
fn folder(target: &str) -> String {
    std::path::Path::new(target).parent().filter(|p| p.is_dir()).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
}
/// What to do with it. The pages of the Control Panel are the only ones that cannot be "opened".
fn verb(target: &str, admin: bool) -> &'static str {
    match target.to_lowercase().ends_with(".cpl") {
        _ if admin => "runas",
        true => "cplopen",
        false => "open",
    }
}
fn ask_explorer(target: &str, args: &str, admin: bool) -> Result<()> {
    ask_explorer_in(target, args, &folder(target), admin)
}
fn ask_explorer_in(target: &str, args: &str, dir: &str, admin: bool) -> Result<()> {
    use windows::Win32::System::Variant::VARIANT;
    unsafe {
        // What it starts should come to the front.
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let all: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER)?;
        let mut h = 0;
        let desktop = all.FindWindowSW(&VARIANT::from(0i32), &VARIANT::default(), SWC_DESKTOP, &mut h, SWFO_NEEDDISPATCH)?;
        let browser: IShellBrowser = desktop.cast::<IServiceProvider>()?.QueryService(&SID_STopLevelBrowser)?;
        let view: IDispatch = browser.QueryActiveShellView()?.GetItemObject(SVGIO_BACKGROUND)?;
        let shell: IShellDispatch2 = view.cast::<IShellFolderViewDual>()?.Application()?.cast()?;
        let text = |s: &str| VARIANT::from(BSTR::from(s));
        shell.ShellExecute(&BSTR::from(target), &text(args), &text(dir), &text(verb(target, admin)), &VARIANT::from(SW_SHOWNORMAL.0))
    }
}
pub fn run(target: &str, args: &str, admin: bool) -> bool {
    run_in(target, args, &folder(target), admin)
}
fn run_in(target: &str, args: &str, dir: &str, admin: bool) -> bool {
    unsafe {
        let r = ShellExecuteW(None, &HSTRING::from(verb(target, admin)), &HSTRING::from(target), &HSTRING::from(args), &HSTRING::from(dir), SW_SHOWNORMAL);
        r.0 as isize > 32
    }
}
/// Open a file with the program that changes such files.
pub fn edit(path: &str) -> bool {
    unsafe { ShellExecuteW(None, w!("edit"), &HSTRING::from(path), None, None, SW_SHOWNORMAL).0 as isize > 32 }
}
/// Show a file selected in its folder, in whatever program the user opens folders with.
pub fn reveal(path: &str) {
    let shown = unsafe {
        let mut item = std::ptr::null_mut();
        let r = SHParseDisplayName(&HSTRING::from(path), None, &mut item, 0, None).and_then(|_| {
            let _ = AllowSetForegroundWindow(ASFW_ANY);
            SHOpenFolderAndSelectItems(item, None, 0)
        });
        CoTaskMemFree(Some(item as *const _));
        r.is_ok()
    };
    if !shown {
        run("explorer.exe", &format!("/select,\"{path}\""), false);
    }
}

/// Bring a window to the front and give it the keyboard.
pub fn foreground(w: HWND) {
    unsafe {
        // Windows grants the right to do so to whoever sent the last input. While some games run it takes no input from
        // programs; then only the way Alt+Tab goes is open.
        let nothing = [INPUT { r#type: INPUT_MOUSE, ..Default::default() }];
        if SendInput(&nothing, size_of::<INPUT>() as i32) == 1 {
            let _ = SetForegroundWindow(w);
        } else {
            SwitchToThisWindow(w, true);
        }
    }
}

/// Ask again for half a minute: right after signing in some parts of Windows are not there yet.
pub fn patiently<T>(mut f: impl FnMut() -> Result<T>) -> Result<T> {
    for _ in 0..60 {
        if let Ok(v) = f() {
            return Ok(v);
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    f()
}
pub fn thread(name: &str, f: impl FnOnce() + Send + 'static) {
    let r = std::thread::Builder::new().name(name.into()).stack_size(512 * 1024).spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        f();
    });
    if let Err(e) = r {
        eprintln!("cannot start a thread: {e}");
    }
}

pub fn process_path(pid: u32) -> Option<String> {
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let (mut b, mut n) = ([0u16; 1024], 1024u32);
        let r = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n);
        let _ = CloseHandle(p);
        r.ok()?;
        Some(String::from_utf16_lossy(&b[..n as usize]))
    }
}
/// Lock something so that only this user of Windows, on this computer, can open it again.
pub fn lock(b: &[u8]) -> Result<Vec<u8>> {
    sealed(b, true)
}
pub fn unlock(b: &[u8]) -> Result<Vec<u8>> {
    sealed(b, false)
}
fn sealed(b: &[u8], lock: bool) -> Result<Vec<u8>> {
    use windows::Win32::Security::Cryptography::*;
    let from = CRYPT_INTEGER_BLOB { cbData: b.len() as u32, pbData: b.as_ptr() as _ };
    let mut to = CRYPT_INTEGER_BLOB::default();
    unsafe {
        if lock {
            CryptProtectData(&from, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut to)?;
        } else {
            CryptUnprotectData(&from, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut to)?;
        }
        let out = std::slice::from_raw_parts(to.pbData, to.cbData as usize).to_vec();
        let _ = LocalFree(Some(HLOCAL(to.pbData as _)));
        Ok(out)
    }
}
pub fn file_stem(path: &str) -> String {
    std::path::Path::new(path).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Seconds since the last key press or mouse move.
pub fn idle_seconds() -> u32 {
    unsafe {
        let mut i = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
        let _ = GetLastInputInfo(&mut i);
        windows::Win32::System::SystemInformation::GetTickCount().wrapping_sub(i.dwTime) / 1000
    }
}

pub fn user_name() -> String {
    use windows::Win32::Security::Authentication::Identity::*;
    unsafe {
        let (mut b, mut n) = ([0u16; 256], 256u32);
        if GetUserNameExW(NameDisplay, Some(PWSTR(b.as_mut_ptr())), &mut n) && n > 0 {
            return text(&b);
        }
    }
    std::env::var("USERNAME").unwrap_or_default()
}

pub mod session {
    //! Lock, sleep, hibernate, sign out, restart, shut down.
    use windows::core::*;
    use windows::Win32::Foundation::*;
    use windows::Win32::Security::*;
    use windows::Win32::System::Power::*;
    use windows::Win32::System::Shutdown::*;
    use windows::Win32::System::Threading::*;
    use windows::Win32::UI::WindowsAndMessaging::*;

    pub fn lock() {
        unsafe {
            let _ = LockWorkStation();
        }
    }
    pub fn sign_out() {
        unsafe {
            let _ = ExitWindowsEx(EWX_LOGOFF, SHTDN_REASON_FLAG_PLANNED);
        }
    }
    fn allow() -> Result<()> {
        unsafe {
            let mut t = HANDLE::default();
            OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut t)?;
            let mut p = TOKEN_PRIVILEGES { PrivilegeCount: 1, ..Default::default() };
            LookupPrivilegeValueW(None, SE_SHUTDOWN_NAME, &mut p.Privileges[0].Luid)?;
            p.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED;
            let r = AdjustTokenPrivileges(t, false, Some(&p), 0, None, None);
            let _ = CloseHandle(t);
            r
        }
    }
    /// Whether the computer sleeps in Modern Standby. Such a one refuses to be suspended: it sleeps as soon as its screens
    /// are off.
    fn modern_standby() -> bool {
        let mut can = SYSTEM_POWER_CAPABILITIES::default();
        unsafe { GetPwrCapabilities(&mut can) && can.AoAc && !can.SystemS3 }
    }
    pub fn sleep() {
        let _ = allow();
        std::thread::spawn(|| unsafe {
            if !modern_standby() {
                SetSuspendState(false, false, false);
                return;
            }
            // The hand is still on the mouse, and moving it would switch the screens on again.
            std::thread::sleep(std::time::Duration::from_millis(700));
            // Any window that leaves the answer to Windows will do.
            if let Ok(h) = CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), None, WS_POPUP, 0, 0, 0, 0, None, None, None, None) {
                SendMessageW(h, WM_SYSCOMMAND, Some(WPARAM(SC_MONITORPOWER as usize)), Some(LPARAM(2)));
                let _ = DestroyWindow(h);
            }
        });
    }
    /// Whether this computer can write everything to the disk and turn itself off.
    pub fn can_hibernate() -> bool {
        unsafe { IsPwrHibernateAllowed() }
    }
    pub fn hibernate() {
        let _ = allow();
        std::thread::spawn(|| unsafe { SetSuspendState(true, false, false) });
    }
    pub fn restart() {
        let _ = allow();
        unsafe {
            let _ = ExitWindowsEx(EWX_REBOOT | EWX_RESTARTAPPS, SHTDN_REASON_FLAG_PLANNED);
        }
    }
    pub fn shut_down() {
        let _ = allow();
        unsafe {
            let _ = ExitWindowsEx(EWX_POWEROFF | EWX_HYBRID_SHUTDOWN, SHTDN_REASON_FLAG_PLANNED);
        }
    }
}

/// Hand memory that was freed, but kept at hand by the heaps, back to the system.
pub fn give_back() {
    use windows::Win32::System::Memory::*;
    use windows::Win32::System::SystemServices::*;
    let how = HEAP_OPTIMIZE_RESOURCES_INFORMATION { Version: HEAP_OPTIMIZE_RESOURCES_CURRENT_VERSION, Flags: 0 };
    unsafe {
        let _ = HeapSetInformation(None, HeapOptimizeResources, Some(&how as *const _ as _), size_of_val(&how));
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn time_in_other_places() {
        use super::{time_in, zone};
        let hours = |id, utc| (time_in(&zone(id).unwrap(), utc) - utc) / 3600;
        // January and July.
        assert_eq!((hours("Tokyo Standard Time", 1_768_000_000), hours("GTB Standard Time", 1_768_000_000), hours("GTB Standard Time", 1_783_600_000)), (9, 2, 3));
        assert!(zone("Nowhere").is_none());
    }
    #[test]
    fn what_is_locked_opens_again() {
        let secret = "zażółć 482913".as_bytes();
        let b = super::lock(secret).unwrap();
        assert!(!b.windows(6).any(|w| w == b"482913"));
        assert_eq!(super::unlock(&b).unwrap(), secret);
        let mut broken = b;
        *broken.last_mut().unwrap() ^= 1;
        assert!(super::unlock(&broken).is_err() && super::unlock(b"").is_err());
    }
}
