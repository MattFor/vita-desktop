//! Keys, mouse and pads as one state of the console's inputs. Only what changes is sent.

pub mod pads;

use std::collections::VecDeque;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use eframe::egui::{Event, Key, PointerButton, Pos2, Rect};
use vita_link::Command;
use vita_link::command::{Button, Input, Panel, Side};

/// An input that is let go at once is held for this long, so that a game sees it in at least one of its pictures.
pub const HOLD: Duration = Duration::from_millis(35);

/// The keys of the buttons, by their place on a US keyboard.
pub const BUTTONS: [(Key, Button); 22] = [
	(Key::ArrowUp, Button::Up),
	(Key::ArrowDown, Button::Down),
	(Key::ArrowLeft, Button::Left),
	(Key::ArrowRight, Button::Right),
	(Key::W, Button::Up),
	(Key::S, Button::Down),
	(Key::A, Button::Left),
	(Key::D, Button::Right),
	(Key::X, Button::Cross),
	(Key::Space, Button::Cross),
	(Key::C, Button::Circle),
	(Key::Z, Button::Square),
	(Key::V, Button::Triangle),
	(Key::Q, Button::L1),
	(Key::E, Button::R1),
	(Key::Num1, Button::L2),
	(Key::Num3, Button::R2),
	(Key::Num2, Button::L3),
	(Key::Num4, Button::R3),
	(Key::Enter, Button::Start),
	(Key::Backspace, Button::Select),
	(Key::P, Button::Ps),
];

/// The keys of the sticks: up, left, down, right.
const STICKS: [[Key; 4]; 2] = [[Key::T, Key::F, Key::G, Key::H], [Key::I, Key::J, Key::K, Key::L]];

const SIDES: [Side; 2] = [Side::Left, Side::Right];
const PANELS: [Panel; 2] = [Panel::Front, Panel::Rear];

/// Everything that is held down. The console's touch panels have twice the pixels of its screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Held {
	/// One bit for each of [`Button::ALL`].
	buttons: u32,
	/// Left and right, where they are not in the middle.
	sticks: [Option<[u8; 2]>; 2],
	/// Front and rear, one finger each.
	touch: [Option<[u16; 2]>; 2],
}

impl Held {
	fn set(&mut self, button: Button, down: bool) {
		let bit = 1 << Button::ALL.iter().position(|b| *b == button).unwrap_or_default();
		if down {
			self.buttons |= bit;
		} else {
			self.buttons &= !bit;
		}
	}

	/// Both together; a stick or a finger of `self` comes first.
	fn and(self, other: Self) -> Self {
		Self {
			buttons: self.buttons | other.buttons,
			sticks: [self.sticks[0].or(other.sticks[0]), self.sticks[1].or(other.sticks[1])],
			touch: [self.touch[0].or(other.touch[0]), self.touch[1].or(other.touch[1])],
		}
	}
}

/// What to send so that a console that holds `old` holds `new`.
fn changes(old: Held, new: Held) -> impl Iterator<Item = Command> {
	let buttons = Button::ALL.iter().enumerate().filter_map(move |(i, button)| {
		let bit = 1 << i;
		let input = Input::Button(*button);
		((old.buttons ^ new.buttons) & bit != 0).then_some(if new.buttons & bit != 0 {
			Command::Press(input)
		} else {
			Command::Release(input)
		})
	});
	let sticks = (0..2)
		.filter(move |i| old.sticks[*i] != new.sticks[*i])
		.map(move |i| match new.sticks[i] {
			Some([x, y]) => Command::Press(Input::Stick(SIDES[i], x, y)),
			None => Command::Release(Input::Stick(SIDES[i], 128, 128)),
		});
	let touch = (0..2)
		.filter(move |i| old.touch[*i] != new.touch[*i])
		.map(move |i| match new.touch[i] {
			Some([x, y]) => Command::Press(Input::Touch(PANELS[i], 0, x, y)),
			None => Command::Release(Input::Touch(PANELS[i], 0, 0, 0)),
		});
	buttons.chain(sticks).chain(touch)
}

