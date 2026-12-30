//! The keys the shell answers instead of Windows. The hook has a thread to itself: whatever the
//! rest of the program does, typing stays immediate.
use crate::Post;
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicU64, Ordering::Relaxed};
use windows::Win32::Foundation::*;
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Key {
    /// The Windows key on its own.
    Win,
    /// The Windows key went down over this window, which runs as administrator, and the keyboard is ours now.
    Over(isize),
    /// Win+1…9, counted from 0; with Shift: a new window.
    App(usize, bool),
    /// Win+Ctrl+1…9: the window of that app used last.
    Last(usize),
    /// Win+T: go along the apps on the bar.
    Bar,
    Quick,
    /// Win+N: the notifications.
    Notifications,
    Tray,
    Search,
    /// Win+X: the tools of Windows.
    Tools,
    /// Win+V: what was copied.
    Clips,
    /// Win+K: wireless screens.
    Cast,
    /// Win+P: what a second screen shows.
    Project,
    /// Win+R: run a command.
    Run,
    /// Win+W, and Win+Alt+D: the home panel, with its calendar.
    Home,
    Calendar,
    /// Win+. and Win+;: emoji and signs.
    Emoji,
    /// Win+Space: the next language of the keyboard; with Shift the one before.
    Language(bool),
    /// Win+Ctrl+V: the volume of each app, and where the sound goes.
    Sound,
    /// Win+Shift+T: read text from the screen.
    Text,
    /// Win+Shift+S: take a screenshot.
    Snip,
    /// Win+Z: put the window into a part of the screen.
    Snap,
    /// Win+G: what one wants to have at hand while playing.
    Game,
    /// Win+H: write what is said.
    Voice,
    /// Win+E: the files.
    Files,
    /// Win+Shift+R: record the screen, or stop.
    Record,
    /// Win+Shift+C: pick a colour.
    Colour,
    /// Alt+Tab pressed; true goes backwards.
    Switch(bool),
    /// Win+Tab: all windows, and they stay until one is chosen.
    Overview,
    /// Alt released: go to the chosen window.
    SwitchDone,
    /// A key pressed while the switcher is open.
    SwitchKey(u16),
    VolumeUp,
    VolumeDown,
    Mute,
    /// A shortcut that belongs to Windows, but Windows did not get to see it. With Shift?
    Native(u16, bool),
}

/// Only Win on its own, as in games: its combinations stay with Windows.
pub static WIN_ONLY: AtomicBool = AtomicBool::new(false);
pub static WIN: AtomicBool = AtomicBool::new(false);
pub static ALT_TAB: AtomicBool = AtomicBool::new(false);
pub static VOLUME: AtomicBool = AtomicBool::new(false);
pub static CLIPS: AtomicBool = AtomicBool::new(false);
pub static EMOJI: AtomicBool = AtomicBool::new(false);
pub static NOTES: AtomicBool = AtomicBool::new(false);
pub static TEXT: AtomicBool = AtomicBool::new(false);
pub static RECORD: AtomicBool = AtomicBool::new(false);
pub static SNIP: AtomicBool = AtomicBool::new(false);
pub static SNAP: AtomicBool = AtomicBool::new(false);
pub static GAME: AtomicBool = AtomicBool::new(false);
pub static VOICE: AtomicBool = AtomicBool::new(false);
pub static FILES: AtomicBool = AtomicBool::new(false);
pub static COLOUR: AtomicBool = AtomicBool::new(false);
/// Set by the shell while the window switcher is open.
pub static SWITCHING: AtomicBool = AtomicBool::new(false);
/// Our window that can take the keyboard.
pub static INPUT: AtomicIsize = AtomicIsize::new(0);
/// The window it was taken from while Win is held, or 0.
static OVER: AtomicIsize = AtomicIsize::new(0);
static THREAD: AtomicU32 = AtomicU32::new(0);
/// When keys for a screenshot were pressed last, in milliseconds since the start of Windows; 0 for never.
static SNIPPED: AtomicU64 = AtomicU64::new(0);

/// Seconds since keys for a screenshot were pressed: Print Screen or Win+Shift+S.
pub fn since_snip() -> Option<u64> {
    let t = SNIPPED.load(Relaxed);
    (t != 0).then(|| unsafe { GetTickCount64() }.saturating_sub(t) / 1000)
}

/// What to do with one key event. No system calls, so it can be tested.
#[derive(Debug)]
struct Machine {
    win: bool,
    /// By a finger, not by a program.
    by_hand: bool,
    /// Windows itself has seen a Win key held during this press.
    win_async: bool,
    /// Hardware timestamp when `win` became true.
    win_at: u32,
    /// Something else was pressed while Win was down, and Windows saw it.
    used: bool,
    /// Something was pressed and we kept it, so Windows thinks Win was pressed alone.
    kept: bool,
    /// Ctrl, Alt or Shift was held too, as at the beginning of a shortcut. Then letting go of Win does not mean Start.
    with: bool,
    alt: bool,
    shift: bool,
    alt_kept: bool,
    /// Windows does not know that Win is down, see `On::deaf`.
    hidden: bool,
    down: [bool; 256],
    /// Keys whose press never got to Windows.
    eaten: [bool; 256],
}
impl Default for Machine {
    fn default() -> Self {
        Self {
            win: false,
            by_hand: false,
            win_async: false,
            win_at: 0,
            used: false,
            kept: false,
            with: false,
            alt: false,
            shift: false,
            alt_kept: false,
            hidden: false,
            down: [false; 256],
            eaten: [false; 256],
        }
    }
}
#[derive(Debug, PartialEq, Default)]
struct Verdict {
    swallow: bool,
    /// Slip a meaningless key in, so that releasing Win or Alt does not count as pressing it alone.
    mask: bool,
    key: Option<Key>,
}
struct On {
    win_only: bool,
    win: bool,
    alt_tab: bool,
    volume: bool,
    clips: bool,
    emoji: bool,
    /// There are several, and we can go through them.
    languages: bool,
    notes: bool,
    text: bool,
    record: bool,
    snip: bool,
    snap: bool,
    game: bool,
    voice: bool,
    files: bool,
    colour: bool,
    switching: bool,
    /// Windows refuses the keys we would slip in. Some games see to that, even while they are minimised. Then the only
    /// way to keep its Start menu closed is not to tell it about Win at all.
    deaf: bool,
}

/// The modifiers as Windows sees them.
#[derive(Clone, Copy)]
struct Held {
    win: bool,
    alt: bool,
    shift: bool,
    ctrl: bool,
}

