//! Keys, mouse and pads as one state of the console's inputs. Only what changes is sent.

pub mod keys;
pub mod mouse;
pub mod pads;

use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use eframe::egui::{Event, PointerButton, Pos2, Rect, Vec2};
use vita_link::Command;
use vita_link::command::{Button, Input, Panel, Side};

use keys::{Act, Keys, Press};
use mouse::{Feel, Turn};

/// An input that is let go at once is held for this long, so that a game sees it in at least one of its pictures.
pub const HOLD: Duration = Duration::from_millis(35);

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
	/// Whether a key is down, for each that was pressed or let go since the picture has the focus.
	keys: HashMap<Press, bool>,
}

impl Board {
	/// Take one event and return what is held after it, if that may have changed. `drawn` is the rectangle of the
	/// picture; `over` tells whether the pointer is on the picture and nothing covers it there.
	pub fn event(&mut self, event: &Event, keys: &Keys, drawn: Rect, over: bool) -> Option<Held> {
		match event {
			Event::Key {
				key,
				physical_key,
				pressed,
				repeat,
				modifiers,
			} => {
				let key = Press::Key(physical_key.unwrap_or(*key));
				// The press that it repeats may have been for something else, such as a question. After the key was let go
				// it is a new one: egui goes by the sign, which Shift changes.
				if *repeat && self.keys.get(&key) != Some(&false) {
					return None;
				}
				// A shortcut of the app is no button, but a key that is let go is let go.
				if *pressed && (modifiers.ctrl || modifiers.alt || modifiers.command) {
					return None;
				}
				keys.act(key)?;
				self.keys.insert(key, *pressed);
				self.hold(keys);
			}
			Event::PointerButton { button, pressed, .. } if keys.fps => {
				keys.act(Press::Mouse(*button))?;
				self.keys.insert(Press::Mouse(*button), *pressed);
				self.hold(keys);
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

	/// Hold what the keys that are down stand for.
	fn hold(&mut self, keys: &Keys) {
		self.held.buttons = 0;
		let mut sticks = [[false; 4]; 2];
		for (key, _) in self.keys.iter().filter(|(_, down)| **down) {
			match keys.act(*key) {
				Some(Act::Button(button)) => self.held.set(button, true),
				Some(Act::Stick(side, way)) => sticks[side][way] = true,
				None => {}
			}
		}
		let axis = |low: bool, high: bool| match (low, high) {
			(true, false) => 0,
			(false, true) => 255,
			_ => 128,
		};
		self.held.sticks = sticks.map(|[up, left, down, right]| {
			let place = [axis(left, right), axis(up, down)];
			(place != [128, 128]).then_some(place)
		});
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
	/// The mouse as the right stick, until it ends.
	turn: Option<Turn>,
	/// Keys and mouse count while the picture has the focus, pads while the window has it and shows the picture.
	picture: bool,
	window: bool,
	/// The console is connected and takes inputs.
	open: bool,
	/// What the console holds once the queue is sent.
	sent: Held,
	queue: VecDeque<Command>,
}

impl State {
	/// Queue what has to change on the console.
	fn settle(&mut self) {
		let mut held = Held::default();
		if self.open && self.picture {
			held = self.board;
			if let Some(turn) = &self.turn {
				held.sticks[1] = Some(turn.stick());
			}
		} else {
			self.turn = None;
		}
		if self.open && self.window {
			held = held.and(self.pads);
		}
		for command in changes(self.sent, held) {
			push(&mut self.queue, command);
		}
		self.sent = held;
	}
}

impl Controls {
	/// Nothing is held and nothing is sent until [`Controls::start`]. `wake` is called when there is something to send.
	pub fn new(wake: impl Fn() + Send + Sync + 'static) -> Self {
		Self {
			state: Mutex::default(),
			wake: Box::new(wake),
		}
	}

	fn state(&self) -> MutexGuard<'_, State> {
		self.state.lock().unwrap_or_else(PoisonError::into_inner)
	}

	fn update(&self, change: impl FnOnce(&mut State)) {
		let mut state = self.state();
		change(&mut state);
		state.settle();
		if !state.queue.is_empty() {
			(self.wake)();
		}
	}

	/// What keyboard and mouse hold now.
	pub fn board(&self, held: Held) {
		self.update(|s| s.board = held);
	}

	/// The mouse went on by so many counts, and is the right stick.
	pub fn turn(&self, counts: Vec2, feel: Feel, now: Instant) {
		self.update(|s| s.turn = Turn::new(s.turn, counts, feel, now));
	}

	/// When the stick has to be let go, if the mouse holds it. The window can be too slow for that.
	pub fn turns_until(&self) -> Option<Instant> {
		self.state().turn.map(|turn| turn.end)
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
				(s.board, s.turn) = (Held::default(), None);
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

	/// What to send now, in order, and whether something is left. An input is not let go in the same go in which it is
	/// pressed: for what is left, wait for [`HOLD`] first. What comes later does not have to wait.
	pub fn take(&self, now: Instant) -> (Vec<Command>, bool) {
		let mut state = self.state();
		if state.turn.is_some_and(|turn| turn.end <= now) {
			state.turn = None;
			state.settle();
		}
		let mut all = Vec::new();
		while let Some(next) = state.queue.pop_front() {
			let too_soon = matches!(&next, Command::Release(input)
				if all.iter().any(|c| matches!(c, Command::Press(i) if same(i, input))));
			if too_soon {
				state.queue.push_front(next);
				break;
			}
			all.push(next);
		}
		(all, !state.queue.is_empty())
	}

	/// Whether anything is held down on the console.
	pub fn holds(&self) -> bool {
		self.state().sent != Held::default()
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

/// Queue a command. While the console is slow, of the places of a finger only the first and the newest stay, and of those
/// of a stick only the newest, with the end of it.
fn push(queue: &mut VecDeque<Command>, command: Command) {
	match &command {
		Command::Press(input @ Input::Touch(..)) => {
			let mut places = queue
				.iter_mut()
				.rev()
				.filter(|c| matches!(c, Command::Press(i) | Command::Release(i) if same(i, input)));
			if let (Some(newest @ Command::Press(_)), Some(Command::Press(_))) = (places.next(), places.next()) {
				*newest = command;
				return;
			}
		}
		Command::Press(input @ Input::Stick(..)) => {
			queue.retain(|c| !matches!(c, Command::Press(i) | Command::Release(i) if same(i, input)));
		}
		_ => {}
	}
	queue.push_back(command);
}

#[cfg(test)]
mod tests {
	use std::sync::Arc;
	use std::sync::atomic::{AtomicU32, Ordering};

	use eframe::egui::{Key, Modifiers, pos2, vec2};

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

	/// An event for a board that has the first keys.
	fn event(board: &mut Board, event: &Event, over: bool) -> Option<Held> {
		board.event(event, &Keys::default(), DRAWN, over)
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
		text(&controls.take(Instant::now()).0)
	}

	fn text(commands: &[Command]) -> String {
		let texts: Vec<_> = commands.iter().map(ToString::to_string).collect();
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
		let held = event(&mut board, &french, true).unwrap();
		assert_eq!(changes(Held::default(), held).next().unwrap().to_string(), "press l1");
		assert!(event(&mut board, &key(Key::F2, true), true).is_none());
		let shortcut = Event::Key {
			key: Key::Num1,
			physical_key: None,
			pressed: true,
			repeat: false,
			modifiers: Modifiers::CTRL,
		};
		assert!(event(&mut board, &shortcut, true).is_none());
	}

	#[test]
	fn a_repeated_key_is_no_new_press() {
		let mut repeated = key(Key::Enter, true);
		if let Event::Key { repeat, .. } = &mut repeated {
			*repeat = true;
		}
		assert!(event(&mut Board::default(), &repeated, true).is_none());
	}

	/// egui knows a repeat by what the key writes, and with Shift the 1 writes another sign than without it.
	#[test]
	fn a_press_after_shift_is_no_repeat() {
		let mut board = Board::default();
		let mut one = |key, pressed, repeat| {
			let event = Event::Key {
				key,
				physical_key: Some(Key::Num1),
				pressed,
				repeat,
				modifiers: Modifiers::SHIFT,
			};
			self::event(&mut board, &event, true).map(|held| held.buttons != 0)
		};
		assert_eq!(one(Key::Exclamationmark, true, false), Some(true));
		assert_eq!(one(Key::Exclamationmark, true, true), None);
		assert_eq!(one(Key::Num1, false, false), Some(false));
		assert_eq!(one(Key::Exclamationmark, true, true), Some(true));
	}

	#[test]
	fn a_key_that_changes_while_it_is_held() {
		let mut keys = Keys::default();
		let mut board = Board::default();
		let mut now = |keys: &Keys, k, down| {
			let held = board.event(&key(k, down), keys, DRAWN, true);
			held.map(|held| {
				changes(Held::default(), held)
					.map(|c| c.to_string())
					.collect::<Vec<_>>()
			})
		};
		keys.set(Act::Button(Button::Circle), 1, Press::Key(Key::X));
		assert_eq!(now(&keys, Key::X, true).unwrap(), ["press circle"]);
		keys.set(Act::Stick(0, 0), 0, Press::Key(Key::X));
		assert_eq!(
			now(&keys, Key::C, true).unwrap(),
			["press circle", "press left-stick 128 0"]
		);
		assert_eq!(now(&keys, Key::X, false).unwrap(), ["press circle"]);
	}

	#[test]
	fn a_button_with_two_keys_is_held_until_both_are_up() {
		let mut board = Board::default();
		let mut buttons = |k, down| event(&mut board, &key(k, down), true).unwrap().buttons;
		let up = buttons(Key::W, true);
		assert_ne!(up, 0);
		assert_eq!(buttons(Key::ArrowUp, true), up);
		assert_eq!(buttons(Key::W, false), up);
		assert_eq!(buttons(Key::ArrowUp, false), 0);
	}

	#[test]
	fn sticks_from_keys() {
		let mut board = Board::default();
		let mut stick = |k, down| event(&mut board, &key(k, down), true).unwrap().sticks;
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
		let beside = mouse(PointerButton::Primary, 90.0, 60.0, true);
		assert!(event(&mut board, &beside, true).is_none());
		let middle = mouse(PointerButton::Primary, 340.0, 186.0, true);
		assert!(event(&mut board, &middle, false).is_none());
		let held = event(&mut board, &middle, true).unwrap();
		assert_eq!(held.touch, [Some([960, 544]), None]);
		let corner = mouse(PointerButton::Secondary, 100.0, 50.0, true);
		let held = event(&mut board, &corner, true).unwrap();
		assert_eq!(held.touch, [Some([960, 544]), Some([0, 0])]);
		// A drag that leaves the picture stays at its edge.
		let held = event(&mut board, &Event::PointerMoved(pos2(2000.0, 2000.0)), true).unwrap();
		assert_eq!(held.touch, [Some([1919, 1087]); 2]);
		let up = mouse(PointerButton::Primary, 2000.0, 2000.0, false);
		let held = event(&mut board, &up, false).unwrap();
		assert_eq!(held.touch, [None, Some([1919, 1087])]);
		assert_eq!(
			touch_at(pos2(5.0, 5.0), Rect::from_min_size(pos2(5.0, 5.0), vec2(0.0, 0.0))),
			[0, 0]
		);
	}

	#[test]
	fn in_fps_mode_the_mouse_has_buttons_and_no_finger() {
		let keys = Keys::first(true);
		let mut board = Board::default();
		let mut now = |event: &Event| {
			let held = board.event(event, &keys, DRAWN, false)?;
			let all: Vec<_> = changes(Held::default(), held).map(|c| c.to_string()).collect();
			Some(all.join("; "))
		};
		// Wherever the hidden pointer is.
		let shoot = |pressed| mouse(PointerButton::Primary, 5.0, 5.0, pressed);
		let aim = |pressed| mouse(PointerButton::Secondary, 5.0, 5.0, pressed);
		assert_eq!(now(&key(Key::W, true)).unwrap(), "press left-stick 128 0");
		assert_eq!(now(&aim(true)).unwrap(), "press l1; press left-stick 128 0");
		assert_eq!(now(&shoot(true)).unwrap(), "press l1; press r1; press left-stick 128 0");
		assert_eq!(
			now(&Event::PointerMoved(pos2(300.0, 200.0))).unwrap(),
			now(&aim(true)).unwrap()
		);
		assert_eq!(now(&mouse(PointerButton::Middle, 5.0, 5.0, true)), None);
		now(&key(Key::W, false));
		now(&aim(false));
		assert_eq!(now(&shoot(false)).unwrap(), "");
	}

	#[test]
	fn the_mouse_holds_the_stick_until_it_stops() {
		let (controls, start) = (controls(), Instant::now());
		let take = |at: Duration| text(&controls.take(start + at).0);
		let turn = |x, at: Duration| controls.turn(Vec2::new(x, 0.0), Feel::default(), start + at);
		turn(9e9, Duration::ZERO);
		assert_eq!(take(Duration::ZERO), "press right-stick 255 128");
		assert_eq!(take(Duration::from_millis(99)), "");
		let end = controls.turns_until().unwrap();
		assert_eq!(end - start, Duration::from_millis(100));
		assert_eq!(take(end - start), "release right-stick");
		assert!(controls.turns_until().is_none() && !controls.holds());
		// The keys of the right stick have it again after the mouse.
		let mut held = Held::default();
		held.sticks[1] = Some([128, 0]);
		controls.board(held);
		turn(-9e9, end - start);
		assert_eq!(take(end - start), "press right-stick 0 128");
		assert_eq!(take(2 * (end - start)), "press right-stick 128 0");
	}

	#[test]
	fn a_slow_console_gets_only_the_newest_place_of_a_stick_and_every_button() {
		let (controls, now) = (controls(), Instant::now());
		let mut held = Held::default();
		for i in 0..1000 {
			held.set(Button::R1, i % 100 < 50);
			controls.board(held);
			controls.turn(Vec2::new(10.0 * (i % 7) as f32 - 25.0, 3.0), Feel::default(), now);
			if i % 3 == 0 {
				controls.focus(true, i % 2 == 0);
			}
		}
		let queue: Vec<_> = controls.state().queue.iter().map(ToString::to_string).collect();
		let count = |what: &str| queue.iter().filter(|c| c.starts_with(what)).count();
		assert_eq!(
			(count("press r1"), count("release r1"), count("press right-stick")),
			(10, 10, 1)
		);
		assert_eq!(queue.len(), 21);
		// A stick that was let go before the console saw it is held for a moment.
		controls.focus(false, true);
		controls.focus(true, true);
		controls.turn(Vec2::new(50.0, 0.0), Feel::default(), now);
		controls.focus(false, true);
		assert_eq!(controls.state().queue.len(), 22);
	}

	#[test]
	fn nothing_of_the_mouse_stays() {
		let away: [fn(&Controls); 4] = [
			|c| c.focus(false, true),
			|c| c.focus(false, false),
			Controls::pause,
			Controls::lost,
		];
		for (i, away) in away.iter().enumerate() {
			let (controls, now) = (controls(), Instant::now());
			let turn = || controls.turn(Vec2::new(200.0, 0.0), Feel::default(), now);
			turn();
			assert!(sent(&controls).starts_with("press right-stick"));
			away(&controls);
			// The mouse goes on.
			turn();
			assert!(controls.turns_until().is_none(), "{i}");
			assert_eq!(sent(&controls), if i == 3 { "" } else { "release right-stick" }, "{i}");
			controls.start();
			controls.focus(true, true);
			assert_eq!(sent(&controls), "release all", "{i}");
		}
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
		let (commands, left) = controls.take(Instant::now());
		assert_eq!((&*text(&commands), left), ("press cross", true));
		let (commands, left) = controls.take(Instant::now());
		assert_eq!((&*text(&commands), left), ("release cross", false));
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
