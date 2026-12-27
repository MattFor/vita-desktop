//! The table of keys, on the whole window.

use std::fs;

use eframe::egui::{Modifiers, ViewportCommand};
use egui_kittest::kittest::Queryable;

use super::*;
use crate::app::tests::Window;

const NONE: Modifiers = Modifiers::NONE;

impl Window {
	/// The Set-up tab of a console that plays.
	fn keys(file: &str) -> Self {
		let mut window = Self::with("playing", |backend, _| {
			fs::create_dir_all(backend.settings.parent().unwrap()).unwrap();
			fs::write(backend.settings.with_file_name("keys"), file).unwrap();
		});
		window.wait_for(text::PICTURE);
		window.connected();
		window.press(Modifiers::COMMAND, Key::Num5);
		window.harness.step();
		window
	}

	fn file(&self) -> String {
		fs::read_to_string(self.dir.path().join("settings/keys")).unwrap()
	}

	/// Click a place in the table. The focus brings it into view first.
	fn ask(&mut self, place: &str) {
		self.harness.get_by_label(place).focus();
		self.harness.run_steps(3);
		self.click(place);
		self.harness.step();
	}

	/// Click a place in the table, then press this key.
	fn give(&mut self, place: &str, key: Key) {
		self.ask(place);
		self.press(NONE, key);
		self.harness.step();
	}

	/// Press and let go of a key on the picture, and wait for what the console gets.
	fn play(&mut self, key: Key, button: &str) {
		self.press(Modifiers::COMMAND, Key::Num1);
		self.until("the picture is back", |w| w.focus().as_deref() == Some(text::PICTURE));
		self.press(NONE, key);
		self.until(button, |w| w.sent(&format!("release {button}")));
	}
}

#[test]
fn a_key_moves_to_another_button() {
	let mut window = Window::keys("");
	assert!(!window.shows(text::RESET_KEYS));
	window.give("Cross: X", Key::C);
	assert_eq!(window.message(), "C was Circle.");
	assert!(window.shows("Cross: C") && window.shows("Circle: no key"));
	assert_eq!(window.focus().as_deref(), Some("Cross: C"));
	assert_eq!(window.file(), "cross C Space\ncircle\n");
	window.give("Circle: no key", Key::PageUp);
	assert!(window.shows("Circle: Page up") && window.message().is_empty());
	window.give("Left stick up: no key", Key::X);
	window.play(Key::C, "cross");
	window.press(NONE, Key::PageUp);
	window.until("circle", |w| w.sent("release circle"));
	window.press(NONE, Key::X);
	window.until("the stick", |w| w.sent("release left-stick"));
	assert_eq!(
		window
			.vita
			.lock()
			.commands
			.iter()
			.filter(|c| c.contains("press cross"))
			.count(),
		1
	);
	// The defaults come back, and the way to them is gone.
	window.press(Modifiers::COMMAND, Key::Num5);
	window.harness.get_by_label(text::RESET_KEYS).focus();
	window.harness.run_steps(3);
	window.press(NONE, Key::Enter);
	window.harness.step();
	assert_eq!(window.focus().as_deref(), Some("Right stick right: no key"));
	assert!(!window.shows(text::RESET_KEYS) && window.shows("Circle: C") && window.shows("Cross: X"));
	assert_eq!(window.file(), "");
	window.play(Key::V, "triangle");
}

#[test]
fn a_key_of_the_app_is_refused() {
	let mut window = Window::keys("");
	window.ask("Cross: Space");
	for (key, name) in [(Key::F2, "F2"), (Key::F11, "F11"), (Key::Tab, "Tab"), (Key::F3, "F3")] {
		window.press(NONE, key);
		assert!(!window.orders(&ViewportCommand::Fullscreen(true)));
		window.harness.step();
		assert!(window.shows(&format!("{name} is a key of the app.")), "{name}");
		assert_eq!(window.focus().as_deref(), Some("Cross: Press a key"), "{name}");
	}
	// A shortcut is no key either, but it does what it does.
	window.press(Modifiers::ALT, Key::B);
	assert!(window.shows("Cross: Press a key"));
	window.press(Modifiers::COMMAND, Key::Num3);
	window.press(NONE, Key::B);
	window.press(Modifiers::COMMAND, Key::Num5);
	window.harness.step();
	assert!(window.shows("Cross: Space") && !window.shows("Press a key"));
	assert!(window.file().is_empty());
	assert!(!window.dir.path().join("Vita").exists(), "F2 took a photo");
}

