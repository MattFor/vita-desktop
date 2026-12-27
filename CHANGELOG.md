# Changelog

## [1.0.0] - 09:41 CET 27-12-2026

Tested from Linux with one real console (PCH-1000, firmware 3.65): picture and sound with vitastream, buttons, sticks,
FPS mode, front touch, package installation and the file explorer over USB and Wi-Fi. Windows 11 and macOS 15 ran only
with a simulated console, on macOS without the drawing of the picture.

### Added

- A window for a modded PlayStation Vita on USB, for Linux, Windows and macOS.
- An installer for Windows, a disk image for macOS, and a `.deb`, an `.rpm` and an AppImage for Linux.
- The picture and the sound of the console, through the plugin vitastream, in four sizes and in full screen.
- Silence while another window has the focus: the sound fades out and in. `Mute in the background` switches that off.
- Photos as PNG files, and recordings with sound as MP4 files, which need ffmpeg.
- Keyboard, mouse and gamepad as the buttons, the sticks and the touch panels of the console.
- Other keys for the buttons and the sticks, under Keys in Set-up.
- FPS mode: the mouse turns the view and shoots, for games in the first person. F4 starts and ends it. It has keys, a
  sensitivity and a dead zone of its own, under Keys in Set-up.
- A list of the installed applications, to start, end and remove them.
- Installation of VPK packages. A package that can brick the console is refused.
- A file explorer for the console, as a list or as tiles with small pictures. It has a preview, a filter, and places such
  as Saves and Pictures, and names each application beside its ID.
- Copies of files and folders to the computer, and files that open with the program of the computer.
- New folders, renaming, and deletion after a question that says how many files go, and how large they are. Files of the
  system stay protected, and account and licence files are not read. Files whose copy is not whole cannot be deleted or
  renamed.
- Sending of files and folders. A package that can brick the console is not sent.
- A question before files are replaced on either side, with the size and the time of both versions. `Skip` transfers only
  the files that do not exist yet.
- Checks of the cable, the plugins, the picture and the sound, each with what to do when it fails.
- A connection over Wi-Fi for files and applications, with a search for the console. `--vita ADDRESS` starts with it.
- Short animations. `Animations` in Set-up switches them off.
- `--demo`, the app with a simulated console.

[1.0.0]: https://github.com/MattFor/vita-desktop/releases/tag/v1.0.0
