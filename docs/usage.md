# Using Vita Desktop

[Installing](install.md) covers the app and the plugins on the Vita. Tested from Linux with one real console over USB
and Wi-Fi; Windows 11 and macOS 15 ran only with the simulated console of `--demo`.

Connect the Vita with a USB data cable and start the app. If something is missing, the app says what it is and what to
do. Set-up lists every check.

## The window

The rail at the left has the sections: Screen, Files, Apps, Transfers and Set-up. In a narrow window it shows only their
pictures, with the names as tooltips.

The two points at the foot of the rail are the computer and the Vita. The line between them says how they are connected,
`USB` or `Wi-Fi`. It has a gap while there is no Vita, and is red when something is wrong. While files travel, it fills up
with their progress. The pointer on it shows the rest: the size of the picture, the pictures a second, the time of a
recording.

`Animations` in Set-up switches the motion of the window off and on. Before it is used, the app follows the animation
setting of a Linux desktop.

## Connecting over Wi-Fi

Files and applications also work over Wi-Fi. The picture and the sound need the cable.

Click `Connect over Wi-Fi…` in Screen, Files, Apps or Set-up. The app searches the network for up to 8 seconds and lists
each Vita that answers. Choose one, or type its address, then click `Connect`. An address can be typed during the search.

- The search asks each address around the one of the computer, in private networks only. It runs when the question opens
  and after `Search again`, never by itself.
- Some networks keep their devices apart, and a search finds nothing there. The router lists the addresses of its devices.
- Only addresses of private networks are allowed, such as `192.168.1.20`: VitaCompanion has no password and no encryption.
  An address of a Tailscale network, `100.64.0.0` to `100.127.255.255`, is allowed too.
- The last address that worked comes first the next time. The app connects to it by itself only with `Connect at start`,
  which is also in Set-up.
- When a Vita is connected with the cable, the app changes to it as soon as nothing is being transferred.
- When the Vita does not answer any more, the app tries it once more. Then it offers `Connect again`.
- With two Vitas in one network, reserve an address for each one in the router. The app does not always notice that an
  address went from one Vita to the other.

If a connection breaks, over Wi-Fi or USB, the app does nothing more by itself: the next Vita can be another one with the
same files. Questions close, and what waits stops. `Try again` under Transfers asks every question again.

## Keys of the app

On macOS, use Command in the place of Ctrl, and Control+Command+F in the place of F11, which shows the desktop there.

| Key               | Does                                                          |
|-------------------|---------------------------------------------------------------|
| Ctrl+1 to Ctrl+5  | opens a section                                               |
| F2                | takes a photo; in Files, it renames                           |
| F3                | starts and stops a recording                                  |
| F4                | starts and ends FPS mode in Screen                            |
| F11               | turns full screen on and off                                  |
| Esc               | ends FPS mode, then leaves full screen, or leaves the picture |
| Ctrl+O            | chooses files to send                                         |
| Ctrl+Q            | quits                                                         |
| Tab and Shift+Tab | go to the next and the previous control                       |

## Screen

### Keyboard

Keys go to the Vita while the picture has the focus, which its border shows. Click the picture to give it the focus. Tab
or Esc takes it back.

The keys count by their place on a US keyboard, so they are in the same places on every layout. These are the defaults:

| Vita                | Keys                              |
|---------------------|-----------------------------------|
| Directional buttons | arrow keys, or W, A, S, D         |
| Cross               | X, or the space bar               |
| Circle              | C                                 |
| Square              | Z                                 |
| Triangle            | V                                 |
| L and R             | Q and E                           |
| Start and Select    | Enter and Backspace               |
| PS                  | P                                 |
| Left stick          | T, F, G, H: up, left, down, right |
| Right stick         | I, J, K, L: up, left, down, right |
| L2 and R2           | 1 and 3                           |
| L3 and R3           | 2 and 4                           |

L2, R2, L3 and R3 are not on the Vita itself, only on the controller of a PS TV.

To change a key, open Set-up and go to `Keys`:

1. Click a key, or a free place. Each button and each direction of a stick has up to two keys.
2. Press the new key. Delete only takes the old one away, and Esc changes nothing.

A key has one use: the button that had it before loses it. Esc, Tab, Delete, Ctrl, Alt, Cmd and the F keys belong to the
app. Only FPS mode gives Tab to the Vita. `Reset keys` brings the defaults back.

### Gamepad

A gamepad works as soon as it is connected. Its buttons act by their place: the lowest of the four is Cross. The shoulder
buttons are L and R, and the triggers are L2 and R2.

