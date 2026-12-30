//! Doing what was asked for.
use crate::app::{App, Tick};
use crate::jobs;
use crate::overlay::{grows_from, Slot};
use crate::state::*;
use crate::surface::{Poke, STEP};
use crate::views::topic;
use bardeck_core::edit::TextBox;
use bardeck_core::removal::Remove;
use bardeck_core::stash::StashKind;
use bardeck_core::store::{OwnEvent, Todo};
use bardeck_core::{quickadd, Rect};
use bardeck_platform::{apps, audio, clipboard, net, notify, power, taskbar, tray, util, wallpaper, wins};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::RECT;

/// Where an action was started.
#[derive(Clone, Copy)]
pub struct At {
    pub monitor: isize,
    pub slot: Slot,
    pub from: Rect,
    pub x: f32,
    pub y: f32,
}

impl App {
    pub fn show_desktop(&mut self) {
        self.close(false);
        if !taskbar::toggle_desktop() {
            self.say("Show desktop", "That did not work");
        }
    }
    /// It leaves the lists at once. If it stays open after all, the next look at the windows finds it.
    pub fn close_window(&mut self, h: isize) {
        wins::close(h);
        self.st.wins.retain(|x| x.hwnd != h);
        self.st.switch.retain(|x| *x != h);
        self.switch_all.retain(|x| *x != h);
        self.st.selected = self.st.selected.min(self.st.switch.len().saturating_sub(1));
        self.dirty |= topic::ALL;
        self.after(Tick::Windows, 200);
    }
    pub fn act(&mut self, a: Act, at: At) {
        // The menus of Windows close themselves.
        match a {
            Act::Native(w, line) => return self.choose_native(w, line),
            Act::NativeBack => return self.back_native(),
            _ => {}
        }
        // A menu is gone once something was chosen from it.
        if crate::views::menu::has_more(&a) && at.slot == Slot::Menu {
            // The one it is in stays. Whoever came with the keyboard goes on in the new one.
            let keys = self.focus.is_some();
            return self.open_sub(keys);
        }
        if matches!(at.slot, Slot::Menu | Slot::Sub) {
            self.close_menu();
        }
        match a {
            Act::None | Act::Slide(_) | Act::Native(..) | Act::NativeBack => {}
            Act::Open(What::Menu(m)) => {
                // A menu of the bar has nothing to do with the panel that is open next to it.
                if matches!(at.slot, Slot::Bar(i) if self.panel().is_some_and(|p| grows_from(&self.st, p) != Some(i))) {
                    self.close(false);
                }
                self.open_menu(What::Menu(m), at.monitor, at.x, at.y);
            }
            // It must not take the keyboard from whatever the screenshot is for.
            Act::Open(What::Shot) => self.open_soft(What::Shot, at.monitor, at.from),
            Act::Open(w) => {
                let from = matches!(w, What::Windows(_)).then_some(at.from);
                self.open(w, Some(at.monitor), from);
            }
            Act::Toggle(w) => {
                if self.is_open(&w, at.monitor) && !self.soft {
                    self.close(true);
                } else {
                    self.open(w, Some(at.monitor), None);
                    if let (Slot::Bar(i), Some(p)) = (at.slot, &mut self.shown.panel) {
                        p.over = Some(i);
                    }
                }
            }
            Act::Close => self.close(true),
            Act::Shortcut(l, on) => {
                if let Err(e) = crate::install::link(l, on) {
                    self.say("The shortcut stays as it is", &e.message());
                }
                self.st.links = crate::install::Link::ALL.map(crate::install::linked);
                self.dirty |= topic::VIEW;
            }
            Act::Remove => {
                if let Err(e) = crate::install::remove() {
                    self.say("That did not work", &e.message());
                }
            }

            Act::App(id) => self.app(&id),
            Act::Windows(id) => self.open(What::Windows(id), Some(at.monitor), Some(at.from)),
            Act::Launch(id) => self.launch(id, false),
            Act::Admin(id) => self.launch(id, true),
            Act::NewWindow(id) => self.launch(id, false),
            Act::Pin(id) => {
                let mut v = self.st.pins().to_vec();
                if !v.contains(&id) {
                    v.push(id);
                }
                self.set(|c| c.bar.pins = Some(v));
            }
            Act::Unpin(id) => {
                let mut v = self.st.pins().to_vec();
                v.retain(|p| *p != id);
                self.set(|c| c.bar.pins = Some(v));
            }
            Act::StartPin(id, on) => {
                let mut v = crate::views::start::pinned(&self.st);
                v.retain(|p| *p != id);
                if on {
                    v.push(id);
                }
                self.set(|c| c.bar.start_pins = Some(v));
            }
            Act::Uninstall(id) => {
                self.expect();
                self.close(false);
                if let Some(a) = self.st.app(&id).cloned() {
                    if matches!(a.remove, Remove::Package(_)) {
                        self.say(&"Uninstalling {}".replace("{}", &a.name), "");
                    }
                    jobs::uninstall(&self.link, a);
                }
            }
            Act::HideApp(id) => self.set(|c| c.bar.hidden_apps.push(id)),
            Act::ChooseIcon(id) => {
                self.close(false);
                jobs::choose_icon(&self.link, id);
            }
            Act::ResetIcon(id) => self.set(|c| {
                c.bar.icons.remove(&id);
            }),
            Act::CloseApp(id) => {
                for h in self.windows_of(&id) {
                    wins::close(h);
                }
            }
            Act::EndTask(id) => {
                let mut pids: Vec<u32> = self.st.wins.iter().filter(|w| self.st.owner.get(&w.hwnd) == Some(&id)).map(|w| w.pid).collect();
                pids.sort_unstable();
                pids.dedup();
                let failed = pids.into_iter().filter(|p| !wins::end_task(*p)).count();
                if failed > 0 {
                    self.say("Windows did not allow it", &self.st.app_name(&id));
                }
            }
            Act::EndProcess(pid) => {
                if !wins::end_task(pid) {
                    self.say("Windows did not allow it", "");
                }
            }
            Act::Window(h) => {
                self.close(false);
                wins::activate(h);
            }
            Act::ShowDesktop => self.show_desktop(),
            Act::Jump(id, to) => self.jump(id, to),
            Act::Desktop(c) => self.desktop(c),
            Act::DesktopName(id) => {
                if self.panel() != Some(&What::Widget(bardeck_core::config::Island::Desktops)) {
                    self.open(What::Widget(bardeck_core::config::Island::Desktops), Some(at.monitor), None);
                }
                self.rename_desktop(id);
            }
            Act::Air(c) => self.air(c),
            Act::MuteMic(on) => {
                self.st.sound.mic_muted = on;
                let _ = self.to.audio.send(audio::Cmd::MuteMic(on));
                self.dirty |= topic::SOUND;
            }
            Act::Ease(k, on) => {
                bardeck_platform::ease::set(k, on);
                self.look_at_keys();
                self.dirty |= topic::VIEW;
            }
            Act::Eject(l) => self.eject(l),
            Act::AddCity(c) => {
                self.st.drafts.insert(Field::City, TextBox::default());
                self.set_field(None);
                self.set(|cfg| cfg.home.clocks.push(c));
            }
            Act::CloseWindow(h) => {
                self.close_window(h);
            }

            Act::Media(c) => self.music(c),
            Act::Control(h, id) => {
                bardeck_platform::thumbs::press(h, id);
                if self.st.controls.get(&h).is_some_and(|c| c.iter().any(|c| c.button.id == id && c.button.closes)) {
                    self.close(false);
                }
            }
            Act::Timer(s) => self.timer(s, false),
            Act::Focus => self.timer(self.st.cfg.home.focus_minutes * 60, true),
            Act::TimerPause => {
                if let Some(t) = &mut self.st.timer {
                    match t.paused.take() {
                        Some(left) => t.ends = Instant::now() + left,
                        None => t.paused = Some(t.left()),
                    }
                }
                self.cancel(Tick::Second);
                self.dirty |= topic::TIMER;
            }
            Act::TimerStop => {
                self.st.timer = None;
                self.cancel(Tick::Second);
                self.dirty |= topic::TIMER;
            }

            Act::Tab(t) => {
                self.set_field(None);
                self.st.tab = t;
                self.dirty |= topic::VIEW;
            }
            Act::Paste(id) => self.paste(id),
            Act::StashCopy(id) => self.copy_item(id),
            Act::Sort(s) => self.sort_clips(s),
            Act::Edit(p) => self.draw_on(p),
            Act::StashPin(id) => {
                if let Some(i) = self.st.stash.items.iter_mut().find(|i| i.id == id) {
                    i.pinned ^= true;
                }
                self.forget_pictures(vec![]);
            }
            Act::StashDelete(id) => {
                let gone = self.st.stash.remove(id);
                self.forget_pictures(gone);
            }
            Act::StashClear => {
                let gone = self.st.stash.clear();
                self.forget_pictures(gone);
            }
            Act::TodoDone(i) => {
                if let Some(t) = self.st.todos.get_mut(i) {
                    t.done ^= true;
                }
                self.todos_changed();
            }
            Act::TodoDelete(i) => {
                if i < self.st.todos.len() {
                    let t = self.st.todos.remove(i);
                    self.drop_picture(t.picture);
                }
                self.todos_changed();
            }
            Act::Agent(id) => {
                if self.st.toast.as_ref().is_some_and(|t| t.to == To::Thread(id.clone())) {
                    self.st.toast = None;
                    self.dirty |= topic::NOTES;
                }
                if let Some(link) = bardeck_platform::agents::root().and_then(|r| bardeck_platform::agents::link(&r, &id)) {
                    self.act(Act::Url(link), at);
                }
            }
            Act::NoteOpen(id) => {
                let note = self.st.note(id).cloned();
                let sender = note.as_ref().map(|n| self.st.sender(n)).unwrap_or_default();
                self.dismiss(id);
                match note {
                    Some(notify::Note { link: Some(l), .. }) => self.act(Act::Url(l), at),
                    Some(notify::Note { tell: Some(t), aumid, .. }) if !aumid.is_empty() => self.tell_sender(sender, aumid, t),
                    Some(n) if !n.aumid.is_empty() => self.show(&self.st.sender(&n)),
                    _ => {}
                }
            }
            Act::NoteDismiss(id) => self.dismiss(id),
            Act::Unpaste => self.unpaste(),
            Act::Join(link) => {
                if self.st.toast.as_ref().is_some_and(|t| matches!(t.to, To::Event(_))) {
                    self.dismiss(0);
                }
                self.act(Act::Url(link), at);
            }
            Act::NotesClear(phone) => {
                let gone: Vec<u32> = self.st.notes_of(phone).map(|n| n.id).collect();
                if gone.len() == self.st.heard.len() && gone.len() == self.st.notes.len() {
                    let _ = self.to.notes.send(notify::Cmd::Clear);
                } else {
                    for id in &gone {
                        let _ = self.to.notes.send(notify::Cmd::Remove(*id));
                    }
                }
                self.forget_notes(&gone);
                *(if phone { &mut self.st.phone_toast } else { &mut self.st.toast }) = None;
                self.dirty |= topic::NOTES;
            }
            Act::CopyCode => {
                if let Some(c) = self.st.code.clone() {
                    if self.copy(&c.digits) {
                        self.st.code = Some(Code { copied: true, until: Instant::now() + Duration::from_millis(1800), ..c });
                        self.dirty |= topic::PILL;
                    }
                }
            }

            Act::Day(d) => {
                self.st.day = d;
                self.dirty |= topic::VIEW;
            }
            Act::Reminded(i) => {
                if let Some(e) = self.st.own.get_mut(i) {
                    e.remind = None;
                }
                self.events_changed();
            }
            Act::RemindLater(i) => {
                if let Some(e) = self.st.own.get_mut(i) {
                    e.remind = Some(bardeck_platform::util::local_now().div_euclid(60) * 60 + 600);
                }
                self.events_changed();
            }
            Act::EventDelete(i) => {
                if i < self.st.own.len() {
                    let e = self.st.own.remove(i);
                    self.drop_picture(e.picture);
                }
                self.events_changed();
            }
            Act::Field(f) => self.set_field(Some(f)),
            Act::Submit(f) => self.submit(f),
            Act::Result(i) => {
                if let Some(h) = self.st.results.get(i).cloned() {
                    self.act(h.act, at);
                }
            }

            Act::Session(s) => {
                self.close(false);
                self.save();
                match s {
                    Session::Lock => util::session::lock(),
                    Session::Sleep => util::session::sleep(),
                    Session::Hibernate => util::session::hibernate(),
                    Session::SignOut => util::session::sign_out(),
                    Session::Restart => util::session::restart(),
                    Session::ShutDown => util::session::shut_down(),
                }
            }

            Act::Wifi(on) => {
                self.st.net.wifi = Some(on);
                let _ = self.to.net.send(net::Cmd::WifiPower(on));
                if on {
                    self.after(Tick::Rescan, 0);
                }
                self.dirty |= topic::NET;
            }
            Act::Emoji(i) => self.use_emoji(i),
            Act::EmojiGroup(i) => self.emoji_group(i),
            Act::EmojiTone(t) => self.emoji_tone(t),
            Act::Gif(i) => self.use_gif(i),
            Act::Snap(l, z) => self.snap(l, z),
            Act::SnapNext(h) => self.snap_next(h),
            Act::SnapSkip => self.snap_skip(),
            Act::Snip => self.snip(true),
            Act::Listen => self.listen_or_not(),
            Act::WindowsVoice => self.windows_voice(),
            Act::Run(line, admin) => self.run_line(&line, admin),
            Act::RunForget(i) => self.forget_run(i),
            Act::Project(w) => self.project(w),
            Act::Cast(name) => {
                self.close(false);
                util::thread("cast", move || bardeck_platform::cast::choose(name.as_deref()));
            }
            Act::RefreshWifi => self.after(Tick::Rescan, 0),
            Act::Bluetooth(on) => {
                self.st.net.bluetooth = Some(on);
                let _ = self.to.net.send(net::Cmd::BluetoothPower(on));
                self.dirty |= topic::NET;
            }
            Act::Connect(ssid, ask) => {
                if ask {
                    self.st.drafts.insert(Field::WifiPassword, TextBox::default());
                    self.st.wifi_ask = Some(ssid);
                    self.set_field(Some(Field::WifiPassword));
                    self.dirty |= topic::VIEW;
                } else {
                    self.st.wifi_ask = None;
                    let _ = self.to.net.send(net::Cmd::Connect(ssid, None));
                }
            }
            Act::Disconnect => {
                let _ = self.to.net.send(net::Cmd::Disconnect);
            }
            Act::Output(id) => {
                self.st.sound.device.clone_from(&id);
                let _ = self.to.audio.send(audio::Cmd::Device(id));
                self.dirty |= topic::SOUND;
            }
            Act::Mute => {
                self.st.sound.muted ^= true;
                let _ = self.to.audio.send(audio::Cmd::ToggleMute);
                self.dirty |= topic::SOUND;
            }
            Act::MuteApp(exe, on) => {
                for s in self.st.sound.sessions.iter_mut().filter(|s| s.exe == exe) {
                    s.muted = on;
                }
                let _ = self.to.audio.send(audio::Cmd::SessionMute(exe, on));
                self.dirty |= topic::SOUND;
            }
            Act::Mode(m) => {
                self.st.mode = Some(m);
                let _ = self.to.power.send(power::Pick::Mode(m));
                self.dirty |= topic::POWER;
            }
            Act::Plan(id) => {
                self.st.plans.iter_mut().for_each(|p| p.active = p.id == id);
                let _ = self.to.power.send(power::Pick::Plan(id));
                self.dirty |= topic::POWER;
            }

            Act::Tray(i) => {
                let again = self.tray_click.take().is_some_and(|(k, t)| k == i && t.elapsed() < tray::double_click_time());
                if !again {
                    self.tray_click = Some((i, Instant::now()));
                    self.later(Tick::TrayClick, tray::double_click_time().as_millis() as u64);
                }
                self.tray_icon(i, at, if again { tray::Click::Double } else { tray::Click::Left });
            }
            Act::TrayMenu(i) => self.tray_icon(i, at, tray::Click::Right),

            Act::Wallpaper(p) => util::thread("set wallpaper", move || {
                wallpaper::set(&p);
            }),
            Act::ScreenDay(d) => {
                self.st.screen_day = d.clamp(-59, 0);
                self.dirty |= topic::VIEW | topic::SCREEN;
            }
            Act::Files => self.files(),
            Act::Url(u) => {
                self.expect();
                self.close(false);
                util::thread("open", move || {
                    util::open(&u);
                });
            }
            Act::Reveal(p) => {
                self.expect();
                self.close(false);
                util::thread("open", move || util::reveal(&p));
            }
            Act::Copy(t) => {
                if self.copy(&t) {
                    self.close(true);
                    self.say("Copied", &t);
                }
            }
            Act::Town(t) => {
                self.st.drafts.insert(Field::Town, TextBox::default());
                self.set_field(None);
                self.set(|c| c.weather.town = Some(t));
            }
            Act::Set(f) => {
                self.set(|c| f(c));
                // What was opened by something that is not there any more goes with it.
                if matches!(self.panel(), Some(What::Widget(i)) if !self.st.cfg.bar.order.contains(i)) {
                    self.close(true);
                }
            }
            Act::Autostart(on) => {
                if let Err(e) = crate::install::set_autostart(on) {
                    self.say("That did not work", &e.message());
                }
                self.st.autostart = crate::install::autostart();
                self.dirty |= topic::VIEW;
            }
            Act::FullMenus(on) => {
                match crate::install::set_full_menus(on) {
                    Ok(()) => self.say("Restart Explorer to see it", "Right-click Start, Restart Explorer. Open folders close."),
                    Err(e) => self.say("That did not work", &e.message()),
                }
                self.st.full_menus = crate::install::full_menus();
                self.dirty |= topic::VIEW;
            }
            Act::Claude(to) => {
                let done = if to == Claude::Code { crate::install::claude_setup() } else { crate::install::claude_undo() };
                match &done {
                    Ok(()) if to == Claude::Code => self.say("Claude Code", "Connected. The limits appear after its next answer."),
                    Ok(()) => {}
                    Err(e) => self.say("That did not work", e),
                }
                if done.is_ok() || to == Claude::Off {
                    self.set(|c| c.ai.claude = to != Claude::Off);
                }
                self.after(Tick::Limits, 0);
                self.st.claude_ready = crate::install::claude_ready();
                self.dirty |= topic::VIEW | topic::LIMITS;
            }
            Act::ColorPicker => {
                self.close(false);
                crate::pick::colour(&self.link);
            }
            Act::Colour(c) => {
                self.st.colour = Tone::of(c);
                self.dirty |= topic::VIEW;
            }
            Act::ColourCopy(name) => {
                let t = bardeck_core::tints::code(name, self.st.colour.rgb());
                self.copy_colour(t);
            }
            Act::ColourCode(name) => self.set(|c| c.general.colour_code = name.into()),
            Act::ReadScreen => self.read_screen(),
            Act::Language(id) => self.type_in(id),
            Act::Record(gif) => self.record(gif),
            Act::Reply(id) => self.reply(id, at),
            Act::Press(id, button) => self.press_button(id, button),
            Act::Snooze(id, wait) => self.snooze(id, wait),
            Act::BringBack => self.bring_back(),
            Act::ReadPicture(p) => jobs::read(&self.link, p),
            Act::Group(n) => self.group_open(&n),
            Act::GroupKeep(n) => self.group_keep(&n),
            Act::GroupDelete(n) => self.group_delete(&n),
            Act::Deck(a, args) => self.deck_open(a, args),
            Act::Tell(a, args, done) => {
                // What was typed has done its duty; from anywhere else the panel stays.
                if self.panel() == Some(&What::Start) {
                    self.close(true);
                }
                self.deck_tell(a, args, &done);
            }
            Act::Wake(name, mac) => {
                self.close(true);
                if bardeck_platform::deck::wake(&mac) {
                    self.say(&format!("Waking {name}"), "It takes a moment, and only works if the device allows it");
                } else {
                    self.say("That did not work", &name);
                }
            }
            Act::Answer(yes) => {
                self.st.deck.phones.call = None;
                self.dirty |= topic::PILL;
                self.deck_tell(bardeck_core::config::DeckApp::Sync, vec![if yes { "--answer" } else { "--decline" }.into()], "");
            }
            Act::LookForUpdate => self.look_for_update(true),
            Act::Update => {
                self.st.renewal.by_hand = true;
                self.bring_update();
            }
            Act::Quit => self.quit(),
            Act::EmptyBin => util::thread("recycle bin", bardeck_platform::bin::empty),
            Act::RestartExplorer => util::thread("explorer", || {
                let mut pids: Vec<u32> = taskbar::explorer_bars().into_iter().map(wins::pid).collect();
                pids.dedup();
                for p in pids {
                    wins::end(p);
                }
                // Windows usually starts it again by itself.
                std::thread::sleep(Duration::from_secs(3));
                if taskbar::explorer_bars().is_empty() {
                    util::run("explorer.exe", "", false);
                }
            }),
        }
    }