#[test]
fn a_place_stops_waiting() {
	let mut window = Window::keys("");
	window.ask("Cross: X");
	assert!(window.shows("Delete takes X away, Esc cancels."));
	window.press(NONE, Key::Escape);
	window.harness.step();
	assert!(!window.shows("Press a key"));
	assert_eq!(window.focus().as_deref(), Some("Cross: X"));
	// A click on another place, and beside the table.
	window.ask("Cross: X");
	window.click("Right: D");
	window.harness.step();
	assert!(window.shows("Cross: X") && window.shows("Right: Press a key"));
	let beside = window.harness.get_by_label("Right: Press a key").rect().right_center() + vec2(12.0, 0.0);
	window.harness.hover_at(beside);
	window.harness.drag_at(beside);
	window.harness.step();
	window.harness.drop_at(beside);
	window.harness.run_steps(2);
	assert!(!window.shows("Press a key"));
	window.press(NONE, Key::B);
	assert!(window.shows("Right: D") && window.file().is_empty());
	// A question takes the keys.
	window.click("Right: D");
	window.harness.state_mut().ask_to_restart();
	window.harness.step();
	window.press(NONE, Key::Escape);
	window.harness.run_steps(2);
	assert!(window.shows("Right: D") && !window.shows("Press a key"));
}

#[test]
fn by_keyboard_alone() {
	let mut window = Window::keys("");
	window.harness.get_by_label("Start: Enter").focus();
	window.harness.step();
	window.press(NONE, Key::Tab);
	window.harness.step();
	assert_eq!(window.focus().as_deref(), Some("Start: no key"));
	// The key that opens the place, the key that it gets, and the repeats of both do nothing else.
	for (key, name) in [(Key::Space, "Space"), (Key::ArrowUp, "Arrow up"), (Key::Enter, "Enter")] {
		window.press(NONE, Key::Enter);
		window.harness.step();
		assert_eq!(window.focus().as_deref(), Some("Start: Press a key"), "{name}");
		for _ in 0..4 {
			window.harness.key_down(key);
			window.harness.step();
		}
		window.harness.key_up(key);
		window.harness.run_steps(2);
		// Enter was the first key of the button, so it has only this one then.
		let place = if key == Key::Enter {
			"Start: no key".to_owned()
		} else {
			format!("Start: {name}")
		};
		assert_eq!(window.focus(), Some(place));
		assert!(!window.shows("Press a key"), "{name}");
	}
	assert_eq!(window.file(), "up W\ncross X\n");
	window.press(NONE, Key::ArrowDown);
	window.harness.run_steps(2);
	assert_eq!(window.focus().as_deref(), Some("Select: no key"));
	window.press(Modifiers::SHIFT, Key::Tab);
	window.harness.run_steps(2);
	window.press(NONE, Key::Enter);
	window.harness.step();
	window.press(NONE, Key::Delete);
	window.harness.run_steps(2);
	assert_eq!(window.focus().as_deref(), Some("Select: no key"));
	assert_eq!(window.file(), "up W\ncross X\nselect\n");
}

#[test]
fn nothing_stays_held_when_a_key_changes() {
	let mut window = Window::keys("");
	window.press(Modifiers::COMMAND, Key::Num1);
	window.until("the picture is back", |w| w.focus().as_deref() == Some(text::PICTURE));
	window.harness.key_down(Key::X);
	window.harness.key_down(Key::T);
	window.harness.step();
	window.until("the stick", |w| w.sent("press left-stick"));
	window.press(Modifiers::COMMAND, Key::Num5);
	window.until("nothing", |w| w.sent("release cross") && w.sent("release left-stick"));
	window.give("Cross: X", Key::B);
	assert!(window.shows("Cross: B"));
	window.press(Modifiers::COMMAND, Key::Num1);
	window.until("the picture is back", |w| w.focus().as_deref() == Some(text::PICTURE));
	window.harness.key_up(Key::X);
	window.harness.key_up(Key::T);
	window.harness.step();
	window.play(Key::V, "triangle");
	let commands = window.vita.lock().commands.clone();
	let count = |what: &str| commands.iter().filter(|line| line.contains(what)).count();
	assert_eq!((count("press cross"), count("press left-stick")), (1, 1));
}

#[test]
fn the_file_is_read_and_a_failure_is_told() {
	let mut window = Window::keys("cross B\ncircle Escape\nmoon M\n");
	assert!(window.shows("Cross: B") && window.shows("Circle: C") && window.shows(text::RESET_KEYS));
	let folder = window.dir.path().join("settings");
	fs::remove_dir_all(&folder).unwrap();
	fs::write(&folder, "").unwrap();
	window.give("Circle: C", Key::N);
	assert!(window.shows("Circle: N"));
	assert!(window.shows("Not saved: "));
}

#[test]
fn the_table_fits_in_every_window() {
	for (width, height) in [(480.0, 360.0), (980.0, 680.0)] {
		let mut window = Window::keys("");
		window.harness.set_size([width, height].into());
		window.harness.run_steps(3);
		for name in [
			"Up: Arrow up",
			"Up: W",
			"Right stick right: L",
			"Right stick right: no key",
			"PS: P",
		] {
			window.harness.get_by_label(name).focus();
			window.harness.run_steps(3);
			let place = window.harness.get_by_label(name).rect();
			assert!(
				place.right() < width - 20.0 && place.width() < 100.0 && place.height() >= 28.0,
				"{place:?}"
			);
			assert!(
				place.top() > 40.0 && place.bottom() < height,
				"{name} is not on the window: {place:?}"
			);
		}
	}
}
