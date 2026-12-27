//! A finger on the edge of the touchpad, the way laptops with strips for the volume and the brightness have it.
//! No Windows in here, so all of it can be tested.

/// One finger. From 0 at the left and the top to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Contact {
    pub id: u32,
    pub x: f32,
    pub y: f32,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Slide {
    /// A finger landed on an edge. It may still turn out to be moving the pointer.
    Land(Side),
    Start(Side),
    /// So much further up, in heights of the touchpad.
    Move(f32),
    End,
    /// A finger went sideways along the top.
    Swipe(Way),
    /// One touched the top for a moment.
    Tap,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// From left to right.
    Right,
    Left,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Setup {
    pub left: bool,
    pub right: bool,
    /// Swipes and taps along the top, in a strip as wide as those at the sides.
    pub top: bool,
    /// How far in from an edge a slide may begin, as a part of the width.
    pub width: f32,
    /// How far up or down it goes before it counts, in heights of the touchpad.
    pub start: f32,
    /// Keep the pointer where it is meanwhile.
    pub hold: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum State {
    #[default]
    Idle,
    Waiting,
    Sliding,
    /// Going sideways along the top; `true` once it was far enough and has been told.
    Swiping(bool),
    /// Ordinary use, until every finger is up again.
    Ignoring,
}

/// One finger that lands near an edge and goes mostly up or down slides until it lifts. One that lands elsewhere, goes
/// sideways first or is joined by another moves the pointer as always.
#[derive(Default)]
pub struct Edges {
    state: State,
    side: Option<Side>,
    /// It landed at the top, which in a corner may be so as well.
    top: bool,
    id: u32,
    from: (f32, f32),
    last: f32,
    /// When it landed, in milliseconds.
    since: u64,
}
/// So far sideways, in heights of the touchpad, and it is no slide.
const SIDEWAYS: f32 = 0.06;
/// So far along the top, and it is a swipe.
const SWIPE: f32 = 0.2;
/// A tap is shorter than this, in milliseconds, and stays within this distance.
const TAP: (u64, f32) = (250, 0.03);

impl Edges {
    pub fn idle(&self) -> bool {
        self.state == State::Idle
    }
    /// A finger is at the top, and it may still be a tap.
    pub fn on_top(&self) -> bool {
        self.state == State::Waiting && self.top
    }
    pub fn swiping(&self) -> bool {
        matches!(self.state, State::Swiping(_))
    }
    fn stop(&mut self, next: State) -> Option<Slide> {
        (std::mem::replace(&mut self.state, next) == State::Sliding).then_some(Slide::End)
    }
    /// `aspect`: the width of the touchpad by its height. `now` in milliseconds.
    pub fn next(&mut self, fingers: &[Contact], s: &Setup, aspect: f32, now: u64) -> Option<Slide> {
        let f = match fingers {
            [] if self.on_top() && now.saturating_sub(self.since) <= TAP.0 && self.last <= TAP.1 => {
                self.state = State::Idle;
                return Some(Slide::Tap);
            }
            [] => return self.stop(State::Idle),
            [f] => *f,
            _ => return self.stop(State::Ignoring),
        };
        match self.state {
            State::Idle => {
                self.side = if s.left && f.x <= s.width {
                    Some(Side::Left)
                } else if s.right && f.x >= 1.0 - s.width {
                    Some(Side::Right)
                } else {
                    None
                };
                self.top = s.top && f.y <= s.width * aspect;
                self.state = if self.top || self.side.is_some() { State::Waiting } else { State::Ignoring };
                (self.id, self.from, self.last, self.since) = (f.id, (f.x, f.y), 0.0, now);
                self.side.map(Slide::Land)
            }
            State::Waiting | State::Sliding | State::Swiping(_) if f.id != self.id => self.stop(State::Ignoring),
            State::Waiting => {
                let (dx, dy) = ((f.x - self.from.0).abs() * aspect, (f.y - self.from.1).abs());
                // The furthest it has been, for a tap.
                self.last = self.last.max(dx).max(dy);
                if self.top && dx >= s.start.max(TAP.1) && dx > dy * 1.5 {
                    self.state = State::Swiping(false);
                } else if dx > SIDEWAYS && dx > dy || self.side.is_none() && dy > SIDEWAYS {
                    self.state = State::Ignoring;
                } else if self.side.is_some() && dy >= s.start && dy > dx * 1.5 {
                    (self.state, self.last) = (State::Sliding, f.y);
                    return self.side.map(Slide::Start);
                }
                None
            }
            State::Sliding => {
                let up = std::mem::replace(&mut self.last, f.y) - f.y;
                (up != 0.0).then_some(Slide::Move(up))
            }
            State::Swiping(false) => {
                let dx = (f.x - self.from.0) * aspect;
                (dx.abs() >= SWIPE).then(|| {
                    self.state = State::Swiping(true);
                    Slide::Swipe(if dx > 0.0 { Way::Right } else { Way::Left })
                })
            }
            State::Swiping(true) | State::Ignoring => None,
        }
    }
}

/// Turns the way of a finger into whole steps, like those of the volume keys.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Steps {
    step: i32,
    /// 0–100.
    pub level: i32,
    /// What is left of the way, in percent.
    rest: f32,
}
impl Steps {
    pub fn new(step: i32, level: i32) -> Steps {
        Steps { step, level: level.clamp(0, 100), rest: 0.0 }
    }
    /// So many percent further. `true` when that changed the level.
    pub fn add(&mut self, percent: f32) -> bool {
        // Whoever turns back is answered at once.
        if percent * self.rest < 0.0 {
            self.rest = 0.0;
        }
        self.rest += percent;
        let (was, step) = (self.level, self.step);
        while self.rest >= step as f32 && self.level < 100 {
            self.level = (self.level / step * step + step).min(100);
            self.rest -= step as f32;
        }
        while self.rest <= -step as f32 && self.level > 0 {
            self.level = ((self.level + step - 1) / step * step - step).max(0);
            self.rest += step as f32;
        }
        if self.level == 100 && self.rest > 0.0 || self.level == 0 && self.rest < 0.0 {
            self.rest = 0.0;
        }
        self.level != was
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const S: Setup = Setup { left: true, right: true, top: true, width: 0.1, start: 0.03, hold: true };
    fn f(x: f32, y: f32) -> [Contact; 1] {
        [Contact { id: 1, x, y }]
    }
    fn run(s: &Setup, frames: &[&[Contact]]) -> Vec<Option<Slide>> {
        let mut e = Edges::default();
        frames.iter().zip(0..).map(|(x, i)| e.next(x, s, 1.6, i * 50)).collect()
    }
    #[test]
    fn a_finger_on_an_edge_slides() {
        let v = run(&S, &[&f(0.05, 0.5), &f(0.05, 0.49), &f(0.05, 0.45), &f(0.05, 0.40), &f(0.05, 0.40), &[]]);
        assert_eq!((v[0], v[1], v[2]), (Some(Slide::Land(Side::Left)), None, Some(Slide::Start(Side::Left))));
        assert!(matches!(v[3], Some(Slide::Move(u)) if (u - 0.05).abs() < 1e-5));
        assert_eq!((v[4], v[5]), (None, Some(Slide::End)));
        assert_eq!(run(&S, &[&f(0.95, 0.5), &f(0.95, 0.6)])[1], Some(Slide::Start(Side::Right)));
    }
    #[test]
    fn everything_else_moves_the_pointer() {
        let none = |v: &[Option<Slide>]| v.iter().all(|s| matches!(s, None | Some(Slide::Land(_))));
        assert!(none(&run(&S, &[&f(0.5, 0.5), &f(0.05, 0.5), &f(0.05, 0.1), &[]])), "began in the middle");
        assert!(none(&run(&S, &[&f(0.05, 0.5), &f(0.12, 0.5), &f(0.12, 0.1)])), "sideways first");
        let two = [f(0.05, 0.4)[0], Contact { id: 2, x: 0.5, y: 0.5 }];
        assert!(none(&run(&S, &[&f(0.05, 0.5), &two, &f(0.05, 0.1)])), "scrolling with two");
        assert!(none(&run(&Setup { left: false, ..S }, &[&f(0.05, 0.5), &f(0.05, 0.1)])), "switched off");
        assert_eq!(run(&S, &[&f(0.05, 0.5), &f(0.05, 0.4), &two])[2], Some(Slide::End), "a second finger ends it");
    }
    #[test]
    fn swipes_and_taps_at_the_top() {
        let said = |frames: &[&[Contact]]| run(&S, frames).into_iter().flatten().filter(|s| !matches!(s, Slide::Land(_))).collect::<Vec<_>>();
        assert_eq!(said(&[&f(0.3, 0.05), &f(0.35, 0.05), &f(0.5, 0.06), &f(0.8, 0.06), &[]]), [Slide::Swipe(Way::Right)], "once, however far");
        assert_eq!(said(&[&f(0.6, 0.05), &f(0.55, 0.05), &f(0.4, 0.05), &[]]), [Slide::Swipe(Way::Left)]);
        assert_eq!(said(&[&f(0.03, 0.05), &f(0.08, 0.05), &f(0.3, 0.05), &[]]), [Slide::Swipe(Way::Right)], "from the corner");
        assert_eq!(said(&[&f(0.03, 0.05), &f(0.03, 0.1), &[]]), [Slide::Start(Side::Left), Slide::End], "down from the corner");
        assert_eq!(said(&[&f(0.5, 0.05), &f(0.505, 0.05), &[]]), [Slide::Tap]);
        assert!(said(&[&f(0.5, 0.05), &f(0.5, 0.2), &f(0.9, 0.2), &[]]).is_empty(), "down first moves the pointer");
        assert!(said(&[&f(0.5, 0.5), &[]]).is_empty(), "a tap elsewhere is a click");
        assert!(said(&[&f(0.5, 0.05), &f(0.5, 0.05), &f(0.5, 0.05), &f(0.5, 0.05), &f(0.5, 0.05), &f(0.5, 0.05), &[]]).is_empty(), "a finger that rests is no tap");
        let two = [f(0.5, 0.05)[0], Contact { id: 2, x: 0.6, y: 0.05 }];
        assert!(said(&[&f(0.5, 0.05), &two, &[]]).is_empty(), "two fingers are a right click");
        let off = Setup { top: false, ..S };
        assert!(run(&off, &[&f(0.5, 0.05), &[]]).iter().all(Option::is_none));
    }
    #[test]
    fn steps_like_those_of_the_keys() {
        let mut v = Steps::new(2, 37);
        assert!(!v.add(1.0));
        assert!(v.add(1.0) && v.level == 38);
        assert!(v.add(2.0) && v.level == 40);
        let mut b = Steps::new(10, 45);
        assert!(b.add(10.0) && b.level == 50);
        assert!(!b.add(9.0) && !b.add(-9.0) && b.add(-1.0) && b.level == 40, "turning back forgets the rest");
        assert!(b.add(500.0) && b.level == 100);
        assert!(b.add(-10.0) && b.level == 90, "no way back to make up for at the end");
        assert!(Steps::new(2, 37).add(-2.0));
    }
}
