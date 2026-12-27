//! What the Files tab looks like.

use eframe::egui::containers::menu::menu_style;
use eframe::egui::text::{CCursor, CCursorRange, LayoutJob, TextFormat};
use eframe::egui::text_edit::TextEditState;
use eframe::egui::{
	Align, Align2, Button, CentralPanel, Context, Event, EventFilter, Frame, Id, Key, KeyboardShortcut, Label, Layout,
	Margin, Modifiers, Panel, PointerButton, Popup, PopupAnchor, PopupKind, Pos2, Rect, Response, RichText, Role,
	ScrollArea, Sense, Stroke, StrokeKind, Style, TextStyle, Ui, UiBuilder, Vec2, WidgetInfo, pos2, vec2,
};
use jiff::tz::TimeZone;
use vita_link::VitaPath;

use super::super::kit::{self, GUTTER, Glyph, Mark, PathClick, Thumb};
use super::super::look::{self, board};
use super::super::questions::findings;
use super::super::transfers::can_drop;
use super::super::{App, apps::Apps, motion};
use super::{Do, Files, PATIENCE, Seen, Typed, glyph, want};
use crate::console::NotListed;
use crate::console::files::amount;
use crate::files::{Area, Column, Folder, Item, Kind, Pick, Want, within};
use crate::text;

/// From this width on, the sheet has the places at its side and names on its buttons.
const WIDE: f32 = 620.0;
/// From this width on, the window has room for the preview.
const ROOMY: f32 = 900.0;
const PLACES: f32 = 164.0;
const PREVIEW: f32 = 236.0;
const MENU: f32 = 230.0;
const ROW: f32 = 30.0;
/// Beside the tiles.
const INSET: f32 = 8.0;
/// Of the columns after the name.
const SIZE: f32 = 84.0;
const KIND: f32 = 104.0;
const CHANGED: f32 = 128.0;

const COMMAND: Modifiers = Modifiers::COMMAND;

/// The list has the keyboard as a whole; the entry at the keyboard is its part.
fn list_id() -> Id {
	Id::unique("files list")
}

fn menu_id() -> Id {
	Id::unique("files menu")
}

/// A name for a control that has none of its own.
fn call(ui: &Ui, response: &Response, name: &str) {
	ui.ctx()
		.accesskit_node_builder(response.id, |node| node.set_label(name));
}

/// A line between the parts of a menu.
fn divide(ui: &mut Ui) {
	let (place, _) = ui.allocate_exact_size(vec2(ui.available_width(), 9.0), Sense::hover());
	let line = Stroke::new(1.0, board(ui).line);
	ui.painter().hline(place.x_range(), place.center().y, line);
}

/// The places of the columns in a row. A narrow list has fewer.
pub(super) struct Columns {
	pub name: Rect,
	pub size: Option<Rect>,
	kind: Option<Rect>,
	changed: Option<Rect>,
}

impl Columns {
	/// Of a row in this folder. The name of an application needs the room of the size, which its folder does not have.
	pub fn of(row: Rect, folder: &Folder, app: bool) -> Self {
		let mut right = row.right() - 10.0;
		let mut take = |width: f32| {
			let place = Rect::from_min_max(pos2(right - width, row.top()), pos2(right, row.bottom()));
			right -= width + 12.0;
			place
		};
		let changed = (folder.dated && row.width() >= 560.0).then(|| take(CHANGED));
		let kind = (row.width() >= 440.0).then(|| take(KIND));
		let size = (folder.sized && !app).then(|| take(SIZE));
		let left = pos2(row.left() + GUTTER, row.top());
		Self {
			name: Rect::from_min_max(left, pos2(right, row.bottom())),
			size,
			kind,
			changed,
		}
	}
}

/// The name of an entry's application, if it has one and the name is known.
fn title<'a>(apps: &'a Apps, item: &Item) -> Option<&'a str> {
	let (name, _) = apps.known(item.id.as_ref()?)?;
	Some(name).filter(|name| !name.is_empty())
}

/// What stands for an entry, without a look into it.
fn thumb<'a>(apps: &'a Apps, item: &Item) -> Thumb<'a> {
	let app = item.id.as_ref().and_then(|id| apps.known(id));
	match app {
		Some((_, picture @ Thumb::Picture(..))) => picture,
		_ => Thumb::Glyph(glyph(item.kind)),
	}
}

fn picture(seen: &Seen) -> Option<Thumb<'_>> {
	Some(Thumb::Picture(seen.picture.as_ref()?, seen.came))
}

fn entry_name(apps: &Apps, item: &Item) -> String {
	let size = if item.is_dir {
		String::new()
	} else {
		text::bytes(item.size)
	};
	let parts = [
		item.label.as_str(),
		title(apps, item).unwrap_or_default(),
		text::kind(item.kind),
		&size,
		if item.locked.is_some() { text::PROTECTED } else { "" },
	];
	let parts: Vec<_> = parts.into_iter().filter(|part| !part.is_empty()).collect();
	parts.join(", ")
}

impl Files {
	/// A button for something that can be done, or whose tooltip says why not.
	fn offer(&self, ui: &mut Ui, kind: kit::Kind, button: Button<'_>, act: Do) -> Option<Do> {
		let may = self.may(&act);
		let response = kit::button(ui, kind, may.is_ok(), button);
		let clicked = response.clicked();
		if let Err(why) = may
			&& !why.is_empty()
		{
			response.on_disabled_hover_text(why);
		}
		clicked.then_some(act)
	}

	/// The same with only a glyph.
	fn tool(&self, ui: &mut Ui, glyph: Glyph, name: &str, act: Do) -> Option<Do> {
		let may = self.may(&act);
		let response = kit::tool(ui, glyph, name, may.is_ok(), None);
		let clicked = response.clicked();
		if let Err(why) = may
			&& !why.is_empty()
		{
			response.on_disabled_hover_text(why);
		}
		clicked.then_some(act)
	}

	fn open_menu(&mut self, ctx: &Context, at: Pos2, from: Id) {
		self.menu = (at, from);
		Popup::open_id(ctx, menu_id());
	}

