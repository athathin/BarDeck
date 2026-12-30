# Changelog

What changed in each version of BarDeck. The newest version is always on the
[releases page](https://github.com/athathin/BarDeck/releases/latest), and BarDeck installs it by itself (Settings › System).

## 0.1.4 (not released yet)

Changed:
- The middle part of the bar always has the same width, whether it shows a greeting, music, the volume, a timer or the next appointment, so the rest of the bar stands still. Only notifications and calls make it wider. Long titles of songs scroll.
- The clock has a panel of its own, no longer the home panel again: the date and time, the whole month, what is planned on the chosen day, what comes up after it, and your to-dos. One field takes everything: "lunch 13:00", "buy milk" or "remind me 18:00 call mum". Win+Alt+D opens it.
- The home panel is about what goes on now: brightness and volume, music, timer, copied things and notifications. The calendar and the to-dos moved to the clock.
- The home panel keeps one size, whether music plays or not. Only notifications make it taller, when there are more than fit.
- The mouse wheel changes the volume only over the loudspeaker on the bar, and no longer over the clock, the music or the rest of the island.
- Only the menus of Windows itself are shown in BarDeck's look: the desktop, files, and the tray icons that belong to Windows. Every other program shows its own menu, because many draw it themselves and it could never be the same for all.

New:
- Hibernate, between Sleep and Sign out in the power menu, in Win+X and in search, on computers that can do it.
- Reminders: what you add with a time shows up on the bar when it is time, and stays until you choose "Done" or "In 10 min". "Remind me in 20 minutes to…", "tonight at 8:30" and "5 January" work too. Reminders of PlanDeck still come from PlanDeck. To switch them off: Settings › Home panel.
- Pictures for to-dos and reminders: press Ctrl+V in the panel of the clock to add a screenshot or a copied picture, with words or without. It shows small in the list and on the bar when it is time, and a click opens it. It is deleted together with its to-do or reminder.
- Events in the calendars you added are announced 10 minutes before they begin, with a "Join" button when it is a video call (Meet, Teams, Zoom and others). The same button is in the calendar panel. 5 or 30 minutes, or never: Settings › Home panel.
- While others can see your screen, the pill stays quiet: no messages, login codes or reminders on it until you stop sharing. They wait in the home panel. This works with programs that share through Windows, like Discord, with presentations, with a projector that shows the same picture, and with BarDeck's own recording. To switch it off: Settings › Notifications.
- What looks like a password, an access key or a token is no longer kept in the clipboard list. To switch it off: Settings › Privacy.
- A finished download shows in the pill: click to open it, or show it in its folder. Programs are only shown in their folder, never started. To switch it off: Settings › Notifications.
- "Full menu at once" (Settings › Appearance): a right click on the desktop or a file opens the full menu in BarDeck's look, without the short menu of Windows 11 and its "Show more options". Off until you switch it on, and it works once Explorer has started again.
- The desktop's menu has everything in one place: first what the menu of Windows 11 has, in its order and with its icons, then what programs added to the full one. Commands that apps have only in the menu of Windows 11, like PowerRename, are there too.

Fixed:
- The icons for the network, the volume and the notifications on the bar stand equally far apart.
- A message on the computer and one on the phone at the same time no longer push the clock, the network and other parts off the bar. Both get shorter so that everything has room; if that is not enough, the buttons of the phone's app are left out until one of them is gone. They are still in the phone's panel.
- A panel that is open stays open when you take a screenshot with Win+Shift+S or Print Screen, so it can be in the picture. Chosen from a panel, "Screenshot" still closes that panel first.
- The thin line above the bar through which the window behind a maximised browser or terminal could be seen is gone.
- A click on a notification goes to the right place, like the chat the message is from, and no longer only opens the program.
- Login codes: an order number or an amount in the same message is no longer taken for the code.
- A link in a notification can no longer start a search on another computer or a troubleshooter of Windows.
- The volume keys together with Ctrl, Shift or Alt reach the programs that use them as shortcuts.
- Something copied is no longer missed while another program holds the clipboard for a moment.
- One damaged entry no longer empties the whole list of to-dos or events. The others stay, and a copy of the damaged file is kept.
- Sleep works on laptops that only know Modern Standby.
- The memory of a program is the number Task Manager shows, and the power mode shown is the one you chose.
- Timers understand "1h 30", "1h30" and "1:30:00". The calculator understands capitals and "e", and gives no answer where there is none, like 1/(1/0).
- Calendars that write their times with a small "z" are no longer some hours off.
- Maximised windows no longer go behind the bar on a second screen. Windows sometimes ignored the space BarDeck asked for there while it started; BarDeck now looks whether it got it, and asks again.
- A right click on an app or file in Start, on a desktop at the top of Win+Tab, or on a picture or anything else in the clipboard list opens its menu at the pointer, and not in the middle of the panel.
- A right click between the tiles and tray icons of the quick settings opens nothing. Before, a menu came up that was about other things.
- Choosing from a menu shown in BarDeck's look does what it says. Windows often closed the real menu at the click, before BarDeck could pass the choice on.
- Icons of programs like Discord are no longer missing from the panel now and then after BarDeck starts.
- Windows' icon for a microphone in use is gone from the panel: it came and went by chance and did nothing when clicked. BarDeck shows who is listening itself, and a click on that line opens the microphone settings.
- Two quick right clicks count as two. The second one was lost.
- A right click on Discord's icon while its menu is open opens the menu again, and no longer closes the panel.
- Icons that open their menu with the left button, like "Safely Remove Hardware", show it in BarDeck's look and the panel stays. Before, that menu was left behind and the icon stopped answering.

## 0.1.3 (27 Dec 2026)

Fixed:
- Closing or minimising the settings after Start was opened over them gives the keyboard back to the program you were in, and not to the bar.
- The pages in the settings have the same icons as in the other Deck apps, and the plain highlight without sliding, fading or lighting up.
- Uninstalling BarDeck without AppDeck also moves the program itself to the Recycle Bin, wherever it is, and removes its desktop shortcut. Before, only a copy put there with `--install` was deleted.

## 0.1.2 (27 Dec 2026)

Changed:
- The settings are a window of their own, like those of the other Deck apps: with a title bar and a button on the bar, to move, size and minimise. It stays open while you click elsewhere or open Start, a second request brings it up again, and it opens on the page you saw last.
- The list of pages looks like that of the other Deck apps, and its last pages are the same everywhere: Appearance, System (updates, shortcuts on the desktop and in the Start menu, Quit, Uninstall) and Support (donate, GitHub page, report a problem).

## 0.1.1 (27 Dec 2026)

Fixed:
- Removing BarDeck through AppDeck also gives Claude Code its own status line back, instead of leaving it calling a program that is gone.
- A task that starts BarDeck early at sign-in is removed together with it.

## 0.1.0 (27 Dec 2026)

The first version on GitHub.

- **The bar**: islands for apps, date and weather, memory, processor, graphics cards, disks, network, screen time and more. Drag to reorder; on every screen, top or bottom; it can hide by itself.
- **The pill**: music with a live sound wave, timer, next event, notifications, login codes to copy, microphone and camera in use. A click opens the home panel.
- **Start and search** (Win): apps, games, settings, sums, the web, and files on every built-in drive while you type.
- **Windows**: live previews that can be dragged to another screen, Alt+Tab with a filter, parts of the screen (Win+Z), saved window groups.
- **Clipboard** (Win+V), **emoji and GIFs** (Win+.), **screenshots** (Win+Shift+S), **text from the screen** (Win+Shift+T), **screen recording** (Win+Shift+R).
- **Quick settings** (Win+A): Wi-Fi, Bluetooth, sound for each app, brightness (external monitors too), power mode, night light, tray icons.
- **Right-click menus** of the desktop, files and tray icons in the same look.
- **The other Deck apps**: the phone and its calls (SyncDeck), tasks and events (PlanDeck), songs, games and questions in the search, Win+E for FileDeck.
- **AI plan limits** and **agents** at a glance, **desktop gadgets**, and brightness, volume and music along the edges of a touchpad.
- **Everything can be switched off**, and each key handed back to Windows.
- **Updates by itself**, and AppDeck installs it too. Only versions signed by the developer are installed.
