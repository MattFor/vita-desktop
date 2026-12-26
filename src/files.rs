//! What the Files tab knows without a window and without a console: names and their order, the kinds of files, the open
//! folder with what is chosen in it, the way back, and what may not be done with an entry.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::{fs, io};

use vita_link::path::{check_change, private};
use vita_link::{Access, Entry, Error, TitleId, VitaPath, ops};

use crate::text;

/// What an entry is, by its place and its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
	Folder,
	Application,
	Save,
	Picture,
	Text,
	Sound,
	Film,
	Package,
	Plugin,
	Program,
	Description,
	Dump,
	Other,
}

impl Kind {
	/// `path` is `None` when the name cannot be used.
	pub fn of(path: Option<&VitaPath>, name: &str, is_dir: bool) -> Self {
		if is_dir {
			let above = path.and_then(VitaPath::parent);
			let above = above.as_ref().map(|p| p.rest().to_ascii_lowercase());
			return match above.as_deref() {
				_ if name.parse::<TitleId>().is_err() => Self::Folder,
				Some("app") => Self::Application,
				Some("user/00/savedata") => Self::Save,
				_ => Self::Folder,
			};
		}
		let name = name.to_lowercase();
		if name == "eboot.bin" {
			return Self::Program;
		}
		match name.rsplit_once('.').map(|(_, end)| end) {
			Some("png" | "jpg" | "jpeg" | "bmp" | "gif" | "tif" | "tiff" | "webp") => Self::Picture,
			Some(
				"txt" | "log" | "md" | "ini" | "cfg" | "conf" | "json" | "xml" | "csv" | "yml" | "yaml" | "toml"
				| "lua" | "html" | "css" | "js" | "srt" | "m3u",
			) => Self::Text,
			Some("mp3" | "wav" | "ogg" | "opus" | "flac" | "m4a" | "aac" | "at9" | "at3") => Self::Sound,
			Some("mp4" | "mkv" | "avi" | "mov" | "webm" | "m4v") => Self::Film,
			Some("vpk") => Self::Package,
			Some("suprx" | "skprx") => Self::Plugin,
			Some("self" | "velf" | "elf") => Self::Program,
			Some("sfo") => Self::Description,
			Some("psp2dmp") => Self::Dump,
			_ => Self::Other,
		}
	}
}

/// An entry of the open folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
	/// As the console has it.
	pub name: String,
	/// The name as it is shown.
	pub label: String,
	/// `None` when only the console can use the name.
	pub path: Option<VitaPath>,
	pub kind: Kind,
	/// The application that it belongs to, by its name.
	pub id: Option<TitleId>,
	pub is_dir: bool,
	pub size: u64,
	pub modified: Option<i64>,
	/// Why it cannot be renamed or deleted.
	pub locked: Option<String>,
	/// It holds account or licence data.
	pub private: bool,
	pub chosen: bool,
	/// What sorting compares and the filter looks at.
	folded: String,
	/// The name of its application, for the filter.
	title: String,
}

impl Item {
	pub fn new(folder: &VitaPath, entry: Entry) -> Self {
		let path = folder.join(&entry.name).ok();
		let locked = match &path {
			None => Some(text::ONLY_THE_VITA.to_owned()),
			Some(path) => locked(path),
		};
		Self {
			kind: Kind::of(path.as_ref(), &entry.name, entry.is_dir),
			id: entry.name.parse().ok().filter(|_| entry.is_dir),
			label: text::name(&entry.name),
			folded: entry.name.to_lowercase(),
			private: path.as_ref().is_some_and(private),
			chosen: false,
			title: String::new(),
			is_dir: entry.is_dir,
			size: entry.size,
			modified: entry.modified,
			name: entry.name,
			locked,
			path,
		}
	}

	/// Why it cannot be copied or looked into.
	pub fn unreadable(&self) -> Option<&'static str> {
		match self.path {
			None => Some(text::ONLY_THE_VITA),
			Some(_) if self.private => Some(text::PRIVATE),
			Some(_) => None,
		}
	}

	/// The name for a copy of it that the system's program opens, or why it is not opened. Another file could be a
	/// program for this computer.
	pub fn open_name(&self) -> Result<String, &'static str> {
		if let Some(why) = self.unreadable() {
			return Err(why);
		}
		let name = self.name.to_lowercase();
		// Explorer takes a comma for the end of a name.
		let copy = ops::local_name(&self.name).replace(',', "_");
		match self.kind {
			Kind::Picture | Kind::Sound | Kind::Film => Ok(copy),
			_ if name.ends_with(".pdf") || name.ends_with(".txt") => Ok(copy),
			Kind::Text => Ok(copy + ".txt"),
			_ => Err(text::NOT_OPENED),
		}
	}
}

