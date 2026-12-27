//! Questions before something is replaced, removed or ended, and what is wrong with a package.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use eframe::egui::{Button, Context, Id as WidgetId, Key, RichText, ScrollArea, Ui};
use jiff::tz::TimeZone;
use vita_formats::{Finding, Level};
use vita_link::{TitleId, VitaPath};

use super::App;
use super::kit::{self, Glyph, Kind};
use super::look::board;
use super::transfers::Work;
use crate::console::files::{Found, Removal};
use crate::console::{FINDINGS, Id, Job, Package, Step};
use crate::files::Tally;
use crate::state::Wifi;
use crate::text;

/// How many seconds a question shows before an answer counts. A second click or a held key is for what was there before.
const READ: f64 = 0.5;

/// The question that shows.
pub struct Shown {
	since: f64,
	/// It can be answered.
	pub ready: bool,
}

/// Something the user has to agree to. The first of the queue shows.
pub enum Question {
	/// Remove this application, which has this name.
	Remove(TitleId, String),
	Restart,
	/// Install this package, or only read why not. It may have a row in the transfers.
	Package(Package, Option<Id>),
	/// Send this, though its programs are unsafe.
	Unsafe(Id, String, Vec<Finding>),
	/// Quit while files are sent.
	Quit,
	/// Connect to a console on Wi-Fi.
	Wifi,
	Delete(Doomed),
	/// What becomes of the files that these transfers found, on this computer or on the console.
	Replace(Vec<Id>, Found, bool),
}

/// An answer.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Choice {
	Yes,
	/// Leave the files that exist, and transfer all others.
	Skip,
	No,
}

/// What the user wants to delete.
pub struct Doomed {
	paths: Vec<VitaPath>,
	/// The count that looks how much it is; 0 before it began.
	ticket: u64,
	/// So much was counted.
	tally: Tally,
	/// Whether that is all, or why it cannot be counted.
	counted: Option<Result<(), String>>,
	/// It was asked before, for this transfer, and is not the same any more.
	row: Option<Id>,
}

impl Doomed {
	/// The user agreed already, but to delete something else.
	pub fn again(row: Id, paths: Vec<VitaPath>, tally: Tally) -> Self {
		Self {
			paths,
			ticket: 0,
			tally,
			counted: Some(Ok(())),
			row: Some(row),
		}
	}

	fn words(&self) -> Words<'_> {
		let names = self.paths.iter().map(VitaPath::name);
		let mut text = vec![text::from_folder(&self.paths)];
		let mut yes = None;
		match &self.counted {
			None => text.push(text::counting(&self.tally)),
			Some(Ok(())) => {
				if self.row.is_some() {
					text.push(text::RECOUNT.to_owned());
				}
				text.push(text::goes(&self.tally));
				if self.tally.untimed {
					text.push(text::UNTIMED.to_owned());
				}
				yes = Some(text::DELETE_NOW);
			}
			Some(Err(why)) => text.push(text::not_counted(why)),
		}
		if self.paths.iter().any(is_app) {
			text.push(text::ICON_STAYS.to_owned());
		}
		Words {
			title: text::delete_title(names),
			text,
			yes,
			..Words::default()
		}
	}
}

/// Whether this is the whole folder of an application.
fn is_app(path: &VitaPath) -> bool {
	path.parent()
		.is_some_and(|folder| folder.as_str().eq_ignore_ascii_case("ux0:app"))
}

/// What a question looks like. Without `yes`, there is nothing to agree to.
struct Words<'a> {
	title: String,
	text: Vec<String>,
	findings: &'a [Finding],
	/// What exists, and whether that is on this computer.
	found: Option<(&'a Found, bool)>,
	yes: Option<&'static str>,
	/// It can be answered with [`Choice::Skip`] too.
	skip: bool,
	no: &'static str,
	kind: Kind,
}

impl Default for Words<'_> {
	fn default() -> Self {
		Self {
			title: String::new(),
			text: Vec::new(),
			findings: &[],
			found: None,
			yes: None,
			skip: false,
			no: text::CANCEL,
			kind: Kind::Danger,
		}
	}
}

