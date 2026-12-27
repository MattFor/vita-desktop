//! The keys of the buttons and the sticks on the Set-up tab, where they can be changed.

use std::path::{Path, PathBuf};

use eframe::egui::{
	Button, Context, Event, FocusDirection, Grid, Id, Key, PointerButton, Rect, Response, RichText, Role, Ui,
	UiBuilder, WidgetInfo, vec2,
};

use super::kit::{self, Kind, heading};
use super::look::board;
use super::{App, Message, motion};
use crate::input::keys::{Act, Keys, MOST, Press, is_reserved};
use crate::text;

/// The width of a key.
const KEY: f32 = 92.0;

/// The place that waits for a key.
#[derive(Clone, Copy)]
struct Wait {
	act: Act,
	/// Which key of the button it is.
	number: usize,
	id: Id,
	/// The key that was pressed and cannot be taken.
	refused: Option<Key>,
}

pub struct Table {
	/// The keys that count, and those of FPS mode, each with its file.
	sets: [(Keys, PathBuf); 2],
	/// The table shows the keys of FPS mode.
	fps: bool,
	waits: Option<Wait>,
	/// The last press that was taken, and the place that waited for it.
	taken: Option<(Press, Id)>,
}

impl Table {
	/// The files are beside this one.
	pub fn new(settings: &Path) -> Self {
		let set = |(name, fps)| {
			let file = settings.with_file_name(name);
			(Keys::load(&file, fps), file)
		};
		Self {
			sets: [("keys", false), ("keys-fps", true)].map(set),
			fps: false,
			waits: None,
			taken: None,
		}
	}

	/// The keys that count in FPS mode, or without it.
	pub fn of(&self, fps: bool) -> &Keys {
		&self.sets[usize::from(fps)].0
	}

	fn shown(&mut self) -> &mut Keys {
		&mut self.sets[usize::from(self.fps)].0
	}

	/// No place waits any more.
	pub fn cancel(&mut self) {
		self.waits = None;
	}

	fn key(&self, act: Act, number: usize) -> Option<Press> {
		let (_, keys) = self.of(self.fps).all().iter().find(|(other, _)| *other == act)?;
		keys.get(number).copied()
	}

	/// What to do while a place waits.
	pub fn asks(&self) -> Option<String> {
		self.waits.map(|wait| match wait.refused {
			Some(key) => text::key_refused(key),
			None => text::press_key(wait.act, self.key(wait.act, wait.number)),
		})
	}
}

impl App {
	/// Give the next press to the place that waits. Nothing else sees it, nor its repeats.
	pub fn take_key(&mut self, ctx: &Context) {
		let Table { waits, taken, fps, .. } = &mut self.keys;
		let Some(id) = waits.map(|wait| wait.id).or(taken.map(|(_, id)| id)) else {
			return;
		};
		let place = ctx.read_response(id).map_or(Rect::NOTHING, |place| place.rect);
		let mut pressed = None;
		let seen = ctx.input_mut(|i| {
			let count = i.events.len();
			i.events.retain(|event| {
				if let Event::PointerButton {
					pos,
					button,
					pressed: true,
					..
				} = event
				{
					// The click that ends with this press asks for no other key.
					let take = *fps && waits.is_some() && pressed.is_none() && place.contains(*pos);
					let button = Press::Mouse(*button);
					if take {
						pressed = Some(button);
					}
					*taken = take.then_some((button, id));
					return !take;
				}
				let Event::Key {
					key,
					physical_key,
					pressed: true,
					repeat,
					modifiers,
				} = event
				else {
					return true;
				};
				let place = Press::Key(physical_key.unwrap_or(*key));
				if *repeat {
					return taken.is_none_or(|(key, _)| key != place);
				}
				let shortcut = modifiers.ctrl || modifiers.alt || modifiers.command;
				let take = waits.is_some() && pressed.is_none() && !shortcut;
				if take {
					// The app's own keys go by what they write.
					let own = is_reserved(*key, *fps);
					pressed = Some(if own { Press::Key(*key) } else { place });
				}
				*taken = take.then_some((place, id));
				!take
			});
			i.events.len() == count
		});
		if seen {
			return;
		}
		// egui used Tab, Esc and the arrows already.
		ctx.memory_mut(|m| {
			m.move_focus(FocusDirection::None);
			if m.focused().is_none() {
				m.request_focus(id);
			}
		});
		let (Some(key), Some(wait)) = (pressed, waits.take()) else {
			return;
		};
		match key {
			Press::Key(Key::Escape) => {}
			Press::Key(Key::Delete) => {
				if let Some(old) = self.keys.key(wait.act, wait.number) {
					self.keys.shown().remove(old);
					self.keys_changed(None);
				}
			}
			Press::Key(key) if is_reserved(key, self.keys.fps) => {
				self.keys.waits = Some(Wait {
					refused: Some(key),
					..wait
				});
			}
			key => {
				let before = self.keys.shown().set(wait.act, wait.number, key);
				self.keys_changed(before.map(|before| text::key_moved(key, before)));
			}
		}
	}

