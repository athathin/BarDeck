//! The panel of the clock: the time, a month, what is planned, and what is to be done.
use super::home::tail;
use crate::state::*;
use crate::ui::*;
use bardeck_core::config::DeckApp;
use bardeck_core::date::{clock, minutes, Date};
use bardeck_core::words::{long_date, month, weekday_short};
use bardeck_core::{rect, Rect};

const W: f32 = 456.0;
const PAD: f32 = 18.0;
const HEAD: f32 = 58.0;
/// A week of the month. There is always room for six, so that the panel keeps its size.
const WEEK: f32 = 38.0;
const WEEKS: i64 = 6;
const MONTH: f32 = 34.0 + 22.0 + WEEKS as f32 * WEEK;
const LIST: f32 = 330.0;
const FIELD: f32 = 40.0;
/// How many of the next things are shown.
const NEXT: usize = 4;

fn chrome(st: &State) -> f32 {
    let clocks = if st.clocks.is_empty() { 0.0 } else { super::around::CLOCKS + 10.0 };
    PAD + HEAD + 10.0 + clocks + MONTH + 10.0 + 10.0 + FIELD + PAD
}
pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    (W, (chrome(st) + LIST).min(crate::layout::room(st, ctx)))
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(PAD, PAD);
    let mut head = a.cut_top(HEAD);
    a.cut_top(10.0);
    let set = rect(head.right() - 34.0, head.y, 34.0, 34.0);
    ui.icon_button(set, g::SETTINGS, "Settings", Act::Open(What::Settings(Page::Home)));
    if st.deck.exe(DeckApp::Plan).is_some() {
        ui.icon_button(set.offset(-36.0, 0.0), g::TODO, "Open PlanDeck", Act::Deck(DeckApp::Plan, vec![])).tip = Some("Open PlanDeck".into());
    }
    head.cut_right(80.0);
    let time = if st.cfg.general.seconds { bardeck_core::date::clock_with(st.now, st.h24()) } else { st.clock(minutes(st.now)) };
    ui.text(&time, head.cut_top(38.0), 34.0, 600, c.text);
    ui.text(&long_date(st.today()), head, 13.5, 400, c.dim);

    if !st.clocks.is_empty() {
        super::around::clocks(ui, a.cut_top(super::around::CLOCKS));
        a.cut_top(10.0);
    }
    calendar(ui, a.cut_top(MONTH));
    a.cut_top(10.0);
    let hint = if st.day == st.today() { "Lunch 13:00, buy milk, remind me 18:00…" } else { "Add to this day: lunch 13:00, buy milk…" };
    let mut line = a.cut_bottom(FIELD);
    match &st.pasted {
        None => ui.field(line, Field::Agenda, hint, Some(g::ADD), 13.0),
        Some(p) => {
            let q = line.cut_left(60.0);
            line.cut_left(8.0);
            thumb(ui, p, q, 8.0, Act::Unpaste);
            let x = rect(q.right() - 19.0, q.y + 3.0, 16.0, 16.0);
            ui.p.fill(x, 8.0, c.well);
            ui.p.icon(g::CLOSE, x, 8.0, c.text);
            ui.field(line, Field::Agenda, "What about it? Or just press Enter", Some(g::ADD), 13.0);
        }
    }
    a.cut_bottom(10.0);
    let h = rows(st).iter().map(Row::height).sum();
    ui.out.body = Some((a, h));
}

fn calendar(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let today = st.today();
    let mut head = a.cut_top(34.0);
    ui.icon_button(head.cut_right(30.0).center(28.0, 28.0), g::RIGHT, "Later", Act::Day(st.day.add_months(1)));
    ui.icon_button(head.cut_right(30.0).center(28.0, 28.0), g::LEFT, "Earlier", Act::Day(st.day.add_months(-1)));
    if st.day != today {
        ui.button(head.cut_right(68.0).inset(2.0, 3.0), None, "Today", Kind::Normal, Act::Day(today));
    }
    ui.text(&format!("{} {}", month(st.day.m), st.day.y), head, 14.0, 600, c.text);

    let first = Date::new(st.day.y, st.day.m, 1).week_start(st.cfg.general.week_starts_monday);
    for (i, r) in a.cut_top(22.0).columns(7, 4.0).into_iter().enumerate() {
        ui.center(weekday_short(first.add(i as i64).weekday()).trim_end_matches('.'), r, 11.5, 400, c.faint);
    }
    for week in 0..WEEKS {
        for (i, r) in a.cut_top(WEEK).columns(7, 4.0).into_iter().enumerate() {
            let d = first.add(week * 7 + i as i64);
            let on = d == st.day;
            let q = r.center(36.0, 36.0);
            if on {
                ui.p.fill(q, 8.0, c.accent);
            } else if d == today {
                ui.p.stroke(q, 8.0, 1.5, c.accent);
            }
            let col = if on {
                c.on_accent
            } else if d.m != st.day.m {
                c.faint
            } else {
                c.text
            };
            ui.center(&d.d.to_string(), q, 13.5, 600, col);
            let n = st.agenda(d).len().min(3);
            for k in 0..n {
                ui.p.circle(q.cx() + (k as f32 - (n as f32 - 1.0) / 2.0) * 5.0, q.bottom() - 5.0, 1.7, if on { c.on_accent } else { c.accent });
            }
            ui.spot(q, &long_date(d), 8.0, Act::Day(d)).role = Role::Radio(on);
        }
    }
}

