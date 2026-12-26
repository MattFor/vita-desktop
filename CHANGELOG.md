# Changelog

## [Unreleased]

Tested from Linux with one real console: the picture, the list of applications and file transfers. Sound, buttons,
Windows 11 and macOS 15 are tested only with a simulated console, macOS without the drawing of the picture.

### Added

- A window for a modded PlayStation Vita on USB, for Linux, Windows and macOS.
- The picture and the sound of the console, through the plugin vitastream, in four sizes and in full screen.
- Photos as PNG files, and recordings with sound as MP4 files, which need ffmpeg.
- Keyboard, mouse and gamepad as the buttons, the sticks and the touch panels of the console.
- A list of the installed applications, to start, end and remove them.
- Installation of VPK packages. A package that can brick the console is refused.
- Sending of files and folders. An existing file is replaced only after a question, and a package that can brick the
  console is not sent.
- Checks of the cable, the plugins, the picture and the sound, each with what to do when it fails.
- `--vita ADDRESS` for a console on Wi-Fi, without picture and sound.
- `--demo`, the app with a simulated console.
