//! The Screen tab: the picture, keys and mouse on it, photos and recordings.

use std::time::Instant;

use eframe::egui::{
	Button, CentralPanel, Checkbox, Color32, ComboBox, EventFilter, Frame, Id, Panel, RichText, Role, Sense, Slider,
	Stroke, StrokeKind, Theme, Ui, ViewportCommand, WidgetInfo,
};
use eframe::egui_wgpu::Callback;

use super::{App, Event, FULL_SCREEN, Recording, lock};
use crate::capture::Size;
use crate::console::Job;
use crate::input::Board;
use crate::record::{self, Recorder};
use crate::text;
use crate::video::paint::{Paint, letterbox};

/// The line around the picture while keys go to the console: its width, and a colour that shows on black.
const BORDER: f32 = 2.0;
const FOCUS: Color32 = Color32::from_rgb(90, 170, 255);

/// Room for the menu of picture sizes with its longest text.
const SIZES_WIDTH: f32 = 180.0;

pub struct Screen {
	pub size: Size,
	/// 0 to 100.
	volume: f32,
	muted: bool,
	/// The console's own panel is dark.
	pub dark: bool,
	board: Board,
	/// Keys go to the console.
	focused: bool,
	/// The picture takes the focus as soon as it shows.
	wants_focus: bool,
}

impl Default for Screen {
	fn default() -> Self {
		Self {
			size: Size::default(),
			volume: 100.0,
			muted: false,
			dark: false,
			board: Board::default(),
			focused: false,
			wants_focus: true,
		}
	}
}

impl Screen {
	/// Give the picture the focus when it shows next.
	pub fn take_focus(&mut self) {
		self.wants_focus = true;
	}
}

impl App {
	/// No input goes to the console any more.
	pub fn let_go(&mut self) {
		self.screen.focused = false;
		self.screen.board = Board::default();
		self.console.controls.focus(false, false);
	}

	pub fn screen_tab(&mut self, ui: &mut Ui, full: bool, window: bool) {
		if !full {
			Panel::bottom("tools").show(ui, |ui| self.tools(ui));
		}
		let black = Frame::new().fill(Color32::BLACK);
		CentralPanel::default().frame(black).show(ui, |ui| {
			if self.facts.playing(Instant::now()) {
				self.picture(ui, full, window);
			} else {
				// It comes back with the focus it had.
				self.screen.wants_focus |= self.screen.focused;
				self.screen.focused = false;
				self.no_picture(ui);
			}
		});
		if !self.screen.focused {
			self.screen.board = Board::default();
			// A pad needs no focus on the picture.
			self.console.controls.focus(false, window);
		}
	}

	fn picture(&mut self, ui: &mut Ui, full: bool, window: bool) {
		let size = self.viewer.latest.size().unwrap_or((960, 544));
		let space = ui.max_rect().shrink(if full { 0.0 } else { BORDER });
		let drawn = letterbox(space, size, ui.pixels_per_point());
		let response = ui.interact(drawn, Id::unique("picture"), Sense::click_and_drag());
		response.widget_info(|| WidgetInfo::labeled(Role::Canvas, true, text::PICTURE));
		ui.painter()
			.add(Callback::new_paint_callback(drawn, Paint(self.viewer.latest.clone())));

		let over = response.contains_pointer();
		let asked = self.questions.is_empty() && std::mem::take(&mut self.screen.wants_focus);
		if asked || over && ui.input(|i| i.pointer.any_pressed()) {
			response.request_focus();
		}
		self.screen.focused = window && ui.memory(|m| m.has_focus(response.id));
		if !self.screen.focused {
			return;
		}
		if !full {
			let line = Stroke::new(BORDER, FOCUS);
			ui.painter().rect_stroke(drawn, 0.0, line, StrokeKind::Outside);
		}
		// Tab gives the focus away by itself, and Esc too when it has nothing else to do.
		let keep = EventFilter {
			tab: false,
			horizontal_arrows: true,
			vertical_arrows: true,
			escape: full,
		};
		ui.memory_mut(|m| m.set_focus_lock_filter(response.id, keep));
		self.console.controls.focus(true, true);
		ui.input(|i| {
			for event in &i.events {
				if let Some(held) = self.screen.board.event(event, drawn, over) {
					self.console.controls.board(held);
				}
			}
		});
	}

