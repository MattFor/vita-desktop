//! FPS mode on the whole window: what the console gets, and that nothing stays held on any way out.

use std::fs;
use std::thread;
use std::time::Duration;

use eframe::egui::{CursorIcon, PointerButton, Pos2, RawInput, pos2};
use egui_kittest::kittest::Queryable;

use super::*;
use crate::app::Event as News;
use crate::app::tests::Window;
use crate::console::Report;
use crate::state::{Camera, Port};

const NONE: Modifiers = Modifiers::NONE;
const LEFT: PointerButton = PointerButton::Primary;

/// Something that ends the mode, with its name.
type Way<'a> = (&'a str, &'a dyn Fn(&mut Window));

impl Window {
	/// The picture plays, and buttons work.
	fn plays() -> Self {
		let mut window = Self::new("playing");
		window.wait_for(text::PICTURE);
		window.connected();
		window.harness.step();
		window
	}

	/// The same in FPS mode.
	fn fps() -> Self {
		let mut window = Self::plays();
		window.tap(Key::F4, true);
		window.tap(Key::F4, false);
		assert!(window.aims());
		window
	}

	fn aims(&self) -> bool {
		self.harness.state().fps.on
	}

	/// One event and one picture, so that the orders of this picture can be read.
	fn event(&mut self, event: Event) {
		self.harness.input_mut().events.push(event);
		self.harness.step();
	}

	fn tap(&mut self, key: Key, pressed: bool) {
		self.event(Event::Key {
			key,
			physical_key: None,
			pressed,
			repeat: false,
			modifiers: NONE,
		});
	}

	fn mouse(&mut self, button: PointerButton, pos: Pos2, pressed: bool) {
		self.event(Event::PointerButton {
			pos,
			button,
			pressed,
			modifiers: NONE,
		});
	}

	/// Walk, turn and shoot.
	fn holds(&mut self) {
		self.tap(Key::W, true);
		self.mouse(LEFT, pos2(490.0, 340.0), true);
		self.event(Event::MouseMoved(vec2(300.0, 0.0)));
		self.until("everything is held", |w| {
			["press left-stick 128 0", "press r1", "press right-stick"]
				.iter()
				.all(|what| w.sent(what))
		});
	}

	fn grab(&self, mode: CursorGrab) -> bool {
		self.orders(&ViewportCommand::CursorGrab(mode))
	}

	/// The last thing that the console heard about each of these.
	fn last(&self, input: &str) -> String {
		let lines = self.vita.lock().commands.join("; ");
		let commands = lines.split("; ").filter(|c| c.contains(input) || *c == "release all");
		commands.last().unwrap_or_default().to_owned()
	}
}

#[test]
fn the_mouse_turns_and_shoots() {
	let mut window = Window::plays();
	window.tap(Key::F4, true);
	assert!(window.grab(CursorGrab::Confined) && window.grab(CursorGrab::Locked));
	assert_eq!(window.harness.output().platform_output.cursor_icon, CursorIcon::None);
	assert!(window.shows(text::FPS_ON));
	window.holds();
	// It is let go without another picture of the window.
	let end = Instant::now() + Duration::from_secs(10);
	while window.last("right-stick") != "release right-stick" {
		assert!(Instant::now() < end, "the stick stays");
		thread::sleep(Duration::from_millis(2));
	}
	window.tap(Key::ArrowUp, true);
	window.mouse(PointerButton::Secondary, pos2(5.0, 5.0), true);
	window.until("aim", |w| w.sent("press l1") && w.sent("press up"));
	window.tap(Key::Escape, true);
	assert!(!window.aims() && window.grab(CursorGrab::None) && !window.shows(text::FPS_ON));
	assert_ne!(window.harness.output().platform_output.cursor_icon, CursorIcon::None);
	assert_eq!(window.focus().as_deref(), Some(text::PICTURE), "Esc does one thing");
	// The keys and the mouse are what they were.
	window.tap(Key::S, true);
	window.until("down", |w| w.sent("press down"));
	assert!(!window.sent("touch"));
	let middle = window.harness.get_by_label(text::PICTURE).rect().center();
	window.harness.hover_at(middle);
	window.harness.drag_at(middle);
	window.harness.step();
	window.until("a finger", |w| w.sent("press front-touch 0 9"));
}

