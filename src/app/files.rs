//! The Files tab: the files of the console, like in a file manager. This part knows what is open and does what the user
//! asks; `view` shows it.

#[cfg(test)]
mod tests;
mod view;

use std::path::PathBuf;
use std::slice;
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui::{
	Context, Event as Input, Id, Key, Modifiers, PointerButton, Popup, Pos2, Rect, TextureHandle, TextureOptions, Ui,
};
use vita_link::{TitleId, VitaPath};

use super::kit::{self, Glyph};
use super::transfers::{After, Pick, Work};
use super::{App, Event, Tab, motion};
use crate::console::files::{Download, Look, amount};
use crate::console::{Job, NotListed};
use crate::files::{Area, Cache, Copies, Folder, History, Item, Kind, Settings, Sort, Tally, Want, within};
use crate::text;

/// The room for pictures and texts that were read.
const KEPT: usize = 64 << 20;
/// How long a folder may take before the window says that it is being read.
const PATIENCE: Duration = Duration::from_millis(300);
/// When a busy console is asked again.
const AGAIN: Duration = Duration::from_secs(1);
/// How long after a drop the window system may still tell where it was.
const DROP: Duration = Duration::from_millis(300);

/// What was read of a file.
struct Seen {
	picture: Option<TextureHandle>,
	look: Look,
	came: f64,
}

/// Entries that were counted because the user asked.
struct Count {
	ticket: u64,
	paths: Vec<VitaPath>,
	tally: Tally,
	/// Whether that is all, or why it cannot be counted.
	result: Option<Result<(), String>>,
}

/// Something that is being typed.
struct Typed {
	text: String,
	/// The field has the focus already.
	open: bool,
}

/// A name that is being typed in the place of the old one.
struct Rename {
	from: String,
	to: Typed,
}

/// Everything that can be done here, by a button, a menu or a key.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Do {
	Back,
	Forward,
	Up,
	Reload,
	Go(VitaPath),
	Open,
	Copy,
	Send,
	SendFolder,
	New,
	Rename,
	Delete,
	Install,
	CopyPath,
	Count,
	/// Pin a folder, or take the pin away.
	Pin(VitaPath),
	All,
	Unfilter,
	/// Show the tab with the transfer that keeps the console busy.
	Transfers,
}

pub struct Files {
	history: History,
	/// What is in the open folder; `None` until it was listed.
	folder: Option<Folder>,
	failed: Option<NotListed>,
	/// The listing that is on its way.
	asked: Option<(u64, Instant)>,
	/// When a busy console is asked again.
	again: Option<Instant>,
	/// The places that the console has; `None` until it was asked.
	places: Option<Vec<Area>>,
	settings: Settings,
	settings_file: PathBuf,
	sort: Sort,
	filter: String,
	/// The path while it is typed.
	typed: Option<Typed>,
	/// The field for the filter shows in a narrow window.
	searching: bool,
	rename: Option<Rename>,
	/// The name of the folder that was asked for.
	fresh: Option<String>,
	/// The entry to choose when the next listing comes, and whether its name is to be typed.
	choose: Option<(String, bool)>,
	seen: Cache<Seen>,
	/// What the console thread was asked to look into.
	wanted: Vec<Want>,
	/// The applications on the window whose name the console thread was asked to read first.
	unnamed: Vec<TitleId>,
	count: Option<Count>,
	/// Copies for the system's programs.
	pub copies: Copies,
	/// Files that were let go on the window, until it is known where.
	dropped: Option<(Vec<PathBuf>, Instant)>,
	/// The folders on the window that take files.
	targets: Vec<(Rect, VitaPath)>,
	/// Where the menu is, and what opened it.
	menu: (Pos2, Id),
	menu_open: bool,
	/// The place that Tab goes to.
	place: Option<usize>,
	/// The list takes the focus.
	focus: bool,
	/// The entry at the keyboard has to come into view.
	scroll: bool,
	/// Where a rectangle around tiles starts, in the list.
	band: Option<Pos2>,
	/// The last way went into a folder (1), out of one (-1) or elsewhere (0).
	turn: f32,
}