/// The list below the month, line by line.
enum Row {
    Title(String),
    /// Nothing to show there.
    Nothing(&'static str),
    Planned(Planned),
    Next(Planned),
    Todo(usize),
}
impl Row {
    fn height(&self) -> f32 {
        match self {
            Row::Title(_) | Row::Nothing(_) => 30.0,
            Row::Planned(_) => 40.0,
            Row::Next(_) => 32.0,
            Row::Todo(_) => 36.0,
        }
    }
}
/// How a day is called from today.
fn day_name(st: &State, d: Date) -> String {
    match d.days() - st.today().days() {
        0 => "Today".into(),
        1 => "Tomorrow".into(),
        -1 => "Yesterday".into(),
        _ => long_date(d),
    }
}
fn rows(st: &State) -> Vec<Row> {
    let mut v = vec![Row::Title(day_name(st, st.day))];
    let day = st.agenda(st.day);
    if day.is_empty() {
        v.push(Row::Nothing("Nothing planned"));
    }
    v.extend(day.into_iter().map(Row::Planned));
    let next = st.upcoming(st.day, NEXT);
    if !next.is_empty() {
        v.push(Row::Title("Coming up".into()));
        v.extend(next.into_iter().map(Row::Next));
    }
    if st.cfg.home.todo {
        v.push(Row::Title("To do".into()));
        if st.todos.is_empty() {
            v.push(Row::Nothing("All done"));
        }
        v.extend((0..st.todos.len()).map(Row::Todo));
    }
    v
}

pub fn body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    for row in rows(st) {
        let r = a.cut_top(row.height());
        match row {
            Row::Title(t) => ui.text(&t, rect(r.x + 2.0, r.y + 6.0, r.w, r.h - 6.0), 12.0, 600, c.faint),
            Row::Nothing(t) => ui.text(t, r.inset(4.0, 0.0), 13.0, 400, c.dim),
            Row::Planned(p) => planned(ui, &p, r.inset(0.0, 2.0)),
            Row::Next(p) => next(ui, &p, r),
            Row::Todo(i) => todo(ui, i, r),
        }
    }
}

/// A small version of a picture, and what a click on it does.
pub fn thumb(ui: &mut Ui, path: &str, r: Rect, round: f32, act: Act) {
    ui.p.fill(r, round, ui.c.track);
    if let Some(b) = Some(path).filter(|p| !p.is_empty()).and_then(|p| ui.st.icon(&format!("{}{p}", crate::icons::BIG))) {
        ui.p.image(&b, r, round, 1.0);
    }
    let label = if matches!(act, Act::Unpaste) { "Remove the picture" } else { "Show the picture" };
    ui.spot(r, label, round, act).tip = Some(label.into());
}
/// The picture that belongs to a line, before its words.
fn picture(ui: &mut Ui, path: Option<&String>, r: &mut Rect) {
    if let Some(p) = path {
        let q = r.cut_left(40.0).center(40.0, 26.0);
        r.cut_left(10.0);
        thumb(ui, p, q, 5.0, Act::Url(p.clone()));
    }
}

fn tick(ui: &Ui, b: Rect, done: bool) {
    if done {
        ui.p.fill(b, 6.0, ui.c.accent);
        ui.p.icon(g::CHECK, b, 11.0, ui.c.on_accent);
    } else {
        ui.p.stroke(b, 6.0, 1.6, ui.c.faint);
    }
}