/// Keyboard and mouse.
#[derive(Debug, Default)]
pub struct Board {
	held: Held,
	/// The keys of [`BUTTONS`] that are down: two of them can hold one button.
	keys: [bool; BUTTONS.len()],
	/// The keys of [`STICKS`] that are down.
	sticks: [[bool; 4]; 2],
}

impl Board {
	/// Take one event and return what is held after it, if that may have changed. `drawn` is the rectangle of the
	/// picture; `over` tells whether the pointer is on the picture and nothing covers it there.
	pub fn event(&mut self, event: &Event, drawn: Rect, over: bool) -> Option<Held> {
		match event {
			Event::Key {
				key,
				physical_key,
				pressed,
				repeat,
				modifiers,
			} => {
				// The press that it repeats may have been for something else, such as a question.
				if *repeat {
					return None;
				}
				// A shortcut of the app is no button, but a key that is let go is let go.
				if *pressed && (modifiers.ctrl || modifiers.alt || modifiers.command) {
					return None;
				}
				self.key(physical_key.unwrap_or(*key), *pressed)?;
			}
			Event::PointerButton {
				pos, button, pressed, ..
			} => {
				let finger = match button {
					PointerButton::Primary => &mut self.held.touch[0],
					PointerButton::Secondary => &mut self.held.touch[1],
					_ => return None,
				};
				if *pressed && !(over && drawn.contains(*pos)) {
					return None;
				}
				*finger = pressed.then(|| touch_at(*pos, drawn));
			}
			Event::PointerMoved(pos) => {
				for finger in self.held.touch.iter_mut().flatten() {
					*finger = touch_at(*pos, drawn);
				}
			}
			_ => return None,
		}
		Some(self.held)
	}

	fn key(&mut self, key: Key, down: bool) -> Option<()> {
		if let Some(i) = BUTTONS.iter().position(|(k, _)| *k == key) {
			self.keys[i] = down;
			let button = BUTTONS[i].1;
			let held = BUTTONS.iter().zip(self.keys).any(|((_, b), down)| down && *b == button);
			self.held.set(button, held);
			return Some(());
		}
		let (side, way) = STICKS
			.iter()
			.enumerate()
			.find_map(|(side, keys)| Some((side, keys.iter().position(|k| *k == key)?)))?;
		self.sticks[side][way] = down;
		let [up, left, below, right] = self.sticks[side];
		let axis = |low: bool, high: bool| match (low, high) {
			(true, false) => 0,
			(false, true) => 255,
			_ => 128,
		};
		let place = [axis(left, right), axis(up, below)];
		self.held.sticks[side] = (place != [128, 128]).then_some(place);
		Some(())
	}
}

/// A place in the drawn picture on the console's touch panel. Outside it is the nearest edge.
fn touch_at(pos: Pos2, drawn: Rect) -> [u16; 2] {
	let part = (pos - drawn.min) / drawn.size();
	// A cast of a float clamps, and turns the NaN of an empty rectangle into 0.
	[
		((part.x * 1920.0) as u16).min(1919),
		((part.y * 1088.0) as u16).min(1087),
	]
}

/// The one state of all inputs, between the window, the pads and the thread that talks to the console.
pub struct Controls {
	state: Mutex<State>,
	/// Wakes the thread that sends.
	wake: Box<dyn Fn() + Send + Sync>,
}

#[derive(Default)]
struct State {
	board: Held,
	pads: Held,
	/// Keys and mouse count while the picture has the focus, pads while the window has it and shows the picture.
	picture: bool,
	window: bool,
	/// The console is connected and takes inputs.
	open: bool,
	/// What the console holds once the queue is sent.
	sent: Held,
	queue: VecDeque<Command>,
}

impl Controls {
	/// Nothing is held and nothing is sent until [`Controls::start`]. `wake` is called when there is something to send.
	pub fn new(wake: impl Fn() + Send + Sync + 'static) -> Self {
		Self {
			state: Mutex::default(),
			wake: Box::new(wake),
		}
	}

