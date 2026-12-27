//! Updating. The new version is fetched, checked and tried before anything is replaced. The old file
//! stays next to it, and that old program watches over the first seconds of the new one: if it does not
//! start, everything goes back to how it was.
use crate::jobs::{Link, Msg};
use crate::{guard, win};
use bardeck_core::release::{self, Memory, Release, Version, LARGEST, REPO, SIGNATURE};
use bardeck_core::store;
use bardeck_platform::sign::{genuine, sha256};
use bardeck_platform::util::thread;
use bardeck_platform::web;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use windows::Win32::System::Threading::{CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW, DETACHED_PROCESS};

/// What came of looking for a new version.
pub enum Answer {
    Newest(Release),
    /// There is no release, or none this program could use.
    Nothing,
    /// There is one, but the developer has not signed it.
    Unsigned(Version),
    Silence,
}

/// What the user is doing.
#[derive(Clone, Copy)]
pub struct Now {
    pub panel: bool,
    /// Something fills a screen.
    pub full: bool,
    /// The screen is being recorded, or there is a call.
    pub busy: bool,
    /// Seconds since the last key press or mouse move.
    pub idle: u32,
}
impl Now {
    /// Nobody would notice that the bar is gone for a second.
    pub fn calm(self) -> bool {
        !self.panel && !self.full && !self.busy && self.idle >= 120
    }
}

/// What is remembered between two runs.
pub fn memory_file() -> PathBuf {
    crate::app::file("update.json")
}
fn exe() -> PathBuf {
    std::env::current_exe().unwrap_or_default()
}
/// The files next to the program that updating needs: the one to come and the one before.
fn new(exe: &Path) -> PathBuf {
    exe.with_extension("new.exe")
}
fn old(exe: &Path) -> PathBuf {
    exe.with_extension("old.exe")
}
/// bardeck.old.exe → bardeck.exe
fn home_of(old: &Path) -> Option<PathBuf> {
    let name = old.file_name()?.to_str()?.strip_suffix(".old.exe")?;
    Some(old.with_file_name(format!("{name}.exe")))
}
/// Once nobody needs them any more.
pub fn clean() {
    for f in [new(&exe()), old(&exe())] {
        let _ = std::fs::remove_file(f);
    }
}
/// Never a build for trying things out, nor a copy with its own folder for the data; `DECK_UPDATE_TEST=1` is for trying this.
pub fn possible() -> bool {
    !cfg!(debug_assertions) && (std::env::var_os("BARDECK_HOME").is_none() || std::env::var("DECK_UPDATE_TEST").is_ok_and(|v| v == "1"))
}

pub fn look(link: &Link) {
    let link = link.clone();
    thread("update", move || {
        let found = newest().and_then(|r| {
            let Some(r) = r else { return Ok(Answer::Nothing) };
            // This very version is here already; only its notes are of interest.
            if r.version == Version::own() || signed(&r)? {
                Ok(Answer::Newest(r))
            } else {
                Ok(Answer::Unsigned(r.version))
            }
        });
        link.send(Msg::Release(found.unwrap_or(Answer::Silence)));
    });
}
fn newest() -> windows::core::Result<Option<Release>> {
    match web::get(&format!("https://api.github.com/repos/{REPO}/releases/latest")) {
        Ok(t) => Ok(release::read(&t)),
        Err(e) if web::refused(&e) == Some(404) => Ok(None),
        // Asked too often: the pages for people have no such limit.
        Err(e) if web::refused(&e).is_some() => {
            let to = web::leads_to(&format!("https://github.com/{REPO}/releases/latest"))?;
            let Some(tag) = release::tag(&to) else { return Ok(None) };
            let files = web::get(&format!("https://github.com/{REPO}/releases/expanded_assets/{tag}"))?;
            let changes = web::get(&format!("https://raw.githubusercontent.com/{REPO}/{tag}/CHANGELOG.md")).unwrap_or_default();
            Ok(release::from_pages(&to, &files, &changes))
        }
        Err(e) => Err(e),
    }
}
fn signed(r: &Release) -> windows::core::Result<bool> {
    match web::get(&format!("{}{SIGNATURE}", r.url)) {
        Ok(s) => Ok(genuine(&r.signed(), &s)),
        Err(e) if web::refused(&e) == Some(404) => Ok(false),
        Err(e) => Err(e),
    }
}

