//! The Apps tab: what is installed, to start, end and remove, and packages to install.

use eframe::egui::{
	Align2, Button, Context, EventFilter, Id, Key, Modifiers, Rect, Response, Role, ScrollArea, Sense, TextureHandle,
	TextureOptions, Ui, Vec2, WidgetInfo, pos2, vec2,
};
use vita_link::{TitleId, VitaPath};

use super::kit::{self, Glyph, Kind, Mark, Thumb};
use super::look::{self, board};
use super::transfers::Pick;
use super::{App, motion, questions::Question};
use crate::console::{Installed, Job, removable};
use crate::text;

const ROW: f32 = 56.0;
const ICON: f32 = 48.0;
/// Where the columns after the name start, from the right.
const ID: f32 = 190.0;
const VERSION: f32 = 70.0;

struct Row {
	id: TitleId,
	name: String,
	version: String,
	/// With the time when it came.
	icon: Option<(TextureHandle, f64)>,
}

impl Row {
	fn thumb(&self) -> Thumb<'_> {
		match &self.icon {
			Some((icon, came)) => Thumb::Picture(icon, *came),
			None => Thumb::Glyph(Glyph::App),
		}
	}

	fn name(&self) -> &str {
		if self.name.is_empty() {
			self.id.as_str()
		} else {
			&self.name
		}
	}
}

#[derive(Default)]
pub struct Apps {
	/// `None` until the console was asked.
	rows: Option<Vec<Row>>,
	selected: Option<TitleId>,
	/// Rows in the place of tiles.
	list: bool,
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
			let came = row.icon.as_ref().map_or_else(|| motion::now(ctx), |(_, came)| *came);
			row.icon = app
				.icon
				.map(|icon| (ctx.load_texture(app.id.as_str(), icon, TextureOptions::LINEAR), came));
			(row.name, row.version) = (app.name, app.version);
			self.sort();
		}
	}

	fn sort(&mut self) {
		if let Some(rows) = &mut self.rows {
			rows.sort_by_cached_key(|row| (row.name.is_empty(), row.name.to_lowercase(), row.id.to_string()));
		}
	}

	/// The name and the picture of an application, as far as they are known.
	pub fn known(&self, id: &TitleId) -> Option<(&str, Thumb<'_>)> {
		let row = self.rows.iter().flatten().find(|row| row.id == *id)?;
		Some((&row.name, row.thumb()))
	}

	/// The names that are known.
	pub fn names(&self) -> impl Iterator<Item = (&TitleId, &str)> {
		self.rows.iter().flatten().map(|row| (&row.id, row.name.as_str()))
	}

	#[cfg(test)]
	pub fn chosen(&self) -> Option<String> {
		self.selected.as_ref().map(TitleId::to_string)
	}

	fn selected(&self) -> Option<&Row> {
		let id = self.selected.as_ref()?;
		self.rows.iter().flatten().find(|row| row.id == *id)
	}
}

impl App {
	pub fn apps_tab(&mut self, ui: &mut Ui) {
		let connected = self.facts.info().is_some();
		kit::header(ui, text::APPS, |ui| self.app_actions(ui, connected));
		match &self.apps.rows {
			None if connected => drop(kit::empty(ui, Glyph::App, text::APPS_READ, "", |_| {})),
			None => drop(kit::empty(
				ui,
				Glyph::App,
				text::NOT_CONNECTED,
				text::APPS_OFFLINE,
				|ui| drop(ui.horizontal_wrapped(|ui| self.wifi_buttons(ui))),
			)),
			Some(rows) if rows.is_empty() => drop(kit::empty(ui, Glyph::App, text::NO_APPS, "", |_| {})),
			Some(_) => {
				let light = motion::fresh(ui.ctx(), Id::unique("app list"), Id::unique(self.apps.list));
				motion::drawn(ui, Vec2::ZERO, light, |ui| self.app_list(ui));
			}
		}
	}

