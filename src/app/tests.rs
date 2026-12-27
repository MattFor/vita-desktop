//! The whole window without a screen: what is on it is read from the tree that a screen reader gets.

use std::fs;
use std::sync::atomic::{AtomicBool, Ordering};

use eframe::egui::{DroppedFile, PointerButton, Pos2, RawInput, ViewportEvent, ViewportId};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use vita_link::sim::State;

use super::*;
use crate::console::Package;
use crate::console::tests::{MOUNT, package};
use crate::demo;
use crate::state::{Check, Status};

pub struct Window {
	pub harness: Harness<'static, App>,
	pub vita: State,
	pub dir: tempfile::TempDir,
}

impl Window {
	/// The demo in this state. Every widget without a name fails the test.
	pub fn new(state: &str) -> Self {
		Self::with(state, |_, _| {})
	}

	/// The same with another backend.
	pub fn with(state: &str, change: impl FnOnce(&mut Backend, State)) -> Self {
		Self::build(state, false, change)
	}

	/// The same with motion, at 60 pictures a second.
	pub fn moving(state: &str) -> Self {
		Self::build(state, true, |_, _| {})
	}

	fn build(state: &str, moves: bool, change: impl FnOnce(&mut Backend, State)) -> Self {
		let (vita, dir) = (State::new(), tempfile::tempdir().unwrap());
		let mut backend = demo::backend(Some(state), vita.clone()).unwrap();
		backend.captures = dir.path().join("Vita");
		backend.settings = dir.path().join("settings/files");
		backend.copies = dir.path().join("copies");
		change(&mut backend, vita.clone());
		let harness = Harness::builder()
			.with_size([980.0, 680.0])
			.with_step_dt(if moves { 1.0 / 60.0 } else { 0.25 })
			.with_accessibility_check(true)
			// The fonts for other scripts come with a real window.
			.allow_missing_glyphs()
			.build_eframe(|cc| {
				let mut app = App::new(cc, backend, Some(Theme::Light));
				app.motion.calm = !moves;
				app
			});
		Self { harness, vita, dir }
	}

	/// Let the window run until this is true.
	pub fn until(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
		let end = Instant::now() + Duration::from_secs(20);
		while !done(self) {
			assert!(Instant::now() < end, "it never happened: {what}\n{:#?}", self.texts());
			thread::sleep(Duration::from_millis(4));
			self.harness.step();
		}
	}

	/// Every name and text on the window.
	pub fn texts(&self) -> Vec<String> {
		let nodes = self.harness.root().children_recursive();
		nodes
			.filter_map(|node| node.accesskit_node().label().or_else(|| node.accesskit_node().value()))
			.collect()
	}

	pub fn shows(&self, text: &str) -> bool {
		self.texts().iter().any(|t| t.contains(text))
	}

	pub fn wait_for(&mut self, text: &str) {
		self.until(text, |w| w.shows(text));
	}

	pub fn connected(&mut self) {
		self.until("the console is connected", |w| w.harness.state().facts.info().is_some());
	}

	/// A question takes no answer in its first moment.
	pub fn read(&mut self) {
		self.until("the question can be answered", |w| {
			let app = w.harness.state();
			app.questions.is_empty() || app.shown.as_ref().is_some_and(|shown| shown.ready)
		});
	}

	pub fn click(&mut self, name: &str) {
		// What the last step changed shows in the next one: a button that can be used now, or a question that is gone.
		self.harness.step();
		self.wait_for(name);
		self.read();
		let place = self.harness.get_by_label(name).rect().center();
		self.click_at(place);
	}

	/// All of a click in one step. The harness takes three, and what a thread tells the app meanwhile can move the button.
	pub fn click_at(&mut self, pos: Pos2) {
		let events = &mut self.harness.input_mut().events;
		events.push(Input::PointerMoved(pos));
		events.extend([true, false].map(|pressed| Input::PointerButton {
			pos,
			button: PointerButton::Primary,
			pressed,
			modifiers: Modifiers::NONE,
		}));
		self.harness.step();
	}

	pub fn press(&mut self, modifiers: Modifiers, key: Key) {
		self.read();
		self.harness.key_press_modifiers(modifiers, key);
		self.harness.step();
	}

	pub fn drop_file(&mut self, name: &str, data: &[u8]) {
		let path = self.dir.path().join(name);
		fs::write(&path, data).unwrap();
		self.drop_path(path);
	}

	pub fn drop_path(&mut self, path: PathBuf) {
		self.harness.input_mut().dropped_files.push(Arc::new(File(path)));
		self.harness.step();
	}

