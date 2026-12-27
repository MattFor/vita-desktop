//! The Screen tab: the picture, keys and mouse on it, photos and recordings.

use std::time::Instant;

use eframe::egui::{
	Button, CentralPanel, Color32, ComboBox, EventFilter, Frame, Id, Label, Margin, Panel, Rect, RichText, Role, Sense,
	TextStyle, Ui, ViewportCommand, WidgetInfo,
};
use eframe::egui_wgpu::Callback;

use super::kit::{self, Glyph, Kind};
use super::look::{self, board};
use super::{App, Event, FULL_SCREEN, Recording, lock};
use crate::capture::Size;
use crate::console::Job;
use crate::input::Board;
use crate::record::{self, Recorder};
use crate::text;
use crate::video::paint::{Paint, letterbox};

/// Room for the line around the picture while keys go to the console.
const BORDER: f32 = 3.0;

/// Room for the menu of picture sizes with its longest text.
const SIZES_WIDTH: f32 = 180.0;

pub struct Screen {
	pub size: Size,
	/// 0 to 100.
	volume: f32,
	muted: bool,
	/// The console's own panel is dark.
	pub dark: bool,
	pub board: Board,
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
		self.set_fps(false);
		self.screen.focused = false;
		self.screen.board = Board::default();
		self.console.controls.focus(false, false);
	}

	pub fn screen_tab(&mut self, ui: &mut Ui, full: bool, window: bool) {
		let playing = self.facts.playing(Instant::now());
		if !full {
			kit::header(ui, text::SCREEN, |ui| self.actions(ui));
			let margin = Margin::symmetric(kit::MARGIN as i8, 6);
			Panel::bottom("tools")
				.show_separator_line(false)
				.frame(Frame::new().inner_margin(margin))
				.show(ui, |ui| self.tools(ui));
		}
		let ground = if full { Color32::BLACK } else { Color32::TRANSPARENT };
		CentralPanel::no_frame()
			.frame(Frame::new().fill(ground))
			.show(ui, |ui| {
				if playing {
					self.picture(ui, full, window);
				} else {
					// It comes back with the focus it had.
					self.screen.wants_focus |= self.screen.focused;
					self.screen.focused = false;
					self.no_picture(ui);
				}
			});
		if !self.screen.focused {
			self.set_fps(false);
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
		// Nothing is on or beside the picture in full screen.
		kit::focus_place(&response, if full { Rect::NOTHING } else { drawn });
		ui.painter()
			.add(Callback::new_paint_callback(drawn, Paint(self.viewer.latest.clone())));

		let over = response.contains_pointer();
		let asked = self.questions.is_empty() && std::mem::take(&mut self.screen.wants_focus);
		if asked || self.fps.on || over && ui.input(|i| i.pointer.any_pressed()) {
			response.request_focus();
		}
		self.screen.focused = window && ui.memory(|m| m.has_focus(response.id));
		if !self.screen.focused {
			return;
		}
		// Tab gives the focus away by itself, and Esc too when it has nothing else to do.
		let keep = EventFilter {
			tab: self.fps.on,
			horizontal_arrows: true,
			vertical_arrows: true,
			escape: full || self.fps.on,
		};
		ui.memory_mut(|m| m.set_focus_lock_filter(response.id, keep));
		self.console.controls.focus(true, true);
		let keys = self.keys.of(self.fps.on);
		ui.input(|i| {
			for event in &i.events {
				if let Some(held) = self.screen.board.event(event, keys, drawn, over) {
					self.console.controls.board(held);
				}
			}
		});
		if self.fps.on {
			self.aim(ui.ctx());
			if full {
				self.fps_way_out(ui);
			}
		}
	}

	/// What to do for a picture, in the place of the picture.
	fn no_picture(&mut self, ui: &mut Ui) {
		let Some(problem) = self.problem.clone() else {
			let starts = self.facts.video_starts(Instant::now());
			let what = if starts { text::VIDEO_STARTS } else { text::WAITING };
			kit::empty(ui, Glyph::Screen, what, "", |_| {});
			return;
		};
		let words = text::problem(&problem);
		let what = kit::empty(ui, Glyph::Screen, &words.what, words.fix, |ui| {
			ui.horizontal_wrapped(|ui| self.remedy_button(ui, &problem));
		});
		super::live(ui, &what);
	}

	/// What the picture is like, and what can be done with it.
	fn actions(&mut self, ui: &mut Ui) {
		let playing = self.facts.playing(Instant::now());
		let photo = Button::new(text::PHOTO).shortcut_text("F2");
		if kit::button(ui, Kind::Plain, playing || self.facts.info().is_some(), photo).clicked() {
			self.photo();
		}
		let (name, enabled) = match self.recording {
			Recording::Off => (text::RECORD, playing),
			Recording::Starting => (text::RECORD_STARTS, false),
			Recording::On(_) => (text::RECORD_STOP, true),
			Recording::Ending => (text::RECORD_ENDS, false),
		};
		let record = Button::new(name).shortcut_text("F3");
		let kind = if matches!(self.recording, Recording::On(_)) {
			Kind::Danger
		} else {
			Kind::Plain
		};
		if kit::button(ui, kind, enabled, record).clicked() {
			self.record();
		}
		let keys = ui.format_shortcut(&FULL_SCREEN);
		let full = Button::new(text::FULL_SCREEN).shortcut_text(keys);
		if kit::button(ui, Kind::Plain, true, full).clicked() {
			self.screen.take_focus();
			ui.ctx().send_viewport_cmd(ViewportCommand::Fullscreen(true));
		}
		let line = self.state_line().picture();
		// It is not worth a second row.
		if !line.is_empty() && ui.available_size_before_wrap().x > 120.0 {
			ui.add(Label::new(RichText::new(line).color(board(ui).silk_dim)).truncate());
		}
	}

	fn tools(&mut self, ui: &mut Ui) {
		ui.style_mut().text_styles.insert(TextStyle::Body, look::medium(15.0));
		ui.horizontal_wrapped(|ui| {
			let name = ui.label(text::VOLUME);
			let volume = kit::slider(ui, &mut self.screen.volume).labelled_by(name.id);
			let mute = kit::check(ui, &mut self.screen.muted, text::MUTE, true);
			if volume.changed() || mute.changed() {
				self.sound.set(self.screen.volume / 100.0, self.screen.muted);
			}
			let mut quiet = self.sound.quiet;
			if kit::check(ui, &mut quiet, text::QUIET, true).changed()
				&& let Err(e) = self.sound.set_quiet(quiet)
			{
				self.say(text::not_saved(&e.to_string()));
			}
			let can = self
				.facts
				.info()
				.is_some_and(|info| info.commands.iter().any(|c| c == "panel"));
			let panel = kit::check(ui, &mut self.screen.dark, text::PANEL_OFF, can);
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
			self.fps_button(ui);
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
