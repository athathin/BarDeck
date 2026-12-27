//! What a streaming site says about a film or an episode. Browsers tell Windows only the name of the site.
use serde_json::Value;

/// Does the name a browser gave to what is playing say no more than this?
pub fn is_netflix(title: &str) -> bool {
    title == "Netflix" || title.ends_with(" - Netflix")
}
/// The number of the film or episode in the address of the player, with or without what browsers leave out.
pub fn number(address: &str) -> Option<u64> {
    let a = address.strip_prefix("https://").unwrap_or(address);
    let a = a.strip_prefix("www.").unwrap_or(a).strip_prefix("netflix.com/")?;
    // There may be a language in between.
    let a = a.strip_prefix("watch/").or_else(|| a.split_once("/watch/").filter(|x| x.0.len() <= 5).map(|x| x.1))?;
    a.split(['?', '/', '#']).next()?.parse().ok()
}
/// The page everybody can see. For an episode it is the one of its series.
pub fn page(number: u64) -> String {
    format!("https://www.netflix.com/title/{number}")
}

#[derive(Clone, Debug, PartialEq)]
pub struct Show {
    pub title: String,
    /// Empty for a film, and when the page does not mention it.
    pub episode: String,
    /// The address of its picture.
    pub image: String,
    /// The page tells no more than the first ten of each season. For the others this says which one it is.
    pub later: Option<Later>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Later {
    pub season: u32,
    pub number: u32,
    /// The names the page has of that season.
    known: Vec<(u32, String)>,
}
/// What the page says.
pub fn read(html: &str, number: u64) -> Option<Show> {
    let v: Value = serde_json::from_str(between(html, "application/ld+json\">", "</script>")?).ok()?;
    let text = |k: &str| v[k].as_str().unwrap_or_default().to_string();
    let title = text("name");
    if title.is_empty() {
        return None;
    }
    let later = if html.contains(&format!("{EPISODE}{number},")) { None } else { later(html, number) };
    let episode = match &later {
        Some(l) => format!("Season {}, episode {}", l.season, l.number),
        None => episodes(html).find(|e| e.id == number).map(|e| e.name).unwrap_or_default(),
    };
    Some(Show { title, episode, image: text("image"), later })
}

const EPISODE: &str = "\"__typename\":\"Episode\",\"videoId\":";
struct Episode {
    id: u64,
    number: u32,
    seconds: u64,
    name: String,
}
fn episodes(html: &str) -> impl Iterator<Item = Episode> + '_ {
    html.split(EPISODE).skip(1).filter_map(|e| {
        let name = after(e, "\"title\":\"").and_then(quoted).unwrap_or_default();
        Some(Episode { id: digits(e)?, number: after(e, "\"number\":").and_then(digits).unwrap_or(0) as u32, seconds: after(e, "\"runtimeSec\":").and_then(digits).unwrap_or(0), name })
    })
}
/// The episodes of a season are numbered one after the other, here as on the page.
fn later(html: &str, number: u64) -> Option<Later> {
    html.split("\"__typename\":\"Season\",\"episodes\":").skip(1).find_map(|s| {
        let list: Vec<Episode> = episodes(s).collect();
        let (first, last) = (list.first()?, list.last()?);
        let about = &s[s.rfind("\"hasNextPage\":true")?..];
        let all = after(about, "\"totalDisplayRuntimeInSec\":").and_then(digits)?;
        let by = number.checked_sub(last.id).filter(|n| (1..100).contains(n))?;
        // As many as fit in the time that the season has left, and one for those that are shorter.
        let shown: u64 = list.iter().map(|e| e.seconds).sum();
        let rest = all.checked_sub(shown)? * list.len() as u64 / shown.max(1);
        let in_a_row = list.iter().zip(0..).all(|(e, i)| (e.id, e.number) == (first.id + i, first.number + i as u32));
        let season = after(about, "\"title\":\"").and_then(quoted)?;
        let season = digits(season.trim_start_matches(|c: char| !c.is_ascii_digit()))? as u32;
        let number = last.number + by as u32;
        (in_a_row && by <= rest + 1).then(|| Later { season, number, known: list.into_iter().map(|e| (e.number, e.name)).collect() })
    })
}

/// Where a list of all episodes is, open to everybody.
pub fn list(title: &str) -> String {
    format!("https://api.tvmaze.com/singlesearch/shows?q={}&embed=episodes", crate::search::encode(title))
}
/// The name in that list, if it counts the season as Netflix does and is about the same series.
pub fn name(list: &str, l: &Later) -> Option<String> {
    let v: Value = serde_json::from_str(list).ok()?;
    let all = v["_embedded"]["episodes"].as_array()?;
    let of = |n: u32| all.iter().find(|e| e["season"] == l.season && e["number"] == n)?["name"].as_str().filter(|s| !s.is_empty());
    let plain = |s: &str| s.split(" (").next().unwrap_or(s).chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    let same = l.known.iter().filter(|(n, name)| of(*n).is_some_and(|o| plain(o) == plain(name))).count();
    if same * 2 <= l.known.len() {
        return None;
    }
    of(l.number).map(Into::into)
}

