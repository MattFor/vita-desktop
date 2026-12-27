//! Which keys are the buttons and the sticks, and the file that remembers it.

use std::hash::{Hash, Hasher};
use std::path::Path;
use std::{fs, io};

use eframe::egui::{Key, PointerButton};
use vita_link::command::Button;

use crate::files::write_new;

/// The keys of the buttons at first, by their place on a US keyboard.
const BUTTONS: [(Key, Button); 22] = [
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

/// The keys of the sticks at first: up, left, down, right.
const STICKS: [[Key; 4]; 2] = [[Key::T, Key::F, Key::G, Key::H], [Key::I, Key::J, Key::K, Key::L]];
/// Those of the left stick in FPS mode, which are no buttons there.
const WALK: [Key; 4] = [Key::W, Key::A, Key::S, Key::D];
/// One more in FPS mode, as in shooters on a computer. Without the mode it moves the focus.
const MENU: (Key, Button) = (Key::Tab, Button::Select);

/// The buttons of the mouse, with their names in the file.
const MOUSE: [(PointerButton, &str); 5] = [
	(PointerButton::Primary, "MouseLeft"),
	(PointerButton::Secondary, "MouseRight"),
	(PointerButton::Middle, "MouseMiddle"),
	(PointerButton::Extra1, "Mouse4"),
	(PointerButton::Extra2, "Mouse5"),
];

/// How many keys a button can have.
pub const MOST: usize = 2;

/// What can be pressed for a button of the console. Those of the mouse count only in FPS mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Press {
	Key(Key),
	Mouse(PointerButton),
}

/// egui has none for the buttons of the mouse.
impl Hash for Press {
	fn hash<H: Hasher>(&self, state: &mut H) {
		self.word().hash(state);
	}
}

impl Press {
	/// Its name in the file.
	fn word(self) -> &'static str {
		match self {
			Self::Key(key) => key.name(),
			Self::Mouse(button) => MOUSE.iter().find(|(b, _)| *b == button).map_or("", |(_, word)| word),
		}
	}

	/// What this word of the file stands for, if a button can have it.
	fn read(word: &str, fps: bool) -> Option<Self> {
		let mouse = MOUSE.iter().find(|(_, name)| fps && *name == word);
		let key = || Key::from_name(word).filter(|key| !is_reserved(*key, fps));
		mouse
			.map(|(button, _)| Self::Mouse(*button))
			.or_else(|| key().map(Self::Key))
	}
}

/// What a key stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
	Button(Button),
	/// The left or the right stick, and its direction in the order of [`STICKS`].
	Stick(usize, usize),
}

impl Act {
	/// Its name in the file.
	fn word(self) -> String {
		match self {
			Self::Button(button) => button.name().to_owned(),
			Self::Stick(side, way) => {
				let (side, way) = (["left", "right"][side], ["up", "left", "down", "right"][way]);
				format!("{side}-stick-{way}")
			}
		}
	}
}

/// Whether the app needs this key itself, also while the picture has the focus. Ctrl, Alt and Cmd start its shortcuts.
pub fn is_reserved(key: Key, fps: bool) -> bool {
	matches!(
		key,
		Key::Escape
			| Key::Delete
			| Key::ControlLeft
			| Key::ControlRight
			| Key::AltLeft
			| Key::AltRight
			| Key::SuperLeft
			| Key::SuperRight
	) || (Key::F1..=Key::F35).contains(&key)
		|| key == Key::Tab && !fps
}

/// Every button and every direction of a stick, each with its keys. No key is there twice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Keys {
	all: Vec<(Act, Vec<Press>)>,
	/// They are the ones of FPS mode, where the mouse has keys too.
	pub fps: bool,
}

impl Default for Keys {
	fn default() -> Self {
		Self::first(false)
	}
}