#[test]
fn every_way_out_lets_everything_go() {
	let hidden = |window: &mut Window| {
		let raw = RawInput {
			focused: false,
			..RawInput::default()
		};
		let ctx = window.harness.ctx.clone();
		let mut frame = eframe::Frame::_new_kittest();
		let app = window.harness.state_mut();
		let output = ctx.run_logic(&raw, |ctx| eframe::App::logic(app, ctx, &mut frame));
		let orders = &output.viewport_commands[&ctx.viewport_id()];
		assert!(orders.contains(&ViewportCommand::CursorGrab(CursorGrab::None)));
	};
	let tell = |window: &mut Window, news| {
		window.harness.state().tell.send(news);
		window.harness.step();
	};
	let ways: [Way<'_>; 11] = [
		("Esc", &|w| w.tap(Key::Escape, true)),
		("F4", &|w| w.tap(Key::F4, true)),
		("another section", &|w| {
			w.event(Event::Key {
				key: Key::Num3,
				physical_key: None,
				pressed: true,
				repeat: false,
				modifiers: Modifiers::COMMAND,
			});
		}),
		("another window", &|w| {
			w.harness.input_mut().focused = false;
			w.harness.step();
		}),
		("another window over it", &hidden),
		("no picture", &|w| tell(w, News::Camera(Camera::Closed))),
		("no buttons", &|w| {
			tell(w, News::Console(Report::Port(Port::Unknown, 0)));
		}),
		("no cable", &|w| tell(w, News::Usb(None))),
		("a question", &|w| {
			w.harness.state_mut().ask_to_restart();
			w.harness.step();
		}),
		("the end", &|w| assert!(!w.close())),
		("the end without a word", &|w| {
			eframe::App::on_exit(w.harness.state_mut());
		}),
	];
	for (name, way) in ways {
		let mut window = Window::fps();
		window.holds();
		way(&mut window);
		// These two draw nothing any more.
		let blind = ["another window over it", "the end without a word"].contains(&name);
		let mut free = window.grab(CursorGrab::None);
		let end = Instant::now() + Duration::from_secs(10);
		for input in ["left-stick", "right-stick", "r1"] {
			while !window.last(input).starts_with("release") {
				assert!(Instant::now() < end, "{name}: {input} stays held");
				thread::sleep(Duration::from_millis(2));
				if !blind {
					window.harness.step();
					free |= window.grab(CursorGrab::None);
				}
			}
		}
		assert!(blind || free, "{name}: the pointer stays locked");
		if name == "the end without a word" {
			continue;
		}
		assert!(!window.aims(), "{name}");
		// The mouse and the repeats of a key go on, and mean nothing.
		window.event(Event::MouseMoved(vec2(300.0, 0.0)));
		window.harness.step();
		assert!(window.last("right-stick").starts_with("release"), "{name}");
	}
}

/// The menus of some games react only to a touch.
#[test]
fn one_key_goes_to_a_menu_and_back() {
	let mut window = Window::fps();
	let middle = window.harness.get_by_label(text::PICTURE).rect().center();
	for go in 1..=3 {
		window.holds();
		for pressed in [true, false] {
			window.tap(Key::F4, pressed);
		}
		assert!(!window.aims());
		for pressed in [true, false] {
			window.mouse(LEFT, middle, pressed);
		}
		window.until("a touch", |w| {
			let commands = w.vita.lock().commands.join("; ");
			commands.matches("press front-touch").count() == go && commands.matches("release front-touch").count() == go
		});
		for pressed in [true, false] {
			window.tap(Key::F4, pressed);
		}
		assert!(window.aims());
	}
}

#[test]
fn it_starts_only_on_the_screen_section_with_buttons() {
	let mut window = Window::plays();
	window.harness.state_mut().ask_to_restart();
	window.tap(Key::F4, true);
	assert!(!window.aims());
	let mut window = Window::new("no-serial");
	window.wait_for(text::PICTURE);
	window.tap(Key::F4, true);
	assert!(!window.aims(), "there are no buttons");
	let mut window = Window::plays();
	window.press(Modifiers::COMMAND, Key::Num2);
	window.tap(Key::F4, true);
	assert!(!window.aims(), "it is a key of the Screen section");
}

#[test]
fn esc_leaves_fps_mode_and_then_full_screen() {
	let mut window = Window::plays();
	let viewports = &mut window.harness.input_mut().viewports;
	viewports.values_mut().for_each(|v| v.fullscreen = Some(true));
	window.harness.step();
	assert!(!window.shows(text::FPS_ENDS));
	window.tap(Key::F4, true);
	window.harness.step();
	assert!(window.shows(text::FPS_ENDS));
	window.holds();
	window.tap(Key::Escape, true);
	let leave = ViewportCommand::Fullscreen(false);
	assert!(!window.aims() && !window.orders(&leave));
	window.tap(Key::Escape, false);
	window.tap(Key::Escape, true);
	assert!(window.orders(&leave));
}

#[test]
fn the_hidden_pointer_touches_nothing_on_the_window() {
	let mut window = Window::plays();
	let files = window.harness.get_by_label(text::TABS[1]).rect().center();
	window.harness.hover_at(files);
	window.harness.step();
	// The click that starts it, then the pointer lies on a section.
	window.harness.get_by_label_contains(text::FPS).click();
	window.harness.run_steps(3);
	assert!(window.aims());
	window.event(Event::PointerMoved(files));
	assert!(window.orders(&ViewportCommand::CursorPosition(pos2(490.0, 340.0))));
	window.event(Event::PointerMoved(pos2(500.0, 340.0)));
	assert!(!window.orders(&ViewportCommand::CursorPosition(pos2(490.0, 340.0))));
	for pressed in [true, false] {
		window.mouse(LEFT, files, pressed);
	}
	window.until("a shot", |w| w.sent("release r1"));
	window.tap(Key::X, true);
	window.until("cross", |w| w.sent("press cross"));
	assert!(window.aims() && window.harness.state().tab == Tab::Screen);
}

