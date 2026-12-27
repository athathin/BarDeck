//! Emoji, signs that are on no key, and faces made of letters: what there is, and finding one by its name.
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

pub struct Emoji {
    pub text: &'static str,
    pub name: &'static str,
    /// More words to find it by.
    more: &'static str,
    /// The same with a light skin tone, or nothing.
    toned: &'static str,
    /// Its place in `GROUPS`.
    group: usize,
}
/// What they are called, and one of them to stand for all.
pub const GROUPS: [(&str, &str); 11] = [
    ("Recent", "🕘"),
    ("Smileys", "😀"),
    ("People", "👋"),
    ("Nature", "🐻"),
    ("Food", "🍔"),
    ("Travel", "🚗"),
    ("Activities", "⚽"),
    ("Objects", "💡"),
    ("Symbols", "❤️"),
    ("Signs", "€"),
    ("Faces", ":-)"),
];
pub const RECENT: usize = 0;
pub const SIGNS: usize = 9;
pub const FACES: usize = 10;
/// Of this many the last ones used are remembered.
const KEPT: usize = 40;
/// Nobody looks through more than that.
const MOST: usize = 200;

const SIGN: &str = "€ euro|£ pound|$ dollar|¥ yen|₿ bitcoin|¢ cent|© copyright|® registered|™ trademark|° degree|§ section|¶ paragraph|† dagger|• bullet|… ellipsis dots|– en dash|— em dash|« quote left|» quote right|“ quote left|” quote right|„ quote low|‘ quote single left|’ quote single right apostrophe|← arrow left|→ arrow right|↑ arrow up|↓ arrow down|↔ arrow left right|⇒ arrow double right implies|⇔ arrow double equivalent|✓ check mark|✗ cross mark|★ star|☆ star empty|■ square|□ square empty|● circle|○ circle empty|▲ triangle up|▼ triangle down|± plus minus|× times multiply|÷ divide|≈ almost equal|≠ not equal|≤ less or equal|≥ greater or equal|∞ infinity|√ root|∑ sum|∏ product|∫ integral|∂ partial|∆ delta difference|π pi|µ micro|Ω ohm omega|‰ per mille|½ half|⅓ third|¼ quarter|¾ three quarters|¹ superscript one|² superscript two squared|³ superscript three cubed|№ number|¿ question inverted|¡ exclamation inverted";
const FACE: &str = "¯\\_(ツ)_/¯\tshrug|(╯°□°)╯︵ ┻━┻\ttable flip|┬─┬ノ( º _ ºノ)\ttable back|( ͡° ͜ʖ ͡°)\tlenny|ಠ_ಠ\tdisapproval|(•_•)\tplain|(⌐■_■)\tcool sunglasses|(¬‿¬)\tsmirk|(ʘ‿ʘ)\tstare|(^_^)\thappy|(^o^)/\thooray|(>_<)\tpain|(T_T)\tcrying|(ಥ﹏ಥ)\tsobbing|(-_-)\tannoyed|(-_-) zzz\tsleeping|(o_O)\tconfused|(*_*)\tamazed|(♥‿♥)\tin love|(づ｡◕‿‿◕｡)づ\thug|(っ˘з(˘⌣˘ )\tkiss|ʕ•ᴥ•ʔ\tbear|(=^･^=)\tcat|ᕕ( ᐛ )ᕗ\trunning|ᕙ(⇀‸↼‶)ᕗ\tstrong|\\(^-^)/\tcheer|m(_ _)m\tsorry bow|(ง'̀-'́)ง\tfight|:-)\tsmile|:-(\tsad|;-)\twink";

static ALL: LazyLock<Vec<Emoji>> = LazyLock::new(|| {
    let mut group = RECENT;
    let mut all: Vec<Emoji> = include_str!("../data/emoji.txt")
        .lines()
        .filter_map(|l| {
            let mut parts = l.split('\t');
            let (text, name) = (parts.next()?, parts.next());
            let Some(name) = name else {
                // The flags that are left go with the symbols.
                group = (group + 1).min(SIGNS - 1);
                return None;
            };
            Some(Emoji { text, name, more: parts.next().unwrap_or(""), toned: parts.next().unwrap_or(""), group })
        })
        .collect();
    let own = |list: &'static str, between: char, group| list.split('|').filter_map(move |l| l.split_once(between)).map(move |(text, name)| Emoji { text, name, more: "", toned: "", group });
    all.extend(own(SIGN, ' ', SIGNS));
    all.extend(own(FACE, '\t', FACES));
    all
});