impl Files {
	pub fn new(settings_file: PathBuf, copies: PathBuf) -> Self {
		let copies = Copies::new(copies);
		copies.clean();
		Self {
			history: History::new(root("ux0")),
			folder: None,
			failed: None,
			asked: None,
			again: None,
			places: None,
			settings: Settings::load(&settings_file),
			settings_file,
			sort: Sort::default(),
			filter: String::new(),
			typed: None,
			searching: false,
			rename: None,
			fresh: None,
			choose: None,
			seen: Cache::new(KEPT),
			wanted: Vec::new(),
			unnamed: Vec::new(),
			count: None,
			copies,
			dropped: None,
			targets: Vec::new(),
			menu: (Pos2::ZERO, Id::NULL),
			menu_open: false,
			place: None,
			focus: false,
			scroll: false,
			band: None,
			turn: 0.0,
		}
	}

	/// The open folder.
	pub fn path(&self) -> &str {
		self.history.path().as_str()
	}

	pub fn take_focus(&mut self) {
		self.focus = true;
	}

	/// The console went away, and the next one can be another one. The place stays.
	pub fn forget(&mut self) {
		self.close();
		self.asked = None;
		self.again = None;
		self.places = None;
		self.seen = Cache::new(KEPT);
		self.wanted.clear();
		self.unnamed.clear();
		(self.fresh, self.choose) = (None, None);
	}

	/// The list is not on the window any more, with everything that aims at it.
	fn close(&mut self) {
		self.folder = None;
		self.failed = None;
		self.rename = None;
		self.count = None;
		self.dropped = None;
		self.targets.clear();
		self.band = None;
	}

	/// The console is there with these partitions.
	pub fn arrived(&mut self, partitions: &[String]) {
		let here = self.history.path().partition();
		if let Some(first) = partitions.first().filter(|_| !partitions.iter().any(|p| p == here)) {
			self.history.go(root(first));
		}
	}

	/// The console has these places.
	pub fn places(&mut self, places: Vec<Area>) {
		self.places = Some(places);
	}

	/// The name of an application was read.
	pub fn named(&mut self, id: &TitleId, name: &str) {
		if let Some(folder) = &mut self.folder {
			folder.title(id, name);
		}
	}

	fn area(&self) -> Area {
		Area::of(self.history.path())
	}

	fn tiles(&self) -> bool {
		self.settings.tiles(self.area())
	}

	/// The one chosen entry.
	fn single(&self) -> Option<&Item> {
		self.folder.as_ref()?.single()
	}

	/// The chosen entries that can be used.
	fn chosen(&self) -> impl Iterator<Item = &Item> {
		self.folder.iter().flat_map(Folder::chosen)
	}

	fn chosen_paths(&self) -> Vec<VitaPath> {
		self.chosen().filter_map(|item| item.path.clone()).collect()
	}

	/// Whether this can be done now, or why not. The reason is empty when it is plain to see.
	fn may(&self, what: &Do) -> Result<(), String> {
		let when = |yes: bool| if yes { Ok(()) } else { Err(String::new()) };
		let unless = |why: Option<&str>| why.map_or(Ok(()), |why| Err(why.to_owned()));
		let folder = self.folder.as_ref();
		let some = self.chosen().next().is_some();
		match what {
			Do::Back => when(self.history.can_back()),
			Do::Forward => when(self.history.can_forward()),
			Do::Up => when(!self.history.path().is_root()),
			Do::Reload | Do::Go(_) | Do::Pin(_) | Do::Unfilter | Do::Transfers | Do::CopyPath => Ok(()),
			Do::All => when(folder.is_some_and(|folder| !folder.shown.is_empty())),
			Do::Open => match self.single() {
				Some(item) if item.is_dir => unless(item.path.is_none().then_some(text::ONLY_THE_VITA)),
				Some(item) => item.open_name().map(drop).map_err(str::to_owned),
				None => when(false),
			},
			Do::Copy if some => unless(folder.and_then(Folder::why_no_copy)),
			Do::Delete if some => unless(folder.and_then(Folder::why_no_change)),
			Do::Rename if self.single().is_some() => unless(folder.and_then(Folder::why_no_change)),
			Do::Copy | Do::Delete | Do::Rename => when(false),
			Do::Send | Do::SendFolder | Do::New => match folder {
				Some(folder) => unless(folder.closed.as_deref()),
				None => when(false),
			},
			Do::Install => match self.single() {
				Some(item) if item.kind == Kind::Package => unless(item.unreadable()),
				_ => when(false),
			},
			Do::Count => when(self.chosen().any(|item| item.is_dir)),
		}
	}

	/// Whether a name or a path is being typed.
	pub fn types(&self) -> bool {
		self.rename.is_some() || self.typed.is_some()
	}