impl Keys {
	/// Those that count until one is changed.
	pub fn first(fps: bool) -> Self {
		let buttons = BUTTONS.into_iter().filter(|(key, _)| !fps || !WALK.contains(key));
		let buttons = buttons
			.chain(fps.then_some(MENU))
			.map(|(key, button)| (Act::Button(button), key));
		let sticks = [if fps { WALK } else { STICKS[0] }, STICKS[1]];
		let sticks = sticks.into_iter().enumerate().flat_map(|(side, keys)| {
			let ways = keys.into_iter().enumerate();
			ways.map(move |(way, key)| (Act::Stick(side, way), key))
		});
		let mut all: Vec<(Act, Vec<Press>)> = Vec::new();
		for (act, key) in buttons.chain(sticks) {
			match all.iter_mut().find(|(other, _)| *other == act) {
				Some((_, keys)) => keys.push(Press::Key(key)),
				None => {
					let mouse = match act {
						Act::Button(Button::R1) if fps => Some(PointerButton::Primary),
						Act::Button(Button::L1) if fps => Some(PointerButton::Secondary),
						_ => None,
					};
					all.push((
						act,
						mouse.map(Press::Mouse).into_iter().chain([Press::Key(key)]).collect(),
					));
				}
			}
		}
		Self { all, fps }
	}

	pub fn all(&self) -> &[(Act, Vec<Press>)] {
		&self.all
	}

	/// What this key stands for.
	pub fn act(&self, key: Press) -> Option<Act> {
		self.all
			.iter()
			.find(|(_, keys)| keys.contains(&key))
			.map(|(act, _)| *act)
	}

	/// Give a button this key, in the place of its key with this number or as one more. The button that loses it.
	pub fn set(&mut self, act: Act, number: usize, key: Press) -> Option<Act> {
		let before = self.act(key).filter(|before| *before != act);
		for (other, keys) in &mut self.all {
			if *other != act {
				keys.retain(|k| *k != key);
			} else if let Some(old) = keys.get_mut(number) {
				*old = key;
				// It can be the other key of this button.
				keys.dedup();
			} else if !keys.contains(&key) {
				keys.push(key);
			}
		}
		before
	}

	pub fn remove(&mut self, key: Press) {
		self.all.iter_mut().for_each(|(_, keys)| keys.retain(|k| *k != key));
	}

	/// A line for each button that has other keys than at first. A button whose line makes no sense, or is not there, has
	/// those of its first keys that no other line has.
	fn parse(text: &str, fps: bool) -> Self {
		let mut all = Self::first(fps);
		let mut read = Self { all: Vec::new(), fps };
		for line in text.lines() {
			let mut words = line.split_whitespace();
			let word = words.next();
			let act = all
				.all
				.iter()
				.map(|(act, _)| *act)
				.find(|act| Some(&*act.word()) == word);
			let keys: Option<Vec<Press>> = words
				.map(|word| Press::read(word, fps).filter(|key| read.act(*key).is_none()))
				.collect();
			if let (Some(act), Some(mut keys)) = (act, keys) {
				keys.dedup();
				if keys.len() <= MOST && read.all.iter().all(|(other, _)| *other != act) {
					read.all.push((act, keys));
				}
			}
		}
		for (act, keys) in &mut all.all {
			match read.all.iter().find(|(other, _)| other == act) {
				Some((_, own)) => keys.clone_from(own),
				None => keys.retain(|key| read.act(*key).is_none()),
			}
		}
		all
	}

	fn write(&self) -> String {
		let changed = self
			.all
			.iter()
			.zip(Self::first(self.fps).all)
			.filter(|(now, first)| *now != first);
		let line = |(act, keys): &(Act, Vec<Press>)| {
			let words = [act.word()]
				.into_iter()
				.chain(keys.iter().map(|key| key.word().to_owned()));
			words.collect::<Vec<_>>().join(" ") + "\n"
		};
		changed.map(|(now, _)| line(now)).collect()
	}

	pub fn load(file: &Path, fps: bool) -> Self {
		fs::read_to_string(file).map_or_else(|_| Self::first(fps), |text| Self::parse(&text, fps))
	}

