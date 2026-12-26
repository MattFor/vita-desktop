//! The Apps tab: what is installed, to start, end and remove, and packages to install.

use eframe::egui::{
	Align2, Button, Color32, Context, EventFilter, FontId, Id, Key, Modifiers, Rect, Role, ScrollArea, Sense,
	TextStyle, TextWrapMode, TextureHandle, TextureOptions, Ui, WidgetInfo, WidgetText, pos2, vec2,
};
use vita_link::TitleId;

use super::transfers::Pick;
use super::{App, questions::Question};
use crate::console::{Installed, Job, removable};
use crate::text;

const ROW: f32 = 36.0;
const ICON: f32 = 32.0;
/// Where the columns after the name start, from the right.
const ID: f32 = 170.0;
const VERSION: f32 = 60.0;

struct Row {
	id: TitleId,
	name: String,
	version: String,
	icon: Option<TextureHandle>,
}

#[derive(Default)]
pub struct Apps {
	/// `None` until the console was asked.
	rows: Option<Vec<Row>>,
	selected: Option<TitleId>,
}

impl Apps {
	/// The console went away.
	pub fn forget(&mut self) {
		self.rows = None;
	}

	/// These are installed. Their names follow.
	pub fn list(&mut self, ids: Vec<TitleId>) {
		let mut old = self.rows.take().unwrap_or_default();
		let known = |id| match old.iter().position(|row| row.id == id) {
			Some(at) => old.swap_remove(at),
			None => Row {
				name: String::new(),
				version: String::new(),
				icon: None,
				id,
			},
		};
		self.rows = Some(ids.into_iter().map(known).collect());
		if self.selected().is_none() {
			self.selected = None;
		}
		self.sort();
	}

	/// The name and the picture of one of them.
	pub fn read(&mut self, ctx: &Context, app: Installed) {
		let mut rows = self.rows.iter_mut().flatten();
		if let Some(row) = rows.find(|row| row.id == app.id) {
			row.icon = app
				.icon
				.map(|icon| ctx.load_texture(app.id.as_str(), icon, TextureOptions::LINEAR));
			(row.name, row.version) = (app.name, app.version);
			self.sort();
		}
	}

	fn sort(&mut self) {
		if let Some(rows) = &mut self.rows {
			rows.sort_by_cached_key(|row| (row.name.is_empty(), row.name.to_lowercase(), row.id.to_string()));
		}
	}

	fn selected(&self) -> Option<&Row> {
		let id = self.selected.as_ref()?;
		self.rows.iter().flatten().find(|row| row.id == *id)
	}
}

impl App {
	pub fn apps_tab(&mut self, ui: &mut Ui) {
		let connected = self.facts.info().is_some();
		let selected = self.apps.selected().map(|row| (row.id.clone(), row.name.clone()));
		ui.horizontal_wrapped(|ui| {
			let one = connected && selected.is_some();
			let launch = ui.add_enabled(one, Button::new(text::LAUNCH)).clicked();
			let quit = ui
				.add_enabled(one, Button::new(text::QUIT))
				.on_hover_text(text::QUIT_HINT);
			let stays = selected.as_ref().is_some_and(|(id, _)| !removable(id));
			let remove = ui.add_enabled(one && !stays, Button::new(text::REMOVE));
			let remove = if stays {
				remove.on_disabled_hover_text(text::VITASHELL_STAYS)
			} else {
				remove
			};
			if let Some((id, name)) = selected {
				if launch {
					self.console.send(Job::Launch(id));
				} else if quit.clicked() {
					self.console.send(Job::Quit(id));
				} else if remove.clicked() {
					self.questions.push_back(Question::Remove(id, name));
				}
			}
			ui.separator();
			if ui.button(text::INSTALL).clicked() {
				self.transfers.pick(Pick::Package);
			}
			if ui.add_enabled(connected, Button::new(text::REFRESH)).clicked() {
				self.console.send(Job::Apps);
			}
		});
		ui.separator();
		match &self.apps.rows {
			None if connected => drop(ui.label(text::APPS_READ)),
			None => drop(ui.label(text::APPS_OFFLINE)),
			Some(rows) if rows.is_empty() => drop(ui.label(text::NO_APPS)),
			Some(_) => self.app_list(ui),
		}
	}

