//! Where the islands of one screen go.
use crate::state::{OnPhone, State};
use crate::ui::Ctx;
use crate::views::bar;
use bardeck_compose::painter::Shared;
use bardeck_core::config::{Edge, Island};
use bardeck_core::layout::{fit_apps, grow, row, squeeze, Item, Placed};
use bardeck_core::{rect, Rect};
use std::cmp::Ordering;

pub const GAP: f32 = 8.0;
pub const MARGIN: f32 = 8.0;
/// The strip kept free for the bar.
pub const STRIP: f32 = bar::PILL_H + MARGIN * 2.0 - 4.0;

/// Places in units of the interface, on a screen of `w`×`h` such units. Fills in `ctx.apps`.
/// `grown`: an island that has turned into a panel of that size; the others make room for it.
pub fn islands(st: &State, sh: &Shared, ctx: &mut Ctx, grown: Option<(Island, (f32, f32))>) -> Vec<(Island, Rect)> {
    let order = &st.cfg.bar.order;
    let mid = order.iter().position(|i| *i == Island::Pill).unwrap_or(0);
    (ctx.cut, ctx.plain) = (0.0, false);
    let mut items: Vec<_> = order.iter().map(|i| Item { kind: *i, w: if *i == Island::Apps { 0.0 } else { bar::rest(st, sh, *ctx, *i) } }).collect();
    // The apps take what the others leave.
    let n = st.tasks.len();
    loop {
        let others: f32 = items.iter().filter(|i| i.kind != Island::Apps).map(|i| i.w + GAP).sum();
        let (least, room) = (10.0 + bar::SLOT, ctx.w - MARGIN * 2.0 - others);
        ctx.apps = fit_apps(n, bar::SLOT, least, room);
        if ctx.apps >= n.min(4) && room >= least {
            break;
        }
        // Too tight: apps matter more than the widgets, and those furthest from the pill go first.
        let far = |i: &Item<Island>| order.iter().position(|o| *o == i.kind).unwrap_or(mid).abs_diff(mid);
        let Some(out) = items.iter().filter(|i| !i.kind.fixed()).max_by_key(|i| far(i)).map(|i| i.kind) else { break };
        items.retain(|i| i.kind != out);
    }
    for i in items.iter_mut().filter(|i| i.kind == Island::Apps) {
        i.w = bar::size(st, sh, *ctx, Island::Apps).0;
    }
    // With a panel in the bar there is no room for everybody anyway.
    let speaks = st.phone() != OnPhone::Rest && grown.is_none() && share(st, sh, ctx, &mut items);
    // At the end of the row, the button for the desktop goes to the corner, where Windows has its own. The rest stays in the middle.
    let corner = items.pop_if(|i| i.kind == Island::ShowDesktop).map(|i| Placed { kind: i.kind, x: (ctx.w - MARGIN - i.w).floor(), w: i.w });
    let mut placed = row(&items, ctx.w, GAP);
    let corner = corner.filter(|c| {
        let room = placed.last().is_none_or(|p| p.x + p.w + GAP <= c.x);
        if !room {
            items.push(Item { kind: c.kind, w: c.w });
            placed = row(&items, ctx.w, GAP);
        }
        room
    });
    // What grows stays over its place, and at the side it does so away from the pill.
    let hold = |i: Island| match order.iter().position(|o| *o == i).unwrap_or(mid).cmp(&mid) {
        Ordering::Less => 1.0,
        Ordering::Equal => 0.5,
        Ordering::Greater => 0.0,
    };
    if let Some((i, s)) = grown {
        placed = grow(&placed, i, s.0, hold(i), ctx.w, GAP, MARGIN);
    }
    if st.phone() != OnPhone::Rest {
        // The phone has something to say. That has to be seen, whatever else is open or how full the bar is.
        let (i, w) = (Island::Phone, bar::size(st, sh, *ctx, Island::Phone).0);
        placed = if speaks {
            let end = corner.map_or(ctx.w - MARGIN, |c| c.x - GAP);
            let pushed = grow(&placed, i, w, hold(i), ctx.w, GAP, MARGIN);
            if pushed.len() == placed.len() && pushed.last().is_none_or(|p| p.x + p.w <= end) {
                pushed
            } else {
                // Everybody fits, but not around the place it has: the row is laid out anew.
                items.iter_mut().filter(|x| x.kind == i).for_each(|x| x.w = w);
                let mut all = row(&items, ctx.w, GAP);
                let over = all.last().map_or(0.0, |p| p.x + p.w - end).max(0.0);
                all.iter_mut().for_each(|p| p.x -= over);
                all
            }
        } else {
            squeeze(&placed, i, w, hold(i) == 0.0, grown.map(|g| g.0), ctx.w, GAP, MARGIN)
        };
    }
    // Like everything next to a panel, it leaves when there is no room for both.
    placed.extend(corner.filter(|c| placed.last().is_none_or(|p| p.x + p.w + GAP <= c.x)));
    let bottom = st.cfg.bar.edge == Edge::Bottom;
    let line = if bottom { ctx.h - MARGIN - bar::PILL_H / 2.0 } else { MARGIN + bar::PILL_H / 2.0 };
    let place = |p: Placed<Island>| {
        let rest = if p.kind == Island::Pill { bar::PILL_H } else { bar::H };
        let h = match grown {
            Some((i, s)) if i == p.kind => s.1,
            _ if matches!(p.kind, Island::Pill | Island::Phone) => bar::size(st, sh, *ctx, p.kind).1,
            _ => bar::H,
        };
        // Panels grow away from the edge.
        (p.kind, rect(p.x, if bottom { line + rest / 2.0 - h } else { line - rest / 2.0 }, p.w, h))
    };
    placed.into_iter().map(place).collect()
}