/// Why a path cannot be renamed or deleted.
pub fn locked(path: &VitaPath) -> Option<String> {
	let shell = VitaPath::parse("ux0:app/VITASHELL").is_ok_and(|shell| within(path, &shell));
	if shell {
		return Some(text::full_stop(text::VITASHELL_STAYS));
	}
	refused(path)
}

/// Why a path cannot be changed, in the words of the driver.
fn refused(path: &VitaPath) -> Option<String> {
	match check_change(path, Access::Normal) {
		Err(Error::NotAllowed(why)) => Some(text::sentence(&text::short(&why))),
		Err(e) => Some(text::error(&e)),
		Ok(()) => None,
	}
}

/// Why nothing can be put into a folder.
pub fn closed(folder: &VitaPath) -> Option<String> {
	// Any ordinary name will do.
	let inside = folder.join("a").ok()?;
	refused(&inside).map(|_| text::closed(folder.as_str()))
}

/// Order names as a person does: `file 2` before `file 10`. Both are in lower case.
fn natural(mut a: &str, mut b: &str) -> Ordering {
	let digits = |s: &str| s.len() - s.trim_start_matches(|c: char| c.is_ascii_digit()).len();
	loop {
		let (x, y) = (digits(a), digits(b));
		if x > 0 && y > 0 {
			let (m, n) = (a[..x].trim_start_matches('0'), b[..y].trim_start_matches('0'));
			let order = m.len().cmp(&n.len()).then_with(|| m.cmp(n));
			if order.is_ne() {
				return order;
			}
			(a, b) = (&a[x..], &b[y..]);
			continue;
		}
		match (a.chars().next(), b.chars().next()) {
			(Some(m), Some(n)) if m == n => (a, b) = (&a[m.len_utf8()..], &b[n.len_utf8()..]),
			(m, n) => return m.cmp(&n),
		}
	}
}

/// What a list is sorted by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Column {
	Name,
	Size,
	Kind,
	Changed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sort {
	pub by: Column,
	/// The last one first.
	pub down: bool,
}

impl Default for Sort {
	fn default() -> Self {
		Self {
			by: Column::Name,
			down: false,
		}
	}
}

impl Sort {
	/// A click on the head of a column.
	pub fn click(&mut self, by: Column) {
		*self = Self {
			by,
			down: self.by == by && !self.down,
		};
	}

	fn compare(self, a: &Item, b: &Item) -> Ordering {
		let name = || natural(&a.folded, &b.folded).then_with(|| a.name.cmp(&b.name));
		let order = match self.by {
			Column::Name => name(),
			Column::Size => a.size.cmp(&b.size).then_with(name),
			Column::Kind => a.kind.cmp(&b.kind).then_with(name),
			Column::Changed => a.modified.cmp(&b.modified).then_with(name),
		};
		// Folders stay first in both directions.
		let folders = b.is_dir.cmp(&a.is_dir);
		folders.then(if self.down { order.reverse() } else { order })
	}
}

/// How a click or an arrow changes what is chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
	/// Only this one.
	One,
	/// This one too, or no longer.
	Toggle,
	/// Everything from the last single one to this one.
	Range,
	/// Nothing changes, only the place of the keyboard.
	Move,
}

/// The open folder.
#[derive(Debug)]
pub struct Folder {
	pub path: VitaPath,
	pub items: Vec<Item>,
	/// The items that pass the filter, in order.
	pub shown: Vec<usize>,
	/// The item where the keyboard is.
	pub cursor: Option<usize>,
	/// Where a range starts.
	anchor: Option<usize>,
	filter: String,
	sort: Sort,
	/// The console told when the files were changed.
	pub dated: bool,
	/// There is a file, and not folders only.
	pub sized: bool,
	/// Why nothing can be put into it.
	pub closed: Option<String>,
}

impl Folder {
	pub fn new(path: VitaPath, items: Vec<Item>, sort: Sort) -> Self {
		let mut folder = Self {
			closed: closed(&path),
			path,
			dated: items.iter().any(|item| item.modified.is_some()),
			sized: items.iter().any(|item| !item.is_dir),
			items,
			shown: Vec::new(),
			cursor: None,
			anchor: None,
			filter: String::new(),
			sort,
		};
		folder.arrange();
		folder
	}

