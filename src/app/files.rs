//! The Files tab.

use eframe::egui::Ui;

use super::App;
use super::kit::{self, Glyph};
use crate::text;

impl App {
	pub fn files_tab(&mut self, ui: &mut Ui) {
		kit::header(ui, text::FILES, |_| {});
		if self.facts.info().is_none() {
			kit::empty(ui, Glyph::Folder, text::NOT_CONNECTED, text::FILES_OFFLINE, |_| {});
		}
	}
}