	fn update<R>(&self, change: impl FnOnce(&mut State) -> R) -> R {
		let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
		let result = change(&mut state);
		let mut held = Held::default();
		if state.open && state.picture {
			held = state.board;
		}
		if state.open && state.window {
			held = held.and(state.pads);
		}
		for command in changes(state.sent, held) {
			push(&mut state.queue, command);
		}
		state.sent = held;
		if !state.queue.is_empty() {
			(self.wake)();
		}
		result
	}

	/// What keyboard and mouse hold now.
	pub fn board(&self, held: Held) {
		self.update(|s| s.board = held);
	}

	/// What the pads hold now.
	pub fn pads(&self, held: Held) {
		self.update(|s| s.pads = held);
	}

	/// Whether the picture has the focus, and whether the window has it and shows the picture. What loses it is let go.
	pub fn focus(&self, picture: bool, window: bool) {
		self.update(|s| {
			(s.picture, s.window) = (picture, window);
			if !picture {
				s.board = Held::default();
			}
		});
	}

	/// The console takes inputs: let go of what an earlier program may have left, then press what is held now.
	pub fn start(&self) {
		self.update(|s| {
			s.queue = [Command::ReleaseAll].into();
			(s.open, s.sent) = (true, Held::default());
		});
	}

	/// Let everything go and send nothing more until [`Controls::start`].
	pub fn pause(&self) {
		self.update(|s| s.open = false);
	}

	/// The console went away with everything that was queued.
	pub fn lost(&self) {
		self.update(|s| {
			(s.open, s.sent) = (false, Held::default());
			s.queue.clear();
		});
	}

	/// What to send now, in order. An input is not let go in the same go in which it is pressed: when something is
	/// [left](Controls::waiting), wait for [`HOLD`] first.
	pub fn take(&self) -> Vec<Command> {
		self.update(|s| {
			let mut now = Vec::new();
			while let Some(next) = s.queue.pop_front() {
				let too_soon = matches!(&next, Command::Release(input)
					if now.iter().any(|c| matches!(c, Command::Press(i) if same(i, input))));
				if too_soon {
					s.queue.push_front(next);
					break;
				}
				now.push(next);
			}
			now
		})
	}

	/// Whether anything is held down on the console.
	pub fn holds(&self) -> bool {
		self.state.lock().unwrap_or_else(PoisonError::into_inner).sent != Held::default()
	}

	/// Whether something is still to be sent.
	pub fn waiting(&self) -> bool {
		!self
			.state
			.lock()
			.unwrap_or_else(PoisonError::into_inner)
			.queue
			.is_empty()
	}
}

/// Whether both are the same button, stick or finger, wherever it is.
fn same(a: &Input, b: &Input) -> bool {
	match (a, b) {
		(Input::Button(a), Input::Button(b)) => a == b,
		(Input::Stick(a, ..), Input::Stick(b, ..)) => a == b,
		(Input::Touch(a, i, ..), Input::Touch(b, j, ..)) => a == b && i == j,
		_ => false,
	}
}

/// Queue a command. While the console is slow, of the places of a stick or finger only the first and the newest stay.
fn push(queue: &mut VecDeque<Command>, command: Command) {
	if let Command::Press(input @ (Input::Stick(..) | Input::Touch(..))) = &command {
		let mut places = queue
			.iter_mut()
			.rev()
			.filter(|c| matches!(c, Command::Press(i) | Command::Release(i) if same(i, input)));
		if let (Some(newest @ Command::Press(_)), Some(Command::Press(_))) = (places.next(), places.next()) {
			*newest = command;
			return;
		}
	}
	queue.push_back(command);
}

#[cfg(test)]
mod tests {
	use std::sync::Arc;
	use std::sync::atomic::{AtomicU32, Ordering};

	use eframe::egui::{Modifiers, pos2, vec2};

	use super::*;

	const DRAWN: Rect = Rect {
		min: pos2(100.0, 50.0),
		max: pos2(580.0, 322.0),
	};

	fn key(key: Key, pressed: bool) -> Event {
		Event::Key {
			key,
			physical_key: None,
			pressed,
			repeat: false,
			modifiers: Modifiers::NONE,
		}
	}

