//! Notifications that other apps show.
use crate::sqlite::Db;
use crate::Post;
use bardeck_core::toast::{face, lines, link, phone, tag_words, tell, Face, Phone, Tell};
use std::collections::HashSet;
use std::ffi::CStr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::time::{Duration, SystemTime};
use windows::core::*;
use windows::Win32::System::Com::{CoAllowSetForegroundWindow, CoCreateInstance, CLSCTX_LOCAL_SERVER};
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::UI::Notifications::INotificationActivationCallback;
use windows::UI::Notifications::Management::*;
use windows::UI::Notifications::*;

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Note {
    pub id: u32,
    pub app: String,
    pub aumid: String,
    pub title: String,
    pub body: String,
    /// Seconds since 1970, UTC.
    pub at: i64,
    pub face: Option<Face>,
    /// Where a click leads, when the notification says so itself.
    pub link: Option<String>,
    /// Or what its program wants to hear, to find the right place by itself.
    pub tell: Option<Tell>,
    /// What else can be done with one of the phone.
    pub phone: Option<Phone>,
}
/// The name SyncDeck has for Windows.
pub const SYNC: &str = "Athathin.SyncDeck";
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// Windows does not let us read them.
    Denied,
    /// Everything there is, and which of it is new.
    All(Vec<Note>, Vec<u32>),
    /// How many messages wait in an app, by its id, as it says itself.
    Counts(Vec<(String, u32)>),
}
#[derive(Clone, Copy, Debug)]
pub enum Cmd {
    /// Switched on or off. While off nobody looks at the notifications.
    On(bool),
    Look,
    Remove(u32),
    Clear,
}

/// Read them from the list that Windows itself keeps. The official way to the words of a notification brings
/// some builds of Windows 11 down, along with whoever asked, as soon as there are three of them. It also leaves
/// out the pictures. `None` when the list cannot be read or looks different than expected. `known` are those
/// from the last time.
fn read(ids: &[u32], known: &[Note]) -> Option<Vec<Note>> {
    const ONE: &CStr =
        c"SELECT n.Payload, h.PrimaryId, n.ArrivalTime, n.Tag FROM Notification n JOIN NotificationHandler h ON h.RecordId = n.HandlerId WHERE n.Id = ?1 ORDER BY n.ArrivalTime DESC LIMIT 1";
    let db = Db::open(&store()?)?;
    let mut out = vec![];
    for id in ids {
        let Some([xml, sender, at, tag]) = db.rows(ONE, *id as i64)?.pop().and_then(|r| <[String; 4]>::try_from(r).ok()) else { continue };
        let mut lines = lines(&xml);
        let title = if lines.is_empty() { String::new() } else { lines.remove(0) };
        out.push(Note {
            id: *id,
            app: known.iter().find(|n| n.aumid == sender).map_or_else(|| crate::apps::sender_name(&sender), |n| n.app.clone()),
            phone: if sender.starts_with(SYNC) { phone(&xml) } else { None },
            aumid: sender,
            title,
            body: lines.join("\n"),
            at: at.parse::<i64>().unwrap_or(0) / 10_000_000 - 11_644_473_600,
            face: face(&xml),
            link: link(&xml),
            tell: tell(&xml, &tag),
        });
    }
    Some(out)
}
/// Where Windows keeps them.
fn store() -> Option<PathBuf> {
    Some(Path::new(&std::env::var_os("LOCALAPPDATA")?).join(r"Microsoft\Windows\Notifications\wpndatabase.db"))
}
/// When something was last written there. What is new changes this at once; what is removed may not.
fn written() -> Option<SystemTime> {
    let db = store()?;
    // Asked of the open file: the folder learns of it only when the writer lets go.
    let date = |p: &Path| std::fs::File::open(p).and_then(|f| f.metadata()?.modified()).ok();
    date(&db.with_extension("db-wal")).or_else(|| date(&db))
}
/// Whether anybody wants to know how many messages wait.
pub static COUNTS: AtomicBool = AtomicBool::new(false);
/// The numbers apps have put on their icons, and when the list was last written to.
#[derive(Default)]
struct Counts {
    at: Option<SystemTime>,
    last: Vec<(String, u32)>,
}
impl Counts {
    /// `None` when nothing is different.
    fn look(&mut self, at: Option<SystemTime>) -> Option<Vec<(String, u32)>> {
        const ALL: &CStr =
            c"SELECT h.PrimaryId, n.Payload FROM Notification n JOIN NotificationHandler h ON h.RecordId = n.HandlerId WHERE n.Type = 'badge' AND (n.ExpiryTime = 0 OR n.ExpiryTime > ?1)";
        let now = if COUNTS.load(Relaxed) {
            // Mostly this is all.
            if at.is_some() && at == self.at {
                return None;
            }
            self.at = at;
            let rows = Db::open(&store()?)?.rows(ALL, (crate::util::now() + 11_644_473_600) * 10_000_000)?;
            let one = |r: Vec<String>| <[String; 2]>::try_from(r).ok().and_then(|[id, xml]| Some((id, badge(&xml)?)));
            rows.into_iter().filter_map(one).collect()
        } else {
            self.at = None;
            vec![]
        };
        (now != self.last).then(|| {
            self.last.clone_from(&now);
            now
        })
    }
}
/// `<badge value="4"/>`. Signs instead of numbers are left out.
fn badge(xml: &str) -> Option<u32> {
    let v = xml.split_once("value=")?.1.get(1..)?;
    v.split(['"', '\'']).next()?.parse().ok().filter(|n| *n > 0)
}

