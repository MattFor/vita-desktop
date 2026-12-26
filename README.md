# Vita Desktop

[![CI](https://github.com/MattFor/vita-desktop/actions/workflows/ci.yml/badge.svg)](https://github.com/MattFor/vita-desktop/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/MattFor/vita-desktop)](https://github.com/MattFor/vita-desktop/releases/latest)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

The screen, sound, controls, files and applications of a PlayStation Vita on a computer, over USB.

![The four tabs of the app with the simulated console: screen, applications, transfers and set-up](docs/images/showcase.png)

Tested from Linux with one real console: the picture with the older udcd_uvc plugin, and the list of applications and
file transfers over Wi-Fi. Sound, buttons, the file explorer and all of Windows 11 and macOS 15 ran only with a simulated
console, on macOS without the drawing of the picture. `vita-desktop --demo` shows it.

## Features

- The picture and sound of the Vita, in a window or full screen. F2 takes a photo, F3 records an MP4 file.
- Keyboard and gamepad are the buttons and sticks, the mouse is a finger on the front or the rear touch panel.
- Starts, ends and removes applications. Before it installs a VPK package, it says what the package can do, and it
  refuses one that can brick the console.
- Explores the files of the Vita as a list or as tiles, with a preview. Copies them both ways, renames and deletes them.
  Nothing is replaced or deleted without a question.
- Set-up checks cable, plugins, picture and sound, and says what to do for each problem.
- Light and dark by the system. Works without a mouse. Each control has a name for screen readers.

PlayStation and PS Vita are trademarks of Sony Interactive Entertainment Inc. This project is not affiliated with or
endorsed by Sony.

## Requirements

- A modded Vita (HENkaku or h-encore) with two plugins:
  [vitastream](https://github.com/devnoname120/vitastream) 2.5 or newer for picture and sound, and
  [VitaCompanion](https://github.com/devnoname120/vitacompanion) 1.13 or newer for the rest.
  [Setting up the Vita](docs/install.md#the-vita) has the steps.
- Linux with glibc 2.39 or newer, Windows 10 or 11, or macOS 14.2 or newer.
- For recordings: `ffmpeg`.

## Install

On Linux:

```sh
curl -LO https://github.com/MattFor/vita-desktop/releases/latest/download/vita-desktop-x86_64.AppImage
chmod +x vita-desktop-x86_64.AppImage
./vita-desktop-x86_64.AppImage
```

For Windows there is a single `.exe`, for macOS a `.dmg`, both on the
[releases page](https://github.com/MattFor/vita-desktop/releases/latest). Neither is signed by a known publisher, so
each system asks once: [docs/install.md](docs/install.md) says what to click.

## Usage

Connect the Vita with a USB data cable and start the app. Set-up shows what is missing.

```sh
vita-desktop                      # the Vita on USB
vita-desktop --vita 192.168.1.20  # files and applications over Wi-Fi; picture and sound need the cable
vita-desktop --demo               # a simulated console
```

VitaCompanion has no password and no encryption: use Wi-Fi only in a trusted network.

Keys, sections and problems: [docs/usage.md](docs/usage.md).

## Building

```sh
git clone https://github.com/MattFor/vita-driver
git clone https://github.com/MattFor/vita-desktop
cd vita-desktop
cargo build --release --locked
```

It needs Rust 1.95, and on Linux the headers of ALSA and udev. [CONTRIBUTING.md](CONTRIBUTING.md) has the rest.

## Contributing

Reports from real consoles help most: [CONTRIBUTING.md](CONTRIBUTING.md).

## License

MIT, see [LICENSE](LICENSE). By [MattFor](https://github.com/MattFor). The font of headings and buttons is Barlow Semi
Condensed, under the [SIL Open Font License](packaging/fonts/OFL.txt).

Sound drift control, light-frame layout, recorder filters, the pad rules and the touch path of the lock screen follow
[vita-pc](https://github.com/marcellomassardo-collab/vita-pc) ([MIT](LICENSE-VITA-PC), Marcello Massardo).
VitaCompanion (MIT) and vitastream (GPL-3) run on the console and are not part of this repo.
