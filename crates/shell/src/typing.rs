//! What Win+., Win+R and Win+Space open: emoji to put where the user was writing, a line to run, and the language of the keyboard.
use crate::app::{file, App, Tick};
use crate::state::*;
use crate::views::{emoji as grid, topic};
use bardeck_core::edit::{Move, TextBox};
use bardeck_core::{command, emoji, store};
use bardeck_platform::{language, project, util, wins};
use std::time::Instant;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

impl App {
    // Emoji.

    pub fn open_emoji(&mut self) {
        self.st.emoji.used = store::load(&file("emoji.json"));
        let first = if self.st.emoji.used.is_new() { emoji::RECENT + 1 } else { emoji::RECENT };
        self.emoji_group(first);
        self.set_field(Some(Field::Emoji));
    }
    /// Win+.: beside what is being written, like the one of Windows.
    pub fn emoji_here(&mut self) {
        let ours = self.screens.iter().any(|s| s.input == wins::foreground());
        let caret = if ours || self.run.hands_off { None } else { wins::caret() };
        let at = caret.and_then(|c| {
            let s = self.screens.iter().find(|s| {
                let (x, y) = (c.x as i32, c.y as i32);
                (s.m.x..s.m.x + s.m.w).contains(&x) && (s.m.y..s.m.y + s.m.h).contains(&y)
            })?;
            Some((s.m.id, bardeck_core::rect((c.x - s.m.x as f32) / s.scale, (c.y - s.m.y as f32) / s.scale, c.w / s.scale, c.h / s.scale)))
        });
        self.st.emoji.near = at.map(|a| a.1);
        self.open(What::Emoji, Some(at.map_or_else(|| self.here(), |a| a.0)), None);
    }
    /// Another group, without what was being looked for.
    pub fn emoji_group(&mut self, group: usize) {
        self.st.drafts.insert(Field::Emoji, TextBox::default());
        let left = self.st.emoji.group == GIFS && group != GIFS;
        self.st.emoji.group = group;
        if left {
            self.forget_gifs();
        }
        if group == GIFS {
            (self.st.emoji.found, self.st.selected) = (vec![], 0);
            let ready = bardeck_core::gif::key(&self.st.cfg.general.gif_key).is_some();
            self.set_field(Some(if ready { Field::Emoji } else { Field::GifKey }));
            self.dirty |= topic::VIEW | topic::EDIT;
            return self.find_gifs();
        }
        self.set_field(Some(Field::Emoji));
        self.list_emoji();
    }
    pub fn list_emoji(&mut self) {
        if self.st.emoji.group == GIFS {
            // Not with every letter: the service counts how often it is asked.
            self.dirty |= topic::EDIT;
            return self.later(Tick::Gifs, 500);
        }
        let e = &self.st.emoji;
        self.st.emoji.found = emoji::find(self.st.draft(Field::Emoji), e.group, &e.used);
        self.st.selected = 0;
        self.reveal = true;
        self.dirty |= topic::VIEW | topic::EDIT;
    }
    pub fn emoji_tone(&mut self, tone: u8) {
        self.st.emoji.used.tone = tone;
        self.keep_emoji();
        self.dirty |= topic::VIEW;
    }
    fn keep_emoji(&self) {
        if !self.run.hands_off {
            let _ = store::save(&file("emoji.json"), &self.st.emoji.used);
        }
    }
    /// Type it where the user was.
    pub fn use_emoji(&mut self, i: usize) {
        let Some(e) = emoji::get(i) else { return };
        let text = e.with_tone(self.st.emoji.used.tone);
        // Faces have a page of their own.
        if self.st.emoji.group != emoji::FACES {
            self.st.emoji.used.add(e);
            self.keep_emoji();
        }
        match self.writable() {
            // It stays open for more.
            Some(to) => self.write_to(to, text, true),
            None => {
                self.copy(&text);
                self.close(true);
                self.say("Copied", &text);
            }
        }
    }
    /// The keyboard among them; `false` when the key means nothing there.
    pub fn emoji_key(&mut self, k: VIRTUAL_KEY, ctrl: bool) -> bool {
        if self.panel() != Some(&What::Emoji) || self.focus.is_some() || self.shown.menu.is_some() {
            return false;
        }
        if k == VK_TAB && ctrl {
            self.emoji_group((self.st.emoji.group + 1) % (GIFS + 1));
            return true;
        }
        if self.st.emoji.group == GIFS {
            return self.gif_key(k);
        }
        let (at, row) = (self.st.selected, grid::cols(&self.st));
        let last = self.st.emoji.found.len().saturating_sub(1);
        let to = match k {
            VK_UP if at >= row => at - row,
            VK_DOWN if at / row < last / row => (at + row).min(last),
            VK_UP | VK_DOWN => at,
            VK_LEFT => at.saturating_sub(1),
            VK_RIGHT => (at + 1).min(last),
            VK_PRIOR => at.saturating_sub(row * 5),
            VK_NEXT => (at + row * 5).min(last),
            VK_RETURN => {
                if let Some(i) = self.st.emoji.found.get(at) {
                    self.use_emoji(*i);
                }
                return true;
            }
            _ => return false,
        };
        self.st.selected = to;
        self.reveal = true;
        self.dirty |= topic::VIEW;
        true
    }

