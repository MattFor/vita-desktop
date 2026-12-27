//! Which keys are the buttons and the sticks, and the file that remembers it.

use std::path::Path;
use std::{fs, io};

use eframe::egui::Key;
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

/// How many keys a button can have.
pub const MOST: usize = 2;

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
pub fn is_reserved(key: Key) -> bool {
	matches!(
		key,
		Key::Escape
			| Key::Tab
			| Key::Delete
			| Key::ControlLeft
			| Key::ControlRight
			| Key::AltLeft
			| Key::AltRight
			| Key::SuperLeft
			| Key::SuperRight
	) || (Key::F1..=Key::F35).contains(&key)
}

/// Every button and every direction of a stick, each with its keys. No key is there twice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Keys(Vec<(Act, Vec<Key>)>);

impl Default for Keys {
	fn default() -> Self {
		let buttons = BUTTONS.map(|(key, button)| (Act::Button(button), key));
		let sticks = STICKS.into_iter().enumerate().flat_map(|(side, keys)| {
			let ways = keys.into_iter().enumerate();
			ways.map(move |(way, key)| (Act::Stick(side, way), key))
		});
		let mut all: Vec<(Act, Vec<Key>)> = Vec::new();
		for (act, key) in buttons.into_iter().chain(sticks) {
			match all.iter_mut().find(|(other, _)| *other == act) {
				Some((_, keys)) => keys.push(key),
				None => all.push((act, vec![key])),
			}
		}
		Self(all)
	}
}

impl Keys {
	pub fn all(&self) -> &[(Act, Vec<Key>)] {
		&self.0
	}

	/// What this key stands for.
	pub fn act(&self, key: Key) -> Option<Act> {
		self.0.iter().find(|(_, keys)| keys.contains(&key)).map(|(act, _)| *act)
	}

