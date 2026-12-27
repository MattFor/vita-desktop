//! The sound of a console whose device behaves as a real one did: an open after a stream brings nothing.

use std::sync::{Arc, Mutex};

use eframe::egui::{Key, Modifiers};

use super::*;
use crate::app::UsbReport;
use crate::app::tests::Window;
use crate::audio::Simulated;
use crate::state::usb::Usb;

/// The sound device of a console, with each time that it was opened. `None`: that brought no sound.
#[derive(Clone, Default)]
struct Device(Arc<Mutex<Vec<Option<Simulated>>>>);

impl Device {
	/// `gives`: whether the open with this number, from 0, brings sound.
	fn new(gives: impl Fn(usize) -> bool + Send + 'static) -> (Self, OpenSound) {
		let device = Self::default();
		let opens = device.0.clone();
		let open = move |tap: &Tap| {
			let (player, console) = Simulated::open(tap);
			let mut opens = opens.lock().unwrap();
			let gives = gives(opens.len());
			opens.push(gives.then(|| console.clone()));
			if gives {
				thread::spawn(move || {
					while console.send() {
						thread::sleep(Duration::from_millis(8));
					}
				});
			}
			Ok(Some(player))
		};
		(device, Box::new(open))
	}

	fn opens(&self) -> usize {
		self.0.lock().unwrap().len()
	}

	/// The volume of what plays now. `None`: nothing.
	fn volume(&self) -> Option<f32> {
		self.0.lock().unwrap().last()?.as_ref()?.volume()
	}
}

fn window(open: OpenSound) -> Window {
	Window::with("playing", |backend, _| backend.sound = open)
}

/// Wait for this volume. Gives the time that it took.
fn hears(window: &mut Window, device: &Device, volume: f32) -> Duration {
	let start = Instant::now();
	window.until(&format!("volume {volume}"), |_| device.volume() == Some(volume));
	start.elapsed()
}

fn focus(window: &mut Window, focused: bool) {
	window.harness.input_mut().focused = focused;
	window.harness.step();
}

#[test]
fn a_silent_open_is_tried_again_at_once_and_without_a_word() {
	// The app starts again after it played: the console's last open was a good one.
	let (device, open) = Device::new(|number| number > 0);
	let mut window = window(open);
	let time = hears(&mut window, &device, 1.0);
	assert!(time < Duration::from_millis(2500), "{time:?}");
	window.until("the check is good", |w| {
		assert!(!w.shows("No sound from the Vita."));
		w.harness.state().facts.sound == Sound::Playing
	});
	assert_eq!(device.opens(), 2);
}

#[test]
fn the_device_stays_open_in_every_section_and_with_mute() {
	let (device, open) = Device::new(|number| number == 0);
	let mut window = window(open);
	hears(&mut window, &device, 1.0);
	window.press(Modifiers::COMMAND, Key::Num2);
	hears(&mut window, &device, 0.0);
	window.press(Modifiers::COMMAND, Key::Num1);
	hears(&mut window, &device, 1.0);
	window.click(text::MUTE);
	hears(&mut window, &device, 0.0);
	window.click(text::MUTE);
	hears(&mut window, &device, 1.0);
	assert_eq!(device.opens(), 1);
}

#[test]
fn the_background_is_silent_only_while_the_switch_is_on() {
	let (device, open) = Device::new(|number| number == 0);
	let mut window = window(open);
	hears(&mut window, &device, 1.0);
	focus(&mut window, false);
	hears(&mut window, &device, 0.0);
	focus(&mut window, true);
	hears(&mut window, &device, 1.0);
	// A question of the app is no other window.
	window.connected();
	window.press(Modifiers::COMMAND, Key::Num3);
	window.click(text::REMOVE);
	window.press(Modifiers::NONE, Key::Escape);
	window.press(Modifiers::COMMAND, Key::Num1);
	hears(&mut window, &device, 1.0);

	window.click(text::QUIET);
	focus(&mut window, false);
	thread::sleep(3 * LOOK);
	assert_eq!(device.volume(), Some(1.0));
	assert_eq!(device.opens(), 1);
	let file = window.dir.path().join("settings/sound");
	assert!(!load(&file));
	focus(&mut window, true);
	window.click(text::QUIET);
	assert!(load(&file));
}

#[test]
fn a_file_that_makes_no_sense_changes_nothing() {
	let dir = tempfile::tempdir().unwrap();
	let file = dir.path().join("sound");
	assert!(load(&file));
	for (text, quiet) in [
		("", true),
		("background\nvolume 3\n\u{0}", true),
		("later 1\nbackground on\n", false),
		("background off\n", true),
	] {
		fs::write(&file, text).unwrap();
		assert_eq!(load(&file), quiet, "{text:?}");
	}
	fs::write(&file, [0xff, 0xfe]).unwrap();
	assert!(load(&file));
}

#[test]
fn the_cable_out_closes_the_device_and_in_brings_the_sound_back() {
	let (device, open) = Device::new(|number| number % 2 == 0);
	let slot = Arc::new(Mutex::new(None::<UsbReport>));
	let usb = slot.clone();
	let mut window = Window::with("playing", |backend, _| {
		backend.sound = open;
		backend.usb = Box::new(move |report| *slot.lock().unwrap() = Some(report));
	});
	let plug = |usb_now: Option<Usb>| assert!(usb.lock().unwrap().as_mut().unwrap()(usb_now));
	let vita = Some(Usb::new(Usb::VIDEO, 0x0101));
	plug(vita);
	hears(&mut window, &device, 1.0);
	// A console that sleeps is gone from USB too.
	plug(None);
	window.until("closed", |_| device.volume().is_none());
	plug(vita);
	let time = hears(&mut window, &device, 1.0);
	assert!(time < Duration::from_millis(2500), "{time:?}");
	assert_eq!(device.opens(), 3);
}

#[test]
fn a_device_that_stays_silent_is_a_problem_and_is_left_alone() {
	let (device, open) = Device::new(|_| false);
	let mut window = window(open);
	window.wait_for("No sound from the Vita.");
	assert_eq!(device.opens(), SILENT as usize);
	thread::sleep(2 * AGAIN);
	assert_eq!(device.opens(), SILENT as usize);
	// Nobody needs it there.
	window.press(Modifiers::COMMAND, Key::Num2);
	window.until("no word", |w| !w.shows("No sound from the Vita."));
}