	/// A click on the close button of the window. Whether the window stays.
	pub fn close(&mut self) -> bool {
		let viewports = &mut self.harness.input_mut().viewports;
		let events = &mut viewports.get_mut(&ViewportId::ROOT).unwrap().events;
		events.push(ViewportEvent::Close);
		self.harness.step();
		self.orders(&ViewportCommand::CancelClose)
	}

	/// Whether the app told the window to do this in the last step.
	pub fn orders(&self, command: &ViewportCommand) -> bool {
		self.harness.output().viewport_output[&ViewportId::ROOT]
			.commands
			.contains(command)
	}

	/// How long the window waits before it draws again by itself.
	pub fn rests(&self) -> Duration {
		self.harness.output().viewport_output[&ViewportId::ROOT].repaint_delay
	}

	/// The name of what has the focus.
	pub fn focus(&self) -> Option<String> {
		let mut nodes = self.harness.root().children_recursive();
		nodes
			.find(|node| node.accesskit_node().is_focused())?
			.accesskit_node()
			.label()
	}

	pub fn sent(&self, command: &str) -> bool {
		self.vita.lock().commands.iter().any(|line| line.contains(command))
	}

	/// The version of an installed application.
	pub fn version(&self, id: &str) -> String {
		let vita = self.vita.lock();
		let sfo = vita.read(&format!("ux0:app/{id}/sce_sys/param.sfo")).unwrap();
		let sfo = vita_formats::Sfo::parse(sfo).unwrap();
		sfo.version().unwrap().to_owned()
	}
}

/// A device whose answers to some commands are others.
fn answers(
	backend: &mut Backend,
	vita: State,
	answer: impl Fn(&str) -> Option<vita_link::Result<String>> + Clone + Send + 'static,
) {
	backend.connect = Box::new(move |_, _| {
		let answer = answer.clone();
		Ok(demo::device(&vita, vita_link::Link::Usb, move |line, reply| {
			answer(line).unwrap_or(reply)
		}))
	});
}

#[derive(Debug)]
struct File(PathBuf);

impl DroppedFile for File {
	fn path(&self) -> &Path {
		&self.0
	}

	fn bytes(&self) -> Result<Vec<u8>, String> {
		fs::read(&self.0).map_err(|e| e.to_string())
	}
}

#[test]
fn a_click_counts_in_the_middle_of_a_motion() {
	let mut window = Window::moving("wifi");
	window.connected();
	window.press(Modifiers::COMMAND, Key::Num3);
	window.until("all names", |w| {
		w.shows("VitaShell, VITASHELL") && w.shows("Terminal, DEMO00008")
	});
	// One picture for each click, far less than a motion takes.
	for (name, tab) in [
		(text::SET_UP, Tab::Setup),
		(text::FILES, Tab::Files),
		(text::TRANSFERS, Tab::Transfers),
		(text::APPS, Tab::Apps),
	] {
		window.harness.get_by_label(name).click();
		window.harness.step();
		assert!(window.harness.state().tab == tab, "{name}");
	}
	let harbour = "Harbour, DEMO00001, version 01.02";
	let place = |w: &Window| w.harness.get_by_label(harbour).rect();
	let first = place(&window);
	assert!(window.rests() < Duration::from_millis(1));
	window.harness.get_by_label(harbour).click();
	window.harness.step();
	assert_eq!(window.harness.state().apps.chosen().as_deref(), Some("DEMO00001"));
	for key in [Key::ArrowRight, Key::ArrowRight, Key::ArrowLeft] {
		window.harness.key_press(key);
		window.harness.step();
	}
	assert_eq!(window.harness.state().apps.chosen().as_deref(), Some("DEMO00007"));
	window.harness.run_steps(30);
	assert_eq!(place(&window), first);
}

#[test]
fn no_picture_is_drawn_while_nothing_changes() {
	let long = Duration::from_millis(400);
	for state in ["wifi", "no-console"] {
		let mut window = Window::moving(state);
		for key in [Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num1] {
			window.press(Modifiers::COMMAND, key);
			assert!(window.rests() < long);
			window.until("the window rests", |w| w.rests() >= long);
			for _ in 0..5 {
				window.harness.step();
				assert!(window.rests() >= long, "{state} {key:?}: {:?}", window.rests());
			}
		}
	}
}

#[test]
fn the_switch_ends_all_motion() {
	let mut window = Window::moving("wifi");
	window.connected();
	// The first answer of the daemon asks for a picture too, so it has to be there before.
	window.press(Modifiers::COMMAND, Key::Num4);
	window.wait_for("ux0:data/notes/list.txt");
	window.press(Modifiers::COMMAND, Key::Num5);
	window.click(text::ANIMATIONS);
	assert!(!window.harness.state().motion.on());
	let file = window.dir.path().join("settings/motion");
	assert_eq!(fs::read_to_string(file).unwrap(), "animations off\n");
	window.harness.step();
	window.press(Modifiers::COMMAND, Key::Num4);
	// Time for egui to settle, and too little for a motion.
	window.harness.run_steps(3);
	assert!(window.rests() > Duration::from_millis(1), "{:?}", window.rests());
}

