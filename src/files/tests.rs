use super::*;

fn p(path: &str) -> VitaPath {
	path.parse().unwrap()
}

fn entry(name: &str, size: Option<u64>) -> Entry {
	Entry {
		name: name.to_owned(),
		is_dir: size.is_none(),
		size: size.unwrap_or_default(),
		modified: None,
	}
}

fn items(folder: &str, entries: &[(&str, Option<u64>)]) -> Vec<Item> {
	let folder = p(folder);
	entries
		.iter()
		.map(|(name, size)| Item::new(&folder, entry(name, *size)))
		.collect()
}

fn folder(path: &str, entries: &[(&str, Option<u64>)]) -> Folder {
	Folder::new(p(path), items(path, entries), Sort::default())
}

fn shown(folder: &Folder) -> Vec<&str> {
	folder.shown.iter().map(|i| folder.items[*i].name.as_str()).collect()
}

fn chosen(folder: &Folder) -> Vec<&str> {
	folder.chosen().map(|item| item.name.as_str()).collect()
}

#[test]
fn sorts_like_a_person() {
	let names = [
		("file10.txt", Some(1)),
		("File 2.txt", Some(5)),
		("file2.txt", Some(3)),
		("file002b", Some(9)),
		("Żaba", Some(1)),
		("日本", Some(1)),
		("99999999999999999999999999", Some(1)),
		("100000000000000000000000000", Some(1)),
		("zoo", None),
		("b", None),
	];
	let mut folder = folder("ux0:data", &names);
	assert_eq!(
		shown(&folder),
		[
			"b",
			"zoo",
			"99999999999999999999999999",
			"100000000000000000000000000",
			"File 2.txt",
			"file2.txt",
			"file002b",
			"file10.txt",
			"Żaba",
			"日本",
		]
	);
	let mut sort = Sort::default();
	sort.click(Column::Size);
	folder.sort(sort);
	assert_eq!((shown(&folder)[0], *shown(&folder).last().unwrap()), ("b", "file002b"));
	sort.click(Column::Size);
	folder.sort(sort);
	// Folders stay on top.
	assert_eq!(&shown(&folder)[..3], ["zoo", "b", "file002b"]);
	sort.click(Column::Name);
	assert!(!sort.down);
}

#[test]
fn an_order_is_an_order() {
	let names = [
		"", "0", "00", "1", "01", "a", "a0", "a00", "a1b", "a01b", "a1", "a10", "a9", "é", "1a", "a 1",
	];
	for a in names {
		for b in names {
			assert_eq!(natural(a, b), natural(b, a).reverse(), "{a:?} {b:?}");
			for c in names {
				if natural(a, b).is_le() && natural(b, c).is_le() {
					assert!(natural(a, c).is_le(), "{a:?} {b:?} {c:?}");
				}
			}
		}
	}
}

#[test]
fn chooses_like_a_file_manager() {
	let names = ["a", "b", "c", "d", "e"].map(|name| (name, Some(1)));
	let mut folder = folder("ux0:data", &names);
	folder.step(1, Pick::One);
	assert_eq!(chosen(&folder), ["a"]);
	folder.step(2, Pick::Range);
	assert_eq!(chosen(&folder), ["a", "b", "c"]);
	folder.step(-1, Pick::Range);
	assert_eq!(chosen(&folder), ["a", "b"]);
	folder.pick(4, Pick::Toggle);
	folder.pick(0, Pick::Toggle);
	assert_eq!(chosen(&folder), ["b", "e"]);
	folder.step(1, Pick::Move);
	assert_eq!((chosen(&folder), folder.position()), (vec!["b", "e"], Some(1)));
	folder.step(isize::MAX, Pick::One);
	assert_eq!(folder.single().unwrap().name, "e");
	folder.step(isize::MIN, Pick::One);
	assert_eq!(folder.single().unwrap().name, "a");
	folder.all();
	assert_eq!(folder.chosen().count(), 5);
	// Another order goes by what is on the window.
	folder.sort(Sort {
		by: Column::Name,
		down: true,
	});
	folder.pick(3, Pick::One);
	folder.pick(1, Pick::Range);
	assert_eq!(chosen(&folder), ["b", "c", "d"]);
	let mut empty = Folder::new(p("ux0:data"), Vec::new(), Sort::default());
	empty.step(1, Pick::One);
	empty.all();
	assert_eq!(empty.chosen().count(), 0);
}

