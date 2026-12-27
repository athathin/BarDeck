//! Emoji and signs, to put where the user is writing.
use crate::state::*;
use crate::ui::*;
use bardeck_compose::Align;
use bardeck_core::emoji::{self, GROUPS};
use bardeck_core::{color, gif, rect, Rect};

const PAD: f32 = 18.0;
const CELL: f32 = 42.0;
const COLS: usize = 10;
/// Those of the GIFs.
pub const GIF_COLS: usize = 3;
/// How many rows are in view.
const ROWS: f32 = 6.5;
const FOOT: f32 = 26.0;
/// From none over light to dark.
const TONES: [(&str, u32); 6] = [("No skin tone", 0xffc83d), ("Light", 0xf7dece), ("Medium light", 0xe0bb95), ("Medium", 0xbf8f68), ("Medium dark", 0x9b643d), ("Dark", 0x594539)];

/// Faces are wide.
pub fn cols(st: &State) -> usize {
    if st.emoji.group == emoji::FACES {
        3
    } else {
        COLS
    }
}
pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    let h = PAD * 2.0 + 42.0 + 10.0 + 38.0 + 8.0 + ROWS * CELL + 10.0 + FOOT;
    (COLS as f32 * CELL + PAD * 2.0, h.min(crate::layout::room(st, ctx)))
}
pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(PAD, PAD);
    let gifs = st.emoji.group == GIFS;
    ui.field(a.cut_top(42.0), Field::Emoji, if gifs { "Search KLIPY" } else { "Search emoji and signs" }, Some(g::SEARCH), 15.0);
    a.cut_top(10.0);
    let tabs = a.cut_top(38.0);
    let looking = !st.draft(Field::Emoji).trim().is_empty();
    ui.p.fill(tabs, 8.0, c.well);
    let all = GROUPS.iter().copied().chain([("GIFs", "GIF")]);
    for (i, ((name, sign), cell)) in all.zip(tabs.inset(3.0, 3.0).columns(GIFS + 1, 2.0)).enumerate() {
        let on = i == st.emoji.group && (!looking || i == emoji::FACES || gifs);
        if on {
            ui.p.fill(cell, 8.0, c.raised);
        }
        if i == emoji::RECENT {
            ui.p.icon(g::CLOCK, cell, 15.0, c.dim);
        } else if i == emoji::FACES || i == GIFS {
            ui.center(sign, cell, if i == GIFS { 11.0 } else { 13.0 }, 600, c.dim);
        } else if i >= emoji::SIGNS {
            ui.center(sign, cell, 16.0, 600, c.dim);
        } else {
            ui.p.emoji(sign, cell, Ui::style(16.0, 400, c.text, Align::Center));
        }
        let s = ui.spot(cell, name, 8.0, Act::EmojiGroup(i));
        s.role = Role::Radio(on);
        s.tip = Some(name.to_string());
    }
    a.cut_top(8.0);
    if gifs {
        return self::gifs(ui, a);
    }
    let mut foot = a.cut_bottom(FOOT);
    a.cut_bottom(10.0);
    let tones = foot.cut_right(TONES.len() as f32 * 26.0);
    for (i, ((name, rgb), cell)) in TONES.iter().zip(tones.columns(TONES.len(), 0.0)).enumerate() {
        let dot = cell.center(16.0, 16.0);
        let on = i == st.emoji.used.tone as usize;
        if on {
            ui.p.fill(dot.inset(-3.5, -3.5), 11.5, c.text);
            ui.p.fill(dot.inset(-2.0, -2.0), 10.0, c.raised);
        }
        ui.p.fill(dot, 8.0, color::rgb(*rgb));
        let s = ui.spot(cell.center(24.0, 24.0), name, 12.0, Act::EmojiTone(i as u8));
        s.role = Role::Radio(on);
        s.tip = Some(name.to_string());
    }
    let chosen = st.emoji.found.get(st.selected).and_then(|i| emoji::get(*i));
    if let Some(e) = chosen {
        ui.text(e.name, foot, 12.5, 400, c.dim);
    }
    if chosen.is_none() {
        if looking {
            return ui.empty(a, g::SEARCH, "Nothing found", st.draft(Field::Emoji));
        }
        return ui.empty(a, g::CLOCK, "Nothing here yet", "The ones you use wait here for you");
    }
    ui.out.body = Some((a, st.emoji.found.len().div_ceil(cols(st)) as f32 * CELL));
}
/// The GIFs, or how to get them.
fn gifs(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let g = &st.gifs;
    if gif::key(&st.cfg.general.gif_key).is_none() {
        a.cut_top(6.0);
        ui.text("GIFs need a free key", a.cut_top(24.0), 15.0, 600, c.text);
        let steps = "They come from KLIPY, which wants to know which app is asking. Create an account there, add a platform under “API Keys”, and paste the key here. It stays on this PC. What you look for is sent to KLIPY.";
        let h = ui.para(steps, a, 12.5, c.dim);
        a.cut_top(h + 14.0);
        ui.field(a.cut_top(42.0), Field::GifKey, "Paste the key", Some(crate::ui::g::KEY), 14.0);
        a.cut_top(10.0);
        let row = a.cut_top(36.0).columns(2, 8.0);
        ui.button(row[0], None, "Get a key", Kind::Normal, Act::Url(gif::KEYS.into()));
        ui.button(row[1], None, "Use it", Kind::Primary, Act::Submit(Field::GifKey));
        if let Some(t) = &g.trouble {
            a.cut_top(8.0);
            ui.text(t, a.cut_top(20.0), 12.5, 400, c.bad);
        }
        return;
    }
    let mut foot = a.cut_bottom(FOOT);
    a.cut_bottom(10.0);
    ui.right("Powered by KLIPY", foot.cut_right(120.0), 11.5, 600, c.faint);
    let title = if g.sending.is_some() { "On its way…" } else { g.found.get(st.selected).map_or("", |f| f.title.as_str()) };
    ui.text(title, foot, 12.5, 400, c.dim);
    if let Some(t) = &g.trouble {
        ui.empty(a, crate::ui::g::OFFLINE, "No GIFs", t);
    } else if !g.found.is_empty() {
        let (_, h) = gif::columns(&g.found, GIF_COLS);
        ui.out.body = Some((a, h * a.w / GIF_COLS as f32));
    } else if g.looking {
        ui.empty(a, crate::ui::g::SEARCH, "Looking for GIFs…", "");
    } else {
        ui.empty(a, crate::ui::g::SEARCH, "Nothing found", st.draft(Field::Emoji));
    }
}
fn gif_body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let a = ui.p.area();
    let k = a.w / GIF_COLS as f32;
    let (at, _) = gif::columns(&st.gifs.found, GIF_COLS);
    let past = st.gifs.since.map_or(0, |t| t.elapsed().as_millis());
    for (i, (q, f)) in at.iter().zip(&st.gifs.found).enumerate() {
        let r = rect(a.x + q[0] * k, a.y + q[1] * k, k, q[3] * k).inset(4.0, 4.0);
        let on = i == st.selected;
        if on {
            ui.out.ring = Some((r.inset(-3.0, -3.0), 8.0));
        }
        ui.spot(r, if f.title.is_empty() { "GIF" } else { &f.title }, 8.0, Act::Gif(i)).role = Role::Radio(on);
        if !ui.p.sees(r) {
            continue;
        }
        let film = st.gifs.films.get(i).map_or(&[][..], |f| f);
        match film.get(frame(film.iter().map(|f| f.1.as_millis()), past)) {
            Some((b, _)) => ui.p.image(b, r, 8.0, if st.gifs.sending == Some(i) { 0.5 } else { 1.0 }),
            None => ui.p.fill(r, 8.0, c.card),
        }
    }
}
/// Which picture is seen after that time, when each is seen for so long and they start over at the end.
fn frame(long: impl Iterator<Item = u128> + Clone, past: u128) -> usize {
    let all: u128 = long.clone().sum();
    let mut left = past % all.max(1);
    long.take_while(|l| {
        let over = left >= *l;
        left = left.saturating_sub(*l);
        over
    })
    .count()
}
pub fn body(ui: &mut Ui) {
    if ui.st.emoji.group == GIFS {
        return gif_body(ui);
    }
    let (st, c) = (ui.st, ui.c);
    let n = cols(st);
    let a = ui.p.area();
    let w = a.w / n as f32;
    for (k, e) in st.emoji.found.iter().enumerate() {
        let Some(e) = emoji::get(*e).map(|x| (*e, x)) else { continue };
        let r = rect(a.x + (k % n) as f32 * w, a.y + (k / n) as f32 * CELL, w, CELL).inset(1.5, 1.5);
        let on = k == st.selected;
        if on {
            ui.out.ring = Some((r, 8.0));
        }
        let s = ui.spot(r, e.1.name, 8.0, Act::Emoji(e.0));
        s.role = Role::Radio(on);
        s.tip = Some(e.1.name.to_string());
        if ui.p.sees(r) {
            let text = e.1.with_tone(st.emoji.used.tone);
            if e.1.picture() {
                ui.p.emoji(&text, r, Ui::style(23.0, 400, c.text, Align::Center));
            } else {
                ui.center(&text, r, if n < COLS { 13.0 } else { 20.0 }, 400, c.text);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_picture_is_seen_for_its_time_and_then_the_first_again() {
        let at = |t| frame([100u128, 300, 50].into_iter(), t);
        assert_eq!([0, 99, 100, 399, 400, 449, 450, 551].map(at), [0, 0, 1, 1, 2, 2, 0, 1]);
        assert_eq!(frame([].into_iter(), 7), 0);
    }
}