impl Machine {
    /// Some releases never arrive: after Win+L they go to the lock screen, and a program
    /// running as administrator keeps its keys to itself. Without this the letters typed next
    /// would be taken for shortcuts.
    fn agree(&mut self, vk: u16, h: Held, now: u32) {
        let win = matches!(VIRTUAL_KEY(vk), VK_LWIN | VK_RWIN);
        if matches!(VIRTUAL_KEY(vk), VK_LMENU | VK_RMENU | VK_MENU | VK_LSHIFT | VK_RSHIFT | VK_SHIFT | VK_LCONTROL | VK_RCONTROL) {
            // These change with this very event.
            return;
        }
        if self.win && !win && self.hidden {
            // Windows is no help here. Long after the last key it was let go of where we could not see it.
            if now.wrapping_sub(self.win_at) >= 5000 {
                (self.win, self.used, self.hidden) = (false, true, false);
                self.down[VK_LWIN.0 as usize] = false;
                self.down[VK_RWIN.0 as usize] = false;
            }
        } else if self.win && !win {
            if h.win {
                self.win_async = true;
            } else if self.win_async || self.used || now.wrapping_sub(self.win_at) >= 2000 {
                self.used = true;
                self.win = false;
                self.win_async = false;
                self.down[VK_LWIN.0 as usize] = false;
                self.down[VK_RWIN.0 as usize] = false;
            }
        }
        self.alt &= h.alt;
        self.shift &= h.shift;
        if !h.ctrl {
            self.down[VK_LCONTROL.0 as usize] = false;
            self.down[VK_RCONTROL.0 as usize] = false;
        }
    }
    /// A release has to go where the press went. If Windows saw one and not the other, the key
    /// would stay down for every program.
    fn step(&mut self, vk: u16, down: bool, on: &On, now: u32, injected: bool) -> Verdict {
        let i = vk as usize & 255;
        if matches!(VIRTUAL_KEY(vk), VK_LWIN | VK_RWIN) {
            // Whoever keeps Win back for a moment sends it again while the finger is still on it. Without a finger on it,
            // it is a press like any other: from a remote desktop, or the button of a mouse.
            if injected && (self.win && self.by_hand || !down && !self.down[i]) {
                return Verdict::default();
            }
            if down && !self.win {
                self.by_hand = !injected;
            }
        }
        let was = std::mem::replace(&mut self.down[i], down);
        let mut out = self.decide(vk, down, was, on, now);
        if !down {
            out.swallow = std::mem::take(&mut self.eaten[i]);
        } else if !out.swallow {
            self.eaten[i] = false;
        } else if !was {
            self.eaten[i] = true;
        }
        out
    }
    fn decide(&mut self, vk: u16, down: bool, was: bool, on: &On, now: u32) -> Verdict {
        let v = VIRTUAL_KEY(vk);
        let mut out = Verdict::default();
        match v {
            VK_LWIN | VK_RWIN => {
                if down {
                    if !was && !self.win {
                        let with = self.alt || self.shift || self.down[VK_LCONTROL.0 as usize] || self.down[VK_RCONTROL.0 as usize];
                        (self.win, self.win_async, self.used, self.with, self.kept, self.win_at) = (true, false, false, with, false, now);
                        self.hidden = on.deaf && (on.win || on.win_only);
                    }
                    if self.hidden {
                        self.win_at = now;
                        out.swallow = true;
                    }
                } else if !self.down[VK_LWIN.0 as usize] && !self.down[VK_RWIN.0 as usize] {
                    self.win_async = false;
                    let active = std::mem::replace(&mut self.win, false);
                    if active && !self.used && (on.win || on.win_only || self.kept) {
                        // Again, for those who hold Win back and give it to Windows only after the other key.
                        out.mask = true;
                        if !self.kept && !self.with {
                            out.key = Some(Key::Win);
                        }
                    }
                }
                return out;
            }
            VK_LMENU | VK_RMENU | VK_MENU => {
                if !down {
                    if on.switching {
                        out.key = Some(Key::SwitchDone);
                    }
                    out.mask = std::mem::take(&mut self.alt_kept);
                }
                self.alt = down;
                if self.win {
                    self.used = true;
                }
                return out;
            }
            VK_LSHIFT | VK_RSHIFT | VK_SHIFT => {
                self.shift = down;
                self.with |= self.win && down;
                return out;
            }
            VK_LCONTROL | VK_RCONTROL | VK_CONTROL => {
                self.used |= self.win && down;
                return out;
            }
            _ => {}
        }
        // Together with another key they can be the shortcut of a program, and Windows takes them for the volume if nobody does.
        let plain = !self.win && !self.alt && !self.shift && !self.down[VK_LCONTROL.0 as usize] && !self.down[VK_RCONTROL.0 as usize];
        if on.volume && plain {
            let k = match v {
                VK_VOLUME_UP => Some(Key::VolumeUp),
                VK_VOLUME_DOWN => Some(Key::VolumeDown),
                VK_VOLUME_MUTE => Some(Key::Mute),
                _ => None,
            };
            if let Some(k) = k {
                return Verdict { swallow: true, mask: false, key: (down && !(was && k == Key::Mute)).then_some(k) };
            }
        }
        if v == VK_TAB && self.alt && !self.win && on.alt_tab {
            // With Ctrl it stays open after the keys were let go.
            if !on.switching && (self.down[VK_LCONTROL.0 as usize] || self.down[VK_RCONTROL.0 as usize]) {
                self.alt_kept = true;
                return Verdict { swallow: true, mask: false, key: (down && !was).then_some(Key::Overview) };
            }
            self.alt_kept = true;
            return Verdict { swallow: true, mask: false, key: down.then_some(Key::Switch(self.shift)) };
        }
        // Ctrl+Esc is the standard Windows fallback for Start; Ctrl+Shift+Esc stays Task Manager.
        if on.win && v == VK_ESCAPE && !self.win && !self.alt && !self.shift && (self.down[VK_LCONTROL.0 as usize] || self.down[VK_RCONTROL.0 as usize]) {
            return Verdict { swallow: true, mask: false, key: (down && !was).then_some(Key::Win) };
        }
        if on.switching && self.alt {
            self.alt_kept = true;
            return Verdict { swallow: true, mask: false, key: down.then_some(Key::SwitchKey(vk)) };
        }
        if self.win {
            let ctrl = self.down[VK_LCONTROL.0 as usize] || self.down[VK_RCONTROL.0 as usize];
            if !self.alt && ctrl && !self.shift && v == VK_V && on.win {
                self.kept = true;
                return Verdict { swallow: true, mask: down && !was, key: (down && !was).then_some(Key::Sound) };
            }
            if !self.alt && ctrl && !self.shift && on.win {
                if let 0x31..=0x39 = vk {
                    self.kept = true;
                    return Verdict { swallow: true, mask: down && !was, key: (down && !was).then_some(Key::Last(vk as usize - 0x31)) };
                }
            }
            if self.alt && !ctrl && !self.shift && v == VK_D && on.win {
                (self.kept, self.alt_kept) = (true, true);
                return Verdict { swallow: true, mask: down && !was, key: (down && !was).then_some(Key::Calendar) };
            }
            if !self.alt && !ctrl {
                let k = match vk {
                    // The full stop, and the key next to L.
                    0xBE | 0xBA if on.emoji && !self.shift => Some(Key::Emoji),
                    0x56 if on.clips && !self.shift => Some(Key::Clips),
                    0x54 if on.text && self.shift => Some(Key::Text),
                    0x52 if on.record && self.shift => Some(Key::Record),
                    0x43 if on.colour && self.shift => Some(Key::Colour),
                    0x53 if on.snip && self.shift => Some(Key::Snip),
                    0x5A if on.snap && !self.shift => Some(Key::Snap),
                    0x47 if on.game && !self.shift => Some(Key::Game),
                    0x45 if on.files && !self.shift => Some(Key::Files),
                    0x48 if on.voice && !self.shift => Some(Key::Voice),
                    0x09 if on.alt_tab && !self.shift => Some(Key::Overview),
                    _ if !on.win => None,
                    0x31..=0x39 => Some(Key::App(vk as usize - 0x31, self.shift)),
                    0x41 if !self.shift => Some(Key::Quick),
                    0x42 if !self.shift => Some(Key::Tray),
                    0x54 if !self.shift => Some(Key::Bar),
                    0x4B if !self.shift => Some(Key::Cast),
                    0x50 if !self.shift => Some(Key::Project),
                    0x52 if !self.shift => Some(Key::Run),
                    0x57 if !self.shift => Some(Key::Home),
                    // Also its release: that one must not get to Windows alone.
                    0x20 if on.languages || self.eaten[0x20] => Some(Key::Language(self.shift)),
                    0x4E if on.notes && !self.shift => Some(Key::Notifications),
                    0x58 if !self.shift => Some(Key::Tools),
                    0x53 | 0x51 if !self.shift => Some(Key::Search),
                    _ => None,
                };
                if let Some(k) = k {
                    self.kept = true;
                    // At once: under load the release of Win may get to Windows without us.
                    return Verdict { swallow: true, mask: down && !was, key: (down && !was).then_some(k) };
                }
            }
            if down {
                self.used = true;
            }
            if self.hidden {
                self.win_at = now;
                if !self.alt && !ctrl && native(v, self.shift) {
                    return Verdict { swallow: true, mask: false, key: (down && !was).then_some(Key::Native(vk, self.shift)) };
                }
            }
        }
        out
    }
}

