//! The Set-up tab: what works, what to do about the rest, and how to prepare the console.

use std::time::Instant;

use eframe::egui::{Align, Button, Grid, Label, RichText, ScrollArea, Ui};

use super::App;
use crate::console::Job;
use crate::input::BUTTONS;
use crate::state::Status;
use crate::text;

impl App {
	pub fn setup_tab(&mut self, ui: &mut Ui) {
		ScrollArea::vertical()
			.animated(false)
			.auto_shrink(false)
			.show(ui, |ui| {
				self.checks(ui);
				self.about_vita(ui);
				heading(ui, text::PLUGINS);
				for line in text::PLUGINS_TEXT {
					ui.label(line);
				}
				for page in text::PLUGIN_PAGES {
					ui.hyperlink(page);
				}
				self.code(ui, text::CONFIG);
				if cfg!(target_os = "linux") {
					heading(ui, text::LINUX_ACCESS);
					ui.label(text::LINUX_ACCESS_TEXT);
					self.code(ui, text::UDEV_RULE);
				}
				keys(ui);
				self.log(ui);
			});
	}

	fn checks(&mut self, ui: &mut Ui) {
		heading(ui, text::CHECKS);
		let bad = ui.visuals().error_fg_color;
		let fixes = (ui.available_width() - 270.0).max(200.0);
		Grid::new("checks").num_columns(3).show(ui, |ui| {
			for (check, status) in self.facts.checks(Instant::now()) {
				ui.label(text::check(check));
				let word = text::status(&status);
				if let Status::Bad(problem) = &status {
					ui.colored_label(bad, word);
					let words = text::problem(problem);
					ui.vertical(|ui| {
						ui.set_max_width(fixes);
						ui.label(format!("{} {}", words.what, words.fix));
						self.remedy_button(ui, problem);
					});
				} else {
					ui.label(word);
				}
				ui.end_row();
			}
		});
	}

	fn about_vita(&mut self, ui: &mut Ui) {
		heading(ui, text::VITA);
		let info = self.facts.info();
		ui.label(info.map_or_else(|| text::NO_INFO.to_owned(), text::companion));
		let connected = info.is_some();
		ui.horizontal(|ui| {
			let unlock = ui.add_enabled(connected, Button::new(text::UNLOCK));
			if unlock.on_hover_text(text::UNLOCK_HINT).clicked() {
				self.console.send(Job::Unlock);
			}
			if ui.add_enabled(connected, Button::new(text::RESTART)).clicked() {
				self.ask_to_restart();
			}
		});
	}

	/// Text to copy as it is.
	fn code(&mut self, ui: &mut Ui, code: &str) {
		ui.add(
			Label::new(RichText::new(code.trim_end()).monospace())
				.selectable(true)
				.wrap(),
		);
		if ui.button(text::COPY).clicked() {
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

fn heading(ui: &mut Ui, name: &str) -> eframe::egui::Response {
	ui.add_space(6.0);
	ui.heading(name)
}

fn keys(ui: &mut Ui) {
	heading(ui, text::KEYS);
	ui.label(text::KEYS_TEXT);
	let buttons = BUTTONS
		.iter()
		.map(|(key, button)| (text::button(*button), text::key(*key)));
	let all: Vec<_> = buttons.chain(text::STICKS).collect();
	// Names and keys, twice side by side.
	let (left, right) = all.split_at(all.len().div_ceil(2));
	Grid::new("keys").num_columns(4).spacing([24.0, 3.0]).show(ui, |ui| {
		for (i, first) in left.iter().enumerate() {
			for (name, key) in [Some(first), right.get(i)].into_iter().flatten() {
				ui.label(*name);
				ui.label(RichText::new(*key).strong());
			}
			ui.end_row();
		}
	});
}
