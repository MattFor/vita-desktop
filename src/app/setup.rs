//! The Set-up tab: what works, what to do about the rest, and how to prepare the console.

use std::time::Instant;

use eframe::egui::{
	Align, Button, Color32, Frame, Id, Label, Layout, Margin, Pos2, RichText, ScrollArea, Ui, Vec2, pos2, vec2,
};

use super::kit::{self, Kind, heading};
use super::look::board;
use super::{App, Remedy, motion};
use crate::console::Job;
use crate::state::Status;
use crate::text;

/// Lines that are longer than this are hard to read.
const MEASURE: f32 = 660.0;
/// The columns of the checks.
const NAME: f32 = 216.0;
const WORD: f32 = 96.0;

impl App {
	pub fn setup_tab(&mut self, ui: &mut Ui) {
		kit::header(ui, text::SET_UP, |_| {});
		let salt = "set-up";
		let area = ScrollArea::vertical().id_salt(salt).animated(false).auto_shrink(false);
		motion::scroll(ui, Id::unique(salt), area, |ui, area| {
			area.show(ui, |ui| {
				let margin = Margin {
					left: kit::MARGIN as i8,
					right: kit::MARGIN as i8,
					top: 0,
					bottom: 16,
				};
				Frame::new().inner_margin(margin).show(ui, |ui| {
					ui.set_width(ui.available_width());
					self.checks(ui);
					let aside = motion::slide(ui, Id::unique("guide"));
					motion::drawn(ui, aside, 1.0, |ui| {
						ui.scope(|ui| {
							ui.set_max_width(MEASURE.min(ui.available_width()));
							self.guide(ui);
						});
					});
				});
			})
		});
	}

	/// Everything below the checks.
	fn guide(&mut self, ui: &mut Ui) {
		self.about_vita(ui);
		heading(ui, text::WINDOW);
		let mut on = self.motion.on();
		let motion = kit::check(ui, &mut on, text::ANIMATIONS, true);
		if motion.changed()
			&& let Err(e) = self.motion.set(on)
		{
			self.say(text::not_saved(&e.to_string()));
		}
		heading(ui, text::PLUGINS);
		for line in text::PLUGINS_TEXT {
			ui.label(line);
		}
		for page in text::PLUGIN_PAGES {
			ui.hyperlink_to(RichText::new(page).underline(), page);
		}
		self.code(ui, text::CONFIG);
		if cfg!(target_os = "linux") {
			heading(ui, text::LINUX_ACCESS);
			ui.label(text::LINUX_ACCESS_TEXT);
			self.code(ui, text::UDEV_RULE);
		}
		self.key_table(ui);
		self.log(ui);
	}

	/// The checks are pads on one trace, which is live between two that are good.
	fn checks(&mut self, ui: &mut Ui) {
		heading(ui, text::CHECKS);
		let board = board(ui);
		let wide = ui.available_width() > kit::GUTTER + NAME + WORD + 220.0;
		ui.spacing_mut().item_spacing.y = 4.0;
		// Its pad, its colour, and whether it is good.
		let mut above = None::<(Pos2, Color32, bool)>;
		for (check, status) in self.facts.checks(Instant::now()) {
			let top = ui.cursor().top();
			let bad = match &status {
				Status::Bad(problem) => Some(problem),
				_ => None,
			};
			let good = matches!(status, Status::Good);
			let (word, mark) = match &status {
				Status::Good => (board.silk, board.gold),
				Status::Open => (board.silk_dim, board.edge),
				Status::Bad(problem) if problem.is_fault() => (board.fault, board.fault),
				Status::Bad(_) => (board.silk, board.silk),
			};
			let live = above.is_some_and(|(.., over)| over) && good;
			let trace = if live { board.gold } else { board.edge };
			let id = Id::unique(("check", text::check(check)));
			let aside = motion::slide(ui, id);
			let [word, colour, trace] = kit::colours(ui, id, [word, mark, trace], false);
			let fixed = motion::lit(ui.ctx(), id.with("fix"), bad.is_some());
			motion::drawn(ui, aside, 1.0, |ui| {
				ui.horizontal_top(|ui| {
					ui.add_space(kit::GUTTER - ui.spacing().item_spacing.x);
					cell(ui, NAME, RichText::new(text::check(check)));
					cell(ui, WORD, RichText::new(text::status(&status)).color(word));
					if let Some(problem) = bad.filter(|_| wide) {
						motion::drawn(ui, Vec2::ZERO, fixed, |ui| self.fix(ui, problem));
					}
				});
				if let Some(problem) = bad.filter(|_| !wide) {
					ui.horizontal_top(|ui| {
						ui.add_space(kit::GUTTER - ui.spacing().item_spacing.x);
						motion::drawn(ui, Vec2::ZERO, fixed, |ui| self.fix(ui, problem));
					});
				}
			});
			let at = pos2(ui.min_rect().left() + 6.0, top + 12.0) + aside;
			if let Some((from, over, _)) = above {
				kit::trace(ui.painter(), vec![from, at], trace);
				// The trace goes under the pad, which is there already.
				kit::pad(ui.painter(), from, over, board.deep);
			}
			kit::pad(ui.painter(), at, colour, board.deep);
			above = Some((at, colour, good));
		}
	}

	/// What is wrong, what to do, and the button for it.
	fn fix(&mut self, ui: &mut Ui, problem: &crate::state::Problem) {
		let words = text::problem(problem);
		ui.vertical(|ui| {
			ui.set_max_width(ui.available_width().min(MEASURE));
			ui.add_space(3.0);
			ui.label(format!("{} {}", words.what, words.fix));
			// The heading below has these for every state.
			if !matches!(self.remedy(problem), Some(Remedy::Wifi)) {
				self.remedy_button(ui, problem);
			}
		});
	}

	fn about_vita(&mut self, ui: &mut Ui) {
		heading(ui, text::VITA);
		let info = self.facts.info();
		ui.label(info.map_or_else(|| text::NO_INFO.to_owned(), text::companion));
		let connected = info.is_some();
		ui.horizontal(|ui| {
			let unlock = kit::plain(ui, connected, text::UNLOCK);
			if unlock.on_hover_text(text::UNLOCK_HINT).clicked() {
				self.console.send(Job::Unlock);
			}
			if kit::button(ui, Kind::Danger, connected, Button::new(text::RESTART)).clicked() {
				self.ask_to_restart();
			}
			self.wifi_buttons(ui);
		});
		if self.wifi.settings.last.is_some() {
			self.wifi.at_start(ui);
		}
	}

	/// Text to copy as it is.
	fn code(&mut self, ui: &mut Ui, code: &str) {
		let fill = board(ui).mask;
		Frame::new().fill(fill).inner_margin(10.0).show(ui, |ui| {
			ui.set_width(ui.available_width());
			ui.add(
				Label::new(RichText::new(code.trim_end()).monospace())
					.selectable(true)
					.wrap(),
			);
		});
		if kit::plain(ui, true, text::COPY).clicked() {
			self.copy(code);
		}
	}

	fn log(&mut self, ui: &mut Ui) {
		let title = heading(ui, text::LOG);
		if std::mem::take(&mut self.show_log) {
			motion::reveal(ui.ctx());
			title.scroll_to_me(Some(Align::TOP));
		}
		let log = self.log.join("\n");
		self.code(ui, &log);
	}
}

/// Text in a column of this width.
fn cell(ui: &mut Ui, width: f32, text: RichText) {
	ui.allocate_ui_with_layout(vec2(width, 24.0), Layout::left_to_right(Align::Center), |ui| {
		ui.set_min_width(width);
		ui.label(text);
	});
}
