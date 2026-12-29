//! Everything written outside the data folder: starting with Windows, the installed copy, and
//! the connection to Claude Code. All of it belongs to the current user and can be undone.
use crate::win::{call, Call};
use bardeck_core::store::write_atomic;
use bardeck_core::APP;
use bardeck_platform::{apps, taskbar, util};
use std::io::{Read, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;
use windows::core::{w, Error, HSTRING};
use windows::Win32::Foundation::E_FAIL;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::System::Threading::CREATE_NO_WINDOW;
use windows::Win32::UI::WindowsAndMessaging::*;

type Done = windows::core::Result<()>;

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// How Windows starts it at sign-in.
pub const STARTUP: &str = "--startup";
/// Task Manager's switch for it.
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const REMOVE: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\BarDeck";

fn exe() -> PathBuf {
    std::env::current_exe().unwrap_or_default()
}
fn wrong(m: impl std::fmt::Display) -> Error {
    Error::new(E_FAIL, m.to_string())
}

pub fn autostart() -> bool {
    let off = util::reg_bytes(HKEY_CURRENT_USER, APPROVED, APP).is_some_and(|b| b.first().is_some_and(|b| b & 1 != 0));
    !off && util::reg_text(HKEY_CURRENT_USER, RUN, APP).is_some()
}
pub fn set_autostart(on: bool) -> Done {
    util::reg_delete(HKEY_CURRENT_USER, APPROVED, APP);
    if on {
        util::reg_set_text(HKEY_CURRENT_USER, RUN, APP, &format!("\"{}\" {STARTUP}", exe().display()))
    } else {
        util::reg_delete(HKEY_CURRENT_USER, RUN, APP);
        Ok(())
    }
}

fn folder(var: &str, rest: &str) -> PathBuf {
    PathBuf::from(std::env::var_os(var).unwrap_or_default()).join(rest)
}
fn home() -> PathBuf {
    folder("LOCALAPPDATA", r"Programs\BarDeck")
}
fn shortcut() -> PathBuf {
    folder("APPDATA", r"Microsoft\Windows\Start Menu\Programs\BarDeck.lnk")
}

fn kilobytes(file: &Path) -> u32 {
    file.metadata().map_or(0, |m| m.len() / 1024) as u32
}

/// Ask the running copy to leave, and wait until its file is free.
fn stop(file: &Path) -> Done {
    call(Call::Quit);
    for _ in 0..60 {
        if !file.exists() || std::fs::OpenOptions::new().write(true).open(file).is_ok() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err(wrong("BarDeck is still running"))
}

/// Copy this program to the user's programs, with a shortcut and an entry in Installed apps.
pub fn install() -> Done {
    // Shortcuts are written by a COM object.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
    let (from, to) = (exe(), home().join("bardeck.exe"));
    if from != to {
        stop(&to)?;
        std::fs::create_dir_all(home()).map_err(wrong)?;
        std::fs::copy(&from, &to).map_err(wrong)?;
    }
    let path = to.to_string_lossy();
    apps::write_link(&shortcut(), &path, "", "A shell for Windows 11")?;
    let size = kilobytes(&to);
    for (k, v) in [
        ("DisplayName", APP),
        ("DisplayVersion", env!("CARGO_PKG_VERSION")),
        ("Publisher", env!("CARGO_PKG_AUTHORS")),
        ("DisplayIcon", &path),
        ("InstallLocation", &home().to_string_lossy()),
        ("UninstallString", &format!("\"{path}\" --uninstall")),
    ] {
        util::reg_set_text(HKEY_CURRENT_USER, REMOVE, k, v)?;
    }
    for (k, v) in [("EstimatedSize", size), ("NoModify", 1), ("NoRepair", 1)] {
        util::reg_set_u32(HKEY_CURRENT_USER, REMOVE, k, v)?;
    }
    if from != to {
        // From now on Windows starts the installed copy, not the downloaded one.
        if util::reg_text(HKEY_CURRENT_USER, RUN, APP).is_some() {
            util::reg_set_text(HKEY_CURRENT_USER, RUN, APP, &format!("\"{path}\" {STARTUP}"))?;
        }
        Command::new(&to).spawn().map_err(wrong)?;
    }
    Ok(())
}

/// After a new build: *Installed apps* in Windows should show the version that is there now.
pub fn refresh() {
    let to = home().join("bardeck.exe");
    if exe() != to || util::reg_text(HKEY_CURRENT_USER, REMOVE, "DisplayVersion").is_none() {
        return;
    }
    let size = kilobytes(&to);
    let _ = util::reg_set_text(HKEY_CURRENT_USER, REMOVE, "DisplayVersion", env!("CARGO_PKG_VERSION"));
    let _ = util::reg_set_u32(HKEY_CURRENT_USER, REMOVE, "EstimatedSize", size);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Link {
    Desktop,
    Start,
}
impl Link {
    pub const ALL: [Link; 2] = [Link::Desktop, Link::Start];
    fn file(self) -> PathBuf {
        match self {
            Link::Desktop => util::desktop().unwrap_or_else(|| folder("USERPROFILE", "Desktop")).join("BarDeck.lnk"),
            Link::Start => shortcut(),
        }
    }
}
/// Is it there, and does it start this very program?
pub fn linked(l: Link) -> bool {
    apps::link_target(&l.file().to_string_lossy()).is_some_and(|t| t.to_lowercase() == exe().to_string_lossy().to_lowercase())
}
pub fn link(l: Link, on: bool) -> Done {
    if on {
        apps::write_link(&l.file(), &exe().to_string_lossy(), "", "A shell for Windows 11")
    } else if linked(l) {
        std::fs::remove_file(l.file()).map_err(wrong)
    } else {
        Ok(())
    }
}

/// AppDeck beside this app's folder takes it off the PC completely; without it we do it ourselves. Both ask first.
pub fn remove() -> Done {
    let me = exe();
    let hub = me.parent().and_then(Path::parent).map(|p| p.join(r"AppDeck\AppDeck.exe")).filter(|p| p.exists());
    let run = |file: &Path, args: &[&str]| Command::new(file).args(args).spawn().map(drop);
    hub.map_or(Err(std::io::ErrorKind::NotFound.into()), |h| run(&h, &["--uninstall", APP])).or_else(|_| run(&me, &["--uninstall"])).map_err(wrong)
}

/// Whoever has this key empty for themselves gets the full menu of the desktop and of files at once, as before Windows 11, and not
/// the short one with "Show more options", which nobody else can draw. Explorer looks when it starts.
const SHORT_MENU: &str = r"Software\Classes\CLSID\{86ca1aa0-34aa-4e8b-a509-50c905bae2a2}";
pub fn full_menus() -> bool {
    full_menus_at(SHORT_MENU)
}
pub fn set_full_menus(on: bool) -> Done {
    set_full_menus_at(SHORT_MENU, on)
}
fn full_menus_at(key: &str) -> bool {
    util::reg_text(HKEY_CURRENT_USER, &format!(r"{key}\InprocServer32"), "").is_some_and(|t| t.is_empty())
}
fn set_full_menus_at(key: &str, on: bool) -> Done {
    if !on {
        util::reg_delete_tree(HKEY_CURRENT_USER, key);
        return if full_menus_at(key) { Err(wrong("Windows did not allow it")) } else { Ok(()) };
    }
    util::reg_set_text(HKEY_CURRENT_USER, &format!(r"{key}\InprocServer32"), "", "")?;
    // Our name on it: `clean_up` leaves alone what somebody did without us.
    util::reg_set_text(HKEY_CURRENT_USER, key, APP, "1")
}

/// Undo what lies outside our folders, without a question: for `uninstall`, and for a program that removes BarDeck itself.
pub fn clean_up() -> Done {
    let claude = claude_undo();
    end_task();
    // A copy with a data folder of its own is not the one the user set this with.
    if std::env::var_os("BARDECK_HOME").is_none() && util::reg_text(HKEY_CURRENT_USER, SHORT_MENU, APP).is_some() {
        let _ = set_full_menus(false);
    }
    if exe() == home().join("bardeck.exe") {
        let _ = std::fs::remove_file(shortcut());
        util::reg_delete_tree(HKEY_CURRENT_USER, REMOVE);
    }
    claude.map_err(wrong)
}

/// Somebody may have made a task that starts it earlier than Windows would. It goes only if it starts this very file.
fn end_task() {
    let tool = folder("SystemRoot", r"System32\schtasks.exe");
    let run = |args: &[&str]| Command::new(&tool).args(args).creation_flags(CREATE_NO_WINDOW.0).stdin(Stdio::null()).output();
    if run(&["/Query", "/TN", APP, "/XML"]).is_ok_and(|o| starts(&String::from_utf8_lossy(&o.stdout), &exe())) {
        let _ = run(&["/Delete", "/TN", APP, "/F"]);
    }
}
fn starts(task: &str, file: &Path) -> bool {
    let file = file.display().to_string().replace('&', "&amp;").to_lowercase();
    let task = task.to_lowercase();
    task.contains(&format!("<command>{file}</command>")) || task.contains(&format!("<command>\"{file}\"</command>"))
}

/// Undo all of it. Settings and lists are deleted only when the user says so.
pub fn uninstall() -> Done {
    let ask = |text: &str, kind| unsafe { MessageBoxW(None, &HSTRING::from(text), &HSTRING::from(APP), kind | MB_SETFOREGROUND) };
    if ask("Remove BarDeck from this computer?", MB_YESNO | MB_ICONQUESTION) != IDYES {
        return Ok(());
    }
    let to = home().join("bardeck.exe");
    call(Call::Quit);
    std::thread::sleep(Duration::from_millis(1500));
    taskbar::restore();
    let _ = clean_up();
    // Shortcuts are read by a COM object. Only one to this very file goes.
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    for l in Link::ALL {
        let _ = link(l, false);
    }
    set_autostart(false)?;
    let _ = std::fs::remove_file(shortcut());
    util::reg_delete_tree(HKEY_CURRENT_USER, REMOVE);
    // A folder chosen by a variable may hold more than our files.
    let ours = std::env::var_os("BARDECK_HOME").is_none() && util::data_dir().exists();
    if ours && ask("Delete your settings, notes and lists too?", MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2) == IDYES {
        let _ = std::fs::remove_dir_all(util::data_dir());
    }
    ask("BarDeck has been removed.", MB_OK | MB_ICONINFORMATION);
    crate::update::clean();
    to_the_bin(&leaves(&exe(), &util::data_dir()), std::process::id())?;
    if exe() != to {
        let _ = std::fs::remove_file(&to);
        let _ = std::fs::remove_dir(home());
    }
    Ok(())
}

/// What goes with the program: its folder if that has its name, as with the other Deck apps, or else only the file itself.
fn leaves(exe: &Path, data: &Path) -> PathBuf {
    let own = |d: &&Path| d.file_name().is_some_and(|n| n.eq_ignore_ascii_case(APP)) && !data.starts_with(d);
    exe.parent().filter(own).unwrap_or(exe).into()
}
/// A running program cannot remove itself, so somebody else does it as soon as it has ended.
fn to_the_bin(what: &Path, after: u32) -> Done {
    let how = if what.is_dir() { "DeleteDirectory" } else { "DeleteFile" };
    let script = format!(
        "Wait-Process -Id {after} -Timeout 30 -ErrorAction SilentlyContinue; Start-Sleep -Milliseconds 500; Add-Type -AssemblyName Microsoft.VisualBasic; \
         [Microsoft.VisualBasic.FileIO.FileSystem]::{how}('{}', 'OnlyErrorDialogs', 'SendToRecycleBin')",
        what.display().to_string().replace('\'', "''")
    );
    let shell = folder("SystemRoot", r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let args = ["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", &script];
    Command::new(shell).args(args).current_dir(std::env::temp_dir()).creation_flags(CREATE_NO_WINDOW.0).spawn().map(drop).map_err(wrong)
}

pub fn failed(e: &Error) {
    if std::env::var_os("BARDECK_TEST").is_some() {
        return eprintln!("{e}");
    }
    unsafe {
        MessageBoxW(None, &HSTRING::from(e.message()), w!("BarDeck"), MB_OK | MB_ICONERROR);
    }
}

// Claude Code tells its status line command how much of the limits is used. Being that command
// is the documented way to know, and needs no access to the user's account.

const FLAG: &str = "--claude-statusline";

fn claude_settings() -> PathBuf {
    std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from).unwrap_or_else(|| folder("USERPROFILE", ".claude")).join("settings.json")
}
/// The status line the user had before, which keeps working.
fn earlier_line() -> PathBuf {
    util::data_dir().join("claude-line.txt")
}
fn read_settings() -> Result<serde_json::Map<String, serde_json::Value>, String> {
    let p = claude_settings();
    match std::fs::read_to_string(&p) {
        Ok(t) if t.trim().is_empty() => Ok(Default::default()),
        Ok(t) => match serde_json::from_str(t.trim_start_matches('\u{feff}')) {
            Ok(serde_json::Value::Object(m)) => Ok(m),
            // Better not to touch a file we do not understand.
            _ => Err(format!("This file cannot be read: {}", p.display())),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Default::default()),
        Err(e) => Err(e.to_string()),
    }
}
fn write_settings(m: serde_json::Map<String, serde_json::Value>) -> Result<(), String> {
    let text = serde_json::to_string_pretty(&serde_json::Value::Object(m)).map_err(|e| e.to_string())?;
    write_atomic(&claude_settings(), (text + "\n").as_bytes()).map_err(|e| e.to_string())
}
fn line_of(m: &serde_json::Map<String, serde_json::Value>) -> Option<&str> {
    m.get("statusLine")?.get("command")?.as_str()
}
pub fn claude_ready() -> bool {
    read_settings().is_ok_and(|m| line_of(&m).is_some_and(|c| c.contains(FLAG)))
}
/// Called only when the user asks for it.
pub fn claude_setup() -> Result<(), String> {
    let mut m = read_settings()?;
    let p = claude_settings();
    if !p.parent().is_some_and(|d| d.is_dir()) {
        return Err("Claude Code was not found on this computer".into());
    }
    match line_of(&m) {
        Some(c) if c.contains(FLAG) => {}
        Some(c) => write_atomic(&earlier_line(), c.as_bytes()).map_err(|e| e.to_string())?,
        None => {
            let _ = std::fs::remove_file(earlier_line());
        }
    }
    let copy = p.with_extension("json.before-bardeck");
    if p.exists() && !copy.exists() {
        std::fs::copy(&p, &copy).map_err(|e| e.to_string())?;
    }
    // Runs in whatever shell Claude Code uses: forward slashes work in all of them.
    let path = util::short_path(&exe()).replace('\\', "/");
    let path = if path.contains(' ') { format!("\"{path}\"") } else { path };
    let mut line = m.get("statusLine").and_then(|l| l.as_object()).cloned().unwrap_or_default();
    line.insert("type".into(), "command".into());
    line.insert("command".into(), format!("{path} {FLAG}").into());
    m.insert("statusLine".into(), line.into());
    write_settings(m)
}
/// Give the user their own status line back, and forget what Claude Code told.
pub fn claude_undo() -> Result<(), String> {
    let _ = std::fs::remove_file(crate::jobs::claude_file());
    let mut m = read_settings()?;
    if !line_of(&m).is_some_and(|c| c.contains(FLAG)) {
        return Ok(());
    }
    match std::fs::read_to_string(earlier_line()) {
        Ok(c) => m["statusLine"]["command"] = c.into(),
        Err(_) => {
            m.shift_remove("statusLine");
        }
    }
    write_settings(m)
}

/// Windows would look in its own folder first and find the `bash` of its Linux subsystem there.
fn git_bash() -> Option<PathBuf> {
    let windows = std::env::var("SystemRoot").unwrap_or("C:\\Windows".into()).to_lowercase();
    let path = std::env::var_os("PATH")?;
    let told = std::env::var_os("CLAUDE_CODE_GIT_BASH_PATH").map(PathBuf::from);
    let found = std::env::split_paths(&path).filter(|d| {
        let d = d.to_string_lossy().to_lowercase();
        !d.starts_with(&windows) && !d.contains("windowsapps")
    });
    told.into_iter().chain(found.map(|d| d.join("bash.exe"))).find(|p| p.is_file())
}

/// The status line itself: remember the limits, then print what the user's own line prints.
pub fn claude_line() {
    let mut json = String::new();
    let _ = std::io::stdin().read_to_string(&mut json);
    let plan = bardeck_core::usage::claude(&json, util::now());
    if plan.is_some() {
        let _ = write_atomic(&crate::jobs::claude_file(), json.as_bytes());
    }
    if let Ok(line) = std::fs::read_to_string(earlier_line()) {
        let bash = (std::env::var_os("MSYSTEM").is_some() || std::env::var_os("SHELL").is_some()).then(git_bash).flatten();
        let args = if bash.is_some() { &["-c"][..] } else { &["-NoProfile", "-Command"][..] };
        let mut c = Command::new(bash.unwrap_or("powershell.exe".into()));
        c.args(args).arg(line).stdin(Stdio::piped()).creation_flags(CREATE_NO_WINDOW.0);
        if let Ok(mut p) = c.spawn() {
            if let Some(mut i) = p.stdin.take() {
                let _ = i.write_all(json.as_bytes());
            }
            let _ = p.wait();
            return;
        }
    }
    let v: serde_json::Value = serde_json::from_str(&json).unwrap_or_default();
    let ai = bardeck_core::config::Config::load(&crate::app::file("config.toml")).ai;
    let left = if ai.count == bardeck_core::config::Count::Left { " left" } else { "" };
    let mut out = v.pointer("/model/display_name").and_then(|m| m.as_str()).unwrap_or("Claude").to_string();
    for w in plan.iter().flat_map(|p| &p.windows) {
        out += &format!(" · {} {:.0}%{left}", if w.length < 86400 { "5h" } else { "7d" }, ai.shown(w.used / 100.0) * 100.0);
    }
    println!("{out}");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_menus_come_and_go() {
        let key = format!(r"Software\BarDeckTest\{}", std::process::id());
        assert!(!full_menus_at(&key));
        set_full_menus_at(&key, true).unwrap();
        assert!(full_menus_at(&key) && util::reg_text(HKEY_CURRENT_USER, &key, APP).is_some());
        set_full_menus_at(&key, false).unwrap();
        assert!(!full_menus_at(&key) && util::reg_text(HKEY_CURRENT_USER, &key, APP).is_none());
        util::reg_delete_tree(HKEY_CURRENT_USER, r"Software\BarDeckTest");
    }
    #[test]
    fn only_what_is_ours_goes_with_the_program() {
        let data = Path::new(r"C:\U\AppData\Local\BarDeck");
        let goes = |exe: &str| leaves(Path::new(exe), data).to_string_lossy().into_owned();
        assert_eq!(goes(r"C:\Apps\BarDeck\bardeck.exe"), r"C:\Apps\BarDeck");
        // Among the downloads there are other things.
        assert_eq!(goes(r"C:\U\Downloads\BarDeck-win-x64.exe"), r"C:\U\Downloads\BarDeck-win-x64.exe");
        // The settings go only when the user says so.
        assert_eq!(goes(r"C:\U\AppData\Local\BarDeck\bardeck.exe"), r"C:\U\AppData\Local\BarDeck\bardeck.exe");
    }
    /// Puts a small folder and a file in the Recycle Bin, so only by hand: `cargo test -- --ignored recycle`.
    #[test]
    #[ignore]
    fn recycle() {
        let top = std::env::temp_dir().join("it's a test");
        let (dir, file) = (top.join(APP), top.join("BarDeck-win-x64.exe"));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("bardeck.exe"), "x").unwrap();
        std::fs::write(&file, "x").unwrap();
        std::fs::write(top.join("other.txt"), "x").unwrap();
        // Stands for the program that is still running.
        let mut running = Command::new("ping.exe").args(["-n", "60", "127.0.0.1"]).stdout(Stdio::null()).spawn().unwrap();
        for what in [&dir, &file] {
            to_the_bin(what, running.id()).unwrap();
        }
        std::thread::sleep(Duration::from_secs(5));
        let waited = dir.exists() && file.exists();
        running.kill().unwrap();
        running.wait().unwrap();
        let end = std::time::Instant::now() + Duration::from_secs(20);
        while (dir.exists() || file.exists()) && std::time::Instant::now() < end {
            std::thread::sleep(Duration::from_millis(200));
        }
        assert!(waited, "gone while the program was running");
        assert!(!dir.exists() && !file.exists());
        assert!(top.join("other.txt").exists());
        std::fs::remove_dir_all(&top).unwrap();
    }
    #[test]
    fn only_a_task_that_starts_this_file_is_ours() {
        let file = Path::new(r"C:\A & B\bardeck.exe");
        assert!(starts(r"<Exec><Command>c:\a &amp; b\BarDeck.exe</Command></Exec>", file));
        assert!(starts(r#"<Command>"C:\A &amp; B\bardeck.exe"</Command>"#, file));
        assert!(!starts(r"<Command>C:\Other\bardeck.exe</Command>", file));
        assert!(!starts("", file));
    }
}