	/// A newer listing of the same folder. What is chosen stays so, by name.
	pub fn update(&mut self, items: Vec<Item>) {
		let old = std::mem::replace(&mut self.items, items);
		let at = |item: Option<usize>| item.and_then(|i| old.get(i)).map(|item| item.name.as_str());
		let (cursor, anchor) = (at(self.cursor), at(self.anchor));
		let known: HashMap<_, _> = old.iter().map(|item| (item.name.as_str(), item)).collect();
		(self.cursor, self.anchor) = (None, None);
		for (i, item) in self.items.iter_mut().enumerate() {
			let name = Some(item.name.as_str());
			if cursor == name {
				self.cursor = Some(i);
			}
			if anchor == name {
				self.anchor = Some(i);
			}
			if let Some(old) = known.get(item.name.as_str()) {
				item.chosen = old.chosen;
				item.title.clone_from(&old.title);
			}
		}
		self.dated = self.items.iter().any(|item| item.modified.is_some());
		self.sized = self.items.iter().any(|item| !item.is_dir);
		self.arrange();
	}

	fn arrange(&mut self) {
		let items = &mut self.items;
		let filter = &self.filter;
		self.shown = (0..items.len())
			.filter(|i| items[*i].folded.contains(filter) || items[*i].title.contains(filter))
			.collect();
		self.shown.sort_by(|a, b| self.sort.compare(&items[*a], &items[*b]));
		if self.shown.len() < items.len() {
			// Nothing may happen to an entry that nobody sees.
			for item in items.iter_mut() {
				item.chosen &= item.folded.contains(filter) || item.title.contains(filter);
			}
			let seen = |i: &usize| self.shown.contains(i);
			self.cursor = self.cursor.filter(seen);
			self.anchor = self.anchor.filter(seen);
		}
	}

	pub fn sort(&mut self, sort: Sort) {
		self.sort = sort;
		self.arrange();
	}

	/// Show only the entries whose name, or the name of their application, has this in it.
	pub fn filter(&mut self, text: &str) {
		let filter = text.to_lowercase();
		if filter != self.filter {
			self.filter = filter;
			self.arrange();
		}
	}

	pub fn filtered(&self) -> bool {
		!self.filter.is_empty()
	}

	/// The name of an application is known now.
	pub fn title(&mut self, id: &TitleId, title: &str) {
		let mut found = false;
		for item in self.items.iter_mut().filter(|item| item.id.as_ref() == Some(id)) {
			item.title = title.to_lowercase();
			found = true;
		}
		if found && self.filtered() {
			self.arrange();
		}
	}

	pub fn chosen(&self) -> impl Iterator<Item = &Item> + Clone {
		self.items.iter().filter(|item| item.chosen)
	}

	/// The chosen one, if there is exactly one.
	pub fn single(&self) -> Option<&Item> {
		let mut chosen = self.chosen();
		chosen.next().filter(|_| chosen.next().is_none())
	}

	/// The place of the keyboard among the shown items.
	pub fn position(&self) -> Option<usize> {
		let cursor = self.cursor?;
		self.shown.iter().position(|i| *i == cursor)
	}

	pub fn pick(&mut self, item: usize, how: Pick) {
		let place = |i: Option<usize>| i.and_then(|i| self.shown.iter().position(|s| *s == i));
		let Some(to) = place(Some(item)) else { return };
		match how {
			Pick::Move => {}
			Pick::Toggle => {
				self.items[item].chosen ^= true;
				self.anchor = Some(item);
			}
			Pick::One => {
				self.none();
				self.items[item].chosen = true;
				self.anchor = Some(item);
			}
			Pick::Range => {
				let from = place(self.anchor).unwrap_or(to);
				self.none();
				for i in &self.shown[from.min(to)..=from.max(to)] {
					self.items[*i].chosen = true;
				}
				self.anchor = Some(self.shown[from]);
			}
		}
		self.cursor = Some(item);
	}

	/// Move the keyboard by this many places; `isize::MAX` is the end, and `-isize::MAX` the start. From nowhere it
	/// goes to the first or the last one.
	pub fn step(&mut self, by: isize, how: Pick) {
		let Some(last) = self.shown.len().checked_sub(1) else {
			return;
		};
		let to = match self.position() {
			Some(at) => at.saturating_add_signed(by).min(last),
			None if by == isize::MAX || (by < 0 && by != -isize::MAX) => last,
			None => 0,
		};
		self.pick(self.shown[to], how);
	}