	fn mouse(button: PointerButton, x: f32, y: f32, pressed: bool) -> Event {
		Event::PointerButton {
			pos: pos2(x, y),
			button,
			pressed,
			modifiers: Modifiers::NONE,
		}
	}

	fn sent(controls: &Controls) -> String {
		let texts: Vec<_> = controls.take().iter().map(ToString::to_string).collect();
		texts.join("; ")
	}

	/// Controls of a connected console, with the focus on the picture.
	fn controls() -> Controls {
		let controls = Controls::new(|| {});
		controls.focus(true, true);
		controls.start();
		assert_eq!(sent(&controls), "release all");
		controls
	}

	#[test]
	fn keys_count_by_their_place() {
		let mut board = Board::default();
		// The key at the place of Q writes an A on a French keyboard.
		let french = Event::Key {
			key: Key::A,
			physical_key: Some(Key::Q),
			pressed: true,
			repeat: false,
			modifiers: Modifiers::NONE,
		};
		let held = board.event(&french, DRAWN, true).unwrap();
		assert_eq!(changes(Held::default(), held).next().unwrap().to_string(), "press l1");
		assert!(board.event(&key(Key::F2, true), DRAWN, true).is_none());
		let shortcut = Event::Key {
			key: Key::Num1,
			physical_key: None,
			pressed: true,
			repeat: false,
			modifiers: Modifiers::CTRL,
		};
		assert!(board.event(&shortcut, DRAWN, true).is_none());
	}

	#[test]
	fn a_repeated_key_is_no_new_press() {
		let mut repeated = key(Key::Enter, true);
		if let Event::Key { repeat, .. } = &mut repeated {
			*repeat = true;
		}
		assert!(Board::default().event(&repeated, DRAWN, true).is_none());
	}

	#[test]
	fn every_button_has_a_key_and_every_key_one_job() {
		let mut keys: Vec<Key> = BUTTONS.iter().map(|(key, _)| *key).chain(STICKS.concat()).collect();
		assert!(Button::ALL.iter().all(|b| BUTTONS.iter().any(|(_, other)| other == b)));
		let count = keys.len();
		keys.sort();
		keys.dedup();
		assert_eq!(keys.len(), count);
	}

	#[test]
	fn a_button_with_two_keys_is_held_until_both_are_up() {
		let mut board = Board::default();
		let mut buttons = |k, down| board.event(&key(k, down), DRAWN, true).unwrap().buttons;
		let up = buttons(Key::W, true);
		assert_ne!(up, 0);
		assert_eq!(buttons(Key::ArrowUp, true), up);
		assert_eq!(buttons(Key::W, false), up);
		assert_eq!(buttons(Key::ArrowUp, false), 0);
	}

	#[test]
	fn sticks_from_keys() {
		let mut board = Board::default();
		let mut stick = |k, down| board.event(&key(k, down), DRAWN, true).unwrap().sticks;
		assert_eq!(stick(Key::T, true), [Some([128, 0]), None]);
		assert_eq!(stick(Key::H, true), [Some([255, 0]), None]);
		assert_eq!(stick(Key::F, true), [Some([128, 0]), None]);
		assert_eq!(stick(Key::K, true)[1], Some([128, 255]));
		stick(Key::T, false);
		stick(Key::F, false);
		assert_eq!(stick(Key::H, false)[0], None);
	}

