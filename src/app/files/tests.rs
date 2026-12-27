//! The explorer on the window, with the console of the demo and with ones where something goes wrong.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use eframe::egui::{MouseWheelSource, MouseWheelUnit, TouchPhase, vec2};
use egui_kittest::kittest::{NodeT, Queryable};
use vita_link::sim::State;
use vita_link::{Entry, Error};

use super::*;
use crate::app::Tab;
use crate::app::tests::Window;
use crate::console::Report;
use crate::console::files::Look;
use crate::console::files::tests::{Happens, moody, untimed};
use crate::demo::{self, MANY, PHOTO};

const NONE: Modifiers = Modifiers::NONE;

fn p(path: &str) -> VitaPath {
	path.parse().unwrap()
}

fn copy(paths: &[&str]) -> Download {
	Download {
		from: paths.iter().map(|path| (p(path), p(path).name().to_owned())).collect(),
		..Download::default()
	}
}

impl Window {
	/// The Files tab at this folder.
	fn at(state: &str, folder: &str) -> Self {
		let mut window = Self::new(state);
		window.open(folder);
		window
	}

	/// The same on a console where something happens before a request.
	fn moody(folder: &str, hook: impl Fn(&str, &str) -> Happens + Clone + Send + 'static) -> Self {
		let mut window = Self::with("playing", |backend, vita| {
			backend.connect = Box::new(move |_, _| Ok(Box::new(moody(&vita, hook.clone()))));
		});
		window.open(folder);
		window
	}

	fn open(&mut self, folder: &str) {
		self.connected();
		self.press(Modifiers::COMMAND, Key::Num2);
		self.harness.state_mut().go(p(folder));
		self.listed();
	}

	fn files(&self) -> &Files {
		&self.harness.state().files
	}

	/// Until the console told what is in the folder, and the window shows it.
	fn listed(&mut self) {
		self.until("the folder is listed", |w| {
			w.files().asked.is_none() && (w.files().folder.is_some() || w.files().failed.is_some())
		});
		self.harness.step();
	}

	fn shown(&self) -> Vec<String> {
		let folder = self.files().folder.as_ref().unwrap();
		let shown = folder.shown.iter().map(|i| folder.items[*i].name.clone());
		shown.collect()
	}

	fn chosen(&self) -> Vec<String> {
		self.files().chosen().map(|item| item.name.clone()).collect()
	}

	fn choose(&mut self, name: &str) {
		self.harness.state_mut().files.folder.as_mut().unwrap().select(name);
		self.harness.step();
		assert_eq!(self.chosen(), [name]);
	}

	fn key(&mut self, key: Key) {
		self.press(NONE, key);
	}

	fn write(&mut self, text: &str) {
		self.harness.input_mut().events.push(Input::Text(text.to_owned()));
		self.harness.step();
	}

	fn tell(&mut self, event: Event) {
		self.harness.state().tell.send(event);
		self.harness.step();
	}

	/// Choose this in the menu that is open.
	fn menu(&mut self, name: &str) {
		self.until("the menu", |w| w.files().menu_open);
		self.harness.step();
		let entry = self.harness.get_all_by_label_contains(name).last();
		entry.expect(name).click();
		self.harness.step();
		self.harness.step();
	}

	pub fn message(&self) -> &str {
		&self.harness.state().message.text
	}

	fn says(&mut self, text: &str) {
		self.until(text, |w| w.message().contains(text));
	}

	/// Whether the button with this name can be used.
	fn on(&self, name: &str) -> bool {
		!self.harness.get_by_label(name).accesskit_node().is_disabled()
	}

	fn read_file(&self, path: &str) -> Option<Vec<u8>> {
		self.vita.lock().read(path).ok().map(<[u8]>::to_vec)
	}

	/// Copy what is chosen into this folder, as the button and the dialog do.
	fn copy_to(&mut self, folder: &Path) {
		self.click(text::COPY_OUT);
		let copy = self.dialog();
		self.tell(Event::Target(copy, Some(folder.to_owned())));
	}

	/// The dialog for the folder of a copy opens.
	fn dialog(&mut self) -> Download {
		match self.harness.state_mut().transfers.picked() {
			Some(Pick::Target(copy)) => copy,
			_ => panic!("no dialog for the folder"),
		}
	}

	/// A copy of this to a folder that is not there.
	fn fail_to_copy(&mut self, path: &str) {
		let to = self.dir.path().join("a stick that was pulled");
		self.harness.state_mut().fetch(Download { to, ..copy(&[path]) });
		self.idle();
	}

	fn vpk(&self, id: &str, version: &str) -> PathBuf {
		let program = demo::module("SceLibKernel", 1);
		let path = self.dir.path().join("new.vpk");
		fs::write(&path, demo::package(id, "Harbour", version, &program)).unwrap();
		path
	}

	/// Until nothing runs or waits for its turn.
	fn idle(&mut self) {
		self.until("everything is over", |w| !w.harness.state().transfers.unfinished());
	}

	/// Files that are let go at this place of the window.
	fn drop_at(&mut self, name: &str, place: Option<Pos2>) {
		self.drop_file(name, b"dropped");
		if let Some(place) = place {
			self.harness.hover_at(place);
		}
		self.until("the drop has a place", |w| w.files().dropped.is_none());
	}
}

#[test]
fn folders_open_by_mouse_keyboard_and_path() {
	let mut window = Window::new("playing");
	window.connected();
	window.press(Modifiers::COMMAND, Key::Num2);
	window.wait_for("data, Folder");
	assert_eq!(window.files().path(), "ux0:");
	// The list has the keyboard.
	window.key(Key::ArrowDown);
	window.key(Key::ArrowDown);
	assert_eq!(window.chosen(), ["data"]);
	// By a place, then with two clicks.
	window.click("Homebrew data");
	window.wait_for("notes, Folder");
	let place = pos(&window, "notes, Folder");
	let press = |pressed| Input::PointerButton {
		pos: place,
		button: PointerButton::Primary,
		pressed,
		modifiers: NONE,
	};
	let clicks = [press(true), press(false), press(true), press(false)];
	window.harness.hover_at(place);
	window.harness.input_mut().events.extend(clicks);
	window.harness.step();
	window.wait_for("next time.txt, Text");
	assert_eq!(window.files().path(), "ux0:data/notes");
	// The keyboard comes back to the folder that it left.
	window.press(Modifiers::ALT, Key::ArrowUp);
	window.listed();
	assert_eq!(window.files().path(), "ux0:data");
	window.key(Key::Enter);
	window.listed();
	assert_eq!(window.files().path(), "ux0:data/notes");
	for (key, modifiers, path) in [
		(Key::Backspace, NONE, "ux0:data"),
		(Key::ArrowLeft, Modifiers::ALT, "ux0:data/notes"),
		(Key::ArrowRight, Modifiers::ALT, "ux0:data"),
	] {
		window.press(modifiers, key);
		window.listed();
		assert_eq!(window.files().path(), path);
	}
	let middle = pos(&window, "notes, Folder");
	for (button, path) in [
		(PointerButton::Extra1, "ux0:data/notes"),
		(PointerButton::Extra2, "ux0:data"),
	] {
		for pressed in [true, false] {
			window.harness.input_mut().events.push(Input::PointerButton {
				pos: middle,
				button,
				pressed,
				modifiers: NONE,
			});
			window.harness.step();
		}
		window.listed();
		assert_eq!(window.files().path(), path);
	}
	// The path is typed. A wrong one stays in the field.
	window.click(text::TYPE_PATH);
	window.press(Modifiers::COMMAND, Key::A);
	window.write("ux0:data/../..");
	window.key(Key::Enter);
	assert!(window.files().typed.is_some());
	window.press(Modifiers::COMMAND, Key::A);
	window.write("ux0:nothing/");
	// The last letters and Enter come in one pass when the computer is slow.
	let enter = Input::Key {
		key: Key::Enter,
		physical_key: None,
		pressed: true,
		repeat: false,
		modifiers: NONE,
	};
	let events = [Input::Text("here".into()), enter];
	window.harness.input_mut().events.extend(events);
	window.harness.step();
	window.wait_for("The Vita has no folder ux0:nothing/here.");
	window.press(Modifiers::ALT, Key::ArrowUp);
	window.listed();
	assert_eq!(window.files().path(), "ux0:nothing");
	window.harness.get_all_by_label("ux0:").next().unwrap().click();
	window.wait_for("data, Folder");
	// Escape leaves the field.
	window.click(text::TYPE_PATH);
	window.key(Key::Escape);
	assert!(window.files().typed.is_none());
}

fn wheel(lines: f32) -> Input {
	Input::MouseWheel {
		unit: MouseWheelUnit::Line,
		delta: vec2(0.0, lines),
		phase: TouchPhase::Move,
		source: MouseWheelSource::Wheel,
		modifiers: NONE,
	}
}

fn pos(window: &Window, name: &str) -> Pos2 {
	window.harness.get_by_label(name).rect().center()
}

