//! A list of the names of all files, made to be searched where it lies: on the disk.
//!
//! The names are one long run of bytes, folder after folder, each with a mark before it that says what it is. Beside them is a
//! table of the folders: where the names in it begin, the folder it is in, and where its own name is.
use crate::search::fold;
use memchr::memmem::Finder;
use std::cmp::Reverse;
use std::collections::BinaryHeap;

/// What stands before a name. No name on Windows has bytes this low.
pub const FILE: u8 = 1;
pub const FOLDER: u8 = 2;
/// Before a whole path. Only what is in there is looked for.
const PATH: u8 = 0;
/// Before the same name without its accents, where it has any.
const PLAIN: u8 = 3;
/// The folder of a disk is in no other.
const NOWHERE: u32 = u32::MAX;
/// Set in the place of a name whose folder is of little interest.
const DULL: u32 = 1 << 31;

/// Where its names begin, the folder it is in, and where its own name is.
pub type Dir = [u32; 3];

/// A name as it is kept: small letters, but only where Windows sees no difference, so that the file can be opened by it.
pub fn small(name: &str) -> String {
    let one = |c: char| {
        let mut l = c.to_lowercase();
        match (l.next(), l.next()) {
            (Some(l), None) if l.to_uppercase().eq(c.to_uppercase()) => l,
            _ => c,
        }
    };
    name.chars().map(one).collect()
}
/// A name as it is searched: without accents too.
pub fn plain(name: &str) -> String {
    name.chars().filter(|c| !('\u{300}'..='\u{36f}').contains(c)).map(fold).collect()
}