#[test]
fn every_state_is_on_the_window() {
	let states = [
		("playing", "USB · video 960x544"),
		("no-console", "No PS Vita found."),
		("stock", "The Vita is in its normal USB mode."),
		("companion", "Connected. The video plugin is not running."),
		(
			"no-serial",
			"Picture and sound only. Buttons and files are not available.",
		),
		("silent", "Picture works. VitaCompanion does not answer."),
		("old", "VitaCompanion 1.08 is too old for"),
		("port-denied", "No permission to open the Vita's port."),
		("port-busy", "Another program uses the Vita's port."),
		("camera-denied", &text::problem(&Problem::CameraDenied).what),
		("camera-busy", "Another program shows the Vita's picture."),
		("wifi", "Connected over Wi-Fi."),
	];
	for (state, words) in states {
		Window::new(state).wait_for(words);
	}
}

/// The port of the video plugin opens, nothing reads it, and the try to connect goes on for long.
#[test]
fn a_port_that_never_answers_says_what_to_do() {
	let mut window = Window::with("playing", |backend, _| {
		backend.connect = Box::new(|_, cancel| {
			while !cancel() {
				thread::sleep(Duration::from_millis(5));
			}
			Err(vita_link::Error::Cancelled)
		});
	});
	window.wait_for(text::PICTURE);
	let ago = |window: &mut Window, seconds| {
		window.harness.state_mut().facts.since = Instant::now().checked_sub(Duration::from_secs(seconds));
	};
	ago(&mut window, 5);
	window.wait_for("Waiting for VitaCompanion.");
	assert!(!window.shows("vitacompanion_usb.txt"));
	ago(&mut window, 30);
	window.wait_for("Picture works. VitaCompanion does not answer.");
	assert!(window.shows("create an empty file ur0:tai/vitacompanion_usb.txt"));
	window.press(Modifiers::COMMAND, Key::Num5);
	window.harness.step();
	let below = |w: &Window, name: &str| w.harness.get_by_label(name).rect().center().y;
	let mode = below(&window, text::check(Check::UsbMode));
	let words = window.harness.query_all_by_label(text::status(&Status::Open));
	assert!(
		words
			.into_iter()
			.any(|word| (word.rect().center().y - mode).abs() < 2.0),
		"nothing tells that the USB mode is on"
	);
}

#[test]
fn keys_go_to_the_vita_only_while_the_picture_has_the_focus() {
	let mut window = Window::new("playing");
	window.wait_for(text::PICTURE);
	window.connected();
	window.press(Modifiers::NONE, Key::X);
	window.until("cross", |w| w.sent("release cross"));
	assert!(window.sent("press cross"));
	// A shortcut is no button of the console.
	window.press(Modifiers::COMMAND, Key::Num1);
	window.press(Modifiers::NONE, Key::Tab);
	window.press(Modifiers::NONE, Key::C);
	window.harness.get_by_label(text::PICTURE).focus();
	window.harness.step();
	window.press(Modifiers::NONE, Key::Z);
	window.until("square", |w| w.sent("release square"));
	window.press(Modifiers::NONE, Key::Escape);
	window.press(Modifiers::NONE, Key::Num4);
	// A press on the picture is a finger, and gives it the focus.
	let middle = window.harness.get_by_label(text::PICTURE).rect().center();
	window.harness.hover_at(middle);
	window.harness.drag_at(middle);
	window.harness.step();
	window.until("a finger", |w| w.sent("press front-touch 0 9"));
	window.harness.drop_at(middle);
	window.harness.step();
	window.until("no finger", |w| w.sent("release front-touch 0"));
	window.press(Modifiers::NONE, Key::V);
	window.until("triangle", |w| w.sent("release triangle"));
	for never in ["circle", "l2", "r3"] {
		assert!(!window.sent(never), "{never}");
	}
}

#[test]
fn starts_the_video_plugin() {
	let mut window = Window::new("companion");
	window.click(text::START_VIDEO);
	window.until("the command", |w| w.sent("usb video"));
	window.wait_for(text::PICTURE);
}