	/// The menu for the chosen entries, or for the open folder when none is chosen.
	fn menu(&mut self, ui: &Ui) -> Option<Do> {
		let style = |style: &mut Style| {
			menu_style(style);
			style.spacing.button_padding = vec2(10.0, 4.0);
			style.spacing.item_spacing.y = 0.0;
		};
		let (at, from) = self.menu;
		let ctx = ui.ctx();
		let menu = Popup::new(menu_id(), ctx.clone(), PopupAnchor::Position(at), ui.layer_id())
			.kind(PopupKind::Menu)
			.layout(Layout::top_down_justified(Align::Min))
			.style(style)
			.width(MENU)
			.gap(0.0)
			.open_memory(None)
			.anchor_widget(from)
			.accessible_name(text::MORE)
			.show(|ui| {
				if self.chosen().next().is_some() {
					self.entry_menu(ui)
				} else {
					self.folder_menu(ui)
				}
			});
		let what = menu.and_then(|menu| menu.inner);
		if what.is_some() {
			// The popup closes by itself only after a click of the mouse.
			Popup::close_id(ctx, menu_id());
		}
		let open = Popup::is_id_open(ctx, menu_id());
		// What had the keyboard in the menu is gone.
		if self.menu_open && !open && ctx.memory(|m| m.focused().is_none()) {
			self.focus = true;
		}
		self.menu_open = open;
		what
	}

	/// A line of the menu.
	fn menu_line(&self, ui: &mut Ui, name: impl Into<RichText>, keys: &str, act: Do) -> Option<Do> {
		let button = Button::new(name.into()).shortcut_text(keys);
		let button = if self.may(&act).is_ok() {
			button
		} else {
			button.stroke(Stroke::NONE)
		};
		self.offer(ui, kit::Kind::Plain, button, act)
	}

	fn entry_menu(&self, ui: &mut Ui) -> Option<Do> {
		let mut what = None;
		let mut line = |ui: &mut Ui, name: RichText, keys: &str, act| {
			what = self.menu_line(ui, name, keys, act).or(what.take());
		};
		let mut danger = RichText::new(text::DELETE);
		if self.may(&Do::Delete).is_ok() {
			danger = danger.color(board(ui).fault);
		}
		let save = ui.format_shortcut(&KeyboardShortcut::new(COMMAND, Key::S));
		let copy = ui.format_shortcut(&KeyboardShortcut::new(COMMAND, Key::C));
		let single = self.single();
		if single.is_some_and(|item| item.kind == Kind::Package) {
			line(ui, text::INSTALL_HERE.into(), "", Do::Install);
		}
		line(ui, text::OPEN.into(), "Enter", Do::Open);
		line(ui, text::COPY_OUT.into(), &save, Do::Copy);
		divide(ui);
		line(ui, text::RENAME.into(), "F2", Do::Rename);
		line(ui, danger, "Del", Do::Delete);
		divide(ui);
		line(ui, text::COPY_PATH.into(), &copy, Do::CopyPath);
		if self.may(&Do::Count).is_ok() {
			line(ui, text::COUNT.into(), "", Do::Count);
		}
		if let Some(path) = single.filter(|item| item.is_dir).and_then(|item| item.path.clone()) {
			line(ui, self.pin_name(&path).into(), "", Do::Pin(path));
		}
		what
	}

	fn folder_menu(&self, ui: &mut Ui) -> Option<Do> {
		let mut what = None;
		let mut line = |ui: &mut Ui, name: &str, keys: &str, act| {
			what = self.menu_line(ui, name, keys, act).or(what.take());
		};
		let send = ui.format_shortcut(&KeyboardShortcut::new(COMMAND, Key::O));
		let all = ui.format_shortcut(&KeyboardShortcut::new(COMMAND, Key::A));
		let path = self.history.path();
		line(ui, text::NEW_FOLDER, "", Do::New);
		line(ui, text::SEND_FILES, &send, Do::Send);
		line(ui, text::SEND_FOLDER, "", Do::SendFolder);
		divide(ui);
		line(ui, text::CHOOSE_ALL, &all, Do::All);
		line(ui, text::COPY_PATH, "", Do::CopyPath);
		line(ui, self.pin_name(path), "", Do::Pin(path.clone()));
		line(ui, text::REFRESH, "F5", Do::Reload);
		what
	}

	fn pin_name(&self, path: &VitaPath) -> &'static str {
		if self.settings.pins.contains(path) {
			text::UNPIN
		} else {
			text::PIN
		}
	}

	/// The places at the side, with the glyph and the name of each.
	fn place_list(&self, partitions: &[String]) -> Vec<(Glyph, String, VitaPath)> {
		let there = self.places.as_deref().unwrap_or_default();
		let places = Area::PLACES.iter().filter(|(area, ..)| there.contains(area));
		let places = places.filter_map(|(area, path, _)| {
			let glyph = match area {
				Area::Applications => Glyph::App,
				Area::Saves => Glyph::Save,
				Area::Pictures => Glyph::Picture,
				Area::Music => Glyph::Sound,
				Area::Videos => Glyph::Film,
				Area::Plugins => Glyph::Plugin,
				Area::Data | Area::Other => Glyph::Folder,
			};
			Some((glyph, text::area(*area).to_owned(), VitaPath::parse(path).ok()?))
		});
		let pins = self.settings.pins.iter().map(|path| {
			let name = if path.is_root() { path.as_str() } else { path.name() };
			(Glyph::Pin, text::name(name), path.clone())
		});
		let drives = partitions.iter().filter_map(|partition| {
			let path = VitaPath::parse(&format!("{partition}:")).ok()?;
			Some((Glyph::Drive, path.to_string(), path))
		});
		places.chain(pins).chain(drives).collect()
	}

	fn show_places(&mut self, ui: &mut Ui, partitions: &[String]) -> Option<Do> {
		let places = self.place_list(partitions);
		let open = self.history.path();
		// The one that is nearest to the open folder.
		let current = (0..places.len())
			.filter(|i| within(open, &places[*i].2))
			.max_by_key(|i| places[*i].2.as_str().len());
		let id = |i: usize| Id::unique(("place", i));
		let stop = self
			.place
			.unwrap_or(current.unwrap_or(0))
			.min(places.len().saturating_sub(1));
		let mut what = None;
		ui.spacing_mut().item_spacing.y = 0.0;
		ui.add_space(6.0);
		let mut moved = None;
		let (mark, mut open) = (kit::Chosen::new(ui, Id::unique("open place")), None);
		for (i, (glyph, name, path)) in places.iter().enumerate() {
			let drive = |i: usize| places.get(i).is_some_and(|(glyph, ..)| *glyph == Glyph::Drive);
			if i > 0 && drive(i) && !drive(i - 1) {
				ui.add_space(12.0);
			}
			let chosen = current == Some(i);
			let response = kit::row(ui, id(i), ROW, Mark::alone(chosen), stop == i);
			response.widget_info(|| WidgetInfo::selected(Role::Button, true, chosen, name));
			let row = response.rect;
			if chosen {
				// By its path, because the console tells the places one after the other.
				open = Some((Id::unique(("open place", path.as_str())), row));
			}
			let picture = Rect::from_center_size(pos2(row.left() + GUTTER + 10.0, row.center().y), Vec2::splat(16.0));
			let light = motion::lit(ui.ctx(), id(i).with("glyph"), chosen || response.hovered());
			let colour = board(ui).silk_dim.lerp_to_gamma(board(ui).silk, light);
			glyph.paint(ui.painter(), picture, colour);
			let rest = Rect::from_min_max(pos2(picture.right() + 8.0, row.top()), row.max - vec2(4.0, 0.0));
			kit::write(ui, rest, Align2::LEFT_CENTER, name, look::medium(15.0), board(ui).silk);
			if response.clicked() {
				self.place = Some(i);
				what = Some(Do::Go(path.clone()));
			}
			if response.has_focus() {
				let keep = EventFilter {
					vertical_arrows: true,
					..EventFilter::default()
				};
				ui.memory_mut(|m| m.set_focus_lock_filter(response.id, keep));
				let pressed = |key| ui.input_mut(|i| i.consume_key(Modifiers::NONE, key));
				if pressed(Key::ArrowDown) {
					moved = Some((i + 1).min(places.len() - 1));
				} else if pressed(Key::ArrowUp) {
					moved = Some(i.saturating_sub(1));
				}
			}
			let response = response.on_hover_text(path.as_str());
			if *glyph == Glyph::Pin {
				Popup::context_menu(&response).show(|ui| {
					if kit::plain(ui, true, text::UNPIN).clicked() {
						what = Some(Do::Pin(path.clone()));
					}
				});
			}
		}
		if let Some((key, row)) = open {
			mark.row(ui, key, row);
		}
		if let Some(next) = moved {
			self.place = Some(next);
			// After all rows, like in the list of applications.
			ui.memory_mut(|m| m.request_focus(id(next)));
		} else if ui.memory(|m| {
			m.focused()
				.is_none_or(|focus| !(0..places.len()).any(|i| id(i) == focus))
		}) {
			self.place = None;
		}
		what
	}
}