### Touch

Drag on the picture with the left mouse button for the front touch panel, and with the right one for the rear.

### FPS mode

This mode is for games in the first person, such as Killzone: Mercenary. The mouse is the right stick, so it turns the
view. It needs the picture and the buttons.

1. Click `FPS mode` under the picture, or press F4. The pointer disappears, and the mouse belongs to the game.
2. To get the pointer back, press F4 again, or Esc. Another window, another section, a question or a lost Vita also ends
   the mode. Every key and stick is let go then.

| Vita                | In FPS mode                                     |
|---------------------|-------------------------------------------------|
| Right stick         | the mouse, or I, J, K, L                        |
| Left stick          | W, A, S, D                                      |
| R and L             | the left and the right mouse button, or E and Q |
| Directional buttons | arrow keys                                      |
| Select              | Backspace or Tab                                |

The other keys are the same as without the mode. The mode has keys of its own: choose `FPS mode` at `Keys` in Set-up. To
give a mouse button to a button of the Vita, click its place, then press the mouse button on the same place.

Two settings are above these keys:

- `Sensitivity`: how far the view turns for a move of the mouse. 20 more is twice as far.
- `Dead zone`: the part of the stick that the game ignores. If a slow mouse does not turn the view, raise it. If the
  view jumps with the smallest move, lower it.

A stick turns the view no faster than the game allows. After a very fast move, the view goes on for at most a tenth of a
second, and the rest is lost. A higher sensitivity in the game itself makes the view follow faster.

The mouse does not touch the panels in this mode. Some menus react only to a touch, such as those of Killzone: Mercenary.
Press F4, click in the menu, then press F4 again. This also works in full screen.

### Picture size

| Size           | Meaning                                                              |
|----------------|----------------------------------------------------------------------|
| 960x544, light | half as many rows of colour, up to 60 pictures a second; the default |
| 960x544, sharp | all rows of colour, fewer pictures a second                          |
| 864x488        | smaller than the screen of the Vita                                  |
| 480x272        | a quarter of the screen of the Vita                                  |

The size cannot change during a recording.

### Sound

The sound fades out while another window has the focus. `Mute in the background` beside the volume switches that off. A
recording keeps the sound in both cases, also with `Mute`.

### Photos and recordings

Both go to the folder `Vita` in the user's pictures folder. `Open captures folder` under Transfers opens it.

