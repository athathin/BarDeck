//! Win+H: what is said goes to where the user is writing. The panel never takes the keyboard.
use crate::app::App;
use crate::jobs::Msg;
use crate::state::*;
use crate::views::topic;
use bardeck_platform::speech::{self, Heard};
use bardeck_platform::{keys, language, util, wins};
use std::sync::Arc;
use std::time::Duration;

impl App {
    pub fn listen(&mut self) {
        let n = self.st.voice.n + 1;
        self.st.voice = Voice { n, ..Default::default() };
        self.voice = None;
        self.dirty |= topic::VOICE;
        if self.run.hands_off {
            return;
        }
        // The language of the keyboard is most likely the one that is spoken.
        let front = wins::foreground();
        let tag = language::of(front).map(language::tag).unwrap_or_else(|| "en-US".into());
        let link = std::sync::Mutex::new(self.link.clone());
        self.voice = Some(speech::listen(tag, Arc::new(move |h| link.lock().unwrap().send(Msg::Voice(n, h)))));
    }
    /// The button with the microphone.
    pub fn listen_or_not(&mut self) {
        if self.voice.take().is_none() {
            self.listen();
        }
    }
    pub fn heard(&mut self, n: u32, h: Heard) {
        // The last words of one that was stopped still count, if nothing new has begun.
        if n != self.st.voice.n {
            return;
        }
        let v = &mut self.st.voice;
        match h {
            Heard::Ready(l) => v.language = Some(l),
            Heard::Guess(t) => v.guess = t,
            Heard::Text(t) => {
                v.guess.clear();
                v.said = t.clone();
                self.write_here(format!("{} ", t.trim()));
            }
            Heard::End(e) => {
                v.guess.clear();
                v.end = Some(e);
                self.voice = None;
            }
        }
        self.dirty |= topic::VOICE;
    }
    /// Type it into the window in front.
    fn write_here(&mut self, text: String) {
        let front = wins::foreground();
        let to = if self.screens.iter().any(|s| s.input == front) { 0 } else { front };
        match self.reaches(to) {
            Some(to) => self.write_to(to, text, false),
            None => {
                self.copy(text.trim());
                self.say("Copied", "That window cannot be written in. Ctrl+V puts it elsewhere");
            }
        }
    }
    /// What Windows has for it knows more languages.
    pub fn windows_voice(&mut self) {
        self.close(true);
        if !self.run.hands_off {
            util::thread("voice", || {
                std::thread::sleep(Duration::from_millis(150));
                keys::windows_voice();
            });
        }
    }
}