impl Question {
	fn words(&self) -> Words<'_> {
		let plain = |title: String, text: String, yes| Words {
			title,
			text: vec![text],
			yes: Some(yes),
			..Words::default()
		};
		match self {
			Self::Remove(id, name) => plain(
				text::remove_title(name),
				text::remove_text(id.as_str()),
				text::REMOVE_NOW,
			),
			Self::Restart => plain(text::RESTART_TITLE.into(), text::RESTART_TEXT.into(), text::RESTART_NOW),
			Self::Quit => plain(text::QUIT_TITLE.into(), text::QUIT_TEXT.into(), text::QUIT),
			Self::Wifi => Words {
				title: text::WIFI.into(),
				yes: Some(text::CONNECT),
				kind: Kind::Gold,
				..Words::default()
			},
			Self::Unsafe(_, name, findings) => Words {
				title: text::send_title(name),
				text: vec![text::UNSAFE.into()],
				findings,
				yes: Some(text::SEND_ANYWAY),
				..Words::default()
			},
			Self::Package(package, _) => package_words(package),
			Self::Delete(doomed) => doomed.words(),
			Self::Replace(_, found, here) => {
				let adds = found.files.is_empty();
				let mut text = vec![text::exists(found, *here)];
				if found.untimed() {
					text.push(text::UNTIMED.to_owned());
				}
				Words {
					title: text::replace_title(found),
					text,
					found: Some((found, *here)),
					yes: Some(if adds { text::ADD_NOW } else { text::REPLACE_NOW }),
					skip: found.can_skip(),
					no: if found.came { text::SKIP } else { text::CANCEL },
					kind: if adds { Kind::Gold } else { Kind::Danger },
					..Words::default()
				}
			}
		}
	}
}

fn package_words(package: &Package) -> Words<'_> {
	let (mut title, mut text, mut yes) = (text::install_title(&package.name), Vec::new(), Some(text::INSTALL_NOW));
	match package.level() {
		Some(level @ (Level::Danger | Level::Error)) => {
			title = text::cannot_install(&package.name);
			let why = if level == Level::Danger {
				text::BRICKS
			} else {
				text::DOES_NOT_WORK
			};
			text.push(why.to_owned());
			yes = None;
		}
		_ => {
			if let Some(installed) = &package.installed {
				text.push(text::replaces(&package.id, installed, &package.version));
				yes = Some(text::REPLACE_NOW);
			}
		}
	}
	if !package.findings.is_empty() {
		text.push(text::FINDINGS.to_owned());
	}
	Words {
		title,
		text,
		findings: &package.findings,
		no: if yes.is_some() { text::CANCEL } else { text::CLOSE },
		yes,
		kind: Kind::Gold,
		..Words::default()
	}
}

/// Write both versions of the files that exist, and how many more there are.
pub fn clashes(ui: &mut Ui, found: &Found, here: bool, most: usize) {
	let (files, zone) = (&found.files, TimeZone::system());
	for clash in files.iter().take(most) {
		if files.len() > 1 || !found.folders.is_empty() {
			ui.add_space(4.0);
			ui.label(RichText::new(text::name(&clash.name)).strong());
		}
		for (side, stamp) in text::sides(here).into_iter().zip([clash.old, clash.new]) {
			ui.label(RichText::new(format!("{side}: {}", text::stamp(&stamp, &zone))).color(board(ui).silk_dim));
		}
	}
	if files.len() > most {
		ui.label(text::more(files.len() - most));
	}
	if files
		.iter()
		.any(|clash| clash.old.modified.is_some() && clash.new.modified.is_some())
	{
		ui.label(RichText::new(text::OWN_CLOCK).color(board(ui).silk_dim));
	}
}

/// Write what was found in a file.
pub fn findings(ui: &mut Ui, findings: &[Finding]) {
	for finding in findings {
		ui.horizontal_wrapped(|ui| {
			let level = RichText::new(text::level(finding.level));
			ui.label(match finding.level {
				Level::Warning => level.strong(),
				Level::Error | Level::Danger => level.color(board(ui).fault),
			});
			ui.label(text::full_stop(&finding.text));
		});
	}
}

impl App {
	pub fn ask_to_restart(&mut self) {
		self.questions.push_back(Question::Restart);
	}

	pub fn ask_to_quit(&mut self) {
		if !self.questions.iter().any(|q| matches!(q, Question::Quit)) {
			self.questions.push_front(Question::Quit);
			self.shown = None;
		}
	}