impl App {
	/// Everything of the tab. What the user asked for is done after it.
	pub(super) fn show_files(&mut self, ui: &mut Ui, partitions: &[String]) -> Option<Do> {
		let wide = ui.available_width() >= WIDE;
		let roomy = ui.ctx().content_rect().width() >= ROOMY;
		let mut wants = Vec::new();
		let mut what = kit::header(ui, text::FILES, |ui| self.files_actions(ui, wide, roomy));
		let none = Frame::NONE;
		let line = |ui: &Ui, from: Pos2, to: Pos2| {
			let stroke = Stroke::new(1.0, board(ui).line);
			ui.painter().line_segment([from, to], stroke);
		};
		let way = Panel::top("files way")
			.resizable(false)
			.show_separator_line(false)
			.frame(none.inner_margin(Margin::symmetric(kit::MARGIN as i8, 6)))
			.show(ui, |ui| self.way(ui, wide));
		let place = way.response.rect;
		line(ui, place.left_bottom(), place.right_bottom());
		what = what.or(way.inner);
		let status = Panel::bottom("files status")
			.resizable(false)
			.show_separator_line(false)
			.frame(none.inner_margin(Margin::symmetric(kit::MARGIN as i8, 6)))
			.show(ui, |ui| self.status(ui));
		let place = status.response.rect;
		line(ui, place.left_top(), place.right_top());
		if wide {
			let places = Panel::left("files places")
				.exact_size(PLACES)
				.resizable(false)
				.show_separator_line(false)
				.frame(none)
				.show(ui, |ui| {
					ScrollArea::vertical()
						.id_salt("files places")
						.animated(false)
						.auto_shrink(false)
						.show(ui, |ui| self.files.show_places(ui, partitions))
						.inner
				});
			let place = places.response.rect;
			line(ui, place.right_top(), place.right_bottom());
			what = what.or(places.inner);
		}
		if roomy && self.files.settings.preview {
			// First, because the user looks at this one.
			wants.extend(self.files.preview_want());
			let preview = Panel::right("files preview")
				.exact_size(PREVIEW)
				.resizable(false)
				.show_separator_line(false)
				.frame(none)
				.show(ui, |ui| self.preview(ui));
			let place = preview.response.rect;
			line(ui, place.left_top(), place.left_bottom());
			what = what.or(preview.inner);
		}
		let entries = CentralPanel::no_frame().show(ui, |ui| {
			let files = &self.files;
			let path = files.folder.as_ref().map(|folder| folder.path.as_str());
			let shows = Id::unique((path, files.failed.is_some(), files.tiles()));
			let light = motion::fresh(ui.ctx(), Id::unique("entries"), shows);
			let aside = vec2(files.turn * motion::ASIDE * (1.0 - light), 0.0);
			motion::drawn(ui, aside, light, |ui| {
				if self.files.folder.is_some() {
					self.entries(ui, &mut wants)
				} else {
					self.no_entries(ui)
				}
			})
		});
		what = what.or(entries.inner).or(self.files.menu(ui));
		wants.retain(|want| !self.files.seen.has(want));
		self.want(wants);
		what
	}

	/// What can be done with the chosen entries and the open folder, and how it is shown.
	fn files_actions(&mut self, ui: &mut Ui, wide: bool, roomy: bool) -> Option<Do> {
		let mut what = None;
		let files = &mut self.files;
		let (plain, danger) = (kit::Kind::Plain, kit::Kind::Danger);
		for (kind, glyph, name, act) in [
			(plain, Glyph::Fetch, text::COPY_OUT, Do::Copy),
			(plain, Glyph::Send, text::SEND_FILES, Do::Send),
		] {
			let clicked = if wide {
				files.offer(ui, kind, Button::new((glyph.atom(), name)), act)
			} else {
				files.tool(ui, glyph, name, act)
			};
			what = clicked.or(what);
		}
		if wide {
			what = files.offer(ui, plain, Button::new(text::NEW_FOLDER), Do::New).or(what);
			what = files.offer(ui, danger, Button::new(text::DELETE), Do::Delete).or(what);
		}
		let more = kit::plain(ui, files.folder.is_some(), text::MORE);
		if more.clicked() {
			files.open_menu(ui.ctx(), more.rect.left_bottom(), more.id);
		}
		ui.add_space(8.0);
		let (area, tiles) = (files.area(), files.tiles());
		let mut save = false;
		for (as_tiles, glyph, name) in [(false, Glyph::List, text::LIST), (true, Glyph::Tiles, text::TILES)] {
			if kit::tool(ui, glyph, name, true, Some(tiles == as_tiles)).clicked() && tiles != as_tiles {
				files.settings.set_tiles(area, as_tiles);
				files.scroll = true;
				files.turn = 0.0;
				save = true;
			}
		}
		if roomy {
			let preview = files.settings.preview;
			if kit::tool(ui, Glyph::Picture, text::PREVIEW, true, Some(preview)).clicked() {
				files.settings.preview = !preview;
				save = true;
			}
		}
		if save {
			self.save_settings();
		}
		what
	}