/// The official way, in case the other one stops working.
fn ask(n: &UserNotification) -> Result<Note> {
    // Windows does not say who sent it when the program was not installed as a package.
    let info = n.AppInfo().ok();
    let mut lines = vec![];
    for b in n.Notification()?.Visual()?.Bindings()? {
        for t in b.GetTextElements()? {
            let t = t.Text()?.to_string();
            if !t.trim().is_empty() {
                lines.push(t.trim().to_string());
            }
        }
    }
    let title = if lines.is_empty() { String::new() } else { lines.remove(0) };
    Ok(Note {
        id: n.Id()?,
        app: info.as_ref().and_then(|i| i.DisplayInfo().ok()?.DisplayName().ok()).map(|s| s.to_string()).unwrap_or_default(),
        aumid: info.and_then(|i| i.AppUserModelId().ok()).map(|s| s.to_string()).unwrap_or_default(),
        title,
        body: lines.join("\n"),
        at: n.CreationTime()?.UniversalTime / 10_000_000 - 11_644_473_600,
        face: None,
        link: None,
        tell: None,
        phone: None,
    })
}

/// Tell a program which of its notifications was clicked, so that it can go to the right place, as the banners of Windows do.
/// It is started if it does not run. `false` when it named nobody to tell, or would not know what is meant.
pub fn clicked(aumid: &str, what: &Tell) -> bool {
    let Some(class) = crate::apps::listener(aumid) else { return false };
    let words = match what {
        Tell::Words(w) => Some(w.clone()),
        Tell::Name(n) => tag_words(n).filter(|_| by_name(&class)),
    };
    words.is_some_and(|w| pass_on(&class, aumid, &w).is_ok())
}
/// Whether this class goes by the names of notifications. Electron writes this about each that it registers.
fn by_name(class: &GUID) -> bool {
    crate::util::reg_text(HKEY_CURRENT_USER, &format!(r"Software\Classes\CLSID\{{{class:?}}}"), "").is_some_and(|name| name == "Electron Notification Activator")
}
fn pass_on(class: &GUID, aumid: &str, words: &str) -> Result<()> {
    unsafe {
        let who: INotificationActivationCallback = CoCreateInstance(class, None, CLSCTX_LOCAL_SERVER)?;
        // It may come to the front.
        let _ = CoAllowSetForegroundWindow(&who, None);
        who.Activate(&HSTRING::from(aumid), &HSTRING::from(words), &[])
    }
}