	/// Why this application has to stay: a copy of one of its parts is not whole.
	pub fn uncopied_app(&self, id: &TitleId) -> Option<String> {
		let folders = ["app", "patch", "addcont", "user/00/savedata"];
		let parts = folders.map(|folder| VitaPath::parse(&format!("ux0:{folder}/{id}")));
		self.transfers
			.uncopied(&parts.into_iter().flatten().collect::<Vec<_>>())
	}

	fn app_actions(&mut self, ui: &mut Ui, connected: bool) {
		let selected = self.apps.selected().map(|row| (row.id.clone(), row.name().to_owned()));
		let one = connected && selected.is_some();
		let launch = kit::plain(ui, one, text::LAUNCH).clicked();
		let quit = kit::plain(ui, one, text::QUIT).on_hover_text(text::QUIT_HINT);
		let stays = selected.as_ref().is_some_and(|(id, _)| !removable(id));
		let remove = kit::button(ui, Kind::Danger, one && !stays, Button::new(text::REMOVE));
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
				match self.uncopied_app(&id) {
					Some(why) => self.say(why),
					None => self.questions.push_back(Question::Remove(id, name)),
				}
			}
		}
		ui.add_space(8.0);
		if kit::plain(ui, true, text::INSTALL).clicked() {
			self.transfers.pick(Pick::Package);
		}
		if kit::tool(ui, Glyph::Reload, text::REFRESH, connected, None).clicked() {
			self.console.send(Job::Apps);
		}
		ui.add_space(8.0);
		for (list, glyph, name) in [(false, Glyph::Tiles, text::TILES), (true, Glyph::List, text::LIST)] {
			if kit::tool(ui, glyph, name, true, Some(self.apps.list == list)).clicked() {
				self.apps.list = list;
			}
		}
	}

	fn app_list(&mut self, ui: &mut Ui) {
		let list = self.apps.list;
		let head = list.then(|| {
			ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover())
				.0
		});
		let Some(rows) = &self.apps.rows else { return };
		let current = rows.iter().position(|row| Some(&row.id) == self.apps.selected.as_ref());
		let (mut choose, mut launch) = (None, false);
		let key = |i: usize| Id::unique(("app", rows[i].id.as_str()));
		let salt = ("apps", list);
		let area = ScrollArea::vertical().id_salt(salt).animated(false).auto_shrink(false);
		let area = motion::scroll(ui, Id::unique(salt), area, |ui, area| {
			area.show(ui, |ui| {
				ui.spacing_mut().item_spacing.y = 0.0;
				let width = ui.available_width() - 2.0 * MARGIN;
				let columns = if list { 1 } else { kit::tiles(width) };
				if !list {
					ui.add_space(4.0);
				}
				let (mut line, mut places) = (Rect::NOTHING, Vec::new());
				let mark = kit::Chosen::new(ui, Id::unique("chosen app"));
				for (i, row) in rows.iter().enumerate() {
					// Like in any list, Tab goes to one row and the arrows go on from there.
					let stop = current.unwrap_or(0) == i;
					let (id, selected) = (key(i), current == Some(i));
					let response = if list {
						let response = kit::row(ui, id, ROW, Mark::alone(selected), stop);
						draw(ui, row, response.rect);
						response
					} else {
						let column = i % columns;
						if column == 0 {
							(line, _) = ui.allocate_exact_size(vec2(ui.available_width(), kit::TILE.y), Sense::hover());
						}
						let corner = line.min + vec2(MARGIN + kit::tile_left(width, column), 0.0);
						let place = Rect::from_min_size(corner, kit::TILE);
						let texts = [row.name(), if row.name.is_empty() { "" } else { row.id.as_str() }];
						kit::tile(ui, id, place, row.thumb(), texts, Mark::alone(selected), stop)
					};
					places.push(response.rect);
					response.widget_info(|| {
						let name = text::app(&row.name, row.id.as_str(), &row.version);
						WidgetInfo::selected(Role::ListBoxOption, true, selected, name)
					});
					if response.clicked() {
						choose = Some(i);
					}
					launch |= response.double_clicked();
					if response.has_focus() {
						launch |= selected && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
						if let Some(next) = go(ui, &response, i, columns, rows.len()) {
							// The first press chooses the one that has the focus.
							let next = if selected { next } else { i };
							choose = Some(next);
							let step = vec2(0.0, (next / columns) as f32 - (i / columns) as f32);
							motion::reveal(ui.ctx());
							ui.scroll_to_rect(response.rect.translate(step * response.rect.height()), None);
						}
					}
				}
				if let Some(i) = choose.or(current) {
					let show = if list { kit::Chosen::row } else { kit::Chosen::tile };
					show(mark, ui, key(i), places[i]);
				}
			})
		});
		if let Some(head) = head {
			// Now it is known whether the list has a scroll bar.
			let head = head.with_max_x(area.inner_rect.right());
			for (place, name) in columns(head)
				.into_iter()
				.zip([text::NAME, text::TITLE_ID, text::VERSION])
			{
				kit::write(
					ui,
					place,
					Align2::LEFT_CENTER,
					name,
					look::medium(14.0),
					board(ui).silk_dim,
				);
			}
		}
		if let Some(row) = choose {
			let id = &rows[row].id;
			// After all rows: laying out one that Tab does not reach takes the focus from it.
			ui.memory_mut(|m| m.request_focus(key(row)));
			self.apps.selected = Some(id.clone());
		}
		if let Some(id) = self.apps.selected.clone().filter(|_| launch) {
			self.console.send(Job::Launch(id));
		}
	}
}

