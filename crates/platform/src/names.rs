//! Our own list of all files on this PC, so that Start finds them while one types.
//!
//! The list is one file in our folder and is searched right there: nothing of it stays in memory while Start is closed. It is
//! kept up to date by the journal in which Windows writes down what changes on a disk. That is read when Start opens, so
//! nothing runs in between.
use crate::files::Hit;
use crate::util::{self, text};
use bardeck_core::names::{dull, plain, skipped, small, within_skipped, Builder, Dir, Names};
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Ioctl::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Threading::*;
use windows::Win32::System::IO::DeviceIoControl;

/// With this at its end the list is whole. Another number for another way of writing it.
const MARK: [u8; 8] = *b"BDNames1";
/// More folders than this are not worth following one by one.
const MANY: usize = 20_000;
/// Nor are more names than this, in bytes: they are kept in memory.
const LONG: usize = 8 << 20;
/// A disk that keeps no journal is looked through again after this long.
const OLD: i64 = 6 * 3600;

/// How far we have read in the journal of a disk.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
struct Mark {
    disk: char,
    /// 0 when it keeps none.
    journal: u64,
    next: i64,
}
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
struct Tail {
    names: usize,
    dirs: usize,
    at: i64,
    marks: Vec<Mark>,
}

/// The list, as it lies on the disk.
struct Map {
    view: MEMORY_MAPPED_VIEW_ADDRESS,
    tail: Tail,
}
unsafe impl Send for Map {}
unsafe impl Sync for Map {}
impl Map {
    fn open() -> Option<Self> {
        let file = File::open(path()).ok()?;
        let len = file.metadata().ok()?.len() as usize;
        unsafe {
            let h = Owned::new(CreateFileMappingW(handle(&file), None, PAGE_READONLY, 0, 0, None).ok()?);
            let view = MapViewOfFile(*h, FILE_MAP_READ, 0, 0, 0);
            if view.Value.is_null() {
                return None;
            }
            let mut m = Self { view, tail: Tail::default() };
            m.tail = tail(std::slice::from_raw_parts(view.Value as *const u8, len))?;
            Some(m)
        }
    }
    fn names(&self) -> Names<'_> {
        // `tail` made sure that both are there, and that the folders begin where a number may.
        unsafe {
            let at = self.view.Value as *const u8;
            Names { names: std::slice::from_raw_parts(at, self.tail.names), dirs: std::slice::from_raw_parts(at.add(self.tail.names) as *const Dir, self.tail.dirs) }
        }
    }
}
impl Drop for Map {
    fn drop(&mut self) {
        unsafe {
            let _ = UnmapViewOfFile(self.view);
        }
    }
}
/// What is written at the end of the list, if the list is whole.
fn tail(all: &[u8]) -> Option<Tail> {
    let rest = all.strip_suffix(&MARK)?;
    let (rest, n) = rest.split_last_chunk::<4>()?;
    let start = rest.len().checked_sub(u32::from_le_bytes(*n) as usize)?;
    let t: Tail = serde_json::from_slice(&rest[start..]).ok()?;
    (t.names % 4 == 0 && t.dirs.checked_mul(size_of::<Dir>())?.checked_add(t.names)? == start).then_some(t)
}

/// What is in a folder, and which of it are folders.
type Inside = Vec<(String, bool)>;
/// Folders that are different from what the list says, with all that is in them.
struct News {
    paths: HashSet<String>,
    list: Builder,
    marks: Vec<Mark>,
}
impl News {
    /// What was new before, but for what is newer still.
    fn new(before: Option<&News>, found: HashMap<String, Inside>, marks: Vec<Mark>) -> Self {
        let mut n = News { paths: HashSet::new(), list: Builder::default(), marks };
        if let Some(b) = before {
            let old = b.names();
            for i in 0..old.dirs.len() {
                let path = old.path(i as u32);
                if !found.contains_key(&path) {
                    n.list.copy(old, i);
                    n.paths.insert(path);
                }
            }
        }
        for (path, inside) in found {
            n.list.root(&path);
            for (name, folder) in inside {
                n.list.add(&name, folder);
            }
            n.paths.insert(path);
        }
        n
    }
    fn names(&self) -> Names<'_> {
        Names { names: &self.list.names, dirs: &self.list.dirs }
    }
}