fn after<'a>(s: &'a str, what: &str) -> Option<&'a str> {
    s.split_once(what).map(|x| x.1)
}
fn digits(s: &str) -> Option<u64> {
    s[..s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len())].parse().ok()
}
/// A text up to its closing quote.
fn quoted(s: &str) -> Option<String> {
    let mut end = 0;
    while !s[end..].starts_with('"') {
        end += if s[end..].starts_with('\\') { 2 } else { s[end..].chars().next()?.len_utf8() };
        s.get(end..)?;
    }
    // Written for a script, which knows one more way to put a letter.
    serde_json::from_str(&format!("\"{}\"", s[..end].replace("\\x", "\\u00"))).ok()
}
fn between<'a>(s: &'a str, from: &str, to: &str) -> Option<&'a str> {
    s.split_once(from)?.1.split_once(to).map(|x| x.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn knows_what_is_watched_from_the_address() {
        for a in ["netflix.com/watch/80077368", "https://www.netflix.com/watch/80077368?trackId=1", "www.netflix.com/gr-en/watch/80077368#x"] {
            assert_eq!(number(a), Some(80077368), "{a}");
        }
        for a in ["", "netflix.com/browse", "netflix.com/watch/", "example.com/netflix.com/watch/1", "netflix.com.example.com/watch/1", "netflix.com/search?q=/watch/1"] {
            assert_eq!(number(a), None, "{a}");
        }
    }
    #[test]
    fn only_the_bare_name_is_replaced() {
        assert!(is_netflix("Netflix") && is_netflix("Home - Netflix"));
        assert!(!is_netflix("Why Netflix is great") && !is_netflix(""));
    }
    const PAGE: &str = r#"<script type="application/ld+json">{"@type":"TVSeries","name":"Some Series","image":"https://x.net/a.jpg"}</script>
        {"node":{"__typename":"Episode","videoId":11,"number":1,"title":"One\x3A It\x27s \"here\"","still":{}}},{"node":{"__typename":"Episode","videoId":12,"number":2}},{"node":{"__typename":"Episode","videoId":13,"title":"Three"}}"#;
    #[test]
    fn reads_the_page() {
        let show = |n| read(PAGE, n).unwrap();
        assert_eq!(show(11), Show { title: "Some Series".into(), episode: "One: It's \"here\"".into(), image: "https://x.net/a.jpg".into(), later: None });
        assert_eq!((show(12).episode, show(13).episode, show(99).episode), (String::new(), "Three".into(), String::new()));
        for bad in ["", "application/ld+json\">", "application/ld+json\">{}</script>", "application/ld+json\">[</script>"] {
            assert_eq!(read(bad, 1), None);
        }
        // Cut off in the middle.
        for n in 0..PAGE.len() {
            read(PAGE.get(..n).unwrap_or_default(), 11);
        }
    }
    /// A season of `all` episodes, of which the page shows the first ten.
    fn season(n: u32, first: u64, all: u64) -> String {
        let one = |i| format!(r#"{{"node":{{"__typename":"Episode","videoId":{},"number":{},"runtimeSec":2500,"title":"Name\x20{}"}}}}"#, first + i, i + 1, i + 1);
        let list: Vec<_> = (0..all.min(10)).map(one).collect();
        format!(
            r#"{{"__typename":"Season","episodes":{{"edges":[{}],"pageInfo":{{"hasNextPage":{}}}}},"title":"Season\x20{n}","totalDisplayRuntimeInSec":{},"videoId":7}}"#,
            list.join(","),
            all > 10,
            all * 2500
        )
    }
    #[test]
    fn the_page_stops_after_ten() {
        let html = format!(r#"<script type="application/ld+json">{{"name":"Some Series"}}</script>{}{}{}"#, season(1, 100, 8), season(2, 200, 22), season(3, 300, 12));
        let show = |n| read(&html, n).unwrap();
        assert_eq!((show(107).episode, show(200).episode, show(309).episode), ("Name 8".into(), "Name 1".into(), "Name 10".into()));
        assert_eq!((show(210).episode, show(221).episode, show(311).episode), ("Season 2, episode 11".into(), "Season 2, episode 22".into(), "Season 3, episode 12".into()));
        // Not of any season: nothing is made up.
        for n in [99, 108, 150, 199, 230, 299, 320, 9000] {
            assert_eq!((show(n).episode, show(n).later), (String::new(), None), "{n}");
        }
        let l = show(210).later.unwrap();
        let entry = |n: u32, name: &str| format!(r#"{{"season":2,"number":{n},"name":"{name} {n}"}}"#);
        let list = |name: &str| format!(r#"{{"_embedded":{{"episodes":[{}]}}}}"#, (1..=22).map(|n| entry(n, name)).collect::<Vec<_>>().join(","));
        assert_eq!(name(&list("name"), &l), Some("name 11".into()));
        assert_eq!(name(&list("Another"), &l), None, "another series, or counted in another way");
        assert_eq!((name("", &l), name("{}", &l)), (None, None));
        for n in 0..html.len() {
            read(html.get(..n).unwrap_or_default(), 210);
        }
    }
}