	pub fn all(&mut self) {
		for i in &self.shown {
			self.items[*i].chosen = true;
		}
	}

	pub fn none(&mut self) {
		for item in &mut self.items {
			item.chosen = false;
		}
	}

	/// Choose the entry with this name, as after it was created or renamed. `false` when it does not show.
	pub fn select(&mut self, name: &str) -> bool {
		let same = |i: &&usize| self.items[**i].folded == name.to_lowercase();
		let found = self.shown.iter().find(same).copied();
		if let Some(i) = found {
			self.pick(i, Pick::One);
		}
		found.is_some()
	}

	/// Why the chosen entries cannot be renamed or deleted.
	pub fn why_no_change(&self) -> Option<&str> {
		self.chosen().find_map(|item| item.locked.as_deref())
	}

	/// Why nothing that is chosen can be copied. Of many, the ones that can be are.
	pub fn why_no_copy(&self) -> Option<&'static str> {
		let mut whys = self.chosen().map(Item::unreadable);
		let first = whys.next()??;
		whys.all(|why| why.is_some()).then_some(first)
	}
}

/// The folders that were open, and the entry where the keyboard was in each.
#[derive(Debug)]
pub struct History {
	visits: Vec<(VitaPath, Option<String>)>,
	at: usize,
}

impl History {
	pub fn new(path: VitaPath) -> Self {
		Self {
			visits: vec![(path, None)],
			at: 0,
		}
	}

	pub fn path(&self) -> &VitaPath {
		&self.visits[self.at].0
	}

	/// The entry to go back to.
	pub fn name(&self) -> Option<&str> {
		self.visits[self.at].1.as_deref()
	}

	/// Remember where the keyboard is.
	pub fn leave(&mut self, name: Option<&str>) {
		self.visits[self.at].1 = name.map(str::to_owned);
	}

	/// Open a folder. What was ahead is forgotten.
	pub fn go(&mut self, path: VitaPath) {
		const MOST: usize = 200;
		if *self.path() == path {
			return;
		}
		// The way up starts at the folder that it came from.
		let below = self.path().as_str().strip_prefix(path.as_str());
		let below = below.and_then(|rest| rest.trim_start_matches('/').split('/').next());
		let name = below.filter(|name| !name.is_empty()).map(str::to_owned);
		self.visits.truncate(self.at + 1);
		if self.visits.len() == MOST {
			self.visits.remove(0);
		}
		self.visits.push((path, name));
		self.at = self.visits.len() - 1;
	}

	pub fn can_back(&self) -> bool {
		self.at > 0
	}

	pub fn can_forward(&self) -> bool {
		self.at + 1 < self.visits.len()
	}

	pub fn back(&mut self) -> bool {
		let can = self.can_back();
		self.at -= usize::from(can);
		can
	}

	pub fn forward(&mut self) -> bool {
		let can = self.can_forward();
		self.at += usize::from(can);
		can
	}
}

/// The kinds of folders that keep a view of their own. They are also the places that the console has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Area {
	Applications,
	Saves,
	Pictures,
	Music,
	Videos,
	Data,
	Plugins,
	Other,
}

impl Area {
	/// The places, with the word for the settings.
	pub const PLACES: [(Self, &str, &str); 7] = [
		(Self::Applications, "ux0:app", "applications"),
		(Self::Saves, "ux0:user/00/savedata", "saves"),
		(Self::Pictures, "ux0:picture", "pictures"),
		(Self::Music, "ux0:music", "music"),
		(Self::Videos, "ux0:video", "videos"),
		(Self::Data, "ux0:data", "data"),
		(Self::Plugins, "ur0:tai", "plugins"),
	];

	pub fn of(path: &VitaPath) -> Self {
		let path = path.as_str().to_lowercase();
		let inside = |place: &str| {
			path.strip_prefix(place)
				.is_some_and(|r| r.is_empty() || r.starts_with('/'))
		};
		let found = Self::PLACES.iter().find(|(_, place, _)| inside(place));
		found.map_or(Self::Other, |(area, ..)| *area)
	}

	fn word(self) -> &'static str {
		let found = Self::PLACES.iter().find(|(area, ..)| *area == self);
		found.map_or("other", |(_, _, word)| word)
	}
}