const MARGIN: f32 = kit::MARGIN - 6.0;

/// Where the arrow keys go from here.
fn go(ui: &Ui, response: &Response, from: usize, columns: usize, count: usize) -> Option<usize> {
	let keep = EventFilter {
		vertical_arrows: true,
		horizontal_arrows: columns > 1,
		..EventFilter::default()
	};
	ui.memory_mut(|m| m.set_focus_lock_filter(response.id, keep));
	let pressed = |key| ui.input_mut(|i| i.consume_key(Modifiers::NONE, key));
	let last = count - 1;
	if pressed(Key::ArrowDown) {
		// From above a short last line, to its end.
		Some(if from / columns == last / columns {
			from
		} else {
			(from + columns).min(last)
		})
	} else if pressed(Key::ArrowUp) {
		Some(from.checked_sub(columns).unwrap_or(from))
	} else if columns > 1 && pressed(Key::ArrowRight) {
		Some((from + 1).min(last))
	} else if columns > 1 && pressed(Key::ArrowLeft) {
		Some(from.saturating_sub(1))
	} else if pressed(Key::Home) {
		Some(0)
	} else if pressed(Key::End) {
		Some(last)
	} else {
		None
	}
}

/// The places of name, title ID and version.
fn columns(line: Rect) -> [Rect; 3] {
	let starts = [
		line.left() + kit::GUTTER + ICON + 12.0,
		line.right() - ID,
		line.right() - VERSION,
	];
	let ends = [starts[1] - 8.0, starts[2] - 8.0, line.right()];
	[0, 1, 2].map(|i| Rect::from_min_max(pos2(starts[i], line.top()), pos2(ends[i], line.bottom())))
}

fn draw(ui: &Ui, row: &Row, place: Rect) {
	if !ui.is_rect_visible(place) {
		return;
	}
	let icon = pos2(place.left() + kit::GUTTER, place.center().y - ICON / 2.0);
	row.thumb().paint(ui, Rect::from_min_size(icon, vec2(ICON, ICON)));
	let board = board(ui);
	let texts = [row.name(), row.id.as_str(), &row.version];
	for ((place, text), colour) in
		columns(place)
			.into_iter()
			.zip(texts)
			.zip([board.silk, board.silk_dim, board.silk_dim])
	{
		kit::write(ui, place, Align2::LEFT_CENTER, text, kit::body(ui), colour);
	}
}