#[test]
fn applications_by_keyboard() {
	let mut window = Window::new("playing");
	window.press(Modifiers::COMMAND, Key::Num3);
	window.wait_for("Harbour, DEMO00001, version 01.02");
	window.until("all names", |w| {
		w.shows("VitaShell, VITASHELL") && w.shows("Terminal, DEMO00008")
	});
	window.harness.get_by_label("Harbour, DEMO00001, version 01.02").focus();
	window.harness.step();
	// The first press chooses it, the second one the next.
	window.press(Modifiers::NONE, Key::ArrowRight);
	window.press(Modifiers::NONE, Key::ArrowRight);
	window.press(Modifiers::NONE, Key::Enter);
	window.wait_for("DEMO00007 was started.");
	window.click(text::REMOVE);
	window.wait_for("Remove Marbles?");
	// Cancel has the focus.
	window.press(Modifiers::NONE, Key::Enter);
	window.until("the question is gone", |w| !w.shows("Remove Marbles?"));
	assert!(!window.sent("uninstall"));
	window.click(text::REMOVE);
	window.click(text::REMOVE_NOW);
	window.wait_for("DEMO00007 was removed.");
	window.until("it is off the list", |w| !w.shows("Marbles, DEMO00007"));
}

#[test]
fn a_dropped_file_is_sent_and_replaced_only_after_a_question() {
	let mut window = Window::new("playing");
	window.press(Modifiers::COMMAND, Key::Num4);
	window.wait_for("ux0:data/notes/list.txt. Its copy on this computer is ");
	window.connected();
	window.drop_file("save.bin", b"one");
	window.wait_for("save.bin was sent.");
	window.click(text::CLEAR);
	window.drop_file("save.bin", b"two");
	let read = |w: &Window| w.vita.lock().read("ux0:data/from_pc/save.bin").unwrap().to_vec();
	window.wait_for("exists on the Vita already");
	assert_eq!(read(&window), b"one");
	window.click(text::REPLACE_NOW);
	window.wait_for("save.bin was sent.");
	assert_eq!(read(&window), b"two");
	window.drop_file("text.vpk", b"no package");
	window.wait_for("text.vpk cannot be installed.");
	assert!(!window.harness.state().transfers.unfinished());
}

#[test]
fn quitting_waits_for_an_answer_while_files_are_sent() {
	let mut window = Window::new("playing");
	window.connected();
	window.drop_file("big.bin", &vec![0; 64 << 20]);
	window.wait_for("Buttons are paused while big.bin is sent.");
	assert!(window.close());
	window.wait_for(text::QUIT_TITLE);
	window.click(text::QUIT);
	assert!(window.harness.state().quit);
	window.wait_for("big.bin was cancelled.");
	assert!(!window.close() && window.orders(&ViewportCommand::Visible(false)));
}

#[test]
fn quitting_waits_for_an_answer_while_a_file_waits() {
	for name in ["save.bin", "game.vpk"] {
		let mut window = Window::with("playing", |backend, _| {
			backend.connect = Box::new(|_, _| {
				thread::sleep(Duration::from_secs(1));
				Err(vita_link::Error::Timeout("/dev/ttyACM0".into()))
			});
		});
		window.drop_file(name, b"one");
		assert!(window.close(), "{name} is lost without a word");
		window.wait_for(text::QUIT_TITLE);
	}
}

#[test]
fn full_screen_and_quitting_by_keyboard() {
	let mut window = Window::new("playing");
	window.wait_for(text::PICTURE);
	let quit = KeyboardShortcut::new(Modifiers::COMMAND, Key::Q);
	for (keys, order) in [
		(FULL_SCREEN, ViewportCommand::Fullscreen(true)),
		(quit, ViewportCommand::Close),
	] {
		// `press` ends with a step for the release, which has no orders.
		window.harness.input_mut().events.push(Input::Key {
			key: keys.logical_key,
			physical_key: None,
			pressed: true,
			repeat: false,
			modifiers: keys.modifiers,
		});
		window.harness.step();
		assert!(window.orders(&order), "{order:?}");
	}
}

#[test]
fn quitting_waits_for_recordings_and_photos() {
	let mut window = Window::new("playing");
	window.wait_for(text::PICTURE);
	window.harness.state_mut().recording = Recording::Ending;
	// Each further click on the close button waits too.
	assert!(window.close() && window.close());
	let failed = RecordError::Failed {
		reason: "No space left on device".into(),
		kept: vec!["vita.part.mkv".into()],
	};
	let app = window.harness.state_mut();
	app.tell.send(Event::Recorded(Err(failed)));
	window.wait_for("The recording failed: No space left on device. These parts were kept: vita.part.mkv.");
	assert!(!window.harness.state().quit, "the window stays, so that it can be read");
	window.harness.state_mut().saves = 1;
	assert!(window.close());
	let app = window.harness.state_mut();
	app.tell.send(Event::Saved(Ok("photo.png".into())));
	window.harness.step();
	assert!(window.orders(&ViewportCommand::Close));
	assert!(!window.close());
}

