//! Groups of windows: which there were, where they stood, and which of the open ones take their places.
use crate::{rect, Rect};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Group {
    pub name: String,
    pub windows: Vec<Placed>,
}
/// A window as it was when the group was saved.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Placed {
    pub app: String,
    pub title: String,
    /// `x, y, w, h` in pixels of the desktop.
    pub at: [i32; 4],
    /// The screen it was on, the same way.
    pub screen: [i32; 4],
    pub maximized: bool,
    pub minimized: bool,
}

fn from(a: [i32; 4]) -> Rect {
    rect(a[0] as f32, a[1] as f32, a[2] as f32, a[3] as f32)
}

/// Which open window (`id`, app, title) stands for which of the group. A window counts once, and the one with
/// the same title comes before any other of the same app.
pub fn pair(group: &[Placed], open: &[(isize, &str, &str)]) -> Vec<Option<isize>> {
    let mut out = vec![None; group.len()];
    let mut taken = vec![];
    for same_title in [true, false] {
        for (slot, p) in out.iter_mut().zip(group).filter(|x| x.0.is_none()) {
            if let Some(w) = open.iter().find(|w| w.1 == p.app && (!same_title || w.2 == p.title) && !taken.contains(&w.0)) {
                taken.push(w.0);
                *slot = Some(w.0);
            }
        }
    }
    out
}

/// Where it goes now. On screens that are still the same nothing changes; if its screen is gone or has another
/// size, it takes the same part of the screen that is closest to it.
pub fn fit(p: &Placed, screens: &[[i32; 4]]) -> Rect {
    let at = from(p.at);
    let was = from(p.screen);
    let Some(now) = screens.iter().copied().min_by_key(|s| (*s != p.screen, (s[0] - p.screen[0]).abs() as i64 + (s[1] - p.screen[1]).abs() as i64)) else { return at };
    if now == p.screen && at.cx() >= was.x && at.cx() <= was.right() && at.cy() >= was.y && at.cy() <= was.bottom() || was.w <= 0.0 || was.h <= 0.0 {
        return at;
    }
    let now = from(now);
    let (kx, ky) = (now.w / was.w, now.h / was.h);
    let (w, h) = ((at.w * kx).min(now.w), (at.h * ky).min(now.h));
    let x = (now.x + (at.x - was.x) * kx).clamp(now.x, now.right() - w);
    let y = (now.y + (at.y - was.y) * ky).clamp(now.y, now.bottom() - h);
    rect(x.round(), y.round(), w.round(), h.round())
}

/// Save under a name; the same name, however it is written, replaces what was there.
pub fn keep(all: &mut Vec<Group>, g: Group) {
    match all.iter_mut().find(|x| x.name.to_lowercase() == g.name.to_lowercase()) {
        Some(x) => *x = g,
        None => all.push(g),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn p(app: &str, title: &str) -> Placed {
        Placed { app: app.into(), title: title.into(), at: [100, 100, 800, 600], screen: [0, 0, 1920, 1080], ..Default::default() }
    }
    #[test]
    fn every_window_stands_for_one_place() {
        let g = [p("a", "One"), p("a", "Two"), p("b", "Three"), p("a", "Four")];
        let open = [(1, "a", "Two"), (2, "a", "Else"), (3, "c", "Three")];
        assert_eq!(pair(&g, &open), [Some(2), Some(1), None, None]);
        assert!(pair(&g, &[]).iter().all(|x| x.is_none()));
    }
    #[test]
    fn windows_never_land_where_no_screen_is() {
        let same = [[0, 0, 1920, 1080], [1920, 0, 2560, 1440]];
        assert_eq!(fit(&p("a", ""), &same), rect(100.0, 100.0, 800.0, 600.0));
        // Its screen is gone: the same part of the one that is left.
        let far = Placed { at: [3200, 0, 1280, 1440], screen: [1920, 0, 2560, 1440], ..p("a", "") };
        assert_eq!(fit(&far, &same), rect(3200.0, 0.0, 1280.0, 1440.0));
        assert_eq!(fit(&far, &same[..1]), rect(960.0, 0.0, 960.0, 1080.0));
        // A maximised one can remember a place on another screen.
        let lost = Placed { at: [5000, 5000, 800, 600], ..p("a", "") };
        let r = fit(&lost, &same[..1]);
        assert!(r.x >= 0.0 && r.right() <= 1920.0 && r.bottom() <= 1080.0, "{r:?}");
        assert_eq!(fit(&far, &[]), rect(3200.0, 0.0, 1280.0, 1440.0));
    }
    #[test]
    fn a_name_is_there_once() {
        let mut all = vec![];
        keep(&mut all, Group { name: "Work".into(), windows: vec![] });
        keep(&mut all, Group { name: "Play".into(), windows: vec![] });
        keep(&mut all, Group { name: "work".into(), windows: vec![p("a", "")] });
        assert_eq!(all.iter().map(|g| (g.name.as_str(), g.windows.len())).collect::<Vec<_>>(), [("work", 1), ("Play", 0)]);
    }
}