#[test]
fn what_nobody_sees_is_not_chosen() {
	let names = [
		("one.txt", Some(1)),
		("two.txt", Some(1)),
		("PCSE00001", None),
		("ĄĘ", Some(1)),
	];
	let mut folder = folder("ux0:app", &names);
	folder.all();
	folder.filter("TWO");
	assert_eq!((shown(&folder), chosen(&folder)), (vec!["two.txt"], vec!["two.txt"]));
	folder.filter("");
	assert_eq!((folder.shown.len(), chosen(&folder)), (4, vec!["two.txt"]));
	folder.filter("ąę");
	assert_eq!(shown(&folder), ["ĄĘ"]);
	// The name of an application counts too, also when it comes later.
	folder.filter("night");
	assert!(folder.shown.is_empty());
	folder.title(&"PCSE00001".parse().unwrap(), "Night Train");
	assert_eq!(shown(&folder), ["PCSE00001"]);
	folder.all();
	folder.update(items("ux0:app", &names[..3]));
	assert_eq!(
		(shown(&folder), chosen(&folder)),
		(vec!["PCSE00001"], vec!["PCSE00001"])
	);
}

#[test]
fn a_new_listing_keeps_the_choice_by_name() {
	let mut folder = folder("ux0:data", &[("a", Some(1)), ("b", Some(1)), ("c", Some(1))]);
	folder.pick(0, Pick::One);
	folder.pick(2, Pick::Toggle);
	folder.update(items("ux0:data", &[("0", None), ("b", Some(1)), ("c", Some(2))]));
	assert_eq!(chosen(&folder), ["c"]);
	assert_eq!(folder.items[folder.cursor.unwrap()].name, "c");
	folder.update(items("ux0:data", &[("b", Some(1))]));
	assert_eq!((chosen(&folder), folder.cursor), (vec![], None));
}

#[test]
fn the_way_back() {
	let mut history = History::new(p("ux0:"));
	assert!(!history.back() && !history.forward());
	history.leave(Some("data"));
	history.go(p("ux0:data"));
	history.go(p("ux0:data/a/b"));
	assert!(history.back() && history.can_forward());
	assert_eq!(history.path(), &p("ux0:data"));
	assert!(history.back());
	assert_eq!((history.path(), history.name()), (&p("ux0:"), Some("data")));
	assert!(history.forward() && history.forward() && !history.forward());
	// On the way up, the folder that it came from is where the keyboard is.
	history.go(p("ux0:data"));
	assert_eq!(history.name(), Some("a"));
	history.go(p("ux0:"));
	assert_eq!(history.name(), Some("data"));
	history.go(p("ur0:tai"));
	assert_eq!((history.name(), history.can_forward()), (None, false));
	for n in 0..1_000 {
		history.go(p(&format!("ux0:data/{n}")));
	}
	assert!(history.visits.len() <= 200 && history.path() == &p("ux0:data/999"));
}

