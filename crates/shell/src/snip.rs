//! Win+Shift+S: the buttons over the frozen screen, and what becomes of the picture.
use crate::app::{App, Tick};
use crate::jobs::{self, Copied, Msg};
use crate::state::State;
use crate::ui::{g, Ctx, Ui};
use bardeck_compose::Gfx;
use bardeck_core::color::{rgb, Color};
use bardeck_core::{rect, Rect};
use bardeck_platform::grab::{self, Buttons, Mode, Places, Snip};
use bardeck_platform::image::{save_png, Pixels};
use bardeck_platform::{clipboard, notify::Note, util, wins};
use std::time::Duration;
use windows::Win32::Foundation::{POINT, RECT};

const H: f32 = 64.0;
const CELL: f32 = 68.0;
const BREAK: f32 = 13.0;

/// A picture that is saved.
pub struct Shot {
    path: String,
    png: Vec<u8>,
    size: (u32, u32),
    /// For the list of what was copied, if that is wanted.
    copied: Option<Copied>,
}
/// Save it where Windows keeps its own.
fn keep(p: Pixels, list: bool) -> Result<Shot, String> {
    let path = util::screenshots().map_err(|e| e.message())?.join(format!("Screenshot {}.png", bardeck_core::date::stamp(util::local_now())));
    save_png(&path, &p).map_err(|e| e.message())?;
    let png = std::fs::read(&path).map_err(|e| e.to_string())?;
    let copied = list.then(|| jobs::keep_picture(&p, Some(&png), "snippingtool")).flatten();
    Ok(Shot { path: path.to_string_lossy().into_owned(), png, size: (p.w, p.h), copied })
}
/// The buttons, with a line between those that take a picture, those that do something else, and the last one.
fn buttons(record: bool) -> Vec<(Option<Mode>, char, &'static str)> {
    let mut all = vec![
        (Some(Mode::Box), g::CUT_BOX, "Box"),
        (Some(Mode::Window), g::FRAME, "Window"),
        (Some(Mode::Free), g::CUT_FREE, "Freehand"),
        (Some(Mode::Screen), g::MONITOR, "Screen"),
        (Some(Mode::Text), g::TEXT, "Text"),
    ];
    if record {
        all.push((Some(Mode::Record), g::FILM, "Record"));
    }
    all.push((None, g::CLOSE, "Close"));
    all
}
/// Where each of them is, and the width of all.
fn places(all: &[(Option<Mode>, char, &str)]) -> (Vec<Rect>, f32) {
    let mut x = 6.0;
    let at = all
        .iter()
        .map(|b| {
            x += if matches!(b.0, Some(Mode::Text) | None) { BREAK } else { 0.0 };
            x += CELL;
            rect(x - CELL, 6.0, CELL, H - 12.0)
        })
        .collect();
    (at, x + 6.0)
}

/// Pictures of the buttons for `grab::Buttons`, and where they are.
pub fn faces(gfx: &Gfx, st: &State, scale: f32) -> windows::core::Result<(Pixels, Places)> {
    let c = &st.pal;
    let all = buttons(st.cfg.record.on);
    let (at, w) = places(&all);
    let (pw, ph) = ((w * scale).ceil() as u32, (H * scale).ceil() as u32);
    let row = ph as f32 / scale;
    let bgra = gfx.offscreen(pw, ph * 3, scale, |p| {
        let mut ui = Ui::new(p, st, Ctx { apps: 0, monitor: st.monitor, w, h: H, ..Default::default() });
        for (n, y) in [0.0, row, row * 2.0].into_iter().enumerate() {
            let back = rect(0.0, y, w, H);
            ui.p.fill(back, 20.0, if c.dark { rgb(0x1f1f24) } else { rgb(0xf7f7fa) });
            ui.p.stroke(back, 20.0, 1.0, c.line);
            for ((mode, glyph, name), r) in all.iter().zip(&at) {
                let r = r.offset(0.0, y);
                if matches!(mode, Some(Mode::Text) | None) {
                    ui.p.fill(rect(r.x - BREAK / 2.0 - 0.5, r.y + 9.0, 1.0, r.h - 18.0), 0.0, c.line);
                }
                let (fill, ink) = [(Color::BLACK.alpha(0.0), c.text), (c.track, c.text), (c.accent, c.on_accent)][n];
                ui.p.fill(r.inset(1.0, 0.0), 14.0, fill);
                ui.p.icon(*glyph, rect(r.x, r.y + 6.0, r.w, 22.0), 17.0, ink);
                ui.center(name, rect(r.x, r.y + 30.0, r.w, 16.0), 11.0, 600, if n == 2 { ink } else { c.dim });
            }
        }
        ui.out = Default::default();
    })?;
    let px = |r: &Rect| RECT { left: (r.x * scale) as i32, top: (r.y * scale) as i32, right: (r.right() * scale) as i32, bottom: (r.bottom() * scale) as i32 };
    Ok((Pixels { w: pw, h: ph * 3, bgra }, all.iter().zip(&at).map(|(b, r)| (b.0, px(r))).collect()))
}

