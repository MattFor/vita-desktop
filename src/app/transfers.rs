//! The Transfers tab: files and packages on their way, and what is being deleted.

use std::collections::HashSet;
use std::iter::successors;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use eframe::egui::{
	Button, Context, Frame, Id as WidgetId, Key, KeyboardShortcut, Margin, Modifiers, RichText, ScrollArea, Sense,
	Sides, Stroke, TextWrapMode, Ui, UiBuilder, Vec2,
};
use vita_formats::Level;
use vita_link::VitaPath;

use super::kit::{self, Flow, Glyph, Kind};
use super::look::{self, board};
use super::questions::{Choice, Doomed, Question, clashes};
use super::{App, Event, Tab, motion, open};
use crate::console::files::{Answer, Download, Ended, Removal};
use crate::console::{Id, Job, Package, Step, Upload};
use crate::files::{Copies, Tally};
use crate::text;

/// How often the daemon is asked.
const ASK: Duration = Duration::from_secs(3);
/// How many of the files that exist a row lists.
const SHOWN: usize = 3;

/// What to choose in the system's file dialog.
pub enum Pick {
	/// Files for this folder on the console, or for the one that the Transfers tab names.
	Files(Option<VitaPath>),
	Folder(Option<VitaPath>),
	Package,
	/// The folder on this computer for this copy.
	Target(Download),
}

/// What to do with a copy once it is on this computer.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum After {
	Keep,
	/// Open it with the system's program.
	Open,
	/// Install it on the console.
	Install,
}

pub enum Work {
	Send(Upload),
	Install(Package),
	Fetch(Download, After),
	Delete(Removal),
}

impl Work {
	/// How many entries its name names.
	fn count(&self) -> usize {
		match self {
			Self::Send(_) | Self::Install(_) => 1,
			Self::Fetch(download, _) => download.open().count(),
			Self::Delete(removal) => removal.paths.len(),
		}
	}
}

struct Transfer {
	id: Id,
	/// The number of its first start, which its row keeps.
	row: Id,
	name: String,
	glyph: Glyph,
	work: Work,
	cancel: Arc<AtomicBool>,
	/// `None` while it waits for the ones before it.
	step: Option<Step>,
}

impl Transfer {
	/// What is on the other side now, after files that exist were left as they are.
	fn did(&self, done: &[String]) -> String {
		match &self.work {
			Work::Fetch(..) if done.is_empty() => text::NONE_COPIED.to_owned(),
			Work::Fetch(download, _) => {
				let names = text::names(done.iter().map(String::as_str));
				text::copied(&names, done.len(), &download.to)
			}
			_ if done.is_empty() => text::NONE_SENT.to_owned(),
			_ => text::sent(&self.name),
		}
	}
}

pub struct Transfers {
	rows: Vec<Transfer>,
	last: Id,
	/// Packages that the console thread still looks at. They have no row yet.
	looks: usize,
	/// The folder on the console, as it is typed.
	folder: String,
	pick: Option<Pick>,
	/// The copies whose dialog asks for the folder now.
	choosing: Vec<Download>,
	/// What the daemon said last, and when it was asked.
	pub daemon: Option<vitad::Status>,
	asked: Option<Instant>,
}

impl Default for Transfers {
	fn default() -> Self {
		Self {
			rows: Vec::new(),
			last: 0,
			looks: 0,
			folder: "ux0:data/from_pc/".to_owned(),
			pick: None,
			choosing: Vec::new(),
			daemon: None,
			asked: None,
		}
	}
}

impl Transfers {
	/// Open the file dialog after this pass.
	pub fn pick(&mut self, pick: Pick) {
		self.pick = Some(pick);
	}

	/// The dialog that opens now.
	pub fn picked(&mut self) -> Option<Pick> {
		let mut pick = self.pick.take();
		if let Some(Pick::Target(download)) = &mut pick {
			self.last += 1;
			download.dialog = self.last;
			// The program behind an earlier one can have ended, and then no answer comes.
			self.choosing.retain(|earlier| earlier.from != download.from);
			self.choosing.push(download.clone());
		}
		pick
	}

