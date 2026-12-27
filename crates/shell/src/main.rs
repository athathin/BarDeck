#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod acts;
mod app;
mod around;
mod clips;
mod deck;
mod desk;
mod drop;
mod gifs;
mod guard;
mod icons;
mod input;
mod install;
mod jobs;
mod layout;
mod native;
mod overlay;
mod pick;
mod record;
mod render;
mod search;
mod snip;
mod snooze;
mod state;
mod surface;
mod take;
mod typing;
mod ui;
mod uia;
mod update;
mod vault;
mod views;
mod voice;
mod win;
mod zones;

use bardeck_platform::{taskbar, util};
use std::time::{Duration, Instant};
use windows::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
use windows::Win32::UI::HiDpi::*;

const HELP: &str = "bardeck [option]
  (nothing)     start, or open the settings of the running copy
  --try         start beside the Windows taskbar: nothing is hidden, no keys are taken
  --quit        end the running copy
  --open <what> open an app, a file or an address the way a click in Start does
  --restore     bring the Windows taskbar back
  --install     copy to your programs, with a shortcut
  --uninstall   remove that copy
  --clean-up    undo what was set outside its folder, before another program removes it
  --version";

/// How long to wait for Explorer where there is nothing else to do.
const PATIENCE: Duration = Duration::from_secs(2);

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let arg = |i: usize| args.get(i).map_or("", |s| s.as_str());
    let first = arg(0);
    if matches!(first, "--render" | "--help" | "-h" | "/?" | "--version") {
        // A program without a console can still write to the one it was started from.
        let _ = unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
    }
    let end = |r: windows::core::Result<()>| {
        if let Err(e) = r {
            install::failed(&e);
            std::process::exit(1);
        }
    };
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    match first {
        "" | "--try" => run(first == "--try", false),
        // From the start-up list, and earlier from a task if there is one. The switch in the settings is for both.
        install::STARTUP => {
            if install::autostart() {
                taskbar::await_explorer(Duration::from_secs(30));
                run(false, true);
            }
        }
        "--render" => {
            if let Err(e) = render::run(&args[1..]) {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
        bardeck_platform::record::CHILD => bardeck_platform::record::child(&args[1..]),
        // For FileDeck, which has no list of its own.
        "--names" => {
            if bardeck_platform::names::serve(std::io::stdin().lock(), std::io::stdout().lock()).is_none() {
                // Too old, perhaps. Whoever asked does not wait for a new one, but has it the next time.
                bardeck_platform::names::renew();
                std::process::exit(1);
            }
        }
        "--guard" => guard::detach(arg(1).parse().unwrap_or(0)),
        "--watch" => guard::watch(arg(1).parse().unwrap_or(0)),
        "--open" => {
            let what = arg(1).to_string();
            let (tx, rx) = std::sync::mpsc::channel();
            util::thread("open", move || {
                let _ = tx.send(util::open(&what));
            });
            if !rx.recv().unwrap_or(false) {
                std::process::exit(1);
            }
        }
        "--handover" => update::hand_over(arg(1).parse().unwrap_or(0), arg(2), args.get(3..).unwrap_or_default()),
        "--restore" => {
            bardeck_platform::bubble::restore();
            taskbar::restore();
        }
        "--quit" => {
            // Come back only when it is gone, so that whatever follows can start a new one.
            if let Some(pid) = win::call(win::Call::Quit) {
                guard::ended(pid, Duration::from_secs(10));
            }
        }
        "--install" => end(install::install()),
        "--uninstall" => end(install::uninstall()),
        "--clean-up" => {
            if install::clean_up().is_err() {
                std::process::exit(1);
            }
        }
        "--claude-statusline" => install::claude_line(),
        "--version" => println!("{} {}", bardeck_core::APP, env!("CARGO_PKG_VERSION")),
        "--help" | "-h" | "/?" => println!("{HELP}"),
        other => {
            eprintln!("unknown option: {other}\n{HELP}");
            std::process::exit(2);
        }
    }
}

fn run(trial: bool, startup: bool) {
    let since = Instant::now();
    while !guard::alone() {
        if startup {
            return;
        }
        // The other copy may be about to end. Then this one takes its place.
        match win::call(win::Call::Show) {
            Some(pid) if !guard::ended(pid, Duration::from_millis(1500)) => return,
            _ if since.elapsed() > Duration::from_secs(5) => return,
            _ => std::thread::sleep(Duration::from_millis(50)),
        }
    }
    let var = |k: &str| std::env::var(k).ok();
    let screens = var("BARDECK_SCREEN").map_or(0, |s| s.split(',').filter_map(|n| n.trim().parse::<u32>().ok()).filter(|n| *n < 32).fold(0, |bits, n| bits | 1 << n));
    let how = app::Run { trial, hands_off: var("BARDECK_TEST").is_some(), screens, startup };
    if !trial {
        guard::start();
    }
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |p| {
        let text = format!("{} {}\n{p}\n{}\n", bardeck_core::APP, env!("CARGO_PKG_VERSION"), std::backtrace::Backtrace::force_capture());
        let _ = std::fs::write(util::data_dir().join("crash.txt"), text);
        before(p);
    }));
    match std::panic::catch_unwind(|| app::start(how)) {
        Ok(Ok(())) => {}
        Ok(Err(e)) => {
            taskbar::give_back(PATIENCE);
            install::failed(&e);
            std::process::exit(1);
        }
        Err(_) => {
            taskbar::give_back(PATIENCE);
            std::process::exit(guard::PANIC as i32);
        }
    }
}