#[test]
fn the_list_sorts_filters_and_takes_many() {
	let mut window = Window::at("wifi", "ux0:music");
	assert_eq!(window.shown(), ["Rail and Rain.mp3", "Tide.mp3", "燈台守の歌.mp3"]);
	window.click("Sort by Size");
	assert_eq!(window.shown(), ["燈台守の歌.mp3", "Tide.mp3", "Rail and Rain.mp3"]);
	window.click(&text::sorts("Size", Some(false)));
	assert_eq!(window.shown(), ["Rail and Rain.mp3", "Tide.mp3", "燈台守の歌.mp3"]);
	// The list still has the keyboard.
	window.harness.step();
	window.key(Key::End);
	assert_eq!(window.chosen(), ["燈台守の歌.mp3"]);
	// The list has the keyboard again after a click on a row.
	window.click("Tide.mp3, Sound, 3.1 MB");
	window.harness.step();
	window.press(Modifiers::SHIFT, Key::ArrowDown);
	assert_eq!(window.chosen(), ["Tide.mp3", "燈台守の歌.mp3"]);
	window.press(Modifiers::COMMAND, Key::A);
	assert_eq!(window.chosen().len(), 3);
	window.harness.step();
	assert!(window.shows("3 chosen, 10.1 MB"));
	window
		.harness
		.get_by_label("Tide.mp3, Sound, 3.1 MB")
		.click_modifiers(Modifiers::COMMAND);
	window.harness.step();
	assert_eq!(window.chosen(), ["Rail and Rain.mp3", "燈台守の歌.mp3"]);
	// Typing filters, also with a space, and what is hidden is not chosen.
	for text in ["a", "n", "d"] {
		window.write(text);
	}
	window.press(NONE, Key::Space);
	window.write(" ");
	assert_eq!(window.files().filter, "and ");
	assert_eq!(window.shown(), ["Rail and Rain.mp3"]);
	assert_eq!(window.chosen(), ["Rail and Rain.mp3"]);
	window.key(Key::Backspace);
	window.write("x");
	window.wait_for("No name has andx in it.");
	window.click(text::CLEAR_FILTER);
	assert_eq!(window.shown().len(), 3);
	window.harness.step();
	window.write("t");
	window.key(Key::Escape);
	assert_eq!((window.shown().len(), window.files().filter.as_str()), (3, ""));
}

#[test]
fn a_name_can_be_typed_while_the_list_still_moves() {
	let mut window = Window::moving("playing");
	window.open("ux0:data/levels");
	window.key(Key::End);
	assert_eq!(window.chosen(), ["level 5000.bin"]);
	assert!(!window.shows("level 5000.bin, File"));
	window.key(Key::F2);
	window.write("last");
	assert_eq!(window.files().rename.as_ref().unwrap().to.text, "last.bin");
	window.key(Key::Escape);
	window.harness.run_steps(12);
	assert!(window.shows("level 5000.bin, File"));
}

#[test]
fn a_large_folder_lays_out_only_what_shows() {
	let mut window = Window::at("playing", "ux0:data/levels");
	assert_eq!(window.shown().len(), MANY);
	assert_eq!(window.shown()[..3], ["level 1.bin", "level 2.bin", "level 3.bin"]);
	let rows = |w: &Window| w.texts().iter().filter(|text| text.starts_with("level ")).count();
	assert!((5..40).contains(&rows(&window)), "{}", rows(&window));
	window.key(Key::End);
	window.harness.step();
	window.harness.step();
	assert!(window.shows("level 5000.bin, File"));
	assert!(rows(&window) < 40);
	window.key(Key::PageUp);
	window.key(Key::Home);
	window.harness.step();
	window.harness.step();
	assert!(window.shows("level 1.bin, File"));
	assert_eq!(window.chosen(), ["level 1.bin"]);
}

#[test]
fn tiles_show_pictures_and_the_view_is_kept() {
	let mut window = Window::at("playing", "ux0:picture/Holiday");
	assert!(window.files().tiles());
	let has = |w: &Window, name: &str| {
		let folder = w.files().folder.as_ref().unwrap();
		let item = folder.items.iter().find(|item| item.name == name).unwrap();
		want(item, false).is_some_and(|want| w.files().seen.has(&want))
	};
	for name in ["Coast.jpg", "Lighthouse.png", "Not whole.png"] {
		window.until(name, |w| has(w, name));
	}
	window.choose("Not whole.png");
	window.wait_for(text::NO_PICTURE);
	window.choose("Coast.jpg");
	window.wait_for("960 x 544");
	// The arrows go through the tiles.
	window.harness.state_mut().files.focus = true;
	window.harness.step();
	window.key(Key::ArrowRight);
	assert_eq!(window.chosen(), ["Lighthouse.png"]);
	window.key(Key::ArrowDown);
	assert_ne!(window.chosen(), ["Mill at night.png"]);
	// The list is only for pictures now, and the next start knows it.
	window.click(text::LIST);
	window.wait_for("Sort by Size");
	let settings = Settings::load(&window.dir.path().join("settings/files"));
	assert!(!settings.tiles(Area::Pictures) && !settings.tiles(Area::Data));
	window.click(text::TILES);
	window.harness.step();
	assert!(!window.shows("Sort by Size"));
}

#[test]
fn tiles_are_spread_over_the_width() {
	for width in [136.0, 300.0, 407.0, 540.0, 980.0] {
		let left = |column| kit::tile_left(width, column);
		let columns = kit::tiles(width);
		let right = width - (left(columns - 1) + kit::TILE.x);
		assert!((left(0) - right).abs() <= 1.0, "{} and {right} of {width}", left(0));
		assert!((1..columns).all(|i| left(i) >= left(i - 1) + kit::TILE.x));
	}
}

#[test]
fn a_name_takes_the_room_of_a_size_that_is_not_there() {
	let at = p("ux0:app");
	let entry = |name: &str, is_dir| Entry {
		name: name.into(),
		is_dir,
		size: 1,
		modified: None,
	};
	let folder = |entries: Vec<Entry>| {
		let items = entries.into_iter().map(|entry| Item::new(&at, entry)).collect();
		Folder::new(at.clone(), items, Sort::default())
	};
	let row = Rect::from_min_size(Pos2::ZERO, vec2(480.0, 30.0));
	let only = folder(vec![entry("DEMO00001", true), entry("DEMO00002", true)]);
	let mixed = folder(vec![entry("DEMO00001", true), entry("notes.txt", false)]);
	let wide = view::Columns::of(row, &only, false);
	let narrow = view::Columns::of(row, &mixed, false);
	assert!(wide.size.is_none() && narrow.size.is_some());
	assert!(wide.name.width() > narrow.name.width() + 90.0);
	assert_eq!(view::Columns::of(row, &mixed, true).name, wide.name);

	let mut window = Window::at("playing", "ux0:app");
	assert!(window.shows("Sort by Name") && !window.shows("Sort by Size"));
	window.open("ux0:data/notes");
	assert!(window.shows("Sort by Size"));
}

#[test]
fn a_rectangle_takes_tiles() {
	let mut window = Window::at("playing", "ux0:picture/Holiday");
	let tile = |w: &Window, name| w.harness.get_by_label_contains(name).rect();
	let last = tile(&window, "Lighthouse.png, Picture");
	// Beside the tiles, where a drag begins on nothing.
	let (from, to) = (Pos2::new(last.right() + 20.0, last.top() + 20.0), last.center());
	window.harness.hover_at(from);
	window.harness.drag_at(from);
	window.harness.step();
	window.harness.hover_at(to);
	window.harness.step();
	window.harness.step();
	assert_eq!(window.chosen(), ["Lighthouse.png"]);
	let far = tile(&window, "Coast.jpg, Picture").center();
	window.harness.hover_at(far);
	window.harness.step();
	window.harness.drop_at(far);
	window.harness.step();
	assert_eq!(window.chosen(), ["Coast.jpg", "Lighthouse.png"]);
	// The click after it takes them away again.
	window.harness.hover_at(from);
	window.harness.drag_at(from);
	window.harness.drop_at(from);
	window.harness.step();
	assert_eq!(window.chosen(), [""; 0]);
}

#[test]
fn renames_in_place() {
	let mut window = Window::at("playing", "ux0:data/marbles");
	window.choose("scores.bin");
	window.key(Key::F2);
	window.harness.step();
	assert_eq!(
		window.harness.get_by_label(text::NEW_NAME).value().as_deref(),
		Some("scores.bin")
	);
	// Only the name without its ending is chosen.
	window.write("settings");
	window.write("x");
	window.key(Key::Escape);
	window.harness.step();
	assert!(!window.shows(text::NEW_NAME), "Escape leaves it");
	assert!(window.read_file("ux0:data/marbles/scores.bin").is_some());

	for (name, why) in [
		("SETTINGS.ini", "exists in this folder already"),
		("a/b", "This name cannot be used"),
		("", "This name cannot be used"),
	] {
		window.choose("scores.bin");
		window.click(text::MORE);
		window.menu(text::RENAME);
		window.press(Modifiers::COMMAND, Key::A);
		window.key(Key::Delete);
		window.write(name);
		window.key(Key::Enter);
		window.says(why);
		window.harness.step();
		assert!(window.shows(text::NEW_NAME), "{name}: it stays open");
		assert!(window.message().contains(why), "{name}: so does the reason");
		window.key(Key::Escape);
		window.harness.step();
		assert_eq!(window.message(), "", "{name}: no field is open");
	}
	window.choose("scores.bin");
	window.key(Key::F2);
	window.harness.step();
	window.write("best");
	window.key(Key::Enter);
	window.says("scores.bin is now best.bin.");
	window.until("the list has it", |w| w.shown() == ["best.bin", "settings.ini"]);
	assert_eq!(window.chosen(), ["best.bin"]);
	assert!(window.read_file("ux0:data/marbles/scores.bin").is_none());
	// A name in other capitals is no other file.
	window.key(Key::F2);
	window.harness.step();
	window.press(Modifiers::COMMAND, Key::A);
	window.write("Best.bin");
	window.key(Key::Enter);
	window.until("the capitals", |w| w.shown().contains(&"Best.bin".to_owned()));
}

#[test]
fn a_name_that_scrolls_away_is_not_typed_any_more() {
	let mut window = Window::at("playing", "ux0:data/levels");
	window.choose("level 1.bin");
	window.key(Key::F2);
	window.harness.step();
	assert!(window.files().rename.is_some());
	window.harness.hover_at(pos(&window, "level 3.bin, File, 1 kB"));
	window.harness.input_mut().events.push(wheel(-100.0));
	window.until("it ends", |w| w.files().rename.is_none());
	assert_eq!(window.shown()[0], "level 1.bin");
}

#[test]
fn a_rename_does_not_replace_what_came_meanwhile() {
	let mut window = Window::at("playing", "ux0:data/marbles");
	window.choose("scores.bin");
	window.key(Key::F2);
	window.harness.step();
	window
		.vita
		.lock()
		.write("ux0:data/marbles/best.bin", b"mine".to_vec())
		.unwrap();
	window.write("best");
	window.key(Key::Enter);
	window.until("an answer", |w| w.message().contains("best.bin"));
	assert_eq!(window.read_file("ux0:data/marbles/best.bin").unwrap(), b"mine");
	assert!(window.read_file("ux0:data/marbles/scores.bin").is_some());
	window.until("the list has both", |w| w.shown().len() == 3);
}