	fn app_list(&mut self, ui: &mut Ui) {
		let (line, _) =
			ui.allocate_exact_size(vec2(ui.available_width(), ui.spacing().interact_size.y), Sense::hover());
		let font = TextStyle::Body.resolve(ui.style());
		let Some(rows) = &self.apps.rows else { return };
		let current = rows.iter().position(|row| Some(&row.id) == self.apps.selected.as_ref());
		let (mut choose, mut launch) = (None, false);
		let list = ScrollArea::vertical()
			.animated(false)
			.auto_shrink(false)
			.show(ui, |ui| {
				ui.spacing_mut().item_spacing.y = 0.0;
				for (i, row) in rows.iter().enumerate() {
					// Like in any list, Tab goes to one row and the arrows go on from there.
					let stop = current.unwrap_or(0) == i;
					let sense = if stop { Sense::click() } else { Sense::CLICK };
					let (place, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
					let response = ui.interact(place, Id::unique(("app", row.id.as_str())), sense);
					let selected = current == Some(i);
					response.widget_info(|| {
						let name = text::app(&row.name, row.id.as_str(), &row.version);
						WidgetInfo::selected(Role::ListBoxOption, true, selected, name)
					});
					if ui.is_rect_visible(place) {
						draw(
							ui,
							row,
							place,
							&font,
							selected,
							response.has_focus(),
							response.hovered(),
						);
					}
					if response.clicked() {
						choose = Some(i);
					}
					launch |= response.double_clicked();
					if response.has_focus() {
						let keep = EventFilter {
							vertical_arrows: true,
							..EventFilter::default()
						};
						ui.memory_mut(|m| m.set_focus_lock_filter(response.id, keep));
						let pressed = |key| ui.input_mut(|i| i.consume_key(Modifiers::NONE, key));
						launch |= selected && pressed(Key::Enter);
						if pressed(Key::ArrowDown) {
							choose = Some(if selected { (i + 1).min(rows.len() - 1) } else { i });
						} else if pressed(Key::ArrowUp) {
							choose = Some(i.saturating_sub(1));
						}
						if let Some(next) = choose {
							let step = (next as f32 - i as f32) * ROW;
							ui.scroll_to_rect(place.translate(vec2(0.0, step)), None);
						}
					}
				}
			});
		// Now it is known whether the list has a scroll bar.
		let line = line.with_max_x(list.inner_rect.right());
		let names = [text::NAME, text::TITLE_ID, text::VERSION];
		for (x, name) in columns(line).into_iter().zip(names) {
			let weak = ui.visuals().weak_text_color();
			let place = pos2(x, line.center().y);
			ui.painter().text(place, Align2::LEFT_CENTER, name, font.clone(), weak);
		}
		if let Some(row) = choose {
			let id = &rows[row].id;
			// After all rows: laying out one that Tab does not reach takes the focus from it.
			ui.memory_mut(|m| m.request_focus(Id::unique(("app", id.as_str()))));
			self.apps.selected = Some(id.clone());
		}
		if let Some(id) = self.apps.selected.clone().filter(|_| launch) {
			self.console.send(Job::Launch(id));
		}
	}
}

/// Where name, title ID and version start.
fn columns(line: Rect) -> [f32; 3] {
	[line.left() + ICON + 12.0, line.right() - ID, line.right() - VERSION]
}

fn draw(ui: &Ui, row: &Row, place: Rect, font: &FontId, selected: bool, focused: bool, hovered: bool) {
	let visuals = ui.visuals();
	let painter = ui.painter();
	let colour = if selected {
		painter.rect_filled(place, 0.0, visuals.selection.bg_fill);
		visuals.selection.stroke.color
	} else {
		if hovered {
			painter.rect_filled(place, 0.0, visuals.faint_bg_color);
		}
		visuals.text_color()
	};
	if focused {
		painter.rect_stroke(
			place,
			0.0,
			visuals.widgets.hovered.fg_stroke,
			eframe::egui::StrokeKind::Inside,
		);
	}
	if let Some(icon) = &row.icon {
		let corner = pos2(place.left() + 2.0, place.center().y - ICON / 2.0);
		let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
		painter.image(
			icon.id(),
			Rect::from_min_size(corner, vec2(ICON, ICON)),
			whole,
			Color32::WHITE,
		);
	}
	let name = if row.name.is_empty() {
		row.id.as_str()
	} else {
		&row.name
	};
	let [first, second, third] = columns(place);
	let ends = [second - 8.0, third - 8.0, place.right()];
	for ((x, end), text) in [first, second, third]
		.into_iter()
		.zip(ends)
		.zip([name, row.id.as_str(), &row.version])
	{
		let text = WidgetText::from(text).into_galley(ui, Some(TextWrapMode::Truncate), end - x, font.clone());
		painter.galley(pos2(x, place.center().y - text.size().y / 2.0), text, colour);
	}
}
