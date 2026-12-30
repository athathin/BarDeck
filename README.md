<p align="center"><img src="docs/icon.png" width="96" alt=""></p>
<h1 align="center">BarDeck</h1>
<p align="center"><b>Your taskbar, rebuilt.</b></p>
<p align="center">
  <a href="https://github.com/athathin/BarDeck/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/athathin/BarDeck?label=release&color=7C5CFF"></a>
  <img alt="Windows 11" src="https://img.shields.io/badge/Windows-11-2B2F3A">
  <a href="LICENSE"><img alt="License" src="https://img.shields.io/github/license/athathin/BarDeck?color=2B2F3A"></a>
</p>
<p align="center">
  <a href="https://github.com/athathin/BarDeck/releases/latest/download/BarDeck-win-x64.exe"><b>Download BarDeck</b></a> ·
  <a href="https://github.com/athathin/BarDeck/releases">All releases</a> ·
  <a href="#build-from-source">Build from source</a> ·
  <a href="https://github.com/athathin/AppDeck#the-deck-apps">The Deck apps</a>
</p>

![BarDeck](docs/images/dark.jpg)

BarDeck takes the place of the Windows 11 taskbar, the Start menu, Alt+Tab and the quick settings: a floating bar of islands, and one pill that grows into whatever you need. One small program written in Rust (about 5 MB), with no browser engine, no account and no administrator rights. When it ends, however that happens, the Windows taskbar comes back.

## Show, Don't Tell

| Feature | Preview |
| :-- | :-- |
| **The bar and its panels**<br>Quick settings, the home panel with music, timer and copied things, the calendar with reminders and to-dos, and Start with search. | <a href="docs/images/dark.jpg"><img src="docs/images/dark.jpg" width="460" alt="The bar and its panels"></a> |
| **Light theme**<br>The same in light, with the weather open. The accent can be yours or follow the wallpaper. | <a href="docs/images/light.jpg"><img src="docs/images/light.jpg" width="460" alt="Light theme"></a> |
| **Clipboard and colour picker**<br>Win+V with pictures you can see, and any colour on the screen in sixteen kinds of code. | <a href="docs/images/clipboard.jpg"><img src="docs/images/clipboard.jpg" width="460" alt="Clipboard and colour picker"></a> |

## Everything it does

- **The bar**: islands for apps, date and weather, memory, processor, graphics cards, disks, network, screen time and more. Drag to reorder; on every screen, top or bottom; it can hide by itself.
- **The pill**: music with a live sound wave, timer, next event with a button to join the call, notifications, finished downloads, login codes to copy, microphone and camera in use. It stays quiet while others see your screen. A click opens the home panel.
- **Start and search** (Win): apps, games, settings, sums, the web, and files on every built-in drive while you type.
- **Windows**: live previews that can be dragged to another screen, Alt+Tab with a filter, parts of the screen (Win+Z), saved window groups.
- **Clipboard** (Win+V), **emoji and GIFs** (Win+.), **screenshots** (Win+Shift+S), **text from the screen** (Win+Shift+T), **screen recording** (Win+Shift+R).
- **Quick settings** (Win+A): Wi-Fi, Bluetooth, sound for each app, brightness (external monitors too), power mode, night light, tray icons.
- **Right-click menus** of the desktop, files and the tray icons of Windows in the same look.
- **The other Deck apps**: the phone and its calls (SyncDeck), tasks and events (PlanDeck), songs, games and questions in the search, Win+E for FileDeck.
- **AI plan limits** and **agents** at a glance, **desktop gadgets**, and brightness, volume and music along the edges of a touchpad.
- **Everything can be switched off**, and each key handed back to Windows.

## Keys