A recording is an MP4 file with sound, and needs [ffmpeg](install.md#ffmpeg). If a recording fails, the app keeps the
parts that it has and names them: a `.part.mkv` file has the picture, a `.part.wav` file the sound.

### Vita panel off

This turns off the light of the Vita's own screen. The game runs on. The app turns the screen on again when it quits, and
when a lost connection comes back.

If the app is killed or the computer crashes in that time, the screen of the Vita stays dark. Start the app again, then
check and uncheck `Vita panel off`, or restart the Vita.

## Files

This is what is on the Vita. At the left are the places, in the middle the open folder, at the right a preview of the
chosen file. A narrow window leaves the places and the preview out.

Click the free part of the path to type another one. `More`, a right click or Shift+F10 opens the menu.

| Key                            | Does                                                               |
|--------------------------------|--------------------------------------------------------------------|
| Arrow keys, Home, End, Page Up | go through the files; with Shift, they choose more than one        |
| Space                          | adds the file to the chosen ones, or takes it away                 |
| Ctrl+A, Esc                    | choose all, and none                                               |
| Letters and digits             | filter the folder: only names with this text show                  |
| Enter                          | opens a folder or a file                                           |
| Backspace or Alt+Up            | goes one folder up; while there is a filter, Backspace shortens it |
| Alt+Left and Alt+Right         | go back and forward, as the side buttons of the mouse do           |
| F2                             | renames                                                            |
| Delete                         | deletes, after a question                                          |
| Ctrl+S                         | copies to the computer                                             |
| Ctrl+C                         | copies the path as text                                            |
| F5                             | reads the folder again                                             |

- `Copy to computer…` copies files and whole folders. If something with these names exists on the computer, the app
  [asks first](#files-that-exist). A file appears under its name only when it is whole.
- Over USB the Vita does not tell when a file changed. The app reads saves and files up to 4 MB twice there, because an
  application can write to them during the copy. It names the number of larger files that it read only once.
- A picture, sound, film, text or PDF file opens with the program of the computer. It is a copy that cannot be changed,
  and nothing goes back to the Vita. Other files can be programs, so they do not open here.
- `Send files…` sends into the open folder. Files that are dropped on a folder go into that one. If the folder is gone,
  nothing is sent.
- `Install…` installs a `.vpk` file that is on the Vita, with the same check as a package from the computer.
- `Delete…` counts first, then asks. The question says how many files go, and how large they are. There is no undo. If the
  files change before the answer, the app deletes nothing and asks again. Over Wi-Fi it compares names, sizes and times.
  Over USB the Vita tells no times, so a file with new contents and the same size counts as the same.
- While a copy to the computer is not whole, its files cannot be deleted or renamed, and its application cannot be removed
  or replaced by a package. That also holds for a copy that failed or was cancelled, for one that left files with `Skip`,
  and while the dialog for its folder is open. A later copy of everything settles it. To go on without the copy, use
  `Clear finished` under Transfers. It also cancels an open dialog.
- `Pin to the places` in the menu of a folder keeps it at the left.

A lock marks what the app does not rename or delete: files of the system, plugins and VitaShell. The pointer on it shows
the reason. The app does not read or copy account and licence files, and leaves them out of a folder that it copies.

Over USB, the Vita does not tell when a file changed, so the column `Changed` shows only over Wi-Fi. The column `Size`
shows only in a folder that has files.

A deleted folder in `ux0:app` leaves the icon of the application on the home screen. `Remove…` under Apps takes both away.

## Apps

This is what is installed in `ux0:app`, as tiles or as a list. Choose an application with a click or the arrow keys, then
`Launch`, `Quit` or `Remove…`. Enter and a double click launch it too.

- `Quit` ends the application. What it did not save is lost.
- `Remove…` asks first. It cannot be undone, so back up the saves first.
- `Install package…` reads a VPK package and shows what it found before it installs. A package that can brick the Vita is
  refused.
- A package for an installed application can replace its whole folder in `ux0:app`. To keep files that were added there,
  copy them first.

VitaShell cannot be removed here, because it is what repairs a Vita.

## Transfers

Everything on its way shows here, also what Files copies and deletes, with its progress and `Cancel`.

Drop files or folders on the window, or use `Send files…` and `Send folder…`. They go to `Folder on the Vita`,
`ux0:data/from_pc/` at the start. A `.vpk` file is installed and not sent. While Files is open, they go to the open folder.

- If something exists already, the app [asks first](#files-that-exist).
- The app also looks into a package that is sent as a file, whatever its name is. If it can brick the Vita, it is not
  sent. If a ZIP archive cannot be checked, the app asks first.
- Buttons are paused while files are sent, copied or deleted, and the video can lose pictures.

`Open drive` works when [vita-driver](https://github.com/MattFor/vita-driver) has mounted the Vita as a drive.

### Files that exist

Before a file is replaced, on the Vita or on the computer, the app asks. The question shows the size of both versions
and, where it is known, when they were changed.

| Answer    | What it does                                                               |
|-----------|----------------------------------------------------------------------------|
| `Replace` | replaces these files and transfers all others                              |
| `Skip`    | leaves these files and transfers all others; the app says how many it left |
| `Cancel`  | transfers nothing; `Try again` under Transfers asks again                  |

- The app also asks before it adds files to a folder that is not empty. Files that are only there stay.
- End an application before its files are replaced: the app does not see every change that is made during the transfer.
- The answer is for the files that the question showed. If one of them changes before its own transfer begins, it stays,
  and the app asks again. Over USB only a new size counts as a change.
- A file that appears during the transfer stays, and gets a question of its own.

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

`--vita` also takes a name in the network. The app looks for this Vita until it answers, and does not change to the cable.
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
| Waiting for VitaCompanion                | Wait up to half a minute after a start of the Vita.                         |
| VitaCompanion does not answer            | Check that `ur0:tai/vitacompanion_usb.txt` exists, then restart the Vita.   |
| No Vita answers at this address          | Wake the Vita, and check that its Wi-Fi is on and in the same network.      |
| No permission to open the Vita's port    | Linux: add the [udev rule](install.md#access-to-the-vita).                  |
| Windows or macOS blocks the camera       | Allow the camera: [Windows](install.md#windows), [macOS](install.md#macos). |
| Another program shows the Vita's picture | Close OBS, the browser or the other viewer.                                 |
| No sound from the Vita                   | Windows and macOS: allow the microphone. Else unplug and connect the Vita.  |

For a report, open `Details`, go to the log at the end of Set-up and press `Copy`. The
[issue form](https://github.com/MattFor/vita-desktop/issues/new/choose) asks for it.