pub fn get(i: usize) -> Option<&'static Emoji> {
    ALL.get(i)
}
impl Emoji {
    /// Not a sign or a face: Windows has a picture for it.
    pub fn picture(&self) -> bool {
        self.group < SIGNS
    }
    /// `tone`: 0 for none, then from light to dark.
    pub fn with_tone(&self, tone: u8) -> String {
        match tone {
            1..=5 if !self.toned.is_empty() => {
                let to = char::from_u32(0x1f3fa + tone as u32).unwrap_or('\u{1f3fb}');
                self.toned.replace('\u{1f3fb}', to.encode_utf8(&mut [0; 4]))
            }
            _ => self.text.into(),
        }
    }
    /// How well it fits, lowest first. Every word has to begin one of its own.
    fn fits(&self, words: &[&str]) -> Option<u8> {
        let begins = |all: &str, w: &str| all.split([' ', '-', ':', ',']).any(|x| x.to_lowercase().starts_with(w));
        let named = words.iter().all(|w| begins(self.name, w));
        if named {
            return Some(u8::from(!words.first().is_some_and(|w| self.name.to_lowercase().starts_with(w))));
        }
        let exact = |w: &&str| self.more.split(' ').any(|x| x == *w);
        words.iter().all(|w| begins(self.name, w) || begins(self.more, w)).then(|| if words.iter().all(exact) { 2 } else { 3 })
    }
}

/// What was used, and how.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Used {
    recent: Vec<String>,
    pub tone: u8,
}
impl Used {
    pub fn add(&mut self, e: &Emoji) {
        self.recent.retain(|r| r != e.text);
        self.recent.insert(0, e.text.into());
        self.recent.truncate(KEPT);
    }
    pub fn is_new(&self) -> bool {
        self.recent.is_empty()
    }
}
/// Those to show, as places for `get`. Something typed looks everywhere, but faces are too wide to stand among the others.
pub fn find(query: &str, group: usize, used: &Used) -> Vec<usize> {
    let query = query.to_lowercase();
    let words: Vec<&str> = query.split_whitespace().collect();
    let all = ALL.iter().enumerate();
    if words.is_empty() {
        return match group {
            RECENT => used.recent.iter().filter_map(|r| ALL.iter().position(|e| e.text == r)).collect(),
            _ => all.filter(|e| e.1.group == group).map(|e| e.0).collect(),
        };
    }
    let mut hits: Vec<(u8, usize)> = all.filter(|e| (e.1.group == FACES) == (group == FACES)).filter_map(|(i, e)| Some((e.fits(&words)?, i))).collect();
    hits.sort();
    hits.into_iter().map(|h| h.1).take(MOST).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn names(q: &str, group: usize) -> Vec<&'static str> {
        find(q, group, &Used::default()).into_iter().map(|i| ALL[i].name).collect()
    }
    #[test]
    fn every_group_has_some_and_all_are_different() {
        for (g, group) in GROUPS.iter().enumerate().skip(1) {
            assert!(find("", g, &Used::default()).len() > 20, "{}", group.0);
        }
        assert!(find("", RECENT, &Used::default()).is_empty());
        let mut all: Vec<_> = ALL.iter().map(|e| e.text).collect();
        all.sort();
        all.dedup();
        assert_eq!(all.len(), ALL.len());
        assert!(names("", 8).contains(&"keycap: #") && names("", 8).contains(&"rainbow flag"));
        assert!(names("", 1).contains(&"grinning face") && names("", 7).contains(&"light bulb"));
    }
    #[test]
    fn found_by_name_and_by_other_words() {
        assert_eq!(names("pizza", 1)[0], "pizza");
        assert_eq!(names("Red Hea", 0)[0], "red heart");
        assert!(names("lol", 1).contains(&"face with tears of joy"));
        assert!(names("arrow ri", 1).contains(&"arrow right"), "signs too");
        assert_eq!(names("shr", FACES), ["shrug"]);
        assert!(names("table fl", 1).is_empty());
        assert!(names("zzzzq", 1).is_empty());
    }
    #[test]
    fn tones_only_where_there_is_skin() {
        let one = |q: &str| &ALL[find(q, 1, &Used::default())[0]];
        assert_eq!(one("waving hand").with_tone(0), "👋");
        assert_eq!(one("waving hand").with_tone(5), "👋🏿");
        assert_eq!(one("pizza").with_tone(5), "🍕");
    }
    #[test]
    fn the_last_one_comes_first() {
        let mut u = Used::default();
        let some = find("", 4, &u);
        some.iter().take(50).for_each(|i| u.add(&ALL[*i]));
        u.add(&ALL[some[20]]);
        let shown = find("", RECENT, &u);
        assert_eq!((shown.len(), shown[0], shown[1]), (KEPT, some[20], some[49]));
    }
}