/// The shortcuts of Windows that the shell can carry out by itself.
fn native(v: VIRTUAL_KEY, shift: bool) -> bool {
    if shift {
        v == VK_S
    } else {
        matches!(v, VK_D | VK_E | VK_G | VK_I | VK_L | VK_M | VK_P | VK_R | VK_UP | VK_DOWN)
    }
}

thread_local! {
    static STATE: RefCell<(Machine, Option<Post<Key>>)> = RefCell::new((Machine::default(), None));
}

const OURS: usize = 0x534d_4f4f;

fn held_down(v: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(v.0 as i32) < 0 }
}
/// False if Windows did not take it.
fn mask_key() -> bool {
    const NOTHING: VIRTUAL_KEY = VIRTUAL_KEY(0xE8);
    unsafe { SendInput(&[press(NOTHING, false), press(NOTHING, true)], size_of::<INPUT>() as i32) == 2 }
}

fn press(v: VIRTUAL_KEY, up: bool) -> INPUT {
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: v, dwFlags: if up { KEYEVENTF_KEYUP } else { Default::default() }, dwExtraInfo: OURS, ..Default::default() } } }
}
/// Press Esc for the user.
pub fn escape() {
    unsafe {
        SendInput(&[press(VK_ESCAPE, false), press(VK_ESCAPE, true)], size_of::<INPUT>() as i32);
    }
}
/// Press Ctrl+V for the user.
pub fn paste() {
    unsafe {
        SendInput(&[press(VK_CONTROL, false), press(VK_V, false), press(VK_V, true), press(VK_CONTROL, true)], size_of::<INPUT>() as i32);
    }
}
/// Press Win+H for the user, so that Windows sees it: its own voice typing.
pub fn windows_voice() {
    unsafe {
        SendInput(&[press(VK_LWIN, false), press(VK_H, false), press(VK_H, true), press(VK_LWIN, true)], size_of::<INPUT>() as i32);
    }
}
/// Type this for the user, whatever language the keyboard has.
pub fn write(s: &str) {
    let one = |unit: u16, up: bool| {
        let flags = if up { KEYEVENTF_UNICODE | KEYEVENTF_KEYUP } else { KEYEVENTF_UNICODE };
        INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wScan: unit, dwFlags: flags, dwExtraInfo: OURS, ..Default::default() } } }
    };
    let all: Vec<INPUT> = s.encode_utf16().flat_map(|u| [one(u, false), one(u, true)]).collect();
    unsafe {
        SendInput(&all, size_of::<INPUT>() as i32);
    }
}
/// Is something held down that would turn Ctrl+V into something else, or Enter, which would repeat?
pub fn busy() -> bool {
    [VK_LWIN, VK_RWIN, VK_SHIFT, VK_CONTROL, VK_MENU, VK_RETURN, VK_V].iter().any(|k| unsafe { GetAsyncKeyState(k.0 as i32) } < 0)
}

unsafe extern "system" fn hook(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if code == HC_ACTION as i32 {
            let k = &*(l.0 as *const KBDLLHOOKSTRUCT);
            if k.dwExtraInfo != OURS {
                let down = matches!(w.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
                let injected = k.flags.contains(LLKHF_INJECTED);
                let on = On {
                    win_only: WIN_ONLY.load(Relaxed),
                    win: WIN.load(Relaxed),
                    alt_tab: ALT_TAB.load(Relaxed),
                    volume: VOLUME.load(Relaxed),
                    clips: CLIPS.load(Relaxed),
                    emoji: EMOJI.load(Relaxed),
                    languages: down && k.vkCode as u16 == VK_SPACE.0 && (held_down(VK_LWIN) || held_down(VK_RWIN)) && crate::language::ours(),
                    notes: NOTES.load(Relaxed),
                    text: TEXT.load(Relaxed),
                    record: RECORD.load(Relaxed),
                    snip: SNIP.load(Relaxed),
                    snap: SNAP.load(Relaxed),
                    game: GAME.load(Relaxed),
                    voice: VOICE.load(Relaxed),
                    files: FILES.load(Relaxed),
                    colour: COLOUR.load(Relaxed),
                    switching: SWITCHING.load(Relaxed),
                    // Tried out before it matters: once Windows has seen Win it is too late.
                    deaf: down && matches!(VIRTUAL_KEY(k.vkCode as u16), VK_LWIN | VK_RWIN) && !mask_key(),
                };
                let v = STATE.with_borrow_mut(|(m, post)| {
                    let held = held_down;
                    let v = VIRTUAL_KEY(k.vkCode as u16);
                    if v == VK_SNAPSHOT || down && v == VK_S && held(VK_SHIFT) && (held(VK_LWIN) || held(VK_RWIN)) {
                        SNIPPED.store(GetTickCount64(), Relaxed);
                    }
                    m.agree(k.vkCode as u16, Held { win: held(VK_LWIN) || held(VK_RWIN), alt: held(VK_MENU), shift: held(VK_SHIFT), ctrl: held(VK_CONTROL) }, k.time);
                    if on.switching && !m.alt && !held(VK_MENU) {
                        // Alt was released where we could not see it.
                        SWITCHING.store(false, Relaxed);
                        if let Some(p) = post.as_ref() {
                            p(Key::SwitchDone);
                        }
                    }
                    let v = m.step(k.vkCode as u16, down, &on, k.time, injected);
                    if v.key == Some(Key::Native(VK_S.0, true)) {
                        SNIPPED.store(GetTickCount64(), Relaxed);
                    }
                    // Before anybody hears of the key: what it does may bring a program to the front that runs as
                    // administrator, and then nothing can be slipped in any more. For the same reason a shortcut of
                    // ours that is only half over is masked at once.
                    if v.mask || v.swallow && v.key.is_some() && (m.win || m.alt) {
                        mask_key();
                    }
                    if let (Some(key), Some(p)) = (v.key, post.as_ref()) {
                        // Before the shell gets to it, so the next key already goes to the switcher.
                        if matches!(key, Key::Switch(_)) {
                            SWITCHING.store(true, Relaxed);
                        }
                        p(key);
                    }
                    v
                });
                hand_back(VIRTUAL_KEY(k.vkCode as u16), down, v.swallow);
                if v.swallow {
                    return LRESULT(1);
                }
            }
        }
        CallNextHookEx(None, code, w, l)
    }
}