	fn start_rename(&mut self) {
		if let Some(name) = self.single().map(|item| item.name.clone()) {
			self.scroll = true;
			let to = Typed {
				text: name.clone(),
				open: false,
			};
			self.rename = Some(Rename { from: name, to });
			self.focus = false;
		}
	}

	/// The file to look into for the preview.
	fn preview_want(&self) -> Option<Want> {
		self.single().and_then(|item| want(item, true))
	}
}

fn root(partition: &str) -> VitaPath {
	let ux0 = || VitaPath::parse("ux0:").expect("ux0: is a path");
	VitaPath::parse(&format!("{partition}:")).unwrap_or_else(|_| ux0())
}

/// What to read for this entry, if there is something to see in it.
fn want(item: &Item, large: bool) -> Option<Want> {
	let path = item
		.path
		.clone()
		.filter(|_| !item.is_dir && item.unreadable().is_none())?;
	amount(item.kind, item.size, large, &item.name)?;
	Some(Want {
		path,
		size: item.size,
		modified: item.modified,
		large,
	})
}

/// The glyph of a kind of entry.
fn glyph(kind: Kind) -> Glyph {
	match kind {
		Kind::Folder => Glyph::Folder,
		Kind::Application => Glyph::App,
		Kind::Save => Glyph::Save,
		Kind::Picture => Glyph::Picture,
		Kind::Text | Kind::Description | Kind::Dump => Glyph::Text,
		Kind::Sound => Glyph::Sound,
		Kind::Film => Glyph::Film,
		Kind::Package => Glyph::Package,
		Kind::Plugin => Glyph::Plugin,
		Kind::Program | Kind::Other => Glyph::File,
	}
}

impl App {
	/// Do what a button, a menu or a key asks for, if it can be done.
	fn act(&mut self, what: Do) {
		if let Err(why) = self.files.may(&what) {
			if !why.is_empty() {
				self.say(why);
			}
			return;
		}
		match what {
			Do::Back | Do::Forward => {
				self.leave();
				if what == Do::Back {
					self.files.history.back();
				} else {
					self.files.history.forward();
				}
				self.arrive();
			}
			Do::Up => {
				if let Some(folder) = self.files.history.path().parent() {
					self.go(folder);
				}
			}
			Do::Go(path) => self.go(path),
			Do::Reload => {
				let path = self.files.history.path().clone();
				self.files.seen.forget(&path);
				self.stop_count();
				self.console.send(Job::Places);
				self.list_files();
			}
			Do::Open => self.open_entry(),
			Do::Copy => {
				let folder = self.files.path();
				let strange = self.files.chosen().filter(|item| item.path.is_none());
				let download = Download {
					from: self.files.chosen().filter_map(named).collect(),
					strange: strange.map(|item| format!("{folder}/{}", item.label)).collect(),
					..Download::default()
				};
				self.transfers.pick(Pick::Target(download));
			}
			Do::Send => {
				let to = self.files.history.path().clone();
				self.transfers.pick(Pick::Files(Some(to)));
			}
			Do::SendFolder => {
				let to = self.files.history.path().clone();
				self.transfers.pick(Pick::Folder(Some(to)));
			}
			Do::New => {
				// The new one has to be on the window to get its name.
				self.filter(String::new());
				self.new_folder();
			}
			// The app finds a copy that is not whole by the name.
			Do::Rename => match self.transfers.uncopied(&self.files.chosen_paths()) {
				Some(why) => self.say(why),
				None => self.files.start_rename(),
			},
			Do::Delete => {
				self.stop_count();
				self.ask_to_delete(self.files.chosen_paths());
			}
			Do::Install => self.fetch_copy(After::Install),
			Do::CopyPath => {
				let path = match self.files.chosen_paths() {
					paths if paths.is_empty() => self.files.path().to_owned(),
					paths => paths.iter().map(VitaPath::as_str).collect::<Vec<_>>().join("\n"),
				};
				self.copy(&path);
			}
			Do::Count => {
				let paths = self.files.chosen_paths();
				self.files.count = Some(Count {
					ticket: self.console.count(paths.clone()),
					paths,
					tally: Tally::default(),
					result: None,
				});
			}
			Do::Pin(path) => {
				self.files.settings.pin(&path);
				self.save_settings();
			}
			Do::All => {
				if let Some(folder) = &mut self.files.folder {
					folder.all();
				}
			}
			Do::Unfilter => self.filter(String::new()),
			Do::Transfers => self.open_tab(Tab::Transfers),
		}
	}