/// Fetch it, check it and put it next to the program.
pub fn fetch(link: &Link, r: Release) {
    let link = link.clone();
    thread("update", move || {
        let done = bytes(&link, &r).and_then(|b| put(&exe(), &b, &r));
        link.send(Msg::Brought(done));
    });
}
fn bytes(link: &Link, r: &Release) -> Result<Vec<u8>, String> {
    if !signed(r).map_err(|e| e.message())? {
        return Err("This version is not signed by the developer".into());
    }
    let mut told = 0;
    let part = |n: usize| {
        let p = (n as u64 * 100).checked_div(r.size).unwrap_or(0).min(100);
        if p >= told + 2 {
            told = p;
            link.send(Msg::Fetched(p as f32 / 100.0));
        }
    };
    let b = web::fetch_up_to(&r.url, LARGEST as usize, part).map_err(|e| e.message())?;
    if sha256(&b) != r.sum {
        return Err("What arrived is not what was published".into());
    }
    Ok(b)
}

fn stuck(e: std::io::Error) -> String {
    format!("BarDeck cannot change its own file: {e}")
}
/// Next to the program, where it has to show that it starts on this computer.
fn put(exe: &Path, bytes: &[u8], r: &Release) -> Result<(), String> {
    let new = new(exe);
    let write = || {
        use std::io::Write;
        let mut f = std::fs::File::create(&new)?;
        f.write_all(bytes)?;
        f.sync_all()
    };
    // A folder that belongs to administrators, for example.
    write().map_err(stuck)?;
    if says(&new).as_deref() != Some(&format!("{} {}", bardeck_core::APP, r.version)) {
        let _ = std::fs::remove_file(&new);
        return Err("The new version does not start on this computer".into());
    }
    Ok(())
}
fn take_place(exe: &Path, r: &Release) -> Result<(), String> {
    let (new, old) = (new(exe), old(exe));
    if !std::fs::read(&new).is_ok_and(|b| sha256(&b) == r.sum) {
        let _ = std::fs::remove_file(&new);
        return Err("What arrived is not what was published".into());
    }
    let _ = std::fs::remove_file(&old);
    // Windows lets a program that is running be renamed, but not overwritten.
    std::fs::rename(exe, &old).and_then(|_| std::fs::rename(&new, exe).inspect_err(|_| drop(std::fs::rename(&old, exe)))).map_err(stuck)
}
fn take_back(exe: &Path) -> std::io::Result<()> {
    // The guard of the new one may still be busy with the taskbar, so the file can be renamed but not deleted.
    let _ = std::fs::remove_file(new(exe));
    std::fs::rename(exe, new(exe))?;
    std::fs::rename(old(exe), exe)
}
/// Put it in place. When that has worked, this program only has to end.
pub fn swap(r: &Release, trial: bool) -> Result<(), String> {
    let exe = exe();
    take_place(&exe, r)?;
    let mut c = Command::new(old(&exe));
    c.args(["--handover", &std::process::id().to_string(), &r.version.to_string()]).args(trial.then_some("--try"));
    c.creation_flags(CREATE_NEW_PROCESS_GROUP.0 | DETACHED_PROCESS.0).spawn().map(drop).map_err(|e| {
        let _ = take_back(&exe);
        e.to_string()
    })
}
/// What a program answers to `--version`, if it does so within a moment.
fn says(exe: &Path) -> Option<String> {
    let mut p = Command::new(exe).arg("--version").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW.0).spawn().ok()?;
    // Whoever looks for viruses wants to see a new program first, and may take a while.
    let end = wait(&mut p, Duration::from_secs(20));
    if end.is_none() {
        let _ = p.kill();
    }
    let out = p.wait_with_output().ok()?;
    end.filter(|ok| *ok).map(|_| String::from_utf8_lossy(&out.stdout).trim().to_string())
}
/// `Some(true)`: it has ended well. `None`: it is still running after that time.
fn wait(p: &mut Child, time: Duration) -> Option<bool> {
    let since = Instant::now();
    loop {
        if let Ok(Some(s)) = p.try_wait() {
            return Some(s.success());
        }
        if since.elapsed() > time {
            return None;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The old program, started under its new name: wait for the running copy to end, start the new one,
/// and take its place again if it ends badly or never gets anywhere.
pub fn hand_over(pid: u32, version: &str, args: &[String]) {
    let Some(exe) = home_of(&exe()) else { return };
    if !guard::ended(pid, Duration::from_secs(20)) {
        bardeck_platform::wins::end(pid);
    }
    let start = || Command::new(&exe).args(args).creation_flags(CREATE_NEW_PROCESS_GROUP.0 | DETACHED_PROCESS.0).spawn();
    let ok = start().is_ok_and(|mut p| match wait(&mut p, Duration::from_secs(20)) {
        // Somebody may have closed it already.
        Some(ok) => ok,
        None if win::there() => true,
        None => {
            let _ = p.kill();
            let _ = p.wait();
            false
        }
    });
    if ok {
        return;
    }
    if take_back(&exe).is_ok() {
        let mut m: Memory = store::load(&memory_file());
        (m.failed, m.told) = (version.into(), false);
        let _ = store::save(&memory_file(), &m);
    }
    let _ = start();
}

#[cfg(test)]
mod tests {
    use super::*;
    use bardeck_core::release::Version;

    fn release(bytes: &[u8]) -> Release {
        Release { version: Version(9, 9, 9), notes: vec![], url: String::new(), size: 0, sum: sha256(bytes) }
    }
    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("bardeck-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("bardeck.exe"), "the old one").unwrap();
        dir
    }

    #[test]
    fn names_of_the_files() {
        let exe = Path::new(r"C:\Some.folder\bardeck.exe");
        assert_eq!(new(exe), Path::new(r"C:\Some.folder\bardeck.new.exe"));
        assert_eq!(home_of(&old(exe)).as_deref(), Some(exe));
        assert_eq!(home_of(exe), None);
    }
    /// Something that is not the program must leave the running one alone.
    #[test]
    fn a_wrong_file_changes_nothing() {
        let dir = folder("wrong");
        let exe = dir.join("bardeck.exe");
        assert!(put(&exe, b"not a program", &release(b"not a program")).is_err());
        assert_eq!(std::fs::read_to_string(&exe).unwrap(), "the old one");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }
    /// It may have waited for hours: whatever is there now has to be what was checked then.
    #[test]
    fn a_file_changed_while_waiting_is_not_taken() {
        let dir = folder("changed");
        let exe = dir.join("bardeck.exe");
        std::fs::write(new(&exe), "somebody else's").unwrap();
        assert!(take_place(&exe, &release(b"what was published")).is_err());
        assert_eq!(std::fs::read_to_string(&exe).unwrap(), "the old one");
        assert!(!new(&exe).exists() && !old(&exe).exists());
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn the_new_one_takes_the_place_and_the_old_one_stays_next_to_it() {
        let dir = folder("place");
        let exe = dir.join("bardeck.exe");
        std::fs::write(new(&exe), "the new one").unwrap();
        take_place(&exe, &release(b"the new one")).unwrap();
        assert_eq!((std::fs::read_to_string(&exe).unwrap(), std::fs::read_to_string(old(&exe)).unwrap()), ("the new one".into(), "the old one".into()));
        take_back(&exe).unwrap();
        assert_eq!(std::fs::read_to_string(&exe).unwrap(), "the old one");
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn only_while_nobody_is_busy() {
        let calm = Now { panel: false, full: false, busy: false, idle: 120 };
        assert!(calm.calm());
        assert!(!Now { panel: true, ..calm }.calm() && !Now { full: true, ..calm }.calm() && !Now { busy: true, ..calm }.calm() && !Now { idle: 119, ..calm }.calm());
    }
}
