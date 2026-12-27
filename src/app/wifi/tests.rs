//! No test searches the real network: the search and the connections are simulated.

use std::fs;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use eframe::egui::{Event as Input, Key, Modifiers, accesskit};
use egui_kittest::kittest::Queryable;
use vita_link::Error;

use super::*;
use crate::app::UsbReport;
use crate::app::tests::Window;
use crate::console::files::tests::moody_on;
use crate::demo::HERE;
use crate::state::usb::Usb;

const OTHER: Ipv4Addr = Ipv4Addr::new(192, 168, 1, 34);
const CABLE: Option<Usb> = Some(Usb::new(Usb::COMPANION, 0x0100));

/// What is outside the window. A clone is the same world.
#[derive(Clone, Default)]
struct World {
	/// These answer a search.
	found: Vec<Ipv4Addr>,
	searches: Arc<AtomicUsize>,
	/// A search does not end.
	slow: Arc<AtomicBool>,
	/// The console on Wi-Fi does not answer.
	asleep: Arc<AtomicBool>,
	/// A console is on USB.
	cable: Arc<AtomicBool>,
	usb: Arc<Mutex<Option<UsbReport>>>,
	/// Every address that was connected to.
	tried: Arc<Mutex<Vec<String>>>,
}

impl World {
	/// The window of this world, with these settings from the last time.
	fn window(&self, settings: &str) -> Window {
		let world = self.clone();
		let mut window = Window::with("no-console", |backend, vita| {
			fs::create_dir_all(backend.settings.parent().unwrap()).unwrap();
			fs::write(backend.settings.with_file_name("wifi"), settings).unwrap();
			let (find, usb, cable) = (world.clone(), world.usb.clone(), world.cable.clone());
			backend.find = Arc::new(move || {
				find.searches.fetch_add(1, Ordering::Relaxed);
				while find.slow.load(Ordering::Relaxed) {
					std::thread::sleep(Duration::from_millis(5));
				}
				let found = |address: &Ipv4Addr| Found {
					address: *address,
					companion: "1.13".into(),
				};
				find.found.iter().map(found).collect()
			});
			backend.usb = Box::new(move |mut report| {
				report(CABLE.filter(|_| cable.load(Ordering::Relaxed)));
				*usb.lock().unwrap() = Some(report);
			});
			backend.connect = Box::new(move |address, _| {
				let Some(address) = address else {
					let cable = world.cable.clone();
					let answer = move || match cable.load(Ordering::Relaxed) {
						true => Ok(()),
						false => Err(Error::Disconnected("no console".into())),
					};
					answer()?;
					return Ok(Box::new(moody_on(Link::Usb, &vita, move |_, _| answer())));
				};
				world.tried.lock().unwrap().push(address.to_owned());
				if address == OTHER.to_string() {
					return Err(Error::Unsupported("VitaCompanion is older than 1.06".into()));
				}
				let asleep = world.asleep.clone();
				let answer = move || match asleep.load(Ordering::Relaxed) {
					true => Err(Error::Disconnected("no route to the host".into())),
					false => Ok(()),
				};
				answer()?;
				Ok(Box::new(moody_on(Link::Net, &vita, move |what, _| {
					// So that a transfer takes a moment.
					std::thread::sleep(Duration::from_millis(if what == "put" { 200 } else { 0 }));
					answer()
				})))
			});
		});
		window.press(Modifiers::COMMAND, Key::Num2);
		window
	}

	fn plug(&self, cable: bool) {
		self.cable.store(cable, Ordering::Relaxed);
		self.usb.lock().unwrap().as_mut().unwrap()(CABLE.filter(|_| cable));
	}

	fn tried(&self) -> Vec<String> {
		self.tried.lock().unwrap().clone()
	}
}

fn found(found: &[Ipv4Addr]) -> World {
	World {
		found: found.to_vec(),
		..World::default()
	}
}

impl Window {
	fn typed(&self) -> &str {
		&self.harness.state().wifi.typed
	}

	/// Type this instead of what is in the field.
	fn type_address(&mut self, address: &str) {
		self.read();
		if self.focus().as_deref() != Some(text::ADDRESS) {
			self.harness.get_by_role(accesskit::Role::TextInput).focus();
			self.harness.step();
		}
		self.press(Modifiers::COMMAND, Key::A);
		self.harness.input_mut().events.push(Input::Text(address.to_owned()));
		self.harness.step();
		assert_eq!(self.typed(), address);
	}