	fn save_settings(&mut self) {
		if let Err(e) = self.files.settings.save(&self.files.settings_file) {
			self.say(text::not_saved(&e.to_string()));
		}
	}

	fn filter(&mut self, filter: String) {
		self.files.filter = filter;
		if let Some(folder) = &mut self.files.folder {
			folder.filter(&self.files.filter);
		}
	}

	/// Remember where the user was in this folder.
	fn leave(&mut self) {
		let files = &mut self.files;
		let name = files
			.folder
			.as_ref()
			.and_then(|f| Some(f.items[f.cursor?].name.clone()));
		if files.folder.is_some() {
			files.history.leave(name.as_deref());
		}
	}

	fn go(&mut self, path: VitaPath) {
		self.leave();
		self.files.history.go(path);
		self.arrive();
	}

	/// Nobody waits for the count any more.
	fn stop_count(&mut self) {
		if self.files.count.take().is_some_and(|count| count.result.is_none()) {
			self.console.count(Vec::new());
		}
	}

	/// Another folder is open now.
	fn arrive(&mut self) {
		self.stop_count();
		let files = &mut self.files;
		if let Some(Folder { path: old, .. }) = &files.folder {
			let new = files.history.path();
			files.turn = f32::from(within(new, old)) - f32::from(within(old, new));
		}
		files.close();
		files.typed = None;
		files.filter.clear();
		files.choose = files.history.name().map(|name| (name.to_owned(), false));
		files.focus = true;
		self.list_files();
	}

	fn list_files(&mut self) {
		self.files.again = None;
		let ticket = self.console.list(self.files.history.path().clone());
		self.files.asked = Some((ticket, Instant::now()));
	}

	/// Ask for what the tab needs and does not have yet.
	fn keep_listing(&mut self, ctx: &Context) {
		if self.files.places.is_none() {
			self.files.places = Some(Vec::new());
			self.console.send(Job::Places);
		}
		let now = Instant::now();
		let nothing = self.files.folder.is_none() && self.files.failed.is_none();
		if self.files.asked.is_none() && (nothing || self.files.again.is_some_and(|at| at <= now)) {
			self.list_files();
		}
		let patience = self.files.asked.map(|(_, since)| since + PATIENCE);
		for at in patience.into_iter().chain(self.files.again).filter(|at| *at > now) {
			ctx.request_repaint_after(at - now);
		}
	}

	pub fn listed(&mut self, ticket: u64, result: Result<Vec<Item>, NotListed>) {
		let files = &mut self.files;
		if files.asked.is_none_or(|(asked, _)| asked != ticket) {
			return;
		}
		files.asked = None;
		let items = match result {
			Ok(items) => items,
			Err(why) => {
				let busy = why == NotListed::Busy;
				files.again = busy.then(|| Instant::now() + AGAIN);
				// What is on the window stays true while another program is busy.
				if !busy || files.folder.is_none() {
					files.close();
					files.failed = Some(why);
				}
				return;
			}
		};
		files.failed = None;
		match &mut files.folder {
			Some(folder) => folder.update(items),
			None => {
				let mut folder = Folder::new(files.history.path().clone(), items, files.sort);
				folder.filter(&files.filter);
				files.folder = Some(folder);
			}
		}
		let Some(folder) = &mut files.folder else { return };
		for (id, name) in self.apps.names() {
			folder.title(id, name);
		}
		// The entry with the name that is being typed is gone.
		let there = |rename: &Rename| folder.items.iter().any(|item| item.name == rename.from);
		files.rename = files.rename.take().filter(there);
		if let Some((name, rename)) = files.choose.take()
			&& folder.select(&name)
		{
			files.scroll = true;
			if rename {
				files.start_rename();
			}
		}
	}

	/// Something may have changed at these paths of the console.
	pub fn files_changed(&mut self, paths: &[VitaPath]) {
		let Some(folder) = &self.files.folder else { return };
		let touches = |path: &VitaPath| within(path, &folder.path) || within(&folder.path, path);
		if paths.iter().any(touches) {
			for path in paths {
				self.files.seen.forget(path);
			}
			self.stop_count();
			self.list_files();
		}
	}

	/// The console created or renamed something in a folder, or did not.
	pub fn changed(&mut self, folder: &VitaPath, name: Option<String>, text: String) {
		self.say(text);
		let fresh = self.files.fresh.take();
		if folder != self.files.history.path() {
			return;
		}
		self.files.choose = name.map(|name| {
			let created = fresh.as_ref() == Some(&name);
			(name, created)
		});
		self.files_changed(std::slice::from_ref(folder));
	}