    pub fn windows_of(&self, id: &str) -> Vec<isize> {
        self.st.tasks.iter().find(|t| t.id == id).map(|t| t.windows.clone()).unwrap_or_default()
    }
    /// A click on an app: start it, bring it forward, put it away, or go to its next window.
    fn app(&mut self, id: &str) {
        let w = self.windows_of(id);
        let front = w.iter().position(|h| *h == self.st.active);
        let away = front.is_some_and(|i| self.st.wins.iter().any(|x| x.hwnd == w[i] && x.minimized));
        let Some(first) = w.first().copied() else {
            return self.launch(id.to_string(), false);
        };
        match front.filter(|_| !away) {
            Some(i) if w.len() == 1 => {
                self.close(false);
                self.poke(id, Poke::Dip);
                wins::minimize(w[i]);
            }
            Some(_) => {
                self.close(false);
                self.poke(id, Poke::Hop(STEP));
                // The one at the very back comes next, so clicking again goes through all of them.
                wins::activate(*w.last().unwrap());
            }
            None => {
                self.close(false);
                self.poke(id, Poke::Hop(STEP));
                wins::activate(first);
            }
        }
    }
    /// A click on a notification whose program finds the right place by itself, and comes to the front there.
    fn tell_sender(&mut self, id: String, aumid: String, what: bardeck_core::toast::Tell) {
        self.expect();
        self.close(false);
        let link = self.link.clone();
        util::thread("click", move || {
            let heard = notify::clicked(&aumid, &what);
            if heard {
                // Time to come to the front by itself.
                std::thread::sleep(Duration::from_secs(1));
            }
            link.send(crate::jobs::Msg::Told(id, heard));
        });
    }
    /// A click on something an app said: bring it forward. Unlike a click on its icon, this never puts it away.
    pub fn show(&mut self, id: &str) {
        let Some(w) = bardeck_core::tasks::to_show(&self.windows_of(id), self.st.active) else {
            return self.launch(id.to_string(), false);
        };
        self.close(false);
        self.poke(id, Poke::Hop(STEP));
        wins::activate(w);
    }
    fn launch(&mut self, id: String, admin: bool) {
        self.expect();
        self.close(false);
        self.starts(&id);
        util::thread("launch", move || {
            apps::launch(&id, admin);
        });
    }
    fn timer(&mut self, secs: i64, focus: bool) {
        if !self.st.cfg.home.timer {
            return;
        }
        self.st.timer = Some(Timer { total: secs, ends: Instant::now() + Duration::from_secs(secs.max(1) as u64), paused: None, focus });
        self.cancel(Tick::Second);
        self.dirty |= topic::TIMER;
        if self.panel() == Some(&What::Start) {
            self.close(true);
        }
    }
    fn dismiss(&mut self, id: u32) {
        if id != 0 {
            let _ = self.to.notes.send(notify::Cmd::Remove(id));
            self.forget_notes(&[id]);
        }
        self.hush(id);
        self.dirty |= topic::NOTES;
    }
    fn tray_icon(&mut self, i: usize, at: At, c: tray::Click) {
        // Keyboard users can have their pointer on an entirely different monitor.
        if let (Some(t), Some(screen)) = (self.st.tray.get(i).cloned(), self.screen(at.monitor)) {
            let point = |x: f32, y: f32| (screen.m.x + (x * screen.scale).round() as i32, screen.m.y + (y * screen.scale).round() as i32);
            let (x, y) = point(at.x, at.y);
            let ((left, top), (right, bottom)) = (point(at.from.x, at.from.y), point(at.from.right(), at.from.bottom()));
            if c == tray::Click::Right && matches!(self.panel(), Some(What::Quick(Quick::Main | Quick::Tray))) {
                self.begin_tray_menu(screen.input, t.hwnd, tray::owner_pid(&t));
            }
            // Whichever button: some open their menu with the left one too.
            self.expect_popup(&t, c == tray::Click::Right);
            tray::click(&t, c, x, y, RECT { left, top, right, bottom });
        }
    }
    pub fn copy(&self, t: &str) -> bool {
        // Automatic checks leave the user's clipboard alone.
        if self.run.hands_off {
            return true;
        }
        clipboard::write(self.link_host(), &clipboard::Clip::Text(t.into()))
    }
    fn todos_changed(&mut self) {
        self.unsaved.todos = true;
        self.after(Tick::Save, 500);
        self.dirty |= topic::LISTS;
    }
    fn events_changed(&mut self) {
        self.unsaved.own = true;
        self.after(Tick::Save, 500);
        self.dirty |= topic::AGENDA;
    }

