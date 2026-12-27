//! Notifications that were told to come back later.
use bardeck_core::date::Date;
use bardeck_platform::notify::Note;

/// A copy of one, because Windows forgets its own after a while. Until it is time it is nowhere to be seen; then it
/// is back in the list until it is dismissed.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Later {
    pub note: Note,
    /// Seconds since 1970, UTC.
    pub due: i64,
    pub back: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wait {
    Minutes(i64),
    /// At nine.
    Tomorrow,
}
impl Wait {
    /// `utc` and `local` are the same moment.
    pub fn due(self, utc: i64, local: i64) -> i64 {
        match self {
            Wait::Minutes(m) => utc + m * 60,
            Wait::Tomorrow => Date::of(local).add(1).at(9 * 60) - (local - utc),
        }
    }
    pub fn words(self) -> String {
        match self {
            Wait::Minutes(60) => "in an hour".into(),
            Wait::Minutes(m) => format!("in {m} minutes"),
            Wait::Tomorrow => "tomorrow morning".into(),
        }
    }
}

/// Numbers start again some day, the time does not.
fn same(a: &Note, b: &Note) -> bool {
    a.id == b.id && a.at == b.at
}
/// What there is to show: what Windows has, without what waits, and with what came back but is gone there.
pub fn merge(heard: &[Note], later: &mut Vec<Later>) -> Vec<Note> {
    // The original is as good as the copy.
    later.retain(|l| !(l.back && heard.iter().any(|n| same(n, &l.note))));
    let mut all: Vec<Note> = heard.iter().filter(|n| !later.iter().any(|l| same(n, &l.note))).cloned().collect();
    if later.iter().any(|l| l.back) {
        all.extend(later.iter().filter(|l| l.back).map(|l| l.note.clone()));
        all.sort_by_key(|n| std::cmp::Reverse(n.at));
    }
    all
}
/// Those whose time has come. They are marked as being back.
pub fn wake(later: &mut [Later], utc: i64) -> Vec<Note> {
    let due = later.iter_mut().filter(|l| !l.back && l.due <= utc);
    due.map(|l| {
        l.back = true;
        l.note.clone()
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn note(id: u32, at: i64) -> Note {
        Note { id, at, ..Default::default() }
    }
    fn ids(v: &[Note]) -> Vec<u32> {
        v.iter().map(|n| n.id).collect()
    }
    #[test]
    fn it_is_away_until_its_time_and_then_back() {
        let heard = [note(3, 30), note(2, 20), note(1, 10)];
        let mut later = vec![Later { note: note(2, 20), due: 100, back: false }];
        assert_eq!(ids(&merge(&heard, &mut later)), [3, 1]);
        assert!(wake(&mut later, 99).is_empty());
        assert_eq!(ids(&wake(&mut later, 100)), [2]);
        assert!(wake(&mut later, 200).is_empty(), "only once");
        // Gone from Windows: the copy stands in, at its old place.
        let mut kept = later.clone();
        assert_eq!(ids(&merge(&[note(3, 30), note(1, 10)], &mut kept)), [3, 2, 1]);
        assert_eq!(kept.len(), 1);
        // Still there: no copy needed.
        assert_eq!(ids(&merge(&heard, &mut later)), [3, 2, 1]);
        assert!(later.is_empty());
    }
    #[test]
    fn another_one_with_the_same_number_is_not_hidden() {
        let mut later = vec![Later { note: note(2, 20), due: 100, back: false }];
        assert_eq!(ids(&merge(&[note(2, 90)], &mut later)), [2]);
    }
    #[test]
    fn when_it_comes_back() {
        // Two hours east of Greenwich, 23:30 on the first day.
        let local = Date::new(2026, 12, 26).at(23 * 60 + 30);
        let utc = local - 7200;
        assert_eq!(Wait::Minutes(10).due(utc, local), utc + 600);
        assert_eq!(Wait::Tomorrow.due(utc, local), Date::new(2026, 12, 27).at(9 * 60) - 7200);
    }
}
