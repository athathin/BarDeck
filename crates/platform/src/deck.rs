//! The other Deck apps on this computer: where they are, what they wrote down, and asking them for something.
use crate::Post;
use bardeck_core::config::DeckApp;
use bardeck_core::deck::Version;
use std::path::{Path, PathBuf};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Threading::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub app: DeckApp,
    pub exe: PathBuf,
    pub version: Version,
}

/// Among these programs, or else in the folder where this one lies among its siblings.
pub fn find(targets: &[String]) -> Vec<Found> {
    let family = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.parent()?.to_path_buf()));
    let one = |app: &DeckApp| {
        let file = format!("{}.exe", app.name());
        let listed = targets.iter().filter(|t| app.is(t)).map(PathBuf::from);
        let exe = listed.chain(family.iter().map(|f| f.join(app.name()).join(&file))).find(|p| p.is_file())?;
        Some(Found { app: *app, version: version(&exe).unwrap_or_default(), exe })
    };
    DeckApp::ALL.iter().filter_map(one).collect()
}

/// The version a program says it has.
pub fn version(exe: &Path) -> Option<Version> {
    unsafe {
        let name = HSTRING::from(exe.as_os_str());
        let n = GetFileVersionInfoSizeW(&name, None);
        let mut b = vec![0u8; n as usize];
        GetFileVersionInfoW(&name, None, n, b.as_mut_ptr() as _).ok()?;
        let (mut p, mut len) = (std::ptr::null_mut(), 0);
        if !VerQueryValueW(b.as_ptr() as _, w!("\\"), &mut p, &mut len).as_bool() || (len as usize) < size_of::<VS_FIXEDFILEINFO>() {
            return None;
        }
        let v = &*(p as *const VS_FIXEDFILEINFO);
        Some([(v.dwFileVersionMS >> 16) as u16, v.dwFileVersionMS as u16, (v.dwFileVersionLS >> 16) as u16])
    }
}

/// The folder an app keeps its things in.
pub fn folder(app: DeckApp) -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join(app.name()))
}

/// Run a program with these arguments, each one as it is, whatever is in it.
pub fn ask(exe: &Path, args: &[String]) -> bool {
    use std::os::windows::process::CommandExt;
    crate::wins::let_forward();
    std::process::Command::new(exe).args(args).creation_flags(CREATE_NO_WINDOW.0).spawn().is_ok()
}

/// Wake a computer on this network.
pub fn wake(mac: &str) -> bool {
    let Some(m) = bardeck_core::deck::magic(mac) else { return false };
    let send = || {
        let s = std::net::UdpSocket::bind("0.0.0.0:0")?;
        s.set_broadcast(true)?;
        s.send_to(&m, "255.255.255.255:9")
    };
    send().is_ok()
}

/// Tells when something in a folder changes, until it is dropped. Costs nothing in between.
pub struct Watch(isize);
impl Watch {
    pub fn new(dir: &Path, post: Post<()>) -> Option<Watch> {
        unsafe {
            let changes = FindFirstChangeNotificationW(&HSTRING::from(dir.as_os_str()), false, FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_LAST_WRITE).ok()?.0 as isize;
            let Ok(stop) = CreateEventW(None, true, false, None) else {
                let _ = FindCloseChangeNotification(HANDLE(changes as _));
                return None;
            };
            let end = stop.0 as isize;
            crate::util::thread("folder", move || {
                let (changes, stop) = (HANDLE(changes as _), HANDLE(end as _));
                while WaitForMultipleObjects(&[stop, changes], false, INFINITE).0 == WAIT_OBJECT_0.0 + 1 {
                    post(());
                    // Several files at once are one change.
                    std::thread::sleep(std::time::Duration::from_millis(60));
                    if FindNextChangeNotification(changes).is_err() {
                        break;
                    }
                }
                let _ = FindCloseChangeNotification(changes);
                let _ = CloseHandle(stop);
            });
            Some(Watch(end))
        }
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        unsafe {
            let _ = SetEvent(HANDLE(self.0 as _));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;
    #[test]
    fn programs_say_their_version() {
        let v = version(Path::new(r"C:\Windows\explorer.exe")).unwrap();
        assert!(v[0] >= 6, "{v:?}");
        assert!(version(Path::new(r"C:\nothing.exe")).is_none());
    }
    #[test]
    fn a_folder_reports_its_changes_until_it_is_left_alone() {
        let dir = std::env::temp_dir().join(format!("bardeck-watch-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (tx, rx) = channel();
        let tx = Mutex::new(tx);
        let w = Watch::new(
            &dir,
            Arc::new(move |()| {
                let _ = tx.lock().unwrap().send(());
            }),
        )
        .unwrap();
        std::fs::write(dir.join("a"), "1").unwrap();
        assert!(rx.recv_timeout(Duration::from_secs(5)).is_ok());
        drop(w);
        // The thread ends, and with it the sender.
        while rx.recv_timeout(Duration::from_secs(5)).is_ok() {}
        assert!(matches!(rx.recv_timeout(Duration::from_millis(10)), Err(std::sync::mpsc::RecvTimeoutError::Disconnected)));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
