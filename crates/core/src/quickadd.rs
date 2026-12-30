//! "Dentist tomorrow 3pm" / "Dentysta jutro 15:30" → a title, a day and maybe a time.
use crate::date::Date;

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub title: String,
    pub day: Date,
    /// Minutes after midnight. `None` means a thing to do, not an appointment.
    pub minutes: Option<i64>,
}

const DAYS: [&[&str]; 7] = [
    &["monday", "mon", "poniedziałek", "poniedzialek", "pon"],
    &["tuesday", "tue", "wtorek", "wt"],
    &["wednesday", "wed", "środa", "środę", "sroda", "srode", "śr"],
    &["thursday", "thu", "czwartek", "czw"],
    &["friday", "fri", "piątek", "piatek", "pt"],
    &["saturday", "sat", "sobota", "sobotę", "sobote", "sob"],
    &["sunday", "sun", "niedziela", "niedzielę", "niedziele", "nd"],
];

/// Short forms that are also ordinary words ("sun", "sat", "wed", "pt"). They count only where a day is meant, see `means_day`.
const SHORT: &[&str] = &["mon", "pon", "tue", "wt", "wed", "śr", "thu", "czw", "fri", "pt", "sat", "sob", "sun", "nd"];

/// A short form at `at` is a day after a joiner ("on sat", "w pt"), or when it is not the first word and nothing but a time
/// follows it ("Dentist sat 3pm"). Never right after "the".
fn means_day(toks: &[&str], at: usize) -> bool {
    let low = |t: &str| t.trim_matches([',', ';']).to_lowercase();
    let Some(before) = at.checked_sub(1).map(|b| low(toks[b])) else { return false };
    if joiner(&before) {
        return true;
    }
    if before == "the" {
        return false;
    }
    // "Dentist wed at 3pm": the word belongs to the time.
    let rest = match &toks[at + 1..] {
        [w, rest @ ..] if !rest.is_empty() && ["at", "@", "o"].contains(&low(w).as_str()) => rest,
        rest => rest,
    };
    match rest {
        [] => true,
        [t] => time(&low(t)).is_some(),
        [n, ap] => {
            let ap = low(ap);
            (ap == "am" || ap == "pm") && time(&format!("{}{ap}", low(n))).is_some()
        }
        _ => false,
    }
}

fn time(tok: &str) -> Option<i64> {
    let t = tok.to_lowercase();
    let (body, pm) = if let Some(b) = t.strip_suffix("pm") {
        (b.to_string(), Some(true))
    } else if let Some(b) = t.strip_suffix("am") {
        (b.to_string(), Some(false))
    } else {
        (t, None)
    };
    let (h, m) = match body.split_once([':', '.']) {
        Some((h, m)) if m.len() == 2 => (h.parse::<i64>().ok()?, m.parse::<i64>().ok()?),
        Some(_) => return None,
        None if pm.is_some() => (body.parse().ok()?, 0),
        None => return None,
    };
    let h = match pm {
        Some(p) if (1..=12).contains(&h) => h % 12 + if p { 12 } else { 0 },
        Some(_) => return None,
        None => h,
    };
    ((0..24).contains(&h) && (0..60).contains(&m)).then_some(h * 60 + m)
}

const MONTHS: [&str; 12] = ["january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december"];

/// "5 January", "5th Jan", "January 5, 2028" at the start of these words, and how many of them that takes. Without a year it is
/// the next such day.
fn date(toks: &[&str], today: Date) -> Option<(Date, usize)> {
    let low = |i: usize| toks.get(i).map(|t| t.trim_matches([',', ';', '.']).to_lowercase());
    let month = |w: &str| MONTHS.iter().position(|m| *m == w || w.len() >= 3 && w == &m[..3] || w == "sept" && *m == "september").map(|m| m as i64 + 1);
    let number = |w: &str| {
        let digits = ["st", "nd", "rd", "th"].iter().find_map(|e| w.strip_suffix(e)).unwrap_or(w);
        digits.parse::<i64>().ok().filter(|d| (1..=31).contains(d))
    };
    let (a, b) = (low(0)?, low(1)?);
    let (d, m) = number(&a).zip(month(&b)).or_else(|| number(&b).zip(month(&a)))?;
    let year = low(2).and_then(|y| y.parse::<i64>().ok()).filter(|y| (2000..2100).contains(y));
    let on = |y: i64| Some(Date::new(y as _, m as _, 1)).filter(|f| d <= f.month_len() as i64).map(|f| f.add(d - 1));
    let day = match year {
        Some(y) => on(y)?,
        // The 29th of February may be some years away.
        None => (0..8).filter_map(|n| on(today.y as i64 + n)).find(|x| x.days() >= today.days())?,
    };
    Some((day, 2 + year.is_some() as usize))
}

