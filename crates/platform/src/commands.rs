//! What apps add to the desktop only in the short menu of Windows 11. The full menu does not have it, but the apps say in their
//! package what it is, and do it for whoever asks.
use crate::image::{from_hicon, Pixels};
use crate::util::{desktop, thread};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::core::{GUID, HSTRING, PWSTR};
use windows::Management::Deployment::PackageManager;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, HICON};

#[derive(Clone, Debug)]
pub struct Command {
    pub id: u128,
    pub title: String,
    pub picture: Option<Pixels>,
}
struct Known {
    all: Vec<Command>,
    asked: Option<Instant>,
}
static KNOWN: Mutex<Known> = Mutex::new(Known { all: vec![], asked: None });

/// Those known by now. Asking takes a moment, so whoever opens a menu gets the answer of the time before.
pub fn known() -> Vec<Command> {
    KNOWN.lock().unwrap().all.clone()
}
/// Ask again, unless that was just done.
pub fn refresh() {
    let mut k = KNOWN.lock().unwrap();
    if k.asked.is_some_and(|t| t.elapsed() < Duration::from_secs(300)) {
        return;
    }
    k.asked = Some(Instant::now());
    drop(k);
    thread("commands", || {
        let all = ask();
        KNOWN.lock().unwrap().all = all;
    });
}
pub fn run(id: u128) {
    thread("command", move || {
        let done = || unsafe { command(id)?.Invoke(&place()?, None) };
        if let Err(e) = done() {
            eprintln!("a command of the desktop: {e}");
        }
    });
}

fn command(id: u128) -> windows::core::Result<IExplorerCommand> {
    unsafe { CoCreateInstance(&GUID::from_u128(id), None, CLSCTX_ALL) }
}
/// One that is switched off in its app hides itself.
fn shows(c: &IExplorerCommand, place: Option<&IShellItemArray>) -> bool {
    unsafe { c.GetState(place, true) }.is_ok_and(|s| s == ECS_ENABLED.0 as u32)
}
fn place() -> windows::core::Result<IShellItemArray> {
    let path = desktop().unwrap_or_default();
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path.as_path()), None)?;
        SHCreateShellItemArrayFromShellItem(&item)
    }
}
fn ask() -> Vec<Command> {
    let (Ok(place), Ok(packages)) = (place(), PackageManager::new().and_then(|m| m.FindPackagesByUserSecurityId(&HSTRING::new()))) else { return vec![] };
    let manifests = packages.into_iter().filter_map(|p| std::fs::read_to_string(std::path::Path::new(&p.InstalledPath().ok()?.to_string()).join("AppxManifest.xml")).ok());
    let mut ids: Vec<u128> = manifests.flat_map(|m| classes(&m)).collect();
    ids.sort_unstable();
    ids.dedup();
    let one = |id: u128| unsafe {
        let c = command(id).ok()?;
        // Explorer asks for the empty space without saying where, and some answer only that.
        if !shows(&c, Some(&place)) && !shows(&c, None) {
            return None;
        }
        let title = take(c.GetTitle(&place).ok()?).replace('&', "");
        let picture = c.GetIcon(&place).ok().and_then(|p| picture(&take(p)));
        (!title.is_empty()).then_some(Command { id, title, picture })
    };
    ids.into_iter().filter_map(one).collect()
}
fn take(p: PWSTR) -> String {
    unsafe {
        let s = if p.is_null() { String::new() } else { p.to_string().unwrap_or_default() };
        CoTaskMemFree(Some(p.0 as _));
        s
    }
}
/// `file,number`, or a file alone.
fn picture(from: &str) -> Option<Pixels> {
    let (file, n) = from.rsplit_once(',').and_then(|(f, n)| Some((f, n.trim().parse().ok()?))).unwrap_or((from, 0));
    let mut h = HICON::default();
    unsafe {
        SHDefExtractIconW(&HSTRING::from(file.trim_matches('"')), n, 0, Some(&mut h), None, 32).ok().ok()?;
        let p = from_hicon(h);
        let _ = DestroyIcon(h);
        p
    }
}
/// The commands for the empty space of a folder in the manifest of a package.
fn classes(manifest: &str) -> Vec<u128> {
    let value = |s: &str, name: &str| s.split_once(&format!("{name}=\"")).and_then(|s| s.1.split_once('"')).map(|s| s.0.to_string());
    let types = manifest.split(":ItemType ").skip(1).map(|t| t.split(":ItemType>").next().unwrap_or(t));
    let ours = types.filter(|t| value(t, "Type").is_some_and(|v| v.eq_ignore_ascii_case(r"Directory\Background")));
    ours.flat_map(|t| t.split(":Verb ").skip(1)).filter_map(|v| u128::from_str_radix(&value(v, "Clsid")?.replace(['-', '{', '}'], ""), 16).ok()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_what_is_for_the_empty_space_of_a_folder() {
        let m = r#"<desktop4:FileExplorerContextMenus>
            <desktop5:ItemType Type="Directory"><desktop5:Verb Id="A" Clsid="00000000-0000-0000-0000-000000000001" /></desktop5:ItemType>
            <desktop5:ItemType Type="Directory\Background">
                <desktop5:Verb Id="A" Clsid="1861E28B-A1F0-4EF4-A1FE-4C8CA88E2174" /><desktop5:Verb Id="B" Clsid="{00000000-0000-0000-0000-000000000002}" />
            </desktop5:ItemType>
            <desktop4:ItemType Type="*"><desktop4:Verb Id="A" Clsid="00000000-0000-0000-0000-000000000003" /></desktop4:ItemType>"#;
        assert_eq!(classes(m), [0x1861E28B_A1F0_4EF4_A1FE_4C8CA88E2174, 2]);
        assert!(classes("<Package/>").is_empty());
    }
    /// What the apps of this PC say.
    #[test]
    #[ignore]
    fn live() {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let t = Instant::now();
        for c in ask() {
            println!("{} {:x} {:?}", c.title, c.id, c.picture.map(|p| (p.w, p.h)));
        }
        println!("{:?}", t.elapsed());
    }
}