#[test]
fn a_new_folder_takes_its_name_at_once() {
	let mut window = Window::at("playing", "ux0:data");
	window.click(text::NEW_FOLDER);
	window.wait_for(text::NEW_NAME);
	window.write("maps");
	window.key(Key::Enter);
	window.until("the list has it", |w| w.shown().contains(&"maps".to_owned()));
	assert_eq!(window.chosen(), ["maps"]);
	window.click(text::NEW_FOLDER);
	window.wait_for(text::NEW_NAME);
	window.key(Key::Escape);
	window.harness.step();
	window.harness.state_mut().act(Do::New);
	window.until("a second one", |w| w.shown().contains(&"New folder 2".to_owned()));
}

#[test]
fn a_new_folder_shows_behind_a_filter() {
	let mut window = Window::at("playing", "ux0:data");
	window.write("mar");
	window.key(Key::ArrowDown);
	assert_eq!(
		(window.shown(), window.chosen()),
		(vec!["marbles".to_owned()], vec!["marbles".to_owned()])
	);
	window.click(text::NEW_FOLDER);
	window.wait_for(text::NEW_NAME);
	window.press(Modifiers::COMMAND, Key::A);
	window.write("maps");
	window.key(Key::Enter);
	window.says("New folder is now maps.");
	assert!(window.read_file("ux0:data/marbles/scores.bin").is_some());

	// A filter that comes while the folder is created: no other entry gets the field for the name.
	window.until("the list has it", |w| w.shown().contains(&"maps".to_owned()));
	window.choose("marbles");
	let files = &mut window.harness.state_mut().files;
	files.choose = Some(("New folder".into(), true));
	files.folder.as_mut().unwrap().filter("mar");
	window.key(Key::F5);
	window.listed();
	assert!(window.files().rename.is_none(), "{:?}", window.chosen());
}

#[test]
fn a_drop_never_goes_to_a_list_that_is_gone() {
	let held = Arc::new(AtomicBool::new(false));
	let hold = held.clone();
	let mut window = Window::moody("ux0:data", move |request, path| {
		while request == "list" && path == "ux0:data/packages" && hold.load(Ordering::Relaxed) {
			thread::sleep(Duration::from_millis(5));
		}
		Ok(())
	});
	let old = pos(&window, "marbles, Folder");
	held.store(true, Ordering::Relaxed);
	window.harness.state_mut().go(p("ux0:data/packages"));
	window.wait_for(text::READS_FOLDER);
	window.drop_at("in.txt", Some(old));
	held.store(false, Ordering::Relaxed);
	window.says("in.txt was sent.");
	assert!(window.read_file("ux0:data/marbles/in.txt").is_none());
	assert_eq!(window.read_file("ux0:data/packages/in.txt").unwrap(), b"dropped");
}

/// A window on console A, which console B replaces as soon as the flag is set. Both have the same save file.
fn replaced() -> (Window, State, Arc<AtomicBool>) {
	let (b, gone) = (State::new(), Arc::new(AtomicBool::new(false)));
	let (second, pulled) = (b.clone(), gone.clone());
	let mut window = Window::with("playing", |backend, a| {
		for state in [&a, &second] {
			state.lock().write("ux0:data/game.srm", b"a save".to_vec()).unwrap();
		}
		backend.connect = Box::new(move |_, _| {
			if pulled.load(Ordering::Relaxed) {
				return Ok(Box::new(moody(&second, |_, _| Ok(()))));
			}
			let pulled = pulled.clone();
			Ok(Box::new(moody(&a, move |_, _| match pulled.load(Ordering::Relaxed) {
				true => Err(Error::Disconnected("the cable".into())),
				false => Ok(()),
			})))
		});
	});
	window.open("ux0:data");
	(window, b, gone)
}

impl Window {
	/// Until the next console is there.
	fn next(&mut self, gone: &AtomicBool) {
		let before = self.harness.state().console.known();
		gone.store(true, Ordering::Relaxed);
		self.harness.state().console.look(false);
		// A slow machine draws no picture between the two.
		let next = move |w: &Self| w.harness.state().console.known() != before;
		self.until("the console is gone", |w| {
			next(w) || w.harness.state().facts.info().is_none()
		});
		self.harness.state().console.look(false);
		self.until("the next console is there", |w| {
			next(w) && w.harness.state().facts.info().is_some()
		});
	}
}

#[test]
fn a_question_goes_away_with_its_console() {
	let (mut window, b, gone) = replaced();
	window.choose("game.srm");
	window.key(Key::Delete);
	window.wait_for("1 file, 1 kB go from the Vita.");
	window.next(&gone);
	window.harness.step();
	assert!(!window.shows("Delete game.srm?") && window.harness.state().questions.is_empty());
	assert_eq!(window.message(), text::OTHER_CONNECTION);
	assert!(window.read_file("ux0:data/game.srm").is_some() && b.lock().get("ux0:data/game.srm").is_ok());
}

#[test]
fn a_transfer_that_waits_for_an_answer_stops_with_its_console() {
	let (mut window, b, gone) = replaced();
	let file = window.dir.path().join("game.srm");
	fs::write(&file, "from here").unwrap();
	window.harness.state_mut().open_tab(Tab::Transfers);
	window.tell(Event::Picked(vec![file.clone()], Some(p("ux0:data"))));
	window.wait_for("exists on the Vita already");
	// These dialogs are open meanwhile.
	let number = window.harness.state().console.known();
	window.next(&gone);
	window.harness.step();
	assert!(
		!window.shows(text::REPLACE_NOW),
		"the answer would go to the next console"
	);
	assert!(window.shows(text::OTHER_CONNECTION));
	let other = window.dir.path().join("other.bin");
	fs::write(&other, "one").unwrap();
	let out = window.dir.path().join("out");
	for event in [
		Event::Picked(vec![other], Some(p("ux0:data"))),
		Event::Target(copy(&["ux0:data/game.srm"]), Some(out)),
	] {
		window.harness.state_mut().message.text.clear();
		window.tell(Event::About(number, Box::new(event)));
		assert_eq!(window.message(), text::OTHER_CONNECTION);
	}
	assert!(!window.harness.state().transfers.unfinished());
	// Again is about the console that is there, and it asks.
	window.click(text::TRY_AGAIN);
	window.wait_for("exists on the Vita already");
	assert_eq!(b.lock().read("ux0:data/game.srm").unwrap(), b"a save");
	window.click(text::REPLACE_NOW);
	window.says("game.srm was sent.");
	assert_eq!(b.lock().read("ux0:data/game.srm").unwrap(), b"from here");
	assert_eq!(window.read_file("ux0:data/game.srm").unwrap(), b"a save");
}

#[test]
fn a_late_answer_changes_nothing() {
	let (mut window, _, gone) = replaced();
	let old = window.harness.state().console.known();
	window.next(&gone);
	window.listed();
	let app = window.harness.state_mut();
	let want = Want {
		path: p("ux0:data/game.srm"),
		size: 6,
		modified: None,
		large: true,
	};
	app.report(Report::Seen(old, want.clone(), Look::default()));
	assert!(!app.files.seen.has(&want), "a look into a file of the last console");
	app.report(Report::Seen(app.console.known(), want.clone(), Look::default()));
	assert!(app.files.seen.has(&want));

	// Nobody waits for this listing, and for this error of one.
	let shown = window.shown();
	let app = window.harness.state_mut();
	let ticket = app.console.list(p("ux0:data"));
	let asked = Some((ticket, Instant::now()));
	app.files.asked = asked;
	app.report(Report::Listed(ticket - 1, Ok(Vec::new())));
	assert_eq!(app.files.asked, asked);
	app.report(Report::Listed(ticket - 1, Err(NotListed::Missing)));
	assert!(app.files.failed.is_none());
	assert_eq!(window.shown(), shown);
}

#[test]
fn deletes_only_after_the_question_and_only_what_was_counted() {
	let mut window = Window::at("playing", "ux0:data");
	window.choose("marbles");
	window.key(Key::Delete);
	window.wait_for("Delete marbles?");
	window.wait_for("2 files in 1 folder, 3 kB go from the Vita. This cannot be undone.");
	// Cancel has the focus.
	window.key(Key::Enter);
	window.until("the question is gone", |w| !w.shows("Delete marbles?"));
	assert!(window.read_file("ux0:data/marbles/scores.bin").is_some());

	window.key(Key::Delete);
	window.wait_for("2 files in 1 folder");
	window
		.vita
		.lock()
		.write("ux0:data/marbles/new.bin", b"new".to_vec())
		.unwrap();
	window.click(text::DELETE_NOW);
	window.wait_for("3 files in 1 folder");
	assert!(window.shows(text::RECOUNT));
	assert!(window.read_file("ux0:data/marbles/scores.bin").is_some());
	window.click(text::DELETE_NOW);
	window.says("marbles was deleted.");
	window.until("it is off the list", |w| !w.shown().contains(&"marbles".to_owned()));
	assert!(window.read_file("ux0:data/marbles/new.bin").is_none());
	assert!(window.read_file("ux0:data/notes/empty.txt").is_some());
}

#[test]
fn a_delete_that_fails_says_what_is_gone() {
	let gone = Arc::new(AtomicBool::new(false));
	let breaks = gone.clone();
	let mut window = Window::moody("ux0:music", move |request, path| {
		if request == "remove" && path.contains("Tide") {
			breaks.store(true, Ordering::Relaxed);
		}
		match breaks.load(Ordering::Relaxed) {
			true => Err(Error::Disconnected("the cable".into())),
			false => Ok(()),
		}
	});
	window.press(Modifiers::COMMAND, Key::A);
	window.key(Key::Delete);
	window.wait_for("Delete 3 entries?");
	window.wait_for("3 files");
	window.click(text::DELETE_NOW);
	window.until("the end", |w| w.message().contains("still there"));
	assert!(
		window.message().contains("Deleted: Rail and Rain.mp3."),
		"{}",
		window.message()
	);
	assert!(window.message().contains("Tide.mp3"), "{}", window.message());
	assert!(gone.load(Ordering::Relaxed));
	assert!(window.read_file("ux0:music/Rail and Rain.mp3").is_none());
	assert!(window.read_file("ux0:music/Tide.mp3").is_some());
}

