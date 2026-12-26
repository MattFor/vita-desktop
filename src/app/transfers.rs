//! The Transfers tab: files and packages on their way to the console.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use eframe::egui::{
	Button, Context, Frame, Key, KeyboardShortcut, Margin, Modifiers, RichText, ScrollArea, Sense, Sides, Stroke,
	TextWrapMode, Ui, Vec2,
};
use vita_formats::Level;
use vita_link::VitaPath;

use super::kit::{self, Flow, Glyph, Kind};
use super::look::{self, board};
use super::questions::Question;
use super::{App, Event, open};
use crate::console::{Id, Job, Package, Step, Upload};
use crate::text;

/// How often the daemon is asked.
const ASK: Duration = Duration::from_secs(3);

/// What to choose in the system's file dialog.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Pick {
	Files,
	Folder,
	Package,
}

enum Work {
	Send(Upload),
	Install(Package),
}

struct Transfer {
	id: Id,
	name: String,
	glyph: Glyph,
	work: Work,
	cancel: Arc<AtomicBool>,
	/// `None` while it waits for the ones before it.
	step: Option<Step>,
}

pub struct Transfers {
	rows: Vec<Transfer>,
	last: Id,
	/// Packages that the console thread still looks at. They have no row yet.
	looks: usize,
	/// The folder on the console, as it is typed.
	folder: String,
	pick: Option<Pick>,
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

	/// The name of what is on its way.
	pub fn running(&self) -> Option<&str> {
		let running = |t: &&Transfer| matches!(t.step, Some(Step::Runs(..)));
		self.rows.iter().find(running).map(|t| t.name.as_str())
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

	pub fn cancel_all(&self) {
		for transfer in &self.rows {
			transfer.cancel.store(true, Ordering::Relaxed);
		}
	}
}

/// What a click on a row asks for.
enum Act {
	Cancel,
	Again,
	Replace,
	Forget,
}

impl App {
	/// Send files and folders; look at packages first.
	pub fn receive(&mut self, paths: Vec<PathBuf>) {
		for path in paths {
			let package = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("vpk")) && path.is_file();
			if package {
				self.transfers.looks += 1;
				self.console.send(Job::Inspect(path));
				continue;
			}
			match VitaPath::parse(self.transfers.folder.trim_end_matches('/')) {
				Ok(folder) => {
					let glyph = if path.is_dir() { Glyph::Folder } else { Glyph::File };
					let upload = Upload {
						from: path.clone(),
						folder,
						replace: Vec::new(),
						accepted: false,
					};
					self.queue(file_name(&path), glyph, Work::Send(upload));
				}
				Err(e) => self.say(text::bad_folder(&e.to_string())),
			}
		}
	}

	/// A package was looked at: install it, unless there is something to ask or to say.
	pub fn package(&mut self, package: Result<Package, String>) {
		self.transfers.looks = self.transfers.looks.saturating_sub(1);
		match package {
			Ok(package) if package.asks() => self.questions.push_back(Question::Package(package, None)),
			Ok(package) => self.install(package),
			Err(why) => self.say(why),
		}
	}

	pub fn install(&mut self, package: Package) {
		if package.level() < Some(Level::Error) {
			self.queue(package.name.clone(), Glyph::Package, Work::Install(package));
		}
	}