	#[test]
	fn the_mouse_is_a_finger_on_the_drawn_picture() {
		let mut board = Board::default();
		// On the black beside the picture, or on a menu over it.
		assert!(
			board
				.event(&mouse(PointerButton::Primary, 90.0, 60.0, true), DRAWN, true)
				.is_none()
		);
		assert!(
			board
				.event(&mouse(PointerButton::Primary, 340.0, 186.0, true), DRAWN, false)
				.is_none()
		);
		let held = board
			.event(&mouse(PointerButton::Primary, 340.0, 186.0, true), DRAWN, true)
			.unwrap();
		assert_eq!(held.touch, [Some([960, 544]), None]);
		let held = board
			.event(&mouse(PointerButton::Secondary, 100.0, 50.0, true), DRAWN, true)
			.unwrap();
		assert_eq!(held.touch, [Some([960, 544]), Some([0, 0])]);
		// A drag that leaves the picture stays at its edge.
		let held = board
			.event(&Event::PointerMoved(pos2(2000.0, 2000.0)), DRAWN, true)
			.unwrap();
		assert_eq!(held.touch, [Some([1919, 1087]); 2]);
		let held = board
			.event(&mouse(PointerButton::Primary, 2000.0, 2000.0, false), DRAWN, false)
			.unwrap();
		assert_eq!(held.touch, [None, Some([1919, 1087])]);
		assert_eq!(
			touch_at(pos2(5.0, 5.0), Rect::from_min_size(pos2(5.0, 5.0), vec2(0.0, 0.0))),
			[0, 0]
		);
	}

	#[test]
	fn only_changes_are_sent() {
		let controls = controls();
		let mut held = Held::default();
		held.set(Button::Cross, true);
		held.sticks[0] = Some([0, 128]);
		controls.board(held);
		assert_eq!(sent(&controls), "press cross; press left-stick 0 128");
		controls.board(held);
		assert_eq!(sent(&controls), "");
		// The pad holds the same button: letting the key go changes nothing.
		let mut pad = Held::default();
		pad.set(Button::Cross, true);
		controls.pads(pad);
		controls.board(Held::default());
		assert_eq!(sent(&controls), "release left-stick");
		controls.pads(Held::default());
		assert_eq!(sent(&controls), "release cross");
	}

	#[test]
	fn a_tap_is_held_for_a_picture() {
		let controls = controls();
		let mut held = Held::default();
		held.set(Button::Cross, true);
		controls.board(held);
		controls.board(Held::default());
		assert_eq!(sent(&controls), "press cross");
		assert!(controls.waiting());
		assert_eq!(sent(&controls), "release cross");
		assert!(!controls.waiting());
	}

	#[test]
	fn a_slow_console_gets_the_first_and_the_newest_place() {
		let controls = controls();
		for x in 0..100 {
			controls.board(Held {
				touch: [Some([x, 7]), None],
				..Held::default()
			});
		}
		assert_eq!(sent(&controls), "press front-touch 0 0 7; press front-touch 0 99 7");
	}

	#[test]
	fn everything_is_let_go() {
		let controls = controls();
		let mut held = Held::default();
		held.set(Button::Cross, true);
		let mut pad = Held::default();
		pad.set(Button::L1, true);
		let press = || {
			controls.focus(true, true);
			controls.board(held);
			controls.pads(pad);
			assert!(sent(&controls).contains("press cross"));
		};
		press();
		// The focus goes to a button of the window: the keys end there, the pad plays on.
		controls.focus(false, true);
		assert_eq!(sent(&controls), "release cross");
		controls.focus(true, true);
		assert_eq!(
			sent(&controls),
			"",
			"a key held before the focus came back is not pressed again"
		);
		// Another window.
		press();
		controls.focus(false, false);
		assert_eq!(sent(&controls), "release l1; release cross");
		// An upload, and what is still held after it.
		press();
		controls.pause();
		assert_eq!(sent(&controls), "release l1; release cross");
		controls.pads(pad);
		assert_eq!(sent(&controls), "");
		controls.start();
		assert_eq!(sent(&controls), "release all; press l1; press cross");
		// A pulled cable leaves nothing to send.
		controls.board(Held::default());
		controls.lost();
		assert_eq!(sent(&controls), "");
	}

	#[test]
	fn wakes_the_sender_only_when_there_is_something() {
		let count = Arc::new(AtomicU32::new(0));
		let woken = count.clone();
		let controls = Controls::new(move || {
			woken.fetch_add(1, Ordering::Relaxed);
		});
		controls.focus(true, true);
		controls.board(Held::default());
		assert_eq!(count.load(Ordering::Relaxed), 0);
		controls.start();
		assert_eq!(count.load(Ordering::Relaxed), 1);
	}
}
