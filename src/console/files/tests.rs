use std::io::Read;
use std::time::Duration;

use vita_link::sim::{Memory, State};
use vita_link::{Cancel, Device, Entry, Link, Transport};

use super::*;
use crate::demo::{self, PHOTO};

/// A simulated console where something happens before a request: `hook` gets its name and its path.
pub struct Moody<F> {
	inner: Memory,
	hook: F,
}

pub type Happens = Result<(), Error>;

impl<F: FnMut(&str, &str) -> Happens + Send> Transport for Moody<F> {
	fn link(&self) -> Link {
		self.inner.link()
	}

	fn address(&self) -> String {
		self.inner.address()
	}

	fn max_command(&self) -> usize {
		self.inner.max_command()
	}

	fn list(&mut self, path: &str) -> Result<Vec<Entry>, Error> {
		(self.hook)("list", path)?;
		self.inner.list(path)
	}

	fn stat(&mut self, path: &str) -> Result<Entry, Error> {
		(self.hook)("stat", path)?;
		self.inner.stat(path)
	}

	fn get(&mut self, path: &str, offset: u64, len: u64, sink: &mut dyn Write) -> Result<u64, Error> {
		(self.hook)("get", path)?;
		self.inner.get(path, offset, len, sink)
	}

	fn put(&mut self, path: &str, size: u64, from: &mut dyn Read, sent: &mut dyn FnMut(u64)) -> Happens {
		(self.hook)("put", path)?;
		self.inner.put(path, size, from, sent)
	}

	fn mkdir(&mut self, path: &str) -> Happens {
		(self.hook)("mkdir", path)?;
		self.inner.mkdir(path)
	}

	fn remove(&mut self, path: &str) -> Happens {
		(self.hook)("remove", path)?;
		self.inner.remove(path)
	}

	fn rename(&mut self, from: &str, to: &str) -> Happens {
		(self.hook)("rename", from)?;
		self.inner.rename(from, to)
	}

	fn command(&mut self, line: &str, wait: Duration) -> Result<String, Error> {
		self.inner.command(line, wait)
	}

	fn set_cancel(&mut self, cancel: Option<Cancel>) {
		self.inner.set_cancel(cancel);
	}
}

fn p(path: &str) -> VitaPath {
	path.parse().unwrap()
}

/// A console with a few files.
fn console() -> State {
	let state = State::new();
	let mut c = state.lock();
	for folder in ["ux0:data/tree", "ux0:data/tree/sub", "ux0:data/tree/empty"] {
		c.mkdir(folder).unwrap();
	}
	for (file, data) in [
		("a.txt", "one"),
		("b.txt", "two two"),
		("sub/c.txt", "three"),
		("sub/work.bin", "licence"),
	] {
		c.write(&format!("ux0:data/tree/{file}"), data.into()).unwrap();
	}
	drop(c);
	state
}

pub fn moody<F: FnMut(&str, &str) -> Happens + Send + 'static>(state: &State, hook: F) -> Device<Moody<F>> {
	moody_on(Link::Usb, state, hook)
}

pub fn moody_on<F: FnMut(&str, &str) -> Happens + Send + 'static>(
	link: Link,
	state: &State,
	hook: F,
) -> Device<Moody<F>> {
	let mut inner = Memory::new(state.clone());
	inner.link = link;
	Device::new(Moody { inner, hook })
}

fn calm(state: &State) -> impl Vita + use<> {
	moody(state, |_, _| Ok(()))
}

fn download(from: &[&str], to: &Path) -> Download {
	Download {
		from: from.iter().map(|path| (p(path), p(path).name().to_owned())).collect(),
		to: to.to_owned(),
		replace: Vec::new(),
		only: false,
	}
}

fn get(vita: &mut dyn Vita, download: &Download) -> Result<Step, vita_formats::Error> {
	fetch(vita, download, &mut |_, _| {})
}