/// Write a file of settings as a whole.
pub fn write_new(file: &Path, text: &str) -> io::Result<()> {
	if let Some(folder) = file.parent() {
		fs::create_dir_all(folder)?;
	}
	// Another window of the app may write at the same time.
	let new = file.with_extension(format!("{}.new", std::process::id()));
	fs::write(&new, text)?;
	fs::rename(&new, file)
}

/// What the Files tab remembers for the next time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
	pub pins: Vec<VitaPath>,
	/// The areas that show tiles.
	tiles: Vec<Area>,
	pub preview: bool,
}

impl Default for Settings {
	fn default() -> Self {
		Self {
			pins: Vec::new(),
			tiles: vec![Area::Pictures],
			preview: true,
		}
	}
}

impl Settings {
	pub fn tiles(&self, area: Area) -> bool {
		self.tiles.contains(&area)
	}

	pub fn set_tiles(&mut self, area: Area, tiles: bool) {
		self.tiles.retain(|a| *a != area);
		if tiles {
			self.tiles.push(area);
		}
	}

	/// Pin a folder, or take the pin away.
	pub fn pin(&mut self, path: &VitaPath) {
		let before = self.pins.len();
		self.pins.retain(|pin| pin != path);
		if self.pins.len() == before {
			self.pins.push(path.clone());
		}
	}

	/// A line for each setting. A line that makes no sense is left out, for example one of a later version.
	pub fn parse(text: &str) -> Self {
		const PINS: usize = 100;
		let mut settings = Self {
			tiles: Vec::new(),
			..Self::default()
		};
		for line in text.lines() {
			match line.split_once(' ') {
				Some(("pin", path)) if settings.pins.len() < PINS => {
					settings
						.pins
						.extend(VitaPath::parse(path).ok().filter(|p| !settings.pins.contains(p)));
				}
				Some(("tiles", word)) => {
					let areas = Area::PLACES.iter().map(|(area, ..)| *area).chain([Area::Other]);
					settings.tiles.extend(areas.filter(|area| area.word() == word));
				}
				Some(("preview", word)) => settings.preview = word != "off",
				_ => {}
			}
		}
		settings
	}

	fn write(&self) -> String {
		let pins = self.pins.iter().map(|pin| format!("pin {pin}\n"));
		let tiles = self.tiles.iter().map(|area| format!("tiles {}\n", area.word()));
		let preview = format!("preview {}\n", if self.preview { "on" } else { "off" });
		pins.chain(tiles).chain([preview]).collect()
	}

	pub fn load(file: &Path) -> Self {
		fs::read_to_string(file).map_or_else(|_| Self::default(), |text| Self::parse(&text))
	}

	pub fn save(&self, file: &Path) -> io::Result<()> {
		write_new(file, &self.write())
	}
}

/// How much something is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Tally {
	pub files: usize,
	pub folders: usize,
	pub bytes: u64,
	/// The console did not tell when a file was changed.
	pub untimed: bool,
	/// Changes with every path, size and time, in whatever order they come.
	print: u64,
}

impl Tally {
	pub fn add(&mut self, path: &VitaPath, entry: &Entry) {
		if entry.is_dir {
			self.folders += 1;
		} else {
			self.files += 1;
			self.bytes = self.bytes.saturating_add(entry.size);
			self.untimed |= entry.modified.is_none();
		}
		let mut hash = DefaultHasher::new();
		(path, entry.is_dir, entry.size, entry.modified).hash(&mut hash);
		self.print = self.print.wrapping_add(hash.finish());
	}

	pub fn entries(&self) -> usize {
		self.files + self.folders
	}
}

/// A file as it was when something was read from it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Want {
	pub path: VitaPath,
	pub size: u64,
	pub modified: Option<i64>,
	/// For the preview, and not for a small picture.
	pub large: bool,
}

/// What was read, with a limit in bytes. What was not used for the longest time goes first.
pub struct Cache<V> {
	kept: HashMap<Want, (V, usize, u64)>,
	bytes: usize,
	limit: usize,
	clock: u64,
}

impl<V> Cache<V> {
	pub fn new(limit: usize) -> Self {
		Self {
			kept: HashMap::new(),
			bytes: 0,
			limit,
			clock: 0,
		}
	}

	pub fn get(&mut self, key: &Want) -> Option<&V> {
		self.clock += 1;
		let (value, _, used) = self.kept.get_mut(key)?;
		*used = self.clock;
		Some(value)
	}

	pub fn has(&self, key: &Want) -> bool {
		self.kept.contains_key(key)
	}