	fn queue(&mut self, name: String, glyph: Glyph, work: Work) {
		self.transfers.last += 1;
		let id = self.transfers.last;
		self.transfers.rows.push(Transfer {
			id,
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
		};
		self.console.send(job);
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

	pub fn step(&mut self, id: Id, step: Step) {
		let Some(transfer) = self.transfers.get(id) else { return };
		let name = transfer.name.clone();
		let message = match (&step, &transfer.work) {
			(Step::Runs(..), _) => None,
			(Step::Done(more), Work::Send(_)) => Some(format!("{} {more}", text::sent(&name)).trim_end().to_owned()),
			(Step::Done(_), Work::Install(_)) => Some(text::installed(&name)),
			(Step::Exists(paths), _) => Some(text::exists(paths)),
			(Step::Recount(_), _) => None,
			(Step::Unsafe(_), _) => Some(text::unsafe_programs(&name)),
			(Step::Ask(_), _) => Some(text::not_installed_yet(&name)),
			(Step::Cancelled, _) => Some(text::cancelled(&name)),
			(Step::Failed(why), _) => Some(format!("{name}: {why}")),
		};
		match &step {
			Step::Unsafe(findings) => self.questions.push_back(Question::Unsafe(id, name, findings.clone())),
			Step::Ask(package) => {
				let package = Package::clone(package);
				self.questions.push_back(Question::Package(package, Some(id)));
			}
			_ => {}
		}
		transfer.step = Some(step);
		if let Some(message) = message {
			self.say(message);
		}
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
			self.transfers.pick(Pick::Files);
		}
		if kit::plain(ui, folder, text::SEND_FOLDER).clicked() {
			self.transfers.pick(Pick::Folder);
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
				let over = |t: &Transfer| matches!(t.step, Some(Step::Done(_) | Step::Cancelled | Step::Failed(_)));
				if kit::plain(ui, self.transfers.rows.iter().any(over), text::CLEAR).clicked() {
					self.transfers.rows.retain(|t| !over(t));
				}
			});
			if let Err(e) = &folder {
				ui.colored_label(board(ui).fault, text::bad_folder(&e.to_string()));
			}
			ui.add_space(4.0);
			self.failed_saves(ui);
			if self.transfers.rows.is_empty() {
				let how = if can_drop() { text::DROP_HERE } else { "" };
				kit::empty(ui, Glyph::Transfers, text::NOTHING_SENT, how, |_| {});
				return;
			}
			ScrollArea::vertical()
				.animated(false)
				.auto_shrink(false)
				.show(ui, |ui| {
					// The newest is on top.
					for transfer in self.transfers.rows.iter().rev() {
						// A new row on top must not give the focus or a click of this one to another.
						if let Some(a) = ui.push_id(transfer.id, |ui| row(ui, transfer)).inner {
							act = Some((transfer.id, a));
						}
					}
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
			Act::Again => self.start(id),
			Act::Replace => {
				if let (Work::Send(upload), Some(Step::Exists(paths))) = (&mut transfer.work, &transfer.step) {
					upload.replace.clone_from(paths);
				}
				self.start(id);
			}
			Act::Forget => self.transfers.rows.retain(|t| t.id != id),
		}
	}

	/// Files that are held over the window, or let go on it.
	pub fn drops(&mut self, ctx: &Context) {
		let (over, dropped) = ctx.input(|i| (!i.raw.hovered_files.is_empty(), i.raw.dropped_files.clone()));
		if over {
			kit::drop_here(ctx, &text::drop_files(&self.transfers.folder));
		}
		let paths: Vec<_> = dropped.into_iter().map(|file| file.path().to_owned()).collect();
		if !paths.is_empty() {
			self.receive(paths);
		}
	}

	/// Open the system's file dialog, when it was asked for.
	pub fn choose_files(&mut self, frame: &eframe::Frame) {
		let Some(pick) = self.transfers.pick.take() else { return };
		let dialog = rfd::AsyncFileDialog::new().set_parent(frame);
		let paths = |files: Option<Vec<rfd::FileHandle>>| -> Vec<PathBuf> {
			files.into_iter().flatten().map(|f| f.path().to_owned()).collect()
		};
		// The dialog is made here, because macOS wants that, and waited for elsewhere.
		match pick {
			Pick::Files => {
				let chosen = dialog.pick_files();
				self.tell
					.run(move || Event::Picked(paths(futures_lite::future::block_on(chosen))));
			}
			Pick::Folder => {
				let chosen = dialog.pick_folders();
				self.tell
					.run(move || Event::Picked(paths(futures_lite::future::block_on(chosen))));
			}
			Pick::Package => {
				let chosen = dialog.add_filter("VPK", &["vpk", "VPK"]).pick_files();
				self.tell
					.run(move || Event::Picked(paths(futures_lite::future::block_on(chosen))));
			}
		}
	}
}

fn file_name(path: &Path) -> String {
	path.file_name()
		.unwrap_or(path.as_os_str())
		.to_string_lossy()
		.into_owned()
}

/// The window library does not take files that are dropped under Wayland.
fn can_drop() -> bool {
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
	sides.show(ui, |ui| drop(ui.vertical(text)), buttons);
}

fn row(ui: &mut Ui, transfer: &Transfer) -> Option<Act> {
	let mut act = None;
	let mut offer = |ui: &mut Ui, kind, name: &str, what| {
		if kit::button(ui, kind, true, Button::new(name)).clicked() {
			act = Some(what);
		}
	};
	let name = &transfer.name;
	entry(ui, transfer.glyph, |ui| {
		sides(
			ui,
			|ui| {
				ui.add_space(4.0);
				ui.label(RichText::new(name).strong());
				let colour = board(ui).silk_dim;
				let dim = |text: String| RichText::new(text).color(colour);
				match &transfer.step {
					None => drop(ui.label(dim(text::WAITS.into()))),
					Some(Step::Runs(file, progress)) => {
						let part = progress.done as f32 / progress.total.max(1) as f32;
						let width = ui.available_width().min(420.0);
						kit::progress(ui, width, Flow::Part(part), name);
						ui.label(dim(text::progress(file, progress.done, progress.total)));
					}
					Some(Step::Done(more)) => drop(ui.label(dim(format!("{} {more}", text::DONE)))),
					Some(Step::Exists(paths)) => drop(ui.label(text::exists(paths))),
					Some(Step::Recount(_)) => {}
					Some(Step::Unsafe(_)) => drop(ui.label(text::unsafe_programs(name))),
					Some(Step::Ask(_)) => drop(ui.label(text::not_installed_yet(name))),
					Some(Step::Cancelled) => {
						let text = match transfer.work {
							Work::Send(_) => text::CANCELLED_FILES,
							Work::Install(_) => text::CANCELLED,
						};
						ui.label(dim(text.into()));
					}
					Some(Step::Failed(why)) => drop(ui.colored_label(board(ui).fault, why)),
				}
			},
			|ui| match &transfer.step {
				None | Some(Step::Runs(..)) => offer(ui, Kind::Plain, text::CANCEL, Act::Cancel),
				Some(Step::Exists(paths)) => {
					offer(ui, Kind::Plain, text::SKIP, Act::Forget);
					offer(ui, Kind::Gold, &text::replace(paths.len()), Act::Replace);
				}
				Some(Step::Cancelled | Step::Failed(_)) => offer(ui, Kind::Plain, text::TRY_AGAIN, Act::Again),
				Some(Step::Done(_) | Step::Recount(_) | Step::Unsafe(_) | Step::Ask(_)) => {}
			},
		);
	});
	act
}