#[test]
fn a_package_replaces_an_application_only_after_a_question() {
	let there = Arc::new(AtomicBool::new(false));
	let flag = there.clone();
	let mut window = Window::with("playing", |backend, vita| {
		backend.connect = Box::new(move |_, _| {
			if flag.load(Ordering::Relaxed) {
				Ok(demo::device(&vita, vita_link::Link::Usb, |_, reply| reply))
			} else {
				Err(vita_link::Error::Disconnected("no console".into()))
			}
		});
	});
	window.press(Modifiers::COMMAND, Key::Num4);
	let path = package(
		window.dir.path(),
		"DEMO00001",
		"00.01",
		&demo::module("SceLibKernel", 1),
	);
	// Nobody can see yet that it is installed already.
	window.drop_path(path);
	window.wait_for(text::NOT_CONNECTED);
	there.store(true, Ordering::Relaxed);
	window.connected();
	window.click(text::TRY_AGAIN);
	window.wait_for("DEMO00001 is installed already, version 01.02. This package, version 00.01, replaces it.");
	window.click(text::CANCEL);
	window.wait_for("A Game was cancelled.");
	// A refusal is no agreement for the next time.
	window.click(text::TRY_AGAIN);
	window.wait_for(text::REPLACE_NOW);
	assert_eq!(window.version("DEMO00001"), "01.02");
	window.click(text::REPLACE_NOW);
	window.wait_for("A Game was installed.");
	assert_eq!(window.version("DEMO00001"), "00.01");
}

#[test]
fn a_cancelled_transfer_can_start_again_at_once() {
	let mut window = Window::new("playing");
	window.connected();
	window.press(Modifiers::COMMAND, Key::Num4);
	for name in ["one.bin", "two.bin", "three.bin"] {
		window.drop_file(name, &vec![1; 8 << 20]);
	}
	window.until("the first one runs", |w| {
		w.harness.state().transfers.running() == Some(text::is_sent("one.bin"))
	});
	// The newest row is on top, and the one that runs is the last.
	window.until("three rows", |w| {
		w.harness.query_all_by_label(text::CANCEL).count() == 3
	});
	let place = window
		.harness
		.get_all_by_label(text::CANCEL)
		.nth(1)
		.unwrap()
		.rect()
		.center();
	window.click_at(place);
	window.click(text::TRY_AGAIN);
	window.until("the third one runs", |w| {
		w.harness.state().transfers.running() == Some(text::is_sent("three.bin"))
	});
	assert!(
		!window.shows(text::CANCELLED_FILES),
		"it waits, and is sent after the third"
	);
	window.wait_for("two.bin was sent.");
}

#[test]
fn a_question_takes_no_answer_that_was_for_something_else() {
	let mut window = Window::new("playing");
	window.connected();
	for id in ["DEMO00001", "DEMO00002"] {
		let path = package(window.dir.path(), id, "00.01", &demo::module("SceLibKernel", 1));
		window.drop_path(path);
	}
	let questions = |w: &Window| w.harness.state().questions.len();
	window.until("two questions", |w| questions(w) == 2);
	window.read();
	// A double click answers one question.
	let place = window.harness.get_by_label(text::REPLACE_NOW).rect().center();
	for pressed in [true, false, true, false] {
		let input = window.harness.input_mut();
		input.events.push(Input::PointerMoved(place));
		input.events.push(Input::PointerButton {
			pos: place,
			button: PointerButton::Primary,
			pressed,
			modifiers: Modifiers::NONE,
		});
		input.predicted_dt = 0.1;
		window.harness.step();
	}
	assert_eq!(questions(&window), 1);
	// A key that is held since before the question, and repeats.
	window.click(text::CANCEL);
	window.press(Modifiers::COMMAND, Key::Num5);
	window.harness.key_down(Key::Enter);
	window.harness.step();
	window.harness.state_mut().ask_to_restart();
	for _ in 0..8 {
		window.harness.key_down(Key::Enter);
		window.harness.step();
	}
	assert_eq!(questions(&window), 1);
	window.harness.key_up(Key::Enter);
	window.press(Modifiers::NONE, Key::Enter);
	assert_eq!(questions(&window), 0);
	// Nor does such a key go on to the console, where it is Start.
	window.press(Modifiers::COMMAND, Key::Num1);
	window.until("the picture is back", |w| w.focus().as_deref() == Some(text::PICTURE));
	window.harness.state_mut().ask_to_restart();
	window.harness.step();
	window.read();
	for _ in 0..8 {
		window.harness.key_down(Key::Enter);
		window.harness.step();
	}
	assert_eq!(questions(&window), 0);
	window.harness.key_up(Key::Enter);
	// Buttons are paused until then.
	window.wait_for("A Game was installed.");
	window.press(Modifiers::NONE, Key::X);
	window.until("cross", |w| w.sent("press cross"));
	assert!(!window.sent("press start"));
}

