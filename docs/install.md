# Installing

The [releases page](https://github.com/MattFor/vita-desktop/releases/latest) has a file for each system, and
`SHA256SUMS`. Then prepare [the Vita](#the-vita) once.

| System            | File                                                                               |
|-------------------|------------------------------------------------------------------------------------|
| Debian and Ubuntu | [`vita-desktop-amd64.deb`](#debian-ubuntu-and-fedora)                              |
| Fedora            | [`vita-desktop-x86_64.rpm`](#debian-ubuntu-and-fedora)                             |
| Other Linux       | [`vita-desktop-x86_64.AppImage`](#the-appimage), or [the tarball](#the-tarball)    |
| Windows 10 and 11 | [`vita-desktop-windows-setup.exe`](#windows), or `vita-desktop-windows-x86_64.exe` |
| macOS 14.2        | [`vita-desktop-macos.dmg`](#macos), for Intel and Apple silicon                    |

The files for Linux and Windows are for 64-bit PCs (x86-64).

No package has a signature that the system knows, because that needs a paid account. Windows and macOS ask once before
they start the app.

## Linux

It needs glibc 2.35 or newer (Ubuntu 22.04, Debian 12, Fedora 36), and a graphics driver with Vulkan or OpenGL.

### Debian, Ubuntu and Fedora

The package brings the entry in the applications menu and [the access to the Vita](#access-to-the-vita). On Debian and
Ubuntu:

```sh
curl -LO https://github.com/MattFor/vita-desktop/releases/latest/download/vita-desktop-amd64.deb
sudo apt install ./vita-desktop-amd64.deb
```

On Fedora:

```sh
sudo dnf install https://github.com/MattFor/vita-desktop/releases/latest/download/vita-desktop-x86_64.rpm
```

A newer version installs over the older one with the same commands. To remove it, run `sudo apt remove vita-desktop` or
`sudo dnf remove vita-desktop`.

### The AppImage

One file that runs without an installation:

```sh
curl -LO https://github.com/MattFor/vita-desktop/releases/latest/download/vita-desktop-x86_64.AppImage
chmod +x vita-desktop-x86_64.AppImage
./vita-desktop-x86_64.AppImage
```

It needs ALSA's library `libasound.so.2`. Programs such as AppImageUpdate can update it.

### The tarball

It brings an entry in the applications menu:

```sh
curl -LO https://github.com/MattFor/vita-desktop/releases/latest/download/vita-desktop-linux-x86_64.tar.gz
tar -xzf vita-desktop-linux-x86_64.tar.gz -C ~/.local
```

The program is then `~/.local/bin/vita-desktop`. To remove it:

```sh
rm ~/.local/bin/vita-desktop
rm -r ~/.local/share/vita-desktop ~/.local/share/licenses/vita-desktop
find ~/.local/share -name 'com.mattfor.VitaDesktop.*' -delete
```

### Access to the Vita

Buttons and files over USB need a udev rule. It lets the user at this computer open the Vita's serial port, and no one
else. The `.deb` and the `.rpm` bring it, and so do the packages of
[vita-driver](https://github.com/MattFor/vita-driver). For the AppImage and the tarball, save this line as
`/etc/udev/rules.d/70-ps-vita.rules`:

```
ACTION!="remove", SUBSYSTEM=="tty", ATTRS{idVendor}=="054c", ATTRS{idProduct}=="133[78]", TAG+="uaccess", ENV{ID_MM_DEVICE_IGNORE}="1"
```

Then run `sudo udevadm control --reload`, and unplug and connect the Vita. Set-up has the line with a button that
copies it.

The picture needs no rule on a desktop with systemd-logind or elogind. Elsewhere, add the user to the group `video`.

## Windows

Open `vita-desktop-windows-setup.exe`. It installs Vita Desktop for the current user, with an entry in the Start menu,
and needs no administrator rights. A newer version installs over the older one: close the app first.

Windows does not know the publisher and shows a warning of SmartScreen. Click `More info`, then `Run anyway`.

`vita-desktop-windows-x86_64.exe` is the whole program in one file that needs no installation.

The Vita needs no driver. Its picture arrives as a camera and its sound as a microphone, so both must be allowed: in
Settings, Privacy & security, Camera and Microphone, turn on the access for desktop apps.

To remove the app, open Settings, Apps, Installed apps, and uninstall Vita Desktop there. This deletes its settings too.
Photos and recordings stay. To remove the single file, delete it. The licences of its parts are in
`vita-desktop-licenses.txt` of the same release.

## macOS

Open the disk image and drag Vita Desktop onto Applications.

macOS does not know the developer and refuses the first start. Open System Settings, Privacy & Security, scroll down and
click `Open Anyway` next to Vita Desktop. Then open the app again.

When a Vita is connected, macOS asks for the camera and the microphone, because the picture and the sound of the Vita
arrive that way. Allow both. The app opens no other camera and no other microphone. macOS can ask again after an update.

To remove the app, drag it to the Trash.

## ffmpeg

Recordings need the program `ffmpeg`. Everything else works without it.

| System  | Command                              |
|---------|--------------------------------------|
| Debian  | `sudo apt install ffmpeg`            |
| Windows | `winget install --id=Gyan.FFmpeg -e` |
| macOS   | `brew install ffmpeg`                |

On other Linux systems the package is called `ffmpeg` too. On Windows, `ffmpeg.exe` can also be in the folder of the app.

## The Vita

The Vita needs HENkaku or h-encore, and two plugins. They are the work of others and are not part of this app.

| Plugin                                                         | Does                            | Version | Licence |
|----------------------------------------------------------------|---------------------------------|---------|---------|
| [vitastream](https://github.com/devnoname120/vitastream)       | the picture and the sound       | 2.5     | GPL-3   |
| [VitaCompanion](https://github.com/devnoname120/vitacompanion) | buttons, files and applications | 1.13    | MIT     |

### With Vita Setup

[Vita Setup](https://github.com/MattFor/vita-setup) installs both plugins on the console with a dated backup of
`config.txt` and an undo. Turn on `Enable Unsafe Homebrew` in HENkaku Settings first.

1. In VitaShell, press Left + Circle and scan the QR code on
   [vita.mattfor.com/set-up](https://vita.mattfor.com/set-up/). Without a camera (such as a PlayStation TV), copy
   [`vita-setup.vpk`](https://github.com/MattFor/vita-setup/releases/latest/download/vita-setup.vpk) to the console and
   open it in VitaShell.
2. Confirm the install (VitaShell warns that the app has full permissions), then start Vita Setup from the home screen.
3. Choose the option with picture and sound, read what changes, confirm and restart the Vita.

### By hand

1. Download `vitastream.skprx` from vitastream, and `vitacompanion.suprx` and `vitacompanion_kernel.skprx` from
   VitaCompanion.
2. With VitaShell, copy the three files to `ur0:tai/`.
3. Save a copy of `ur0:tai/config.txt` outside of that folder, then add the plugins to it. If the memory card has a file
   `ux0:tai/config.txt`, the Vita reads that one instead: then change that. Keep the lines that are there, except an older
   video plugin such as `udcd_uvc.skprx`. Two of them must never load together, so put a `#` before its line:

   ```
   *KERNEL
   ur0:tai/vitacompanion_kernel.skprx
   ur0:tai/vitastream.skprx

   *main
   ur0:tai/vitacompanion.suprx
   ```

4. In VitaShell, create the empty file `ur0:tai/vitacompanion_usb.txt`. It lets VitaCompanion use the cable. If
   `ur0:tai/vitastream.cfg` exists and has `serial=off`, change that to `serial=on` first: else VitaCompanion takes the
   cable away from the picture.
5. Restart the Vita.

While the plugins use the cable, Content Manager and the USB mode of VitaShell cannot. To get them back, delete
`vitacompanion_usb.txt`, take the line of vitastream out of `config.txt`, and restart the Vita.

Take the cable out before the Vita sleeps: with vitastream, sleep can fail while the cable is in.

A mistake in `config.txt` can stop the Vita from starting its plugins. Hold L while it starts: then it loads none, and
the file can be corrected.

VitaCompanion needs about 1.4 MiB of the home screen's memory. With many other plugins under `*main`, that memory can run
out: file transfers fail, and parts of the home screen may be missing. Then take other plugins out of `*main`, and
restart the Vita.
