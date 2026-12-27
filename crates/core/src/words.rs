//! Words that depend on a number or a date.

/// `n` of something: `plural(5, "app", "apps")`.
pub fn plural(n: u64, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

pub fn weekday(w: usize) -> &'static str {
    DAYS[w % 7]
}
pub fn weekday_short(w: usize) -> &'static str {
    &DAYS[w % 7][..3]
}
pub fn month(m: u8) -> &'static str {
    MONTHS[(m.max(1) as usize - 1) % 12]
}
pub fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
}
/// `Thursday, December 24`.
pub fn long_date(d: crate::date::Date) -> String {
    format!("{}, {} {}", weekday(d.weekday()), month(d.m), d.d)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn plurals_and_dates() {
        let f = |n| plural(n, "file", "files");
        assert_eq!((f(0), f(1), f(2)), ("0 files".into(), "1 file".into(), "2 files".into()));
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "Thursday, December 24");
        assert_eq!((weekday_short(3), month(2)), ("Thu", "February"));
    }
}
