//! The Set-up tab: what works, what to do about the rest, and how to prepare the console.

use std::time::Instant;

use eframe::egui::{Align, Button, Frame, Grid, Label, Layout, Margin, RichText, ScrollArea, Ui, pos2, vec2};

use super::kit::{self, Kind, heading};
use super::look::board;
use super::{App, Remedy};
use crate::console::Job;
use crate::input::BUTTONS;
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
		ScrollArea::vertical()
			.animated(false)
			.auto_shrink(false)
			.show(ui, |ui| {
				let margin = Margin {
					left: kit::MARGIN as i8,
					right: kit::MARGIN as i8,
					top: 0,
					bottom: 16,
				};
				Frame::new().inner_margin(margin).show(ui, |ui| {
					ui.set_width(ui.available_width());
					self.checks(ui);
					ui.scope(|ui| {
						ui.set_max_width(MEASURE.min(ui.available_width()));
						self.guide(ui);
					});
				});
			});
	}

	/// Everything below the checks.
	fn guide(&mut self, ui: &mut Ui) {
		self.about_vita(ui);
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
		keys(ui);
		self.log(ui);
	}

	/// The checks are pads on one trace, which is live between two that are good.
	fn checks(&mut self, ui: &mut Ui) {
		heading(ui, text::CHECKS);
		let board = board(ui);
		let wide = ui.available_width() > kit::GUTTER + NAME + WORD + 220.0;
		ui.spacing_mut().item_spacing.y = 4.0;
		let mut above = None;
		for (check, status) in self.facts.checks(Instant::now()) {
			let top = ui.cursor().top();
			let bad = match &status {
				Status::Bad(problem) => Some(problem),
				_ => None,
			};
			ui.horizontal_top(|ui| {
				ui.add_space(kit::GUTTER - ui.spacing().item_spacing.x);
				cell(ui, NAME, RichText::new(text::check(check)));
				let colour = match &status {
					Status::Open => board.silk_dim,
					Status::Bad(problem) if problem.is_fault() => board.fault,
					Status::Good | Status::Bad(_) => board.silk,
				};
				cell(ui, WORD, RichText::new(text::status(&status)).color(colour));
				if let Some(problem) = bad.filter(|_| wide) {
					self.fix(ui, problem);
				}
			});
			if let Some(problem) = bad.filter(|_| !wide) {
				ui.horizontal_top(|ui| {
					ui.add_space(kit::GUTTER - ui.spacing().item_spacing.x);
					self.fix(ui, problem);
				});
			}
			let at = pos2(ui.min_rect().left() + 6.0, top + 12.0);
			let colour = match &status {
				Status::Good => board.gold,
				Status::Open => board.edge,
				Status::Bad(problem) if problem.is_fault() => board.fault,
				Status::Bad(_) => board.silk,
			};
			if let Some((from, over)) = above {
				let live = colour == board.gold && over == board.gold;
				let trace = if live { board.gold } else { board.edge };
				kit::trace(ui.painter(), vec![from, at], trace);
				// The trace goes under the pad, which is there already.
				kit::pad(ui.painter(), from, over, board.deep);
			}
			kit::pad(ui.painter(), at, colour, board.deep);
			above = Some((at, colour));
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

fn keys(ui: &mut Ui) {
	heading(ui, text::KEYS);
	ui.label(text::KEYS_TEXT);
	let mut all: Vec<(&str, String)> = Vec::new();
	for (key, button) in &BUTTONS {
		let (name, key) = (text::button(*button), text::key(*key));
		match all.iter_mut().find(|(other, _)| *other == name) {
			Some((_, keys)) => *keys = format!("{keys}, {key}"),
			None => all.push((name, key.to_owned())),
		}
	}
	all.extend(text::STICKS.map(|(name, keys)| (name, keys.to_owned())));
	// Names and keys, twice side by side if there is room.
	let halves = if ui.available_width() > 560.0 { 2 } else { 1 };
	let (left, right) = all.split_at(all.len().div_ceil(halves));
	let dim = board(ui).silk_dim;
	Grid::new("keys")
		.num_columns(2 * halves)
		.min_row_height(20.0)
		.spacing([24.0, 2.0])
		.show(ui, |ui| {
			for (i, first) in left.iter().enumerate() {
				for (name, key) in [Some(first), right.get(i)].into_iter().flatten() {
					ui.label(RichText::new(*name).color(dim));
					ui.label(key);
				}
				ui.end_row();
			}
		});
}