	pub fn save(&self, file: &Path) -> io::Result<()> {
		write_new(file, &self.write())
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	const CROSS: Act = Act::Button(Button::Cross);
	const CIRCLE: Act = Act::Button(Button::Circle);
	const UP: Act = Act::Button(Button::Up);

	/// Its keys, without the buttons of the mouse.
	fn of(keys: &Keys, act: Act) -> Vec<Key> {
		let (_, all) = keys.all.iter().find(|(other, _)| *other == act).unwrap();
		let key = |press: &Press| match press {
			Press::Key(key) => Some(*key),
			Press::Mouse(_) => None,
		};
		all.iter().filter_map(key).collect()
	}

	fn set(keys: &mut Keys, act: Act, number: usize, key: Key) -> Option<Act> {
		keys.set(act, number, Press::Key(key))
	}

	fn act(keys: &Keys, key: Key) -> Option<Act> {
		keys.act(Press::Key(key))
	}

	fn parse(text: &str) -> Keys {
		Keys::parse(text, false)
	}

	fn load(file: &Path) -> Keys {
		Keys::load(file, false)
	}

	#[test]
	fn every_button_has_a_key_and_every_key_one_job() {
		for (fps, count) in [(false, BUTTONS.len() + 8), (true, BUTTONS.len() + 5)] {
			let keys = Keys::first(fps);
			assert!(Button::ALL.iter().all(|b| !of(&keys, Act::Button(*b)).is_empty()));
			assert_eq!(keys.all.len(), Button::ALL.len() + 8);
			assert!(keys.all.iter().all(|(_, keys)| keys.len() <= MOST));
			let mut all: Vec<Key> = keys.all.iter().flat_map(|(act, _)| of(&keys, *act)).collect();
			assert!(!all.iter().any(|key| is_reserved(*key, fps)));
			assert_eq!(all.len(), count);
			all.sort();
			all.dedup();
			assert_eq!(all.len(), count);
		}
	}

	#[test]
	fn a_key_moves_to_its_new_button() {
		let mut keys = Keys::default();
		assert_eq!(set(&mut keys, CROSS, 1, Key::C), Some(CIRCLE));
		assert_eq!((of(&keys, CROSS), of(&keys, CIRCLE)), (vec![Key::X, Key::C], vec![]));
		assert_eq!(act(&keys, Key::Space), None);
		// The first place that is free, and a key that nothing had.
		assert_eq!(set(&mut keys, CIRCLE, 0, Key::B), None);
		assert_eq!(set(&mut keys, CIRCLE, 1, Key::ShiftLeft), None);
		assert_eq!(of(&keys, CIRCLE), [Key::B, Key::ShiftLeft]);
		// The other key of the same button, and the same key again.
		assert_eq!(set(&mut keys, CIRCLE, 0, Key::ShiftLeft), None);
		assert_eq!(of(&keys, CIRCLE), [Key::ShiftLeft]);
		assert_eq!(set(&mut keys, CIRCLE, 0, Key::ShiftLeft), None);
		assert_eq!(set(&mut keys, CIRCLE, 1, Key::ShiftLeft), None);
		assert_eq!(of(&keys, CIRCLE), [Key::ShiftLeft]);
		assert_eq!(set(&mut keys, CIRCLE, 0, Key::T), Some(Act::Stick(0, 0)));
		keys.remove(Press::Key(Key::T));
		assert_eq!((of(&keys, CIRCLE), act(&keys, Key::T)), (vec![], None));
	}

	#[test]
	fn the_file_has_what_was_changed() {
		let dir = tempfile::tempdir().unwrap();
		let file = dir.path().join("vita-desktop/keys");
		let mut keys = Keys::default();
		assert_eq!(load(&file), keys);
		set(&mut keys, CROSS, 1, Key::C);
		set(&mut keys, Act::Stick(1, 3), 1, Key::PageUp);
		set(&mut keys, UP, 0, Key::Slash);
		keys.save(&file).unwrap();
		assert_eq!(
			fs::read_to_string(&file).unwrap(),
			"up Slash W\ncross X C\ncircle\nright-stick-right L PageUp\n"
		);
		assert_eq!(load(&file), keys);
		Keys::default().save(&file).unwrap();
		assert_eq!(fs::read_to_string(&file).unwrap(), "");
		assert_eq!(load(&file), Keys::default());
	}

	#[test]
	fn every_key_can_be_written() {
		for fps in [false, true] {
			for key in Key::ALL.iter().filter(|key| !is_reserved(**key, fps)) {
				let mut keys = Keys::first(fps);
				set(&mut keys, CROSS, 0, *key);
				assert_eq!(Keys::parse(&keys.write(), fps), keys, "{key:?}");
			}
		}
	}

	#[test]
	fn tab_is_select_in_fps_mode_alone() {
		const SELECT: Act = Act::Button(Button::Select);
		assert_eq!(of(&Keys::first(false), SELECT), [Key::Backspace]);
		assert_eq!(of(&Keys::first(true), SELECT), [Key::Backspace, Key::Tab]);
		// A file from before Tab had a job there.
		let keys = Keys::parse("cross X Mouse4\ncircle MouseLeft\nr1 E\n", true);
		assert_eq!(of(&keys, SELECT), [Key::Backspace, Key::Tab]);
		assert_eq!(of(&keys, Act::Button(Button::R1)), [Key::E]);
		let keys = Keys::parse("select M\n", true);
		assert_eq!((of(&keys, SELECT), act(&keys, Key::Tab)), (vec![Key::M], None));
	}

	#[test]
	fn fps_mode_has_keys_of_its_own() {
		let dir = tempfile::tempdir().unwrap();
		let file = dir.path().join("keys-fps");
		let mut keys = Keys::load(&file, true);
		let (left, right) = (
			Press::Mouse(PointerButton::Primary),
			Press::Mouse(PointerButton::Secondary),
		);
		assert_eq!(keys.act(left), Some(Act::Button(Button::R1)));
		assert_eq!(keys.act(right), Some(Act::Button(Button::L1)));
		assert_eq!(
			WALK.map(|key| act(&keys, key)),
			[0, 1, 2, 3].map(|way| Some(Act::Stick(0, way)))
		);
		assert_eq!(of(&keys, UP), [Key::ArrowUp]);
		keys.set(CROSS, 1, Press::Mouse(PointerButton::Extra1));
		assert_eq!(keys.set(CIRCLE, 0, left), Some(Act::Button(Button::R1)));
		keys.save(&file).unwrap();
		assert_eq!(
			fs::read_to_string(&file).unwrap(),
			"cross X Mouse4\ncircle MouseLeft\nr1 E\n"
		);
		assert_eq!(Keys::load(&file, true), keys);
		// Outside of FPS mode the mouse is a finger.
		assert_eq!(parse("cross MouseLeft"), Keys::default());
		for (button, word) in MOUSE {
			assert_eq!(Press::read(word, true), Some(Press::Mouse(button)));
		}
	}

	#[test]
	fn a_damaged_line_leaves_the_rest() {
		let first = Keys::default();
		for wrong in [
			"cross Banana",
			"cross B Banana",
			"cross Escape",
			"cross B F5",
			"cross Tab",
			"cross ControlLeft",
			"cross B N M",
			"jump B",
			"cross\0B",
			"left-stick-sideways B",
			"\u{feff}",
		] {
			let keys = parse(&format!("{wrong}\nsquare N\n"));
			assert_eq!(of(&keys, CROSS), of(&first, CROSS), "{wrong}");
			assert_eq!(of(&keys, Act::Button(Button::Square)), [Key::N], "{wrong}");
		}
		// A key that two lines have stays with the first one, and the second button gets its first keys that are free.
		let keys = parse("circle X\ncross X B\ntriangle M M\nsquare\ntriangle N\n\n");
		assert_eq!((of(&keys, CIRCLE), of(&keys, CROSS)), (vec![Key::X], vec![Key::Space]));
		assert_eq!(of(&keys, Act::Button(Button::Triangle)), [Key::M]);
		assert_eq!(of(&keys, Act::Button(Button::Square)), []);
		assert_eq!((act(&keys, Key::C), act(&keys, Key::B)), (None, None));
	}

	#[test]
	fn the_app_keeps_its_own_keys() {
		for key in [
			Key::Escape,
			Key::Tab,
			Key::F1,
			Key::F11,
			Key::F35,
			Key::Delete,
			Key::AltRight,
		] {
			assert!(is_reserved(key, false), "{key:?}");
			assert_eq!(is_reserved(key, true), key != Key::Tab, "{key:?}");
		}
		for key in [Key::Space, Key::Home, Key::ShiftRight, Key::CapsLock, Key::BrowserBack] {
			assert!(!is_reserved(key, false), "{key:?}");
		}
	}
}