| Keys | What they do |
|---|---|
| <kbd>Win</kbd> | Start and search |
| <kbd>Win</kbd>+<kbd>1</kbd>…<kbd>9</kbd> | that app on the bar; with <kbd>Shift</kbd> a new window |
| <kbd>Win</kbd>+<kbd>A</kbd> | quick settings |
| <kbd>Win</kbd>+<kbd>B</kbd> | focus the first notification-area icon in quick settings. Use the arrows to choose one and <kbd>Shift</kbd>+<kbd>F10</kbd> or the Menu key to open its menu |
| <kbd>Win</kbd>+<kbd>V</kbd> | what you copied; <kbd>Ctrl</kbd>+<kbd>Enter</kbd> copies it without pasting, <kbd>Ctrl</kbd>+<kbd>P</kbd> keeps it, <kbd>Ctrl</kbd>+<kbd>Tab</kbd> shows only pictures, texts or files |
| <kbd>Win</kbd>+<kbd>Shift</kbd>+<kbd>T</kbd> | copy text from the screen |
| <kbd>Win</kbd>+<kbd>Shift</kbd>+<kbd>R</kbd> | record the screen, or stop |
| <kbd>Win</kbd>+<kbd>Shift</kbd>+<kbd>C</kbd> | pick a colour, once it is switched on: PowerToys uses these keys too |
| <kbd>Alt</kbd>+<kbd>Tab</kbd> | windows |
| <kbd>Win</kbd>+<kbd>Tab</kbd> | the same, without holding a key |
| middle click on an app | new window |
| drag a window's preview | move the window there, also to another screen; <kbd>Esc</kbd> puts it back |
| right click | menu; <kbd>Shift</kbd>+right click on a notification-area icon ends its program |

Each of these can be handed back to Windows in the settings.

## Your taskbar always comes back

Replacing a part of the system is only acceptable if it can never leave you without one.

- What the taskbar was like is written down **before** it is hidden.
- A second, tiny process waits for the first. When BarDeck quits, crashes or is killed, even together with its process tree, that one
  puts the taskbar back. After a crash it also starts BarDeck again, unless it had been running for less than a minute.
- No system file is touched, nothing is injected into other programs, no administrator rights are needed.
- If all else fails: `bardeck --restore`.

## Privacy

There is no telemetry and no account. GitHub is asked once a day for a new version, unless you switch that off. Nothing else talks to the network until you switch it on:

