//! What a program offers behind the right button of its icon: what was opened with it, and its own tasks.
use crate::util::{expand, indirect, take, text};
use bardeck_core::jumps::{Group, Jump, To};
use std::path::PathBuf;
use windows::core::*;
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Storage::EnhancedStorage::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::Common::IObjectArray;
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::Win32::UI::Shell::*;

/// Of each group.
const MOST: usize = 6;

/// Takes some milliseconds, so not on the thread of the interface.
pub fn read(id: &str) -> Vec<Group> {
    if id.eq_ignore_ascii_case(bardeck_core::tasks::EXPLORER) {
        return vec![Group { name: "Quick access".into(), jumps: places().unwrap_or_default() }];
    }
    let own = std::fs::read(file(id)).map(|b| own(&b)).unwrap_or_default();
    let known = |k: i32, name: &str| Group { name: name.into(), jumps: documents(id, k).unwrap_or_default() };
    let mut out = vec![];
    for part in own {
        match part {
            Part::Known(k) => out.push(if k == 1 { known(ADLT_FREQUENT.0, "Often used") } else { known(ADLT_RECENT.0, "Recent") }),
            Part::Own(name, jumps) => out.push(Group { name: indirect(&name), jumps }),
        }
    }
    // Without a list of its own Windows shows what is recent.
    if !out.iter().any(|g| g.jumps.iter().any(|j| matches!(j.to, To::File(_)))) {
        out.insert(0, known(ADLT_RECENT.0, "Recent"));
    }
    out.retain(|g| !g.jumps.is_empty());
    out
}
fn file(id: &str) -> PathBuf {
    let dir = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_default();
    dir.join(format!(r"Microsoft\Windows\Recent\CustomDestinations\{:x}.customDestinations-ms", bardeck_core::jumps::number(id)))
}
fn item(i: &IShellItem) -> Option<Jump> {
    unsafe {
        let path = take(i.GetDisplayName(SIGDN_FILESYSPATH).ok()?);
        // A drive that is not there, or a file on a sleeping server, must not hold everything up.
        (!path.starts_with(r"\\")).then_some(())?;
        std::path::Path::new(&path).exists().then_some(())?;
        Some(Jump { title: take(i.GetDisplayName(SIGDN_NORMALDISPLAY).ok()?), to: To::File(path) })
    }
}
fn documents(id: &str, kind: i32) -> Result<Vec<Jump>> {
    unsafe {
        let l: IApplicationDocumentLists = CoCreateInstance(&ApplicationDocumentLists, None, CLSCTX_ALL)?;
        l.SetAppID(&HSTRING::from(id))?;
        let all: IObjectArray = l.GetList(APPDOCLISTTYPE(kind), 24)?;
        let one = |i| {
            let u: IUnknown = all.GetAt(i).ok()?;
            match u.cast::<IShellItem>() {
                Ok(i) => item(&i),
                Err(_) => link(&u.cast().ok()?),
            }
        };
        Ok((0..all.GetCount()?).filter_map(one).take(MOST).collect())
    }
}
/// What is pinned in the File Explorer, and the folders used most.
fn places() -> Result<Vec<Jump>> {
    unsafe {
        let home: IShellItem = SHCreateItemFromParsingName(w!("shell:::{679f85cb-0220-4080-b29b-5540cc05aab6}"), None)?;
        let all: IEnumShellItems = home.BindToHandler(None, &BHID_EnumItems)?;
        let mut out = vec![];
        let mut one = [None];
        while out.len() < 10 && all.Next(&mut one, None).is_ok() {
            let Some(i) = one[0].take() else { break };
            out.extend(item(&i).filter(|j| matches!(&j.to, To::File(p) if std::path::Path::new(p).is_dir())));
        }
        Ok(out)
    }
}