	fn remembered(&self) -> String {
		fs::read_to_string(self.dir.path().join("settings/wifi")).unwrap()
	}

	fn link(&self) -> Option<Link> {
		self.harness.state().facts.info().map(|info| info.link)
	}

	/// A look at the console now, not after three seconds.
	fn look(&self) {
		self.harness.state().console.look(false);
	}

	fn on_wifi(&mut self) {
		self.until("it is connected over Wi-Fi", |w| w.link() == Some(Link::Net));
	}
}

#[test]
fn one_console_is_found_and_remembered() {
	let world = found(&[HERE]);
	let mut window = world.window("");
	window.wait_for("No PS Vita found.");
	assert_eq!(world.searches.load(Ordering::Relaxed), 0);
	window.click(text::WIFI_OPEN);
	window.wait_for(text::WIFI_TRUST);
	window.wait_for("192.168.1.20, VitaCompanion 1.13");
	assert!(window.typed() == "192.168.1.20" && world.tried().is_empty());
	window.click(text::CONNECT);
	window.on_wifi();
	window.wait_for("Connected over Wi-Fi. Files and apps work.");
	assert!(window.harness.state().questions.is_empty());
	assert_eq!(world.tried(), ["192.168.1.20"]);
	assert_eq!(window.remembered(), "address 192.168.1.20\nstart off\n");

	window.click(text::DISCONNECT);
	window.wait_for("No PS Vita found.");
	window.look();
	window.wait_for(text::WIFI_OPEN);
	assert_eq!(world.tried().len(), 1);
}

#[test]
fn the_last_address_comes_first() {
	let world = found(&[]);
	let mut window = world.window("address 192.168.1.20\nstart off\n");
	window.click(text::WIFI_OPEN);
	window.wait_for(text::FOUND_NONE);
	window.wait_for("192.168.1.20, used last");
	assert!(world.tried().is_empty(), "nobody asked for it");
	window.press(Modifiers::NONE, Key::Enter);
	window.on_wifi();
}

#[test]
fn none_is_found_and_the_address_is_typed() {
	let world = found(&[]);
	let mut window = world.window("");
	window.click(text::WIFI_OPEN);
	window.wait_for(text::FOUND_NONE);
	window.click(text::SEARCH_AGAIN);
	window.until("it searched again", |_| world.searches.load(Ordering::Relaxed) == 2);
	window.press(Modifiers::NONE, Key::Escape);
	assert!(window.harness.state().questions.is_empty());
	window.click(text::WIFI_OPEN);
	window.read();
	assert_eq!(window.focus().as_deref(), Some(text::ADDRESS));
	window.type_address(" 192.168.1.20 ");
	window.press(Modifiers::NONE, Key::Enter);
	window.on_wifi();
}

#[test]
fn an_address_works_while_the_search_runs() {
	let world = found(&[OTHER]);
	world.slow.store(true, Ordering::Relaxed);
	let mut window = world.window("");
	window.click(text::WIFI_OPEN);
	window.wait_for(text::SEARCHES);
	window.type_address("192.168.1.20");
	window.click(text::CONNECT);
	window.on_wifi();
	// It ends behind the closed question, and changes nothing.
	world.slow.store(false, Ordering::Relaxed);
	window.until("the search is over", |w| w.harness.state().wifi.found.is_some());
	assert_eq!((window.typed(), world.tried().len()), ("192.168.1.20", 1));
	assert!(window.harness.state().questions.is_empty());
}

#[test]
fn two_are_found_and_one_is_chosen() {
	let world = found(&[HERE, OTHER]);
	let mut window = world.window("");
	window.click(text::WIFI_OPEN);
	window.wait_for("192.168.1.34, VitaCompanion 1.13");
	assert_eq!(window.typed(), "");
	window.click("192.168.1.34, VitaCompanion 1.13");
	assert_eq!(window.typed(), "192.168.1.34");
	window.click(text::CONNECT);
	// It answers, but not with what the app needs.
	window.wait_for("VitaCompanion is older than 1.06");
	assert_eq!(world.tried(), ["192.168.1.34"]);
	window.click("192.168.1.20, VitaCompanion 1.13");
	window.click(text::CONNECT);
	window.on_wifi();
}