#[test]
fn protected_files_stay_and_say_why() {
	let mut window = Window::at("playing", "ur0:tai");
	window.choose("config.txt");
	window.wait_for("system file");
	for name in [text::DELETE, text::NEW_FOLDER, text::SEND_FILES] {
		assert!(!window.on(name), "{name}");
	}
	assert!(window.on(text::COPY_OUT));
	window.key(Key::Delete);
	window.says("system file");
	window.key(Key::F2);
	assert!(window.harness.state().questions.is_empty() && window.files().rename.is_none());
	window.drop_file("evil.suprx", b"x");
	window.says("The app puts nothing into ur0:tai");
	window.open("ux0:app");
	window.choose("VITASHELL");
	assert!(!window.on(text::DELETE) && window.on(text::COPY_OUT));
	assert!(!window.vita.lock().commands.iter().any(|line| line.contains("reboot")));
}

#[test]
fn licences_are_never_read() {
	let read = Arc::new(Mutex::new(Vec::new()));
	let log = read.clone();
	let mut window = Window::moody("ux0:app/DEMO00001/sce_sys/package", move |request, path| {
		if request == "get" {
			log.lock().unwrap().push(path.to_owned());
		}
		Ok(())
	});
	window.choose("work.bin");
	window.wait_for("This is account or licence data.");
	assert!(!window.on(text::COPY_OUT));
	window.key(Key::Enter);
	window.says("This is account or licence data.");
	window.press(Modifiers::COMMAND, Key::S);
	assert!(window.harness.state_mut().transfers.picked().is_none());
	// Together with others it is left out.
	let to = window.dir.path().join("out");
	fs::create_dir(&to).unwrap();
	window.open("ux0:app");
	window.choose("DEMO00001");
	window.copy_to(&to);
	window.says("1 account or licence file was left out.");
	assert!(to.join("DEMO00001/eboot.bin").is_file());
	assert!(!to.join("DEMO00001/sce_sys/package/work.bin").exists());
	// Also when it was chosen itself, with a name that only the console can use.
	let folder = "ux0:app/DEMO00001/sce_sys/package";
	for name in ["head.bin", "what?"] {
		window
			.vita
			.lock()
			.write(&format!("{folder}/{name}"), vec![1; 9])
			.unwrap();
	}
	window.open(folder);
	window.press(Modifiers::COMMAND, Key::A);
	assert_eq!(window.chosen().len(), 3);
	window.copy_to(&to);
	window.says("head.bin was copied to");
	assert!(
		window
			.message()
			.contains("1 account or licence file was left out. 1 name only the Vita can use")
	);
	assert!(window.message().contains("/what?"), "{}", window.message());
	assert!(to.join("head.bin").is_file() && !to.join("work.bin").exists());
	assert!(!read.lock().unwrap().iter().any(|path| path.ends_with("work.bin")));
}

#[test]
fn copies_to_the_computer_and_replaces_only_after_a_question() {
	let mut window = Window::at("playing", "ux0:data/marbles");
	let to = window.dir.path().join("out");
	fs::create_dir(&to).unwrap();
	window.press(Modifiers::COMMAND, Key::A);
	window.copy_to(&to);
	window.says(" copied to ");
	assert_eq!(fs::read(to.join("scores.bin")).unwrap(), vec![0; 2048]);
	fs::write(to.join("settings.ini"), b"changed here").unwrap();

	window.choose("settings.ini");
	window.copy_to(&to);
	window.wait_for("Replace settings.ini?");
	window.click(text::CANCEL);
	window.says("cancelled");
	assert_eq!(fs::read(to.join("settings.ini")).unwrap(), b"changed here");
	window.copy_to(&to);
	window.wait_for("Replace settings.ini?");
	window.click(text::REPLACE_NOW);
	window.says(" copied to ");
	assert!(fs::read(to.join("settings.ini")).unwrap().starts_with(b"[sound]"));
	// The dialog was closed without a folder.
	window.click(text::COPY_OUT);
	let copy = window.dialog();
	assert_eq!(copy.from.len(), 1);
	window.tell(Event::Target(copy, None));
	assert!(!window.harness.state().transfers.unfinished());
}

#[test]
fn try_again_asks_again() {
	let broken = Arc::new(AtomicBool::new(false));
	let now = broken.clone();
	let mut window = Window::moody("ux0:data/marbles", move |request, path| {
		let fails = matches!(request, "get" | "remove") && path.ends_with("settings.ini");
		match fails && now.load(Ordering::Relaxed) {
			true => Err(Error::Refused("0x80010005".into())),
			false => Ok(()),
		}
	});
	let to = window.dir.path().join("out");
	fs::create_dir(&to).unwrap();
	fs::write(to.join("settings.ini"), b"old copy").unwrap();
	window.choose("settings.ini");
	window.copy_to(&to);
	window.wait_for("Replace settings.ini?");
	broken.store(true, Ordering::Relaxed);
	window.click(text::REPLACE_NOW);
	window.says("The Vita refused");
	// The answer was for that run. This file is another one.
	broken.store(false, Ordering::Relaxed);
	fs::write(to.join("settings.ini"), b"a day of work").unwrap();
	window.harness.state_mut().open_tab(Tab::Transfers);
	window.wait_for(text::TRY_AGAIN);
	window.harness.run_steps(2);
	window.click(text::TRY_AGAIN);
	window.wait_for("exists on this computer already");
	assert_eq!(fs::read(to.join("settings.ini")).unwrap(), b"a day of work");
	assert!(!window.shows(text::SKIP), "there is nothing else to copy");
	window.click(text::CANCEL);
	window.click(text::CLEAR);

	window.open("ux0:data/marbles");
	window.choose("settings.ini");
	broken.store(true, Ordering::Relaxed);
	window.key(Key::Delete);
	window.wait_for("1 file, 1 kB go from the Vita.");
	window.click(text::DELETE_NOW);
	window.says("The Vita refused");
	broken.store(false, Ordering::Relaxed);
	window.harness.state_mut().open_tab(Tab::Transfers);
	window.wait_for(text::TRY_AGAIN);
	window.harness.run_steps(2);
	window.click(text::TRY_AGAIN);
	window.wait_for("Delete settings.ini?");
	window.wait_for("1 file, 1 kB go from the Vita.");
	assert!(window.read_file("ux0:data/marbles/settings.ini").is_some());
	window.click(text::DELETE_NOW);
	window.says("settings.ini was deleted.");
}

/// The only file of the transfer came meanwhile and stays.
#[test]
fn nothing_was_sent_when_everything_stays() {
	let mut window = Window::with("playing", |backend, state| {
		backend.connect = Box::new(move |_, _| {
			let (console, looks) = (state.clone(), AtomicUsize::new(0));
			Ok(Box::new(moody(&state, move |request, path| {
				// The app looks first, and then the driver.
				if request == "stat" && path.ends_with("new.bin") && looks.fetch_add(1, Ordering::Relaxed) == 1 {
					let _ = console.lock().write("ux0:data/marbles/new.bin", b"theirs".to_vec());
				}
				Ok(())
			})))
		});
	});
	window.open("ux0:data/marbles");
	let file = window.dir.path().join("new.bin");
	fs::write(&file, "from here").unwrap();
	window.tell(Event::Picked(vec![file], Some(p("ux0:data/marbles"))));
	window.wait_for("Replace new.bin?");
	assert!(!window.shows("All others are done."));
	window.click(text::SKIP);
	window.says("Nothing was sent. 1 file that exists was not replaced.");
	assert_eq!(window.read_file("ux0:data/marbles/new.bin").unwrap(), b"theirs");
}

#[test]
fn a_file_that_comes_during_the_copy_gets_its_own_question() {
	let (out, comes) = (tempfile::tempdir().unwrap(), Arc::new(AtomicBool::new(false)));
	let (late, now) = (out.path().join("settings.ini"), comes.clone());
	let file = late.clone();
	let mut window = Window::moody("ux0:data/marbles", move |request, path| {
		if request == "get" && path.ends_with("settings.ini") && now.swap(false, Ordering::Relaxed) {
			fs::write(&file, "mine").unwrap();
		}
		Ok(())
	});
	window.press(Modifiers::COMMAND, Key::A);
	for replaces in [false, true] {
		comes.store(true, Ordering::Relaxed);
		window.copy_to(out.path());
		window.wait_for("Replace settings.ini?");
		assert!(window.shows("appeared during the transfer and was not replaced. All others are done."));
		assert_eq!(fs::read(&late).unwrap(), b"mine");
		assert!(out.path().join("scores.bin").exists());
		window.click(if replaces { text::REPLACE_NOW } else { text::SKIP });
		window.says(" copied to ");
		assert_eq!(window.message().contains(&text::kept(1)), !replaces);
		assert_eq!(
			window.message().contains("settings.ini"),
			replaces,
			"{}",
			window.message()
		);
		assert_eq!(fs::read(&late).unwrap().starts_with(b"[sound]"), replaces);
		for file in ["settings.ini", "scores.bin"] {
			fs::remove_file(out.path().join(file)).unwrap();
		}
	}
}