/// Over a program that runs as administrator the hook hears nothing, but a registered key is reported everywhere. When it
/// is Win, take the keyboard: the hook then hears it being let go, and Windows does not open its own Start.
fn win_down() {
    let front = crate::wins::foreground();
    let ours = INPUT.load(Relaxed);
    if !WIN.load(Relaxed) {
        return;
    }
    if ours == 0 || front == 0 || front == ours || !crate::wins::elevated(crate::wins::pid(crate::util::hwnd(front))) {
        // Now, not when it is let go: by then a program that runs as administrator may be in front again.
        mask_key();
        return;
    }
    // Whoever is told of a registered key may come to the front.
    if unsafe { SetForegroundWindow(crate::util::hwnd(ours)) }.as_bool() {
        mask_key();
        OVER.store(front, Relaxed);
        STATE.with_borrow_mut(|(m, post)| {
            (m.win, m.by_hand, m.win_async, m.win_at) = (true, true, true, unsafe { GetTickCount64() } as u32);
            (m.used, m.kept, m.with, m.hidden) = (false, false, false, false);
            if let Some(p) = post {
                p(Key::Over(front));
            }
        });
    }
}
/// Win+Left and the like are about the window that was in front, so it has to be there again before Windows acts.
fn hand_back(v: VIRTUAL_KEY, down: bool, swallowed: bool) {
    if OVER.load(Relaxed) == 0 {
        return;
    }
    if matches!(v, VK_LWIN | VK_RWIN) {
        if !down {
            OVER.store(0, Relaxed);
        }
    } else if down && !swallowed && !matches!(v, VK_LSHIFT | VK_RSHIFT | VK_SHIFT | VK_LCONTROL | VK_RCONTROL | VK_CONTROL | VK_LMENU | VK_RMENU | VK_MENU) {
        let over = OVER.swap(0, Relaxed);
        unsafe {
            let _ = SetForegroundWindow(crate::util::hwnd(over));
        }
    }
}
/// Only while the Windows key is wanted.
fn register(on: bool) {
    for (n, k) in [(1, VK_LWIN), (2, VK_RWIN)] {
        unsafe {
            let _ = UnregisterHotKey(None, n);
            if on {
                let _ = RegisterHotKey(None, n, MOD_WIN | MOD_NOREPEAT, k.0 as u32);
            }
        }
    }
}