#[test]
fn the_focus_goes_where_the_user_is() {
	let mut window = Window::new("playing");
	window.wait_for(text::PICTURE);
	window.press(Modifiers::COMMAND, Key::Num5);
	window.harness.step();
	assert_eq!(window.focus().as_deref(), Some(text::SET_UP));
	window.press(Modifiers::COMMAND, Key::Num3);
	window.wait_for("Harbour, DEMO00001, version 01.02");
	assert_eq!(window.focus().as_deref(), Some(text::APPS));
	window.click("Harbour, DEMO00001, version 01.02");
	window.harness.step();
	window.harness.get_by_label(text::REMOVE).focus();
	window.harness.step();
	window.press(Modifiers::NONE, Key::Enter);
	window.wait_for("Remove Harbour?");
	// A question in front of it starts at its harmless answer, and the first one comes back.
	window.harness.state_mut().ask_to_quit();
	window.wait_for(text::QUIT_TITLE);
	window.read();
	assert_eq!(window.focus().as_deref(), Some(text::CANCEL));
	window.press(Modifiers::NONE, Key::Enter);
	window.wait_for("Remove Harbour?");
	window.press(Modifiers::NONE, Key::Enter);
	window.harness.run_steps(3);
	assert_eq!(window.focus().as_deref(), Some(text::REMOVE));
	window.press(Modifiers::COMMAND, Key::Num1);
	window.until("the picture is back", |w| w.focus().as_deref() == Some(text::PICTURE));
}

#[test]
fn a_button_keeps_its_click_and_its_focus_when_something_appears_above_it() {
	let mut window = Window::new("playing");
	window.wait_for(text::PICTURE);
	window.connected();
	window.press(Modifiers::COMMAND, Key::Num4);
	let place = window.harness.get_by_label(text::DETAILS).rect().center();
	window.harness.hover_at(place);
	window.harness.drag_at(place);
	window.harness.step();
	window.harness.state_mut().facts.port = Port::Denied("COM3".into());
	window.harness.step();
	assert!(window.shows("No permission to open the Vita's port."));
	// The new line must not push it out of the window either, not for one picture.
	assert!(window.harness.get_by_label(text::DETAILS).rect().bottom() < 680.0);
	window.harness.drop_at(place);
	window.harness.step();
	assert!(window.harness.state().tab == Tab::Setup);

	let mut window = Window::new("no-console");
	window.press(Modifiers::COMMAND, Key::Num4);
	window.drop_file("one.bin", b"1");
	window.wait_for(text::TRY_AGAIN);
	window.harness.get_by_label(text::TRY_AGAIN).focus();
	window.harness.step();
	window.drop_file("two.bin", b"2");
	window.until("two rows", |w| {
		w.harness.query_all_by_label(text::TRY_AGAIN).count() == 2
	});
	window.harness.step();
	assert_eq!(window.focus().as_deref(), Some(text::TRY_AGAIN));
}

/// Wayland gives no frames to a window on another workspace, so only `logic` runs there.
#[test]
fn a_window_without_the_focus_lets_the_keys_go() {
	let mut window = Window::new("playing");
	window.wait_for(text::PICTURE);
	window.connected();
	window.harness.step();
	window.harness.key_down(Key::X);
	window.harness.step();
	window.until("cross", |w| w.sent("press cross"));
	let hidden = RawInput {
		focused: false,
		..RawInput::default()
	};
	let ctx = window.harness.ctx.clone();
	let mut frame = eframe::Frame::_new_kittest();
	let app = window.harness.state_mut();
	let _ = ctx.run_logic(&hidden, |ctx| eframe::App::logic(app, ctx, &mut frame));
	let end = Instant::now() + Duration::from_secs(10);
	while !window.sent("release cross") {
		assert!(Instant::now() < end, "cross stays held");
		thread::sleep(Duration::from_millis(4));
	}
}