/// Three answers in the question and in the row. The harmless one has the focus.
#[test]
fn files_that_exist_can_be_left() {
	let mut window = Window::at("playing", "ux0:data/marbles");
	let to = window.dir.path().join("out");
	fs::create_dir(&to).unwrap();
	let mine = to.join("settings.ini");
	fs::write(&mine, b"mine").unwrap();
	let buttons = [text::CANCEL, text::SKIP, text::REPLACE_NOW];
	window.press(Modifiers::COMMAND, Key::A);
	window.copy_to(&to);
	window.wait_for("Replace settings.ini?");
	window.read();
	assert_eq!(window.focus().as_deref(), Some(text::CANCEL));
	assert!(buttons.iter().all(|name| window.shows(name)));
	// Both versions show, so that a person sees which one is newer.
	assert!(window.shows("On this computer") && window.shows("4 bytes, 20") && window.shows("From the Vita"));
	window.key(Key::Enter);
	window.says("cancelled");
	assert_eq!(fs::read_dir(&to).unwrap().count(), 1);

	window.harness.state_mut().open_tab(Tab::Transfers);
	window.harness.run_steps(2);
	window.click(text::TRY_AGAIN);
	window.wait_for("settings.ini exists on this computer already. 1 other is new.");
	assert!(buttons.iter().all(|name| window.shows(name)) && window.shows("4 bytes, 20"));
	window.harness.run_steps(2);
	window.click(text::SKIP);
	window.says(&text::kept(1));
	let said = format!("{} {}", text::copied("scores.bin", 1, &to), text::kept(1));
	assert_eq!(window.message(), said);
	window.harness.state_mut().message.text.clear();
	assert_eq!(fs::read(&mine).unwrap(), b"mine");
	assert!(to.join("scores.bin").exists());
	// The row names both files, so it says too which one it is.
	window.harness.step();
	let there = |window: &Window, text: &str| window.texts().iter().any(|t| t.trim_end() == text);
	assert!(there(&window, &said), "{:?}", window.texts());

	// Only a part of a folder is left, so its name is right.
	let folder = window.dir.path().join("marbles");
	fs::create_dir(&folder).unwrap();
	fs::write(folder.join("scores.bin"), "mine").unwrap();
	fs::write(folder.join("new.bin"), "mine").unwrap();
	window.harness.state_mut().receive(vec![folder], Some(p("ux0:data")));
	window.wait_for("The folder marbles exists on the Vita already");
	window.harness.run_steps(2);
	window.click(text::SKIP);
	window.says("marbles was sent. 1 file that exists was not replaced.");
	window.harness.step();
	assert!(there(&window, "Done. 1 file that exists was not replaced."));
}

/// Several transfers have one question. An answer that does not fit one of them does not say that it is done.
#[test]
fn one_answer_is_for_all_transfers_that_ask() {
	let mut window = Window::at("playing", "ux0:data");
	let folder = window.dir.path().join("marbles");
	fs::create_dir(&folder).unwrap();
	fs::write(folder.join("settings.ini"), "from here").unwrap();
	fs::write(folder.join("new.bin"), "from here").unwrap();
	let file = window.dir.path().join("game.srm");
	fs::write(&file, "from here").unwrap();
	window
		.vita
		.lock()
		.write("ux0:data/game.srm", b"a save".to_vec())
		.unwrap();
	// This one shows first, so that the next two wait together.
	window.choose("notes");
	window.key(Key::Delete);
	window.wait_for("Delete notes?");
	window.tell(Event::Picked(vec![folder, file], Some(p("ux0:data"))));
	window.idle();
	window.click(text::CANCEL);
	window.wait_for("Replace 2 files?");
	assert!(window.shows("The folder marbles exists on the Vita already and is not empty. This adds 1 file"));
	assert!(window.shows("marbles/settings.ini") && window.shows("game.srm"));
	// It has its place at once: nothing moves away under the pointer.
	let place = |window: &Window| window.harness.get_by_label(text::SKIP).rect();
	let first = place(&window);
	window.harness.step();
	assert_eq!(place(&window), first);
	window.click(text::SKIP);
	window.idle();
	assert_eq!(window.read_file("ux0:data/marbles/new.bin").unwrap(), b"from here");
	assert_ne!(window.read_file("ux0:data/marbles/settings.ini").unwrap(), b"from here");
	assert_eq!(window.read_file("ux0:data/game.srm").unwrap(), b"a save");
	window.harness.state_mut().open_tab(Tab::Transfers);
	window.wait_for(text::CANCELLED_FILES);
}

#[test]
fn asks_before_a_folder_gets_more_files() {
	let mut window = Window::at("playing", "ux0:data");
	let old = window.dir.path().join("out/marbles");
	fs::create_dir_all(&old).unwrap();
	fs::write(old.join("last year"), "old").unwrap();
	let out = old.parent().unwrap().to_owned();
	window.choose("marbles");
	for name in [text::CANCEL, text::ADD_NOW] {
		window.copy_to(&out);
		window.wait_for("Add files to marbles?");
		assert!(window.shows("This adds 2 files.") && !window.shows(text::SKIP) && !window.shows(text::REPLACE_NOW));
		assert!(!old.join("scores.bin").exists());
		window.click(name);
		window.idle();
	}
	window.says("marbles was copied to");
	assert!(old.join("scores.bin").exists() && old.join("last year").exists());
}

/// What is copied and then deleted at once has to be on this computer first.
#[test]
fn a_delete_waits_until_the_copy_is_whole() {
	let go = Arc::new(AtomicBool::new(true));
	let goes = go.clone();
	let mut window = Window::moody("ux0:data/marbles", move |request, path| {
		while request == "get" && path.ends_with("level 1.bin") && !goes.load(Ordering::Relaxed) {
			thread::sleep(Duration::from_millis(2));
		}
		Ok(())
	});
	let out = |name: &str| window.dir.path().join(name);
	let (to, stick, other) = (out("out"), out("stick"), out("other"));
	for folder in [&to, &stick, &other] {
		fs::create_dir(folder).unwrap();
	}
	fs::write(to.join("settings.ini"), b"a copy of last year").unwrap();
	let level = |to| Download {
		to,
		..copy(&["ux0:data/levels/level 1.bin"])
	};
	let refused = |window: &mut Window, name: &str, why: &str| {
		window.choose(name);
		window.harness.state_mut().message.text.clear();
		window.key(Key::Delete);
		assert!(window.message().contains(why), "{:?}", window.message());
		assert!(window.harness.state().questions.is_empty());
	};
	let marbles = "ux0:data/marbles";

	// It waits for its turn, then for an answer, and then it was cancelled.
	go.store(false, Ordering::Relaxed);
	window.harness.state_mut().fetch(level(other.clone()));
	window.press(Modifiers::COMMAND, Key::A);
	window.copy_to(&to);
	refused(&mut window, "scores.bin", "is not done yet");
	go.store(true, Ordering::Relaxed);
	window.wait_for("Replace settings.ini?");
	let asks = window.harness.state().transfers.uncopied(&[p(marbles)]);
	assert!(asks.unwrap().contains("waits for an answer"));
	window.click(text::CANCEL);
	refused(&mut window, "scores.bin", "is not complete");
	assert!(window.message().contains(text::CLEAR));
	// Nothing else is held up.
	window.open("ux0:data/notes");
	window.choose("empty.txt");
	window.key(Key::Delete);
	window.wait_for("Delete empty.txt?");
	window.click(text::CANCEL);

	// A later copy that is whole settles it, for what it has.
	window.open(marbles);
	window.choose("scores.bin");
	window.copy_to(&other);
	window.says("was copied to");
	window.key(Key::Delete);
	window.wait_for("Delete scores.bin?");
	window.click(text::CANCEL);
	refused(&mut window, "settings.ini", "is not complete");
	window.open("ux0:data");
	refused(&mut window, "marbles", "is not complete");

	// The stick was pulled.
	fs::remove_dir(&stick).unwrap();
	window.open(marbles);
	window.choose("scores.bin");
	window.copy_to(&stick);
	window.says("scores.bin:");
	refused(&mut window, "scores.bin", "is not complete");
	// The user knows better.
	window.harness.state_mut().open_tab(Tab::Transfers);
	window.harness.run_steps(2);
	window.click(text::CLEAR);
	window.open(marbles);
	window.choose("scores.bin");
	window.key(Key::Delete);
	window.wait_for("1 file, 3 kB go from the Vita");

	// The copy starts behind the question.
	go.store(false, Ordering::Relaxed);
	fs::create_dir(&stick).unwrap();
	window.harness.state_mut().fetch(level(stick.clone()));
	window.harness.state_mut().fetch(Download {
		to: stick,
		..copy(&["ux0:data/marbles/scores.bin"])
	});
	window.click(text::DELETE_NOW);
	window.says("is not done yet");
	go.store(true, Ordering::Relaxed);
	window.idle();
	assert!(window.read_file("ux0:data/marbles/scores.bin").is_some());
}

#[test]
fn an_application_stays_until_its_copy_is_whole() {
	let mut window = Window::at("playing", "ux0:user/00/savedata");
	window.harness.state_mut().fetch(Download {
		to: window.dir.path().join("nothing"),
		..copy(&["ux0:user/00/savedata/DEMO00001"])
	});
	window.idle();
	window.press(Modifiers::COMMAND, Key::Num3);
	window.click("Harbour, DEMO00001, version 01.02");
	window.click(text::REMOVE);
	window.says("is not complete");
	assert!(window.harness.state().questions.is_empty());
}

/// A copy can begin while the question is open, and fail before the answer.
#[test]
fn an_answer_looks_at_the_copies_of_the_application_again() {
	let mut window = Window::at("playing", "ux0:app");
	let vpk = window.vpk("DEMO00001", "09.99");
	for (path, question, yes) in [
		(
			"ux0:user/00/savedata/DEMO00001",
			"DEMO00001 is ended and deleted",
			text::REMOVE_NOW,
		),
		(
			"ux0:app/DEMO00001",
			"This can replace its whole folder, ux0:app/DEMO00001.",
			text::REPLACE_NOW,
		),
	] {
		window.harness.state_mut().open_tab(Tab::Apps);
		if yes == text::REMOVE_NOW {
			window.click("Harbour, DEMO00001, version 01.02");
			window.click(text::REMOVE);
		} else {
			window.harness.state_mut().receive(vec![vpk.clone()], None);
		}
		window.wait_for(question);
		window.fail_to_copy(path);
		window.click(yes);
		window.says("is not complete");
		assert!(!window.harness.state().transfers.unfinished());
		window.harness.state_mut().open_tab(Tab::Transfers);
		window.harness.run_steps(2);
		window.click(text::CLEAR);
	}
	assert_eq!(window.version("DEMO00001"), "01.02");
	assert!(!window.vita.lock().commands.join("\n").contains("uninstall"));
}