	/// So much was counted.
	pub fn count_told(&mut self, ticket: u64, result: Result<(Tally, bool), String>) {
		if self.counted(ticket, &result) {
			return;
		}
		let Some(count) = self.files.count.as_mut().filter(|count| count.ticket == ticket) else {
			return;
		};
		match result {
			Ok((tally, done)) => {
				count.tally = tally;
				count.result = done.then_some(Ok(()));
			}
			Err(why) => count.result = Some(Err(why)),
		}
	}

	pub fn seen(&mut self, want: Want, mut look: Look) {
		let picture = look.picture.take();
		let texts = look.facts.iter().map(|(_, value)| value.len()).sum::<usize>() + look.text.len();
		let bytes = texts + picture.as_ref().map_or(0, |picture| picture.pixels().len() * 4);
		let picture = picture.map(|picture| {
			let name = want.path.as_str().to_owned();
			self.tell.ctx.load_texture(name, picture, TextureOptions::LINEAR)
		});
		let came = motion::now(&self.tell.ctx);
		self.files.seen.put(want, Seen { picture, look, came }, bytes);
	}

	/// Tell the console thread what is on the window, when that changed.
	fn want(&mut self, wants: Vec<Want>) {
		if self.files.wanted != wants {
			self.files.wanted.clone_from(&wants);
			self.console.want(wants);
		}
	}

	/// The tab does not show, so nothing of it has to be read.
	pub fn files_hidden(&mut self) {
		self.want(Vec::new());
		self.files.band = None;
	}

	fn open_entry(&mut self) {
		match self.files.single() {
			Some(item) if item.is_dir => {
				if let Some(path) = item.path.clone() {
					self.go(path);
				}
			}
			Some(_) => self.fetch_copy(After::Open),
			None => {}
		}
	}

	/// Copy the chosen file into a private folder, to open it or to install it.
	fn fetch_copy(&mut self, after: After) {
		let Some(item) = self.files.single() else { return };
		let name = match after {
			After::Open => item.open_name().ok(),
			_ => named(item).map(|(_, name)| name),
		};
		let (Some(path), Some(name)) = (item.path.clone(), name) else {
			return;
		};
		let (label, glyph) = (item.label.clone(), glyph(item.kind));
		match self.files.copies.folder() {
			Ok(to) => {
				let download = Download {
					from: vec![(path, name)],
					to,
					..Download::default()
				};
				self.queue(label, glyph, Work::Fetch(download, after));
			}
			Err(e) => self.say(text::not_saved(&e.to_string())),
		}
	}

	/// Copy entries to this computer, into the folder that the user chose.
	pub fn fetch(&mut self, download: Download) {
		let names: Vec<_> = download.open().map(|(path, _)| path.name()).collect();
		let names = text::names(names.into_iter());
		self.queue(names, Glyph::Fetch, Work::Fetch(download, After::Keep));
	}

	/// Open a copy with the system's program.
	pub fn open_copy(&self, name: String, file: PathBuf) {
		let (tell, open) = (self.tell.clone(), self.open_file.clone());
		thread::spawn(move || {
			if !open(&file) {
				tell.send(Event::NotOpened(name));
			}
		});
	}

	fn new_folder(&mut self) {
		let Some(folder) = &self.files.folder else { return };
		let taken = |name: &str| folder.items.iter().any(|item| item.name.eq_ignore_ascii_case(name));
		let names = (1..).map(|n| match n {
			1 => text::NEW_FOLDER.to_owned(),
			_ => format!("{} {n}", text::NEW_FOLDER),
		});
		let free = names.into_iter().find(|name| !taken(name));
		let path = free.as_ref().and_then(|name| folder.path.join(name).ok());
		if let Some(path) = path {
			self.console.send(Job::Folder(path));
			self.files.fresh = free;
		}
	}

