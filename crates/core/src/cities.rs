//! Places for the clocks of other time zones.
use crate::config::City;
use crate::search::fold;

/// Large places Windows does not name.
const MORE: &[(&str, &str)] = &[
    ("New York", "Eastern Standard Time"),
    ("Toronto", "Eastern Standard Time"),
    ("Miami", "Eastern Standard Time"),
    ("Boston", "Eastern Standard Time"),
    ("Washington", "Eastern Standard Time"),
    ("Chicago", "Central Standard Time"),
    ("Houston", "Central Standard Time"),
    ("Dallas", "Central Standard Time"),
    ("Denver", "Mountain Standard Time"),
    ("Phoenix", "US Mountain Standard Time"),
    ("Los Angeles", "Pacific Standard Time"),
    ("San Francisco", "Pacific Standard Time"),
    ("Seattle", "Pacific Standard Time"),
    ("Las Vegas", "Pacific Standard Time"),
    ("Vancouver", "Pacific Standard Time"),
    ("Honolulu", "Hawaiian Standard Time"),
    ("Nicosia", "GTB Standard Time"),
    ("Thessaloniki", "GTB Standard Time"),
    ("Cologne", "W. Europe Standard Time"),
    ("Munich", "W. Europe Standard Time"),
    ("Frankfurt", "W. Europe Standard Time"),
    ("Zurich", "W. Europe Standard Time"),
    ("Milan", "W. Europe Standard Time"),
    ("Barcelona", "Romance Standard Time"),
    ("Manchester", "GMT Standard Time"),
    ("Dubai", "Arabian Standard Time"),
    ("Shanghai", "China Standard Time"),
    ("Seoul", "Korea Standard Time"),
    ("São Paulo", "E. South America Standard Time"),
    ("Manila", "Singapore Standard Time"),
    ("Mumbai", "India Standard Time"),
    ("Bangalore", "India Standard Time"),
];

/// Those that begin with what was typed, the best first. `zones` are the names of Windows: `Tokyo Standard Time`,
/// `(UTC+09:00) Osaka, Sapporo, Tokyo`.
pub fn find(q: &str, zones: &[(String, String)], most: usize) -> Vec<City> {
    let low = |s: &str| s.chars().flat_map(char::to_lowercase).map(fold).collect::<String>();
    let q = low(q.trim());
    if q.is_empty() {
        return vec![];
    }
    let known = zones.iter().flat_map(|(id, name)| {
        let places = name.split_once(") ").map_or(name.as_str(), |n| n.1);
        places.split(", ").map(move |n| (n.trim(), id.as_str()))
    });
    let mut out: Vec<City> = vec![];
    for begins in [true, false] {
        for (name, zone) in MORE.iter().copied().chain(known.clone()) {
            let n = low(name);
            let fits = if begins { n.starts_with(&q) } else { n.split(|c: char| !c.is_alphanumeric()).any(|w| w.starts_with(&q)) };
            if fits && out.len() < most && zones.iter().any(|z| z.0 == zone) && !out.iter().any(|c| c.name == name) {
                out.push(City { name: name.into(), zone: zone.into() });
            }
        }
    }
    out
}
/// How much later it is there: `+7 h`, `−3:30 h`, `same time`.
pub fn apart(secs: i64) -> String {
    let m = (secs as f64 / 60.0).round() as i64;
    let sign = if m < 0 { "−" } else { "+" };
    match (m.abs() / 60, m.abs() % 60) {
        (0, 0) => "same time".into(),
        (h, 0) => format!("{sign}{h} h"),
        (h, m) => format!("{sign}{h}:{m:02} h"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn places_are_found() {
        let z =
            [("Tokyo Standard Time", "(UTC+09:00) Osaka, Sapporo, Tokyo"), ("Eastern Standard Time", "(UTC-05:00) Eastern Time (US & Canada)"), ("GTB Standard Time", "(UTC+02:00) Athens, Bucharest")];
        let z: Vec<_> = z.iter().map(|z| (z.0.to_string(), z.1.to_string())).collect();
        let names = |q| find(q, &z, 5).into_iter().map(|c| c.name).collect::<Vec<_>>();
        assert_eq!((names("tok"), names("ATH"), names("york")), (vec!["Tokyo".to_string()], vec!["Athens".into()], vec!["New York".into()]));
        assert!(names(" ").is_empty() && names("seoul").is_empty(), "a zone this Windows does not have");
    }
    #[test]
    fn differences_in_words() {
        assert_eq!((apart(7 * 3600), apart(-12600), apart(1)), ("+7 h".into(), "−3:30 h".into(), "same time".into()));
    }
}