    fn gif_key(&mut self, k: VIRTUAL_KEY) -> bool {
        if self.st.field == Some(Field::GifKey) || self.st.gifs.found.is_empty() {
            return false;
        }
        let at = self.st.selected;
        let (cells, _) = bardeck_core::gif::columns(&self.st.gifs.found, grid::GIF_COLS);
        // Up and down stay in the column.
        let column = |i: &usize| cells.get(at).is_some_and(|c| c[0] == cells[*i][0]);
        let to = match k {
            VK_LEFT => at.saturating_sub(1),
            VK_RIGHT => (at + 1).min(cells.len() - 1),
            VK_UP => (0..at).rev().find(column).unwrap_or(at),
            VK_DOWN => (at + 1..cells.len()).find(column).unwrap_or(at),
            VK_RETURN => {
                self.use_gif(at);
                return true;
            }
            _ => return false,
        };
        self.st.selected = to;
        self.reveal = true;
        self.dirty |= topic::VIEW;
        true
    }

    // Run.

    pub fn open_run(&mut self) {
        self.st.runs = store::load(&file("run.json"));
        // Enter does the last one again, and typing replaces it.
        let mut line = TextBox::new(self.st.runs.first().map_or("", |l| l));
        line.select_all();
        self.st.drafts.insert(Field::Run, line);
        self.set_field(Some(Field::Run));
    }
    fn keep_runs(&self) {
        if !self.run.hands_off {
            let _ = store::save(&file("run.json"), &self.st.runs);
        }
    }
    pub fn run_line(&mut self, line: &str, admin: bool) {
        let line = line.trim().to_string();
        if line.is_empty() || self.run.hands_off {
            return;
        }
        command::remember(&mut self.st.runs, &line);
        self.keep_runs();
        self.expect();
        self.close(false);
        util::thread("run", move || {
            util::command(&line, admin);
        });
    }
    pub fn forget_run(&mut self, i: usize) {
        if i < self.st.runs.len() {
            self.st.runs.remove(i);
            self.keep_runs();
            self.dirty |= topic::VIEW;
        }
    }
    pub fn run_key(&mut self, k: VIRTUAL_KEY, ctrl: bool, shift: bool) -> bool {
        if self.panel() != Some(&What::Run) || self.focus.is_some() || self.shown.menu.is_some() {
            return false;
        }
        match k {
            VK_RETURN => {
                let line = self.st.draft(Field::Run).to_string();
                self.run_line(&line, ctrl && shift);
            }
            VK_UP | VK_DOWN => {
                let all = &self.st.runs[..self.st.runs.len().min(crate::views::run::SEEN)];
                let at = all.iter().position(|l| l == self.st.draft(Field::Run));
                let to = match at {
                    Some(i) if k == VK_UP => i.saturating_sub(1),
                    Some(i) => (i + 1).min(all.len() - 1),
                    None => 0,
                };
                if let Some(l) = all.get(to) {
                    let mut line = TextBox::new(l);
                    line.go(Move::End, false);
                    self.st.drafts.insert(Field::Run, line);
                    self.dirty |= topic::EDIT | topic::VIEW;
                }
            }
            _ => return false,
        }
        true
    }

    // The language of the keyboard, and a second screen.

    pub fn next_language(&mut self, back: bool) {
        if self.run.hands_off {
            return;
        }
        // In a field of ours it is our own that changes.
        let front = wins::foreground();
        let ours = self.st.field.is_some() && self.screens.iter().any(|s| s.input == front);
        let now = if ours { language::of(front) } else { self.speaking_of() };
        let Some(id) = now.and_then(|n| language::turn(&language::ids(), n, back)) else { return };
        if ours {
            language::here(id);
        } else {
            self.type_in(id);
        }
        (self.st.volume_until, self.st.bright) = (None, None);
        self.st.spoken = Some((language::describe(id).name, Instant::now() + crate::input::SHOWN));
        self.dirty |= topic::PILL;
    }
    pub fn project(&mut self, w: project::Way) {
        self.close(true);
        if !self.run.hands_off {
            util::thread("project", move || {
                project::set(w);
            });
        }
    }
}