/// The phone speaks, and perhaps the pill does too: together they may want more than the bar has. First their words get
/// shorter, then they do without the buttons of the apps, and only then do widgets leave. False if even that is not enough.
fn share(st: &State, sh: &Shared, ctx: &mut Ctx, items: &mut Vec<Item<Island>>) -> bool {
    let order = &st.cfg.bar.order;
    let place = |i: Island| order.iter().position(|o| *o == i).unwrap_or(0);
    if !items.iter().any(|i| i.kind == Island::Phone) {
        // A full bar had no room for its battery.
        let at = items.iter().position(|i| place(i.kind) > place(Island::Phone)).unwrap_or(items.len());
        items.insert(at, Item { kind: Island::Phone, w: bar::rest(st, sh, *ctx, Island::Phone) });
    }
    let speaks = |i: Island| matches!(i, Island::Pill | Island::Phone);
    let room = ctx.w - MARGIN * 2.0;
    let fits = loop {
        let others = items.iter().filter(|i| !speaks(i.kind)).map(|i| i.w + GAP).sum::<f32>() + GAP;
        let wants = |ctx: Ctx| others + bar::size(st, sh, ctx, Island::Pill).0 + bar::size(st, sh, ctx, Island::Phone).0;
        let fits = [false, true].into_iter().any(|plain| {
            (ctx.cut, ctx.plain) = (0.0, plain);
            let most = wants(*ctx);
            if most <= room {
                return true;
            }
            ctx.cut = 1.0;
            let least = wants(*ctx);
            if least <= room {
                // Widths are whole numbers: a few of them are lost to rounding.
                ctx.cut = ((most - room + 4.0) / (most - least)).min(1.0);
            }
            least <= room
        });
        if fits {
            break true;
        }
        let far = |i: &Item<Island>| place(i.kind).abs_diff(place(Island::Pill));
        if let Some(out) = items.iter().filter(|i| !i.kind.fixed() && i.kind != Island::Phone).max_by_key(|i| far(i)).map(|i| i.kind) {
            items.retain(|i| i.kind != out);
            continue;
        }
        // Nothing but the bar itself is left: the apps that do not fit go behind their "more" button.
        let Some(apps) = items.iter_mut().find(|i| i.kind == Island::Apps) else { break false };
        ctx.apps = fit_apps(st.tasks.len(), bar::SLOT, 10.0 + bar::SLOT, room - (wants(*ctx) - apps.w));
        apps.w = bar::size(st, sh, *ctx, Island::Apps).0;
        let all = items.iter().map(|i| if speaks(i.kind) { bar::size(st, sh, *ctx, i.kind).0 } else { i.w } + GAP).sum::<f32>() - GAP;
        break all <= room;
    };
    items.iter_mut().filter(|i| i.kind == Island::Pill).for_each(|i| i.w = bar::size(st, sh, *ctx, Island::Pill).0);
    fits
}

