//! New versions: what GitHub says about the newest one, whether it may be installed, and what is remembered from one run to the next.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fmt;

/// Where releases come from.
pub const REPO: &str = "athathin/BarDeck";
/// The file of a release that is the program.
pub const FILE: &str = "BarDeck-win-x64.exe";
/// The developer's signature of it is a file of the same name with this after it.
pub const SIGNATURE: &str = ".sig";
/// Nothing this program has a reason to be bigger than.
pub const LARGEST: u64 = 64 << 20;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub u32, pub u32, pub u32);
impl Version {
    /// `0.2.0`, also with a `v` in front. A beta has more after that and is not for everybody, so it is none.
    pub fn parse(s: &str) -> Option<Version> {
        let mut n = s.trim().trim_start_matches('v').split('.').map(|p| p.parse::<u32>().ok().filter(|_| p.bytes().all(|b| b.is_ascii_digit())));
        let v = Version(n.next()??, n.next()??, n.next()??);
        n.next().is_none().then_some(v)
    }
    /// The one that is running.
    pub fn own() -> Version {
        Version::parse(env!("CARGO_PKG_VERSION")).unwrap_or_default()
    }
}
impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Note {
    Head(String),
    Item(String),
    Text(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: Version,
    pub notes: Vec<Note>,
    /// Where the program can be fetched.
    pub url: String,
    /// 0 when it is not known: only the API tells.
    pub size: u64,
    /// SHA-256 in small hexadecimal letters.
    pub sum: String,
}
impl Release {
    /// What the developer signs: only this file, of this version, of this app.
    pub fn signed(&self) -> String {
        format!("Deck release\n{}\n{}\n{FILE}\n{}\n", crate::APP, self.version, self.sum)
    }
    /// Another version than the one running is wanted, newer or older: a bad release is taken back by publishing an older one.
    /// Not one that did not start here.
    pub fn wanted(&self, own: Version, failed: &str) -> bool {
        self.version != own && self.version.to_string() != failed
    }
}

/// The answer of `/repos/…/releases/latest`. A release that lacks anything needed to check the file is none.
pub fn read(json: &str) -> Option<Release> {
    let v: Value = serde_json::from_str(json).ok()?;
    let text = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    if ["draft", "prerelease"].iter().any(|k| v.get(k).and_then(Value::as_bool).unwrap_or(false)) {
        return None;
    }
    let file = v.get("assets")?.as_array()?.iter().find(|a| text(a, "name") == FILE)?;
    let digest = text(file, "digest").to_lowercase();
    let tag = text(&v, "tag_name");
    let r = Release {
        version: Version::parse(&tag)?,
        notes: notes(&text(&v, "body")),
        url: text(file, "browser_download_url"),
        size: file.get("size")?.as_u64()?,
        sum: digest.strip_prefix("sha256:")?.into(),
    };
    (r.url == address(&tag) && is_sum(&r.sum) && (1..=LARGEST).contains(&r.size)).then_some(r)
}

fn is_sum(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}
/// The address of a file of a release.
fn address(tag: &str) -> String {
    format!("https://github.com/{REPO}/releases/download/{tag}/{FILE}")
}

/// The same without the API, which answers only sixty questions an hour: `to` is where `/releases/latest` leads, `files` the
/// list of files of that release as a page, and `changes` the changelog.
pub fn from_pages(to: &str, files: &str, changes: &str) -> Option<Release> {
    let tag = tag(to)?;
    let version = Version::parse(tag)?;
    // From the link to the file to the next link: its own row.
    let row = files.split("href=\"").find(|r| r.split('"').next().is_some_and(|a| a.ends_with(&format!("/releases/download/{tag}/{FILE}"))))?;
    let sum = row.split("sha256:").nth(1)?.get(..64)?.to_lowercase();
    let own = |l: &&str| l.strip_prefix("## ").and_then(|l| l.split_whitespace().next()) == Some(&version.to_string());
    let part: Vec<&str> = changes.lines().skip_while(|l| !own(l)).skip(1).take_while(|l| !l.starts_with("## ")).collect();
    is_sum(&sum).then(|| Release { version, notes: notes(&part.join("\n")), url: address(tag), size: 0, sum })
}
/// The name of the release an address leads to.
pub fn tag(to: &str) -> Option<&str> {
    to.strip_prefix("https://github.com/")?.strip_prefix(REPO)?.strip_prefix("/releases/tag/").filter(|t| Version::parse(t).is_some())
}

/// The Markdown of a release as plain lines.
fn notes(md: &str) -> Vec<Note> {
    let mut v: Vec<Note> = vec![];
    // Whether the next line still belongs to the last one.
    let mut on = false;
    for l in md.lines().map(str::trim) {
        if l.is_empty() || l.starts_with("<!--") {
            on = false;
        } else if l.starts_with('#') {
            v.push(Note::Head(plain(l.trim_start_matches('#'))));
            on = false;
        } else if let Some(t) = l.strip_prefix("- ").or(l.strip_prefix("* ")) {
            v.push(Note::Item(plain(t)));
            on = true;
        } else if let (true, Some(Note::Item(t) | Note::Text(t))) = (on, v.last_mut()) {
            *t = format!("{t} {}", plain(l));
        } else {
            v.push(Note::Text(plain(l)));
            on = true;
        }
    }
    v.retain(|n| !matches!(n, Note::Head(t) | Note::Item(t) | Note::Text(t) if t.is_empty()));
    v.truncate(60);
    v
}
/// Without the signs that make words bold, and with links reduced to their words.
fn plain(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(a) = rest.find('[') {
        let Some((b, c)) = rest[a..].find("](").and_then(|b| Some((a + b, a + b + rest[a + b..].find(')')?))) else { break };
        out += &rest[..a];
        out += &rest[a + 1..b];
        rest = &rest[c + 1..];
    }
    out += rest;
    out.replace("**", "").replace('`', "").trim().chars().take(400).collect()
}

/// Kept in `update.json`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Memory {
    /// The version that ran last.
    pub ran: String,
    /// One that did not start and was taken back. It is not tried again.
    pub failed: String,
    /// Whether that was said.
    pub told: bool,
}
#[derive(Clone, Debug, PartialEq)]
pub enum News {
    Updated,
    Failed(String),
}
impl Memory {
    /// Called once at every start: is there something to say about the version now running?
    pub fn begin(&mut self, own: Version) -> Option<News> {
        let was = Version::parse(&std::mem::replace(&mut self.ran, own.to_string()));
        if !self.failed.is_empty() && !self.told {
            self.told = true;
            return Some(News::Failed(self.failed.clone()));
        }
        let changed = was.is_some_and(|w| w != own);
        if changed {
            self.failed.clear();
        }
        changed.then_some(News::Updated)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const SUM: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    fn answer(change: impl Fn(&mut Value)) -> Option<Release> {
        let mut v = serde_json::json!({
            "tag_name": "v0.3.0", "draft": false, "prerelease": false,
            "body": "## New\r\n\r\n- **Updates** from the [program](https://x.y/z) itself,\r\n  with `notes`\r\n* Second\r\n\r\nThanks!\r\n",
            "assets": [{
                "name": "BarDeck-win-x64.exe", "size": 3000000, "digest": format!("sha256:{}", SUM.to_uppercase()),
                "browser_download_url": "https://github.com/athathin/BarDeck/releases/download/v0.3.0/BarDeck-win-x64.exe",
            }, { "name": "BarDeck-win-x64.exe.sig", "size": 88 }],
        });
        change(&mut v);
        read(&v.to_string())
    }

    #[test]
    fn versions() {
        let v = |s| Version::parse(s);
        assert_eq!(v("v0.2.10"), Some(Version(0, 2, 10)));
        assert!(v("0.2.10") > v("0.2.9") && v("1.0.0") > v("0.99.99"));
        for bad in ["", "v", "1.2", "1.2.3.4", "0.3.0-beta", "1.+2.3", "1.2.99999999999"] {
            assert_eq!(v(bad), None, "{bad}");
        }
        assert_eq!(Version::own().to_string(), env!("CARGO_PKG_VERSION"));
    }
    #[test]
    fn a_release() {
        let r = answer(|_| {}).unwrap();
        assert_eq!((r.version, r.size, r.sum.as_str()), (Version(0, 3, 0), 3_000_000, SUM));
        assert_eq!(r.notes, [Note::Head("New".into()), Note::Item("Updates from the program itself, with notes".into()), Note::Item("Second".into()), Note::Text("Thanks!".into())]);
    }
    /// Whatever cannot be checked, or comes from somewhere else, is not offered.
    #[test]
    fn not_a_release() {
        let from = |url: &'static str| answer(move |v| v["assets"][0]["browser_download_url"] = url.into());
        assert_eq!(answer(|v| v["prerelease"] = true.into()), None);
        assert_eq!(answer(|v| v["draft"] = true.into()), None);
        assert_eq!(answer(|v| v["assets"][0]["name"] = "BarDeck-arm64.exe".into()), None);
        assert_eq!(answer(|v| v["assets"][0]["digest"] = Value::Null), None);
        assert_eq!(answer(|v| v["assets"][0]["digest"] = "sha256:12".into()), None);
        assert_eq!(answer(|v| v["assets"][0]["size"] = (1u64 << 40).into()), None);
        assert_eq!(from("https://github.com/athathin/BarDeck-more/releases/download/v0.3.0/BarDeck-win-x64.exe"), None);
        assert_eq!(from("http://github.com/athathin/BarDeck/releases/download/v0.3.0/BarDeck-win-x64.exe"), None);
        assert_eq!(read(r#"{"message": "Not Found"}"#), None);
    }
    /// The same words as in DeckKit's `release.ps1`; one letter less and no update is ever installed.
    #[test]
    fn what_is_signed() {
        assert_eq!(answer(|_| {}).unwrap().signed(), format!("Deck release\nBarDeck\n0.3.0\nBarDeck-win-x64.exe\n{SUM}\n"));
    }
    #[test]
    fn up_or_down_but_not_what_failed() {
        let r = answer(|_| {}).unwrap();
        assert!(r.wanted(Version(0, 2, 0), "") && r.wanted(Version(0, 4, 0), "") && r.wanted(Version(0, 2, 0), "0.2.9"));
        assert!(!r.wanted(Version(0, 3, 0), "") && !r.wanted(Version(0, 2, 0), "0.3.0"));
    }
    #[test]
    fn without_the_api() {
        let other = "0".repeat(64);
        let row = |file: &str, sum: &str| format!(r#"<li><a href="/athathin/BarDeck/releases/download/v0.3.0/{file}">x</a><span>sha256:{sum}</span></li>"#);
        let to = "https://github.com/athathin/BarDeck/releases/tag/v0.3.0";
        let files = row("BarDeck-win-x64.exe.sig", &other) + &row("BarDeck-win-x64.exe", SUM);
        let changes = "# Changes\r\n\r\n## 0.3.0 (1 January 2027)\r\n\r\n- One\r\n\r\n## 0.2.0\r\n- Old\r\n";
        let r = from_pages(to, &files, changes).unwrap();
        assert_eq!((r.version, r.size, r.sum.as_str(), r.notes), (Version(0, 3, 0), 0, SUM, vec![Note::Item("One".into())]));
        assert_eq!(r.url, answer(|_| {}).unwrap().url);
        // A sum of another file is not this one's, and a page without one is not enough.
        let without = r#"<a href="/athathin/BarDeck/releases/download/v0.3.0/BarDeck-win-x64.exe">x</a>"#.to_string() + &row("Other.exe", &other);
        assert_eq!(from_pages(to, &without, changes), None);
        // No changelog is no reason to stay behind.
        assert_eq!(from_pages(to, &files, "").map(|r| r.notes), Some(vec![]));
        // Without a release it leads to the list.
        assert_eq!(from_pages("https://github.com/athathin/BarDeck/releases", &files, changes), None);
        assert_eq!(tag("https://github.com/other/BarDeck/releases/tag/v0.3.0"), None);
        assert_eq!(tag("https://github.com/athathin/BarDeck/releases/tag/v0.3.0/../x"), None);
    }
    #[test]
    fn after_an_update() {
        let mut m = Memory::default();
        // The very first start is no update.
        assert_eq!(m.begin(Version(0, 2, 0)), None);
        assert_eq!(m.begin(Version(0, 3, 0)), Some(News::Updated));
        assert_eq!(m.begin(Version(0, 3, 0)), None);
        // One that was taken back is said once, and remembered so that it is not tried again and again.
        (m.failed, m.told) = ("0.3.1".into(), false);
        assert_eq!(m.begin(Version(0, 3, 0)), Some(News::Failed("0.3.1".into())));
        assert_eq!((m.begin(Version(0, 3, 0)), m.failed.as_str()), (None, "0.3.1"));
        // The next one works.
        assert_eq!((m.begin(Version(0, 3, 2)), m.failed.as_str()), (Some(News::Updated), ""));
    }
}