/// Everything in a folder of this computer, hidden files too.
fn local(folder: &Path) -> Vec<String> {
	let mut found = Vec::new();
	let mut left = vec![folder.to_owned()];
	while let Some(at) = left.pop() {
		for child in fs::read_dir(at).unwrap() {
			let path = child.unwrap().path();
			let name = path.strip_prefix(folder).unwrap().to_str().unwrap();
			found.push(name.replace('\\', "/"));
			if path.is_dir() && !path.is_symlink() {
				left.push(path);
			}
		}
	}
	found.sort();
	found
}

#[test]
fn copies_a_tree_and_leaves_licences_out() {
	let (state, dir) = (console(), tempfile::tempdir().unwrap());
	let mut seen = Vec::new();
	let want = download(&["ux0:data/tree"], dir.path());
	let step = fetch(&mut calm(&state), &want, &mut |_, p| seen.push((p.done, p.total))).unwrap();
	assert_eq!(step, Step::Done(text::left_out(1, &[])));
	let there = [
		"tree",
		"tree/a.txt",
		"tree/b.txt",
		"tree/empty",
		"tree/sub",
		"tree/sub/c.txt",
	];
	assert_eq!(local(dir.path()), there);
	assert_eq!(fs::read(dir.path().join("tree/sub/c.txt")).unwrap(), b"three");
	assert!(seen.is_sorted() && seen.iter().all(|(done, total)| done <= total));
}

#[test]
fn asks_before_it_replaces_a_file() {
	let (state, dir) = (console(), tempfile::tempdir().unwrap());
	let (a, b) = (dir.path().join("a.txt"), dir.path().join("b.txt"));
	fs::write(&b, "mine").unwrap();
	let mut want = download(&["ux0:data/tree/a.txt", "ux0:data/tree/b.txt"], dir.path());
	let there = vec![b.display().to_string()];
	assert_eq!(get(&mut calm(&state), &want).unwrap(), Step::Exists(there.clone()));
	assert!(!a.exists() && fs::read(&b).unwrap() == b"mine");

	// Another file came meanwhile: the answer was not about that one.
	want.replace = there;
	fs::write(&a, "mine too").unwrap();
	let Step::Exists(all) = get(&mut calm(&state), &want).unwrap() else {
		panic!("it did not ask")
	};
	assert_eq!(all.len(), 2);
	assert_eq!(fs::read(&b).unwrap(), b"mine");
	want.replace = all;
	assert_eq!(get(&mut calm(&state), &want).unwrap(), Step::Done(String::new()));
	assert_eq!(
		[fs::read(&a).unwrap(), fs::read(&b).unwrap()],
		[&b"one"[..], b"two two"]
	);
}

#[test]
fn a_file_that_comes_during_the_copy_is_not_replaced() {
	let (state, dir) = (console(), tempfile::tempdir().unwrap());
	let files = ["a.txt", "b.txt", "c.txt"].map(|name| dir.path().join(name));
	let read = || files.each_ref().map(|file| fs::read_to_string(file).unwrap());
	fs::write(&files[0], "mine").unwrap();
	let late = files[1].clone();
	let mut vita = moody(&state, move |what, path| {
		if what == "get" && path.ends_with("b.txt") {
			fs::write(&late, "mine too").unwrap();
		}
		Ok(())
	});
	let from = ["ux0:data/tree/a.txt", "ux0:data/tree/b.txt", "ux0:data/tree/sub/c.txt"];
	let mut want = download(&from, dir.path());
	want.replace = vec![files[0].display().to_string()];
	let came = vec![files[1].display().to_string()];
	assert_eq!(get(&mut vita, &want).unwrap(), Step::Came(came.clone()));
	assert_eq!(read(), ["one", "mine too", "three"]);
	assert_eq!(local(dir.path()).len(), 3, "a part of it stays");

	// The next answer is about this one only.
	fs::write(&files[0], "a day of work").unwrap();
	(want.replace, want.only) = (came, true);
	assert_eq!(get(&mut calm(&state), &want).unwrap(), done());
	assert_eq!(read(), ["a day of work", "two two", "three"]);
}