/// The most height a panel may take: what floats leaves the bar free.
pub fn room(st: &State, ctx: Ctx) -> f32 {
    ctx.h - if st.cfg.bar.grow { 24.0 } else { STRIP + 18.0 }
}

/// A panel of size `s` that floats next to `from`, away from the edge.
pub fn above(st: &State, ctx: Ctx, from: Rect, s: (f32, f32), gap: f32) -> Rect {
    let x = (from.cx() - s.0 / 2.0).clamp(MARGIN, (ctx.w - s.0 - MARGIN).max(MARGIN));
    let bottom = ctx.h - MARGIN - bar::PILL_H;
    let y = if st.cfg.bar.edge == Edge::Bottom { from.y.min(bottom) - gap - s.1 } else { from.bottom().max(MARGIN + bar::PILL_H) + gap };
    rect(x, y.clamp(MARGIN, (ctx.h - s.1 - MARGIN).max(MARGIN)), s.0, s.1)
}
/// Whether a menu from this height stands over the bar, with its middle at the point, and not beside the pointer.
pub fn by_the_bar(st: &State, ctx: Ctx, y: f32) -> bool {
    if st.cfg.bar.edge == Edge::Bottom {
        y > ctx.h - STRIP
    } else {
        y < STRIP
    }
}
/// A menu at a point: beside the pointer, or next to the bar, never off the screen.
pub fn at(st: &State, ctx: Ctx, x: f32, y: f32, s: (f32, f32)) -> Rect {
    let bottom = st.cfg.bar.edge == Edge::Bottom;
    if by_the_bar(st, ctx, y) {
        return above(st, ctx, rect(x, if bottom { ctx.h - STRIP } else { STRIP }, 0.0, 0.0), s, 4.0);
    }
    let top = if y + s.1 > ctx.h - MARGIN { y - s.1 } else { y };
    rect(x.clamp(MARGIN, (ctx.w - s.0 - MARGIN).max(MARGIN)), top.clamp(MARGIN, (ctx.h - s.1 - MARGIN).max(MARGIN)), s.0, s.1)
}
/// Beside the caret `near`: under it, or over it where there is no room, and never on the bar.
pub fn by(st: &State, ctx: Ctx, near: Rect, s: (f32, f32)) -> Rect {
    const GAP: f32 = 8.0;
    let (top, bottom) = if st.cfg.bar.edge == Edge::Bottom { (MARGIN, ctx.h - STRIP - 4.0) } else { (STRIP + 4.0, ctx.h - MARGIN) };
    let under = near.bottom() + GAP;
    let y = if under + s.1 <= bottom { under } else { (near.y - GAP - s.1).max(top) };
    rect(near.x.clamp(MARGIN, (ctx.w - s.0 - MARGIN).max(MARGIN)), y.min(bottom - s.1).max(top), s.0, s.1)
}
/// A menu that belongs to the line `from` of another one: beside it, on the left where there is no room on the right.
pub fn beside(st: &State, ctx: Ctx, from: Rect, s: (f32, f32)) -> Rect {
    // From the line to the edge of its menu, and a little air.
    const OUT: f32 = 7.0 + 4.0;
    let right = from.right() + OUT;
    let x = if right + s.0 > ctx.w - MARGIN { (from.x - OUT - s.0).max(MARGIN) } else { right };
    // The first lines are level, unless the bar is in the way.
    let (top, bottom) = if st.cfg.bar.edge == Edge::Bottom { (MARGIN, ctx.h - STRIP - 4.0) } else { (STRIP + 4.0, ctx.h - MARGIN) };
    rect(x, (from.y - 7.0).min(bottom - s.1).max(top), s.0, s.1)
}
pub fn middle(ctx: Ctx, s: (f32, f32)) -> Rect {
    rect(((ctx.w - s.0) / 2.0).round(), ((ctx.h - s.1) / 2.0 - 12.0).max(MARGIN).round(), s.0, s.1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bardeck_compose::Gfx;
    fn screen(w: f32, h: f32) -> (Ctx, State) {
        let look = bardeck_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true };
        (Ctx { apps: 0, monitor: 0, w, h, ..Default::default() }, State::new(Default::default(), look))
    }
    fn shared() -> Shared {
        Gfx::fonts().unwrap()
    }
    #[test]
    fn panels_float_above_the_bar_over_the_middle_of_their_island() {
        use crate::state::{Quick, What};
        let sh = shared();
        for (w, h) in [(1920.0, 1080.0), (1366.0, 768.0), (1280.0, 600.0)] {
            let (mut ctx, mut st) = screen(w, h);
            let places = islands(&st, &sh, &mut ctx, None);
            for (what, i) in [(What::Home, Island::Pill), (What::Start, Island::Apps), (What::Clips, Island::Pill), (What::Quick(Quick::Main), Island::Status)] {
                assert_eq!(crate::overlay::grows_from(&st, &what), None);
                let from = places.iter().find(|p| p.0 == i).unwrap().1;
                let s = crate::views::size(&st, &sh, ctx, &what);
                let r = above(&st, ctx, from, s, 10.0);
                assert!(r.y >= MARGIN && r.bottom() <= from.y, "{what:?} {r:?} {from:?}");
                let side = r.x <= MARGIN || r.right() >= ctx.w - MARGIN;
                assert!(side || (r.cx() - from.cx()).abs() < 1.0);
            }
            st.cfg.bar.grow = true;
            assert_eq!(crate::overlay::grows_from(&st, &What::Start), Some(Island::Pill));
            assert_eq!(crate::overlay::grows_from(&st, &What::Weather), None);
        }
    }
    #[test]
    fn a_panel_beside_the_caret_leaves_it_in_view() {
        let (ctx, mut st) = screen(1920.0, 1080.0);
        let s = (456.0, 440.0);
        for edge in [Edge::Bottom, Edge::Top] {
            st.cfg.bar.edge = edge;
            for (x, y) in [(5.0, 100.0), (900.0, 300.0), (1900.0, 700.0), (300.0, 950.0)] {
                let near = rect(x, y, 1.0, 20.0);
                let r = by(&st, ctx, near, s);
                assert!(r.y >= MARGIN && r.x >= MARGIN && r.right() <= ctx.w - MARGIN && r.bottom() <= ctx.h - MARGIN);
                assert!(r.y >= near.bottom() || r.bottom() <= near.y, "{near:?} {r:?}");
            }
        }
    }
    #[test]
    fn neighbours_make_room_for_an_open_panel() {
        let sh = shared();
        for (w, h) in [(1920.0, 1080.0), (2560.0, 1440.0), (1366.0, 768.0), (1080.0, 1920.0)] {
            for grown in [None, Some((Island::Pill, (456.0, 700.0))), Some((Island::Status, (384.0, 500.0)))] {
                let (mut ctx, st) = screen(w, h);
                let v = islands(&st, &sh, &mut ctx, grown);
                assert!(v.iter().any(|i| i.0 == Island::Pill));
                if let Some((i, s)) = grown {
                    let r = v.iter().find(|x| x.0 == i).unwrap().1;
                    assert_eq!((r.w, r.h), s);
                }
                for (i, r) in &v {
                    assert!(r.x >= 0.0 && r.right() <= w && r.y >= 0.0 && r.bottom() <= h, "{i:?} {r:?} on {w}x{h}");
                }
            }
        }
    }
    #[test]
    fn a_ringing_phone_is_seen_whatever_is_open() {
        let sh = shared();
        for (w, h) in [(1920.0, 1080.0), (1366.0, 768.0), (1080.0, 1920.0)] {
            for order in [Island::ALL.to_vec(), vec![Island::Phone, Island::Pill, Island::Apps, Island::Status], vec![Island::Pill, Island::Apps, Island::Status, Island::Phone]] {
                for grown in [None, Some((Island::Pill, (456.0, 700.0))), Some((Island::Status, (384.0, 500.0)))] {
                    let (mut ctx, mut st) = screen(w, h);
                    st.cfg.bar.order = order.clone();
                    st.deck.phones.call = Some(bardeck_core::deck::Call { name: "Somebody with a rather long name".into(), can_answer: true, ..Default::default() });
                    let v = islands(&st, &sh, &mut ctx, grown);
                    let r = v.iter().find(|i| i.0 == Island::Phone).expect("it rings").1;
                    assert_eq!((r.w, r.h), bar::size(&st, &sh, ctx, Island::Phone));
                    assert!(grown.is_none_or(|g| v.iter().any(|i| i.0 == g.0)));
                    for p in v.windows(2) {
                        assert!(p[0].1.right() < p[1].1.x, "{p:?} on {w}");
                    }
                    assert!(v[0].1.x >= 0.0 && v[v.len() - 1].1.right() <= w, "{v:?} on {w}");
                }
            }
        }
    }
    #[test]
    fn the_pill_and_the_phone_speak_at_once_and_nobody_leaves() {
        use crate::state::{To, Toast};
        use bardeck_core::deck::{Phone, Phones};
        use bardeck_platform::{deck::Found, notify::Note};
        use std::time::{Duration, Instant};
        let sh = shared();
        let user = vec![Island::Memory, Island::Cpu, Island::Pill, Island::Ai, Island::Apps, Island::Status, Island::Network, Island::Phone];
        let mut first = user.clone();
        first.rotate_right(1);
        let corner = [&user[..], &[Island::ShowDesktop]].concat();
        for (w, all) in [(2182.0, true), (1920.0, false), (1366.0, false), (1080.0, false)] {
            for order in [&user, &first, &corner] {
                for app in [Some("Athathin.SyncDeck"), None] {
                    let (mut ctx, mut st) = screen(w, 1000.0);
                    st.cfg.bar.order = order.clone();
                    st.tasks = (0..12).map(|i| bardeck_core::tasks::Task { id: i.to_string(), ..Default::default() }).collect();
                    st.deck.apps = vec![Found { app: bardeck_core::config::DeckApp::Sync, exe: "a.exe".into(), version: [9, 0, 0] }];
                    st.deck.phones = Phones { phones: vec![Phone { id: "a".into(), connected: true, battery: Some(54), ..Default::default() }], ..Default::default() };
                    let note = |aumid: &str| Note {
                        aumid: aumid.into(),
                        title: "Somebody".into(),
                        body: "A message that is a good deal longer than what the bar has room for at once".into(),
                        ..Default::default()
                    };
                    let toast = |n| Some(Toast { note: n, until: Instant::now() + Duration::from_secs(60), to: To::Sender });
                    st.toast = toast(note("Chat"));
                    // The other one is a message on the phone, or somebody calling.
                    if let Some(a) = app {
                        let mut n = note(a);
                        n.phone = Some(bardeck_core::toast::Phone {
                            tag: "a".into(),
                            app: "Chat".into(),
                            reply: true,
                            buttons: vec![(1, "Mark as read".into()), (2, "Mute 1h".into())],
                            ..Default::default()
                        });
                        st.phone_toast = toast(n);
                    } else {
                        st.deck.phones.call = Some(bardeck_core::deck::Call { name: "Somebody with a rather long name".into(), can_answer: true, ..Default::default() });
                    }
                    let v = islands(&st, &sh, &mut ctx, None);
                    let must = [Island::Pill, Island::Apps, Island::Status, Island::Phone];
                    for i in order.iter().filter(|i| all || must.contains(i)) {
                        assert!(v.iter().any(|p| p.0 == *i), "{i:?} left on {w}: {v:?}");
                    }
                    for i in [Island::Pill, Island::Phone] {
                        let r = v.iter().find(|p| p.0 == i).unwrap().1;
                        assert_eq!((r.w, r.h), bar::size(&st, &sh, ctx, i), "what is drawn fits its place");
                    }
                    for p in v.windows(2) {
                        assert!(p[0].1.right() + GAP <= p[1].1.x + 0.5, "{p:?} on {w}");
                    }
                    assert!(v[0].1.x >= MARGIN && v[v.len() - 1].1.right() <= w - MARGIN, "{v:?} on {w}");
                    // Alone, each has all its room again.
                    (st.toast, st.phone_toast, st.deck.phones.call) = (None, None, None);
                    islands(&st, &sh, &mut ctx, None);
                    st.toast = toast(note("Chat"));
                    islands(&st, &sh, &mut ctx, None);
                    assert_eq!(bar::size(&st, &sh, ctx, Island::Pill), bar::size(&st, &sh, screen(w, 1000.0).0, Island::Pill));
                }
            }
        }
    }
    #[test]
    fn traffic_never_changes_the_width() {
        let sh = shared();
        let (ctx, mut st) = screen(1920.0, 1080.0);
        let mut width = |down, up| {
            (st.stats.down, st.stats.up) = (down, up);
            bar::size(&st, &sh, ctx, Island::Network).0
        };
        let calm = width(0.0, 0.0);
        for v in [9e3, 99e3, 101e3, 888e3, 999_999.0, 1e6, 8.8e6, 88.8e6, 104.8e6, 888e6, 2e9] {
            assert_eq!([width(v, 0.0), width(0.0, v), width(v, v)], [calm; 3], "{v}");
        }
    }
    #[test]
    fn the_button_for_the_desktop_goes_to_the_corner() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1536.4, 864.0);
        let before = islands(&st, &sh, &mut ctx, None);
        st.cfg.bar.order.push(Island::ShowDesktop);
        let mut after = islands(&st, &sh, &mut ctx, None);
        let (i, r) = after.pop().unwrap();
        assert_eq!((i, r.w, r.h), (Island::ShowDesktop, bar::H, bar::H));
        assert!((ctx.w - MARGIN - 1.0..=ctx.w - MARGIN).contains(&r.right()));
        assert_eq!(after, before, "the others do not make room for it");
        // It gives way to a panel that needs its place.
        for (w, stays) in [(300.0, true), (1500.0, false)] {
            let v = islands(&st, &sh, &mut ctx, Some((Island::Pill, (w, 500.0))));
            assert_eq!(v.iter().any(|(i, _)| *i == Island::ShowDesktop), stays);
        }
        // Anywhere else, and without room to stand apart, it is one of the row.
        st.cfg.bar.order.rotate_right(1);
        let v = islands(&st, &sh, &mut ctx, None);
        assert_eq!((v[0].0, v[0].1.right() + GAP), (Island::ShowDesktop, v[1].1.x));
        st.cfg.bar.order.rotate_left(1);
        let w = before.last().unwrap().1.right() - before[0].1.x + 2.0 * MARGIN + GAP + bar::H;
        let v = islands(&st, &sh, &mut screen(w, 864.0).0, None);
        assert_eq!(v[v.len() - 2].1.right() + GAP, v[v.len() - 1].1.x);
    }
    #[test]
    fn a_full_bar_gives_up_widgets_before_apps() {
        let sh = shared();
        let mut st = screen(0.0, 0.0).1;
        // One that may stand apart from the row has a test of its own.
        st.cfg.bar.order = Island::ALL.iter().copied().filter(|i| *i != Island::ShowDesktop).collect();
        for w in [1920.0, 1366.0, 1080.0, 800.0] {
            let mut ctx = screen(w, 900.0).0;
            let v = islands(&st, &sh, &mut ctx, None);
            for must in [Island::Pill, Island::Status, Island::Apps] {
                assert!(v.iter().any(|i| i.0 == must), "{must:?} on {w}");
            }
            let (first, last) = (v[0].1, v[v.len() - 1].1);
            assert!(first.x >= MARGIN && (first.x - (w - last.right())).abs() <= 1.0, "{first:?} {last:?} on {w}");
        }
    }
    #[test]
    fn panels_and_menus_stay_on_the_screen() {
        let (ctx, st) = screen(1366.0, 768.0);
        for x in [0.0, 700.0, 1366.0] {
            let r = above(&st, ctx, rect(x, 720.0, 40.0, 40.0), (400.0, 600.0), 10.0);
            assert!(r.x >= MARGIN && r.right() <= ctx.w - MARGIN && r.y >= MARGIN && r.bottom() < 720.0);
            let r = at(&st, ctx, x, 767.0, (200.0, 300.0));
            assert!(r.x >= MARGIN && r.right() <= ctx.w - MARGIN && r.bottom() <= ctx.h);
        }
        for (x, right) in [(20.0, true), (1100.0, false)] {
            let line = rect(x, 650.0, 220.0, 30.0);
            let r = beside(&st, ctx, line, (180.0, 200.0));
            assert_eq!(right, r.x > line.right());
            assert!((r.x > line.right() || r.right() < line.x) && r.right() <= ctx.w - MARGIN && r.bottom() <= ctx.h - STRIP);
        }
    }
}