    /// Enter in a field, or the button next to it.
    pub fn submit(&mut self, f: Field) {
        let text = self.st.draft(f).trim().to_string();
        let clear = |a: &mut App| {
            a.st.drafts.insert(f, TextBox::default());
            a.dirty |= topic::EDIT;
        };
        match f {
            Field::Search | Field::Filter | Field::Clips | Field::Emoji | Field::Run | Field::Settings => {}
            Field::GifKey => self.keep_gif_key(),
            Field::Group => self.group_keep(&text),
            Field::Desktop => {
                if let Some(id) = self.st.renaming.filter(|_| !text.is_empty()) {
                    self.desktop(bardeck_platform::desktops::Cmd::Rename(id, text));
                }
                self.rename_desktop(None);
            }
            Field::City => {
                if let Some(c) = bardeck_core::cities::find(&text, &self.st.zones, 1).pop() {
                    self.act(Act::AddCity(c), self.keyboard());
                }
            }
            Field::Reply => {
                let note = self.st.replying.and_then(|id| self.st.note(id));
                let Some((tag, who)) = note.and_then(|n| Some((n.phone.as_ref()?.tag.clone(), n.title.clone()))).filter(|_| !text.is_empty()) else { return };
                clear(self);
                self.st.replying = None;
                self.set_field(None);
                // SyncDeck takes the notification away once the phone has the answer.
                self.act(Act::Tell(bardeck_core::config::DeckApp::Sync, vec!["--reply".into(), tag, text], format!("Sent to {who}")), self.keyboard());
                self.dirty |= topic::NOTES;
            }
            Field::Phone => {
                if let Some((_, act)) = crate::views::deck::callable(&self.st).into_iter().next() {
                    clear(self);
                    self.act(act, self.keyboard());
                }
            }
            Field::Agenda => {
                let today = self.st.today();
                self.st.now = bardeck_platform::util::local_now();
                if self.st.pasted.as_deref() == Some("") {
                    // It is still being saved, and goes on by itself then.
                    self.hurry = true;
                    return;
                }
                // A picture needs no words.
                let bare = || self.st.pasted.as_ref().and_then(|_| quickadd::wish(format!("{text} Picture").trim(), self.st.now));
                let Some(e) = quickadd::wish(&text, self.st.now).or_else(bare) else { return };
                let picture = self.st.pasted.take();
                // On another day's page a day has to be named only to mean a different one.
                let day = if e.day == today { self.st.day } else { e.day };
                match e.minutes {
                    None if self.st.cfg.home.todo => {
                        self.st.todos.push(Todo { text: e.title, done: false, day, picture });
                        self.todos_changed();
                    }
                    m => {
                        let start = day.at(m.unwrap_or(0));
                        self.st.own.push(OwnEvent { title: e.title, start, remind: m.map(|_| start).filter(|s| *s > self.st.now), picture });
                        self.st.day = day;
                        self.events_changed();
                    }
                }
                clear(self);
            }
            Field::Timer => {
                if let Some(s) = quickadd::duration(&text) {
                    clear(self);
                    self.set_field(None);
                    self.timer(s, false);
                }
            }
            Field::WifiPassword => {
                if let Some(ssid) = self.st.wifi_ask.take() {
                    let _ = self.to.net.send(net::Cmd::Connect(ssid, Some(self.st.draft(f).to_string())));
                }
                clear(self);
                self.set_field(None);
                self.dirty |= topic::VIEW;
            }
            Field::Town => {
                if let Some(t) = self.st.towns.first().cloned() {
                    clear(self);
                    self.set_field(None);
                    self.set(|c| c.weather.town = Some(t));
                }
            }
            Field::Calendar => {
                let url = text.replacen("webcal://", "https://", 1);
                if url.starts_with("http://") {
                    self.say("Only addresses that start with https:// work", "");
                } else if url.starts_with("https://") {
                    clear(self);
                    self.set_field(None);
                    self.set(|c| {
                        if !c.feeds.calendars.contains(&url) {
                            c.feeds.calendars.push(url);
                        }
                    });
                }
            }
            Field::Limits => {
                // Explorer copies paths in quotes.
                let from = text.trim().trim_matches('"').to_string();
                if from.starts_with("http://") {
                    self.say("Only addresses that start with https:// work", "");
                } else if from.starts_with("https://") || std::path::Path::new(&from).is_file() {
                    clear(self);
                    self.set_field(None);
                    self.set(|c| {
                        if !c.ai.sources.contains(&from) {
                            c.ai.sources.push(from);
                        }
                    });
                } else if !from.is_empty() {
                    self.say("There is no such file", &from);
                }
            }
            Field::Name | Field::Font | Field::Github => self.set_field(None),
        }
    }
    /// The phone does it, and SyncDeck takes the notification away as Windows would.
    fn press_button(&mut self, id: u32, button: u32) {
        let phone = self.st.note(id).and_then(|n| n.phone.as_ref());
        let Some((tag, name)) = phone.and_then(|p| Some((p.tag.clone(), p.buttons.iter().find(|b| b.0 == button)?.1.clone()))) else { return };
        self.hush(id);
        self.dirty |= topic::NOTES;
        self.deck_tell(bardeck_core::config::DeckApp::Sync, vec!["--press".into(), tag, button.to_string()], &format!("{name}: sent to the phone"));
    }
    /// Open the message with a field below it; a second time closes the field.
    fn reply(&mut self, id: u32, at: At) {
        self.dirty |= topic::NOTES | topic::EDIT;
        if self.st.replying == Some(id) {
            self.st.replying = None;
            return self.set_field(None);
        }
        let place = if self.st.phone_here() { What::Widget(bardeck_core::config::Island::Phone) } else { What::Quick(Quick::Notes) };
        // The list of all notifications in Home is just as good.
        if self.panel() != Some(&place) && (self.st.phone_here() || self.panel() != Some(&What::Home)) {
            self.open(place, Some(at.monitor), None);
        }
        self.st.toast = self.st.toast.take().filter(|t| t.note.id != id);
        self.st.drafts.insert(Field::Reply, TextBox::default());
        self.st.replying = Some(id);
        self.set_field(Some(Field::Reply));
    }
    /// Fields that hold a setting take effect when they are left.
    pub fn commit_field(&mut self) {
        let Some(f) = self.st.field else { return };
        let t = self.st.draft(f).trim().to_string();
        match f {
            Field::Name => self.set(|c| c.general.name = t),
            Field::Font => self.set(|c| c.look.font = t),
            Field::Github => {
                // A pasted address of the profile is fine too.
                let name = t.trim_end_matches('/').rsplit(['/', '@']).next().unwrap_or("").to_string();
                self.set(|c| c.feeds.github = name);
            }
            _ => {}
        }
    }