#[test]
fn two_files_with_one_name_are_not_copied() {
	let (state, dir) = (console(), tempfile::tempdir().unwrap());
	let mut want = download(&["ux0:data/tree/a.txt", "ux0:data/tree/b.txt"], dir.path());
	want.from[0].1 = "SAME.txt".into();
	want.from[1].1 = "same.txt".into();
	// Also when the user agreed to replace both.
	want.replace = ["SAME.txt", "same.txt"]
		.map(|name| dir.path().join(name).display().to_string())
		.to_vec();
	let why = get(&mut calm(&state), &want).unwrap_err().to_string();
	assert!(why.contains("Two of the files would have the name"), "{why}");
	assert!(local(dir.path()).is_empty());
}

#[test]
fn a_folder_is_no_file() {
	let (state, dir) = (console(), tempfile::tempdir().unwrap());
	fs::create_dir(dir.path().join("a.txt")).unwrap();
	let result = get(&mut calm(&state), &download(&["ux0:data/tree/a.txt"], dir.path()));
	assert!(result.unwrap_err().to_string().contains("not of the same kind"));
	fs::write(dir.path().join("tree"), "a file").unwrap();
	assert!(get(&mut calm(&state), &download(&["ux0:data/tree"], dir.path())).is_err());
}

#[cfg(unix)]
#[test]
fn nothing_is_written_through_a_link() {
	let (state, dir, other) = (console(), tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
	std::os::unix::fs::symlink(other.path(), dir.path().join("tree")).unwrap();
	assert!(get(&mut calm(&state), &download(&["ux0:data/tree"], dir.path())).is_err());
	assert!(local(other.path()).is_empty());

	// Deeper in the folder too, and before the first file is copied.
	fs::remove_file(dir.path().join("tree")).unwrap();
	fs::create_dir(dir.path().join("tree")).unwrap();
	std::os::unix::fs::symlink(other.path(), dir.path().join("tree/sub")).unwrap();
	let why = get(&mut calm(&state), &download(&["ux0:data/tree"], dir.path())).unwrap_err();
	assert!(why.to_string().contains("not of the same kind"), "{why}");
	assert_eq!(local(dir.path()), ["tree", "tree/sub"]);

	let target = other.path().join("precious");
	fs::write(&target, "mine").unwrap();
	std::os::unix::fs::symlink(&target, dir.path().join("a.txt")).unwrap();
	let mut want = download(&["ux0:data/tree/a.txt"], dir.path());
	let Step::Exists(there) = get(&mut calm(&state), &want).unwrap() else {
		panic!("it did not ask")
	};
	want.replace = there;
	get(&mut calm(&state), &want).unwrap();
	assert_eq!(fs::read(&target).unwrap(), b"mine");
	assert!(!dir.path().join("a.txt").is_symlink());
}

#[test]
fn a_file_that_changes_is_copied_whole_or_not_at_all() {
	// `times` writes of an application on the console, each during a copy.
	let copy = |mut times: usize| {
		let (state, dir) = (console(), tempfile::tempdir().unwrap());
		let c = state.clone();
		let mut vita = moody(&state, move |what, path| {
			if what == "get" && times > 0 {
				times -= 1;
				let _ = c.lock().write(path, vec![b'x'; 40 + times]);
			}
			Ok(())
		});
		let step = get(&mut vita, &download(&["ux0:data/tree/a.txt"], dir.path()));
		(step, local(dir.path()), fs::read(dir.path().join("a.txt")).ok())
	};
	let (step, _, data) = copy(1);
	assert_eq!((step.unwrap(), data), (Step::Done(String::new()), Some(vec![b'x'; 40])));
	let (step, files, _) = copy(9);
	assert!(step.unwrap_err().to_string().contains("changes while it is copied"));
	assert!(files.is_empty(), "{files:?}");
}

#[test]
fn a_lost_console_leaves_only_whole_files() {
	let (state, dir) = (console(), tempfile::tempdir().unwrap());
	let mut gets = 0;
	let mut vita = moody(&state, move |what, _| {
		gets += usize::from(what == "get");
		if gets == 2 {
			return Err(Error::Disconnected("the cable was pulled".into()));
		}
		Ok(())
	});
	let result = get(&mut vita, &download(&["ux0:data/tree"], dir.path()));
	assert!(matches!(result, Err(vita_formats::Error::Vita(Error::Disconnected(_)))));
	assert_eq!(local(dir.path()), ["tree", "tree/a.txt"]);
}

#[test]
fn one_bad_file_does_not_stop_the_others() {
	let (state, dir) = (console(), tempfile::tempdir().unwrap());
	let mut vita = moody(&state, |what, path| match (what, path) {
		("get", "ux0:data/tree/a.txt") => Err(Error::Refused("0x80010005".into())),
		_ => Ok(()),
	});
	let step = get(&mut vita, &download(&["ux0:data/tree"], dir.path())).unwrap();
	assert!(
		matches!(&step, Step::Failed(why) if why.starts_with("1 of 3 files were not copied.")),
		"{step:?}"
	);
	assert!(dir.path().join("tree/sub/c.txt").exists());
}

fn removal(state: &State, paths: &[&str]) -> Removal {
	let paths: Vec<_> = paths.iter().map(|path| p(path)).collect();
	let mut count = Count::new(1, paths.clone());
	while count.step(&mut calm(state)).unwrap() {}
	Removal {
		paths,
		tally: count.tally,
	}
}

fn remove(vita: &mut dyn Vita, removal: &Removal) -> Result<Step, vita_formats::Error> {
	delete(vita, removal, &mut |_, _| {})
}

fn has(state: &State, path: &str) -> bool {
	state.lock().get(path).is_ok()
}

#[test]
fn counts_and_deletes_a_tree() {
	let state = console();
	let what = removal(&state, &["ux0:data/tree"]);
	assert_eq!((what.tally.files, what.tally.folders, what.tally.bytes), (4, 3, 22));
	assert_eq!(remove(&mut calm(&state), &what).unwrap(), Step::Done(String::new()));
	assert!(!has(&state, "ux0:data/tree") && has(&state, "ux0:data"));
	assert_eq!(
		remove(&mut calm(&state), &what).unwrap(),
		Step::Done(text::GONE_ALREADY.into())
	);
}

fn done() -> Step {
	Step::Done(String::new())
}

#[test]
fn a_folder_that_cannot_be_listed_is_not_gone() {
	let state = console();
	let what = removal(&state, &["ux0:data/tree"]);
	// Over Wi-Fi every refusal of a path looks like this.
	let mut vita = moody(&state, |request, path| match (request, path) {
		("list", "ux0:data/tree/sub") => Err(Error::NotFound(path.into())),
		_ => Ok(()),
	});
	let result = remove(&mut vita, &what);
	assert!(
		matches!(&result, Err(vita_formats::Error::Vita(Error::NotFound(path))) if path.contains("sub")),
		"{result:?}"
	);
	assert!(has(&state, "ux0:data/tree/a.txt"));
}

#[test]
fn a_file_with_new_contents_is_not_what_the_user_saw() {
	let state = console();
	let what = removal(&state, &["ux0:data/tree"]);
	// The same name and the same size.
	state.lock().write("ux0:data/tree/a.txt", b"new".to_vec()).unwrap();
	assert!(matches!(remove(&mut calm(&state), &what).unwrap(), Step::Recount(_)));
	assert!(has(&state, "ux0:data/tree/a.txt"));
}

#[test]
fn a_name_that_only_the_vita_can_use_keeps_the_whole_tree() {
	let state = console();
	state.lock().write("ux0:data/tree/sub/what?.txt", vec![1]).unwrap();
	let what = removal(&state, &["ux0:data/tree"]);
	let why = remove(&mut calm(&state), &what).unwrap_err().to_string();
	assert!(why.contains("only the Vita can delete"), "{why}");
	for file in ["a.txt", "b.txt", "sub/c.txt", "sub/what?.txt"] {
		assert!(has(&state, &format!("ux0:data/tree/{file}")), "{file}");
	}
}

#[test]
fn deletes_only_what_the_user_saw() {
	let state = console();
	let what = removal(&state, &["ux0:data/tree"]);
	// The same number of files, but another one.
	state.lock().remove("ux0:data/tree/a.txt").unwrap();
	state.lock().write("ux0:data/tree/new", b"abc".to_vec()).unwrap();
	let Step::Recount(now) = remove(&mut calm(&state), &what).unwrap() else {
		panic!("it did not ask again")
	};
	assert_ne!(now, what.tally);
	assert!(has(&state, "ux0:data/tree/new") && has(&state, "ux0:data/tree/sub/c.txt"));
}

#[test]
fn nothing_goes_when_one_part_is_protected() {
	let state = console();
	state.lock().mkdir("ur0:data").unwrap();
	for what in [["ux0:data/tree", "ur0:tai"], ["ux0:data/tree", "ux0:"]] {
		let what = removal(&state, &what);
		let result = remove(&mut calm(&state), &what);
		assert!(
			matches!(result, Err(vita_formats::Error::Vita(Error::NotAllowed(_)))),
			"{result:?}"
		);
	}
	assert!(has(&state, "ux0:data/tree/a.txt") && has(&state, "ur0:tai/config.txt"));
}

#[test]
fn a_delete_that_stops_says_what_is_gone() {
	let state = console();
	state.lock().write("ux0:data/first", vec![1]).unwrap();
	let what = removal(&state, &["ux0:data/first", "ux0:data/tree"]);
	let stops = |why: fn() -> Error| {
		let mut left = 3;
		moody(&state, move |request, _| {
			if request == "remove" {
				left -= 1;
				if left == 0 {
					return Err(why());
				}
			}
			Ok(())
		})
	};
	let mut vita = stops(|| Error::Disconnected("the cable was pulled".into()));
	let Step::Failed(why) = remove(&mut vita, &what).unwrap() else {
		panic!("it did not fail")
	};
	assert!(
		why.starts_with("Deleted: first. Of tree, 1 of 7 entries are deleted"),
		"{why}"
	);
	assert!(why.contains(text::MAYBE_GONE), "{why}");
	assert!(!has(&state, "ux0:data/first") && has(&state, "ux0:data/tree/a.txt"));

	// The first one is refused: nothing is gone, and the reason alone says it.
	let what = removal(&state, &["ux0:data/tree"]);
	let mut vita = moody(&state, |request, _| match request {
		"remove" => Err(Error::Refused("0x80010010".into())),
		_ => Ok(()),
	});
	assert!(remove(&mut vita, &what).is_err());
	assert!(has(&state, "ux0:data/tree/a.txt"));
}

fn want(path: &str, data: &[u8], large: bool) -> Look {
	let want = Want {
		path: p(path),
		size: data.len() as u64,
		modified: None,
		large,
	};
	look(&want, data.to_vec())
}

#[test]
fn shows_pictures() {
	let small = want("ux0:picture/a.JPG", PHOTO, false);
	assert_eq!(small.picture.unwrap().resolution(), [160, 90]);
	let large = want("ux0:picture/a.jpg", PHOTO, true);
	assert_eq!(large.picture.unwrap().resolution(), [640, 362]);
	assert_eq!(large.facts, [(text::PIXELS, "960 x 544".to_owned())]);
	// A name does not tell what a file is.
	let icon = want("ux0:picture/a.jpg", &demo::icon(1), false);
	assert_eq!(icon.picture.unwrap().resolution(), [128, 128]);
}

#[test]
fn a_bad_picture_is_only_a_note() {
	let mut huge = demo::icon(1);
	// The width in the head, with the sum over it.
	huge[16..20].copy_from_slice(&0x7FFF_FFFF_u32.to_be_bytes());
	for data in [&PHOTO[..100], &huge, &demo::icon(1)[..90], b"\xFF\xD8\xFF", b"none"] {
		let seen = want("ux0:picture/a.png", data, true);
		assert!(
			seen.picture.is_none() && seen.note == text::NO_PICTURE,
			"{} bytes",
			data.len()
		);
	}
	assert_eq!(want("ux0:picture/a.png", b"", true).note, text::EMPTY_FILE);

	// Each side is allowed, and both together would take seconds and 70 MB.
	let mut huge = PHOTO.to_vec();
	let head = huge.windows(2).position(|w| w == [0xFF, 0xC0] || w == [0xFF, 0xC2]);
	let size = head.unwrap() + 5;
	huge[size..size + 2].copy_from_slice(&1465_u16.to_be_bytes());
	huge[size + 2..size + 4].copy_from_slice(&16_384_u16.to_be_bytes());
	let seen = want("ux0:picture/a.jpg", &huge, true);
	assert!(seen.picture.is_none() && seen.note == text::NO_PICTURE);
}

#[test]
fn a_decoder_that_panics_ends_only_its_look() {
	let seen = guard("a.png", || panic!("a fault of a decoder"));
	assert_eq!(seen.note, text::DAMAGED);
}

#[test]
fn a_smaller_picture_is_the_mean() {
	let pixels = [[255, 0, 0, 255], [0, 0, 255, 255], [9, 9, 9, 0], [255; 4]].concat();
	let small = shrink(&pixels, [4, 1], 2);
	assert_eq!(small.resolution(), [2, 1]);
	assert_eq!(small.pixels()[0], Color32::from_rgba_premultiplied(127, 0, 127, 255));
	assert_eq!(small.pixels()[1], Color32::from_rgba_premultiplied(127, 127, 127, 127));
}

#[test]
fn shows_the_start_of_a_text() {
	let seen = want("ux0:data/a.txt", "one\r\ntwo\t\u{202E}three".as_bytes(), true);
	assert_eq!(seen.text, "one\ntwo    \u{FFFD}three");
	// A letter that was cut in two.
	assert_eq!(
		want("ux0:data/readme", &"zażółć".as_bytes()[..4], true).text,
		"za\u{17c}"
	);
	// Not every file without a known name is a text.
	assert_eq!(want("ux0:data/x.bin", b"\0\x01\x02", true), Look::default());
	let config = want(
		"ur0:tai/config.txt",
		b"*KERNEL\nur0:tai/a.skprx\n*KERNEL\nur0:tai/a.skprx\n",
		true,
	);
	assert!(!config.findings.is_empty() && !config.text.is_empty());
	// Only the start of a long one is read, which would look cut off to the check.
	let long = "# ur0:tai/plugin.suprx\n".repeat(1000);
	let start = Want {
		path: p("ur0:tai/config.txt"),
		size: long.len() as u64,
		modified: None,
		large: true,
	};
	let seen = look(&start, long.as_bytes()[..TEXT as usize].to_vec());
	assert!(seen.more && seen.findings.is_empty(), "{:?}", seen.findings);
}

#[test]
fn tells_what_a_file_describes() {
	let sfo = demo::sfo(&[("APP_VER", "01.02"), ("TITLE", "Harbour"), ("TITLE_ID", "DEMO00001")]);
	let seen = want("ux0:app/DEMO00001/sce_sys/param.sfo", &sfo, true);
	let facts = [
		(text::NAME, "Harbour"),
		(text::TITLE_ID, "DEMO00001"),
		(text::VERSION, "01.02"),
	];
	assert_eq!(seen.facts, facts.map(|(name, value)| (name, value.to_owned())));
	for name in ["param.sfo", "a.vpk", "psp2core-1.psp2dmp"] {
		assert_eq!(want(&format!("ux0:data/{name}"), b"nothing", true).note, text::DAMAGED);
	}
}

#[test]
fn reads_only_what_a_look_needs() {
	assert_eq!(amount(Kind::Picture, 5000, false, "a.PNG"), Some(5000));
	assert_eq!(amount(Kind::Picture, PICTURE + 1, true, "a.png"), None);
	assert_eq!(amount(Kind::Picture, 5000, true, "a.gif"), None);
	assert_eq!(amount(Kind::Text, 1 << 40, true, "a.txt"), Some(TEXT));
	assert_eq!(amount(Kind::Text, 50, false, "a.txt"), None);
	assert_eq!(amount(Kind::Film, 50, true, "a.mp4"), None);
}
