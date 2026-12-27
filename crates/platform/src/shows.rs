//! The name and the picture of what plays on Netflix. Its number is in the address bar of the browser, the rest on the
//! public page with that number, which is asked for without any account.
use crate::image::{self, Pixels};
use crate::media::Cmd;
use crate::{util, web};
use bardeck_core::shows;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Title, artist and cover.
pub type Song = (String, String, Option<Arc<Pixels>>);

#[derive(Default)]
struct Known {
    show: Option<(u64, Song)>,
    /// How long that is, to notice when the next one begins: its name for Windows is the same.
    length: f64,
    sure: bool,
    busy: bool,
    tried: Option<Instant>,
}
/// Whom to ask.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ask {
    pub netflix: bool,
    /// TVmaze, for the names of episodes that the page of Netflix leaves out.
    pub list: bool,
}
pub struct Shows {
    ask: Ask,
    tx: Sender<Cmd>,
    known: Arc<Mutex<Known>>,
}

/// The address bar is away while a film fills the screen. So look a few times, and then again when something happens.
const TRIES: u32 = 6;
const PAUSE: Duration = Duration::from_secs(10);
const AGAIN: Duration = Duration::from_secs(5);

fn lock(k: &Mutex<Known>) -> MutexGuard<'_, Known> {
    k.lock().unwrap_or_else(|e| e.into_inner())
}

impl Shows {
    pub fn new(tx: Sender<Cmd>, ask: Ask) -> Shows {
        Shows { ask, tx, known: Default::default() }
    }
    pub fn switch(&mut self, ask: Ask) {
        self.ask = ask;
        self.forget();
    }
    /// Nothing plays any more. Who is still looking notices that nobody waits for it.
    pub fn forget(&mut self) {
        self.known = Default::default();
    }
    /// What to show for a song that takes so many seconds. What is not known yet comes later, with `Cmd::Changed`.
    pub fn dress(&self, song: &Song, length: f64) -> Song {
        if !self.ask.netflix || !shows::is_netflix(&song.0) {
            return song.clone();
        }
        let mut k = lock(&self.known);
        let other = (k.length - length).abs() > 1.0;
        if !k.busy && (other || !k.sure && k.tried.is_none_or(|t| t.elapsed() > AGAIN)) {
            (k.length, k.sure, k.busy) = (length, false, true);
            let (known, tx, list) = (self.known.clone(), self.tx.clone(), self.ask.list);
            util::thread("shows", move || {
                look(&known, list);
                let mut k = lock(&known);
                (k.busy, k.tried) = (false, Some(Instant::now()));
                drop(k);
                let _ = tx.send(Cmd::Changed);
            });
        }
        k.show.as_ref().map_or_else(|| ("Netflix".into(), String::new(), None), |s| s.1.clone())
    }
}

fn look(known: &Arc<Mutex<Known>>, list: bool) {
    for i in 0..TRIES {
        if i > 0 {
            std::thread::sleep(PAUSE);
        }
        if Arc::strong_count(known) == 1 {
            return;
        }
        let Some(n) = playing() else { continue };
        if lock(known).show.as_ref().is_none_or(|s| s.0 != n) {
            let Some(song) = ask(n, list) else { return };
            lock(known).show = Some((n, song));
        }
        lock(known).sure = true;
        return;
    }
}
fn ask(number: u64, list: bool) -> Option<Song> {
    let mut s = shows::read(&web::get(&shows::page(number)).ok()?, number)?;
    if let Some(l) = s.later.as_ref().filter(|_| list) {
        if let Some(name) = web::get(&shows::list(&s.title)).ok().and_then(|t| shows::name(&t, l)) {
            s.episode = name;
        }
    }
    let cover = web::fetch(&s.image).ok().and_then(|b| image::decode(&b, 400).ok()).map(Arc::new);
    Some((s.title, if s.episode.is_empty() { "Netflix".into() } else { s.episode }, cover))
}

/// The number in the address bar of the window that shows Netflix.
fn playing() -> Option<u64> {
    unsafe {
        let ui: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
        let field = ui.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(UIA_EditControlTypeId.0)).ok()?;
        let mut last = None;
        while let Ok(h) = FindWindowExW(None, last, None, None) {
            last = Some(h);
            let mut b = [0u16; 512];
            let n = GetWindowTextW(h, &mut b) as usize;
            if !IsWindowVisible(h).as_bool() || !String::from_utf16_lossy(&b[..n]).contains("Netflix") {
                continue;
            }
            // The first field of the window. Looking no further leaves the page itself alone.
            let address =
                || -> Result<BSTR> { ui.ElementFromHandle(h)?.FindFirst(TreeScope_Descendants, &field)?.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)?.CurrentValue() };
            if let Some(n) = address().ok().and_then(|a| shows::number(&a.to_string())) {
                return Some(n);
            }
        }
        None
    }
}
