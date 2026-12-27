//! FPS mode: the mouse is the right stick, and its buttons are keys, until F4 or Esc.

use std::path::PathBuf;
use std::time::Instant;

use eframe::egui::viewport::CursorGrab;
use eframe::egui::{
	Button, Context, Event, Grid, Key, Modifiers, Plugin, RawInput, Rect, RichText, Ui, UiBuilder, Vec2,
	ViewportCommand, vec2,
};

use super::kit::{self, Kind};
use super::look::board;
use super::{App, Tab};
use crate::input::Board;
use crate::input::mouse::Feel;
use crate::text;

/// So far may the hidden pointer go from the middle, where the system does not lock it.
const LEASH: f32 = 60.0;

pub struct Fps {
	pub on: bool,
	feel: Feel,
	file: PathBuf,
}

impl Fps {
	pub fn new(ctx: &Context, file: PathBuf) -> Self {
		ctx.add_plugin(Grab::default());
		Self {
			on: false,
			feel: Feel::load(&file),
			file,
		}
	}
}

/// Keeps the mouse from the window: its hidden pointer can be on any button.
#[derive(Default)]
struct Grab {
	on: bool,
	events: Vec<Event>,
}

impl Plugin for Grab {
	fn debug_name(&self) -> &'static str {
		"fps mode"
	}

	fn input_hook(&mut self, ctx: &Context, input: &mut RawInput) {
		if !self.on {
			return;
		}
		let mouse = |event: &mut Event| {
			matches!(
				event,
				Event::PointerMoved(_) | Event::MouseMoved(_) | Event::PointerButton { .. } | Event::MouseWheel { .. }
			)
		};
		self.events.extend(input.events.extract_if(.., mouse));
		if ctx.pointer_latest_pos().is_some() {
			input.events.push(Event::PointerGone);
		}
	}
}

impl App {
	/// Whether there is something to play, and nothing in front of it.
	fn can_play(&self) -> bool {
		let playing = self.facts.playing(Instant::now()) && self.facts.info().is_some();
		playing && self.tab == Tab::Screen && self.questions.is_empty()
	}

	/// The keys that start and end FPS mode, and everything else that ends it.
	pub fn fps_keys(&mut self, ctx: &Context, window: bool) {
		let pressed = |key| super::pressed(ctx, Modifiers::NONE, key);
		if self.fps.on {
			// Esc does nothing else then.
			let ended = pressed(Key::Escape) | pressed(Key::F4);
			if ended || !window || !self.can_play() {
				self.set_fps(false);
			}
		} else if self.can_play() && !ctx.input(|i| i.pointer.any_down() || i.modifiers.alt) && pressed(Key::F4) {
			self.set_fps(true);
		}
	}

	/// Start or end FPS mode. Nothing stays held.
	pub fn set_fps(&mut self, on: bool) {
		if self.fps.on == on {
			return;
		}
		self.fps.on = on;
		self.screen.board = Board::default();
		self.console.controls.focus(false, true);
		let ctx = self.tell.ctx.clone();
		ctx.with_plugin(|grab: &mut Grab| *grab = Grab { on, events: Vec::new() });
		if on {
			self.screen.take_focus();
			// Not in the log: a game with a menu for touch starts the mode many times.
			self.message = super::Message {
				text: text::FPS_ON.to_owned(),
				..super::Message::default()
			};
			ctx.send_viewport_cmd(ViewportCommand::CursorPosition(ctx.content_rect().center()));
			// X11 knows only the first, macOS only the second. On the others the last one counts.
			ctx.send_viewport_cmd(ViewportCommand::CursorGrab(CursorGrab::Confined));
			ctx.send_viewport_cmd(ViewportCommand::CursorGrab(CursorGrab::Locked));
		} else {
			if self.message.text == text::FPS_ON {
				self.message = super::Message::default();
			}
			ctx.send_viewport_cmd(ViewportCommand::CursorGrab(CursorGrab::None));
		}
	}

	/// Give the mouse to the console.
	pub fn aim(&mut self, ctx: &Context) {
		let events = ctx.with_plugin(|grab: &mut Grab| std::mem::take(&mut grab.events));
		let middle = ctx.content_rect().center();
		let mut moved = Vec2::ZERO;
		for event in events.unwrap_or_default() {
			match event {
				Event::MouseMoved(by) => moved += by,
				Event::PointerMoved(at) => {
					if at.distance(middle) > LEASH {
						ctx.send_viewport_cmd(ViewportCommand::CursorPosition(middle));
					}
				}
				event => {
					let held = self
						.screen
						.board
						.event(&event, self.keys.of(true), Rect::NOTHING, false);
					if let Some(held) = held {
						self.console.controls.board(held);
					}
				}
			}
		}
		if moved != Vec2::ZERO {
			self.console.controls.turn(moved, self.fps.feel, Instant::now());
		}
	}

	pub fn fps_button(&mut self, ui: &mut Ui) {
		let on = self.fps.on;
		let kind = if on { Kind::Chosen } else { Kind::Plain };
		let button = Button::new(text::FPS).shortcut_text("F4");
		let button = kit::button(ui, kind, on || self.can_play(), button);
		if button.on_hover_text(text::FPS_HINT).clicked() {
			self.set_fps(true);
		}
	}

	/// How to end it, on the picture in full screen.
	pub fn fps_way_out(&self, ui: &mut Ui) {
		let place = Rect::from_min_size(ui.max_rect().min, vec2(ui.max_rect().width(), 26.0));
		ui.scope_builder(UiBuilder::new().max_rect(place), |ui| {
			ui.vertical_centered(|ui| {
				let text = RichText::new(text::FPS_ENDS).size(13.0);
				ui.label(text.color(board(ui).silk_dim).background_color(board(ui).deep));
			});
		});
	}

	/// What a game needs from the mouse.
	pub fn feel(&mut self, ui: &mut Ui) {
		let mut feel = self.fps.feel;
		let mut save = false;
		Grid::new("feel").num_columns(3).spacing([12.0, 4.0]).show(ui, |ui| {
			for (name, value) in [
				(text::SENSITIVITY, &mut feel.sensitivity),
				(text::DEAD_ZONE, &mut feel.dead),
			] {
				let name = ui.label(name);
				let slider = kit::slider(ui, value).labelled_by(name.id);
				save |= slider.drag_stopped() || slider.changed() && !slider.dragged();
				ui.label(format!("{value:.0}"));
				ui.end_row();
			}
		});
		ui.label(text::DEAD_ZONE_TEXT);
		self.fps.feel = feel;
		if save && let Err(e) = feel.save(&self.fps.file) {
			self.say(text::not_saved(&e.to_string()));
		}
	}
}

#[cfg(test)]
mod tests;
