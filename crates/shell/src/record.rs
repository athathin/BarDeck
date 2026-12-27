//! Films of the screen: starting, stopping, and what becomes of them.
use crate::app::App;
use crate::jobs::Msg;
use crate::views::topic;
use bardeck_core::stash::{Picture, StashKind};
use bardeck_platform::record::{self, Event, Wish};
use bardeck_platform::{notify::Note, util};
use std::time::{Duration, Instant};

impl App {
    /// Let the user draw a box and record what is in it; or stop, if that is what it does already.
    pub fn record(&mut self, gif: bool) {
        if self.st.recording.is_some() {
            return record::stop();
        }
        if !self.st.cfg.record.on || self.run.hands_off {
            return;
        }
        // Our own panel should not be in the picture.
        let wait = if self.shown.panel.is_some() || self.shown.menu.is_some() { 350 } else { 0 };
        self.close(false);
        let name = format!("Recording {}", bardeck_core::date::stamp(util::local_now()));
        record::start(Duration::from_millis(wait), Wish { gif, sound: self.st.cfg.record.sound, name }, self.link.post(Msg::Record));
    }
    pub fn recorded(&mut self, e: Event) {
        self.st.recording = (e == Event::Began).then(Instant::now);
        self.dirty |= topic::PILL;
        match e {
            Event::Began | Event::Dropped => {}
            Event::Failed(e) => self.say("The recording did not work", &e),
            Event::Done(path, w, h, small) => {
                let bytes = path.metadata().map_or(0, |m| m.len());
                let path = path.to_string_lossy().into_owned();
                let offered = self.st.cfg.feeds.clipboard && {
                    self.keep_as(StashKind::Files(vec![path.clone()]), Some(Picture { w, h, bytes, shot: false }));
                    self.st.stash.items.first().map(|i| i.id).zip(small).is_some_and(|(id, p)| self.offer(id, p))
                };
                if !offered {
                    let n = Note {
                        app: bardeck_core::APP.into(),
                        title: "Recording saved".into(),
                        body: "Click to watch it. It is in Videos, Recordings".into(),
                        at: util::now(),
                        link: Some(path),
                        ..Default::default()
                    };
                    self.tell(n);
                }
            }
        }
        if self.game {
            self.take_keys();
        }
    }
}
