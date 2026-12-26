//! The screen, sound, controls, files and applications of a PlayStation Vita on a computer.
//!
//! Sound drift control, light-frame layout and recorder filters follow vita-pc (MIT, Marcello Massardo).

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod audio;
mod capture;
mod console;
mod demo;
mod files;
mod frame;
mod input;
mod record;
mod state;
mod text;
mod video;

use std::path::PathBuf;
use std::process::ExitCode;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use eframe::egui::{Theme, ViewportBuilder};
use eframe::icon_data;
use vita_link::Error;

use app::{App, Backend};

const USAGE: &str = "usage: vita-desktop [--vita ADDRESS] [--theme light|dark] [--demo [STATE]] [--version]";

/// The longest wait for the console after the window closed.
const QUIT: Duration = Duration::from_secs(15);

/// Let a thread end, unless `enough` or the time is up: it can hang in a call to the system or the console.
fn wait_for(thread: &JoinHandle<()>, until: Instant, enough: impl Fn() -> bool) {
	while !thread.is_finished() && !enough() && Instant::now() < until {
		thread::sleep(Duration::from_millis(5));
	}
}

/// This app's part of a folder of the user.
fn own(folder: Option<PathBuf>) -> PathBuf {
	folder.unwrap_or_else(std::env::temp_dir).join("vita-desktop")
}

/// The real console: the one on USB, or the one that has this address.
fn vita(address: Option<String>) -> Backend {
	Backend {
		camera: Box::new(capture::open),
		connect: Box::new(move || {
			vitad::connect(address.as_deref()).map_err(|e| match e {
				// No device on USB tells about this console, so the reason is all that the user gets.
				Error::Disconnected(why) if address.is_some() => Error::Io(std::io::Error::other(why)),
				e => e,
			})
		}),
		usb: Box::new(state::usb::watch),
		sound: Box::new(|tap| audio::Player::open(tap).map(Some)),
		daemon: std::sync::Arc::new(|| vitad::status().ok().flatten()),
		captures: dirs::picture_dir()
			.or_else(dirs::home_dir)
			.unwrap_or_default()
			.join("Vita"),
		settings: own(dirs::config_dir()).join("files"),
		copies: own(dirs::cache_dir()).join("copies"),
		open: std::sync::Arc::new(app::open_with_system),
	}
}

fn arguments(mut arguments: impl Iterator<Item = String>) -> Result<(Backend, Option<Theme>), String> {
	let (mut backend, mut theme, mut address) = (None, None, None);
	let mut next = arguments.next();
	while let Some(argument) = next.take() {
		match argument.as_str() {
			"--demo" => {
				next = arguments.next();
				let state = next.take_if(|state| !state.starts_with("--"));
				backend = Some(demo::backend(state.as_deref(), vita_link::sim::State::new())?);
				if next.is_some() {
					continue;
				}
			}
			"--vita" => address = Some(arguments.next().ok_or(USAGE)?),
			"--theme" => {
				theme = Some(match arguments.next().as_deref() {
					Some("light") => Theme::Light,
					Some("dark") => Theme::Dark,
					_ => return Err(USAGE.to_owned()),
				});
			}
			_ => return Err(USAGE.to_owned()),
		}
		next = arguments.next();
	}
	Ok((backend.unwrap_or_else(|| vita(address)), theme))
}

fn run(backend: Backend, theme: Option<Theme>) -> eframe::Result {
	let options = eframe::NativeOptions {
		viewport: ViewportBuilder::default()
			// The name of the desktop entry, which has the icon on Wayland.
			.with_app_id("com.mattfor.VitaDesktop")
			.with_inner_size([980.0, 680.0])
			.with_min_inner_size([480.0, 360.0])
			.with_icon(
				icon_data::from_png_bytes(include_bytes!("../packaging/icon/vita-desktop.png")).unwrap_or_default(),
			),
		..eframe::NativeOptions::default()
	};
	eframe::run_native(
		text::APP,
		options,
		Box::new(|cc| {
			let app = App::new(cc, backend, theme);
			input::pads::watch(app.controls());
			#[cfg(target_os = "macos")]
			capture::quit_by_window();
			Ok(Box::new(app))
		}),
	)
}

fn main() -> ExitCode {
	if std::env::args().nth(1).is_some_and(|argument| argument == "--version") {
		println!("{}", text::VERSION_LINE);
		return ExitCode::SUCCESS;
	}
	let result = arguments(std::env::args().skip(1))
		.and_then(|(backend, theme)| run(backend, theme).map_err(|e| text::no_window(&e.to_string())));
	let Err(why) = result else {
		return ExitCode::SUCCESS;
	};
	eprintln!("{why}");
	// There is no terminal behind a window on these.
	#[cfg(any(windows, target_os = "macos"))]
	rfd::MessageDialog::new()
		.set_title(text::APP)
		.set_description(&why)
		.show();
	ExitCode::FAILURE
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn a_console_on_wifi_that_does_not_answer_has_a_reason() {
		// Nothing listens there.
		let result = (vita(Some("127.0.0.77".to_owned())).connect)();
		assert!(matches!(result, Err(Error::Io(why)) if why.to_string().contains("127.0.0.77")));
	}

	#[test]
	fn reads_the_arguments() {
		let read = |line: &str| arguments(line.split_whitespace().map(str::to_owned)).map(|(_, theme)| theme);
		assert_eq!(read(""), Ok(None));
		assert_eq!(read("--demo"), Ok(None));
		assert_eq!(read("--demo --theme light"), Ok(Some(Theme::Light)));
		assert_eq!(read("--theme dark --demo stock"), Ok(Some(Theme::Dark)));
		assert!(read("--demo nothing").is_err_and(|e| e.contains("no-console")));
		assert_eq!(read("--theme blue"), Err(USAGE.to_owned()));
		assert_eq!(read("--vita 192.0.2.7"), Ok(None));
		assert_eq!(read("--vita"), Err(USAGE.to_owned()));
		assert_eq!(read("file.vpk"), Err(USAGE.to_owned()));
	}
}