#[test]
fn tab_is_a_button_and_does_not_move_the_focus() {
	let mut window = Window::fps();
	for (go, modifiers) in [NONE, Modifiers::SHIFT].into_iter().enumerate() {
		for pressed in [true, false] {
			window.event(Event::Key {
				key: Key::Tab,
				physical_key: Some(Key::Tab),
				pressed,
				repeat: false,
				modifiers,
			});
			window.harness.step();
			assert_eq!(window.focus().as_deref(), Some(text::PICTURE));
		}
		window.until("select", |w| {
			let commands = w.vita.lock().commands.join("; ");
			commands.matches("press select").count() == go + 1 && commands.matches("release select").count() == go + 1
		});
	}
	// Without the mode it goes on to the next control.
	window.tap(Key::F4, true);
	window.tap(Key::F4, false);
	window.tap(Key::Tab, true);
	window.harness.step();
	assert_ne!(window.focus().as_deref(), Some(text::PICTURE));
}

#[test]
fn the_button_is_in_no_third_row() {
	for (width, height) in [(480.0, 360.0), (640.0, 520.0), (980.0, 680.0)] {
		let mut window = Window::plays();
		window.harness.set_size([width, height].into());
		window.harness.run_steps(3);
		let rect = |w: &Window, name: &str| w.harness.get_by_label_contains(name).rect();
		let picture = rect(&window, text::PICTURE);
		for _ in 0..2 {
			let (button, sizes) = (rect(&window, text::FPS), rect(&window, text::SIZE));
			assert!(
				button.right() < width - 8.0 && (button.top() - sizes.top()).abs() < 4.0,
				"{width}: {button:?}"
			);
			window.tap(Key::F4, true);
			window.harness.run_steps(2);
			let now = rect(&window, text::PICTURE);
			assert!(now.height() > picture.height() - 1.0, "{width}: the picture jumps");
			window.harness.state_mut().say("");
			window.harness.step();
		}
	}
}

#[test]
fn the_settings_are_kept() {
	let mut window = Window::plays();
	window.press(Modifiers::COMMAND, Key::Num5);
	window.harness.step();
	window.harness.get_by_label(text::FPS).focus();
	window.harness.run_steps(3);
	window.press(NONE, Key::Enter);
	window.harness.run_steps(2);
	assert!(window.shows("R: Left click") && window.shows("Left stick up: W") && window.shows("Up: Arrow up"));
	window.harness.get_by_label(text::SENSITIVITY).focus();
	window.harness.run_steps(3);
	window.press(NONE, Key::ArrowRight);
	window.harness.run_steps(2);
	let read = |w: &Window, name: &str| fs::read_to_string(w.dir.path().join("settings").join(name)).unwrap();
	assert_eq!(read(&window, "mouse"), "sensitivity 51\ndead-zone 20\n");
	assert!(window.shows("51"));
	// Any button of the mouse, on the place that waits. The left one asks for no other key when it is let go.
	window.harness.get_by_label("Select: Tab").focus();
	window.harness.run_steps(3);
	window.click("Select: Tab");
	window.harness.step();
	assert!(window.shows("Select: Press a key"));
	window.press(NONE, Key::Tab);
	window.harness.run_steps(2);
	assert!(window.shows("Select: Tab") && !window.shows("Press a key"));
	for (name, button, word) in [
		("Cross: X", PointerButton::Extra1, "Mouse 4"),
		("Cross: Mouse 4", LEFT, "Left click"),
	] {
		window.harness.get_by_label(name).focus();
		window.harness.run_steps(3);
		window.click(name);
		window.harness.run_steps(2);
		let place = window.harness.get_by_label("Cross: Press a key").rect().center();
		for pressed in [true, false] {
			window.mouse(button, place, pressed);
		}
		window.harness.run_steps(2);
		assert!(
			window.shows(&format!("Cross: {word}")) && !window.shows("Press a key"),
			"{word}"
		);
	}
	assert_eq!(read(&window, "keys-fps"), "cross MouseLeft Space\nr1 E\n");
	window.click("Cross: Left click");
	window.harness.step();
	assert!(window.shows("Cross: Press a key"), "a click works again");
	window.press(NONE, Key::Escape);
	// The usual keys are what they were, and the mouse is none of them.
	window.harness.get_by_label(text::KEYS_USUAL).focus();
	window.harness.run_steps(3);
	window.press(NONE, Key::Enter);
	window.harness.run_steps(2);
	assert!(window.shows("Cross: X") && window.shows("Up: W") && !window.shows(": Left click"));
	assert!(!window.dir.path().join("settings/keys").exists());
}
