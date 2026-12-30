# Kabuk

Kabuk is a desktop shell for Windows 11, written in Rust. It hides the taskbar and puts its own bar on every monitor. It tiles your windows or lets them float, and comes with a launcher, notifications, animated wallpapers, a screen saver and a settings app.

It's for people who like how Hyprland, i3 and waybar feel but stay on Windows for games, Office or work tools. Everything comes in one package, with a settings screen and no pile of config files to set up first.

![The Rıhtım look on a real desktop: a bar across the top, a dock at the bottom and the animated circuit eye wallpaper](docs/images/desktop.png)

Kabuk is at version 1.0.29 and runs on my machine every day. It speaks Turkish and English.

Get it from the [Microsoft Store](https://apps.microsoft.com/detail/9NGK4T6XHF34) or the [latest release](https://github.com/Milvasoft/kabuk/releases/latest).

## If something goes wrong

You should know how to get out before you install. Kabuk hides windows (that's how workspaces work), hides the taskbar and changes the work area. It writes each of those changes to a state file before it makes them, so it can always undo them:

- `Ctrl+Alt+Shift+End` puts everything back and stops Kabuk. This one can't be rebound.
- `kabuk --restore` from any terminal does the same.
- If the shell crashes or someone kills it in Task Manager, a separate watchdog process restores everything by itself within two seconds and starts Kabuk again. If the bar or the window manager stops answering for 15 seconds, the watchdog ends it and does the same. After three restarts in a minute it gives up and tells you.

"Everything" means every hidden window, the taskbar and the work area. It also covers whatever Kabuk changed to match its look: cursors, the screen saver, the wallpaper, Windows' accent colours and other programs' window frames.

## What it does to Windows, and what it doesn't

Explorer stays. Kabuk hides the taskbar window and takes over the tray icons, but Explorer keeps running untouched underneath. When Kabuk exits, your taskbar comes back as it was. When Explorer restarts, the bar takes its space back and the tray icons register again.

Kabuk doesn't load code into other processes. It only uses its own keyboard and mouse hooks, which run inside Kabuk, plus Windows' documented APIs. The one undocumented call left is the `Progman` message that animated wallpapers need to draw behind the desktop icons. If a Windows update breaks it, you get the still version of the wallpaper.

Games are left alone. When a full-screen program covers a monitor, that monitor's bar goes away and tiling pauses. Kabuk also turns its keyboard and mouse hooks off, lowers its own priority, lets go of its GPU device and holds its notices until you're done. Nothing of Kabuk's touches the game's process.

When nothing changes, Kabuk doesn't draw. The clock wakes once a minute. Kabuk collects nothing. By itself it goes online for one thing, a daily look for its own updates that you can turn off; the rest only when you ask it to (see [PRIVACY.md](PRIVACY.md)).

## What you see

Each monitor gets a bar. It shows your workspaces, pinned and open apps (with jump lists on right click), the tray, the clock and date, volume, network, battery, keyboard language, media, and some live numbers: CPU, RAM, GPU temperature and network speed. You can turn off any of these. The bar also has a drawer: drop files on it and drag them out later, instead of parking them on the desktop. Clicking the network, the volume or the clock opens Kabuk's own panels instead of Windows' flyouts.

Windows tile as they open. The default layout is dwindle (each new window splits the space). Master-and-stack is one key away, and any workspace can also be all floating. Drag a window by its title and it floats. Hold Alt and you can move a window with the left button or resize it with the right, grabbing it anywhere. Dialogs, splash screens and windows that can't be resized float by themselves, so they don't break the layout. Programs running as administrator float too, since Kabuk can't move them.

A workspace covers all your monitors: Win+2 switches every screen to workspace 2.

![The app grid, opened with Win+Shift+A over a blurred desktop](docs/images/app-grid.png)

| Key | Does |
| --- | --- |
| `Win+R` | Launcher: apps, open windows, files, bookmarks, a calculator |
| `Win+1…9` / `Win+Shift+1…9` | Go to a workspace / send the window there |
| `Win+arrows` / `Win+Shift+arrows` | Move focus / move the window |
| `Win+F` | Float or tile the window |
| `Win+Y` | Switch between dwindle and master |
| `Win+Tab` | Overview of every workspace |
| `Win+Enter` | Drop-down terminal |
| `Win+Shift+A` | Every app on a full-screen grid |
| `Win+Shift+S` or `PrtSc` | Screenshot |
| `Win+Shift+R` | Screen recording |
| `Win+Shift+T` | Copy text off the screen |
| `Win+F1` | The card with these keys |

Windows' own Win+L, Win+E, Win+V and Win+Space keep working. The three capture keys replace Snipping Tool's while Kabuk runs; a switch in Settings › Screen capture gives them back. You can change any of the other keys in Settings › Shortcuts.

## Screenshots and recordings

Press `Win+Shift+S`, drag, and the picture is on your clipboard and in your Screenshots folder. Hold Ctrl while dragging and the area tightens to what's inside it. You can draw on the screen before you take the picture, or open it in the editor afterwards: pen, shapes, text, blur, crop. Kabuk can also join a long page into one picture as it scrolls, read text and QR codes off the screen, pick a colour, and record an area, a window or a whole monitor with sound. Recordings can be trimmed and turned into GIFs.

All of it happens on your PC. A picture only leaves it when you click share, a Bing search or Copilot.

## Twelve looks

A look changes more than colours. Konsol is a tmux status line at the bottom with an fzf-style launcher coming up from below. Ray is a solid rail on the left. Defter is set in a serif with Roman numerals for workspaces. Rıhtım has a dock. Damla floats three glass capsules at the bottom. Cam is one floating pane of glass along the top. The others are Ada, Çizgi, Devre, Etkinlik, Pano and Izgara. Each comes in dark and light, and you can change the accent colour. Every text, in every look, mode and accent, is held to a 4.5:1 contrast ratio. If you pick an accent that wouldn't be readable, Kabuk adjusts its shade instead of using it as is.

<p>
  <img src="docs/images/look-konsol-en.jpg" width="32%" alt="Konsol: a tmux-style status line along the bottom">
  <img src="docs/images/look-ada-en.jpg" width="32%" alt="Ada: floating capsules on a black desk">
  <img src="docs/images/look-defter-en.jpg" width="32%" alt="Defter: serif type and Roman-numeral workspaces">
</p>

<sub>Konsol, Ada, Defter. These three are drawn renders from the website: the bars are the looks' own, the windows under them are staged.</sub>

The defaults are dark and OLED-minded: black bar, no seconds on the clock, the bar shifting a pixel or two now and then, idle dimming. The animated wallpapers and screen savers are mostly black and pause while the desktop is covered, during a game or on battery.

The settings app has a page for everything above, and every change applies at once. `%APPDATA%\kabuk\kabuk.toml` is still where the settings live, and if you edit it by hand Kabuk picks that up too. An invalid edit gets a notice with the line and column, and the last good configuration stays in use. [config/kabuk.example.toml](config/kabuk.example.toml) lists the keys.

## Installing

Kabuk needs Windows 11. You can get it in three ways:

- Download `kabuk-setup.exe` from the [latest release](https://github.com/Milvasoft/kabuk/releases/latest) and run it. It doesn't need administrator rights. It installs into `%LOCALAPPDATA%\Programs\Kabuk`, adds Kabuk and Kabuk Settings to the Start menu, puts `kabuk` on your `Path`, asks whether to start at sign-in, and starts it. `/S` installs without asking. Settings › About › "Check for updates" tells you when there's a new release, and its setup installs over the running copy.
- Get it from the [Microsoft Store](https://apps.microsoft.com/detail/9NGK4T6XHF34), which handles updates. The Store version can't set cursors, the screen saver or Windows' colours, because Store packages aren't allowed to write those settings ([D89](docs/DECISIONS.md)). Everything else is the same.
- Or start at the website, [kabuk.milvasoft.com](https://kabuk.milvasoft.com).

**If you installed Kabuk 1.0.12 or earlier with `kabuk-setup.exe` or `kabuk --install`:** when your user `Path` was longer than 1023 characters, the setup could not read it and wrote it back with Kabuk's folder alone, so other programs' folders were removed from it, for example Claude Code's `%USERPROFILE%\.local\bin` or npm's `%APPDATA%\npm`. If a command stopped working after installing Kabuk, open Settings › System › About › Advanced system settings › Environment Variables and add those folders to your user `Path` again. From 1.0.13 the setup reads a `Path` of any length, never writes one it could not read, keeps a copy of it in `%LOCALAPPDATA%\kabuk\path-backup.txt` before every change, and warns you when it finds Kabuk's folder alone in it. The Microsoft Store version never changes `Path`.

To uninstall, use Windows' "Installed apps" or run `kabuk --uninstall`. Windows goes back to how it was. Your settings stay in `%APPDATA%\kabuk` in case you come back.

From a terminal, `kabuk msg <command>` drives the running shell (`kabuk msg workspace 3`, `kabuk msg query windows` for JSON). `kabuk --help` lists all the commands.

## Building

You need Windows 11, [Rust](https://rustup.rs) (`x86_64-pc-windows-msvc`), Visual Studio Build Tools (the C++ workload and the Windows SDK) and the WebView2 Runtime, which comes with Windows 11. Node.js is only needed for the design tools and the settings page test.

```powershell
cargo build --release --workspace
```

`target\release` ends up with `kabuk.exe` (the shell), `kabuk-watchdog.exe`, `kabuk-settings.exe` and `kabuk-saver.exe` (the screen saver and the animated wallpapers). To install your build the way the setup would, run `.\kabuk.exe --install` from that folder. `tools/package.ps1` builds the setup itself.

Before you send a change, run the checks:

```powershell
powershell -ExecutionPolicy Bypass -File tools/check.ps1
```

This runs fmt, clippy with warnings as errors, the unit tests, and the Windows integration tests. The integration tests run the real shell on your desktop for a few seconds at a time, so expect test windows and bars to come and go while they run. [docs/TESTING.md](docs/TESTING.md) has the rules.

## More

- [docs/CONTRIBUTING.md](docs/CONTRIBUTING.md): the rules, starting with the ones that keep a user's desktop safe
- [docs/SPEC.md](docs/SPEC.md): what Kabuk does, in detail
- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md): how it's built
- [docs/PLAN.md](docs/PLAN.md): milestones, what was measured and what's still open
- [docs/DECISIONS.md](docs/DECISIONS.md): why things are the way they are

Apache License 2.0, see [LICENSE](LICENSE). Made by Milvasoft.

<a href="https://www.opensourcealternatives.to"><img src="https://www.opensourcealternatives.to/badge-osa.svg" alt="As seen on Open Source Alternatives"></a>
