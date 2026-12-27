# Contributing

The app has run with one real console only, from Linux, so a report from another one helps as much as code. The issue
forms ask for what is needed.

## Building

Rust 1.95 or newer:

```sh
git clone https://github.com/MattFor/vita-desktop
cd vita-desktop
cargo run -- --demo
cargo test
```

| System  | Also needed                                                                                   |
|---------|-----------------------------------------------------------------------------------------------|
| Linux   | the headers of ALSA and udev, on Debian and Ubuntu `libasound2-dev libudev-dev`               |
| Windows | Visual Studio's build tools, or for the target `x86_64-pc-windows-gnu` a MinGW with `windres` |
| macOS   | Apple's command line tools                                                                    |

The tests need no console, no screen and no camera. They run against the simulated console of vita-driver and a
synthetic picture. The tests of the recorder run ffmpeg, and are skipped without it.

`--demo STATE` shows the app in one of the states that a real console can be in, such as `no-console` or `camera-busy`.
A wrong name prints the list.

| Path                         | Contents                                                                |
|------------------------------|-------------------------------------------------------------------------|
| `src/state.rs`               | what is wrong, and the one next step, as a table that is tested in full |
| `src/text.rs`                | every word that the app shows                                           |
| `src/capture/`               | the camera of each system; the only place with `unsafe`                 |
| `src/video/`, `src/audio.rs` | the picture on the graphics card, the sound                             |
| `src/console.rs`             | the one thread that talks to the console                                |
| `src/files.rs`               | what the explorer knows without a window: order, filter, what is locked |
| `src/console/files.rs`       | copying to the computer, deleting, small pictures                       |
| `src/app/`                   | the window, a file for each section of the rail                         |
| `src/app/look.rs`            | the colours of both themes and the fonts                                |
| `src/app/kit.rs`, `glyph.rs` | the parts that every section is made of                                 |
| `src/app/motion.rs`          | all motion: its times, its curve and the switch                         |
| `src/demo.rs`                | `--demo`, which the tests of the window use too                         |

## Rules

- A camera that is not the console's is never opened.
- Every wait has an end, and data from the console never causes a panic.
- Nothing on the console or the computer is replaced or deleted without a question, nor because of an old listing: look
  again before each change. `vita_link::path` says what is protected; `Access::System` is not used.
- A name from the console is data. `text::name` makes it safe to show, `vita_link::ops::local_name` to write.
- A new text goes into `src/text.rs`, a problem says what to do next, and each control has a name for screen readers.
- vitastream is GPL-3. Take facts from it, not code.

## The look

The window looks like a circuit board, because the app is the wire between a computer and a console.

- Colours come from `look::board`, parts from `kit`. A test keeps every text at a contrast of 4.5:1 and every outline of a
  control at 3:1.
- Gold means one thing: live or chosen. A gold button is the one next step. Red is for errors and for what deletes.
- Lines are straight or turn at 45 degrees. Sheets, tiles and pictures have one cut corner at the top right; all other
  corners are square. A pad is a disc with a hole.
- No shadow, no gradient, no transparency at rest and no decoration.
- Motion shows what changed, in 90 to 260 ms and without a bounce. It comes from `motion.rs`, and nothing waits for it:
  a click counts at the final place from the first frame. The picture of the console does not move. At rest the app draws
  no frames.
- Names of sections, headings and buttons are in Barlow Semi Condensed. Everything that comes from the console, and
  everything to read, is in the system's font. No text is smaller than 13 px, no control lower than 28 px.
- A glyph is a few lines on a grid of 16 in `glyph.rs`. A button with only a glyph has a tooltip and a name.
- A change is looked at in both themes, at 480x360 and at 980x680, and at a scale of 1.5.

`packaging/fonts/` has the two weights of the font from [google/fonts](https://github.com/google/fonts), folder
`ofl/barlowsemicondensed`, with their licence and checksums.

## Before a pull request

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo clippy --all-targets --target x86_64-pc-windows-gnu -- -D warnings
cargo clippy --all-targets --target aarch64-apple-darwin -- -D warnings
scripts=".github/bump-version packaging/icon/make packaging/licenses packaging/linux/package packaging/linux/postinstall
packaging/linux/stage packaging/linux/test packaging/macos/package packaging/windows/package"
shellcheck $scripts && shfmt -d -i 4 -ci -bn $scripts
npx prettier@3.9.6 --check .
cargo deny check
```

The runs for Windows and macOS need only the Rust target (`rustup target add`), no linker.

Commit messages: imperative, sentence case, no full stop, under 72 characters (`Close the camera when the tab changes`).
Put formatting-only changes in their own commit and user-visible changes under `## [Unreleased]` in `CHANGELOG.md`.

## Packages

`release.yml` builds them. By hand, after `cargo build --release --locked`:

| System  | Command                                                          | Result                                                                                               |
|---------|------------------------------------------------------------------|------------------------------------------------------------------------------------------------------|
| Linux   | `packaging/linux/package target/release/vita-desktop dist`       | the AppImage, the tarball, the `.deb` and the `.rpm`                                                 |
| Windows | `packaging/windows/package target/release/vita-desktop.exe dist` | the installer; the `.exe` alone is the whole program too, if built with `+crt-static` as the CI does |
| macOS   | `packaging/macos/package dist target/release/vita-desktop`       | the disk image                                                                                       |

The Linux program runs with the glibc of the system that built it, and newer ones. Build it on Ubuntu 22.04.

`packaging/linux/test` and `packaging/windows/test.ps1` install a package, start it and remove it again. They are for the
CI, a container or a test machine.

`packages.yml` puts a published release on winget and the AUR, and into the Homebrew tap and the Scoop bucket, from the
recipes in `packaging/`. Each needs a secret, which the file names, and does nothing without it.

`packaging/icon/vita-desktop.svg` is the icon, and `vita-desktop-16.svg` the same for 16 pixels. After a change, run
`packaging/icon/make`: it draws the pictures that the window and the packages use.

To rehearse a release, run `release.yml` by hand (Actions ▸ Release ▸ Run workflow): it builds and tests everything,
the recipes for the stores too, and publishes nothing.
