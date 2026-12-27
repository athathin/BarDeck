//! Moving pictures from KLIPY, for the emoji panel. Whoever wants them brings a free key of their own.
use crate::search::encode;
use serde_json::Value;

/// Where the key comes from.
pub const KEYS: &str = "https://partner.klipy.com/";
pub const AT_ONCE: usize = 24;

#[derive(Clone, Debug, PartialEq)]
pub struct Gif {
    pub slug: String,
    pub title: String,
    /// A small one to look at, with its size.
    pub small: String,
    pub w: f32,
    pub h: f32,
    /// The one to send.
    pub full: String,
}
/// What was typed as a key, if it can be one. It becomes part of an address.
pub fn key(s: &str) -> Option<&str> {
    let s = s.trim();
    (s.len() >= 16 && s.len() <= 200 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')).then_some(s)
}
/// Without words: what is popular now.
pub fn address(key: &str, words: &str) -> String {
    let words = words.trim();
    let (what, q) = if words.is_empty() { ("trending", String::new()) } else { ("search", format!("&q={}", encode(words))) };
    format!("https://api.klipy.com/api/v1/{key}/gifs/{what}?page=1&per_page={AT_ONCE}&content_filter=medium&format_filter=gif{q}")
}
/// `None` if that is not an answer.
pub fn read(json: &str) -> Option<Vec<Gif>> {
    let v: Value = serde_json::from_str(json).ok()?;
    let all = v["data"]["data"].as_array()?;
    let gif = |g: &Value| {
        let file = |sizes: &[&str]| {
            sizes.iter().find_map(|s| {
                let f = &g["file"][*s]["gif"];
                let url = f["url"].as_str().filter(|u| u.starts_with("https://"))?;
                Some((url.to_string(), f["width"].as_f64()? as f32, f["height"].as_f64()? as f32))
            })
        };
        let (small, w, h) = file(&["xs", "sm", "md", "hd"])?;
        let full = file(&["md", "sm", "hd", "xs"])?.0;
        let text = |k: &str| g[k].as_str().unwrap_or_default().to_string();
        (w > 0.0 && h > 0.0).then(|| Gif { slug: text("slug"), title: text("title"), small, w, h, full })
    };
    Some(all.iter().filter_map(gif).collect())
}
/// Place them in columns, each where there is most room. Returns `x, y, w, h` in units of a column's width, and the height of all.
pub fn columns(all: &[Gif], n: usize) -> (Vec<[f32; 4]>, f32) {
    let mut ends = vec![0.0f32; n.max(1)];
    let at = all.iter().map(|g| {
        let k = (0..ends.len()).min_by(|a, b| ends[*a].total_cmp(&ends[*b])).unwrap_or(0);
        let h = (g.h / g.w).clamp(0.4, 1.6);
        let y = ends[k];
        ends[k] += h;
        [k as f32, y, 1.0, h]
    });
    let at = at.collect();
    (at, ends.into_iter().fold(0.0, f32::max))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn answers_are_read_and_oddities_left_out() {
        let j = r#"{"result":true,"data":{"data":[
            {"id":1,"slug":"hi-1","title":"Hi","file":{"md":{"gif":{"url":"https://x/m.gif","width":400,"height":200}},"xs":{"gif":{"url":"https://x/s.gif","width":90,"height":45,"size":9}}}},
            {"type":"ad","content":"<a>"},
            {"slug":"bad","file":{"xs":{"gif":{"url":"http://x/s.gif","width":90,"height":45}}}}],"has_next":true}}"#;
        let v = read(j).unwrap();
        assert_eq!(v, [Gif { slug: "hi-1".into(), title: "Hi".into(), small: "https://x/s.gif".into(), w: 90.0, h: 45.0, full: "https://x/m.gif".into() }]);
        assert_eq!(read(r#"{"result":false}"#), None);
        assert_eq!(read("<html>"), None);
    }
    #[test]
    fn keys_and_words_cannot_change_the_address() {
        assert_eq!(key(" abcdefghijklmnop1234 "), Some("abcdefghijklmnop1234"));
        assert!(key("short").is_none() && key("abcdefghijklmnop/../x").is_none());
        assert!(address("k", "a&b c").contains("&q=a%26b"));
        assert!(address("k", " ").contains("/k/gifs/trending?"));
    }
    #[test]
    fn columns_grow_evenly() {
        let g = |h| Gif { slug: String::new(), title: String::new(), small: String::new(), full: String::new(), w: 100.0, h };
        let (at, h) = columns(&[g(100.0), g(50.0), g(50.0), g(100.0)], 2);
        assert_eq!(at.iter().map(|a| a[0]).collect::<Vec<_>>(), [0.0, 1.0, 1.0, 0.0]);
        assert_eq!(h, 2.0);
    }
}