    /// The colour under the pointer, and the click that takes it.
    pub fn picked(&mut self, p: Option<(bardeck_core::color::Color, i32, i32, bool)>) {
        self.shown.picker = None;
        self.dirty |= topic::VIEW;
        let Some((c, x, y, taken)) = p else { return };
        let hex = c.hex();
        if !taken {
            return self.cursor_tip(hex, x, y);
        }
        self.st.colour = Tone::of(c);
        self.st.colours.retain(|x| *x != hex);
        self.st.colours.insert(0, hex);
        self.st.colours.truncate(COLOURS);
        let _ = bardeck_core::store::save(&util::data_dir().join("colours.json"), &self.st.colours);
        let code = bardeck_core::tints::code(&self.st.cfg.general.colour_code, c);
        if self.st.cfg.general.colour_panel {
            self.open(What::Colour, Some(util::monitor_at(x, y)), None);
        }
        self.copy_colour(code);
    }
    fn copy_colour(&mut self, code: String) {
        self.copy(&code);
        self.keep(StashKind::Text(code.clone()));
        if self.panel() == Some(&What::Colour) {
            self.st.colour_copied = code;
            self.dirty |= topic::VIEW;
        } else {
            self.say("Copied", &code);
        }
    }

    /// To-dos ticked off before today have done their duty.
    pub fn tidy(&mut self) {
        let today = self.st.today();
        let old = self.st.now - 90 * 86400;
        let todos = self.st.todos.extract_if(.., |t| t.done && t.day < today).filter_map(|t| t.picture);
        let gone: Vec<_> = todos.chain(self.st.own.extract_if(.., |e| e.start <= old).filter_map(|e| e.picture)).collect();
        gone.into_iter().for_each(|p| self.drop_picture(Some(p)));
    }
}