fn planned(ui: &mut Ui, p: &Planned, mut r: Rect) {
    let (st, c) = (ui.st, ui.c);
    let waits = matches!(p.from, Origin::Own(i) if st.own.get(i).is_some_and(|e| e.remind.is_some_and(|t| t <= st.now)) && st.cfg.home.remind);
    let past = !waits && if p.all_day() { st.day < st.today() } else { p.end.max(p.start) < st.now };
    ui.p.fill(r, 8.0, if waits { c.accent.alpha(0.22) } else { c.card });
    if let Origin::Todo(i) = p.from {
        ui.spot(r, &p.title, 8.0, Act::TodoDone(i)).role = Role::Toggle(false);
        r.cut_left(8.0);
        tick(ui, r.cut_left(18.0).center(18.0, 18.0), false);
        r.cut_left(10.0);
        picture(ui, p.picture.as_ref(), &mut r);
        return ui.text(&p.title, r, 13.0, 400, c.text);
    }
    ui.p.fill(rect(r.x + 7.0, r.y + 8.0, 3.0, r.h - 16.0), 1.5, if past { c.faint } else { c.accent });
    r.cut_left(18.0);
    let when = if p.all_day() { "All day".to_string() } else { clock(minutes(p.start), st.h24()) };
    ui.text(&when, r.cut_left(68.0), 12.5, 600, c.dim);
    if let Origin::Own(i) = p.from {
        if waits {
            ui.icon_button(tail(&mut r, 26.0), g::CLOCK, "Again in 10 minutes", Act::RemindLater(i)).tip = Some("Again in 10 minutes".into());
            ui.icon_button(tail(&mut r, 26.0), g::CHECK, "Done", Act::Reminded(i)).tip = Some("Done".into());
        } else {
            ui.icon_button(tail(&mut r, 26.0), g::CLOSE, &format!("Delete {}", p.title), Act::EventDelete(i));
            if st.cfg.home.remind && st.own.get(i).is_some_and(|e| e.remind.is_some()) {
                ui.p.icon(g::BELL, r.cut_right(20.0), 12.0, c.dim);
            }
        }
    }
    if let Some(link) = p.link.as_ref().filter(|_| !past) {
        ui.button(r.cut_right(58.0).center(52.0, 26.0), None, "Join", Kind::Primary, Act::Join(link.clone()));
    }
    picture(ui, p.picture.as_ref(), &mut r);
    let w = ui.p.measure(&p.title, 13.0, 400).min(r.w);
    ui.text(&p.title, r, 13.0, 400, if past { c.dim } else { c.text });
    if !p.place.is_empty() && r.w - w > 60.0 {
        ui.text(&p.place, rect(r.x + w + 10.0, r.y, r.w - w - 18.0, r.h), 12.0, 400, c.faint);
    }
}

/// "Fri, Jan 2": short enough for a column.
fn short(st: &State, d: Date) -> String {
    match d.days() - st.today().days() {
        0 => "Today".into(),
        1 => "Tomorrow".into(),
        _ => format!("{}, {} {}", weekday_short(d.weekday()).trim_end_matches('.'), month(d.m).chars().take(3).collect::<String>(), d.d),
    }
}
fn next(ui: &mut Ui, p: &Planned, r: Rect) {
    let (st, c) = (ui.st, ui.c);
    let day = Date::of(p.start);
    ui.spot(r.inset(0.0, 1.0), &format!("{}, {}", p.title, long_date(day)), 8.0, Act::Day(day));
    let mut r = r.inset(8.0, 0.0);
    ui.text(&short(st, day), r.cut_left(84.0), 12.5, 400, c.dim);
    let when = match p.from {
        Origin::Todo(_) => "To do".into(),
        _ if p.all_day() => "All day".to_string(),
        _ => clock(minutes(p.start), st.h24()),
    };
    ui.text(&when, r.cut_left(68.0), 12.5, 600, c.dim);
    picture(ui, p.picture.as_ref(), &mut r);
    ui.text(&p.title, r, 13.0, 400, c.text);
}

fn todo(ui: &mut Ui, i: usize, mut r: Rect) {
    let (st, c) = (ui.st, ui.c);
    let Some(t) = st.todos.get(i) else { return };
    ui.spot(rect(r.x, r.y + 1.0, r.w, r.h - 2.0), &t.text, 8.0, Act::TodoDone(i)).role = Role::Toggle(t.done);
    r.cut_left(8.0);
    tick(ui, r.cut_left(18.0).center(18.0, 18.0), t.done);
    r.cut_left(10.0);
    ui.icon_button(tail(&mut r, 26.0), g::CLOSE, &format!("Delete {}", t.text), Act::TodoDelete(i));
    if t.day > st.today() {
        ui.right(&short(st, t.day), r.cut_right(84.0), 11.5, 400, c.faint);
        r.cut_right(8.0);
    }
    picture(ui, t.picture.as_ref(), &mut r);
    ui.text(&t.text, r, 13.0, 400, if t.done { c.faint } else { c.text });
}

#[cfg(test)]
mod tests {
    use super::*;
    use bardeck_core::store::{OwnEvent, Todo};

    #[test]
    fn the_panel_keeps_its_size() {
        let look = bardeck_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true };
        let mut st = State::new(Default::default(), look);
        let ctx = Ctx { apps: 0, monitor: 0, w: 2182.0, h: 1227.0, ..Default::default() };
        let usual = size(&st, ctx);
        st.todos = (0..30).map(|i| Todo { text: format!("{i}"), done: false, day: st.day, picture: None }).collect();
        st.own = (0..30).map(|i| OwnEvent { title: format!("{i}"), start: st.day.at(600 + i), remind: None, picture: None }).collect();
        for n in 0..12 {
            st.day = st.day.add_months(n);
            assert_eq!(size(&st, ctx), usual);
        }
        // On a small screen the list gets shorter, and there is still one.
        let small = size(&st, Ctx { h: 720.0, ..ctx }).1;
        assert!(small <= 720.0 && small - chrome(&st) > 100.0, "{small}");
    }
}