	/// The user typed another name. `false` when it cannot be used, and the user goes on typing.
	fn finish_rename(&mut self) -> bool {
		let (Some(folder), Some(rename)) = (&self.files.folder, &self.files.rename) else {
			return true;
		};
		let (from, to) = (&rename.from, rename.to.text.trim());
		if to != from {
			let other = |item: &Item| item.name != *from && item.name.to_lowercase() == to.to_lowercase();
			let paths = folder.path.join(from).and_then(|old| Ok((old, folder.path.join(to)?)));
			match paths {
				_ if folder.items.iter().any(other) => {
					self.say(text::name_taken(to));
					self.message.typed = true;
					return false;
				}
				Ok((old, new)) => match self.transfers.uncopied(slice::from_ref(&old)) {
					Some(why) => self.say(why),
					None => self.console.send(Job::Rename(old, new)),
				},
				Err(e) => {
					self.say(text::bad_name(&e.to_string()));
					self.message.typed = true;
					return false;
				}
			}
		}
		self.files.rename = None;
		self.files.focus = true;
		true
	}

	/// Files were let go on the tab. The window library does not tell where, but the pointer moves right after it.
	pub fn drop_into(&mut self, ctx: &Context, paths: Vec<PathBuf>) {
		if !paths.is_empty() {
			// The pointer did not move since the files that wait, so all of them were let go in one place.
			let (mut all, _) = self.files.dropped.take().unwrap_or((Vec::new(), Instant::now()));
			all.extend(paths);
			self.files.dropped = Some((all, Instant::now()));
			return ctx.request_repaint_after(DROP);
		}
		let Some((_, since)) = &self.files.dropped else { return };
		let moved = ctx.input(|i| i.events.iter().any(|e| matches!(e, Input::PointerMoved(_))));
		if !moved && since.elapsed() < DROP {
			return ctx.request_repaint_after(DROP);
		}
		let place = ctx.pointer_latest_pos().filter(|_| moved);
		let Some((paths, _)) = self.files.dropped.take() else {
			return;
		};
		let over = place.and_then(|at| self.files.targets.iter().find(|(rect, _)| rect.contains(at)));
		let to = over.map_or_else(|| self.files.history.path().clone(), |(_, path)| path.clone());
		match crate::files::closed(&to) {
			Some(why) => self.say(why),
			None => self.receive(paths, Some(to)),
		}
	}

	/// The keys and the buttons of the mouse that work wherever the keyboard is on the tab.
	fn files_keys(&mut self, ctx: &Context) {
		if !self.questions.is_empty() || Popup::is_any_open(ctx) {
			return;
		}
		let typing = ctx.text_edit_focused();
		let what = ctx.input_mut(|i| {
			let mut pressed = |modifiers, key| i.consume_key(modifiers, key);
			if pressed(Modifiers::NONE, Key::F5) {
				Some(Do::Reload)
			} else if pressed(Modifiers::COMMAND, Key::O) {
				Some(Do::Send)
			} else if typing {
				None
			} else if pressed(Modifiers::ALT, Key::ArrowLeft) {
				Some(Do::Back)
			} else if pressed(Modifiers::ALT, Key::ArrowRight) {
				Some(Do::Forward)
			} else if pressed(Modifiers::ALT, Key::ArrowUp) {
				Some(Do::Up)
			} else if pressed(Modifiers::NONE, Key::F2) {
				Some(Do::Rename)
			} else if i.pointer.button_clicked(PointerButton::Extra1) {
				Some(Do::Back)
			} else if i.pointer.button_clicked(PointerButton::Extra2) {
				Some(Do::Forward)
			} else {
				None
			}
		});
		if let Some(what) = what {
			self.act(what);
		}
	}

	pub fn files_tab(&mut self, ui: &mut Ui) {
		let Some(info) = self.facts.info() else {
			kit::header(ui, text::FILES, |_| {});
			kit::empty(ui, Glyph::Folder, text::NOT_CONNECTED, text::FILES_OFFLINE, |ui| {
				ui.horizontal_wrapped(|ui| self.wifi_buttons(ui));
			});
			return;
		};
		let partitions = info.partitions.clone();
		self.keep_listing(ui.ctx());
		self.files_keys(ui.ctx());
		let what = self.show_files(ui, &partitions);
		// A click on anything but a field gives the keyboard back to the list. In the next pass, because egui takes it
		// away when a click goes to what lies on the list.
		let clicked = ui.input(|i| i.pointer.any_click()) && ui.memory(|m| m.focused().is_none());
		if clicked && self.files.typed.is_none() && !Popup::is_any_open(ui.ctx()) {
			self.files.focus = true;
			ui.request_repaint();
		}
		if let Some(what) = what {
			self.act(what);
		}
	}
}

/// An entry with its name for this computer.
fn named(item: &Item) -> Option<(VitaPath, String)> {
	Some((item.path.clone()?, vita_link::ops::local_name(&item.name)))
}