	/// The dialog for the folder of this copy is closed. Whether it was still waited for.
	pub fn chosen(&mut self, download: &Download) -> bool {
		let at = self.choosing.iter().position(|open| open.dialog == download.dialog);
		at.map(|at| self.choosing.remove(at)).is_some()
	}

	/// What runs now, in words.
	pub fn running(&self) -> Option<String> {
		let running = |t: &&Transfer| matches!(t.step, Some(Step::Runs(..)));
		let transfer = self.rows.iter().find(running)?;
		Some(match transfer.work {
			Work::Send(_) | Work::Install(_) => text::is_sent(&transfer.name),
			Work::Fetch(..) => text::is_copied(&transfer.name, transfer.work.count()),
			Work::Delete(_) => text::is_deleted(&transfer.name, transfer.work.count()),
		})
	}

	/// How much of it is there, from 0 to 1.
	pub fn part(&self) -> Option<f32> {
		self.rows.iter().find_map(|t| match &t.step {
			Some(Step::Runs(_, progress)) => Some(progress.done as f32 / progress.total.max(1) as f32),
			_ => None,
		})
	}

	/// Whether something is on its way, or waits for it.
	pub fn unfinished(&self) -> bool {
		self.looks > 0 || self.rows.iter().any(|t| matches!(t.step, None | Some(Step::Runs(..))))
	}

	fn get(&mut self, id: Id) -> Option<&mut Transfer> {
		self.rows.iter_mut().find(|t| t.id == id)
	}

	/// The user agreed to install the package as it was shown.
	pub fn agree(&mut self, id: Id, package: Package) {
		if let Some(transfer) = self.get(id) {
			transfer.work = Work::Install(package);
		}
	}

	/// The user agreed to delete this much.
	pub fn agree_to_delete(&mut self, id: Id, tally: Tally) {
		if let Some(Transfer {
			work: Work::Delete(removal),
			..
		}) = self.get(id)
		{
			removal.tally = tally;
		}
	}

	/// The console went away, and no answer about it is waited for any more. Whether one was.
	pub fn forget_questions(&mut self) -> bool {
		let mut asked = false;
		for transfer in &mut self.rows {
			if let Some(Step::Exists(_) | Step::Recount(_) | Step::Unsafe(_) | Step::Ask(_)) = transfer.step {
				transfer.step = Some(Step::Failed(text::OTHER_CONNECTION.to_owned()));
				asked = true;
			}
		}
		asked
	}

	pub fn cancel_all(&self) {
		for transfer in &self.rows {
			transfer.cancel.store(true, Ordering::Relaxed);
		}
	}

	/// Why these must stay on the console: they, or something above or below them, were to be copied to this computer, and
	/// the copy is not whole. A later copy that is whole settles that.
	pub fn uncopied(&self, paths: &[VitaPath]) -> Option<String> {
		let doomed: HashSet<_> = paths.iter().map(folded).collect();
		let misses = |from: Vec<&VitaPath>, whole: &HashSet<String>| {
			let copied: HashSet<_> = from.iter().copied().map(folded).collect();
			let above = from.into_iter().filter(|path| under(path, &doomed));
			let mut both = paths.iter().filter(|path| under(path, &copied)).chain(above);
			both.any(|path| !under(path, whole))
		};
		let mut open = self.choosing.iter();
		if open.any(|download| misses(download.paths().collect(), &HashSet::new())) {
			return Some(text::copy_opens());
		}
		self.rows.iter().find_map(|transfer| {
			let Work::Fetch(download, after) = &transfer.work else {
				return None;
			};
			let keep = *after == After::Keep;
			let mut from: Vec<_> = download.paths().collect();
			let why = match &transfer.step {
				None | Some(Step::Runs(..)) => text::copy_runs(&transfer.name),
				Some(Step::Exists(_)) => text::copy_asks(&transfer.name),
				Some(Step::Failed(_) | Step::Cancelled) if keep => text::copy_failed(&transfer.name),
				Some(Step::Done(ended)) if keep => {
					// A file that was there already is no copy of the one on the console.
					from.retain(|path| ended.leaves(path));
					text::copy_left(&transfer.name)
				}
				_ => return None,
			};
			let later = self.rows.iter().filter(|later| later.id > transfer.id);
			let whole: HashSet<_> = later
				.filter_map(|later| match (&later.work, &later.step) {
					(Work::Fetch(download, After::Keep), Some(Step::Done(ended))) => Some((download, ended)),
					_ => None,
				})
				.flat_map(|(download, ended)| download.paths().filter(|path| !ended.leaves(path)))
				.map(folded)
				.collect();
			misses(from, &whole).then_some(why)
		})
	}
}

