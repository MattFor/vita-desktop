# Contributing

The app has run with one real console only, from Linux, so a report from another one helps as much as code. The issue
forms ask for what is needed.

## Building

Rust 1.95 or newer, and a checkout of [vita-driver](https://github.com/MattFor/vita-driver) beside this one:

```sh
git clone https://github.com/MattFor/vita-driver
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
| `src/app/`                   | the window, a file for each tab                                         |
| `src/demo.rs`                | `--demo`, which the tests of the window use too                         |

## Rules

- A camera that is not the console's is never opened.
- Every wait has an end, and data from the console never causes a panic.
- A new text goes into `src/text.rs`, a problem says what to do next, and each control has a name for screen readers.
- The look is plain: the system's font, light or dark by the system, square corners, no icons and no animation.
- vitastream is GPL-3. Take facts from it, not code.

## Before a pull request

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo clippy --all-targets --target x86_64-pc-windows-gnu -- -D warnings
cargo clippy --all-targets --target aarch64-apple-darwin -- -D warnings
scripts=".github/bump-version packaging/icon/make packaging/licenses packaging/linux/package packaging/macos/package"
shellcheck $scripts && shfmt -d -i 4 -ci -bn $scripts
npx prettier@3.9.6 --check .
cargo deny check
```

The runs for Windows and macOS need only the Rust target (`rustup target add`), no linker.

Commit messages: imperative, sentence case, no full stop, under 72 characters (`Close the camera when the tab changes`).
Put formatting-only changes in their own commit and user-visible changes under `## [Unreleased]` in `CHANGELOG.md`.

## Packages

`release.yml` builds them. By hand, after `cargo build --release --locked`:

| System  | Command                                                      | Result                           |
|---------|--------------------------------------------------------------|----------------------------------|
| Linux   | `packaging/linux/package target/release/vita-desktop dist`   | the AppImage and the tarball     |
| Windows | none: `target/release/vita-desktop.exe` is the whole program | set `+crt-static` as the CI does |
| macOS   | `packaging/macos/package dist target/release/vita-desktop`   | the disk image                   |

The Linux program runs with the glibc of the system that built it, and newer ones. Build it on Ubuntu 24.04.

`packaging/icon/vita-desktop.svg` is the icon. After a change, run `packaging/icon/make`: it draws the pictures that the
window and the packages use.

To rehearse a release, run `release.yml` by hand (Actions ▸ Release ▸ Run workflow): it builds everything and publishes
nothing. A release builds against the newest release of vita-driver, so release that one first.

`Cargo.lock` holds the version of vita-driver. After a release of vita-driver, CI fails until `cargo update --workspace`
has run beside the new version and the lock is committed.