#[test]
fn knows_what_an_entry_is_and_what_may_be_done() {
	let of = |path: &str, is_dir| {
		let path = p(path);
		let entry = Entry {
			name: path.name().to_owned(),
			is_dir,
			size: 1,
			modified: None,
		};
		Item::new(&path.parent().unwrap(), entry)
	};
	for (path, is_dir, kind) in [
		("ux0:app/PCSE00001", true, Kind::Application),
		("ux0:app/pcse", true, Kind::Folder),
		("ux0:user/00/savedata/PCSE00001", true, Kind::Save),
		("ux0:data/PCSE00001", true, Kind::Folder),
		("ux0:app/PCSE00001/eboot.bin", false, Kind::Program),
		("ux0:picture/A.PNG", false, Kind::Picture),
		("ux0:data/game.vpk", false, Kind::Package),
		("ur0:tai/x.skprx", false, Kind::Plugin),
		("ux0:data/.vpk/x", false, Kind::Other),
		("ux0:data/psp2core-1-0x1-eboot.bin.psp2dmp", false, Kind::Dump),
	] {
		assert_eq!(of(path, is_dir).kind, kind, "{path}");
	}
	assert!(of("ux0:data/x", false).locked.is_none());
	let config = of("ur0:tai/config.txt", false);
	assert!(config.locked.as_deref().unwrap().contains("system file"));
	assert_eq!(config.unreadable(), None);
	for secret in [
		"ux0:license/app",
		"ux0:id.dat",
		"ux0:app/PCSE00001/sce_sys/package/work.bin",
	] {
		let item = of(secret, false);
		assert_eq!(item.unreadable(), Some(text::PRIVATE), "{secret}");
		assert_eq!(item.open_name(), Err(text::PRIVATE));
	}
	assert!(closed(&p("ur0:tai")).is_some() && closed(&p("ux0:data")).is_none());
	assert!(closed(&p("ux0:app")).is_none() && closed(&p("ux0:")).is_none());
	// Only what no program can be in goes to the system.
	for (name, copy) in [
		("a, b.png", Some("a_ b.png")),
		("list.txt", Some("list.txt")),
		("main.lua", Some("main.lua.txt")),
		("page.html", Some("page.html.txt")),
		("book.PDF", Some("book.PDF")),
		("setup.exe", None),
		("run.desktop", None),
		("README", None),
	] {
		assert_eq!(of(&format!("ux0:data/{name}"), false).open_name().ok().as_deref(), copy);
	}
}

#[test]
fn names_from_the_console_are_only_data() {
	let folder = p("ux0:data");
	let odd = Item::new(&folder, entry("a\u{202E}gnp.exe\n", Some(1)));
	assert_eq!(
		(odd.label.as_str(), odd.path.is_none()),
		("a\u{FFFD}gnp.exe\u{FFFD}", true)
	);
	assert_eq!(odd.unreadable(), Some(text::ONLY_THE_VITA));
	assert!(odd.locked.is_some());
	for name in ["", "..", "a/b", "a:b", "x ", &"ł".repeat(4_000)] {
		assert!(Item::new(&folder, entry(name, None)).path.is_none(), "{name}");
	}
}

#[test]
fn of_many_the_reason_that_counts() {
	let mut folder = folder("ux0:", &[("id.dat", Some(1)), ("data", None), ("free.txt", Some(1))]);
	assert_eq!((folder.why_no_change(), folder.why_no_copy()), (None, None));
	let at = |folder: &Folder, name: &str| folder.items.iter().position(|item| item.name == name).unwrap();
	folder.pick(at(&folder, "id.dat"), Pick::One);
	assert_eq!(folder.why_no_copy(), Some(text::PRIVATE));
	folder.pick(at(&folder, "free.txt"), Pick::Toggle);
	// The one that can be copied is, and nothing is deleted.
	assert_eq!(folder.why_no_copy(), None);
	assert!(folder.why_no_change().unwrap().contains("id.dat"));
}

#[test]
fn settings_survive_and_are_read_with_care() {
	let mut settings = Settings::default();
	settings.pin(&p("ux0:data/日本 2"));
	settings.pin(&p("ux0:data/b"));
	settings.pin(&p("ux0:data/b"));
	settings.set_tiles(Area::Pictures, false);
	settings.set_tiles(Area::Other, true);
	settings.preview = false;
	let dir = tempfile::tempdir().unwrap();
	let file = dir.path().join("new/files");
	settings.save(&file).unwrap();
	settings.save(&file).unwrap();
	assert_eq!(Settings::load(&file), settings);
	assert_eq!(fs::read_dir(file.parent().unwrap()).unwrap().count(), 1);
	assert_eq!(Settings::load(&dir.path().join("none")), Settings::default());
	let odd = Settings::parse("pin os0:kernel\npin ux0:a\npin ux0:a\ntiles moon\nwhat\n\npreview\n");
	assert_eq!((odd.pins, odd.tiles.len(), odd.preview), (vec![p("ux0:a")], 0, true));
}