#[test]
fn an_application_is_not_replaced_until_its_copy_is_whole() {
	let there = Arc::new(AtomicBool::new(false));
	let connects = there.clone();
	let mut window = Window::with("playing", |backend, vita| {
		backend.connect = Box::new(move |_, _| match connects.load(Ordering::Relaxed) {
			true => Ok(Box::new(untimed(&vita, |_, _| Ok(())))),
			false => Err(Error::Disconnected("no console".into())),
		});
	});
	let vpk = window.vpk("DEMO00001", "09.99");
	// Nobody can see yet that it is installed already, so this one gets a row.
	window.harness.state_mut().open_tab(Tab::Transfers);
	window.harness.state_mut().receive(vec![vpk.clone()], None);
	window.wait_for(text::NOT_CONNECTED);
	there.store(true, Ordering::Relaxed);
	window.connected();
	window.click(text::TRY_AGAIN);
	window.wait_for("DEMO00001 is installed already");
	window.fail_to_copy("ux0:app/DEMO00001");
	window.click(text::REPLACE_NOW);
	window.says("is not complete");

	window.harness.state_mut().message.text.clear();
	window.harness.state_mut().receive(vec![vpk.clone()], None);
	window.says("is not complete");
	assert!(window.harness.state().questions.is_empty());
	assert_eq!(window.version("DEMO00001"), "01.02");

	window.harness.run_steps(2);
	window.click(text::CLEAR);
	window.harness.state_mut().receive(vec![vpk], None);
	window.click(text::REPLACE_NOW);
	window.says("was installed");
	assert_eq!(window.version("DEMO00001"), "09.99");
}

/// The dialog for the folder can stay open while the window takes clicks.
#[test]
fn nothing_goes_while_the_folder_for_its_copy_is_chosen() {
	let mut window = Window::at("playing", "ux0:app");
	window.choose("DEMO00001");
	window.click(text::COPY_OUT);
	let copy = window.dialog();
	window.key(Key::Delete);
	window.says(&text::copy_opens());
	window.harness.state_mut().message.text.clear();
	window.harness.state_mut().open_tab(Tab::Apps);
	window.click("Harbour, DEMO00001, version 01.02");
	window.click(text::REMOVE);
	window.says(&text::copy_opens());
	assert!(window.harness.state().questions.is_empty());
	// It closes after the connection is another one.
	window.tell(Event::About(0, Box::new(Event::Target(copy, None))));
	window.click(text::REMOVE);
	window.wait_for("DEMO00001 is ended and deleted");
}

/// The program behind a dialog can end, and then no answer comes.
#[test]
fn a_dialog_that_never_answers_holds_nothing_for_good() {
	let mut window = Window::at("playing", "ux0:data/marbles");
	let to = window.dir.path().join("out");
	fs::create_dir(&to).unwrap();
	let late = |window: &mut Window, copy| {
		window.harness.state_mut().message.text.clear();
		window.tell(Event::Target(copy, Some(to.clone())));
		assert_eq!(window.message(), text::DIALOG_ENDED);
		assert!(!window.harness.state().transfers.unfinished() && fs::read_dir(&to).unwrap().next().is_none());
	};
	window.choose("scores.bin");
	window.click(text::COPY_OUT);
	let lost = window.dialog();
	window.harness.state_mut().open_tab(Tab::Transfers);
	window.harness.run_steps(2);
	window.click(text::CLEAR);
	window.harness.run_steps(2);
	assert!(!window.on(text::CLEAR));
	late(&mut window, lost);
	window.open("ux0:data/marbles");
	window.choose("scores.bin");
	window.key(Key::Delete);
	window.wait_for("Delete scores.bin?");
	window.click(text::CANCEL);

	// Another one for the same file takes the place of the first. The first one answers after all.
	window.click(text::COPY_OUT);
	let old = window.dialog();
	window.click(text::COPY_OUT);
	let new = window.dialog();
	late(&mut window, old);
	window.key(Key::Delete);
	window.says(&text::copy_opens());
	window.tell(Event::Target(new, Some(to.clone())));
	window.says("scores.bin was copied to");
	window.key(Key::Delete);
	window.wait_for("Delete scores.bin?");
}

/// What was there already is no copy of the file on the console.
#[test]
fn a_copy_that_left_files_is_not_whole() {
	let mut window = Window::at("playing", "ux0:data/marbles");
	let to = window.dir.path().join("out");
	fs::create_dir(&to).unwrap();
	fs::write(to.join("settings.ini"), "a copy of last year").unwrap();
	window.fail_to_copy("ux0:data/marbles");
	window.press(Modifiers::COMMAND, Key::A);
	window.copy_to(&to);
	window.wait_for("Replace settings.ini?");
	window.click(text::SKIP);
	window.says("scores.bin was copied to");
	window.harness.state_mut().message.text.clear();
	window.choose("settings.ini");
	window.key(Key::Delete);
	window.says("is not complete");
	assert!(window.harness.state().questions.is_empty());
	// The other one is on this computer now.
	window.choose("scores.bin");
	window.key(Key::Delete);
	window.wait_for("Delete scores.bin?");
	window.click(text::CANCEL);

	// The first copy of an application is the one that left files.
	let backup = window.dir.path().join("backup");
	fs::create_dir_all(backup.join("DEMO00001")).unwrap();
	fs::write(backup.join("DEMO00001/slot1.dat"), "a save of last year").unwrap();
	window.open("ux0:user/00/savedata");
	window.choose("DEMO00001");
	window.copy_to(&backup);
	window.wait_for("Replace slot1.dat?");
	window.click(text::SKIP);
	window.says("not replaced");
	let remove = |window: &mut Window| {
		window.harness.state_mut().open_tab(Tab::Apps);
		window.click("Harbour, DEMO00001, version 01.02");
		window.click(text::REMOVE);
	};
	remove(&mut window);
	window.says("did not replace all files");
	assert!(window.harness.state().questions.is_empty());
	// A later copy of everything settles it.
	let whole = window.dir.path().join("whole");
	fs::create_dir(&whole).unwrap();
	window.open("ux0:user/00/savedata");
	window.choose("DEMO00001");
	window.copy_to(&whole);
	window.says("DEMO00001 was copied to");
	remove(&mut window);
	window.wait_for("DEMO00001 is ended and deleted");
}

/// Under another name nothing would hold it any more.
#[test]
fn a_file_keeps_its_name_until_its_copy_is_whole() {
	let mut window = Window::at("playing", "ux0:data/marbles");
	window.choose("scores.bin");
	window.key(Key::F2);
	window.harness.step();
	window.write("best");
	window.fail_to_copy("ux0:data/marbles/scores.bin");
	window.key(Key::Enter);
	window.says("is not complete");
	assert!(window.files().rename.is_none());
	window.harness.state_mut().message.text.clear();
	window.key(Key::F2);
	window.says("is not complete");
	assert!(window.files().rename.is_none());
	window.idle();
	assert!(window.read_file("ux0:data/marbles/scores.bin").is_some());
	assert!(window.read_file("ux0:data/marbles/best.bin").is_none());
}

#[test]
fn a_question_over_usb_says_what_the_app_cannot_see() {
	let mut window = Window::with("playing", |backend, vita| {
		backend.connect = Box::new(move |_, _| Ok(Box::new(untimed(&vita, |_, _| Ok(())))));
	});
	window.open("ux0:data/marbles");
	window.choose("scores.bin");
	window.key(Key::Delete);
	window.wait_for("go from the Vita");
	assert!(window.shows(text::UNTIMED));
	window.click(text::CANCEL);
	let file = window.dir.path().join("scores.bin");
	fs::write(&file, "from here").unwrap();
	window.tell(Event::Picked(vec![file], Some(p("ux0:data/marbles"))));
	window.wait_for("Replace scores.bin?");
	assert!(window.shows(text::UNTIMED));
	window.click(text::CANCEL);
	window.harness.state_mut().open_tab(Tab::Transfers);
	window.harness.run_steps(2);
	window.click(text::TRY_AGAIN);
	window.wait_for("scores.bin exists on the Vita already.");
	assert!(window.harness.state().questions.is_empty() && window.shows(text::UNTIMED));
}

#[test]
fn a_file_that_changes_during_the_copy_is_no_copy() {
	let mut vita = None;
	let mut window = Window::with("playing", |backend, state| {
		vita = Some(state.clone());
		backend.connect = Box::new(move |_, _| {
			let console = state.clone();
			Ok(Box::new(moody(&state, move |request, path| {
				if request == "get" && path.ends_with("scores.bin") {
					let _ = console.lock().write(path, vec![7; 3000]);
				}
				Ok(())
			})))
		});
	});
	window.open("ux0:data/marbles");
	let to = window.dir.path().join("out");
	fs::create_dir(&to).unwrap();
	window.choose("scores.bin");
	window.copy_to(&to);
	window.says("changes while it is copied");
	assert_eq!(fs::read_dir(&to).unwrap().count(), 0, "a part of it stays");
}

#[test]
fn a_file_opens_as_a_copy_that_cannot_be_changed() {
	let opened = Arc::new(Mutex::new(Vec::new()));
	let (log, finds) = (opened.clone(), Arc::new(AtomicBool::new(true)));
	let found = finds.clone();
	let mut window = Window::with("playing", |backend, _| {
		backend.open = Arc::new(move |file| {
			log.lock().unwrap().push(file.to_owned());
			found.load(Ordering::Relaxed)
		});
	});
	window.open("ux0:picture/Holiday");
	window.choose("Coast.jpg");
	window.key(Key::Enter);
	window.says("Nothing goes back to the Vita.");
	window.until("it opens", |_| !opened.lock().unwrap().is_empty());
	let file = opened.lock().unwrap()[0].clone();
	assert!(file.starts_with(window.dir.path().join("copies")) && file.ends_with("Coast.jpg"));
	assert_eq!(fs::read(&file).unwrap(), PHOTO);
	assert!(fs::metadata(&file).unwrap().permissions().readonly());
	finds.store(false, Ordering::Relaxed);
	window.key(Key::Enter);
	window.says("no program that opens Coast.jpg");
	// What can be a program does not open.
	window.open("ux0:app/DEMO00001");
	window.choose("eboot.bin");
	window.key(Key::Enter);
	window.says(text::NOT_OPENED);
	assert_eq!(opened.lock().unwrap().len(), 2);
}