fn folded(path: &VitaPath) -> String {
	path.as_str().to_lowercase()
}

/// Whether this path, or a folder that it is in, is one of these.
fn under(path: &VitaPath, tops: &HashSet<String>) -> bool {
	successors(Some(path.clone()), VitaPath::parent).any(|path| tops.contains(&folded(&path)))
}

/// What a click on a row asks for.
enum Act {
	Cancel,
	Again,
	/// The answer about files that exist.
	Answer(Choice),
}

impl App {
	/// Send files and folders to this folder. Without one, it is the one that the Transfers tab names, and a package is
	/// installed.
	pub fn receive(&mut self, paths: Vec<PathBuf>, to: Option<VitaPath>) {
		let create = to.is_none();
		for path in paths {
			let package = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("vpk")) && path.is_file();
			if package && to.is_none() {
				self.inspect(path);
				continue;
			}
			let to = to
				.clone()
				.map_or_else(|| VitaPath::parse(self.transfers.folder.trim_end_matches('/')), Ok);
			match to {
				Ok(folder) => {
					let glyph = if path.is_dir() { Glyph::Folder } else { Glyph::File };
					let upload = Upload {
						from: path.clone(),
						folder,
						create,
						answer: Answer::default(),
						accepted: false,
					};
					self.queue(file_name(&path), glyph, Work::Send(upload));
				}
				Err(e) => self.say(text::bad_folder(&e.to_string())),
			}
		}
	}

	fn inspect(&mut self, package: PathBuf) {
		self.transfers.looks += 1;
		self.console.send(Job::Inspect(package));
	}

	/// A package was looked at: install it, unless there is something to ask or to say.
	pub fn package(&mut self, package: Result<Package, String>) {
		self.transfers.looks = self.transfers.looks.saturating_sub(1);
		match package {
			// One that came from the console waited for its copy, so the user is asked in any case.
			Ok(package)
				if (package.asks() || self.files.copies.holds(&package.path)) && self.held(&package).is_none() =>
			{
				self.questions.push_back(Question::Package(package, None));
			}
			Ok(package) => self.install(package),
			Err(why) => self.say(why),
		}
	}

	/// Why this package has to wait: it can replace the folder of an application whose copy is not whole.
	pub fn held(&self, package: &Package) -> Option<String> {
		let folder = VitaPath::parse(&format!("ux0:app/{}", package.id));
		let folder = folder.ok().filter(|_| package.level() < Some(Level::Error))?;
		self.transfers.uncopied(&[folder])
	}

	pub fn install(&mut self, package: Package) {
		if let Some(why) = self.held(&package) {
			self.files.copies.discard(&package.path);
			self.say(why);
		} else if package.level() < Some(Level::Error) {
			self.queue(package.name.clone(), Glyph::Package, Work::Install(package));
		}
	}

	pub fn queue(&mut self, name: String, glyph: Glyph, work: Work) {
		self.transfers.last += 1;
		let id = self.transfers.last;
		self.transfers.rows.push(Transfer {
			id,
			row: id,
			name,
			glyph,
			work,
			cancel: Arc::default(),
			step: None,
		});
		self.start(id);
	}

	/// Put a transfer in the queue of the console, for the first time or again. It gets a new number, because the job of
	/// an earlier start may still tell how it ended.
	fn start(&mut self, id: Id) {
		self.transfers.last += 1;
		let new = self.transfers.last;
		let Some(transfer) = self.transfers.get(id) else { return };
		transfer.id = new;
		transfer.cancel = Arc::default();
		transfer.step = None;
		let cancel = transfer.cancel.clone();
		let job = match &transfer.work {
			Work::Send(upload) => Job::Send(new, upload.clone(), cancel),
			Work::Install(package) => Job::Install(new, package.clone(), cancel),
			Work::Fetch(download, _) => Job::Fetch(new, download.clone(), cancel),
			Work::Delete(removal) => Job::Delete(new, removal.clone(), cancel),
		};
		self.console.send(job);
	}

	/// Try a transfer again, on the console that is there now. What the user agreed to before was for one run.
	fn again(&mut self, id: Id) {
		let Some(transfer) = self.transfers.get(id) else { return };
		match &mut transfer.work {
			Work::Send(upload) => (upload.answer, upload.accepted) = (Answer::default(), false),
			Work::Fetch(download, _) => download.answer = Answer::default(),
			Work::Install(package) => (package.installed, package.findings) = (None, Vec::new()),
			Work::Delete(removal) => {
				let paths = removal.paths.clone();
				self.transfers.rows.retain(|t| t.id != id);
				return self.ask_to_delete(paths);
			}
		}
		self.start(id);
	}

	/// The user answered a question about a transfer.
	pub fn answer(&mut self, id: Id, yes: bool) {
		let Some(transfer) = self.transfers.get(id) else { return };
		if let Work::Send(upload) = &mut transfer.work {
			upload.accepted = yes;
		}
		if yes {
			self.start(id);
		} else {
			self.step(id, Step::Cancelled);
		}
	}

	/// The user said what becomes of the files that a transfer found.
	pub fn replace(&mut self, id: Id, choice: Choice) {
		let Some(transfer) = self.transfers.get(id) else { return };
		let Some(Step::Exists(found)) = &transfer.step else {
			return;
		};
		if found.came && choice != Choice::Yes {
			let left = text::kept(found.files.len());
			let mut ended = found.ended.clone();
			ended.more = text::sentences([&left, &ended.more]);
			return self.step(id, Step::Done(ended));
		}
		// It can be asked together with another one that has more files.
		let nothing = choice == Choice::Skip && found.others == 0;
		if choice == Choice::No || nothing {
			return self.step(id, Step::Cancelled);
		}
		if let Work::Send(Upload { answer, .. }) | Work::Fetch(Download { answer, .. }, _) = &mut transfer.work {
			*answer = Answer::new(found, choice == Choice::Skip);
		}
		self.start(id);
	}

	pub fn step(&mut self, id: Id, step: Step) {
		let Some(transfer) = self.transfers.get(id) else { return };
		let (name, count) = (transfer.name.clone(), transfer.work.count());
		let (mut file, mut package, mut opens, mut changed) = (None, None, None, Vec::new());
		let here = is_here(&transfer.work);
		let message = match (&step, &transfer.work) {
			(Step::Runs(..), _) => None,
			(Step::Done(ended), Work::Send(_)) => Some(text::sentences([&transfer.did(&ended.done), &ended.more])),
			(Step::Done(..), Work::Install(package)) => {
				self.files.copies.discard(&package.path);
				Some(text::installed(&name))
			}
			(Step::Done(ended), Work::Fetch(download, After::Keep)) => {
				file = Some(download.first());
				Some(text::sentences([&transfer.did(&ended.done), &ended.more]))
			}
			(Step::Done(..), Work::Fetch(download, After::Open)) => {
				Copies::lock(&download.first());
				opens = Some(download.first());
				Some(text::opened(&name))
			}
			(Step::Done(..), Work::Fetch(download, After::Install)) => {
				Copies::lock(&download.first());
				package = Some(download.first());
				None
			}
			(Step::Done(ended), Work::Delete(_)) => Some(text::sentences([&text::deleted(&name, count), &ended.more])),
			(Step::Exists(found), _) => Some(text::exists(found, here)),
			(Step::Recount(_), _) => Some(text::RECOUNT.to_owned()),
			(Step::Unsafe(_), _) => Some(text::unsafe_programs(&name)),
			(Step::Ask(_), _) => Some(text::not_installed_yet(&name)),
			(Step::Cancelled, _) => Some(text::cancelled(&name, count)),
			(Step::Failed(why), _) => Some(format!("{name}: {why}")),
		};
		if !matches!(step, Step::Runs(..)) {
			// It may have changed a part of it before it failed.
			match &transfer.work {
				Work::Send(upload) => changed.push(upload.folder.clone()),
				Work::Delete(removal) => changed.clone_from(&removal.paths),
				Work::Install(_) => changed.extend(VitaPath::parse("ux0:app").ok()),
				Work::Fetch(..) => {}
			}
		}
		match &step {
			Step::Exists(found) if self.tab == Tab::Files => self.ask_to_replace(id, found.clone(), here),
			Step::Recount(tally) => {
				if let Work::Delete(removal) = &transfer.work {
					let doomed = Doomed::again(id, removal.paths.clone(), *tally);
					self.questions.push_back(Question::Delete(doomed));
				}
			}
			Step::Unsafe(findings) => {
				let question = Question::Unsafe(id, name.clone(), findings.clone());
				self.questions.push_back(question);
			}
			Step::Ask(package) => {
				let package = Package::clone(package);
				self.questions.push_back(Question::Package(package, Some(id)));
			}
			_ => {}
		}
		if let Some(transfer) = self.transfers.get(id) {
			transfer.step = Some(step);
		}
		if let Some(message) = message {
			self.say(message);
			self.message.file = file;
		}
		if let Some(copy) = opens {
			self.open_copy(name, copy);
		}
		if let Some(package) = package {
			self.inspect(package);
		}
		self.files_changed(&changed);
	}

	/// Ask the daemon now and then, while somebody looks.
	fn ask_daemon(&mut self, ui: &Ui) {
		if self.transfers.asked.is_none_or(|asked| asked.elapsed() >= ASK) {
			self.transfers.asked = Some(Instant::now());
			let daemon = self.daemon.clone();
			self.tell.run(move || Event::Daemon(daemon()));
		}
		ui.ctx().request_repaint_after(ASK);
	}

	/// Files that were saved on the drive and are not on the console.
	fn failed_saves(&self, ui: &mut Ui) {
		let failed = self.transfers.daemon.iter().flat_map(|status| &status.failed_uploads);
		for (i, save) in failed.enumerate() {
			if i == 0 {
				ui.label(RichText::new(text::FAILED_SAVES).color(board(ui).fault));
			}
			entry(ui, Glyph::File, |ui| {
				sides(
					ui,
					|ui| drop(ui.label(text::failed_save(&save.path, &save.file))),
					|ui| {
						if kit::plain(ui, true, text::SHOW_IN_FOLDER).clicked() {
							open(save.file.parent().unwrap_or(&save.file));
						}
					},
				);
			});
		}
	}

	/// What can be sent, and the folders that go with it.
	fn transfer_actions(&mut self, ui: &mut Ui, folder: bool) {
		let keys = ui.format_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::O));
		let send = Button::new(text::SEND_FILES).shortcut_text(keys);
		if kit::button(ui, Kind::Plain, folder, send).clicked() {
			self.transfers.pick(Pick::Files(None));
		}
		if kit::plain(ui, folder, text::SEND_FOLDER).clicked() {
			self.transfers.pick(Pick::Folder(None));
		}
		if kit::plain(ui, true, text::INSTALL).clicked() {
			self.transfers.pick(Pick::Package);
		}
		ui.add_space(8.0);
		if cfg!(target_os = "linux") {
			let consoles = self.transfers.daemon.iter().flat_map(|status| &status.consoles);
			let mount = consoles.filter_map(|console| console.mount.as_deref()).next();
			let drive = kit::plain(ui, mount.is_some(), text::OPEN_DRIVE);
			if let Some(mount) = mount.filter(|_| drive.on_disabled_hover_text(text::NO_DRIVE).clicked()) {
				open(mount);
			}
		}
		if kit::plain(ui, true, text::OPEN_CAPTURES).clicked() {
			// It exists only after the first photo.
			let _ = std::fs::create_dir_all(&self.captures);
			open(&self.captures);
		}
	}

	pub fn transfers_tab(&mut self, ui: &mut Ui) {
		self.ask_daemon(ui);
		let folder = VitaPath::parse(self.transfers.folder.trim_end_matches('/'));
		kit::header(ui, text::TRANSFERS, |ui| self.transfer_actions(ui, folder.is_ok()));
		let mut act = None;
		let margin = Margin::symmetric(kit::MARGIN as i8, 10);
		Frame::new().inner_margin(margin).show(ui, |ui| {
			ui.horizontal(|ui| {
				let name = ui.label(RichText::new(text::DESTINATION).font(look::medium(15.0)));
				let width = (ui.available_width() - 130.0).clamp(80.0, 360.0);
				kit::field(ui, &mut self.transfers.folder, width, "", folder.is_err()).labelled_by(name.id);
				let over = |t: &Transfer| matches!(t.step, Some(Step::Done(..) | Step::Cancelled | Step::Failed(_)));
				let some = self.transfers.rows.iter().any(over) || !self.transfers.choosing.is_empty();
				if kit::plain(ui, some, text::CLEAR).clicked() {
					self.transfers.rows.retain(|t| !over(t));
					self.transfers.choosing.clear();
				}
			});
			if let Err(e) = &folder {
				ui.colored_label(board(ui).fault, text::bad_folder(&e.to_string()));
			}
			ui.add_space(4.0);
			ScrollArea::vertical()
				.animated(false)
				.auto_shrink(false)
				.show(ui, |ui| {
					self.failed_saves(ui);
					let transfers = &self.transfers.rows;
					let shows = WidgetId::unique(transfers.is_empty());
					let light = motion::fresh(ui.ctx(), WidgetId::unique("transfers"), shows);
					motion::drawn(ui, Vec2::ZERO, light, |ui| {
						if transfers.is_empty() {
							let how = if can_drop() { text::DROP_HERE } else { "" };
							kit::empty(ui, Glyph::Transfers, text::NOTHING_SENT, how, |_| {});
						}
						// The newest is on top.
						let ids = transfers
							.iter()
							.rev()
							.map(|transfer| WidgetId::unique(("transfer", transfer.row)));
						motion::rows(ui, ids, |ui, i| {
							let transfer = &transfers[transfers.len() - 1 - i];
							// A new row on top must not take the focus or a click of this one, or give it to another.
							let place = UiBuilder::new().scope_id(WidgetId::unique(("transfer", transfer.id)));
							if let Some(a) = ui.scope_builder(place, |ui| row(ui, transfer)).inner {
								act = Some((transfer.id, a));
							}
						});
					});
				});
		});
		let Some((id, act)) = act else { return };
		let Some(transfer) = self.transfers.get(id) else { return };
		match act {
			Act::Cancel => {
				transfer.cancel.store(true, Ordering::Relaxed);
				if transfer.step.is_none() {
					transfer.step = Some(Step::Cancelled);
				}
			}
			Act::Again => self.again(id),
			Act::Answer(choice) => self.replace(id, choice),
		}
	}

	/// Files that are held over the window, or let go on it.
	pub fn drops(&mut self, ctx: &Context) {
		let (over, dropped) = ctx.input(|i| (!i.raw.hovered_files.is_empty(), i.raw.dropped_files.clone()));
		// The folder that shows takes them, not the one that the Transfers tab names.
		let explorer = self.tab == Tab::Files && self.facts.info().is_some();
		if over {
			let text = if explorer {
				text::drop_in(self.files.path())
			} else {
				text::drop_files(&self.transfers.folder)
			};
			kit::drop_here(ctx, &text);
		}
		let paths: Vec<_> = dropped.into_iter().map(|file| file.path().to_owned()).collect();
		if explorer {
			self.drop_into(ctx, paths);
		} else if !paths.is_empty() {
			self.receive(paths, None);
		}
	}

	/// Open the system's file dialog, when it was asked for.
	pub fn choose_files(&mut self, frame: &eframe::Frame) {
		// A test answers in the place of the dialog.
		if cfg!(test) {
			return;
		}
		let Some(pick) = self.transfers.picked() else { return };
		let number = self.console.known();
		let about = move |event| Event::About(number, Box::new(event));
		// The folder that the Transfers tab names is for any console.
		let picked = move |paths, to: Option<VitaPath>| match to {
			Some(_) => about(Event::Picked(paths, to)),
			None => Event::Picked(paths, None),
		};
		let dialog = rfd::AsyncFileDialog::new().set_parent(frame);
		let paths = |files: Option<Vec<rfd::FileHandle>>| -> Vec<PathBuf> {
			files.into_iter().flatten().map(|f| f.path().to_owned()).collect()
		};
		// The dialog is made here, because macOS wants that, and waited for elsewhere.
		match pick {
			Pick::Files(to) => {
				let chosen = dialog.pick_files();
				self.tell
					.run(move || picked(paths(futures_lite::future::block_on(chosen)), to));
			}
			Pick::Folder(to) => {
				let chosen = dialog.pick_folders();
				self.tell
					.run(move || picked(paths(futures_lite::future::block_on(chosen)), to));
			}
			Pick::Package => {
				let chosen = dialog.add_filter("VPK", &["vpk", "VPK"]).pick_files();
				self.tell
					.run(move || Event::Picked(paths(futures_lite::future::block_on(chosen)), None));
			}
			Pick::Target(from) => {
				let chosen = dialog.pick_folder();
				self.tell.run(move || {
					let to = futures_lite::future::block_on(chosen).map(|folder| folder.path().to_owned());
					about(Event::Target(from, to))
				});
			}
		}
	}
}