#[derive(Default)]
struct Now {
    map: Option<Arc<Map>>,
    news: Option<Arc<News>>,
}
static NOW: Mutex<Now> = Mutex::new(Now { map: None, news: None });
static BUSY: AtomicBool = AtomicBool::new(false);
static WANTED: AtomicBool = AtomicBool::new(false);
/// Only a list that was there may be made: this is not the shell.
static AGAIN: AtomicBool = AtomicBool::new(false);

fn now() -> MutexGuard<'static, Now> {
    NOW.lock().unwrap_or_else(|e| e.into_inner())
}
fn path() -> PathBuf {
    util::data_dir().join("names.dat")
}
fn handle(f: &File) -> HANDLE {
    HANDLE(std::os::windows::io::AsRawHandle::as_raw_handle(f))
}
fn map() -> Option<Arc<Map>> {
    if let Some(m) = &now().map {
        return Some(m.clone());
    }
    let m = Arc::new(Map::open()?);
    now().map = Some(m.clone());
    Some(m)
}

/// Bring the list up to date, or make it if there is none. Takes its time: not for the thread of the windows.
pub fn refresh() {
    WANTED.store(true, SeqCst);
    if BUSY.swap(true, SeqCst) {
        return;
    }
    let fresh = map().is_some_and(|m| follow(&m));
    if !fresh && WANTED.load(SeqCst) {
        // An interrupted one is begun anew the next time.
        if let Err(e) = quietly(make) {
            eprintln!("cannot list the files: {e}");
        }
    }
    BUSY.store(false, SeqCst);
}
/// After `serve`: hang up, and bring a list that is there up to date. Without one the user does not want any.
pub fn renew() {
    unsafe {
        use windows::Win32::System::Console::*;
        // Whoever asked reads until this is closed, and must not wait for what comes now.
        if let Ok(out) = GetStdHandle(STD_OUTPUT_HANDLE) {
            let _ = SetStdHandle(STD_OUTPUT_HANDLE, HANDLE::default());
            let _ = CloseHandle(out);
        }
    }
    if path().exists() {
        AGAIN.store(true, SeqCst);
        refresh();
    }
}
/// Nobody is searching any more: let go of the memory.
pub fn rest() {
    now().map = None;
}
/// It is not wanted any more, and neither is what it says about this PC.
pub fn forget() {
    WANTED.store(false, SeqCst);
    *now() = Now::default();
    let _ = std::fs::remove_file(path());
}

/// Files and folders with every word of `query` in their names, best first. `None` as long as there is no list.
pub fn search(query: &str, max: usize, wanted: impl Fn() -> bool) -> Option<Vec<Hit>> {
    let map = map()?;
    let news = now().news.clone();
    let whole = plain(&small(query.trim()));
    let words: Vec<String> = whole.split_whitespace().map(str::to_string).collect();
    let mut take = 200;
    loop {
        let old = map.names().find(&words, &whole, take, &wanted);
        let full = old.len() == take;
        let mut all: Vec<(i32, String, bool)> = vec![];
        let is_new = |dir: &str| news.as_ref().is_some_and(|n| n.paths.contains(dir));
        for f in old {
            let (dir, name) = map.names().place(f);
            if !is_new(&dir) {
                all.push((f.0, format!("{dir}\\{name}"), map.names().folder(f)));
            }
        }
        if let Some(n) = &news {
            let n = n.names();
            all.extend(n.find(&words, &whole, take, &wanted).into_iter().map(|f| {
                let (dir, name) = n.place(f);
                (f.0, format!("{dir}\\{name}"), n.folder(f))
            }));
        }
        // Of equally good ones the last changed. What cannot be asked is gone.
        let mut all: Vec<_> = all.into_iter().filter_map(|(s, p, folder)| Some((s, wanted().then(|| changed(&p)).flatten()?, p, folder))).collect();
        if !wanted() {
            return Some(vec![]);
        }
        all.sort_by_key(|x| Reverse((x.0, x.1)));
        if all.len() < max && full && take < 20_000 {
            take *= 10;
            continue;
        }
        let hit = |(_, _, p, folder): (i32, u64, String, bool)| {
            let path = proper(&p)?;
            Some(Hit { name: path.rsplit('\\').next()?.to_string(), path, folder })
        };
        return Some(all.into_iter().filter_map(hit).take(max).collect());
    }
}
/// Paths longer than usual need this before them.
fn long(path: &str) -> HSTRING {
    HSTRING::from(format!(r"\\?\{path}"))
}
fn changed(path: &str) -> Option<u64> {
    let mut d = WIN32_FILE_ATTRIBUTE_DATA::default();
    unsafe { GetFileAttributesExW(&long(path), GetFileExInfoStandard, &mut d as *mut _ as _).ok()? };
    Some((d.ftLastWriteTime.dwHighDateTime as u64) << 32 | d.ftLastWriteTime.dwLowDateTime as u64)
}
/// The path as its folders write it, with their capitals. Nothing is opened for it, so nothing is fetched from a cloud.
fn proper(path: &str) -> Option<String> {
    let mut out = path.get(..2)?.to_uppercase();
    for part in path.get(3..)?.split('\\') {
        let mut d = WIN32_FIND_DATAW::default();
        unsafe {
            let h = FindFirstFileW(&long(&format!("{out}\\{part}")), &mut d).ok()?;
            let _ = FindClose(h);
        }
        out = format!("{out}\\{}", text(&d.cFileName));
    }
    Some(out)
}

