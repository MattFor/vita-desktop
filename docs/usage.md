# Using Vita Desktop

[Installing](install.md) covers the app and the plugins on the Vita. Sound and buttons have run only with the simulated
console of `--demo` so far.

Connect the Vita with a USB data cable and start the app. If something is missing, the app says what it is and what to
do. Set-up lists every check.

## The window

The rail at the left has the sections: Screen, Files, Apps, Transfers and Set-up. In a narrow window it shows only their
pictures, with the names as tooltips.

The two points at the foot of the rail are the computer and the Vita. The line between them says how they are connected,
`USB` or `Wi-Fi`. It is broken while there is no Vita. While files travel, it fills up with their progress. The pointer on
it shows the rest: the size of the picture, the pictures a second, the time of a recording.

## Keys of the app

On macOS, use Command in the place of Ctrl, and Control+Command+F in the place of F11, which shows the desktop there.

| Key               | Does                                      |
|-------------------|-------------------------------------------|
| Ctrl+1 to Ctrl+5  | opens a section                           |
| F2                | takes a photo                             |
| F3                | starts and stops a recording              |
| F11               | turns full screen on and off              |
| Esc               | leaves full screen, or leaves the picture |
| Ctrl+O            | chooses files to send                     |
| Ctrl+Q            | quits                                     |
| Tab and Shift+Tab | go to the next and the previous control   |

## Screen

### Keyboard

Keys go to the Vita while the picture has the focus, which its border shows. Click the picture to give it the focus. Tab
or Esc takes it back.

The keys count by their place on a US keyboard, so they are in the same places on every layout.

| Vita                | Keys                              |
|---------------------|-----------------------------------|
| Directional buttons | arrow keys                        |
| Cross               | X                                 |
| Circle              | C                                 |
| Square              | S                                 |
| Triangle            | D                                 |
| L and R             | Q and E                           |
| Start and Select    | Enter and Backspace               |
| PS                  | P                                 |
| Left stick          | T, F, G, H: up, left, down, right |
| Right stick         | I, J, K, L: up, left, down, right |
| L2 and R2           | 1 and 3                           |
| L3 and R3           | Z and V                           |

L2, R2, L3 and R3 are not on the Vita itself, only on the controller of a PS TV.

### Gamepad

A gamepad works as soon as it is connected. Its buttons act by their place: the lowest of the four is Cross. The shoulder
buttons are L and R, and the triggers are L2 and R2.

### Touch

Drag on the picture with the left mouse button for the front touch panel, and with the right one for the rear.

### Picture size

| Size           | Meaning                                                              |
|----------------|----------------------------------------------------------------------|
| 960x544, light | half as many rows of colour, up to 60 pictures a second; the default |
| 960x544, sharp | all rows of colour, fewer pictures a second                          |
| 864x488        | smaller than the screen of the Vita                                  |
| 480x272        | a quarter of the screen of the Vita                                  |

The size cannot change during a recording.

### Photos and recordings

Both go to the folder `Vita` in the user's pictures folder. `Open captures folder` under Transfers opens it.

A recording is an MP4 file with sound, and needs [ffmpeg](install.md#ffmpeg). If a recording fails, the app keeps the
parts that it has and names them: a `.part.mkv` file has the picture, a `.part.wav` file the sound.

### Vita panel off

This turns off the light of the Vita's own screen. The game runs on. The app turns the screen on again when it quits.

If the app is killed or the computer crashes in that time, the screen of the Vita stays dark. Start the app again, then
check and uncheck `Vita panel off`, or restart the Vita.

## Apps

This is what is installed in `ux0:app`, as tiles or as a list. Choose an application with a click or the arrow keys, then
`Launch`, `Quit` or `Remove…`. Enter and a double click launch it too.

- `Quit` ends the application. What it did not save is lost.
- `Remove…` asks first. It cannot be undone, so back up the saves first.
- `Install package…` reads a VPK package and shows what it found before it installs. A package that can brick the Vita is
  refused.

VitaShell cannot be removed here, because it is what repairs a Vita.

## Transfers

Drop files or folders on the window, or use `Send files…` and `Send folder…`. They go to `Folder on the Vita`,
`ux0:data/from_pc/` at the start. A `.vpk` file is installed and not sent.

- If files exist on the Vita already, the app counts them and replaces nothing. `Replace all 6 files` replaces them, `Skip`
  leaves them.
- The app also looks into a package that is sent as a file, whatever its name is. If it can brick the Vita, it is not
  sent. If a ZIP archive cannot be checked, the app asks first.
- Buttons are paused while files are sent, and the video can lose pictures.

`Open drive` works when [vita-driver](https://github.com/MattFor/vita-driver) has mounted the Vita as a drive.

## Quitting

If something is sent or waits, the app asks before it quits. All transfers are then cancelled.

The window stays open until a recording, a photo or a screenshot is written. Then the app lets every button go and turns
the screen of the Vita on again. If the Vita is busy, this can take up to 15 seconds.

## Options

| Option                    | Meaning                                                          |
|---------------------------|------------------------------------------------------------------|
| `--vita ADDRESS`          | a Vita on Wi-Fi: files and applications, no picture and no sound |
| `--theme light` or `dark` | does not follow the system                                       |
| `--demo`                  | a simulated console                                              |
| `--demo STATE`            | the same with a problem, such as `no-console` or `camera-busy`   |
| `--version`               | prints the version                                               |

VitaCompanion has no password and no encryption. Use Wi-Fi only in a trusted network.

On Windows and macOS, start the app from a terminal to give it options:

```
vita-desktop-windows-x86_64.exe --theme dark
open -a "Vita Desktop" --args --theme dark
```

## Problems

| The app says                             | Do this                                                                     |
|------------------------------------------|-----------------------------------------------------------------------------|
| No PS Vita found                         | Turn the Vita on, and try another cable: some cables only charge.           |
| The Vita is in its normal USB mode       | Install [the plugins](install.md#the-vita).                                 |
| The video plugin is not running          | Press `Start video`. It needs `ur0:tai/vitastream.skprx` on the Vita.       |
| Picture and sound only                   | In `ur0:tai/vitastream.cfg`, set `serial=on`. Restart the Vita.             |
| VitaCompanion does not answer            | Check that `ur0:tai/vitacompanion_usb.txt` exists, then restart the Vita.   |
| No permission to open the Vita's port    | Linux: add the [udev rule](install.md#access-to-the-vita).                  |
| Windows or macOS blocks the camera       | Allow the camera: [Windows](install.md#windows), [macOS](install.md#macos). |
| Another program shows the Vita's picture | Close OBS, the browser or the other viewer.                                 |
| No sound device from the Vita            | Windows and macOS: allow the microphone. Else unplug and connect the Vita.  |

For a report, open `Details`, go to the log at the end of Set-up and press `Copy`. The
[issue form](https://github.com/MattFor/vita-desktop/issues/new/choose) asks for it.