fn file_name(path: &Path) -> String {
	text::name(&path.file_name().unwrap_or(path.as_os_str()).to_string_lossy())
}

/// Whether its files come to this computer.
fn is_here(work: &Work) -> bool {
	matches!(work, Work::Fetch(..))
}

/// The window library does not take files that are dropped under Wayland.
pub fn can_drop() -> bool {
	!cfg!(target_os = "linux") || std::env::var_os("WAYLAND_DISPLAY").is_none_or(|name| name.is_empty())
}

/// A thing in a list: its glyph, then what there is about it, and a line below.
fn entry(ui: &mut Ui, glyph: Glyph, add: impl FnOnce(&mut Ui)) {
	ui.horizontal_top(|ui| {
		let (place, _) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::hover());
		kit::Thumb::Glyph(glyph).paint(ui, place);
		ui.vertical(add);
	});
	let (place, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
	let line = Stroke::new(1.0, board(ui).line);
	ui.painter().hline(place.x_range(), place.center().y, line);
}

/// Text, and the buttons at its right.
fn sides(ui: &mut Ui, text: impl FnOnce(&mut Ui), buttons: impl FnOnce(&mut Ui)) {
	let sides = Sides::new().shrink_left().wrap_mode(TextWrapMode::Wrap);
	let text = |ui: &mut Ui| {
		// In line with the glyph and the buttons.
		ui.add_space(4.0);
		text(ui);
	};
	sides.show(ui, |ui| drop(ui.vertical(text)), buttons);
}