#[test]
fn wrong_and_public_addresses_are_not_tried() {
	let world = found(&[]);
	let mut window = world.window("");
	window.click(text::WIFI_OPEN);
	for (address, why) in [
		("vita", text::NO_ADDRESS.to_owned()),
		("8.8.8.8", text::public_address(Ipv4Addr::new(8, 8, 8, 8))),
	] {
		window.type_address(address);
		window.click(text::CONNECT);
		window.wait_for(&why);
		window.harness.step();
		assert_eq!(
			window.focus().as_deref(),
			Some(text::ADDRESS),
			"it can be corrected at once"
		);
		assert!(window.harness.state().facts.wifi == Choice::Off);
	}
	assert!(world.tried().is_empty());
}

#[test]
fn a_silent_console_has_a_reason_and_the_question_stays() {
	let world = found(&[HERE]);
	world.asleep.store(true, Ordering::Relaxed);
	let mut window = world.window("");
	window.click(text::WIFI_OPEN);
	window.wait_for("192.168.1.20, VitaCompanion 1.13");
	window.click(text::CONNECT);
	window.wait_for("No Vita answers at 192.168.1.20. Wake the Vita and check that its Wi-Fi is on.");
	assert_eq!(window.remembered(), "");
	window.click(text::CANCEL);
	window.wait_for("No PS Vita found.");
	// The log has the whole reason.
	assert!(
		window
			.harness
			.state()
			.log
			.iter()
			.any(|line| line.contains("no route to the host"))
	);
}

#[test]
fn a_console_that_goes_away_can_be_connected_again() {
	let world = found(&[HERE]);
	let mut window = world.window("address 192.168.1.20\nstart on\n");
	window.on_wifi();
	world.asleep.store(true, Ordering::Relaxed);
	window.look();
	// A slow machine draws no picture of the first text.
	window.until("it connects", |w| {
		w.shows("Connecting to 192.168.1.20.") || w.shows("No Vita answers at 192.168.1.20.")
	});
	window.look();
	window.wait_for("No Vita answers at 192.168.1.20.");
	let tried = world.tried().len();
	window.look();
	world.asleep.store(false, Ordering::Relaxed);
	window.click(text::CONNECT_AGAIN);
	window.on_wifi();
	assert_eq!(world.tried().len(), tried + 1);
}

#[test]
fn the_start_connects_only_with_the_tick_and_without_a_cable() {
	let world = found(&[]);
	world.cable.store(true, Ordering::Relaxed);
	let mut window = world.window("address 192.168.1.20\nstart on\n");
	window.until("the cable is used", |w| w.link() == Some(Link::Usb));
	assert!(world.tried().is_empty());

	let world = found(&[]);
	let mut window = world.window("address 192.168.1.20\nstart on\n");
	window.on_wifi();
	// It can be turned off where it is connected.
	window.press(Modifiers::COMMAND, Key::Num5);
	window.click(text::AT_START);
	assert_eq!(window.remembered(), "address 192.168.1.20\nstart off\n");
}

#[test]
fn the_cable_wins_after_the_transfers() {
	let world = found(&[]);
	let mut window = world.window("address 192.168.1.20\nstart on\n");
	window.on_wifi();
	window.press(Modifiers::COMMAND, Key::Num4);
	for folder in ["one", "two"] {
		let folder = window.dir.path().join(folder);
		fs::create_dir(&folder).unwrap();
		for file in ["a.bin", "b.bin", "c.bin"] {
			fs::write(folder.join(file), "data").unwrap();
		}
		window.drop_path(folder);
	}
	window.wait_for("Buttons are paused while one is sent.");
	world.plug(true);
	window.wait_for(text::CABLE_WAITS);
	assert_eq!(window.link(), Some(Link::Net));
	window.wait_for(text::CABLE_COMES);
	let sent = |folder| {
		window
			.vita
			.lock()
			.get(&format!("ux0:data/from_pc/{folder}/c.bin"))
			.is_ok()
	};
	assert!(sent("one") && sent("two"));
	window.until("the cable is used", |w| w.link() == Some(Link::Usb));
	// Without the cable, Wi-Fi waits for a click.
	world.plug(false);
	window.look();
	window.wait_for("No PS Vita found.");
	assert_eq!(world.tried().len(), 1);
}

#[test]
fn a_cable_answers_the_question_too() {
	let world = found(&[]);
	let mut window = world.window("");
	window.click(text::WIFI_OPEN);
	window.wait_for(text::FOUND_NONE);
	world.plug(true);
	window.wait_for(text::CABLE_COMES);
	assert!(window.harness.state().questions.is_empty());
}