#[test]
fn the_video_plugin_is_asked_for_once_and_again_after_a_restart() {
	let slot = Arc::new(Mutex::new(None::<UsbReport>));
	let usb = slot.clone();
	let refuse = Arc::new(AtomicBool::new(false));
	let refuses = refuse.clone();
	let mut window = Window::with("companion", |backend, vita| {
		backend.usb = Box::new(move |report| *slot.lock().unwrap() = Some(report));
		answers(backend, vita, move |line| {
			if line != "usb video" {
				return None;
			}
			thread::sleep(Duration::from_millis(200));
			let refused = || Err(vita_link::Error::Refused("no such module".into()));
			refuse.load(Ordering::Relaxed).then(refused)
		});
	});
	let plug = |window: &mut Window, product: Option<u16>| {
		usb.lock().unwrap().as_mut().unwrap()(product.map(|product| Usb::new(product, 0x0100)));
		window.harness.step();
	};
	plug(&mut window, Some(Usb::COMPANION));
	window.click(text::START_VIDEO);
	window.harness.step();
	assert!(
		!window.shows(text::START_VIDEO),
		"there is nothing to click a second time"
	);
	window.until("the command", |w| w.sent("usb video"));
	// The console leaves USB for a moment to do it.
	plug(&mut window, None);
	window.wait_for(text::VIDEO_STARTS);
	plug(&mut window, Some(Usb::VIDEO));
	plug(&mut window, None);
	// The answer to the first command can come as late as this.
	thread::sleep(Duration::from_millis(400));
	window.harness.step();
	refuses.store(true, Ordering::Relaxed);
	plug(&mut window, Some(Usb::COMPANION));
	window.click(text::START_VIDEO);
	window.wait_for("The video plugin did not start.");
	// The user copies it and restarts the console.
	plug(&mut window, None);
	plug(&mut window, Some(Usb::COMPANION));
	window.wait_for("The video plugin is not running.");
}

#[test]
fn the_arrows_go_through_tiles_and_rows() {
	let mut window = Window::new("playing");
	window.press(Modifiers::COMMAND, Key::Num3);
	window.until("all names", |w| {
		w.shows("VitaShell, VITASHELL") && w.shows("Terminal, DEMO00008") && w.shows("DEMO00004, version")
	});
	let chosen = |w: &Window| w.harness.state().apps.chosen();
	let go = |window: &mut Window, keys: &[(Key, &str)]| {
		for (key, id) in keys {
			window.press(Modifiers::NONE, *key);
			window.harness.step();
			assert_eq!(chosen(window).as_deref(), Some(*id), "{key:?}");
		}
	};
	window.click("Harbour, DEMO00001, version 01.02");
	window.harness.step();
	// Five side by side, and four below.
	go(
		&mut window,
		&[
			(Key::ArrowDown, "DEMO00005"),
			(Key::ArrowUp, "DEMO00001"),
			(Key::ArrowLeft, "DEMO00001"),
			(Key::ArrowRight, "DEMO00007"),
			(Key::End, "DEMO00004"),
			(Key::ArrowDown, "DEMO00004"),
			(Key::ArrowRight, "DEMO00004"),
			(Key::Home, "DEMO00001"),
		],
	);
	window.click(text::LIST);
	window.click("Harbour, DEMO00001, version 01.02");
	window.harness.step();
	go(
		&mut window,
		&[
			(Key::ArrowDown, "DEMO00007"),
			(Key::ArrowUp, "DEMO00001"),
			(Key::End, "DEMO00004"),
		],
	);
	assert!(
		window
			.harness
			.get_by_label("星の旅, DEMO00004, version 01.00")
			.rect()
			.bottom()
			< 680.0
	);
}

#[test]
fn the_rail_keeps_its_names_in_a_narrow_window() {
	let mut window = Window::new("playing");
	for width in [480.0, 980.0] {
		window.harness.set_size([width, 360.0].into());
		window.harness.run_steps(3);
		for name in text::TABS {
			window.click(name);
			let rect = window.harness.get_by_label(name).rect();
			assert!(rect.height() >= 28.0 && rect.bottom() < 360.0, "{name}: {rect:?}");
		}
	}
}

#[test]
fn every_stop_of_the_tab_key_has_a_name() {
	let mut window = Window::new("companion");
	window.connected();
	for key in [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5] {
		window.press(Modifiers::COMMAND, key);
		window.harness.step();
		let mut stops = Vec::new();
		for _ in 0..96 {
			window.press(Modifiers::NONE, Key::Tab);
			window.harness.step();
			let name = window.focus();
			assert!(name.is_some(), "{key:?}: nothing after {stops:?}");
			stops.extend(name);
		}
		assert!(!stops.iter().any(|stop| stop == "Resize panel"), "{key:?}: {stops:?}");
		let sections = text::TABS.iter().filter(|name| stops.iter().any(|stop| stop == *name));
		assert_eq!(sections.count(), text::TABS.len(), "{key:?}: {stops:?}");
	}
}

#[test]
fn the_link_shows_how_much_was_sent() {
	let mut window = Window::new("playing");
	window.connected();
	window.drop_file("big.bin", &vec![0; 16 << 20]);
	window.until("a part of it", |w| {
		w.harness
			.state()
			.transfers
			.part()
			.is_some_and(|part| part > 0.1 && part < 1.0)
	});
	window.wait_for("big.bin was sent.");
	assert_eq!(window.harness.state().transfers.part(), None);
}