| | |
|---|---|
| GIFs, only with a key of your own | what you look for and that key, to [KLIPY](https://klipy.com) |
| Voice typing (Win+H), only while it listens | what you say, to the speech service of Microsoft |
| Weather | what you type to find your town, then its coordinates, to [Open-Meteo](https://open-meteo.com) |
| GitHub activity | your public contributions page, once you enter a user name |
| Calendars | the `.ics` addresses you add |
| Netflix | the number of what you watch, to its public page, once you switch on *Names and pictures from Netflix* |
| TVmaze | the name of a series on Netflix, once you switch on *Names of later episodes* |
| AI plan limits | the `https://` addresses you add, if any |

Login codes are found by looking at notifications on your computer, and stay there. The list of your files stays on your computer (`names.dat`), and so does the clipboard list. Its texts are locked with your Windows account (`stash.dat`); its pictures are ordinary files, so they can be dragged into other programs. It can be switched off, and leaves out what password managers mark as private and what looks like a password or a key. AI plan limits come from files T3 Code and Codex keep on your computer and from the
status line of Claude Code, which you can connect in the settings; BarDeck never signs in anywhere for them. The pictures of
people in notifications come from the list of notifications Windows keeps.

## Limits from anywhere

*Settings → AI limits → Something else* takes the path of a JSON file or an `https://` address. Whatever can write this
can put a limit on the bar:

```json
{
  "name": "Budget",
  "windows": [{ "label": "Tokens", "used": 40, "of": 200, "resets_at": "2027-02-01", "minutes": 43200 }]
}
```

`used` is a percentage unless there is an `of`. `resets_at` is a date or Unix seconds, `minutes` is how long the limit runs; both
may be left out. For several accounts, give a list of these, or `{"accounts": [...]}`. The file is read again every few minutes.

## Known limits

- Virtual desktops stay with Windows.
- Night light has no public interface. Its tile is a switch once night light has been used on the PC; before that it opens the page
  Windows has for it.
- Windows lets no program connect a wireless screen by itself. BarDeck lists them, and a click presses the one you chose in
  the panel of Windows.
- While a program that runs as administrator is in front, Windows keeps its keys from normal programs. The Windows key
  works all the same, because BarDeck takes the keyboard when it goes down. Alt+Tab behaves as usual there.
- Not tried at all: touch screens, input method editors, games in exclusive full screen, ARM64.
- It is young: so far it has run on few computers, all with a recent Windows 11.

## Downloads

- [**BarDeck-win-x64.exe**](https://github.com/athathin/BarDeck/releases/latest/download/BarDeck-win-x64.exe): the latest version for 64-bit Windows 11.
  One file, nothing to install first. Start it to try it out; `BarDeck-win-x64.exe --install` copies it to your programs, with a shortcut.
- [All releases and their notes](https://github.com/athathin/BarDeck/releases).
- `--try` shows it next to the normal taskbar and changes nothing. `--quit` ends it, `--restore` brings the Windows taskbar back, and `--uninstall` (or *Installed apps* in Windows) removes it.
- Windows may say it "protected your PC" the first time, because the file isn't signed with a paid certificate: choose **More info › Run anyway**.

## Updates

BarDeck keeps itself up to date from this page's releases (**Settings › System**, on by default): shortly after it starts, and once a day, it fetches the latest release and puts it in place while you are away from the PC for a moment, never during a game, a film, a call or a recording. A new version that fails to start is swapped back for the one before. After an update the pill says so, and a click shows what is new. With the switch off, GitHub is never asked. [Report a bug, request a feature, or share a thought](https://github.com/athathin/BarDeck/issues/new/choose).

## Build from source

With [Rust](https://rustup.rs) and the Visual Studio C++ build tools:

```powershell
git clone https://github.com/athathin/BarDeck
cd BarDeck
cargo build --release
```

The program is then `target\release\bardeck.exe`. [docs/DESIGN.md](docs/DESIGN.md) explains how it works and why; [CONTRIBUTING.md](CONTRIBUTING.md) says how to change it.

Releases are built and signed on the developer's PC. The app only installs an update with that signature (`<file>.sig`, checked in `crates/platform/src/sign.rs`), whoever put it on GitHub.

## The Deck apps

BarDeck is one of the Deck apps: small Windows (and Android) apps that work offline, in the same look. [AppDeck](https://github.com/athathin/AppDeck) installs and updates all of them.

| | App | What it's for |
| :-: | :-- | :-- |
| <img src="https://raw.githubusercontent.com/athathin/AppDeck/main/docs/icon.png" width="32" alt=""> | [AppDeck](https://github.com/athathin/AppDeck) | One place for all the Deck apps: open, install, update and remove them, PC and phone. |
| <img src="https://raw.githubusercontent.com/athathin/BarDeck/main/docs/icon.png" width="32" alt=""> | **BarDeck** | A floating bar in place of the Windows 11 taskbar, with its own Start, search, Alt+Tab and quick settings. |
| <img src="https://raw.githubusercontent.com/athathin/ChatDeck/main/docs/icon.png" width="32" alt=""> | [ChatDeck](https://github.com/athathin/ChatDeck) | Offline AI chat on your own PC (Ollama), with a Code mode and a memory. |
| <img src="https://raw.githubusercontent.com/athathin/CleanDeck/main/docs/icon.png" width="32" alt=""> | [CleanDeck](https://github.com/athathin/CleanDeck) | Uninstaller that also removes the leftovers, with a backup of everything it removes. |
| <img src="https://raw.githubusercontent.com/athathin/DiskDeck/main/docs/icon.png" width="32" alt=""> | [DiskDeck](https://github.com/athathin/DiskDeck) | Shows what fills your drives as a map of blocks, with clean-up and duplicates. |
| <img src="https://raw.githubusercontent.com/athathin/FileDeck/main/docs/icon.png" width="32" alt=""> | [FileDeck](https://github.com/athathin/FileDeck) | File manager with tabs, two folders side by side, instant search, previews and fast copying. |
| <img src="https://raw.githubusercontent.com/athathin/GameDeck/main/GameDeck/Assets/icon.png" width="32" alt=""> | [GameDeck](https://github.com/athathin/GameDeck) · [for Android](https://github.com/athathin/GameDeck-Android) | Every PC game launcher in one library, with a controller-driven Big Picture mode. |
| <img src="https://raw.githubusercontent.com/athathin/MusicDeck/main/docs/icon.png" width="32" alt=""> | [MusicDeck](https://github.com/athathin/MusicDeck) · [for Android](https://github.com/athathin/MusicDeck-Android) | Music player for your own files, plus streaming from YouTube, SoundCloud and Bandcamp. |
| <img src="https://raw.githubusercontent.com/athathin/NetDeck/main/docs/icon.png" width="32" alt=""> | [NetDeck](https://github.com/athathin/NetDeck) | The devices on your network, watched from the tray, with alerts, health and tools. |
| <img src="https://raw.githubusercontent.com/athathin/PackDeck/main/docs/icon.png" width="32" alt=""> | [PackDeck](https://github.com/athathin/PackDeck) | Archive tool on 7-Zip: open, extract and create .zip, .7z, .rar and more from the right-click menu. |
| <img src="https://raw.githubusercontent.com/athathin/PlanDeck/main/docs/icon.png" width="32" alt=""> | [PlanDeck](https://github.com/athathin/PlanDeck) · [for Android](https://github.com/athathin/PlanDeck-Android) | Notes, tasks, calendar and reminders, with desktop sticky notes and a phone app. |
| <img src="https://raw.githubusercontent.com/athathin/SenseDeck/main/docs/icon.png" width="32" alt=""> | [SenseDeck](https://github.com/athathin/SenseDeck) | Hardware monitor: temperatures, loads, fans, battery and drive health, with history and alerts. |
| <img src="https://raw.githubusercontent.com/athathin/SpecDeck/main/docs/icon.png" width="32" alt=""> | [SpecDeck](https://github.com/athathin/SpecDeck) | Everything that's in your PC, part by part, with upgrade advice and reports that are safe to share. |
| <img src="https://raw.githubusercontent.com/athathin/SyncDeck/main/docs/icon.png" width="32" alt=""> | [SyncDeck](https://github.com/athathin/SyncDeck) · [for Android](https://github.com/athathin/SyncDeck-Android) | Keeps folders in step between your PC and phone over Wi-Fi, plus phone notifications and calls on the PC. |
| <img src="https://raw.githubusercontent.com/athathin/TapDeck/main/docs/icon.png" width="32" alt=""> | [TapDeck](https://github.com/athathin/TapDeck) · [for Android](https://github.com/athathin/TapDeck-Android) | Turns your phone into a button panel for your PC: programs, games, keys and more, one tap each. |
| <img src="https://raw.githubusercontent.com/athathin/TidyDeck/main/docs/icon.png" width="32" alt=""> | [TidyDeck](https://github.com/athathin/TidyDeck) | Boxes on your desktop that keep its files and shortcuts in order. |

## License

[GNU GPL, version 3](LICENSE). BarDeck is a changed version of [Smooth](https://github.com/fursonek/smooth), copyright 2026 Smooth contributors, changed since 25 December 2026 by athathin. The crates `motion`, `shapes` and `compose` can also be used under MIT or Apache 2.0. The libraries in it are listed in [THIRD-PARTY.md](THIRD-PARTY.md). Weather data by [Open-Meteo](https://open-meteo.com), CC BY 4.0.

BarDeck is an independent project, not affiliated with or endorsed by Microsoft.