const TITLE: PROPERTYKEY = PKEY_Title;
const LINE: PROPERTYKEY = PKEY_AppUserModel_IsDestListSeparator;
fn link(l: &IShellLinkW) -> Option<Jump> {
    unsafe {
        let store: Option<IPropertyStore> = l.cast().ok();
        let value = |k: &PROPERTYKEY| store.as_ref()?.GetValue(k).ok().map(|v| v.to_string()).filter(|s| !s.is_empty());
        if value(&LINE).is_some_and(|v| v != "0" && !v.eq_ignore_ascii_case("false")) {
            return None;
        }
        let read = |f: &dyn Fn(&mut [u16]) -> Result<()>| {
            let mut b = [0; 2048];
            f(&mut b).map(|()| text(&b)).unwrap_or_default()
        };
        let path = read(&|b| l.GetPath(b, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32));
        let args = value(&PKEY_Link_Arguments).unwrap_or_else(|| read(&|b| l.GetArguments(b)));
        let dir = read(&|b| l.GetWorkingDirectory(b));
        let title = value(&TITLE).or_else(|| Some(read(&|b| l.GetDescription(b)))).map(|t| indirect(&t)).filter(|t| !t.trim().is_empty())?;
        // Apps from the Store give their own name in place of a program.
        let store = std::path::Path::new(&path).file_name().and_then(|n| n.to_str()).filter(|n| n.contains('!') && !std::path::Path::new(&path).exists());
        let to = if path.is_empty() {
            To::App(value(&PKEY_AppUserModel_ID)?, args)
        } else if let Some(id) = store {
            To::App(id.into(), args)
        } else {
            To::Run { path: expand(&path), args, dir: expand(&dir) }
        };
        Some(Jump { title, to })
    }
}

enum Part {
    Own(String, Vec<Jump>),
    /// 1 for those used most, 2 for recent ones.
    Known(u32),
}
/// The list a program wrote itself: a head, then groups of links, one after the other.
fn own(b: &[u8]) -> Vec<Part> {
    let mut out = vec![];
    let _ = unsafe { groups(b, &mut out) };
    out
}
unsafe fn groups(b: &[u8], out: &mut Vec<Part>) -> Option<()> {
    unsafe {
        let s = SHCreateMemStream(Some(b))?;
        let get = |n: usize| {
            let mut v = vec![0u8; n];
            let mut got = 0;
            (s.Read(v.as_mut_ptr() as _, n as u32, Some(&mut got)).is_ok() && got as usize == n).then_some(v)
        };
        let number = || Some(u32::from_le_bytes(get(4)?.try_into().ok()?));
        (number()? == 2).then_some(())?;
        let n = number()?;
        number()?;
        for _ in 0..n.min(16) {
            let kind = number()?;
            if kind == 1 {
                out.push(Part::Known(number()?));
                get(4)?;
                continue;
            }
            let name = if kind == 0 {
                let len = u16::from_le_bytes(get(2)?.try_into().ok()?) as usize;
                let v = get(len * 2)?;
                String::from_utf16_lossy(&v.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect::<Vec<_>>())
            } else {
                "Tasks".to_string()
            };
            out.push(Part::Own(name, vec![]));
            for _ in 0..number()?.min(64) {
                // Only links: anything else would be a class of somebody else's choice.
                let class = get(16)?;
                (class == clsid()).then_some(())?;
                let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
                l.cast::<IPersistStream>().ok()?.Load(&s).ok()?;
                let Some(Part::Own(_, list)) = out.last_mut() else { return None };
                if list.len() < MOST {
                    list.extend(link(&l));
                }
            }
            get(4)?;
        }
        Some(())
    }
}
fn clsid() -> [u8; 16] {
    let g = ShellLink;
    let mut b = [0; 16];
    b[..4].copy_from_slice(&g.data1.to_le_bytes());
    b[4..6].copy_from_slice(&g.data2.to_le_bytes());
    b[6..8].copy_from_slice(&g.data3.to_le_bytes());
    b[8..].copy_from_slice(&g.data4);
    b
}

/// Do what a line of such a list says.
pub fn go(app: &str, to: &To) -> bool {
    match to {
        To::File(p) if std::path::Path::new(p).is_dir() => crate::util::open(p),
        To::File(p) => crate::apps::open_in(app, std::slice::from_ref(p)) || crate::util::open(p),
        To::Run { path, args, dir } => crate::util::start_in(path, args, dir),
        To::App(id, args) => crate::apps::activate(id, args),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rubbish_is_refused() {
        unsafe { _ = CoInitializeEx(None, COINIT_MULTITHREADED) };
        for b in [&[][..], &[2, 0, 0, 0], &[255; 400], &[2, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0, 9, 0, 0, 0, 7, 7, 7]] {
            assert!(own(b).iter().all(|p| matches!(p, Part::Own(_, l) if l.is_empty())));
        }
    }
}
