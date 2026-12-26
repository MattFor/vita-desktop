//! Questions before something is replaced, removed or ended, and what is wrong with a package.

use std::time::{Duration, Instant};

use eframe::egui::{Button, Context, Id as WidgetId, Key, RichText, ScrollArea};
use vita_formats::{Finding, Level};
use vita_link::TitleId;

use super::App;
use super::kit::{self, Kind};
use super::look::board;
use crate::console::{Id, Job, Package};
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
}

/// What a question looks like. Without `yes`, there is nothing to agree to.
struct Words<'a> {
	title: String,
	text: Vec<String>,
	findings: &'a [Finding],
	yes: Option<&'static str>,
	kind: Kind,
}

impl Question {
	fn words(&self) -> Words<'_> {
		let plain = |title: String, text: String, yes| Words {
			title,
			text: vec![text],
			findings: &[],
			yes: Some(yes),
			kind: Kind::Danger,
		};
		match self {
			Self::Remove(id, name) => plain(
				text::remove_title(name),
				text::remove_text(id.as_str()),
				text::REMOVE_NOW,
			),
			Self::Restart => plain(text::RESTART_TITLE.into(), text::RESTART_TEXT.into(), text::RESTART_NOW),
			Self::Quit => plain(text::QUIT_TITLE.into(), text::QUIT_TEXT.into(), text::QUIT),
			Self::Unsafe(_, name, findings) => Words {
				title: text::send_title(name),
				text: vec![text::UNSAFE.into()],
				findings,
				yes: Some(text::SEND_ANYWAY),
				kind: Kind::Danger,
			},
			Self::Package(package, _) => package_words(package),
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
		yes,
		kind: Kind::Gold,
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

	/// Show the first question, and do what the answer says.
	pub fn ask(&mut self, ctx: &Context) {
		let Some(question) = self.questions.front() else {
			// A pass after the last question: until then nothing behind it can have the focus.
			if let Some(widget) = self.before.take() {
				if let Some(widget) = widget {
					ctx.memory_mut(|m| m.request_focus(widget));
				}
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
		let modal = kit::question(ctx, WidgetId::unique("question"), &words.title, |ui| {
			for text in &words.text {
				ui.label(text);
			}
			if !words.findings.is_empty() {
				let height = (ctx.content_rect().height() - 260.0).max(60.0);
				ScrollArea::vertical()
					.animated(false)
					.max_height(height)
					.show(ui, |ui| {
						for finding in words.findings {
							ui.horizontal_wrapped(|ui| {
								let level = RichText::new(text::level(finding.level));
								ui.label(match finding.level {
									Level::Warning => level.strong(),
									Level::Error | Level::Danger => level.color(board(ui).fault),
								});
								ui.label(text::full_stop(&finding.text));
							});
						}
					});
			}
			kit::answers(ui, |ui| {
				let yes = words
					.yes
					.is_some_and(|yes| kit::button(ui, words.kind, true, Button::new(yes)).clicked());
				let no = kit::plain(ui, true, if words.yes.is_some() { text::CANCEL } else { text::CLOSE });
				// The harmless answer has the focus first.
				if ui.memory(|m| m.focused().is_none()) || first {
					no.request_focus();
				}
				if yes { Some(true) } else { no.clicked().then_some(false) }
			})
		});
		let answer = if modal.should_close() { Some(false) } else { modal.inner };
		if !shown.ready {
			// Only now, so that the end of an earlier click is no answer.
			let keys = [Key::Enter, Key::Space, Key::Escape];
			let idle = ctx.input(|i| !i.pointer.any_down() && !keys.iter().any(|key| i.key_down(*key)));
			shown.ready = idle && now - shown.since >= READ;
			return ctx.request_repaint_after(Duration::from_secs_f64(READ));
		}
		let Some(answer) = answer else { return };
		self.shown = None;
		ctx.request_repaint();
		let Some(question) = self.questions.pop_front() else {
			return;
		};
		match question {
			Question::Unsafe(id, ..) => self.answer(id, answer),
			Question::Package(package, Some(id)) => {
				if answer {
					self.transfers.agree(id, package);
				}
				self.answer(id, answer);
			}
			_ if !answer => {}
			Question::Remove(id, _) => self.console.send(Job::Remove(id)),
			Question::Restart => self.console.send(Job::Restart),
			Question::Package(package, None) => self.install(package),
			Question::Quit => {
				self.transfers.cancel_all();
				self.quit = true;
			}
		}
	}
}