impl App {
    /// By the keys: what is open stays, it may be what the picture is for. From a panel (`leave`) that panel goes first.
    pub fn snip(&mut self, leave: bool) {
        if self.run.hands_off {
            return;
        }
        let wait = if leave && (self.shown.panel.is_some() || self.shown.menu.is_some()) { 350 } else { 0 };
        if leave {
            self.close(false);
        }
        let here = self.here();
        let Some((x, y, scale)) = self.screen(here).map(|s| (s.m.x + s.m.w / 2, s.m.y, s.scale)) else { return };
        let (faces, places) = match faces(&self.gfx, &self.st, scale) {
            Ok(b) => b,
            Err(e) => return self.say("That did not work", &e.message()),
        };
        let [r, g, b] = [self.st.pal.accent.r, self.st.pal.accent.g, self.st.pal.accent.b].map(|v| (v.clamp(0.0, 1.0) * 255.0) as u32);
        let look = Buttons { faces, places, at: POINT { x, y: y + (18.0 * scale) as i32 }, accent: r << 16 | g << 8 | b };
        let (link, list) = (self.link.clone(), self.st.cfg.feeds.clipboard);
        self.snipping |= grab::snip(Duration::from_millis(wait), look, move |s| {
            link.send(Msg::SnipOver);
            link.send(match s {
                Snip::Nothing => return,
                Snip::Picture(p) => Msg::Shot(keep(p, list)),
                Snip::Text(t) => Msg::Read(t.map_err(|e| e.message())),
                Snip::Record => Msg::FilmScreen,
                Snip::Failed(e) => Msg::Shot(Err(e.message())),
            })
        });
    }
    /// The screen is bright again: the panel that is still open gets the keyboard back.
    pub fn snip_over(&mut self) {
        self.snipping = false;
        if let Some(h) = self.shown.panel.as_ref().filter(|_| !self.soft).and_then(|p| self.screen(p.monitor)).map(|s| s.input) {
            crate::win::focus(h);
        }
    }
    /// Is somebody taking a picture of the screen, with our tool or that of Windows?
    pub fn pictured(&self) -> bool {
        self.snipping || wins::snipping(wins::foreground()) || bardeck_platform::keys::since_snip().is_some_and(|s| s < 2)
    }
    /// After the tool of Windows: a panel that did not get the keyboard back closes, as it would have before.
    pub fn after_picture(&mut self) {
        if self.active || self.shown.panel.is_none() {
            return;
        }
        if self.pictured() {
            return self.later(Tick::Pictured, 300);
        }
        self.close(false);
    }
    pub fn snipped(&mut self, s: Result<Shot, String>) {
        let s = match s {
            Ok(s) => s,
            Err(e) => return self.say("The screenshot did not work", &e),
        };
        let there = clipboard::write(self.link_host(), &clipboard::Clip::Png(s.png));
        let kept = s.copied.is_some();
        if let Some(c) = s.copied {
            self.copied(c);
        }
        let waits = kept && self.st.shot.is_some_and(|x| self.st.stash.items.first().is_some_and(|i| i.id == x.id));
        if !waits && !self.game {
            let title = if there { "Screenshot copied" } else { "Screenshot saved" };
            self.tell(Note {
                app: bardeck_core::APP.into(),
                title: title.into(),
                body: format!("{} × {}. Click to open it. It is in Pictures, Screenshots", s.size.0, s.size.1),
                at: util::now(),
                link: Some(s.path),
                ..Default::default()
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn buttons_stand_side_by_side() {
        for record in [true, false] {
            let all = buttons(record);
            let (at, w) = places(&all);
            assert!(at.windows(2).all(|p| p[0].right() <= p[1].x) && at.last().unwrap().right() < w);
            assert_eq!(all.iter().any(|b| b.0 == Some(Mode::Record)), record);
        }
    }
}