	/// The console went away with everything that was asked about it. No answer reaches the next one.
	pub fn forget_questions(&mut self) {
		let keeps = |question: &Question| matches!(question, Question::Quit | Question::Wifi);
		if !self.questions.front().is_none_or(keeps) {
			self.shown = None;
		}
		let (kept, gone) = self.questions.drain(..).partition::<VecDeque<_>, _>(keeps);
		self.questions = kept;
		for question in &gone {
			if let Question::Package(package, _) = question {
				self.files.copies.discard(&package.path);
			}
		}
		if self.transfers.forget_questions() || !gone.is_empty() {
			self.say(text::OTHER_CONNECTION);
		}
	}

	/// Ask before these are deleted. The question can be answered when everything is counted.
	pub fn ask_to_delete(&mut self, paths: Vec<VitaPath>) {
		if let Some(why) = self.transfers.uncopied(&paths) {
			return self.say(why);
		}
		self.questions.push_back(Question::Delete(Doomed {
			paths,
			ticket: 0,
			tally: Tally::default(),
			counted: None,
			row: None,
		}));
	}

	/// So much was counted. `false` when no question waits for it.
	pub fn counted(&mut self, ticket: u64, result: &Result<(Tally, bool), String>) -> bool {
		let found = self
			.questions
			.iter_mut()
			.enumerate()
			.find_map(|(i, question)| match question {
				Question::Delete(doomed) if doomed.ticket == ticket && doomed.row.is_none() => Some((i, doomed)),
				_ => None,
			});
		let Some((i, doomed)) = found else { return false };
		match result {
			Ok((tally, done)) => {
				doomed.tally = *tally;
				doomed.counted = done.then_some(Ok(()));
			}
			Err(why) => doomed.counted = Some(Err(why.clone())),
		}
		if i == 0 && doomed.counted.is_some() {
			// It says something else now, which takes time to read too.
			self.shown = None;
		}
		true
	}

	/// Ask before files are replaced, together with the ones that wait for the same answer.
	pub fn ask_to_replace(&mut self, id: Id, found: Found, here: bool) {
		let shows = self.shown.is_some() && self.questions.len() == 1;
		if let Some(Question::Replace(ids, all, side)) = self.questions.back_mut().filter(|_| !shows)
			&& (*side, all.came) == (here, found.came)
		{
			ids.push(id);
			all.add(found);
		} else {
			self.questions.push_back(Question::Replace(vec![id], found, here));
		}
	}