/// Folders nobody looks for anything in, by their whole path in small letters: they are not listed at all.
pub fn skipped(path: &str) -> bool {
    const ROOT: [&str; 6] = ["$recycle.bin", "system volume information", "$windows.~bt", "$windows.~ws", "$winreagent", "config.msi"];
    const ENDS: [&str; 7] = [r"\windows\winsxs", r"\windows\servicing", r"\appdata\local\temp", r"\windows\temp", r"\.git\objects", r"\start menu", r"\windows\softwaredistribution"];
    const CACHE: [&str; 5] = ["cache", "code cache", "cache_data", "gpucache", "cachestorage"];
    let (up, name) = path.rsplit_once('\\').unwrap_or(("", path));
    // The storage of a phone, which has to be asked over the air.
    let phone = name == "crossdevice" && path.starts_with(r"c:\users\") && path.matches('\\').count() == 3;
    phone || up.len() == 2 && ROOT.contains(&name) || ENDS.iter().any(|e| path.ends_with(e)) || CACHE.contains(&name) && up.contains(r"\appdata\")
}
/// The same for something inside of them.
pub fn within_skipped(path: &str) -> bool {
    skipped(path) || path.match_indices('\\').any(|(i, _)| skipped(&path[..i]))
}
/// Is this a folder of a program, and not of a person? What is in there comes last.
pub fn dull(path: &str) -> bool {
    const ANY: [&str; 13] = ["appdata", "node_modules", "bin", "obj", "build", "dist", "target", "vendor", "packages", "packagecache", "artifacts", "site-packages", "__pycache__"];
    // What lies directly in these is what somebody may be looking for: the folder of a program, by its name.
    const ROOT: [&str; 4] = ["windows", "programdata", "program files", "program files (x86)"];
    let mut parts = path.split('\\').skip(1).peekable();
    if parts.next_if(|p| ROOT.contains(p)).is_some() && parts.peek().is_some() {
        return true;
    }
    parts.any(|p| p.starts_with('.') || ANY.contains(&p))
}

/// Puts such a list together, in the order the folders are looked through.
#[derive(Default)]
pub struct Builder {
    /// Names that have not been written yet.
    pub names: Vec<u8>,
    /// How many bytes have been.
    written: usize,
    pub dirs: Vec<Dir>,
}
impl Builder {
    fn at(&self) -> u32 {
        (self.written + self.names.len()) as u32
    }
    /// `None` when the list is as long as it can be.
    pub fn add(&mut self, small: &str, folder: bool) -> Option<u32> {
        let at = self.at();
        if at as usize + small.len() * 2 + 2 >= DULL as usize {
            return None;
        }
        self.names.push(if folder { FOLDER } else { FILE });
        self.names.extend_from_slice(small.as_bytes());
        if !small.is_ascii() {
            let plain = plain(small);
            if plain != small {
                self.names.push(PLAIN);
                self.names.extend_from_slice(plain.as_bytes());
            }
        }
        Some(at)
    }
    /// The names added from now on are in this folder, whose own name was added at `name`.
    pub fn enter(&mut self, parent: u32, name: u32, dull: bool) -> u32 {
        self.dirs.push([self.at(), parent, name | if dull { DULL } else { 0 }]);
        self.dirs.len() as u32 - 1
    }
    /// The folder of a disk, or one that is listed by itself, by its whole path.
    pub fn root(&mut self, path: &str) -> Option<u32> {
        let at = self.add(path, true)?;
        self.names[at as usize - self.written] = PATH;
        Some(self.enter(NOWHERE, at, dull(path)))
    }
    /// Take over a folder that is listed by itself in another list, with all that is in it.
    pub fn copy(&mut self, from: Names, nth: usize) {
        let Some([at, _, name]) = from.dirs.get(nth).copied() else { return };
        let start = name & !DULL;
        let end = from.dirs.get(nth + 1).map_or(from.names.len(), |d| (d[2] & !DULL) as usize);
        let new = self.at();
        self.dirs.push([at - start + new, NOWHERE, name - start + new]);
        self.names.extend_from_slice(&from.names[start as usize..end]);
    }
    pub fn take(&mut self) -> Vec<u8> {
        self.written += self.names.len();
        std::mem::take(&mut self.names)
    }
}

#[derive(Clone, Copy)]
pub struct Names<'a> {
    pub names: &'a [u8],
    pub dirs: &'a [Dir],
}
/// How good a name is, and where it is: its place in the names, and its folder.
pub type Found = (i32, u32, u32);

impl<'a> Names<'a> {
    fn name(&self, at: u32) -> &'a str {
        let rest = self.names.get(at as usize + 1..).unwrap_or_default();
        std::str::from_utf8(&rest[..rest.iter().position(|b| *b <= PLAIN).unwrap_or(rest.len())]).unwrap_or_default()
    }
    /// Its folder, and its name.
    pub fn place(&self, (_, at, dir): Found) -> (String, &'a str) {
        (self.path(dir), self.name(at))
    }
    pub fn path(&self, dir: u32) -> String {
        let (mut parts, mut d) = (vec![], dir);
        // A damaged list must not send anybody round in circles.
        while let Some([_, up, name]) = self.dirs.get(d as usize).filter(|_| parts.len() < 500) {
            parts.push(self.name(name & !DULL));
            d = *up;
        }
        parts.reverse();
        parts.join("\\")
    }
    pub fn folder(&self, (_, at, _): Found) -> bool {
        self.names.get(at as usize) == Some(&FOLDER)
    }
    /// The best `max` names that have every one of the words in them, best first. `whole` is all that was typed. Gives up
    /// as soon as nobody wants the answer any more.
    pub fn find(&self, words: &[String], whole: &str, max: usize, wanted: impl Fn() -> bool) -> Vec<Found> {
        let Some(key) = words.iter().max_by_key(|w| w.len()).filter(|w| !w.is_empty()) else { return vec![] };
        let others: Vec<Finder> = words.iter().filter(|w| !std::ptr::eq(*w, key)).map(|w| Finder::new(w.as_bytes())).collect();
        let finder = Finder::new(key.as_bytes());
        let mut best: BinaryHeap<Reverse<(i32, Reverse<u32>, u32)>> = BinaryHeap::with_capacity(max + 1);
        let (mut from, mut dir, mut n) = (0, 0, 0u32);
        while let Some(i) = finder.find(&self.names[from..]) {
            n += 1;
            if n.is_multiple_of(4096) && !wanted() {
                return vec![];
            }
            let i = from + i;
            // The piece it is in, which may be the one without accents, and the start and end of the name itself.
            let piece = self.names[..i].iter().rposition(|b| *b <= PLAIN).unwrap_or(0);
            let start = if self.names[piece] == PLAIN { self.names[..piece].iter().rposition(|b| *b < PLAIN).unwrap_or(0) } else { piece };
            let end = i + self.names[i..].iter().position(|b| *b <= PLAIN).unwrap_or(self.names.len() - i);
            from = end;
            let text = &self.names[piece + 1..end];
            if self.names[start] == PATH || !others.iter().all(|w| w.find(text).is_some()) {
                continue;
            }
            // Once is enough, with accents or without.
            from += self.names[end..].iter().position(|b| *b < PLAIN).unwrap_or(self.names.len() - end);
            // Both go forward only.
            while self.dirs.get(dir + 1).is_some_and(|d| d[0] as usize <= start) {
                dir += 1;
            }
            let Some(d) = self.dirs.get(dir).filter(|d| d[0] as usize <= start) else { continue };
            let score = fits(text, whole.as_bytes(), key.as_bytes(), i - piece - 1) - if d[2] & DULL != 0 { 50 } else { 0 };
            let new = Reverse((score, Reverse(start as u32), dir as u32));
            if best.len() < max {
                best.push(new);
            } else if best.peek().is_some_and(|worst| new < *worst) {
                best.pop();
                best.push(new);
            }
        }
        best.into_sorted_vec().into_iter().map(|Reverse((s, Reverse(at), d))| (s, at, d)).collect()
    }
}
/// The name itself, its beginning, the beginning of a word in it, or just somewhere.
fn fits(name: &[u8], whole: &[u8], key: &[u8], at: usize) -> i32 {
    let stem = name.iter().rposition(|b| *b == b'.').filter(|i| *i > 0).map_or(name, |i| &name[..i]);
    if name == whole || stem == whole {
        40
    } else if name.starts_with(whole) {
        30
    } else if at == 0 || !name[at - 1].is_ascii_alphanumeric() && name[at - 1] < 0x80 {
        20
    } else if key.len() > 2 {
        10
    } else {
        // Two letters are in nearly everything.
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn list() -> Builder {
        let mut b = Builder::default();
        let c = b.root("c:").unwrap();
        let (users, windows) = (b.add("users", true).unwrap(), b.add("windows", true).unwrap());
        b.add("old report.txt", false);
        let users = b.enter(c, users, dull(r"c:\users"));
        for n in ["Report.docx", "my report.pdf", "airport.png", "Εργασία.docx", "Ünïcode.txt"] {
            b.add(&small(n), false);
        }
        assert_eq!(users, 1);
        let system = b.enter(c, windows, dull(r"c:\windows"));
        let deeper = b.add("system32", true).unwrap();
        b.enter(system, deeper, dull(r"c:\windows\system32"));
        b.add("report.dll", false);
        b
    }
    fn found(q: &str, max: usize) -> Vec<String> {
        let b = list();
        let n = Names { names: &b.names, dirs: &b.dirs };
        let whole = plain(&small(q));
        let words: Vec<String> = whole.split_whitespace().map(str::to_string).collect();
        n.find(&words, &whole, max, || true).into_iter().map(|f| n.place(f)).map(|(d, n)| format!("{d}\\{n}")).collect()
    }
    #[test]
    fn the_best_names_come_first_and_those_of_programs_last() {
        assert_eq!(found("report", 9), [r"c:\users\report.docx", r"c:\old report.txt", r"c:\users\my report.pdf", r"c:\windows\system32\report.dll"]);
        assert_eq!(found("report", 1), [r"c:\users\report.docx"]);
        assert_eq!(found("port", 9)[0], r"c:\old report.txt");
        assert_eq!(found("REPORT my", 9), [r"c:\users\my report.pdf"]);
        assert_eq!(found("users", 9), [r"c:\users"]);
        assert!(found("nothing", 9).is_empty() && found("", 9).is_empty());
    }
    #[test]
    fn accents_make_no_difference_and_the_name_stays_whole() {
        for q in ["εργασια", "Εργασία", "ΕΡΓΑΣΙΑ"] {
            assert_eq!(found(q, 9), [r"c:\users\εργασία.docx"], "{q}");
        }
        // Letters that are in both ways to write it.
        assert_eq!(found("docx", 9).len(), 2);
        assert_eq!(found("code", 9), [r"c:\users\ünïcode.txt"]);
        assert_eq!(found("unicode", 9), [r"c:\users\ünïcode.txt"]);
        // What would be another name for Windows stays as it is.
        assert_eq!(small("ΑΣ İ"), "ασ İ");
    }
    #[test]
    fn nobody_waits_for_an_answer_that_is_not_wanted() {
        let mut b = Builder::default();
        b.root("c:");
        for i in 0..9000 {
            b.add(&format!("file {i}"), false);
        }
        let n = Names { names: &b.names, dirs: &b.dirs };
        assert!(n.find(&["file".into()], "file", 5, || false).is_empty());
        assert_eq!(n.find(&["file".into()], "file", 5, || true).len(), 5);
    }
    #[test]
    fn a_list_in_pieces_is_the_same() {
        let mut b = Builder::default();
        b.root("c:");
        let mut all = b.take();
        b.add("a.txt", false);
        let d = b.add("sub", true).unwrap();
        all.extend(b.take());
        b.enter(0, d, false);
        b.add("deep.txt", false);
        all.extend(b.take());
        let n = Names { names: &all, dirs: &b.dirs };
        let f = n.find(&["deep".into()], "deep", 5, || true);
        assert_eq!(n.place(f[0]), (r"c:\sub".into(), "deep.txt"));
    }
    #[test]
    fn a_folder_by_itself_can_move_to_another_list() {
        let mut b = Builder::default();
        for (path, name) in [(r"c:\users\é", "one.txt"), (r"c:\x\bin", "one more.txt"), (r"c:\last", "one.txt")] {
            b.root(path);
            b.add(name, false);
        }
        let old = Names { names: &b.names, dirs: &b.dirs };
        let mut c = Builder::default();
        c.root(r"d:\first");
        c.add("one.txt", false);
        c.copy(old, 1);
        c.copy(old, 2);
        let n = Names { names: &c.names, dirs: &c.dirs };
        let all: Vec<_> = n.find(&["one".into()], "one", 9, || true).into_iter().map(|f| n.place(f).0).collect();
        assert_eq!(all, [r"d:\first", r"c:\last", r"c:\x\bin"]);
        // The path itself is not a name.
        assert!(n.find(&["last".into()], "last", 9, || true).is_empty());
    }
    #[test]
    fn some_folders_are_left_out_or_come_last() {
        assert!(skipped(r"c:\$recycle.bin") && skipped(r"c:\windows\winsxs") && !skipped(r"c:\windows") && !skipped(r"c:\users\a\cache"));
        assert!(within_skipped(r"c:\users\a\appdata\local\temp\x\y") && !within_skipped(r"c:\users\a\appdata\local"));
        assert!(dull(r"c:\users\a\appdata\local") && dull(r"c:\x\.git") && dull(r"c:\windows\fonts") && !dull(r"c:\program files") && !dull(r"c:\users\a\windows\b") && !dull("c:"));
    }
    #[test]
    fn a_damaged_list_does_no_harm() {
        let n = Names { names: b"\x01a\x02b\xff\xfe", dirs: &[[0, 0, 9999]] };
        for f in n.find(&["a".into()], "a", 5, || true) {
            n.place(f);
        }
        assert!(Names { names: b"", dirs: &[] }.find(&["a".into()], "a", 5, || true).is_empty());
    }
}