#[test]
fn places_and_areas() {
	assert_eq!(Area::of(&p("ux0:PICTURE/SCREENSHOT")), Area::Pictures);
	assert_eq!(Area::of(&p("ux0:pictures")), Area::Other);
	assert_eq!(Area::of(&p("ux0:app")), Area::Applications);
	assert!(within(&p("ux0:data/a"), &p("ux0:")) && within(&p("ux0:data"), &p("ux0:DATA")));
	assert!(!within(&p("ux0:database"), &p("ux0:data")) && !within(&p("ur0:data"), &p("ux0:")));
}

#[test]
fn a_tally_knows_other_files_of_the_same_size() {
	let count = |files: &[(&str, u64)]| {
		let mut tally = Tally::default();
		for (path, size) in files {
			tally.add(&p(path), &entry("", Some(*size)));
		}
		tally
	};
	let tally = count(&[("ux0:a", 1), ("ux0:b", 2)]);
	assert_eq!(tally, count(&[("ux0:b", 2), ("ux0:a", 1)]));
	assert_eq!((tally.files, tally.bytes, tally.entries()), (2, 3, 2));
	for other in [[("ux0:a", 1), ("ux0:c", 2)], [("ux0:a", 2), ("ux0:b", 1)]] {
		assert_ne!(tally, count(&other));
	}
}

#[test]
fn the_cache_keeps_what_was_used_last() {
	let want = |name: &str, size| Want {
		path: p(&format!("ux0:data/{name}")),
		size,
		modified: None,
		large: false,
	};
	let mut cache = Cache::new(10_000);
	for n in 0..100 {
		cache.put(want(&n.to_string(), 1), n, 1_000);
		assert_eq!(cache.get(&want("0", 1)), Some(&0));
	}
	assert!(cache.bytes <= 10_000 && cache.kept.len() == 7);
	assert!(cache.has(&want("99", 1)) && !cache.has(&want("50", 1)) && !cache.has(&want("99", 2)));
	cache.put(want("99", 1), 5, 1_000);
	assert_eq!(
		cache.kept.values().map(|(_, bytes, _)| bytes).sum::<usize>(),
		cache.bytes
	);
	cache.forget(&p("ux0:data"));
	assert_eq!((cache.bytes, cache.kept.len()), (0, 0));
	// One that is larger than all the room is kept until the next one.
	cache.put(want("big", 1), 1, 1 << 20);
	assert!(cache.has(&want("big", 1)));
}

#[test]
fn copies_go_away_unless_somebody_changed_them() {
	let dir = tempfile::tempdir().unwrap();
	let mut copies = Copies::new(dir.path().join("open"));
	let [kept, gone, part] = [(); 3].map(|()| copies.folder().unwrap());
	let set = |file: PathBuf, readonly| {
		fs::write(&file, "x").unwrap();
		let mut open = fs::metadata(&file).unwrap().permissions();
		open.set_readonly(readonly);
		fs::set_permissions(&file, open).unwrap();
	};
	set(kept.join("changed.txt"), false);
	set(gone.join("film.mp4"), true);
	set(part.join(".vita-1-1.part"), false);
	#[cfg(unix)]
	{
		use std::os::unix::fs::PermissionsExt;
		let mode = fs::metadata(&copies.base).unwrap().permissions().mode();
		assert_eq!(mode & 0o777, 0o700);
	}
	copies.clean();
	assert!(kept.join("changed.txt").exists() && !gone.exists() && !part.exists());
}

#[test]
fn a_large_folder_is_quick() {
	let folder = p("ux0:data/large");
	let entries: Vec<_> = (0..5_000)
		.rev()
		.map(|n| entry(&format!("Picture {n} of many.png"), Some(n)))
		.collect();
	let start = std::time::Instant::now();
	let items = entries.into_iter().map(|entry| Item::new(&folder, entry)).collect();
	let made = start.elapsed();
	let mut open = Folder::new(folder, items, Sort::default());
	let sorted = start.elapsed();
	open.filter("77");
	eprintln!("made {made:?}, sorted {sorted:?}, filtered {:?}", start.elapsed());
	assert_eq!(open.items[open.shown[0]].name, "Picture 77 of many.png");
	// A debug build on a busy machine: ten times of what it should take.
	assert!(sorted.as_millis() < 1_500, "{sorted:?}");
}