pub fn parse(text: &str, today: Date) -> Option<Entry> {
    let mut day = today;
    // "Tonight at 8:30" is not in the morning.
    let (mut evening, mut said) = (false, false);
    let mut minutes = None;
    let mut words: Vec<&str> = Vec::new();
    // "12.50" may be a price. It is a time next to a day or after "at", so until then it stays a word: its place, and the time.
    let mut maybe: Option<(usize, i64)> = None;
    let mut after_day = false;
    let toks: Vec<&str> = text.split_whitespace().collect();
    let mut i = 0;
    while i < toks.len() {
        let raw = toks[i];
        let low = raw.trim_matches([',', ';']).to_lowercase();
        i += 1;
        let beside_day = std::mem::take(&mut after_day);
        if day == today {
            if let Some((d, n)) = date(&toks[i - 1..], today) {
                (day, after_day) = (d, true);
                i += n - 1;
                drop_joiner(&mut words);
                continue;
            }
            let this = low == "this" && toks.get(i).is_some_and(|t| t.trim_matches([',', ';']).eq_ignore_ascii_case("evening"));
            if this || low == "tonight" {
                (evening, after_day) = (true, true);
                i += this as usize;
                continue;
            }
        }
        if minutes.is_none() {
            // "3 pm"
            if let Some(next) = toks.get(i).map(|t| t.to_lowercase()).filter(|t| t == "pm" || t == "am") {
                if let Some(m) = time(&format!("{low}{next}")) {
                    (minutes, said) = (Some(m), true);
                    i += 1;
                    drop_joiner(&mut words);
                    continue;
                }
            }
            if let Some(m) = time(&low) {
                if low.contains('.') && !low.ends_with('m') && !beside_day && !words.last().is_some_and(|w| ["at", "o", "@"].contains(&w.to_lowercase().as_str())) {
                    maybe = Some((words.len(), m));
                    words.push(raw);
                    continue;
                }
                (minutes, said) = (Some(m), low.ends_with('m'));
                drop_joiner(&mut words);
                continue;
            }
        }
        if day == today {
            let hit = match low.as_str() {
                "today" | "dzisiaj" | "dziś" | "dzis" => Some(today),
                "tomorrow" | "jutro" => Some(today.add(1)),
                "pojutrze" => Some(today.add(2)),
                _ => DAYS.iter().position(|n| n.contains(&low.as_str())).filter(|_| !SHORT.contains(&low.as_str()) || means_day(&toks, i - 1)).map(|wd| {
                    let ahead = (wd as i64 - today.weekday() as i64).rem_euclid(7);
                    today.add(if ahead == 0 { 7 } else { ahead })
                }),
            };
            if let Some(d) = hit {
                day = d;
                after_day = true;
                if let Some((_, m)) = maybe.filter(|m| minutes.is_none() && m.0 + 1 == words.len()) {
                    minutes = Some(m);
                    words.pop();
                }
                drop_joiner(&mut words);
                continue;
            }
        }
        words.push(raw);
    }
    if evening && !said {
        minutes = minutes.map(|m| if (5 * 60..12 * 60).contains(&m) { m + 12 * 60 } else { m });
    }
    let title = words.join(" ").trim_matches([',', ' ']).to_string();
    (!title.is_empty()).then_some(Entry { title, day, minutes })
}