#[test]
fn sends_into_the_open_folder_and_into_the_one_under_the_pointer() {
	let mut window = Window::at("playing", "ux0:data");
	window.click(text::SEND_FILES);
	let Some(Pick::Files(Some(to))) = window.harness.state_mut().transfers.picked() else {
		panic!("no dialog for the files");
	};
	assert_eq!(to.as_str(), "ux0:data");
	let file = window.dir.path().join("map.txt");
	fs::write(&file, "a map").unwrap();
	window.tell(Event::Picked(vec![file.clone()], Some(to.clone())));
	window.until("the list has it", |w| w.shown().contains(&"map.txt".to_owned()));
	assert_eq!(window.read_file("ux0:data/map.txt").unwrap(), b"a map");
	fs::write(&file, "another map").unwrap();
	window.tell(Event::Picked(vec![file], Some(to)));
	window.wait_for("Replace map.txt?");
	window.click(text::CANCEL);
	window.says("cancelled");
	assert_eq!(window.read_file("ux0:data/map.txt").unwrap(), b"a map");

	let folder = pos(&window, "marbles, Folder");
	window.drop_at("in.txt", Some(folder));
	window.until("it is in the folder", |w| {
		w.read_file("ux0:data/marbles/in.txt").is_some()
	});
	window.drop_at("beside.txt", Some(Pos2::new(500.0, 560.0)));
	window.until("it is beside it", |w| w.read_file("ux0:data/beside.txt").is_some());
	window.drop_at("nowhere.vpk", None);
	window.until("a package is a file here", |w| {
		w.read_file("ux0:data/nowhere.vpk").is_some()
	});
	assert!(window.read_file("ux0:data/from_pc/in.txt").is_none());
	// One drop can come in parts.
	window.drop_file("one.txt", b"1");
	window.drop_at("two.txt", Some(folder));
	window.until("both are in the folder", |w| {
		["one.txt", "two.txt"]
			.iter()
			.all(|name| w.read_file(&format!("ux0:data/marbles/{name}")).is_some())
	});
}

#[test]
fn a_full_card_is_said_and_leaves_nothing() {
	let mut window = Window::at("playing", "ux0:data/marbles");
	window.vita.lock().free = 100;
	let file = window.dir.path().join("large.bin");
	fs::write(&file, vec![1; 100_000]).unwrap();
	window.tell(Event::Picked(vec![file], Some(p("ux0:data/marbles"))));
	window.says("large.bin:");
	assert!(
		window.message().contains("card of the Vita is full"),
		"{}",
		window.message()
	);
	window.listed();
	assert_eq!(window.shown(), ["scores.bin", "settings.ini"]);
	window.click(text::NEW_FOLDER);
	window.harness.step();
}

#[test]
fn installs_a_package_that_is_on_the_console() {
	let mut window = Window::at("playing", "ux0:data/packages");
	window.choose("Harbour 1.10.vpk");
	window.wait_for("01.10");
	window.click(text::INSTALL_HERE);
	window.wait_for("Install Harbour?");
	assert_eq!(window.version("DEMO00001"), "01.02");
	window.click(text::REPLACE_NOW);
	window.says("Harbour was installed.");
	assert_eq!(window.version("DEMO00001"), "01.10");
	let copies = || {
		fs::read_dir(window.dir.path().join("copies"))
			.into_iter()
			.flatten()
			.count()
	};
	assert_eq!(copies(), 0, "the copy stays");
	window.choose("Broken.vpk");
	window.harness.state_mut().act(Do::Install);
	window.says("Broken.vpk cannot be installed.");
}

#[test]
fn pins_a_folder_and_keeps_it() {
	let mut window = Window::at("playing", "ux0:data");
	window.harness.get_by_label("marbles, Folder").click_secondary();
	window.harness.step();
	window.menu(text::PIN);
	let file = window.dir.path().join("settings/files");
	assert!(fs::read_to_string(&file).unwrap().contains("ux0:data/marbles"));
	window.harness.get_all_by_label("marbles").next().unwrap().click();
	window.wait_for("scores.bin, File");
	window.click(text::MORE);
	window.menu(text::UNPIN);
	assert!(!fs::read_to_string(&file).unwrap().contains("marbles"));
}

#[test]
fn counts_a_folder_when_asked() {
	let mut window = Window::at("playing", "ux0:data");
	window.choose("levels");
	window.click(text::COUNT);
	window.wait_for("levels: 5\u{A0}000 files in 1 folder");
}

#[test]
fn a_count_ends_when_nobody_waits_for_it() {
	const FOLDERS: usize = 150;
	let lists = Arc::new(AtomicUsize::new(0));
	let count = lists.clone();
	let mut window = Window::with("playing", |backend, vita| {
		{
			let mut console = vita.lock();
			console.mkdir("ux0:data/deep").unwrap();
			(0..FOLDERS).for_each(|n| console.mkdir(&format!("ux0:data/deep/{n}")).unwrap());
		}
		backend.connect = Box::new(move |_, _| {
			let count = count.clone();
			Ok(Box::new(moody(&vita, move |request, path| {
				if request == "list" && path.starts_with("ux0:data/deep/") {
					count.fetch_add(1, Ordering::Relaxed);
					thread::sleep(Duration::from_millis(20));
				}
				Ok(())
			})))
		});
	});
	type Leave = (&'static str, fn(&mut Window));
	let steps: [Leave; 3] = [
		("another folder", |w| w.harness.state_mut().go(p("ux0:music"))),
		("a reload", |w| w.key(Key::F5)),
		("a change", |w| {
			w.harness.state_mut().files_changed(&[p("ux0:data/new")])
		}),
	];
	for (what, leave) in steps {
		window.open("ux0:data");
		window.choose("deep");
		lists.store(0, Ordering::Relaxed);
		window.click(text::COUNT);
		window.until("it counts", |_| lists.load(Ordering::Relaxed) > 3);
		leave(&mut window);
		window.listed();
		assert!(window.files().count.is_none());
		// The next job comes after a count.
		let next = format!("ux0:music/after {what}");
		window.harness.state().console.send(Job::Folder(p(&next)));
		window.until("the job is done", |w| w.vita.lock().get(&next).is_ok());
		let lists = lists.load(Ordering::Relaxed);
		assert!(lists < FOLDERS / 2, "{what}: {lists}");
	}
}

#[test]
fn the_first_question_does_not_stop_the_count_of_the_second() {
	let mut window = Window::at("playing", "ux0:data");
	for name in ["marbles", "levels"] {
		window
			.harness
			.state_mut()
			.ask_to_delete(vec![p(&format!("ux0:data/{name}"))]);
	}
	window.wait_for("2 files in 1 folder");
	window.click(text::CANCEL);
	window.wait_for("Delete levels?");
	window.wait_for("5\u{A0}000 files in 1 folder");
	window.click(text::CANCEL);
	window.until("no question", |w| w.harness.state().questions.is_empty());
}

#[test]
fn the_menu_opens_by_the_keyboard() {
	let mut window = Window::at("playing", "ux0:data");
	window.choose("notes");
	window.press(Modifiers::SHIFT, Key::F10);
	window.menu(text::COPY_PATH);
	assert_eq!(window.message(), "Copied.");
	window.press(NONE, Key::Menu);
	window.wait_for(text::COPY_PATH);
	window.key(Key::Escape);
	window.harness.step();
	assert!(!window.shows(text::COPY_PATH));
	assert_eq!(window.chosen(), ["notes"], "Escape was only for the menu");
	// The keyboard is in the list again. Enter in the menu closes it too.
	window.harness.step();
	window.press(Modifiers::SHIFT, Key::F10);
	window.wait_for(text::COPY_PATH);
	window.key(Key::ArrowDown);
	window.key(Key::Enter);
	window.listed();
	assert_eq!(window.files().path(), "ux0:data/notes");
	assert!(!window.files().menu_open && !window.shows(text::COPY_PATH));
}

#[test]
fn a_console_that_goes_away_leaves_a_sentence() {
	let gone = Arc::new(AtomicBool::new(false));
	let away = gone.clone();
	let mut window = Window::with("playing", |backend, vita| {
		backend.connect = Box::new(move |_, _| {
			if away.load(Ordering::Relaxed) {
				return Err(Error::Disconnected("no console".into()));
			}
			let away = away.clone();
			Ok(Box::new(moody(&vita, move |_, _| match away.load(Ordering::Relaxed) {
				true => Err(Error::Disconnected("the cable".into())),
				false => Ok(()),
			})))
		});
	});
	window.open("ux0:data/marbles");
	window.choose("scores.bin");
	window.key(Key::F2);
	window.harness.step();
	window.write("best");
	gone.store(true, Ordering::Relaxed);
	window.key(Key::Enter);
	window.wait_for(text::FILES_OFFLINE);
	assert!(window.files().folder.is_none() && window.files().rename.is_none());
	gone.store(false, Ordering::Relaxed);
	window.until("it is back", |w| w.files().folder.is_some());
	assert_eq!(window.files().path(), "ux0:data/marbles");
	assert_eq!(window.shown(), ["scores.bin", "settings.ini"]);
}

/// A change of capitals is two renames. When the cable goes between them, only the driver knows the name.
#[test]
fn a_lost_console_tells_the_name_that_a_folder_has_now() {
	let mut window = Window::moody("ux0:data", |request, path| match (request, path) {
		("rename", "ux0:data/marbles") => {
			let note = "the cable; if ux0:data/Marbles is missing now, its old copy is ux0:data/marbles.vita-old";
			Err(Error::Disconnected(note.into()))
		}
		_ => Ok(()),
	});
	window.choose("marbles");
	window.key(Key::F2);
	window.harness.step();
	window.press(Modifiers::COMMAND, Key::A);
	window.write("Marbles");
	window.key(Key::Enter);
	window.says("its old copy is ux0:data/marbles.vita-old");
	assert!(window.message().contains("The connection to the Vita broke."));
}

#[test]
fn a_folder_that_was_deleted_meanwhile() {
	let mut window = Window::at("playing", "ux0:data");
	{
		let mut vita = window.vita.lock();
		for file in ["scores.bin", "settings.ini"] {
			vita.remove(&format!("ux0:data/marbles/{file}")).unwrap();
		}
		vita.remove("ux0:data/marbles").unwrap();
	}
	window.choose("marbles");
	window.key(Key::Delete);
	window.wait_for("cannot be counted");
	assert!(!window.shows("cannot be undone"));
	window.click(text::CANCEL);
	window.harness.step();
	window.harness.step();
	window.key(Key::Enter);
	window.wait_for("The Vita has no folder ux0:data/marbles.");
	window.press(Modifiers::ALT, Key::ArrowUp);
	window.until("the list is new", |w| {
		w.files().folder.is_some() && !w.shown().contains(&"marbles".to_owned())
	});
}

#[test]
fn a_busy_console_is_asked_again() {
	let busy = Arc::new(AtomicBool::new(true));
	let now = busy.clone();
	let mut window = Window::moody("ux0:data/marbles", move |request, path| {
		match request == "list" && path.contains("marbles") && now.load(Ordering::Relaxed) {
			true => Err(Error::Busy("another program".into())),
			false => Ok(()),
		}
	});
	window.wait_for(text::OTHER_PROGRAM);
	busy.store(false, Ordering::Relaxed);
	window.wait_for("scores.bin, File");
}

#[test]
fn a_failed_listing_can_be_tried_again() {
	let broken = Arc::new(AtomicBool::new(true));
	let now = broken.clone();
	let mut window = Window::moody("ux0:data/marbles", move |request, path| {
		match request == "list" && path.contains("marbles") && now.load(Ordering::Relaxed) {
			true => Err(Error::Refused("0x80010005".into())),
			false => Ok(()),
		}
	});
	window.wait_for(text::NOT_READ);
	broken.store(false, Ordering::Relaxed);
	window.click(text::TRY_AGAIN);
	window.wait_for("scores.bin, File");
}

#[test]
fn a_transfer_shows_why_the_folder_waits() {
	let mut window = Window::at("playing", "ux0:data");
	let file = window.dir.path().join("big.bin");
	fs::write(&file, vec![0; 64 << 20]).unwrap();
	window.tell(Event::Picked(vec![file], Some(p("ux0:data"))));
	window.wait_for("Buttons are paused while big.bin is sent.");
	window.choose("notes");
	window.key(Key::Enter);
	// The console thread lists between two pieces, or the window says what it waits for.
	window.until("the folder or the reason", |w| {
		w.shows("next time.txt") || w.shows(text::READS_LATER)
	});
	window.harness.state().transfers.cancel_all();
	window.wait_for("next time.txt, Text");
}

#[test]
fn a_file_that_was_not_read_is_tried_again_and_then_says_so() {
	let (reads, works) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicBool::new(true)));
	let (count, now) = (reads.clone(), works.clone());
	let mut window = Window::moody("ux0:data/notes", move |request, path| {
		if request == "get" && path.contains("next time") {
			let first = count.fetch_add(1, Ordering::Relaxed) == 0;
			if first || !now.load(Ordering::Relaxed) {
				return Err(Error::Timeout("a lost answer".into()));
			}
		}
		Ok(())
	});
	window.choose("next time.txt");
	window.until("the text", |w| {
		!w.shows(text::READS_FILE) && reads.load(Ordering::Relaxed) == 2
	});
	assert!(!window.shows(text::FILE_NOT_READ));
	works.store(false, Ordering::Relaxed);
	window.key(Key::F5);
	window.listed();
	window
		.vita
		.lock()
		.write("ux0:data/notes/next time.txt", b"another text".to_vec())
		.unwrap();
	window.key(Key::F5);
	window.listed();
	window.wait_for(text::FILE_NOT_READ);
	assert!(!window.shows(text::READS_FILE));
}

