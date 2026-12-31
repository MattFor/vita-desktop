# Vita Desktop

[![CI](https://github.com/MattFor/vita-desktop/actions/workflows/ci.yml/badge.svg)](https://github.com/MattFor/vita-desktop/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/MattFor/vita-desktop)](https://github.com/MattFor/vita-desktop/releases/latest)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
![|](https://img.shields.io/badge/-6e7681?style=flat)
[![Discord](https://img.shields.io/badge/Discord-5865F2?logo=discord&logoColor=white)](https://discord.gg/T2yNra8A9x)
[![Ko-fi](https://img.shields.io/badge/Ko--fi-FF5E5B?logo=kofi&logoColor=white)](https://ko-fi.com/mattfor)

Control a modded PlayStation Vita from a computer: files and applications over Wi-Fi or USB, screen, sound and buttons over USB.

![The app with a simulated console: the screen, the pictures and applications in the file explorer, a copy that fills the gold line, and the question before an installation](docs/images/story.gif)

**[vita.mattfor.com](https://vita.mattfor.com/)** covers this app, [Vita Driver](https://github.com/MattFor/vita-driver),
[Vita MCP](https://github.com/MattFor/vita-mcp) and [Vita Setup](https://github.com/MattFor/vita-setup).

Tested on Linux with one real console (PCH-1000, 3.65): picture and sound with vitastream, buttons, sticks, FPS mode,
front touch, packages and the file explorer over USB and Wi-Fi. Windows 11 and macOS 15 ran only with a simulated
console, on macOS without drawing the picture. `vita-desktop --demo` shows it.

## Features

- Screen and sound over USB, in a window or full screen. F2 takes a photo, F3 records MP4.
- Keyboard, gamepad and mouse for buttons, sticks and both touch panels. F4 starts FPS mode, with custom keys in Set-up.
- Starts, ends and removes applications. Inspects VPK packages before installing and refuses packages that can brick the
  console.
- Visual file explorer (list or tiles) with icons, previews, two-way copy, rename and delete. Asks before replacing or
  deleting anything.
- Set-up checks cable, plugins, picture and sound, and gives the next step for each fault.
- Follows system light or dark theme, keyboard navigable, with screen-reader labels.

PlayStation and PS Vita are trademarks of [Sony Interactive Entertainment](https://sonyinteractive.com/en/) Inc. Not affiliated with or endorsed by Sony.

## Requirements

- Modded Vita with [vitastream](https://github.com/devnoname120/vitastream) 2.5+ and
  [VitaCompanion](https://github.com/devnoname120/vitacompanion) 1.13+.
  [Vita Setup](https://github.com/MattFor/vita-setup) installs both from the QR code on
  [vita.mattfor.com/set-up](https://vita.mattfor.com/set-up/), or see [docs/install.md](docs/install.md#the-vita).
- Linux (glibc 2.35+), Windows 10 or 11, or macOS 14.2+. Recordings need `ffmpeg`.

## Install

On Linux:

```sh
curl -LO https://github.com/MattFor/vita-desktop/releases/latest/download/vita-desktop-x86_64.AppImage
chmod +x vita-desktop-x86_64.AppImage
./vita-desktop-x86_64.AppImage
```

The [releases page](https://github.com/MattFor/vita-desktop/releases/latest) also has `.deb`, `.rpm`, a tarball,
Windows installers (`setup.exe`, single `.exe`) and a macOS `.dmg`. Windows and macOS builds are unsigned:
[docs/install.md](docs/install.md) shows what to click.

## Usage

Start the app, then plug in USB or click `Connect over Wi-Fi…`.

```sh
vita-desktop                      # USB
vita-desktop --vita 192.168.1.20  # Wi-Fi (files and applications only)
vita-desktop --demo               # simulated console
```

VitaCompanion has no password or encryption: use Wi-Fi only on a trusted network. Keys and problems:
[docs/usage.md](docs/usage.md).

## Contributing

Building from source and contributing: [CONTRIBUTING.md](CONTRIBUTING.md). Reports from real consoles help most.

## License

MIT, see [LICENSE](LICENSE). By [MattFor](https://github.com/MattFor). The font of headings and buttons is [Barlow Semi
Condensed](https://github.com/jpt/barlow), under the [SIL Open Font License](packaging/fonts/OFL.txt).

Sound drift control, light-frame layout, recorder filters, the pad rules and the touch path of the lock screen follow
[vita-pc](https://github.com/marcellomassardo-collab/vita-pc) ([MIT](LICENSE-VITA-PC), [Marcello Massardo](https://github.com/marcellomassardo-collab)).
[VitaCompanion](https://github.com/devnoname120/vitacompanion) (MIT) and [vitastream](https://github.com/devnoname120/vitastream) (GPL-3) run on the console and are not part of this repo.