/// The same for the one field that takes everything, where "remind me 18:00 call mum" and "remind me in 20 minutes to
/// stretch" work too. `now`: local seconds. A reminder for a time that has passed today is meant for tomorrow.
pub fn wish(text: &str, now: i64) -> Option<Entry> {
    let today = Date::of(now);
    let words: Vec<&str> = text.split_whitespace().collect();
    let is = |i: usize, all: &[&str]| words.get(i).is_some_and(|w| all.contains(&w.to_lowercase().as_str()));
    if !(is(0, &["remind"]) && is(1, &["me"])) {
        return parse(text, today);
    }
    let bare = |w: &[&str]| {
        let skip = w.first().is_some_and(|f| ["to", "about", "of", "that"].contains(&f.to_lowercase().as_str())) as usize;
        w[skip..].join(" ")
    };
    // "in 20 minutes", "in 2h": before what it is about or after it.
    for at in 2..words.len() {
        for n in [2, 1] {
            let Some(length) = words.get(at + 1..at + 1 + n).filter(|_| is(at, &["in"])) else { continue };
            let length = length.join(" ");
            let Some(secs) = duration(&length).filter(|_| length.contains(char::is_alphabetic)) else { continue };
            let title = if at == 2 { bare(&words[at + 1 + n..]) } else { bare(&[&words[2..at], &words[at + 1 + n..]].concat()) };
            // The minute that begins then or right after.
            let due = (now + secs + 59).div_euclid(60) * 60;
            return (!title.is_empty()).then(|| Entry { title: crate::words::capital(&title), day: Date::of(due), minutes: Some(crate::date::minutes(due)) });
        }
    }
    let mut e = parse(&bare(&words[2..]), today)?;
    e.title = crate::words::capital(&bare(&e.title.split_whitespace().collect::<Vec<_>>()));
    if e.day == today && e.minutes.is_some_and(|m| today.at(m) <= now) {
        e.day = today.add(1);
    }
    (!e.title.is_empty()).then_some(e)
}

fn joiner(w: &str) -> bool {
    ["at", "on", "o", "w", "we", "na", "@"].contains(&w.to_lowercase().as_str())
}

fn drop_joiner(words: &mut Vec<&str>) {
    if words.last().is_some_and(|w| joiner(w)) {
        words.pop();
    }
}

