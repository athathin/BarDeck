//! The GIFs of the emoji panel: looking for them, showing them, and handing one over as a file.
use crate::app::{App, Tick};
use crate::jobs;
use crate::state::*;
use crate::views::topic;
use bardeck_compose::painter::Bitmap;
use bardeck_core::edit::TextBox;
use bardeck_core::gif::{self, Gif};
use bardeck_core::stash::StashKind;
use bardeck_platform::image::Film;
use std::time::Instant;

/// How often a new picture of them is shown, in milliseconds.
pub const BEAT: u64 = 100;

impl App {
    pub fn on_gifs(&self) -> bool {
        self.panel() == Some(&What::Emoji) && self.st.emoji.group == GIFS
    }
    /// Look for what is typed, or for what is popular.
    pub fn find_gifs(&mut self) {
        let Some(key) = gif::key(&self.st.cfg.general.gif_key).map(str::to_string) else { return };
        let g = &mut self.st.gifs;
        (g.n, g.looking, g.trouble) = (g.n + 1, true, None);
        let n = g.n;
        self.dirty |= topic::VIEW;
        if !self.run.hands_off {
            jobs::gifs(&self.link, n, gif::address(&key, self.st.draft(Field::Emoji)));
        }
    }
    pub fn got_gifs(&mut self, n: u32, r: Result<Vec<Gif>, String>) {
        if n != self.st.gifs.n || !self.on_gifs() {
            return;
        }
        let g = &mut self.st.gifs;
        g.looking = false;
        match r {
            Ok(v) => {
                g.films = v.iter().map(|_| vec![]).collect();
                g.found = v;
                g.since = Some(Instant::now());
            }
            Err(e) => (g.found, g.films, g.trouble) = (vec![], vec![], Some(e)),
        }
        self.st.selected = 0;
        self.reveal = true;
        self.dirty |= topic::VIEW;
    }
    pub fn got_film(&mut self, n: u32, i: usize, f: Film) {
        if n != self.st.gifs.n || !self.on_gifs() {
            return;
        }
        if let Some(to) = self.st.gifs.films.get_mut(i) {
            *to = f.into_iter().map(|(p, long)| (Bitmap::new(p.w, p.h, p.bgra), long)).collect();
            self.dirty |= topic::FILM;
            self.after(Tick::Film, BEAT);
        }
    }
    /// The next picture of all of them.
    pub fn film(&mut self) {
        let moves = !self.motion.reduced && self.st.gifs.films.iter().any(|f| f.len() > 1);
        if self.on_gifs() && moves {
            self.dirty |= topic::FILM;
            self.later(Tick::Film, BEAT);
        }
    }
    /// Nothing of it stays in memory.
    pub fn forget_gifs(&mut self) {
        let n = self.st.gifs.n + 1;
        jobs::forget_gifs(n);
        self.st.gifs = Gifs { n, ..Default::default() };
        self.cancel(Tick::Film);
        self.cancel(Tick::Gifs);
    }
    pub fn keep_gif_key(&mut self) {
        let typed = self.st.draft(Field::GifKey).to_string();
        let Some(key) = gif::key(&typed).map(str::to_string) else {
            self.st.gifs.trouble = Some("That does not look like a key".into());
            self.dirty |= topic::VIEW;
            return;
        };
        self.st.drafts.insert(Field::GifKey, TextBox::default());
        self.set(move |c| c.general.gif_key = key);
        self.set_field(Some(Field::Emoji));
        self.find_gifs();
    }
    /// Get the large one, then put it where the user is writing.
    pub fn use_gif(&mut self, i: usize) {
        let Some(g) = self.st.gifs.found.get(i).cloned() else { return };
        if self.run.hands_off || self.st.gifs.sending.is_some() {
            return;
        }
        self.st.gifs.sending = Some(i);
        self.dirty |= topic::VIEW;
        jobs::whole_gif(&self.link, self.st.gifs.n, g);
    }
    pub fn got_gif(&mut self, n: u32, r: Result<String, String>) {
        // The panel was closed in the meantime: then it is not wanted any more.
        if n != self.st.gifs.n || !self.on_gifs() {
            return;
        }
        self.st.gifs.sending = None;
        self.dirty |= topic::VIEW;
        match r {
            Ok(path) => {
                let k = StashKind::Files(vec![path]);
                match self.writable() {
                    Some(to) => self.paste_to(to, k),
                    None => {
                        self.close(true);
                        if self.put(&k) {
                            self.say("GIF copied", "Ctrl+V puts it where you want it");
                        }
                    }
                }
            }
            Err(e) => self.say("The GIF did not come", &e),
        }
    }
}