/// A package in which every file is damaged: one finding for each.
fn damaged(files: usize) -> Vec<u8> {
	let mut out = Vec::new();
	let mut zip = rawzip::ZipArchiveWriter::new(&mut out);
	for i in 0..files {
		let (mut entry, config) = zip.new_file(format!("a{i}")).start().unwrap();
		let mut writer = config.wrap(&mut entry);
		std::io::Write::write_all(&mut writer, b"QZQZQ").unwrap();
		let (_, done) = writer.finish().unwrap();
		entry.finish(done).unwrap();
	}
	zip.finish().unwrap();
	for i in 0..out.len().saturating_sub(5) {
		if &out[i..i + 5] == b"QZQZQ" {
			out[i] = b'R';
		}
	}
	out
}

#[test]
fn a_package_with_very_many_findings_shows_the_first_ones() {
	let mut window = Window::with("playing", |_, vita| {
		let mut console = vita.lock();
		console.write("ux0:data/evil.vpk", damaged(3000)).unwrap();
	});
	window.open("ux0:data");
	window.choose("evil.vpk");
	window.wait_for("2\u{A0}902 more");
	let findings = window.texts().iter().filter(|text| text.contains("damaged")).count();
	assert!((90..110).contains(&findings), "{findings}");
	window.click(text::INSTALL_HERE);
	window.until("the question", |w| !w.harness.state().questions.is_empty());
	window.harness.step();
	assert_eq!(window.harness.query_all_by_label_contains("2\u{A0}902 more").count(), 2);
}

#[test]
fn a_transfer_shows_no_raw_name() {
	let held = Arc::new(AtomicBool::new(false));
	let hold = held.clone();
	let mut window = Window::moody("ux0:data/notes", move |request, path| {
		while request == "get" && path.contains("gnp") && hold.load(Ordering::Relaxed) {
			thread::sleep(Duration::from_millis(5));
		}
		Ok(())
	});
	let to = window.dir.path().join("out");
	fs::create_dir(&to).unwrap();
	window.choose("photo\u{202E}gnp.exe");
	window.until("the preview", |w| {
		w.files().preview_want().is_none_or(|want| w.files().seen.has(&want))
	});
	held.store(true, Ordering::Relaxed);
	window.copy_to(&to);
	window.harness.state_mut().open_tab(Tab::Transfers);
	window.wait_for("4 kB: ux0:data/notes/photo\u{FFFD}gnp.exe");
	let raw = |w: &Window| w.texts().iter().any(|text| text.contains('\u{202E}'));
	assert!(!raw(&window));
	held.store(false, Ordering::Relaxed);
	window.says(" copied to ");

	// A file of this computer, in its row, in the question and in the message.
	let file = window.dir.path().join("photo\u{202E}gnp.exe");
	fs::write(&file, "one").unwrap();
	for _ in 0..2 {
		window.tell(Event::Picked(vec![file.clone()], Some(p("ux0:data"))));
	}
	window.says("exists on the Vita already");
	window.harness.step();
	assert!(!raw(&window) && !window.message().contains('\u{202E}'));
}

#[test]
fn hard_names_are_data() {
	let mut window = Window::at("playing", "ux0:data/notes");
	assert!(window.shows("photo\u{FFFD}gnp.exe"));
	assert!(!window.texts().iter().any(|text| text.contains('\u{202E}')));
	let longest = window.shown().into_iter().find(|name| name.len() == 255).unwrap();
	window.choose(&longest);
	window.wait_for("Next time");
	window.choose("what?.txt");
	window.wait_for(text::ONLY_THE_VITA);
	assert!(!window.on(text::COPY_OUT) && !window.on(text::DELETE));
	window.choose("empty.txt");
	window.wait_for(text::EMPTY_FILE);
}

#[test]
fn every_size_of_the_window_works() {
	let mut window = Window::at("playing", "ux0:data");
	for size in [[480.0, 360.0], [700.0, 500.0], [1600.0, 1000.0]] {
		window.harness.set_size(size.into());
		window.harness.step();
		window.harness.step();
		window.choose("notes");
		window.wait_for("notes, Folder");
		assert_eq!(window.shows(text::COUNT), size[0] >= 900.0, "{size:?}");
		window.click(text::MORE);
		for name in [text::COPY_OUT, text::DELETE, text::RENAME, text::COPY_PATH] {
			window.wait_for(name);
		}
		window.key(Key::Escape);
		window.harness.step();
	}
}

#[test]
#[ignore = "prints how long a large folder takes; run it with --release --nocapture"]
fn times_of_a_large_folder() {
	let mut window = Window::moody("ux0:data", |_, _| Ok(()));
	let listing = {
		let mut vita = moody(&window.vita, |_, _| Ok(()));
		let start = Instant::now();
		vita_link::Vita::list(&mut vita, &p("ux0:data/levels")).unwrap();
		start.elapsed()
	};
	let start = Instant::now();
	window.harness.state_mut().go(p("ux0:data/levels"));
	while window.files().folder.is_none() {
		window.harness.step();
	}
	window.harness.step();
	println!("open: {:?}, of which the console {listing:?}", start.elapsed());
	let mut slowest = Duration::ZERO;
	let start = Instant::now();
	for _ in 0..500 {
		window.harness.input_mut().events.push(wheel(-3.0));
		let one = Instant::now();
		window.harness.step();
		let output = window.harness.output().clone();
		window.harness.ctx.tessellate(output.shapes, output.pixels_per_point);
		slowest = slowest.max(one.elapsed());
	}
	println!(
		"a pass of scrolling: {:?}, the slowest {slowest:?}",
		start.elapsed() / 500
	);
	for (name, key) in [("sort", None), ("filter", Some("9"))] {
		let start = Instant::now();
		match key {
			None => window.click("Sort by Size"),
			Some(text) => window.write(text),
		}
		window.harness.step();
		println!("{name}: {:?}", start.elapsed());
	}
	assert_eq!(window.files().filter, "9");
}