	/// Give a button this key, in the place of its key with this number or as one more. The button that loses it.
	pub fn set(&mut self, act: Act, number: usize, key: Key) -> Option<Act> {
		let before = self.act(key).filter(|before| *before != act);
		for (other, keys) in &mut self.0 {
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

	pub fn remove(&mut self, key: Key) {
		self.0.iter_mut().for_each(|(_, keys)| keys.retain(|k| *k != key));
	}

	/// A line for each button that has other keys than at first. A button whose line makes no sense, or is not there, has
	/// those of its first keys that no other line has.
	fn parse(text: &str) -> Self {
		let mut all = Self::default();
		let mut read = Self(Vec::new());
		for line in text.lines() {
			let mut words = line.split_whitespace();
			let word = words.next();
			let act = all.0.iter().map(|(act, _)| *act).find(|act| Some(&*act.word()) == word);
			let keys: Option<Vec<Key>> = words
				.map(|word| Key::from_name(word).filter(|key| !is_reserved(*key) && read.act(*key).is_none()))
				.collect();
			if let (Some(act), Some(mut keys)) = (act, keys) {
				keys.dedup();
				if keys.len() <= MOST && read.0.iter().all(|(other, _)| *other != act) {
					read.0.push((act, keys));
				}
			}
		}
		for (act, keys) in &mut all.0 {
			match read.0.iter().find(|(other, _)| other == act) {
				Some((_, own)) => keys.clone_from(own),
				None => keys.retain(|key| read.act(*key).is_none()),
			}
		}
		all
	}

	fn write(&self) -> String {
		let changed = self
			.0
			.iter()
			.zip(Self::default().0)
			.filter(|(now, first)| *now != first);
		let line = |(act, keys): &(Act, Vec<Key>)| {
			let words = [act.word()]
				.into_iter()
				.chain(keys.iter().map(|key| key.name().to_owned()));
			words.collect::<Vec<_>>().join(" ") + "\n"
		};
		changed.map(|(now, _)| line(now)).collect()
	}

	pub fn load(file: &Path) -> Self {
		fs::read_to_string(file).map_or_else(|_| Self::default(), |text| Self::parse(&text))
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

	fn of(keys: &Keys, act: Act) -> &[Key] {
		&keys.0.iter().find(|(other, _)| *other == act).unwrap().1
	}

	#[test]
	fn every_button_has_a_key_and_every_key_one_job() {
		let keys = Keys::default();
		assert!(Button::ALL.iter().all(|b| !of(&keys, Act::Button(*b)).is_empty()));
		assert_eq!(keys.0.len(), Button::ALL.len() + 8);
		let mut all: Vec<Key> = keys.0.iter().flat_map(|(_, keys)| keys.clone()).collect();
		assert!(!all.iter().any(|key| is_reserved(*key)));
		assert_eq!(all.len(), BUTTONS.len() + 8);
		all.sort();
		all.dedup();
		assert_eq!(all.len(), BUTTONS.len() + 8);
	}

	#[test]
	fn a_key_moves_to_its_new_button() {
		let mut keys = Keys::default();
		assert_eq!(keys.set(CROSS, 1, Key::C), Some(CIRCLE));
		assert_eq!((of(&keys, CROSS), of(&keys, CIRCLE)), (&[Key::X, Key::C][..], &[][..]));
		assert_eq!(keys.act(Key::Space), None);
		// The first place that is free, and a key that nothing had.
		assert_eq!(keys.set(CIRCLE, 0, Key::B), None);
		assert_eq!(keys.set(CIRCLE, 1, Key::ShiftLeft), None);
		assert_eq!(of(&keys, CIRCLE), [Key::B, Key::ShiftLeft]);
		// The other key of the same button, and the same key again.
		assert_eq!(keys.set(CIRCLE, 0, Key::ShiftLeft), None);
		assert_eq!(of(&keys, CIRCLE), [Key::ShiftLeft]);
		assert_eq!(keys.set(CIRCLE, 0, Key::ShiftLeft), None);
		assert_eq!(keys.set(CIRCLE, 1, Key::ShiftLeft), None);
		assert_eq!(of(&keys, CIRCLE), [Key::ShiftLeft]);
		assert_eq!(keys.set(CIRCLE, 0, Key::T), Some(Act::Stick(0, 0)));
		keys.remove(Key::T);
		assert_eq!((of(&keys, CIRCLE), keys.act(Key::T)), (&[][..], None));
	}

	#[test]
	fn the_file_has_what_was_changed() {
		let dir = tempfile::tempdir().unwrap();
		let file = dir.path().join("vita-desktop/keys");
		let mut keys = Keys::default();
		assert_eq!(Keys::load(&file), keys);
		keys.set(CROSS, 1, Key::C);
		keys.set(Act::Stick(1, 3), 1, Key::PageUp);
		keys.set(UP, 0, Key::Slash);
		keys.save(&file).unwrap();
		assert_eq!(
			fs::read_to_string(&file).unwrap(),
			"up Slash W\ncross X C\ncircle\nright-stick-right L PageUp\n"
		);
		assert_eq!(Keys::load(&file), keys);
		Keys::default().save(&file).unwrap();
		assert_eq!(fs::read_to_string(&file).unwrap(), "");
		assert_eq!(Keys::load(&file), Keys::default());
	}

	#[test]
	fn every_key_can_be_written() {
		for key in Key::ALL.iter().filter(|key| !is_reserved(**key)) {
			let mut keys = Keys::default();
			keys.set(CROSS, 0, *key);
			assert_eq!(Keys::parse(&keys.write()), keys, "{key:?}");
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
			let keys = Keys::parse(&format!("{wrong}\nsquare N\n"));
			assert_eq!(of(&keys, CROSS), of(&first, CROSS), "{wrong}");
			assert_eq!(of(&keys, Act::Button(Button::Square)), [Key::N], "{wrong}");
		}
		// A key that two lines have stays with the first one, and the second button gets its first keys that are free.
		let keys = Keys::parse("circle X\ncross X B\ntriangle M M\nsquare\ntriangle N\n\n");
		assert_eq!(
			(of(&keys, CIRCLE), of(&keys, CROSS)),
			(&[Key::X][..], &[Key::Space][..])
		);
		assert_eq!(of(&keys, Act::Button(Button::Triangle)), [Key::M]);
		assert_eq!(of(&keys, Act::Button(Button::Square)), []);
		assert_eq!((keys.act(Key::C), keys.act(Key::B)), (None, None));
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
			assert!(is_reserved(key), "{key:?}");
		}
		for key in [Key::Space, Key::Home, Key::ShiftRight, Key::CapsLock, Key::BrowserBack] {
			assert!(!is_reserved(key), "{key:?}");
		}
	}
}