	/// What to do for a picture, in the place of the picture.
	fn no_picture(&mut self, ui: &mut Ui) {
		*ui.visuals_mut() = ui.ctx().style_of(Theme::Dark).visuals.clone();
		ui.add_space(ui.available_height() * 0.3);
		let width = ui.available_width();
		let text_width = (width - 32.0).min(480.0);
		ui.horizontal(|ui| {
			ui.add_space((width - text_width) / 2.0);
			ui.vertical(|ui| {
				ui.set_max_width(text_width);
				match self.problem.clone() {
					Some(problem) => {
						let words = text::problem(&problem);
						let what = ui.label(RichText::new(&*words.what).strong().size(16.0));
						super::live(ui, &what);
						ui.label(words.fix);
						ui.add_space(4.0);
						self.remedy_button(ui, &problem);
					}
					None if self.facts.video_starts(Instant::now()) => drop(ui.label(text::VIDEO_STARTS)),
					None => drop(ui.label(text::WAITING)),
				}
			});
		});
	}

	fn tools(&mut self, ui: &mut Ui) {
		let playing = self.facts.playing(Instant::now());
		ui.horizontal_wrapped(|ui| {
			let photo = Button::new(text::PHOTO).shortcut_text("F2");
			if ui.add_enabled(playing || self.facts.info().is_some(), photo).clicked() {
				self.photo();
			}
			let (name, enabled) = match self.recording {
				Recording::Off => (text::RECORD, playing),
				Recording::Starting => (text::RECORD_STARTS, false),
				Recording::On(_) => (text::RECORD_STOP, true),
				Recording::Ending => (text::RECORD_ENDS, false),
			};
			if ui.add_enabled(enabled, Button::new(name).shortcut_text("F3")).clicked() {
				self.record();
			}
			let keys = ui.format_shortcut(&FULL_SCREEN);
			if ui.add(Button::new(text::FULL_SCREEN).shortcut_text(keys)).clicked() {
				self.screen.take_focus();
				ui.ctx().send_viewport_cmd(ViewportCommand::Fullscreen(true));
			}
			let name = ui.label(text::VOLUME);
			let slider = Slider::new(&mut self.screen.volume, 0.0..=100.0)
				.integer()
				.show_value(false);
			let volume = ui.add(slider).labelled_by(name.id);
			// An empty box looks empty.
			ui.visuals_mut().widgets.inactive.bg_fill = ui.visuals().extreme_bg_color;
			let mute = ui.checkbox(&mut self.screen.muted, text::MUTE);
			if volume.changed() || mute.changed() {
				self.sound.set(self.screen.volume / 100.0, self.screen.muted);
			}
			let panel = Checkbox::new(&mut self.screen.dark, text::PANEL_OFF);
			let can = self
				.facts
				.info()
				.is_some_and(|info| info.commands.iter().any(|c| c == "panel"));
			let panel = ui.add_enabled(can, panel);
			if panel.on_hover_text(text::PANEL_OFF_HINT).changed() {
				self.console.send(Job::Dark(self.screen.dark));
			}
			let chosen = text::SIZES.iter().find(|(size, _)| *size == self.screen.size);
			let chosen = chosen.map_or("", |(_, name)| *name);
			let off = self.recording == Recording::Off;
			// The menu does not go to the next row by itself.
			if ui.available_size_before_wrap().x < SIZES_WIDTH {
				ui.end_row();
			}
			let sizes = ui.add_enabled_ui(off, |ui| {
				let sizes = ComboBox::from_id_salt("size").selected_text(chosen).show_ui(ui, |ui| {
					for (size, name) in text::SIZES {
						ui.selectable_value(&mut self.screen.size, size, name);
					}
				});
				sizes.response
			});
			let hint = if off { text::SIZE_HINT } else { text::SIZE_LOCKED };
			let id = sizes.inner.id;
			ui.ctx().accesskit_node_builder(id, |node| node.set_label(text::SIZE));
			sizes.inner.on_hover_text(hint).on_disabled_hover_text(hint);
		});
	}

	/// The picture of now, or a screenshot that the console takes itself.
	pub fn photo(&mut self) {
		let playing = self.facts.playing(Instant::now());
		if let Some(frame) = playing.then(|| self.viewer.latest.copy()).flatten() {
			self.save(move |dir| record::photo(&frame, dir));
		} else {
			self.console.send(Job::Screenshot);
		}
	}

	/// Start or stop a recording.
	pub fn record(&mut self) {
		match self.recording {
			Recording::Off => {
				let playing = self.facts.playing(Instant::now());
				let Some(size) = playing.then(|| self.viewer.latest.size()).flatten() else {
					return;
				};
				self.recording = Recording::Starting;
				let (tap, dir, slot) = (self.tap.clone(), self.captures.clone(), self.recorder.clone());
				self.tell
					.run(move || Event::Started(Recorder::start(size, &tap, &dir).map(|r| *lock(&slot) = Some(r))));
			}
			Recording::On(_) => self.stop_recording(),
			Recording::Starting | Recording::Ending => {}
		}
	}

	pub fn stop_recording(&mut self) {
		if let Some(recorder) = lock(&self.recorder).take() {
			self.recording = Recording::Ending;
			self.tell.run(move || Event::Recorded(recorder.stop()));
		}
	}
}
