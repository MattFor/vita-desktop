# Changelog

## [Unreleased]

Tested from Linux with one real console: the picture, the list of applications, file transfers, and over Wi-Fi looking
through folders. Sound, buttons, Windows 11 and macOS 15 are tested only with a simulated console, macOS without the
drawing of the picture. The same holds for copying, sending, renaming and deleting in the file explorer.

### Added

- A window for a modded PlayStation Vita on USB, for Linux, Windows and macOS.
- The picture and the sound of the console, through the plugin vitastream, in four sizes and in full screen.
- Photos as PNG files, and recordings with sound as MP4 files, which need ffmpeg.
- Keyboard, mouse and gamepad as the buttons, the sticks and the touch panels of the console.
- A list of the installed applications, to start, end and remove them.
- Installation of VPK packages. A package that can brick the console is refused.
- A file explorer for the console, as a list or as tiles with small pictures. It has a preview, a filter, and places such
  as Saves and Pictures, and names each application beside its ID.
- Copies of files and folders to the computer, and files that open with the program of the computer.
- New folders, renaming, and deletion after a question that says how many files go, and how large they are. Files of the
  system stay protected, and account and licence files are not read.
- Sending of files and folders. An existing file is replaced only after a question, and a package that can brick the
  console is not sent.
- Checks of the cable, the plugins, the picture and the sound, each with what to do when it fails.
- A connection over Wi-Fi for files and applications, with a search for the console. `--vita ADDRESS` starts with it.
- `--demo`, the app with a simulated console.