/// What is in a folder. Links to other places are not followed, or some things would be found twice.
fn look(path: &str, mut each: impl FnMut(String, bool, bool)) -> bool {
    let mut d = WIN32_FIND_DATAW::default();
    unsafe {
        let Ok(h) = FindFirstFileExW(&long(&format!("{path}\\*")), FindExInfoBasic, &mut d as *mut _ as _, FindExSearchNameMatch, None, FIND_FIRST_EX_LARGE_FETCH) else { return false };
        loop {
            let name = text(&d.cFileName);
            if name != "." && name != ".." {
                let folder = d.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY.0 != 0;
                // A folder of OneDrive has a mark as well, but this bit is only in those that stand for something else.
                let link = d.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 && d.dwReserved0 & 0x2000_0000 != 0;
                each(small(&name), folder, folder && !link);
            }
            if FindNextFileW(h, &mut d).is_err() {
                break;
            }
        }
        let _ = FindClose(h);
    }
    true
}

/// Work that has to wait whenever somebody else needs the processor or the disk.
fn quietly<R>(f: impl FnOnce() -> R) -> R {
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN);
        let r = f();
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_END);
        r
    }
}
/// Look through all disks and write the list.
fn make() -> std::io::Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    let (to, part) = (path(), path().with_extension("new"));
    std::fs::create_dir_all(util::data_dir())?;
    // The shell and `renew` are two programs: only one at a time, and Windows lets go of it when that one ends.
    let _alone = std::fs::OpenOptions::new().write(true).create(true).truncate(false).share_mode(0).open(path().with_extension("lock"))?;
    let mut out = BufWriter::new(File::create(&part)?);
    // Whatever changes from here on is in the journal.
    let marks: Vec<Mark> = crate::stats::fixed().into_iter().map(mark).collect();
    let mut b = Builder::default();
    let mut size = 0;
    for m in &marks {
        let root = format!("{}:", m.disk.to_ascii_lowercase());
        let Some(first) = b.root(&root) else { break };
        let mut todo = vec![];
        list(&mut b, first, &root, &mut todo);
        while let Some((up, name, path)) = todo.pop() {
            if !WANTED.load(SeqCst) {
                drop(out);
                return std::fs::remove_file(part);
            }
            let dir = b.enter(up, name, dull(&path));
            list(&mut b, dir, &path, &mut todo);
            if b.names.len() > 1 << 20 {
                let names = b.take();
                size += names.len();
                out.write_all(&names)?;
            }
        }
    }
    let mut names = b.take();
    names.resize(names.len() + (4 - (size + names.len()) % 4) % 4, 0);
    size += names.len();
    out.write_all(&names)?;
    for d in &b.dirs {
        for n in d {
            out.write_all(&n.to_le_bytes())?;
        }
    }
    let t = serde_json::to_vec(&Tail { names: size, dirs: b.dirs.len(), at: util::now(), marks })?;
    out.write_all(&t)?;
    out.write_all(&(t.len() as u32).to_le_bytes())?;
    out.write_all(&MARK)?;
    out.into_inner().map_err(|e| e.into_error())?.sync_all()?;
    let mut n = now();
    // Gone meanwhile: the shell was told to forget it.
    if !WANTED.load(SeqCst) || AGAIN.load(SeqCst) && !to.exists() {
        return std::fs::remove_file(part);
    }
    // A file that is being read cannot be replaced. A search that is under way still has it.
    n.map = None;
    for _ in 0..40 {
        if std::fs::rename(&part, &to).is_ok() {
            n.news = None;
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    std::fs::remove_file(part)
}
/// Adds what is in a folder, and leaves the folders in it for later.
fn list(b: &mut Builder, dir: u32, path: &str, todo: &mut Vec<(u32, u32, String)>) {
    look(path, |name, folder, enter| {
        let inside = format!("{path}\\{name}");
        if folder && skipped(&inside) {
            return;
        }
        if let (Some(at), true) = (b.add(&name, folder), enter) {
            todo.push((dir, at, inside));
        }
    });
}

/// A disk, as far as anybody may open it: enough for its journal, and to find a folder by its number.
fn open(disk: char) -> Option<Owned<HANDLE>> {
    let name = HSTRING::from(format!(r"\\.\{disk}:"));
    unsafe { Some(Owned::new(CreateFileW(&name, (FILE_TRAVERSE | SYNCHRONIZE).0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, None).ok()?)) }
}
fn journal(disk: &HANDLE) -> Option<USN_JOURNAL_DATA_V0> {
    let (mut j, mut n) = (USN_JOURNAL_DATA_V0::default(), 0);
    unsafe { DeviceIoControl(*disk, FSCTL_QUERY_USN_JOURNAL, None, 0, Some(&mut j as *mut _ as _), size_of_val(&j) as u32, Some(&mut n), None).ok()? };
    Some(j)
}
fn mark(disk: char) -> Mark {
    let j = open(disk).and_then(|d| journal(&d));
    Mark { disk, journal: j.map_or(0, |j| j.UsnJournalID), next: j.map_or(0, |j| j.NextUsn) }
}

/// Read what has changed since the last time. False when the list has to be made anew.
fn follow(map: &Map) -> bool {
    let news = now().news.clone();
    let marks = news.as_ref().map_or(&map.tail.marks, |n| &n.marks).clone();
    if !marks.iter().map(|m| m.disk).eq(crate::stats::fixed()) {
        return false;
    }
    let (mut next, mut found) = (vec![], HashMap::new());
    for m in marks {
        if m.journal == 0 {
            if util::now() - map.tail.at > OLD {
                return false;
            }
            next.push(m);
            continue;
        }
        let Some((to, changed, moved)) = open(m.disk).and_then(|d| changes(&d, &m)) else { return false };
        next.push(to);
        let mut todo = moved;
        for path in changed.into_iter().filter(|p| !within_skipped(p)) {
            enlist(&path, &mut found, None);
        }
        // With a folder that got another name or place, everything in it has moved.
        while let Some(path) = todo.pop() {
            if found.len() > MANY {
                return false;
            }
            if !within_skipped(&path) {
                enlist(&path, &mut found, Some(&mut todo));
            }
        }
    }
    if found.is_empty() && news.is_some() {
        // Only the place in the journal is another one, and that much is read again in no time.
        return true;
    }
    let n = News::new(news.as_deref(), found, next);
    if n.paths.len() > MANY || n.list.names.len() > LONG {
        return false;
    }
    now().news = Some(Arc::new(n));
    true
}
fn enlist(path: &str, found: &mut HashMap<String, Inside>, mut deeper: Option<&mut Vec<String>>) {
    let mut names = vec![];
    look(path, |name, folder, enter| {
        let inside = format!("{path}\\{name}");
        if folder && skipped(&inside) {
            return;
        }
        if let (Some(d), true) = (&mut deeper, enter) {
            d.push(inside);
        }
        names.push((name, folder));
    });
    found.insert(path.to_string(), names);
}
/// The folders in which something was made, removed or renamed, and those that were renamed themselves. `None` when the
/// journal does not reach back that far.
fn changes(disk: &HANDLE, m: &Mark) -> Option<(Mark, Vec<String>, Vec<String>)> {
    let j = journal(disk)?;
    if j.UsnJournalID != m.journal || m.next < j.FirstUsn {
        return None;
    }
    let (mut dirs, mut moved) = (HashSet::new(), HashSet::new());
    let mut buf = vec![0u64; 16 * 1024];
    let mut at = m.next;
    while at < j.NextUsn {
        let ask = READ_USN_JOURNAL_DATA_V0 {
            StartUsn: at,
            ReasonMask: USN_REASON_FILE_CREATE | USN_REASON_FILE_DELETE | USN_REASON_RENAME_NEW_NAME | USN_REASON_RENAME_OLD_NAME,
            UsnJournalID: j.UsnJournalID,
            ..Default::default()
        };
        let mut n = 0;
        // This one needs no rights. It leaves out the names, but says in which folder it was.
        unsafe {
            DeviceIoControl(
                *disk,
                FSCTL_READ_UNPRIVILEGED_USN_JOURNAL,
                Some(&ask as *const _ as _),
                size_of_val(&ask) as u32,
                Some(buf.as_mut_ptr() as _),
                size_of_val(&buf[..]) as u32,
                Some(&mut n),
                None,
            )
            .ok()?
        };
        let bytes = unsafe { std::slice::from_raw_parts(buf.as_ptr() as *const u8, (n as usize).min(size_of_val(&buf[..]))) };
        let next = i64::from_le_bytes(bytes.get(..8)?.try_into().ok()?);
        let mut rest = &bytes[8..];
        while rest.len() >= size_of::<USN_RECORD_V2>() {
            let r = unsafe { &*(rest.as_ptr() as *const USN_RECORD_V2) };
            if r.MajorVersion == 2 {
                dirs.insert(r.ParentFileReferenceNumber);
                if r.FileAttributes & FILE_ATTRIBUTE_DIRECTORY.0 != 0 && r.Reason & USN_REASON_RENAME_NEW_NAME != 0 {
                    moved.insert(r.FileReferenceNumber);
                }
            }
            rest = rest.get(r.RecordLength.max(8) as usize..).unwrap_or_default();
        }
        if next <= at {
            break;
        }
        at = next;
    }
    if dirs.len() > MANY {
        return None;
    }
    let paths = |all: HashSet<u64>| all.into_iter().filter_map(|id| by_number(disk, id)).collect();
    Some((Mark { next: at, ..*m }, paths(dirs), paths(moved)))
}
/// The path of a folder, if it is still there.
fn by_number(disk: &HANDLE, id: u64) -> Option<String> {
    let id = FILE_ID_DESCRIPTOR { dwSize: size_of::<FILE_ID_DESCRIPTOR>() as u32, Type: FileIdType, Anonymous: FILE_ID_DESCRIPTOR_0 { FileId: id as i64 } };
    let mut b = vec![0u16; 2048];
    let n = unsafe {
        let h = Owned::new(OpenFileById(*disk, &id, FILE_READ_ATTRIBUTES.0, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, None, FILE_FLAG_BACKUP_SEMANTICS).ok()?);
        GetFinalPathNameByHandleW(*h, &mut b, FILE_NAME_NORMALIZED) as usize
    };
    let path = String::from_utf16(b.get(..n)?).ok()?;
    Some(small(path.strip_prefix(r"\\?\")?.trim_end_matches('\\')))
}

/// Answers another program, FileDeck, until it has no more questions. Each is a line with how many names it wants and what to
/// look for; the answer is a path on each line, and an empty line. Ends when there is no list, or one too old to be brought up
/// to date: that is for `renew`.
pub fn serve(ask: impl std::io::BufRead, mut tell: impl Write) -> Option<()> {
    let mut at = 0;
    for line in ask.lines() {
        let line = line.ok()?;
        let (max, what) = line.split_once(' ')?;
        let max = max.parse::<usize>().ok()?.min(5000);
        let m = map()?;
        if m.tail.at != at {
            // The shell has made a new list. What was new to the old one may not be to this.
            at = m.tail.at;
            now().news = None;
        }
        if !follow(&m) {
            return None;
        }
        drop(m);
        let hits = search(what, max, || true)?;
        // While somebody has the list open it cannot be replaced.
        rest();
        for h in hits {
            writeln!(tell, "{}", h.path).ok()?;
        }
        writeln!(tell).and_then(|()| tell.flush()).ok()?;
    }
    Some(())
}

/// What the list costs and does, for measuring: how long it took, how many names, how big.
pub fn measure() -> String {
    let t = Instant::now();
    refresh();
    let took = t.elapsed();
    let Some(m) = map() else { return "no list".into() };
    let names = m.names().names.iter().filter(|b| **b == 1 || **b == 2).count();
    let news = now().news.as_ref().map_or(0, |n| n.paths.len());
    format!("{} ms, {names} names, {} folders, {} MB, {news} changed", took.as_millis(), m.tail.dirs, (m.tail.names + m.tail.dirs * 12) >> 20)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_list_that_is_not_whole_is_no_list() {
        assert!(tail(b"").is_none() && tail(&MARK).is_none());
        let t = serde_json::to_vec(&Tail { names: 4, dirs: 1, at: 0, marks: vec![] }).unwrap();
        let whole = |names: usize| [vec![1; names], vec![0; 12], t.clone(), (t.len() as u32).to_le_bytes().to_vec(), MARK.to_vec()].concat();
        assert!(tail(&whole(4)).is_some_and(|t| t.dirs == 1));
        assert!(tail(&whole(8)).is_none() && tail(&whole(4)[..40]).is_none());
        assert!(tail(&[&u32::MAX.to_le_bytes()[..], &MARK].concat()).is_none());
    }
    #[test]
    fn a_path_gets_its_capitals_back() {
        let me = std::env::current_exe().unwrap().to_string_lossy().into_owned();
        assert_eq!(proper(&small(&me)).unwrap().to_lowercase(), me.to_lowercase());
        assert_eq!(proper(r"c:\windows").unwrap(), r"C:\Windows");
        assert!(proper(r"c:\windows\no such thing").is_none() && proper("c:").is_none());
    }
    /// Looks through all disks: with BARDECK_HOME set, or it writes the list of the installed one.
    #[test]
    #[ignore]
    fn what_changes_is_found() {
        assert!(std::env::var_os("BARDECK_HOME").is_some());
        let base = std::env::current_dir().unwrap().join("names test");
        let _ = std::fs::remove_dir_all(&base);
        refresh();
        let all = |q: &str| search(q, 8, || true).unwrap().into_iter().map(|h| h.path).collect::<Vec<_>>();
        let at = |p: &str| base.join(p).to_string_lossy().into_owned();
        assert!(all("zqxnew").is_empty());
        std::fs::create_dir_all(base.join("One/Deep")).unwrap();
        std::fs::write(base.join("One/Deep/Zqxnew Εργασία.txt"), "").unwrap();
        refresh();
        assert_eq!(all("zqxnew εργασια"), [at("One\\Deep\\Zqxnew Εργασία.txt")]);
        // With another name for a folder further up everything in it has another path.
        std::fs::rename(base.join("One"), base.join("Two")).unwrap();
        refresh();
        assert_eq!(all("zqxnew"), [at("Two\\Deep\\Zqxnew Εργασία.txt")]);
        std::fs::rename(base.join("Two/Deep/Zqxnew Εργασία.txt"), base.join("Zqxother.txt")).unwrap();
        refresh();
        assert!(all("zqxnew").is_empty());
        assert_eq!(all("zqxother"), [at("Zqxother.txt")]);
        // And all of that is in the journal still for somebody who starts anew.
        *now() = Now::default();
        refresh();
        assert_eq!(all("zqxother"), [at("Zqxother.txt")]);
        std::fs::remove_dir_all(&base).unwrap();
        assert!(all("zqxother").is_empty(), "gone, although nobody has read the journal yet");
        rest();
        assert!(now().map.is_none());
    }
}