	/// Remember the keys, and say what happened to another button.
	fn keys_changed(&mut self, moved: Option<String>) {
		self.message = Message::default();
		if let Some(moved) = moved {
			self.say(moved);
		}
		let (keys, file) = &self.keys.sets[usize::from(self.keys.fps)];
		if let Err(e) = keys.save(file) {
			self.say(text::not_saved(&e.to_string()));
		}
	}

	pub fn key_table(&mut self, ui: &mut Ui) {
		heading(ui, text::KEYS);
		ui.horizontal(|ui| {
			for (fps, name) in [(false, text::KEYS_USUAL), (true, text::FPS)] {
				let chosen = self.keys.fps == fps;
				let kind = if chosen { Kind::Chosen } else { Kind::Plain };
				let button = kit::button(ui, kind, true, Button::new(name));
				button.widget_info(|| WidgetInfo::selected(Role::Button, true, chosen, name));
				follow_focus(&button);
				if button.clicked() {
					self.keys.fps = fps;
					self.keys.cancel();
				}
			}
		});
		if self.keys.fps {
			ui.label(text::FPS_TEXT);
			self.feel(ui);
			ui.label(text::FPS_CHANGE);
		} else {
			ui.label(text::KEYS_TEXT);
			ui.label(text::KEYS_CHANGE);
		}
		let all = self.keys.shown().all().to_vec();
		// Side by side if there is room.
		let wide = ui.available_width() > 640.0;
		let (left, right) = all.split_at(if wide { all.len() / 2 } else { all.len() });
		let mut last = None;
		ui.horizontal_top(|ui| {
			ui.spacing_mut().item_spacing.x = 24.0;
			for (i, half) in [left, right].into_iter().enumerate() {
				let grid = Grid::new(("keys", i)).num_columns(1 + MOST).spacing([8.0, 4.0]);
				grid.show(ui, |ui| {
					for (act, keys) in half {
						ui.label(RichText::new(text::act(*act)).color(board(ui).silk_dim));
						for number in 0..MOST.min(keys.len() + 1) {
							last = Some(self.key(ui, *act, number));
						}
						ui.end_row();
					}
				});
			}
		});
		let first = Keys::first(self.keys.fps);
		if *self.keys.shown() == first {
			return;
		}
		let reset = kit::plain(ui, true, text::RESET_KEYS);
		follow_focus(&reset);
		if reset.clicked() {
			*self.keys.shown() = first;
			self.keys_changed(None);
			// The button goes away, but the focus stays near.
			if let Some(last) = last.filter(|_| reset.has_focus()) {
				last.request_focus();
			}
		}
	}

	/// A key of a button, or the free place for one.
	fn key(&mut self, ui: &mut Ui, act: Act, number: usize) -> Response {
		let key = self.keys.key(act, number);
		let waits = self
			.keys
			.waits
			.is_some_and(|wait| (wait.act, wait.number) == (act, number));
		let (kind, name) = if waits {
			(Kind::Chosen, text::PRESS_KEY.to_owned())
		} else {
			(Kind::Plain, key.map(text::press).unwrap_or_default())
		};
		let mut button = Button::new(&*name).truncate().min_size(vec2(KEY, 0.0));
		if name.is_empty() {
			button = button.fill(board(ui).deep);
		}
		// It keeps the focus when a place before it comes or goes.
		let place = UiBuilder::new().scope_id(Id::unique(("key", text::act(act), number)));
		let response = ui.scope_builder(place, |ui| {
			ui.set_max_width(KEY);
			kit::button(ui, kind, true, button)
		});
		let response = response.inner;
		response.widget_info(|| WidgetInfo::labeled(Role::Button, true, text::key_of(act, &name)));
		follow_focus(&response);
		let was_taken = self.keys.taken == Some((Press::Mouse(PointerButton::Primary), response.id));
		if response.clicked() && !was_taken {
			response.request_focus();
			self.keys.waits = Some(Wait {
				act,
				number,
				id: response.id,
				refused: None,
			});
		} else if response.clicked() {
			self.keys.taken = None;
		} else if waits && !response.has_focus() {
			self.keys.cancel();
		}
		response
	}
}

/// Scroll to what the keyboard went to.
fn follow_focus(control: &Response) {
	if control.gained_focus() {
		motion::reveal(&control.ctx);
		control.scroll_to_me(None);
	}
}

#[cfg(test)]
mod tests;