	pub fn put(&mut self, key: Want, value: V, bytes: usize) {
		// Even nothing takes some room.
		let bytes = bytes + 256;
		self.clock += 1;
		if let Some((_, old, _)) = self.kept.insert(key, (value, bytes, self.clock)) {
			self.bytes -= old;
		}
		self.bytes += bytes;
		while self.bytes > self.limit && self.kept.len() > 1 {
			let oldest = self.kept.iter().min_by_key(|(_, (_, _, used))| used);
			let Some(key) = oldest.map(|(key, _)| key.clone()) else {
				return;
			};
			self.remove(&key);
		}
	}

	fn remove(&mut self, key: &Want) {
		if let Some((_, bytes, _)) = self.kept.remove(key) {
			self.bytes -= bytes;
		}
	}

	/// Forget what is in this folder: a file can change without a new size, and USB does not tell the time.
	pub fn forget(&mut self, folder: &VitaPath) {
		let inside: Vec<_> = self
			.kept
			.keys()
			.filter(|key| within(&key.path, folder))
			.cloned()
			.collect();
		inside.iter().for_each(|key| self.remove(key));
	}
}

/// Whether a path is this folder or something in it.
pub fn within(path: &VitaPath, folder: &VitaPath) -> bool {
	let (path, folder) = (path.as_str().to_lowercase(), folder.as_str().to_lowercase());
	let rest = path.strip_prefix(&folder);
	rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/') || folder.ends_with(':'))
}

/// The folder for copies that the system's programs open. Nobody else can read it.
#[derive(Debug)]
pub struct Copies {
	base: PathBuf,
	next: u32,
}

impl Copies {
	/// `base` is only for this app.
	pub fn new(base: PathBuf) -> Self {
		Self { base, next: 0 }
	}

	/// A new empty folder for one copy.
	pub fn folder(&mut self) -> io::Result<PathBuf> {
		fs::create_dir_all(&self.base)?;
		#[cfg(unix)]
		{
			use std::os::unix::fs::PermissionsExt;
			fs::set_permissions(&self.base, fs::Permissions::from_mode(0o700))?;
		}
		loop {
			self.next += 1;
			let folder = self.base.join(format!("{}-{}", std::process::id(), self.next));
			match fs::create_dir(&folder) {
				Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
				result => return result.map(|()| folder),
			}
		}
	}

	/// Whether this is one of the copies.
	pub fn holds(&self, file: &Path) -> bool {
		file.starts_with(&self.base)
	}

	/// A copy is not sent back, so nobody should write into it.
	pub fn lock(file: &Path) {
		if let Ok(meta) = fs::metadata(file) {
			let mut permissions = meta.permissions();
			permissions.set_readonly(true);
			let _ = fs::set_permissions(file, permissions);
		}
	}

	/// Delete this file if it is one of the copies.
	pub fn discard(&self, file: &Path) {
		if let Some(folder) = file.parent().filter(|_| self.holds(file)) {
			Self::remove(folder);
		}
	}

	/// Delete a copy, unless somebody made it writable, which means that it may have been changed.
	pub fn remove(folder: &Path) {
		let Ok(files) = fs::read_dir(folder) else { return };
		for file in files.flatten() {
			let Ok(meta) = file.metadata() else { return };
			// A copy that never became whole.
			let part = file.file_name().to_string_lossy().starts_with(".vita-");
			if !meta.permissions().readonly() && !part {
				return;
			}
			// Windows can refuse to delete a file that is read-only.
			#[cfg(windows)]
			#[allow(clippy::permissions_set_readonly_false, reason = "that is about Unix")]
			{
				let mut open = meta.permissions();
				open.set_readonly(false);
				let _ = fs::set_permissions(file.path(), open);
			}
			let _ = fs::remove_file(file.path());
		}
		let _ = fs::remove_dir(folder);
	}

	/// Delete the copies of this run, and those that an earlier one left behind.
	pub fn clean(&self) {
		const OLD: std::time::Duration = std::time::Duration::from_secs(24 * 60 * 60);
		let own = format!("{}-", std::process::id());
		for folder in fs::read_dir(&self.base).into_iter().flatten().flatten() {
			let old = || Some(folder.metadata().ok()?.modified().ok()?.elapsed().ok()? > OLD);
			if folder.file_name().to_string_lossy().starts_with(&own) || old() == Some(true) {
				Self::remove(&folder.path());
			}
		}
	}
}

#[cfg(test)]
mod tests;
