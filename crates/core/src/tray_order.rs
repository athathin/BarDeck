//! The order the user gave the icons of the programs in the background. An icon is called `program.exe#mark`.

fn program(id: &str) -> &str {
    id.rsplit_once('#').map_or(id, |x| x.0)
}

/// Where an icon goes. Some programs number their icons differently every time they start, so the program alone counts too.
/// What was never moved comes last.
pub fn rank(order: &[String], id: &str) -> usize {
    let at = |f: &dyn Fn(&str) -> bool| order.iter().position(|o| f(o));
    at(&|o| o == id).or_else(|| at(&|o| program(o) == program(id))).unwrap_or(usize::MAX)
}

/// Take over the order the icons are shown in now. Programs that are not running keep their place among them.
pub fn keep(order: &mut Vec<String>, shown: &[String]) {
    // An icon with another number than last time takes the place of the old one.
    order.retain(|o| shown.contains(o) || !shown.iter().any(|s| program(s) == program(o)));
    let mut at = 0;
    for s in shown {
        match order.iter().position(|o| o == s) {
            Some(i) if i >= at => at = i + 1,
            Some(i) => {
                let o = order.remove(i);
                order.insert(at - 1, o);
            }
            None => {
                order.insert(at, s.clone());
                at += 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn v(s: &str) -> Vec<String> {
        s.split_whitespace().map(String::from).collect()
    }
    fn kept(order: &str, shown: &str) -> Vec<String> {
        let mut o = v(order);
        keep(&mut o, &v(shown));
        o
    }

    #[test]
    fn who_is_not_running_keeps_its_place() {
        assert_eq!(kept("", "a#1 b#1"), v("a#1 b#1"));
        assert_eq!(kept("a#1 x#1 b#1", "a#1 c#1 b#1"), v("a#1 c#1 x#1 b#1"));
        assert_eq!(kept("a#1 b#1 c#1 x#1", "b#1 c#1 a#1"), v("b#1 c#1 a#1 x#1"));
    }
    #[test]
    fn what_is_shown_comes_back_in_that_order() {
        for shown in ["a#1 b#1 c#1", "c#1 a#1 b#1", "b#1 c#1 a#1", "c#1 b#1 a#1"] {
            let mut o = kept("x#1 a#1 y#1 b#1 c#1 z#1", shown);
            assert_eq!(o.len(), 6);
            o.retain(|k| v(shown).contains(k));
            assert_eq!(o, v(shown));
        }
    }
    #[test]
    fn another_number_is_still_the_same_program() {
        let o = v("a#7 b#1");
        assert_eq!((rank(&o, "a#9"), rank(&o, "b#1"), rank(&o, "c#1")), (0, 1, usize::MAX));
        assert_eq!(kept("a#7 b#1", "b#1 a#9"), v("b#1 a#9"));
        let two = v("a#1 b#1 a#2");
        assert_eq!((rank(&two, "a#1"), rank(&two, "a#2")), (0, 2));
    }
}