/// Not everything that is removed goes at once, or at all: Windows may keep handing it back. So what the user got rid of is
/// left out until it is no longer among those `present`; after that a new one may have its number.
fn still_gone(gone: &mut HashSet<u32>, present: &[u32]) {
    gone.retain(|id| present.contains(id));
}

/// The numbers of all there are.
fn present(l: &UserNotificationListener) -> Result<Vec<u32>> {
    Ok(l.GetNotificationsAsync(NotificationKinds::Toast)?.join()?.into_iter().filter_map(|n| n.Id().ok()).collect())
}

pub fn start(post: Post<Event>, on: bool) -> Sender<Cmd> {
    let (tx, rx) = channel();
    crate::util::thread("notifications", move || {
        // Sleeps until it is switched on; `false` when the program ends.
        let switched_on = || loop {
            match rx.recv() {
                Ok(Cmd::On(true)) => return true,
                Ok(_) => {}
                Err(_) => return false,
            }
        };
        if !on && !switched_on() {
            return;
        }
        let Ok(l) = crate::util::patiently(UserNotificationListener::Current) else { return post(Event::Denied) };
        let allowed = |s: Result<UserNotificationListenerAccessStatus>| s.is_ok_and(|s| s == UserNotificationListenerAccessStatus::Allowed);
        if !allowed(l.GetAccessStatus()) && !allowed(l.RequestAccessAsync().and_then(|a| a.join())) {
            post(Event::Denied);
        }
        // Whether the list goes out even if it is the same as before.
        let mut asked = true;
        let mut last: Vec<Note> = vec![];
        // What there was at the last look, words or not.
        let (mut looked, mut late): (Vec<u32>, u32) = (vec![], 0);
        let mut seen: Option<HashSet<u32>> = None;
        let mut gone: HashSet<u32> = HashSet::new();
        let mut counts = Counts::default();
        // What was written before the last look, and how often that has been enough to go by.
        let (mut before, mut quiet) = (None, 0);
        // Windows takes a moment to forget them. Afterwards the list is reported in any case, because the panel has
        // already dropped what may still be there.
        let forget = |ids: &[u32], gone: &mut HashSet<u32>| {
            gone.extend(ids);
            for id in ids {
                let _ = l.RemoveNotification(*id);
            }
            std::thread::sleep(Duration::from_millis(300));
            true
        };
        loop {
            // The change event only works for packaged apps, so look every now and then.
            let mut idle = false;
            match rx.recv_timeout(Duration::from_millis(1500)) {
                Ok(Cmd::Remove(id)) => asked |= forget(&[id], &mut gone),
                // `ClearNotifications` is for packaged apps: for others it finds nothing to clear.
                Ok(Cmd::Clear) => asked |= forget(&present(&l).unwrap_or_default(), &mut gone),
                Ok(Cmd::On(false)) => {
                    if !switched_on() {
                        break;
                    }
                    // What came in the meantime is not news.
                    (last, looked, late, seen) = (vec![], vec![], 0, None);
                }
                Ok(Cmd::Look | Cmd::On(true)) => {}
                Err(RecvTimeoutError::Timeout) => idle = true,
                Err(_) => break,
            }
            let at = written();
            // Where there is nothing, nothing can be removed, so the date tells enough. Now and then it is not trusted.
            idle &= !asked && seen.is_some() && late == 0 && looked.is_empty() && at.is_some() && at == before && quiet < 10;
            quiet = if idle { quiet + 1 } else { 0 };
            if !idle && !allowed(l.GetAccessStatus()) {
                if !asked {
                    asked = true;
                    post(Event::Denied);
                }
                continue;
            }
            if let Some(c) = counts.look(at) {
                post(Event::Counts(c));
            }
            if idle {
                continue;
            }
            let Ok(list) = l.GetNotificationsAsync(NotificationKinds::Toast).and_then(|a| a.join()) else { continue };
            before = at;
            let ids: Vec<u32> = (&list).into_iter().filter_map(|n| n.Id().ok()).collect();
            still_gone(&mut gone, &ids);
            if !asked && seen.is_some() && ids.len() == looked.len() && ids.iter().all(|i| looked.contains(i)) {
                continue;
            }
            let mut now = match read(&ids, &last) {
                Some(v) => v,
                None if late < 5 => {
                    late += 1;
                    continue;
                }
                None => list.into_iter().filter_map(|n| ask(&n).ok()).collect(),
            };
            // One that is not written down yet is there the next time. If it never is, that is that.
            late = if now.len() < ids.len() && late < 5 { late + 1 } else { 0 };
            looked = if late == 0 { ids } else { vec![] };
            now.retain(|n| !gone.contains(&n.id) && (!n.title.is_empty() || !n.body.is_empty()));
            now.sort_by_key(|n| std::cmp::Reverse(n.at));
            let ids: HashSet<u32> = now.iter().map(|n| n.id).collect();
            // What was there before we started is not news.
            let new = seen.as_ref().map_or(vec![], |s| ids.difference(s).copied().collect());
            seen = Some(ids);
            if asked || now != last {
                asked = false;
                last = now.clone();
                post(Event::All(now, new));
            }
        }
    });
    tx
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Com::*;
    use windows::Win32::UI::Notifications::*;
    /// Stands for a program that listens to clicks.
    #[implement(INotificationActivationCallback)]
    struct Ear(std::sync::mpsc::Sender<(String, String)>);
    impl INotificationActivationCallback_Impl for Ear_Impl {
        fn Activate(&self, app: &PCWSTR, words: &PCWSTR, _: *const NOTIFICATION_USER_INPUT_DATA, _: u32) -> Result<()> {
            let _ = unsafe { self.0.send((app.to_string()?, words.to_string()?)) };
            Ok(())
        }
    }
    #[implement(IClassFactory)]
    struct Door(INotificationActivationCallback);
    impl IClassFactory_Impl for Door_Impl {
        fn CreateInstance(&self, _: Ref<IUnknown>, iid: *const GUID, out: *mut *mut std::ffi::c_void) -> Result<()> {
            unsafe { self.0.query(iid, out).ok() }
        }
        fn LockServer(&self, _: BOOL) -> Result<()> {
            Ok(())
        }
    }
    #[test]
    fn the_program_hears_of_a_click() {
        let class = GUID::from_u128(0x3f0c1a52_7d6e_4b1c_9a57_52c1d90e6b11 ^ std::process::id() as u128);
        let (tx, rx) = channel();
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            assert!(pass_on(&class, "Some.App", "a").is_err(), "nobody listens yet");
            let door: IClassFactory = Door(Ear(tx).into()).into();
            let open = CoRegisterClassObject(&class, &door, CLSCTX_LOCAL_SERVER, REGCLS_MULTIPLEUSE).unwrap();
            pass_on(&class, "Some.App", "action=open&chat=7").unwrap();
            CoRevokeClassObject(open).unwrap();
        }
        assert_eq!(rx.try_recv().unwrap(), ("Some.App".to_string(), "action=open&chat=7".to_string()));
    }
    #[test]
    fn numbers_on_icons() {
        assert_eq!(
            (badge(r#"<badge value="4"/>"#), badge("<badge value='12' version='1'/>"), badge(r#"<badge value="alert"/>"#), badge(r#"<badge value="0"/>"#), badge("")),
            (Some(4), Some(12), None, None, None)
        );
    }
    #[test]
    fn what_was_cleared_stays_away_until_windows_forgets_it() {
        let mut gone = HashSet::from([1, 2]);
        still_gone(&mut gone, &[1, 3]);
        assert_eq!(gone, HashSet::from([1]));
        still_gone(&mut gone, &[]);
        assert!(gone.is_empty(), "its number may be used again");
    }
}