fn row(ui: &mut Ui, transfer: &Transfer) -> Option<Act> {
	let mut act = None;
	let mut offer = |ui: &mut Ui, kind, name: &str, what| {
		let button = kit::button(ui, kind, true, Button::new(name));
		if button.clicked() {
			act = Some(what);
		}
		button
	};
	let name = &transfer.name;
	entry(ui, transfer.glyph, |ui| {
		sides(
			ui,
			|ui| {
				ui.label(RichText::new(name).strong());
				let colour = board(ui).silk_dim;
				let dim = |text: String| RichText::new(text).color(colour);
				match &transfer.step {
					None => drop(ui.label(dim(text::WAITS.into()))),
					Some(Step::Runs(file, progress)) => {
						let part = progress.done as f32 / progress.total.max(1) as f32;
						let width = ui.available_width().min(420.0);
						kit::progress(ui, width, Flow::Part(part), name);
						ui.label(dim(match transfer.work {
							Work::Delete(_) => text::deletes(file, progress.done, progress.total),
							_ => text::progress(file, progress.done, progress.total),
						}));
					}
					Some(Step::Done(Ended { done, more, .. })) => {
						// The name above names all of it.
						let said = match transfer.work {
							Work::Send(_) | Work::Fetch(..) if done.len() < transfer.work.count() => transfer.did(done),
							_ => text::DONE.to_owned(),
						};
						ui.label(dim(text::sentences([&said, more])));
					}
					Some(Step::Exists(found)) => {
						let here = is_here(&transfer.work);
						ui.label(text::exists(found, here));
						clashes(ui, found, here, SHOWN);
						if found.untimed() {
							ui.label(text::UNTIMED);
						}
					}
					Some(Step::Recount(_)) => drop(ui.label(text::RECOUNT)),
					Some(Step::Unsafe(_)) => drop(ui.label(text::unsafe_programs(name))),
					Some(Step::Ask(_)) => drop(ui.label(text::not_installed_yet(name))),
					Some(Step::Cancelled) => {
						let text = match transfer.work {
							Work::Send(_) => text::CANCELLED_FILES,
							Work::Install(_) => text::CANCELLED,
							Work::Fetch(..) => text::CANCELLED_COPY,
							Work::Delete(_) => text::NOTHING_DELETED,
						};
						ui.label(dim(text.into()));
					}
					Some(Step::Failed(why)) => drop(ui.colored_label(board(ui).fault, why)),
				}
			},
			|ui| match &transfer.step {
				None | Some(Step::Runs(..)) => drop(offer(ui, Kind::Plain, text::CANCEL, Act::Cancel)),
				// The harmless answer takes the place of the button that ended the transfer.
				Some(Step::Exists(found)) => {
					if !found.came {
						offer(ui, Kind::Plain, text::CANCEL, Act::Answer(Choice::No));
					}
					if found.came || found.can_skip() {
						offer(ui, Kind::Plain, text::SKIP, Act::Answer(Choice::Skip)).on_hover_text(text::SKIP_HINT);
					}
					let (kind, yes) = if found.files.is_empty() {
						(Kind::Gold, text::ADD_NOW)
					} else {
						(Kind::Danger, text::REPLACE_NOW)
					};
					offer(ui, kind, yes, Act::Answer(Choice::Yes));
				}
				Some(Step::Cancelled | Step::Failed(_)) => {
					offer(ui, Kind::Plain, text::TRY_AGAIN, Act::Again);
				}
				Some(Step::Done(..) | Step::Recount(_) | Step::Unsafe(_) | Step::Ask(_)) => {}
			},
		);
	});
	act
}