	/// The row with the way: back, forward, up, the path and the filter.
	fn way(&mut self, ui: &mut Ui, wide: bool) -> Option<Do> {
		const FILTER: f32 = 150.0;
		let mut what = None;
		ui.horizontal(|ui| {
			ui.spacing_mut().item_spacing.x = 4.0;
			for (glyph, name, act) in [
				(Glyph::Back, text::BACK, Do::Back),
				(Glyph::Forward, text::FORWARD, Do::Forward),
				(Glyph::Up, text::UP, Do::Up),
				(Glyph::Reload, text::REFRESH, Do::Reload),
			] {
				what = self.files.tool(ui, glyph, name, act).or(what.take());
			}
			let mut filtering = wide || self.files.searching || !self.files.filter.is_empty();
			if !wide {
				let search = kit::tool(ui, Glyph::Search, text::FILTER, true, Some(filtering));
				if search.clicked() {
					filtering = !filtering;
					self.files.searching = filtering;
					if !filtering {
						what = Some(Do::Unfilter);
					}
				}
			}
			let room = ui.available_width();
			if wide || !filtering {
				let width = if wide { room - FILTER - 4.0 } else { room };
				ui.allocate_ui(vec2(width, 28.0), |ui| {
					ui.set_width(width);
					what = self.path_bar(ui).or(what.take());
				});
			}
			if filtering {
				let width = ui.available_width();
				let mut filter = self.files.filter.clone();
				let field = kit::field(ui, &mut filter, width, text::FILTER, false);
				call(ui, &field, text::FILTER);
				if !wide && std::mem::take(&mut self.files.searching) && self.files.filter.is_empty() {
					// Only while it has the keyboard, or a filter in it.
					if field.has_focus() || !field.lost_focus() {
						self.files.searching = true;
					}
					if !field.has_focus() && !field.lost_focus() {
						field.request_focus();
					}
				}
				if field.changed() {
					self.filter(filter);
				}
				if field.lost_focus() {
					let (enter, escape) = ui.input(|i| (i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
					if escape {
						what = Some(Do::Unfilter);
					}
					self.files.focus |= enter || escape;
				}
			}
		});
		what
	}

	fn path_bar(&mut self, ui: &mut Ui) -> Option<Do> {
		let Some(typed) = &mut self.files.typed else {
			let path = self.files.history.path();
			let root = format!("{}:", path.partition());
			let folders = path.rest().split('/').filter(|name| !name.is_empty());
			let names: Vec<_> = [root.clone()]
				.into_iter()
				.chain(folders.clone().map(text::name))
				.collect();
			let names: Vec<_> = names.iter().map(String::as_str).collect();
			return match kit::path(ui, &names, text::TYPE_PATH)? {
				PathClick::Segment(i) => {
					let root = VitaPath::parse(&root);
					let path = folders.take(i).fold(root, |path, name| path?.join(name));
					Some(Do::Go(path.ok()?))
				}
				PathClick::Edit => {
					let text = path.to_string();
					self.files.typed = Some(Typed { text, open: false });
					None
				}
			};
		};
		let width = ui.available_width();
		let path = |text: &str| VitaPath::parse(text.trim().trim_end_matches('/'));
		let bad = path(&typed.text).is_err();
		let field = kit::field(ui, &mut typed.text, width, "", bad);
		call(ui, &field, text::TYPE_PATH);
		if !typed.open {
			typed.open = true;
			let end = typed.text.chars().count();
			select(ui, &field, end);
		}
		if !field.lost_focus() {
			return None;
		}
		if !ui.input(|i| i.key_pressed(Key::Enter)) {
			self.files.typed = None;
			ui.ctx().request_repaint();
			return None;
		}
		// Letters can come in the same pass as Enter.
		match path(&typed.text) {
			Ok(path) => Some(Do::Go(path)),
			Err(e) => {
				typed.open = false;
				self.say(text::bad_folder(&e.to_string()));
				self.message.typed = true;
				None
			}
		}
	}

	/// How much there is, and how much of it is chosen.
	fn status(&mut self, ui: &mut Ui) {
		let mut parts = Vec::new();
		if let Some(folder) = &self.files.folder {
			let (all, shown) = (folder.items.len(), folder.shown.len());
			parts.push(if folder.filtered() {
				text::some_entries(shown, all)
			} else {
				text::entries(all)
			});
			let chosen: Vec<_> = folder.chosen().collect();
			if !chosen.is_empty() {
				let bytes = chosen.iter().fold(0_u64, |sum, item| sum.saturating_add(item.size));
				parts.push(text::chosen(chosen.len(), bytes));
			}
			if let Some(why) = &folder.closed {
				parts.push(why.clone());
			}
		}
		if let Some(count) = &self.files.count {
			parts.push(match &count.result {
				None => text::counting(&count.tally),
				Some(Ok(())) => {
					let names = text::names(count.paths.iter().map(VitaPath::name));
					format!("{names}: {}", text::tally(&count.tally))
				}
				Some(Err(why)) => text::not_counted(why),
			});
		}
		let line = parts.join("  ·  ");
		let line = if line.is_empty() { " ".to_owned() } else { line };
		let colour = board(ui).silk_dim;
		let label = Label::new(RichText::new(line).color(colour).text_style(TextStyle::Small)).truncate();
		ui.add(label);
	}

	/// Why there is no list, and the one next step.
	fn no_entries(&mut self, ui: &mut Ui) -> Option<Do> {
		let mut what = None;
		let mut next = |ui: &mut Ui, name: &str, act: Do| {
			if kit::button(ui, kit::Kind::Gold, true, Button::new(name)).clicked() {
				what = Some(act);
			}
		};
		match &self.files.failed {
			None => {
				let long = self.files.asked.is_some_and(|(_, since)| since.elapsed() >= PATIENCE);
				match self.transfers.running() {
					_ if !long => {}
					Some(running) => drop(kit::empty(ui, Glyph::Transfers, text::READS_LATER, &running, |ui| {
						next(ui, text::SHOW_TRANSFERS, Do::Transfers);
					})),
					None => drop(kit::empty(ui, Glyph::Folder, text::READS_FOLDER, "", |_| {})),
				}
			}
			Some(NotListed::Missing) => {
				let up = self.files.may(&Do::Up).is_ok();
				let missing = text::no_folder(self.files.path());
				kit::empty(ui, Glyph::Folder, &missing, "", |ui| {
					if up {
						next(ui, text::UP, Do::Up);
					} else {
						next(ui, text::TRY_AGAIN, Do::Reload);
					}
				});
			}
			Some(NotListed::Busy) => {
				drop(kit::empty(
					ui,
					Glyph::Transfers,
					text::OTHER_PROGRAM,
					text::OTHER_PROGRAM_FIX,
					|_| {},
				));
			}
			Some(NotListed::Failed(why)) => {
				kit::empty(ui, Glyph::Folder, text::NOT_READ, why, |ui| {
					next(ui, text::TRY_AGAIN, Do::Reload);
				});
			}
		}
		what
	}

	/// The list or the tiles of the open folder. Only what is on the window is laid out.
	fn entries(&mut self, ui: &mut Ui, wants: &mut Vec<Want>) -> Option<Do> {
		let tiles = self.files.tiles();
		let mut what = None;
		let head = (!tiles).then(|| {
			let size = vec2(ui.available_width(), 28.0);
			ui.allocate_exact_size(size, Sense::hover()).0
		});
		let Self {
			files, apps, console, ..
		} = &mut *self;
		let Some(folder) = &mut files.folder else { return None };
		files.targets.clear();
		let (mut picked, mut asks, mut opens, mut typed) = (None, None, false, None);
		let (count, position) = (folder.shown.len(), folder.position());
		let height = if tiles { kit::TILE.y } else { ROW };
		let scroll = std::mem::take(&mut files.scroll);
		let mut columns = 1;
		let mut unnamed = Vec::new();
		let salt = ("files", folder.path.as_str(), tiles);
		let area = ScrollArea::vertical().id_salt(salt).animated(false).auto_shrink(false);
		let shown = Id::unique(salt);
		let area = motion::scroll(ui, shown, area, |ui, area| {
			area.show_viewport(ui, |ui, view| {
				let width = ui.available_width();
				if tiles {
					columns = kit::tiles(width - 2.0 * INSET);
				}
				let all = vec2(width, (count.div_ceil(columns) as f32 * height).max(view.height()));
				let origin = ui.allocate_exact_size(all, Sense::hover()).0.min;
				let place = |i: usize| {
					let at = vec2(0.0, (i / columns) as f32 * height);
					if tiles {
						let left = INSET + kit::tile_left(width - 2.0 * INSET, i % columns);
						Rect::from_min_size(origin + at + vec2(left, 0.0), kit::TILE)
					} else {
						Rect::from_min_size(origin + at, vec2(width, height))
					}
				};
				// A finger scrolls, so it draws no rectangle.
				let sense = if tiles && !ui.input(eframe::egui::InputState::any_touches) {
					Sense::click_and_drag()
				} else {
					Sense::click()
				};
				let ground = view.translate(origin.to_vec2());
				let list = ui.interact(ground, list_id(), sense);
				list.widget_info(|| WidgetInfo::labeled(Role::ListBox, true, text::files_in(folder.path.as_str())));
				// `Enter` counts as a click too, and is not meant here.
				if list.clicked_by(PointerButton::Primary) {
					folder.none();
					list.request_focus();
				}
				if list.secondary_clicked() {
					folder.none();
					asks = ui.input(|i| i.pointer.interact_pos());
				}
				if list.drag_started() {
					files.band = ui.input(|i| i.pointer.press_origin()).map(|at| at - origin.to_vec2());
				}
				let band = files.band.zip(ui.input(|i| i.pointer.latest_pos()));
				let band = band.map(|(from, to)| Rect::from_two_pos(from + origin.to_vec2(), to));
				if let Some(band) = band {
					for (i, item) in folder.shown.iter().enumerate() {
						folder.items[*item].chosen = place(i).shrink(6.0).intersects(band);
					}
				}
				if !list.dragged() {
					files.band = None;
				}
				let id = |i: usize| Id::unique(("file", &folder.items[folder.shown[i]].name));
				if let Some(at) = position {
					kit::focus_part(&list, place(at).shrink(3.0), [shown, id(at)], ground);
					if scroll {
						// The field for a name has to be there for the next letter.
						if files.rename.is_none() {
							motion::reveal(ui.ctx());
						}
						ui.scroll_to_rect(place(at), None);
					}
				} else {
					kit::focus_place(&list, ground.shrink(3.0));
				}

				let first = (view.top() / height).max(0.0) as usize * columns;
				let last = ((view.bottom() / height).ceil().max(0.0) as usize * columns).min(count);
				// A field that scrolled away has lost the keyboard.
				let shows = |name: &str| (first..last).any(|i| folder.items[folder.shown[i]].name == name);
				if !scroll && files.rename.as_ref().is_some_and(|rename| !shows(&rename.from)) {
					files.rename = None;
				}
				let mut chosen = (0..count).filter(|i| folder.items[folder.shown[*i]].chosen);
				let alone = chosen.next().filter(|_| chosen.next().is_none());
				let frame = kit::Chosen::new(ui, shown.with("chosen"));
				for i in first..last {
					let (number, item) = (folder.shown[i], &folder.items[folder.shown[i]]);
					let (id, rect) = (id(i), place(i));
					let columns = Columns::of(rect, folder, title(apps, item).is_some());
					let app = item.id.as_ref();
					unnamed.extend(
						app.filter(|id| apps.known(id).is_some_and(|(name, _)| name.is_empty()))
							.cloned(),
					);
					let renames = files.rename.as_mut().filter(|rename| rename.from == item.name);
					let mark = match alone {
						Some(alone) => Mark::alone(alone == i),
						None => Mark::of(i, |i| folder.shown.get(i).is_some_and(|i| folder.items[*i].chosen)),
					};
					let response = if tiles {
						let picture = want(item, false);
						let seen = picture.as_ref().and_then(|want| files.seen.get(want));
						let small = match seen {
							Some(seen) => self::picture(seen),
							None => {
								wants.extend(picture);
								None
							}
						};
						let texts = match title(apps, item) {
							Some(title) => [title, &item.label],
							None => [item.label.as_str(), ""],
						};
						let small = small.unwrap_or_else(|| thumb(apps, item));
						kit::tile(ui, id, rect, small, texts, mark, false)
					} else {
						let mut line = ui.new_child(UiBuilder::new().max_rect(rect));
						let response = kit::row(&mut line, id, ROW, mark, false);
						draw(ui, apps, item, &columns, renames.is_some());
						response
					};
					if item.is_dir
						&& let Some(path) = &item.path
					{
						files.targets.push((rect.intersect(ground), path.clone()));
					}
					response.widget_info(|| {
						let name = entry_name(apps, item);
						WidgetInfo::selected(Role::ListBoxOption, true, item.chosen, name)
					});
					if position == Some(i) {
						ui.ctx()
							.accesskit_node_builder(list_id(), |node| node.set_active_descendant(id.accesskit_id()));
					}
					if let Some(why) = &item.locked {
						let corner = if tiles {
							Rect::from_min_size(rect.right_top() + vec2(-32.0, 12.0), Vec2::splat(16.0))
						} else {
							Rect::from_center_size(pos2(columns.name.right() - 8.0, rect.center().y), Vec2::splat(16.0))
						};
						Glyph::Lock.paint(ui.painter(), corner, board(ui).silk_dim);
						ui.interact(corner, id.with("lock"), Sense::hover()).on_hover_text(why);
					}
					let (keys, at) = ui.input(|i| (i.modifiers, i.pointer.interact_pos()));
					let gutter = !tiles && at.is_some_and(|at| at.x < rect.left() + GUTTER);
					if response.clicked() {
						let how = if keys.shift {
							Pick::Range
						} else if keys.command || gutter {
							Pick::Toggle
						} else {
							Pick::One
						};
						picked = Some((number, how));
						opens |= response.double_clicked() && how == Pick::One;
					}
					if response.secondary_clicked() {
						if !item.chosen {
							picked = Some((number, Pick::One));
						}
						asks = at;
					}
					if let Some(rename) = renames {
						let rect = if tiles {
							Rect::from_min_size(rect.min + vec2(4.0, 110.0), vec2(rect.width() - 8.0, 28.0))
						} else {
							columns.name.with_min_x(columns.name.left() + 26.0)
						};
						let mut line = ui.new_child(UiBuilder::new().max_rect(rect));
						let field = kit::field(&mut line, &mut rename.to.text, rect.width(), "", false);
						call(ui, &field, text::NEW_NAME);
						if !rename.to.open {
							rename.to.open = true;
							select(ui, &field, stem(&rename.to.text, item.is_dir));
						}
						if field.lost_focus() {
							typed = Some(ui.input(|i| i.key_pressed(Key::Enter)));
						}
					}
				}
				if let Some(alone) = alone {
					let show = if tiles { kit::Chosen::tile } else { kit::Chosen::row };
					show(frame, ui, id(alone), place(alone));
				}
				if let Some(band) = band {
					let gold = Stroke::new(1.0, board(ui).gold);
					ui.painter().rect_stroke(band, 0.0, gold, StrokeKind::Inside);
				}
				(list, ground.height())
			})
		});
		let (list, page) = area.inner;
		if files.unnamed != unnamed {
			files.unnamed.clone_from(&unnamed);
			console.name(unnamed);
		}
		if let Some((number, how)) = picked {
			folder.pick(number, how);
		}
		if let Some(at) = asks {
			files.open_menu(ui.ctx(), at, list.id);
		}
		if opens {
			what = Some(Do::Open);
		}
		if count == 0 {
			let mut inside = ui.new_child(UiBuilder::new().max_rect(area.inner_rect));
			what = self.empty_folder(&mut inside).or(what);
		}
		if let Some(head) = head {
			// Now it is known whether the list has a scroll bar.
			self.head(ui, head.with_max_x(area.inner_rect.right()));
		}
		// The key that ends the typing is not one for the list.
		let typing = typed.is_some();
		match typed {
			Some(true) if !self.finish_rename() => {
				if let Some(rename) = &mut self.files.rename {
					rename.to.open = false;
				}
			}
			Some(false) => {
				self.files.rename = None;
				ui.ctx().request_repaint();
				if ui.input(|i| i.key_pressed(Key::Escape)) {
					self.files.focus = true;
				}
			}
			_ => {}
		}
		if self.files.focus && self.files.rename.is_none() && self.questions.is_empty() {
			self.files.focus = false;
			list.request_focus();
		}
		let lines = ((page / height) as isize - 1).max(1);
		let popup = Popup::is_any_open(ui.ctx());
		if list.has_focus() {
			let keep = EventFilter {
				vertical_arrows: !popup,
				horizontal_arrows: !popup,
				escape: !popup,
				tab: false,
			};
			ui.memory_mut(|m| m.set_focus_lock_filter(list.id, keep));
			if !popup && !typing {
				what = self.list_keys(ui, &list, columns as isize, lines).or(what);
			}
		}
		what
	}

	/// The heads of the columns, which sort.
	fn head(&mut self, ui: &mut Ui, place: Rect) {
		let line = Stroke::new(1.0, board(ui).line);
		ui.painter().hline(place.x_range(), place.bottom() - 0.5, line);
		let Some(folder) = &self.files.folder else { return };
		let columns = Columns::of(place, folder, false);
		let mut sort = self.files.sort;
		for (by, name, place, align) in [
			(Column::Name, text::NAME, Some(columns.name), Align2::LEFT_CENTER),
			(Column::Size, text::SIZE, columns.size, Align2::RIGHT_CENTER),
			(Column::Kind, text::KIND, columns.kind, Align2::LEFT_CENTER),
			(Column::Changed, text::CHANGED, columns.changed, Align2::LEFT_CENTER),
		] {
			let Some(place) = place else { continue };
			let response = ui.interact(
				place.shrink2(vec2(0.0, 1.0)),
				Id::unique(("sort", name)),
				Sense::click(),
			);
			let current = sort.by == by;
			response.widget_info(|| {
				let name = text::sorts(name, current.then_some(sort.down));
				WidgetInfo::labeled(Role::Button, true, name)
			});
			let light = motion::lit(ui.ctx(), response.id, current || response.hovered());
			let colour = board(ui).silk_dim.lerp_to_gamma(board(ui).silk, light);
			let font = look::medium(14.0);
			let label = kit::line(ui, name, font, place.width() - 14.0);
			let room = place.shrink2(vec2(
				if current && align == Align2::RIGHT_CENTER {
					7.0
				} else {
					0.0
				},
				0.0,
			));
			let mut at = align.align_size_within_rect(label.size(), room);
			if align == Align2::RIGHT_CENTER && current {
				at = at.translate(vec2(-7.0, 0.0));
			}
			ui.painter().galley(at.min, label, colour);
			if current {
				let (middle, way) = (at.right_center() + vec2(9.0, 0.0), if sort.down { 1.0 } else { -1.0 });
				let points = [(-3.5, -way * 1.75), (0.0, way * 1.75), (3.5, -way * 1.75)];
				let points = points.map(|(x, y)| middle + vec2(x, y)).to_vec();
				kit::trace(ui.painter(), points, colour);
			}
			if response.clicked() {
				sort.click(by);
			}
		}
		if sort != self.files.sort {
			self.files.sort = sort;
			if let Some(folder) = &mut self.files.folder {
				folder.sort(sort);
			}
			self.files.scroll = true;
		}
	}

	fn empty_folder(&mut self, ui: &mut Ui) -> Option<Do> {
		let Some(folder) = &self.files.folder else { return None };
		let (name, act, what, fix) = if folder.filtered() {
			let what = text::no_match(&self.files.filter);
			(text::CLEAR_FILTER, Do::Unfilter, what, "")
		} else {
			let fix = match &folder.closed {
				Some(why) => why,
				None if can_drop() => text::DROP_IN,
				None => "",
			};
			(text::SEND_FILES, Do::Send, text::EMPTY_FOLDER.to_owned(), fix)
		};
		let mut clicked = false;
		kit::empty(ui, Glyph::Folder, &what, fix, |ui| {
			if self.files.may(&act).is_ok() {
				clicked = kit::button(ui, kit::Kind::Gold, true, Button::new(name)).clicked();
			}
		});
		clicked.then_some(act)
	}

	/// The keys of the list, in their order: a slow pass can hold more than one.
	fn list_keys(&mut self, ui: &Ui, list: &Response, columns: isize, page: isize) -> Option<Do> {
		let tiles = self.files.tiles();
		let mut presses = Vec::new();
		ui.input_mut(|i| {
			i.events.retain(|event| {
				let press = match event {
					Event::Copy => Some(Press::Act(Do::CopyPath)),
					Event::Text(text) => Some(Press::Write(text.clone())),
					Event::Key {
						key,
						pressed: true,
						modifiers,
						..
					} => press(*key, *modifiers, tiles, columns, page),
					_ => None,
				};
				let ours = press.is_some();
				presses.extend(press);
				!ours
			});
		});
		let mut toggled = false;
		for press in presses {
			let writes = !self.files.filter.is_empty();
			let Some(folder) = &mut self.files.folder else {
				return None;
			};
			match press {
				Press::Step(by, how) => {
					folder.step(by, how);
					self.files.scroll = true;
				}
				// While a filter is typed, a space is part of it.
				Press::Space { always } if always || !writes => {
					if let Some(cursor) = folder.cursor {
						folder.pick(cursor, Pick::Toggle);
					}
					toggled = true;
				}
				Press::Space { .. } => {}
				// The space that toggled comes as text too.
				Press::Write(text) if text == " " && (toggled || !writes) => toggled = false,
				Press::Write(text) => self.filter(self.files.filter.clone() + &text),
				Press::Erase if writes => {
					let mut filter = self.files.filter.clone();
					filter.pop();
					self.filter(filter);
				}
				Press::Erase => return Some(Do::Up),
				Press::Clear if writes => self.filter(String::new()),
				Press::Clear => folder.none(),
				Press::Menu => {
					let place = kit::focused(ui.ctx(), list.id).unwrap_or(list.rect);
					let at = place.left_bottom() + vec2(GUTTER, 0.0);
					self.files.open_menu(ui.ctx(), at, list.id);
				}
				Press::Act(what) => return Some(what),
			}
		}
		None
	}

	/// What there is to know about the chosen entry.
	fn preview(&mut self, ui: &mut Ui) -> Option<Do> {
		let margin = Margin::symmetric(12, 10);
		let Self { files, apps, .. } = self;
		ScrollArea::vertical()
			.id_salt(("files preview", files.single().map(|item| item.name.clone())))
			.animated(false)
			.auto_shrink(false)
			.show(ui, |ui| {
				Frame::NONE
					.inner_margin(margin)
					.show(ui, |ui| {
						let chosen = files.chosen().count();
						match files.single().cloned() {
							Some(item) => preview_of(ui, files, apps, &item),
							None if chosen > 0 => {
								let bytes = files.chosen().fold(0_u64, |sum, item| sum.saturating_add(item.size));
								ui.label(RichText::new(text::chosen(chosen, bytes)).font(look::semibold(17.0)));
								ui.add_space(4.0);
								count_button(ui, files)
							}
							None => {
								preview_of_folder(ui, files);
								None
							}
						}
					})
					.inner
			})
			.inner
	}
}

/// What a key means for the list.
enum Press {
	Step(isize, Pick),
	/// Choose the entry at the keyboard, or no longer. `always` also while a filter is typed.
	Space {
		always: bool,
	},
	Write(String),
	Erase,
	Clear,
	Menu,
	Act(Do),
}

/// `columns` and `page` tell how far an arrow and a page go.
fn press(key: Key, keys: Modifiers, tiles: bool, columns: isize, page: isize) -> Option<Press> {
	let how = match (keys.shift, keys.command) {
		(true, _) => Pick::Range,
		(_, true) => Pick::Move,
		_ => Pick::One,
	};
	if keys.alt {
		return None;
	}
	Some(match key {
		Key::ArrowDown => Press::Step(columns, how),
		Key::ArrowUp => Press::Step(-columns, how),
		Key::ArrowRight if tiles => Press::Step(1, how),
		Key::ArrowLeft if tiles => Press::Step(-1, how),
		Key::PageDown => Press::Step(page * columns, how),
		Key::PageUp => Press::Step(-page * columns, how),
		Key::Home => Press::Step(-isize::MAX, how),
		Key::End => Press::Step(isize::MAX, how),
		Key::Space => Press::Space { always: keys.command },
		Key::Menu => Press::Menu,
		Key::F10 if keys.shift => Press::Menu,
		Key::A if keys.command => Press::Act(Do::All),
		Key::S if keys.command => Press::Act(Do::Copy),
		_ if keys.command || keys.shift => return None,
		Key::Enter => Press::Act(Do::Open),
		Key::Delete => Press::Act(Do::Delete),
		Key::Backspace => Press::Erase,
		Key::Escape => Press::Clear,
		_ => return None,
	})
}

/// How much of a name is chosen when it is typed anew: not the ending.
fn stem(name: &str, is_dir: bool) -> usize {
	let end = name.rfind('.').filter(|at| *at > 0 && !is_dir).unwrap_or(name.len());
	name[..end].chars().count()
}

/// Give a field the keyboard, with this many of its letters chosen.
fn select(ui: &Ui, field: &Response, letters: usize) {
	field.request_focus();
	let mut state = TextEditState::load(ui.ctx(), field.id).unwrap_or_default();
	let range = CCursorRange::two(CCursor::new(0), CCursor::new(letters));
	state.cursor.set_char_range(Some(range));
	state.store(ui.ctx(), field.id);
}

/// What is in a row of the list.
fn draw(ui: &Ui, apps: &Apps, item: &Item, columns: &Columns, renames: bool) {
	/// The room of a title ID.
	const ID: f32 = 92.0;
	let board = board(ui);
	let picture = Rect::from_center_size(
		pos2(columns.name.left() + 11.0, columns.name.center().y),
		Vec2::splat(22.0),
	);
	match thumb(apps, item) {
		Thumb::Glyph(glyph) => glyph.paint(
			ui.painter(),
			Rect::from_center_size(picture.center(), Vec2::splat(16.0)),
			board.silk_dim,
		),
		thumb => thumb.paint(ui, picture),
	}
	let left = Align2::LEFT_CENTER;
	let mut name = columns.name.with_min_x(picture.right() + 8.0);
	if item.locked.is_some() {
		name.max.x -= 22.0;
	}
	if !renames {
		if let Some(title) = title(apps, item) {
			kit::write(ui, name, left, &item.label, kit::body(ui), board.silk_dim);
			kit::write(
				ui,
				name.with_min_x(name.left() + ID),
				left,
				title,
				kit::body(ui),
				board.silk,
			);
		} else {
			kit::write(ui, name, left, &item.label, kit::body(ui), board.silk);
		}
	}
	if let Some(place) = columns.size.filter(|_| !item.is_dir) {
		let size = text::bytes(item.size);
		kit::write(ui, place, Align2::RIGHT_CENTER, &size, kit::body(ui), board.silk_dim);
	}
	if let Some(place) = columns.kind {
		kit::write(ui, place, left, text::kind(item.kind), kit::body(ui), board.silk_dim);
	}
	if let (Some(place), Some(time)) = (columns.changed, item.modified) {
		let date = text::date(time, &TimeZone::system());
		kit::write(ui, place, left, &date, kit::body(ui), board.silk_dim);
	}
}

fn fact(ui: &mut Ui, name: &str, value: &str) {
	let (board, font) = (board(ui), kit::body(ui));
	let mut line = LayoutJob::default();
	line.append(
		&format!("{name}  "),
		0.0,
		TextFormat::simple(font.clone(), board.silk_dim),
	);
	line.append(value, 0.0, TextFormat::simple(font, board.silk));
	ui.label(line);
}

fn count_button(ui: &mut Ui, files: &Files) -> Option<Do> {
	if files.may(&Do::Count).is_err() {
		return None;
	}
	let same = |paths: &[VitaPath]| paths == files.chosen_paths();
	match files.count.as_ref().filter(|count| same(&count.paths)) {
		Some(count) => {
			ui.label(match &count.result {
				None => text::counting(&count.tally),
				Some(Ok(())) => text::tally(&count.tally),
				Some(Err(why)) => text::not_counted(why),
			});
			None
		}
		None => files.offer(ui, kit::Kind::Plain, Button::new(text::COUNT), Do::Count),
	}
}

/// Nothing is chosen, so it is about the open folder.
fn preview_of_folder(ui: &mut Ui, files: &Files) {
	let Some(folder) = &files.folder else { return };
	let (place, _) = ui.allocate_exact_size(Vec2::splat(64.0), Sense::hover());
	Thumb::Glyph(Glyph::Folder).paint(ui, place);
	ui.add_space(4.0);
	let name = if folder.path.is_root() {
		folder.path.to_string()
	} else {
		text::name(folder.path.name())
	};
	ui.add(Label::new(RichText::new(name).font(look::semibold(17.0))).wrap());
	let folders = folder.items.iter().filter(|item| item.is_dir).count();
	let bytes = folder
		.items
		.iter()
		.fold(0_u64, |sum, item| sum.saturating_add(item.size));
	fact(ui, text::FOLDERS, &text::number(folders));
	fact(ui, text::FILES, &text::number(folder.items.len() - folders));
	if bytes > 0 {
		fact(ui, text::SIZE_OF_FILES, &text::bytes(bytes));
	}
}

/// The one chosen entry: its picture, what is known about it, and the start of a text.
fn preview_of(ui: &mut Ui, files: &mut Files, apps: &Apps, item: &Item) -> Option<Do> {
	const HEIGHT: f32 = 200.0;
	let mut what = None;
	let want = want(item, true);
	let seen = want.as_ref().and_then(|want| files.seen.get(want));
	let thumb = seen.and_then(picture).unwrap_or_else(|| thumb(apps, item));
	let width = ui.available_width();
	let size = match thumb {
		Thumb::Picture(texture, _) => {
			let size = texture.resolution_vec2();
			size * (vec2(width, HEIGHT) / size).min_elem().min(1.0)
		}
		Thumb::Glyph(_) => Vec2::splat(64.0),
	};
	let (place, _) = ui.allocate_exact_size(size, Sense::hover());
	thumb.paint(ui, place);
	ui.add_space(4.0);
	let title = title(apps, item);
	ui.add(Label::new(RichText::new(title.unwrap_or(&item.label)).font(look::semibold(17.0))).wrap());
	if title.is_some() {
		ui.label(&item.label);
	}
	fact(ui, text::KIND, text::kind(item.kind));
	if !item.is_dir {
		fact(ui, text::SIZE, &text::bytes(item.size));
	}
	if let Some(time) = item.modified {
		fact(ui, text::CHANGED, &text::date(time, &TimeZone::system()));
	}
	for (name, value) in seen.into_iter().flat_map(|seen| &seen.look.facts) {
		fact(ui, name, value);
	}
	if let Some(why) = &item.locked {
		fact(ui, text::PROTECTED, why);
	}
	ui.add_space(4.0);
	ui.horizontal_wrapped(|ui| {
		if item.kind == Kind::Package {
			let button = Button::new(text::INSTALL_HERE);
			what = files.offer(ui, kit::Kind::Gold, button, Do::Install);
		} else if files.may(&Do::Open).is_ok() {
			what = files.offer(ui, kit::Kind::Plain, Button::new(text::OPEN), Do::Open);
		}
		if item.is_dir {
			what = count_button(ui, files).or(what.take());
		}
	});
	let dim = board(ui).silk_dim;
	let seen = want.as_ref().and_then(|want| files.seen.get(want));
	let note = match (item.unreadable(), &seen) {
		(Some(why), _) => why,
		(None, Some(seen)) => seen.look.note,
		(None, None) if want.is_some() => text::READS_FILE,
		// There would be something to see if it was smaller.
		(None, None) if !item.is_dir && amount(item.kind, 1, true, &item.name).is_some() => text::TOO_LARGE,
		(None, None) => "",
	};
	if !note.is_empty() {
		ui.label(RichText::new(note).color(dim));
	}
	if let Some(seen) = seen {
		findings(ui, &seen.look.findings);
		if !seen.look.text.is_empty() {
			ui.add_space(4.0);
			ui.label(RichText::new(&seen.look.text).text_style(TextStyle::Monospace));
			if seen.look.more {
				ui.label(RichText::new(text::ONLY_THE_START).color(dim));
			}
		}
	}
	what
}