/// Install the hook. If it is already there, only look again at what is wanted.
pub fn start(post: Post<Key>) {
    let running = THREAD.load(Relaxed);
    if running != 0 {
        unsafe {
            let _ = PostThreadMessageW(running, WM_APP, WPARAM(0), LPARAM(0));
        }
        return;
    }
    let (tx, rx) = std::sync::mpsc::channel();
    crate::util::thread("keys", move || unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
        STATE.set((Machine::default(), Some(post)));
        let h = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), None, 0);
        THREAD.store(GetCurrentThreadId(), Relaxed);
        let _ = tx.send(());
        register(WIN.load(Relaxed));
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            match m.message {
                WM_HOTKEY => win_down(),
                WM_APP => register(WIN.load(Relaxed)),
                _ => {}
            }
        }
        register(false);
        if let Ok(h) = h {
            let _ = UnhookWindowsHookEx(h);
        }
        THREAD.store(0, Relaxed);
    });
    let _ = rx.recv_timeout(std::time::Duration::from_secs(2));
}
/// Remove the hook entirely.
pub fn stop() {
    let t = THREAD.load(Relaxed);
    if t != 0 {
        unsafe {
            let _ = PostThreadMessageW(t, WM_QUIT, WPARAM(0), LPARAM(0));
        }
        for _ in 0..50 {
            if THREAD.load(Relaxed) == 0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        SWITCHING.store(false, Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const ALL: On = On {
        win_only: false,
        win: true,
        alt_tab: true,
        volume: true,
        clips: true,
        emoji: true,
        languages: true,
        notes: true,
        text: true,
        record: true,
        snip: true,
        snap: true,
        game: true,
        voice: true,
        // As long as there is no FileDeck.
        files: false,
        colour: true,
        switching: false,
        deaf: false,
    };
    fn run(m: &mut Machine, on: &On, keys: &[(u16, bool)]) -> Vec<Verdict> {
        keys.iter().map(|k| m.step(k.0, k.1, on, 0, false)).collect()
    }
    const OFF: On = On {
        win_only: false,
        win: false,
        alt_tab: false,
        volume: false,
        clips: false,
        emoji: false,
        languages: false,
        notes: false,
        text: false,
        record: false,
        snip: false,
        snap: false,
        game: false,
        voice: false,
        files: false,
        colour: false,
        switching: false,
        deaf: false,
    };
    const LWIN: u16 = VK_LWIN.0;
    const ALT: u16 = VK_LMENU.0;
    const TAB: u16 = VK_TAB.0;

    #[test]
    fn text_is_read_only_with_shift_and_only_when_wanted() {
        const T: u16 = 0x54;
        let keys = [(LWIN, true), (VK_LSHIFT.0, true), (T, true), (T, false), (VK_LSHIFT.0, false), (LWIN, false)];
        let v = run(&mut Machine::default(), &On { win: false, ..ALL }, &keys);
        assert_eq!((v[2].key, v[2].swallow, v[3].swallow, v[5].mask), (Some(Key::Text), true, true, true));
        for (on, keys) in [(On { text: false, ..ALL }, &keys[..]), (On { win: false, ..ALL }, &[(LWIN, true), (T, true), (T, false)])] {
            assert!(run(&mut Machine::default(), &on, keys).iter().all(|v| v.key.is_none() && !v.swallow));
        }
    }
    #[test]
    fn along_the_bar_and_back_to_a_window() {
        let v = run(&mut Machine::default(), &ALL, &[(LWIN, true), (0x54, true), (0x54, false), (LWIN, false)]);
        assert_eq!((v[1].key, v[3].key), (Some(Key::Bar), None));
        const CTRL: u16 = VK_LCONTROL.0;
        let keys = [(LWIN, true), (CTRL, true), (0x32, true), (0x32, false), (CTRL, false), (LWIN, false)];
        let v = run(&mut Machine::default(), &ALL, &keys);
        assert_eq!(v[2], Verdict { swallow: true, mask: true, key: Some(Key::Last(1)) });
        assert_eq!((v[3].swallow, v[5].key), (true, None));
        assert!(run(&mut Machine::default(), &On { win: false, ..ALL }, &keys).iter().all(|v| v.key.is_none() && !v.swallow));
        // Desktops stay with Windows.
        let v = run(&mut Machine::default(), &ALL, &[(LWIN, true), (CTRL, true), (0x44, true), (0x44, false), (CTRL, false), (LWIN, false)]);
        assert!(v.iter().all(|v| v.key.is_none() && !v.swallow));
    }
    #[test]
    fn recording_and_colours_only_when_wanted() {
        for (key, want) in [(0x52, Key::Record), (0x43, Key::Colour)] {
            let keys = [(LWIN, true), (VK_LSHIFT.0, true), (key, true), (key, false), (VK_LSHIFT.0, false), (LWIN, false)];
            assert_eq!(run(&mut Machine::default(), &On { win: false, ..ALL }, &keys)[2].key, Some(want));
            for (on, keys) in [(On { record: false, colour: false, ..ALL }, &keys[..]), (On { win: false, ..ALL }, &[(LWIN, true), (key, true), (key, false)])] {
                assert!(run(&mut Machine::default(), &on, keys).iter().all(|v| v.key.is_none() && !v.swallow));
            }
        }
    }
    #[test]
    fn win_alone_opens_start_and_hides_it_from_windows() {
        let v = run(&mut Machine::default(), &ALL, &[(LWIN, true), (LWIN, true), (LWIN, false)]);
        assert_eq!(v[2], Verdict { swallow: false, mask: true, key: Some(Key::Win) });
        assert!(v.iter().all(|v| !v.swallow));
    }
    #[test]
    fn pictures_zones_games_and_speech_each_have_a_switch() {
        let plain = |vk| vec![(LWIN, true), (vk, true), (vk, false), (LWIN, false)];
        let snip = vec![(LWIN, true), (VK_LSHIFT.0, true), (0x53, true), (0x53, false), (VK_LSHIFT.0, false), (LWIN, false)];
        // Without Win as a whole, too: in a game nothing else is taken.
        let one = [On { snip: true, ..OFF }, On { snap: true, ..OFF }, On { game: true, win_only: true, ..OFF }, On { voice: true, ..OFF }, On { files: true, ..OFF }];
        for (on, (keys, key)) in one.iter().zip([(snip, Key::Snip), (plain(0x5A), Key::Snap), (plain(0x47), Key::Game), (plain(0x48), Key::Voice), (plain(0x45), Key::Files)]) {
            for on in [on, &On { files: true, ..ALL }] {
                let v = run(&mut Machine::default(), on, &keys);
                assert_eq!(v.iter().filter_map(|v| v.key.as_ref()).collect::<Vec<_>>(), [&key]);
                assert!(v.last().unwrap().mask, "Start stays closed");
            }
            assert!(run(&mut Machine::default(), &OFF, &keys).iter().all(|v| *v == Verdict::default()));
        }
    }
    #[test]
    fn windows_shortcuts_stay_with_windows() {
        // Win+E, Win+Shift+S when ours is off
        let snip = [(LWIN, true), (VK_LSHIFT.0, true), (0x53, true), (0x53, false), (VK_LSHIFT.0, false), (LWIN, false)];
        for (on, keys) in [(&ALL, &[(LWIN, true), (0x45, true), (0x45, false), (LWIN, false)][..]), (&On { snip: false, ..ALL }, &snip)] {
            assert!(run(&mut Machine::default(), on, keys).iter().all(|v| *v == Verdict::default()));
        }
    }
    #[test]
    fn numbered_apps() {
        let v = run(&mut Machine::default(), &ALL, &[(LWIN, true), (0x33, true), (0x33, true), (0x33, false), (LWIN, false)]);
        assert_eq!(v[1], Verdict { swallow: true, mask: true, key: Some(Key::App(2, false)) });
        assert_eq!(v[2], Verdict { swallow: true, ..Default::default() }, "holding the key does not repeat");
        assert_eq!(v[4], Verdict { swallow: false, mask: true, key: None }, "start must not open afterwards");
    }
    #[test]
    fn win_x() {
        const X: u16 = 0x58;
        let keys = [(LWIN, true), (X, true), (X, false), (LWIN, false)];
        let v = run(&mut Machine::default(), &ALL, &keys);
        assert_eq!(v[1], Verdict { swallow: true, mask: true, key: Some(Key::Tools) });
        assert_eq!(v[3].key, None, "and no Start afterwards");
        assert!(run(&mut Machine::default(), &On { win: false, ..ALL }, &keys).iter().all(|v| *v == Verdict::default()));
    }
    #[test]
    fn what_was_copied() {
        const V: u16 = 0x56;
        let press = [(LWIN, true), (V, true), (V, true), (V, false), (LWIN, false)];
        // With and without the Windows key itself; neither opens the Start menu of Windows afterwards.
        for on in [ALL, On { win: false, ..ALL }] {
            let v = run(&mut Machine::default(), &on, &press);
            assert_eq!(v[1], Verdict { swallow: true, mask: true, key: Some(Key::Clips) });
            assert_eq!((v[2].key, v[2].swallow, v[3].swallow), (None, true, true));
            assert_eq!(v[4], Verdict { swallow: false, mask: true, key: None });
        }
        // Otherwise the list of Windows opens, and Win+Shift+V is somebody else's.
        for (on, keys) in [(On { clips: false, ..ALL }, &press[..]), (ALL, &[(LWIN, true), (VK_LSHIFT.0, true), (V, true), (V, false)])] {
            assert!(run(&mut Machine::default(), &on, keys).iter().all(|v| *v == Verdict::default()));
        }
        // Nothing else is touched when only this is on.
        let v = run(&mut Machine::default(), &On { win: false, ..ALL }, &[(LWIN, true), (0x33, true), (0x33, false), (LWIN, false)]);
        assert!(v.iter().all(|v| *v == Verdict::default()));
    }
    #[test]
    fn win_tab() {
        let keys = [(LWIN, true), (TAB, true), (TAB, true), (TAB, false), (LWIN, false)];
        let v = run(&mut Machine::default(), &ALL, &keys);
        assert_eq!(v[1], Verdict { swallow: true, mask: true, key: Some(Key::Overview) });
        assert_eq!(v[2].key, None, "once, however long it is held");
        assert_eq!(v[4], Verdict { swallow: false, mask: true, key: None }, "and Start stays closed");
        let v = run(&mut Machine::default(), &On { alt_tab: false, ..ALL }, &keys);
        assert!(!v[1].swallow && v.iter().all(|v| v.key.is_none()), "Windows does it when ours is switched off");
        let ctrl = VK_LCONTROL.0;
        assert!(!run(&mut Machine::default(), &ALL, &[(ctrl, true), (LWIN, true), (TAB, true)])[2].swallow);
    }
    #[test]
    fn alt_tab() {
        let mut m = Machine::default();
        let v = run(&mut m, &ALL, &[(ALT, true), (TAB, true)]);
        assert_eq!(v[1].key, Some(Key::Switch(false)));
        let on = On { switching: true, ..ALL };
        let v = run(&mut m, &on, &[(TAB, false), (0x31, true), (ALT, false)]);
        assert_eq!(v[1], Verdict { swallow: true, mask: false, key: Some(Key::SwitchKey(0x31)) });
        assert_eq!(v[2], Verdict { swallow: false, mask: true, key: Some(Key::SwitchDone) });
    }
    #[test]
    fn releases_follow_their_presses() {
        const CTRL: u16 = VK_LCONTROL.0;
        const W: u16 = 0x57;
        let mut m = Machine::default();
        // AltGr is Ctrl and Alt together; W was held before.
        run(&mut m, &ALL, &[(W, true), (CTRL, true), (VK_RMENU.0, true), (TAB, true)]);
        let on = On { switching: true, ..ALL };
        let v = run(&mut m, &on, &[(W, true), (W, false), (CTRL, false), (TAB, false), (0x31, true), (VK_RMENU.0, false)]);
        assert!(v[0].swallow, "repeats belong to the switcher");
        assert!(!v[1].swallow && !v[2].swallow, "Windows saw these go down");
        assert!(v[3].swallow, "and this one it did not");
        assert!(run(&mut m, &ALL, &[(0x31, false)])[0].swallow, "even when the switcher is gone");
        // Win+3, and Win is let go first: what repeats now is typed.
        let v = run(&mut m, &ALL, &[(LWIN, true), (0x33, true), (LWIN, false), (0x33, true), (0x33, false)]);
        assert!(v[1].swallow && !v[3].swallow && !v[4].swallow);
    }
    #[test]
    fn a_release_that_never_came() {
        let mut m = Machine::default();
        // Win+L; Win is let go on the lock screen.
        run(&mut m, &ALL, &[(LWIN, true), (0x4C, true)]);
        m.agree(0x41, Held { win: false, alt: false, shift: false, ctrl: false }, 100);
        assert_eq!(m.step(0x41, true, &ALL, 100, false), Verdict::default(), "just the letter a");
    }
    #[test]
    fn ctrl_esc_opens_start() {
        const CTRL: u16 = VK_LCONTROL.0;
        const ESC: u16 = VK_ESCAPE.0;
        let v = run(&mut Machine::default(), &ALL, &[(CTRL, true), (ESC, true), (ESC, true), (ESC, false), (CTRL, false)]);
        assert_eq!(v[1], Verdict { swallow: true, mask: false, key: Some(Key::Win) });
        assert_eq!(v[2], Verdict { swallow: true, ..Default::default() }, "holding the key does not repeat");
        assert!(v[3].swallow && !v[4].swallow);
        // Ctrl+Shift+Esc stays Task Manager, and handing Win back to Windows leaves Ctrl+Esc alone.
        let v = run(&mut Machine::default(), &ALL, &[(CTRL, true), (VK_LSHIFT.0, true), (ESC, true), (ESC, false)]);
        assert!(v.iter().all(|v| *v == Verdict::default()));
        let v = run(&mut Machine::default(), &On { win: false, ..ALL }, &[(CTRL, true), (ESC, true), (ESC, false), (CTRL, false)]);
        assert!(v.iter().all(|v| *v == Verdict::default()));
    }
    #[test]
    fn volume_keys_with_another_one_are_left_to_whoever_wants_them() {
        const UP: u16 = VK_VOLUME_UP.0;
        for with in [VK_LCONTROL, VK_RCONTROL, VK_LSHIFT, VK_RSHIFT, VK_LMENU].map(|v| v.0) {
            let v = run(&mut Machine::default(), &ALL, &[(with, true), (UP, true), (UP, false), (with, false), (UP, true), (UP, false)]);
            assert_eq!(v.iter().map(|v| (v.swallow, v.key)).collect::<Vec<_>>()[1..3], [(false, None); 2], "{with:#x}");
            assert_eq!((v[4].swallow, v[4].key, v[5].swallow), (true, Some(Key::VolumeUp), true), "{with:#x}");
        }
    }
    #[test]
    fn everything_off_changes_nothing() {
        let v = run(&mut Machine::default(), &OFF, &[(LWIN, true), (0x31, true), (0x56, true), (LWIN, false), (ALT, true), (TAB, true), (ALT, false), (VK_VOLUME_UP.0, true)]);
        assert!(v.iter().all(|v| *v == Verdict::default()));
    }
    #[test]
    fn game_mode_keeps_win_combinations_native() {
        let on = On { win_only: true, ..OFF };
        for win in [LWIN, VK_RWIN.0] {
            let press = [(win, true), (win, false)];
            assert_eq!(run(&mut Machine::default(), &on, &press)[1], Verdict { swallow: false, mask: true, key: Some(Key::Win) });
            for key in [VK_A.0, VK_S.0, VK_V.0, VK_E.0, VK_1.0] {
                let chord = [(win, true), (key, true), (key, false), (win, false)];
                assert!(run(&mut Machine::default(), &on, &chord).iter().all(|v| *v == Verdict::default()));
            }
        }
        let keys = [(ALT, true), (TAB, true), (TAB, false), (ALT, false), (VK_VOLUME_UP.0, true), (VK_VOLUME_UP.0, false)];
        assert!(run(&mut Machine::default(), &on, &keys).iter().all(|v| *v == Verdict::default()));
    }
    #[test]
    fn when_windows_takes_no_keys_from_us() {
        for on in [On { deaf: true, ..ALL }, On { deaf: true, win_only: true, win: false, clips: false, notes: false, ..ALL }] {
            // On its own: Windows hears nothing of it, so it cannot open its Start either.
            let v = run(&mut Machine::default(), &on, &[(LWIN, true), (LWIN, true), (LWIN, false)]);
            assert!(v.iter().all(|v| v.swallow));
            assert_eq!((v[0].key, v[1].key, v[2].key), (None, None, Some(Key::Win)));
            // What Windows would do with it is left to the shell, and what nobody can do goes to the game.
            let v = run(&mut Machine::default(), &on, &[(LWIN, true), (VK_E.0, true), (VK_E.0, false), (VK_J.0, true), (VK_J.0, false), (LWIN, false), (VK_E.0, true)]);
            assert_eq!((v[1].key, v[1].swallow, v[2].swallow), (Some(Key::Native(VK_E.0, false)), true, true));
            assert!(v[3..5].iter().all(|v| *v == Verdict::default()));
            assert_eq!((v[5].swallow, v[5].key), (true, None), "Start must not open afterwards");
            assert_eq!(v[6], Verdict::default());
        }
        let v = run(&mut Machine::default(), &On { deaf: true, ..ALL }, &[(LWIN, true), (0x33, true), (0x33, false), (LWIN, false)]);
        assert_eq!((v[1].key, v[3].key), (Some(Key::App(2, false)), None));
        // Win left to Windows stays with Windows, whatever becomes of our keys.
        let v = run(&mut Machine::default(), &On { deaf: true, win: false, ..ALL }, &[(LWIN, true), (LWIN, false)]);
        assert!(v.iter().all(|v| !v.swallow && v.key.is_none()));
        // Several while it is held, although Windows says that it is not.
        let mut m = Machine::default();
        let on = On { deaf: true, ..ALL };
        let none = Held { win: false, alt: false, shift: false, ctrl: false };
        let mut at = |vk: u16, down: bool, now: u32| {
            m.agree(vk, none, now);
            m.step(vk, down, &on, now, false)
        };
        at(LWIN, true, 0);
        for t in [1000, 3000, 6000] {
            assert_eq!(at(VK_UP.0, true, t).key, Some(Key::Native(VK_UP.0, false)));
            at(VK_UP.0, false, t + 50);
        }
        assert_eq!(at(VK_E.0, true, 20_000), Verdict::default(), "nobody holds it for that long");
    }
    #[test]
    fn game_switcher_works_with_or_without_start() {
        for win_only in [false, true] {
            let on = On { win_only, alt_tab: true, ..OFF };
            let mut m = Machine::default();
            let start = run(&mut m, &on, &[(ALT, true), (TAB, true)]);
            assert_eq!(start[1], Verdict { swallow: true, mask: false, key: Some(Key::Switch(false)) });
            let switching = On { switching: true, ..on };
            let next = run(&mut m, &switching, &[(TAB, false), (VK_LSHIFT.0, true), (TAB, true), (TAB, false), (VK_LSHIFT.0, false), (ALT, false)]);
            assert!(next[0].swallow);
            assert_eq!(next[2].key, Some(Key::Switch(true)));
            assert_eq!(next[5].key, Some(Key::SwitchDone));
        }
    }
    #[test]
    fn win_n_opens_notifications() {
        let v = run(&mut Machine::default(), &ALL, &[(LWIN, true), (0x4E, true), (0x4E, false), (LWIN, false)]);
        assert_eq!(v[1], Verdict { swallow: true, mask: true, key: Some(Key::Notifications) });
        assert!(v[2].swallow);
        assert_eq!(v[3], Verdict { swallow: false, mask: true, key: None });
        // With nothing to show here, it stays with Windows.
        let v = run(&mut Machine::default(), &On { notes: false, ..ALL }, &[(LWIN, true), (0x4E, true), (0x4E, false), (LWIN, false)]);
        assert!(v.iter().all(|v| *v == Verdict::default()));
    }
    #[test]
    fn win_k_opens_wireless_screens() {
        let keys = [(LWIN, true), (0x4B, true), (0x4B, false), (LWIN, false)];
        assert_eq!(run(&mut Machine::default(), &ALL, &keys)[1], Verdict { swallow: true, mask: true, key: Some(Key::Cast) });
        assert!(run(&mut Machine::default(), &On { win: false, ..ALL }, &keys).iter().all(|v| *v == Verdict::default()));
    }
    #[test]
    fn other_panels_of_windows() {
        let one = |k: u16, on: &On| run(&mut Machine::default(), on, &[(LWIN, true), (k, true), (k, true), (k, false), (LWIN, false)]);
        for (k, want) in [(0x50, Key::Project), (0x52, Key::Run), (0x57, Key::Home), (0xBE, Key::Emoji), (0xBA, Key::Emoji), (0x20, Key::Language(false))] {
            let v = one(k, &ALL);
            assert_eq!(v[1], Verdict { swallow: true, mask: true, key: Some(want) });
            assert_eq!((v[2].key, v[2].swallow, v[3].swallow, v[4].key), (None, true, true, None));
            assert!(one(k, &OFF).iter().all(|v| *v == Verdict::default()));
        }
        // Each on its own.
        assert!(one(0x20, &On { languages: false, ..ALL }).iter().all(|v| *v == Verdict::default()));
        assert!(one(0xBE, &On { emoji: false, ..ALL }).iter().all(|v| *v == Verdict::default()));
        assert_eq!(one(0xBE, &On { emoji: true, ..OFF })[1].key, Some(Key::Emoji));
        let back = run(&mut Machine::default(), &ALL, &[(LWIN, true), (VK_LSHIFT.0, true), (0x20, true)]);
        assert_eq!(back[2].key, Some(Key::Language(true)));
        // Whether there are several is only asked for the press.
        let mut m = Machine::default();
        run(&mut m, &ALL, &[(LWIN, true), (0x20, true)]);
        assert_eq!(run(&mut m, &On { languages: false, ..ALL }, &[(0x20, false)])[0], Verdict { swallow: true, ..Default::default() });
    }
    #[test]
    fn the_calendar_and_a_switcher_that_stays() {
        const CTRL: u16 = VK_LCONTROL.0;
        let v = run(&mut Machine::default(), &ALL, &[(LWIN, true), (ALT, true), (VK_D.0, true), (VK_D.0, false), (ALT, false), (LWIN, false)]);
        assert_eq!((v[2].key, v[2].swallow, v[4].mask, v[5].key), (Some(Key::Calendar), true, true, None));
        let v = run(&mut Machine::default(), &ALL, &[(CTRL, true), (ALT, true), (TAB, true), (TAB, false), (ALT, false), (CTRL, false)]);
        assert_eq!((v[2].key, v[2].swallow, v[4].key, v[4].mask), (Some(Key::Overview), true, None, true));
    }
    #[test]
    fn sound_shortcut() {
        const CTRL: u16 = VK_LCONTROL.0;
        const V: u16 = 0x56;
        // Ctrl then Win then V.
        let v = run(&mut Machine::default(), &ALL, &[(CTRL, true), (LWIN, true), (V, true), (V, true), (V, false), (LWIN, false), (CTRL, false)]);
        assert_eq!(v[2], Verdict { swallow: true, mask: true, key: Some(Key::Sound) });
        assert_eq!((v[3].key, v[3].swallow, v[4].swallow), (None, true, true));
        assert_eq!(v[5], Verdict { swallow: false, mask: true, key: None }, "start must not open afterwards");
        // Win then Ctrl then V.
        let v = run(&mut Machine::default(), &ALL, &[(LWIN, true), (CTRL, true), (V, true), (V, false), (CTRL, false), (LWIN, false)]);
        assert_eq!(v[2], Verdict { swallow: true, mask: true, key: Some(Key::Sound) });
        assert!(v[3].swallow);
        // Ctrl+Win+Shift+V and win: false stay with Windows.
        for (on, keys) in [
            (ALL, &[(CTRL, true), (LWIN, true), (VK_LSHIFT.0, true), (V, true), (V, false), (VK_LSHIFT.0, false), (LWIN, false), (CTRL, false)][..]),
            (On { win: false, ..ALL }, &[(CTRL, true), (LWIN, true), (V, true), (V, false), (LWIN, false), (CTRL, false)][..]),
        ] {
            assert!(run(&mut Machine::default(), &on, keys).iter().all(|v| *v == Verdict::default()));
        }
    }
    #[test]
    fn deferred_win_and_injected_replay_for_win_space() {
        let no_win = Held { win: false, alt: false, shift: false, ctrl: false };
        // One language only, so Win+Space stays with Windows.
        let on = On { languages: false, ..ALL };
        let mut m = Machine::default();
        assert_eq!(m.step(LWIN, true, &on, 0, false), Verdict::default());
        m.agree(VK_SPACE.0, no_win, 110);
        assert_eq!(m.step(VK_SPACE.0, true, &on, 110, false), Verdict::default());
        // A downstream hook (e.g. PowerToys) re-injects Win down.
        assert_eq!(m.step(LWIN, true, &on, 110, true), Verdict::default());
        assert_eq!(m.step(LWIN, false, &on, 220, false), Verdict::default());
        m.agree(VK_SPACE.0, no_win, 236);
        assert_eq!(m.step(VK_SPACE.0, false, &on, 236, false), Verdict::default());
    }
    #[test]
    fn deferred_win_and_injected_replay_for_win_v_passthrough_and_kept() {
        const V: u16 = 0x56;
        let no_win = Held { win: false, alt: false, shift: false, ctrl: false };

        // Passthrough (clips: false): system Win+V opens and releasing Win neither masks nor opens Start.
        let mut m = Machine::default();
        let off = On { clips: false, ..ALL };
        assert_eq!(m.step(LWIN, true, &off, 0, false), Verdict::default());
        m.agree(V, no_win, 200);
        assert_eq!(m.step(V, true, &off, 200, false), Verdict::default());
        assert_eq!(m.step(LWIN, true, &off, 200, true), Verdict::default());
        assert_eq!(m.step(V, false, &off, 300, false), Verdict::default());
        assert_eq!(m.step(LWIN, false, &off, 360, false), Verdict::default());

        // Kept (clips: true): Win+V is swallowed and emits Key::Clips; releasing Win only masks.
        let mut m = Machine::default();
        assert_eq!(m.step(LWIN, true, &ALL, 0, false), Verdict::default());
        m.agree(V, no_win, 200);
        assert_eq!(m.step(V, true, &ALL, 200, false), Verdict { swallow: true, mask: true, key: Some(Key::Clips) });
        assert_eq!(m.step(LWIN, true, &ALL, 200, true), Verdict::default());
        assert_eq!(m.step(V, false, &ALL, 300, false), Verdict { swallow: true, mask: false, key: None });
        assert_eq!(m.step(LWIN, false, &ALL, 360, false), Verdict { swallow: false, mask: true, key: None });
    }
    #[test]
    fn a_win_key_sent_by_a_program() {
        let mut m = Machine::default();
        let mut sent = |vk, down| m.step(vk, down, &ALL, 0, true);
        assert_eq!(sent(LWIN, true), Verdict::default());
        assert_eq!(sent(LWIN, false), Verdict { swallow: false, mask: true, key: Some(Key::Win) });
        sent(LWIN, true);
        assert_eq!(sent(0x56, true), Verdict { swallow: true, mask: true, key: Some(Key::Clips) });
        sent(0x56, false);
        assert_eq!(sent(LWIN, false), Verdict { swallow: false, mask: true, key: None });
        // The next one is by hand again, and only the finger ends it.
        assert_eq!(m.step(LWIN, true, &ALL, 0, false), Verdict::default());
        assert_eq!(m.step(LWIN, false, &ALL, 0, true), Verdict::default());
        assert_eq!(m.step(LWIN, false, &ALL, 0, false).key, Some(Key::Win));
    }
    #[test]
    fn stray_win_release_does_not_open_start() {
        let v = run(&mut Machine::default(), &ALL, &[(LWIN, false)]);
        assert_eq!(v[0], Verdict::default());
    }
    #[test]
    fn agree_clearing_win_suppresses_start_on_release() {
        let mut m = Machine::default();
        assert_eq!(m.step(LWIN, true, &ALL, 0, false), Verdict::default());
        // After 2s without Windows reporting Win held, agree() clears win and marks used.
        m.agree(VK_SPACE.0, Held { win: false, alt: false, shift: false, ctrl: false }, 2500);
        assert_eq!(m.step(VK_SPACE.0, true, &ALL, 2500, false), Verdict::default());
        assert_eq!(m.step(VK_SPACE.0, false, &ALL, 2510, false), Verdict::default());
        assert_eq!(m.step(LWIN, false, &ALL, 2520, false), Verdict::default());
    }
    #[test]
    fn both_win_keys_held() {
        let mut m = Machine::default();
        let v = run(&mut m, &ALL, &[(LWIN, true), (VK_RWIN.0, true), (0x33, true), (VK_RWIN.0, false), (LWIN, false)]);
        assert_eq!(v[0], Verdict::default());
        assert_eq!(v[1], Verdict::default());
        assert_eq!(v[2], Verdict { swallow: true, mask: true, key: Some(Key::App(2, false)) });
        assert_eq!(v[3], Verdict::default());
        assert_eq!(v[4], Verdict { swallow: false, mask: true, key: None });
    }
    #[test]
    fn win_release_after_modifiers_or_without_press() {
        const CTRL: u16 = VK_LCONTROL.0;
        const SHIFT: u16 = VK_LSHIFT.0;
        // Modifiers held before Win, or Shift pressed with Win, must not open Start on Win release.
        for keys in [
            &[(CTRL, true), (LWIN, true), (LWIN, false), (CTRL, false)][..],
            &[(ALT, true), (LWIN, true), (LWIN, false), (ALT, false)][..],
            &[(SHIFT, true), (LWIN, true), (LWIN, false), (SHIFT, false)][..],
            &[(LWIN, true), (SHIFT, true), (SHIFT, false), (LWIN, false)][..],
        ] {
            assert!(run(&mut Machine::default(), &ALL, keys).iter().all(|v| v.key.is_none()));
        }
        // Win+Shift+1 still launches a new window and masks Windows Start on release, in either modifier order.
        for keys in [
            &[(LWIN, true), (SHIFT, true), (0x31, true), (0x31, false), (SHIFT, false), (LWIN, false)][..],
            &[(SHIFT, true), (LWIN, true), (0x31, true), (0x31, false), (LWIN, false), (SHIFT, false)][..],
        ] {
            let v = run(&mut Machine::default(), &ALL, keys);
            assert_eq!(v[2], Verdict { swallow: true, mask: true, key: Some(Key::App(0, true)) });
            let release = v.iter().zip(keys).find(|(_, k)| *k == &(LWIN, false)).unwrap().0;
            assert_eq!(*release, Verdict { swallow: false, mask: true, key: None });
        }
        // Alt was let go where we could not see it, over a program running as administrator.
        let mut m = Machine::default();
        m.step(ALT, true, &ALL, 0, false);
        m.agree(LWIN, Held { win: false, alt: false, shift: false, ctrl: false }, 0);
        assert_eq!(run(&mut m, &ALL, &[(LWIN, true), (LWIN, false)])[1].key, Some(Key::Win));
    }
}