	/// Show the first question, of which so much is there, and do what the answer says.
	pub fn ask(&mut self, ctx: &Context, light: f32) {
		// Only the one that shows counts, because the console thread has one count at a time.
		if let Some(Question::Delete(doomed)) = self.questions.front_mut()
			&& doomed.ticket == 0
			&& doomed.counted.is_none()
		{
			doomed.ticket = self.console.count(doomed.paths.clone());
		}
		let Some(question) = self.questions.front() else {
			// A pass after the last question: until then nothing behind it can have the focus.
			if let Some(widget) = self.before.take() {
				if let Some(widget) = widget {
					ctx.memory_mut(|m| m.request_focus(widget));
				}
				self.files.take_focus();
				// A picture that comes back later takes it too.
				if widget.is_none() || !self.facts.playing(Instant::now()) {
					self.screen.take_focus();
				}
				ctx.request_repaint();
			}
			return;
		};
		let words = question.words();
		let now = ctx.input(|i| i.time);
		let first = self.shown.is_none();
		if first {
			self.before.get_or_insert_with(|| ctx.memory(|m| m.focused()));
		}
		let shown = self.shown.get_or_insert(Shown {
			since: now,
			ready: false,
		});
		let wifi = matches!(question, Question::Wifi);
		let address = match self.facts.wifi {
			Wifi::On(address) if wifi => Some(address),
			_ => None,
		};
		let tries = address.is_some();
		// Another text gets an area of its own, or it starts with the size and the scroll position of the last one.
		let area = WidgetId::unique(("question", shown.since.to_bits()));
		let modal = kit::question(ctx, area, light, &words.title, |ui| {
			for text in &words.text {
				ui.label(text);
			}
			if !words.findings.is_empty() {
				let height = (ctx.content_rect().height() - 260.0).max(60.0);
				ScrollArea::vertical()
					.animated(false)
					.max_height(height)
					.show(ui, |ui| findings(ui, words.findings));
			}
			if let Some((found, here)) = words.found.filter(|(found, _)| !found.files.is_empty()) {
				let height = (ctx.content_rect().height() - 300.0).max(60.0);
				ScrollArea::vertical()
					.animated(false)
					.auto_shrink([false, true])
					.max_height(height)
					.show(ui, |ui| clashes(ui, found, here, FINDINGS));
			}
			let go = wifi && self.wifi.form(ui, address, first);
			kit::answers(ui, |ui| {
				let yes = words
					.yes
					.map(|yes| kit::button(ui, words.kind, !tries, Button::new(yes)));
				let skip = words.skip.then(|| kit::plain(ui, true, text::SKIP));
				let no = kit::plain(ui, true, words.no);
				// The harmless answer has the focus first. All of Wi-Fi is harmless, and an empty field comes before it.
				if ui.memory(|m| m.focused().is_none()) || first && !(wifi && self.wifi.is_empty()) {
					yes.as_ref().filter(|_| wifi && !tries).unwrap_or(&no).request_focus();
				}
				if wifi {
					self.wifi.again(ui, tries);
				}
				if go || yes.is_some_and(|yes| yes.clicked()) {
					Some(Choice::Yes)
				} else if skip.is_some_and(|skip| skip.on_hover_text(text::SKIP_HINT).clicked()) {
					Some(Choice::Skip)
				} else {
					no.clicked().then_some(Choice::No)
				}
			})
		});
		let choice = if modal.should_close() {
			Some(Choice::No)
		} else {
			modal.inner
		};
		if !shown.ready {
			// Only now, so that the end of an earlier click is no answer.
			let keys = [Key::Enter, Key::Space, Key::Escape];
			let idle = ctx.input(|i| !i.pointer.any_down() && !keys.iter().any(|key| i.key_down(*key)));
			shown.ready = idle && now - shown.since >= READ;
			return ctx.request_repaint_after(Duration::from_secs_f64(READ));
		}
		let Some(choice) = choice else { return };
		let answer = choice == Choice::Yes;
		if wifi && answer {
			// It stays until the console answers.
			return self.answer_wifi();
		}
		self.shown = None;
		ctx.request_repaint();
		let Some(question) = self.questions.pop_front() else {
			return;
		};
		match question {
			Question::Unsafe(id, ..) => self.answer(id, answer),
			Question::Package(package, Some(id)) => match self.held(&package) {
				Some(why) if answer => self.step(id, Step::Failed(why)),
				_ => {
					if answer {
						self.transfers.agree(id, package);
					}
					self.answer(id, answer);
				}
			},
			Question::Replace(ids, ..) => ids.into_iter().for_each(|id| self.replace(id, choice)),
			Question::Delete(doomed) if !answer => {
				self.console.count(Vec::new());
				if let Some(id) = doomed.row {
					self.step(id, Step::Cancelled);
				}
			}
			Question::Delete(Doomed { paths, tally, row, .. }) => match (row, self.transfers.uncopied(&paths)) {
				(Some(id), Some(why)) => self.step(id, Step::Failed(why)),
				(None, Some(why)) => self.say(why),
				(Some(id), None) => {
					self.transfers.agree_to_delete(id, tally);
					self.answer(id, true);
				}
				(None, None) => {
					let name = text::names(paths.iter().map(VitaPath::name));
					self.queue(name, Glyph::Close, Work::Delete(Removal { paths, tally }));
				}
			},
			// Its copy is not needed any more.
			Question::Package(package, None) if !answer => self.files.copies.discard(&package.path),
			Question::Wifi if tries => self.leave_wifi(),
			Question::Wifi => {}
			_ if !answer => {}
			Question::Remove(id, _) => match self.uncopied_app(&id) {
				Some(why) => self.say(why),
				None => self.console.send(Job::Remove(id)),
			},
			Question::Restart => self.console.send(Job::Restart),
			Question::Package(package, None) => self.install(package),
			Question::Quit => {
				self.transfers.cancel_all();
				self.quit = true;
			}
		}
	}
}