#[test]
fn a_path_shows_its_end_and_what_was_clicked() {
	use kit::PathClick;

	let path = ["ux0:", "app", "PCSE00000", "sce_sys", "livearea", "contents"];
	let mut before = path.len() + 1;
	for width in [600.0, 300.0, 180.0] {
		let mut harness = Harness::builder().with_size([width, 40.0]).build_ui_state(
			|ui, clicked| *clicked = kit::path(ui, &path, "Type a path").or(*clicked),
			None,
		);
		harness.ctx.set_fonts(look::fonts());
		harness.run_steps(2);
		let there = path.iter().filter(|name| harness.query_by_label(name).is_some());
		let shown = there.count();
		assert!(shown < before && shown >= 2, "{width}: {shown}");
		assert_eq!(width == 600.0, shown == path.len());
		before = shown;
		harness.get_by_label("contents").click();
		harness.run_steps(2);
		assert_eq!(*harness.state(), Some(PathClick::Segment(5)));
		// Behind the "…" is the last folder that found no room.
		if shown < path.len() {
			harness.get_by_label(path[path.len() - shown]).click();
			harness.run_steps(2);
			assert_eq!(*harness.state(), Some(PathClick::Segment(path.len() - shown)));
		}
		let free = harness.get_by_label("Type a path").rect().right_center();
		harness.hover_at(free - eframe::egui::vec2(4.0, 0.0));
		harness.drag_at(free - eframe::egui::vec2(4.0, 0.0));
		harness.drop_at(free - eframe::egui::vec2(4.0, 0.0));
		harness.run_steps(2);
		assert_eq!(*harness.state(), Some(PathClick::Edit));
	}
}

#[test]
fn the_menu_of_sizes_stays_in_a_narrow_window() {
	for width in [480.0, 660.0, 760.0, 980.0] {
		let mut window = Window::new("playing");
		window.harness.set_size([width, 480.0].into());
		window.harness.run_steps(3);
		let menu = window.harness.get_by_label(text::SIZE).rect();
		assert!(menu.right() <= width && menu.height() < 40.0, "{width}: {menu:?}");
	}
}

#[test]
fn text_from_outside_leaves_room_for_the_rest() {
	let mut window = Window::with("playing", |backend, vita| {
		answers(backend, vita, |line| {
			let long = || Err(vita_link::Error::Refused("error ".repeat(2_000)));
			(line.starts_with("launch") || line == "panel off").then(long)
		});
	});
	window.wait_for(text::PICTURE);
	window.connected();
	let height = |w: &Window, text: &str| w.harness.get_by_label_contains(text).rect().height();
	window.click(text::PANEL_OFF);
	window.wait_for("The Vita refused: error");
	assert!(height(&window, "The Vita refused: error") < 60.0);
	let toggled = window.harness.get_by_label(text::PANEL_OFF).accesskit_node().toggled();
	assert_eq!(toggled, Some(accesskit::Toggled::False), "the panel is lit");
	let folder = window.dir.path().join("mods");
	fs::create_dir(&folder).unwrap();
	for n in 0..60 {
		fs::write(
			folder.join(format!("plugin{n}.suprx")),
			demo::module("SceVshBridge", MOUNT),
		)
		.unwrap();
	}
	window.drop_path(folder);
	window.wait_for("The app found 59 more.");
	assert!(height(&window, "The app found 59 more.") < 60.0);
	window.harness.state_mut().package(Ok(Package {
		path: "game.vpk".into(),
		name: text::short(&"A game with a name ".repeat(1_000)),
		id: "DEMO00001".into(),
		version: "01.00".into(),
		installed: Some("01.02".into()),
		findings: Vec::new(),
	}));
	window.wait_for(text::REPLACE_NOW);
	window.harness.step();
	let button = window.harness.get_by_label(text::REPLACE_NOW).rect();
	assert!(button.min.y > 0.0 && button.max.y < 680.0, "{button:?}");
}

#[test]
fn photos_are_files() {
	let mut window = Window::new("playing");
	window.wait_for(text::PICTURE);
	window.press(Modifiers::NONE, Key::F2);
	window.wait_for("Saved ");
	assert_eq!(fs::read_dir(window.dir.path().join("Vita")).unwrap().count(), 1);
}

#[test]
fn set_up_has_every_check_and_the_log() {
	let mut window = Window::new("port-denied");
	window.click(text::DETAILS);
	for words in ["Vita on USB", "Problem", "Triangle", text::LOG] {
		window.wait_for(words);
	}
	for words in [text::COPY_RULE, "70-ps-vita.rules"] {
		assert_eq!(window.shows(words), cfg!(target_os = "linux"), "{words}");
	}
	assert!(window.shows("No permission to open the Vita's port."));
}