/// `25`, `10m`, `1h 30m`, `1h 30`, `90s`, `1:30`, `1:30:00` → seconds.
pub fn duration(text: &str) -> Option<i64> {
    let t = text.trim().to_lowercase();
    if let Ok(m) = t.parse::<i64>() {
        return (1..=1440).contains(&m).then(|| m * 60);
    }
    if let [h, m, s] = t.split(':').map(|x| x.trim().parse::<i64>().ok()).collect::<Vec<_>>()[..] {
        let v = h?.checked_mul(3600)?.checked_add(m.filter(|m| (0..60).contains(m))? * 60 + s.filter(|s| (0..60).contains(s))?)?;
        return (v > 0 && v <= DAY_MAX).then_some(v);
    }
    if let Some((m, s)) = t.split_once(':') {
        let v = m.trim().parse::<i64>().ok()?.checked_mul(60)?.checked_add(s.trim().parse().ok()?)?;
        return (v > 0 && v <= DAY_MAX).then_some(v);
    }
    let (mut total, mut num) = (0i64, String::new());
    let mut unit = String::new();
    let mut before_it = 0;
    let mut flush = |num: &mut String, unit: &mut String| -> Option<()> {
        if num.is_empty() && unit.is_empty() {
            return Some(());
        }
        let k = match unit.as_str() {
            // "1h 30": the unit after the last one goes without saying.
            "" if before_it == 3600 => 60,
            "" if before_it == 60 => 1,
            "h" | "hr" | "hour" | "hours" | "godz" | "g" => 3600,
            "m" | "min" | "mins" | "minutes" | "minut" => 60,
            "s" | "sec" | "secs" | "sek" => 1,
            _ => return None,
        };
        before_it = k;
        let secs = (num.replace(',', ".").parse::<f64>().ok()? * k as f64).round();
        if !(0.0..=DAY_MAX as f64).contains(&secs) {
            return None;
        }
        total = total.checked_add(secs as i64)?;
        num.clear();
        unit.clear();
        Some(())
    };
    let mut last = ' ';
    for c in t.chars() {
        let before = std::mem::replace(&mut last, c);
        if c.is_ascii_digit() {
            if !unit.is_empty() {
                flush(&mut num, &mut unit)?;
            } else if !num.is_empty() && before.is_whitespace() {
                return None;
            }
            num.push(c);
        } else if c == '.' && num.is_empty() && unit.is_empty() {
            // ".5h"
            num.push_str("0.");
        } else if matches!(c, '.' | ',') && !num.is_empty() && unit.is_empty() {
            // "1.5h", or "2,5 min" the way it is written in Polish.
            num.push(c);
        } else if c.is_alphabetic() {
            unit.push(c);
        } else if !c.is_whitespace() && !num.is_empty() && unit.is_empty() {
            // "5-10 min" is not 510 of them.
            return None;
        }
    }
    flush(&mut num, &mut unit)?;
    (total > 0 && total <= DAY_MAX).then_some(total)
}
const DAY_MAX: i64 = 86_400;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn understands() {
        let t = Date::new(2026, 12, 24); // Thursday
        let p = |s: &str| parse(s, t).map(|e| (e.title, e.day, e.minutes));
        assert_eq!(p("Dentist 3pm"), Some(("Dentist".into(), t, Some(900))));
        assert_eq!(p("Dentist at 3 pm tomorrow"), Some(("Dentist".into(), t.add(1), Some(900))));
        assert_eq!(p("Dentysta jutro o 15:30"), Some(("Dentysta".into(), t.add(1), Some(930))));
        assert_eq!(p("Call Sam on Friday"), Some(("Call Sam".into(), t.add(1), None)));
        assert_eq!(p("Obiad w czwartek 12.00"), Some(("Obiad".into(), t.add(7), Some(720))));
        assert_eq!(p("Buy 2 tickets"), Some(("Buy 2 tickets".into(), t, None)));
        assert_eq!(p("15:00"), None);
        assert_eq!(p("  "), None);
    }
    #[test]
    fn reminders() {
        let t = Date::new(2026, 12, 24); // Thursday
        let p = |s: &str| wish(s, t.at(600) + 10).map(|e| (e.title, e.day, e.minutes));
        let call = |day: Date, m: i64| Some(("Call mum".to_string(), day, Some(m)));
        assert_eq!(p("remind me 18:00 call mum"), call(t, 1080));
        assert_eq!(p("Remind me to call mum at 6pm"), call(t, 1080));
        assert_eq!(p("remind me at 18:00 to call mum"), call(t, 1080));
        assert_eq!(p("remind me to call mum tomorrow 9:00"), call(t.add(1), 540));
        // That was an hour ago.
        assert_eq!(p("remind me 9:00 call mum"), call(t.add(1), 540));
        assert_eq!(p("remind me in 20 minutes to call mum"), call(t, 621));
        assert_eq!(p("remind me to call mum in 2h"), call(t, 721));
        assert_eq!(p("remind me in 15 hours to call mum"), call(t.add(1), 61));
        assert_eq!(p("remind me to put 2 eggs in 1 bowl"), Some(("Put 2 eggs in 1 bowl".into(), t, None)));
        assert_eq!(p("remind me"), None);
        assert_eq!(p("remind me 18:00"), None);
        // Everything else is as before, a time that has passed too.
        assert_eq!(p("lunch 9:00"), Some(("lunch".into(), t, Some(540))));
        assert_eq!(p("buy milk"), Some(("buy milk".into(), t, None)));
    }
    #[test]
    fn dates_and_evenings() {
        let t = Date::new(2026, 12, 24); // Thursday
        let p = |s: &str| parse(s, t).map(|e| (e.title, e.day, e.minutes)).unwrap();
        let dentist = |day: Date, m: Option<i64>| ("Dentist".to_string(), day, m);
        for (s, day, m) in [
            ("Dentist 5 January", Date::new(2027, 1, 5), None),
            ("Dentist on January 5th at 15:00", Date::new(2027, 1, 5), Some(900)),
            ("Dentist 5 Jan 9.30", Date::new(2027, 1, 5), Some(570)),
            ("Dentist May 5, 2028", Date::new(2028, 5, 5), None),
            ("Dentist 24 december", t, None),
            ("Dentist 29 Feb", Date::new(2028, 2, 29), None),
            ("Dentist tonight at 8:30", t, Some(1230)),
            ("Dentist at 8:30 tonight", t, Some(1230)),
            ("Dentist this evening 7:15", t, Some(1155)),
            ("Dentist tonight 20:30", t, Some(1230)),
            ("Dentist tonight 8:30 am", t, Some(510)),
            ("Dentist wed at 3pm", t.add(6), Some(900)),
            ("Dentist fri @ 3:30 pm", t.add(1), Some(930)),
        ] {
            assert_eq!(p(s), dentist(day, m), "{s}");
        }
        for s in ["Buy 31 February mugs", "Ask if we may 40", "March to the 5 lakes", "They sat at 5 tables"] {
            assert_eq!(p(s), (s.to_string(), t, None));
        }
        let e = wish("remind me tonight at 8:30 to call mum", t.at(600)).unwrap();
        assert_eq!((e.title.as_str(), e.day, e.minutes), ("Call mum", t, Some(1230)));
    }
    #[test]
    fn a_price_is_not_a_time() {
        let t = Date::new(2026, 12, 24); // Thursday
        let p = |s: &str| parse(s, t).map(|e| (e.title, e.day, e.minutes)).unwrap();
        assert_eq!(p("Pay 12.50"), ("Pay 12.50".into(), t, None));
        assert_eq!(p("Pay 12.50 on Friday"), ("Pay 12.50".into(), t.add(1), None));
        assert_eq!(p("Pay 12.50 at 15:00"), ("Pay 12.50".into(), t, Some(900)));
        assert_eq!(p("Spend it on 12.50"), ("Spend it on 12.50".into(), t, None));
        assert_eq!(p("Obiad o 12.30"), ("Obiad".into(), t, Some(750)));
        assert_eq!(p("Lunch at 12.30"), ("Lunch".into(), t, Some(750)));
        assert_eq!(p("Lunch tomorrow at 12.30"), ("Lunch".into(), t.add(1), Some(750)));
        assert_eq!(p("Lunch tomorrow 12.30"), ("Lunch".into(), t.add(1), Some(750)));
        assert_eq!(p("Lunch 12.30 tomorrow"), ("Lunch".into(), t.add(1), Some(750)));
        assert_eq!(p("Lunch 3.30pm"), ("Lunch".into(), t, Some(930)));
        assert_eq!(p("Lunch 3.30 pm"), ("Lunch".into(), t, Some(930)));
    }
    #[test]
    fn short_day_names_only_where_a_day_is_meant() {
        let t = Date::new(2026, 12, 24); // Thursday
        let p = |s: &str| parse(s, t).map(|e| (e.title, e.day, e.minutes));
        // After a joiner.
        assert_eq!(p("Call Sam on fri"), Some(("Call Sam".into(), t.add(1), None)));
        assert_eq!(p("Kino w pt"), Some(("Kino".into(), t.add(1), None)));
        // Not the first word, and nothing but a time after it.
        assert_eq!(p("Dentist sat 3pm"), Some(("Dentist".into(), t.add(2), Some(900))));
        assert_eq!(p("Dentist sat 3 pm"), Some(("Dentist".into(), t.add(2), Some(900))));
        assert_eq!(p("Dentysta sob 15:30"), Some(("Dentysta".into(), t.add(2), Some(930))));
        assert_eq!(p("Dentist sat"), Some(("Dentist".into(), t.add(2), None)));
        // Ordinary words.
        assert_eq!(p("Watch the sun rise"), Some(("Watch the sun rise".into(), t, None)));
        assert_eq!(p("Watch the sun"), Some(("Watch the sun".into(), t, None)));
        assert_eq!(p("Get wed in Vegas"), Some(("Get wed in Vegas".into(), t, None)));
        assert_eq!(p("Sat exam"), Some(("Sat exam".into(), t, None)));
        // Full names keep working anywhere.
        assert_eq!(p("Saturday brunch"), Some(("brunch".into(), t.add(2), None)));
        assert_eq!(p("Brunch the saturday"), Some(("Brunch the".into(), t.add(2), None)));
    }
    #[test]
    fn durations() {
        for (s, v) in [
            ("25", 1500),
            ("10m", 600),
            ("1h 30m", 5400),
            ("1h30", 5400),
            ("1h 30", 5400),
            ("5m 30", 330),
            ("30s 5", 0),
            ("1:30:00", 5400),
            ("0:05:30", 330),
            ("1:75:00", 0),
            ("90s", 90),
            ("1:30", 90),
            ("5 min", 300),
            ("0", 0),
            ("abc", 0),
            ("99999999999999999999h", 0),
            ("1.5h", 5400),
            (".5h", 1800),
            ("2,5 min", 150),
            ("0.5 h 10m", 2400),
            ("1..5h", 0),
            ("1.5", 0),
            ("5-10 min", 0),
            ("5/10m", 0),
            ("1 30m", 0),
            ("1h, 30m", 5400),
            ("5 m", 300),
            ("5m!", 300),
        ] {
            assert_eq!(duration(s).unwrap_or(0), v, "{s}");
        }
    }
}
