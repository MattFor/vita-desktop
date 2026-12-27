//! The parts of the window: traces, pads, sheets, glyphs, buttons, rows, tiles, fields and questions.

use std::sync::Arc;

use eframe::egui::{self, text::LayoutJob};
use eframe::egui::{
	Align, Align2, Button, Checkbox, Color32, Context, FontId, Frame, Galley, Id, Layout, Margin, Mesh, Modal,
	ModalResponse, Painter, Panel, Pos2, Rect, Response, RichText, Role, Sense, Shape, Slider, Stroke, StrokeKind,
	TextEdit, TextStyle, TextWrapMode, TextureHandle, Ui, UiBuilder, Vec2, WidgetInfo, WidgetText, layers::ShapeIdx,
	pos2, vec2,
};
use eframe::epaint::ClippedShape;

pub use super::glyph::Glyph;
use super::look::{self, board};
use super::motion;

/// The cut corner of a sheet and of a tile.
const SHEET_CUT: f32 = 14.0;
const TILE_CUT: f32 = 10.0;
/// Room at the left end of a row for its pad.
pub const GUTTER: f32 = 24.0;
/// Around the contents of a sheet.
pub const MARGIN: f32 = 14.0;

// Traces and pads.

/// A trace through these points.
pub fn trace(painter: &Painter, points: Vec<Pos2>, colour: Color32) {
	painter.line(points, Stroke::new(2.0, colour));
}

/// A pad: a disc with a hole, which has the colour of what is below.
pub fn pad(painter: &Painter, middle: Pos2, colour: Color32, hole: Color32) {
	painter.circle_filled(middle, 5.5, colour);
	painter.circle_filled(middle, 2.0, hole);
}

/// How things go along a trace.
#[derive(Clone, Copy, PartialEq)]
pub enum Flow {
	/// All of it is live.
	Live,
	/// From 0 to 1.
	Part(f32),
	/// Nothing is connected.
	Open,
	/// Something is wrong with it.
	Broken,
}

/// Two pads and the straight trace between them. `ground` is the colour behind them. `rest` is how much gold an open one
/// still has.
pub fn link(ui: &Ui, [from, to]: [Pos2; 2], flow: Flow, ground: Color32, rest: f32) {
	let (board, painter) = (board(ui), ui.painter());
	let along = (to - from).normalized();
	let line = |a: Pos2, b: Pos2, colour| trace(painter, vec![a, b], colour);
	let mut pads = [board.gold; 2];
	match flow {
		Flow::Live => line(from, to, board.gold),
		Flow::Part(part) => {
			let at = from + (to - from) * part.clamp(0.0, 1.0);
			line(at, to, board.edge);
			line(from, at, board.gold);
			if part < 1.0 {
				pads[1] = board.edge;
			}
		}
		Flow::Open | Flow::Broken => {
			let colour = match flow {
				Flow::Broken => board.fault,
				_ => board.edge,
			};
			let colour = colour.lerp_to_gamma(board.gold, rest);
			// The ends at the gap turn away from each other.
			let (middle, side) = (from + (to - from) / 2.0, along.rot90());
			for (end, way) in [(from, -1.0), (to, 1.0)] {
				let turn = middle + along * 10.0 * way;
				trace(
					painter,
					vec![end, turn, turn - along * 6.0 * way + side * 6.0 * way],
					colour,
				);
			}
			pads = [board.edge.lerp_to_gamma(board.gold, rest), colour];
		}
	}
	for (at, colour) in [from, to].into_iter().zip(pads) {
		pad(painter, at, colour, ground);
	}
}

/// A link as a widget of this width, which a screen reader knows by this name.
pub fn progress(ui: &mut Ui, width: f32, flow: Flow, name: &str) -> Response {
	let (place, response) = ui.allocate_exact_size(vec2(width, 16.0), Sense::hover());
	let ends = [
		place.left_center() + vec2(6.0, 0.0),
		place.right_center() - vec2(6.0, 0.0),
	];
	let drawn = match flow {
		Flow::Part(part) => Flow::Part(motion::follow(ui.ctx(), response.id, part)),
		flow => flow,
	};
	link(ui, ends, drawn, board(ui).deep, 0.0);
	response.widget_info(|| {
		let mut info = WidgetInfo::labeled(Role::ProgressIndicator, true, name);
		if let Flow::Part(part) = flow {
			info.value = Some(f64::from(part * 100.0).floor());
		}
		info
	});
	response
}

// Shapes and text.

/// A rectangle with its top right corner cut at 45 degrees.
fn cut(place: Rect, by: f32) -> Vec<Pos2> {
	vec![
		place.left_top(),
		place.right_top() - vec2(by, 0.0),
		place.right_top() + vec2(0.0, by),
		place.right_bottom(),
		place.left_bottom(),
	]
}

fn cut_shape(place: Rect, by: f32, fill: Color32, outline: Stroke) -> Shape {
	Shape::convex_polygon(cut(place.shrink(outline.width / 2.0), by), fill, outline)
}

/// One line of text that ends in "…" where the place ends.
pub fn line(ui: &Ui, text: &str, font: FontId, width: f32) -> Arc<Galley> {
	WidgetText::from(text).into_galley(ui, Some(TextWrapMode::Truncate), width, font)
}

/// Write one line into a place, at its left or right end or in the middle.
pub fn write(ui: &Ui, place: Rect, align: Align2, text: &str, font: FontId, colour: Color32) {
	let text = line(ui, text, font, place.width());
	let at = align.align_size_within_rect(text.size(), place).min;
	ui.painter().galley(at, text, colour);
}

/// The font for text from the console.
pub fn body(ui: &Ui) -> FontId {
	TextStyle::Body.resolve(ui.style())
}

// Sheets.

/// The sheet of a section, on all the room that is left.
pub fn sheet<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
	let (board, place) = (board(ui), ui.available_rect_before_wrap());
	let outline = Stroke::new(1.0, board.line);
	ui.painter().add(cut_shape(place, SHEET_CUT, board.deep, outline));
	let mut inside = ui.new_child(UiBuilder::new().max_rect(place.shrink(1.0)));
	add(&mut inside)
}

/// The first row of a sheet: its name, then what can be done.
pub fn header<R>(ui: &mut Ui, name: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
	let margin = Margin {
		left: MARGIN as i8,
		right: SHEET_CUT as i8 + 4,
		top: 8,
		bottom: 8,
	};
	let panel = Panel::top(Id::unique(("header", name)))
		.show_separator_line(false)
		.frame(Frame::new().inner_margin(margin))
		.show(ui, |ui| {
			ui.horizontal_wrapped(|ui| {
				ui.spacing_mut().item_spacing.y = 6.0;
				let title = RichText::new(name).font(look::semibold(20.0));
				let title = ui.label(title);
				ui.ctx()
					.accesskit_node_builder(title.id, |node| node.set_role(Role::Heading));
				ui.add_space(8.0);
				add(ui)
			})
			.inner
		});
	let (line, place) = (Stroke::new(1.0, board(ui).line), panel.response.rect);
	ui.painter().hline(place.x_range(), place.bottom() - 0.5, line);
	panel.inner
}

/// A heading inside a sheet.
pub fn heading(ui: &mut Ui, name: &str) -> Response {
	ui.add_space(12.0);
	let heading = ui.heading(name);
	ui.ctx()
		.accesskit_node_builder(heading.id, |node| node.set_role(Role::Heading));
	heading
}

/// What a sheet says when it has nothing to show: what is so, what to do, and the one next step.
pub fn empty(ui: &mut Ui, glyph: Glyph, what: &str, fix: &str, next: impl FnOnce(&mut Ui)) -> Response {
	let room = ui.available_size();
	let width = (room.x - 2.0 * MARGIN).clamp(120.0, 440.0);
	ui.add_space((room.y * 0.28).min(180.0));
	ui.horizontal(|ui| {
		ui.add_space(((room.x - width) / 2.0).max(MARGIN));
		ui.vertical(|ui| {
			ui.set_max_width(width);
			let (place, _) = ui.allocate_exact_size(Vec2::splat(40.0), Sense::hover());
			glyph.paint(ui.painter(), place, board(ui).edge);
			ui.add_space(4.0);
			let what = ui.label(RichText::new(what).font(look::semibold(18.0)));
			if !fix.is_empty() {
				ui.label(fix);
			}
			ui.add_space(6.0);
			next(ui);
			what
		})
		.inner
	})
	.inner
}

// Controls.

/// What a button is for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
	Plain,
	/// The one next step.
	Gold,
	/// It ends or deletes something.
	Danger,
	/// It stays pressed.
	Chosen,
}

/// Whether the next widget is one that the pointer or the keyboard is on. It was drawn before.
fn over(ui: &Ui) -> bool {
	ui.ctx()
		.read_response(ui.next_auto_id())
		.is_some_and(|r| r.hovered() || r.is_pointer_button_down_on() || r.has_focus())
}

/// The colours of a widget on their way to these. A change of the theme is no motion.
pub fn colours<const N: usize>(ui: &Ui, id: Id, to: [Color32; N], over: bool) -> [Color32; N] {
	let id = id.with(("colours", ui.visuals().dark_mode));
	motion::go(ui.ctx(), id, to, if over { motion::QUICK } else { motion::SOFT })
}

/// A button. `button` can be a text, a glyph and a text, or a `Button` with a shortcut.
pub fn button<'a>(ui: &mut Ui, kind: Kind, enabled: bool, button: Button<'a>) -> Response {
	let (board, before, over) = (board(ui), ui.style().clone(), enabled && over(ui));
	let widgets = &before.visuals.widgets;
	let widget = if over { &widgets.hovered } else { &widgets.inactive };
	let (width, to) = match (kind, over) {
		_ if !enabled => (1.0, [Color32::TRANSPARENT, board.line, board.silk]),
		(Kind::Plain, _) => (
			widget.bg_stroke.width,
			[widget.weak_bg_fill, widget.bg_stroke.color, widget.fg_stroke.color],
		),
		(Kind::Gold, false) => (1.0, [board.gold, board.gold, board.on_gold]),
		(Kind::Gold, true) => (1.0, [board.gold, board.silk, board.on_gold]),
		(Kind::Danger, false) => (1.0, [board.deep, board.fault, board.fault]),
		(Kind::Danger, true) => (1.0, [board.fault, board.fault, board.deep]),
		(Kind::Chosen, false) => (1.0, [board.deep, board.gold, board.gold]),
		(Kind::Chosen, true) => (1.0, [board.raised, board.gold, board.gold]),
	};
	let [fill, outline, text] = colours(ui, ui.next_auto_id(), to, over);
	let style = ui.style_mut();
	// egui writes a button in the font of the text.
	style.text_styles.insert(TextStyle::Body, look::medium(15.0));
	let widgets = &mut style.visuals.widgets;
	for widget in [&mut widgets.inactive, &mut widgets.hovered, &mut widgets.active] {
		widget.weak_bg_fill = fill;
		widget.bg_stroke = Stroke::new(width, outline);
		widget.fg_stroke.color = text;
	}
	let response = ui.add_enabled(enabled, button);
	ui.set_style(before);
	response
}

/// A plain button with this text.
pub fn plain(ui: &mut Ui, enabled: bool, name: &str) -> Response {
	button(ui, Kind::Plain, enabled, Button::new(name))
}

/// A button with only a glyph. Its name shows as a tooltip, and a screen reader reads it. `chosen` is for a button that
/// stays pressed.
pub fn tool(ui: &mut Ui, glyph: Glyph, name: &str, enabled: bool, chosen: Option<bool>) -> Response {
	let kind = if chosen == Some(true) {
		Kind::Chosen
	} else {
		Kind::Plain
	};
	let before = std::mem::replace(&mut ui.spacing_mut().button_padding, vec2(6.0, 6.0));
	let response = button(ui, kind, enabled, Button::new(glyph.atom()));
	ui.spacing_mut().button_padding = before;
	response.widget_info(|| match chosen {
		Some(chosen) => WidgetInfo::selected(Role::Button, enabled, chosen, name),
		None => WidgetInfo::labeled(Role::Button, enabled, name),
	});
	response.on_hover_text(name).on_disabled_hover_text(name)
}

/// A box to check.
pub fn check(ui: &mut Ui, checked: &mut bool, name: &str, enabled: bool) -> Response {
	let (board, before, over) = (board(ui), ui.style().clone(), over(ui));
	let widgets = &before.visuals.widgets;
	let to = match (*checked, enabled, over) {
		(true, ..) => [board.gold; 2],
		(false, true, true) => [board.deep, widgets.hovered.bg_stroke.color],
		(false, true, false) => [board.deep, widgets.inactive.bg_stroke.color],
		(false, false, _) => [board.deep, widgets.noninteractive.bg_stroke.color],
	};
	let [fill, outline] = colours(ui, ui.next_auto_id(), to, over);
	let widgets = &mut ui.visuals_mut().widgets;
	for widget in [
		&mut widgets.noninteractive,
		&mut widgets.inactive,
		&mut widgets.hovered,
		&mut widgets.active,
	] {
		widget.bg_fill = fill;
		widget.bg_stroke.color = outline;
	}
	// The tick has the colour of the text, so the name is written beside the box and not in it.
	let response = ui.add_enabled(enabled, Checkbox::new(checked, name));
	ui.set_style(before);
	response
}

/// A number from 0 to 100, as a pad on a trace.
pub fn slider(ui: &mut Ui, value: &mut f32) -> Response {
	let before = ui.style().clone();
	let widgets = &mut ui.visuals_mut().widgets;
	for widget in [&mut widgets.inactive, &mut widgets.hovered, &mut widgets.active] {
		widget.bg_fill = Color32::TRANSPARENT;
		widget.fg_stroke = Stroke::NONE;
	}
	let slider = Slider::new(value, 0.0..=100.0).integer().show_value(false);
	let response = ui.add(slider);
	ui.set_style(before);
	// egui keeps this much free for its own handle.
	let ends = response.rect.x_range().shrink(response.rect.height() / 2.5);
	let (board, y) = (board(ui), response.rect.center().y);
	let at = pos2(egui::lerp(ends.min..=ends.max, *value / 100.0), y);
	trace(ui.painter(), vec![pos2(ends.min, y), pos2(ends.max, y)], board.edge);
	pad(ui.painter(), at, board.silk, board.deep);
	response
}

/// A field for one line of text. `wrong` says that its text cannot be used.
pub fn field(ui: &mut Ui, text: &mut String, width: f32, hint: &str, wrong: bool) -> Response {
	let board = board(ui);
	let outline = if wrong { board.fault } else { board.edge };
	let [outline] = colours(ui, ui.next_auto_id(), [outline], wrong);
	let frame = Frame::new()
		.fill(board.deep)
		.stroke(Stroke::new(1.0, outline))
		.inner_margin(Margin::symmetric(7, 4));
	let field = TextEdit::singleline(text)
		.desired_width(width)
		.hint_text(hint.to_owned())
		.align(Align2::LEFT_CENTER)
		.min_size(vec2(0.0, 28.0))
		.frame(frame);
	ui.add(field)
}

/// Where a click on a path went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PathClick {
	/// This segment.
	Segment(usize),
	/// The free part behind the segments: the user wants to type.
	Edit,
}

/// A path on the console, one segment for each folder. Those that find no room are behind the "…", which goes to the last
/// of them. `edit` is the name of the free part for a screen reader.
pub fn path(ui: &mut Ui, segments: &[&str], edit: &str) -> Option<PathClick> {
	const GAP: f32 = 14.0;
	const PAD: f32 = 5.0;
	/// Of the free part, so that there is always one.
	const FREE: f32 = 32.0;
	let (board, font) = (board(ui), body(ui));
	let (place, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
	let ground = ui.interact(place, ui.scope_id().with("path"), Sense::click());
	ground.widget_info(|| WidgetInfo::labeled(Role::Button, true, edit));
	ui.painter()
		.rect(place, 0.0, board.deep, Stroke::new(1.0, board.edge), StrokeKind::Inside);
	let mut clicked = ground.clicked().then_some(PathClick::Edit);

	let most = (place.width() - FREE) / 2.0;
	let texts: Vec<_> = segments
		.iter()
		.map(|name| line(ui, name, font.clone(), most.max(40.0)))
		.collect();
	let width = |text: &Arc<Galley>| text.size().x + 2.0 * PAD + GAP;
	let room = place.width() - FREE;
	let mut first = 0;
	let total = |first: usize| {
		let shown: f32 = texts[first..].iter().map(width).sum();
		shown + if first > 0 { 24.0 + GAP } else { 0.0 }
	};
	while first + 1 < texts.len() && total(first) > room {
		first += 1;
	}
	let more = (first > 0).then(|| (first - 1, line(ui, "…", font, 24.0)));
	let shown = texts.into_iter().enumerate().skip(first);
	let mut x = place.left() + 3.0;
	for (i, text) in more.into_iter().chain(shown) {
		let button = Rect::from_min_size(
			pos2(x, place.top() + 3.0),
			vec2(text.size().x + 2.0 * PAD, place.height() - 6.0),
		);
		let response = ui.interact(button, ui.scope_id().with(("path", i)), Sense::click());
		response.widget_info(|| WidgetInfo::labeled(Role::Button, true, segments[i]));
		let light = motion::lit(ui.ctx(), response.id, response.hovered());
		if light > 0.0 {
			ui.painter()
				.rect_filled(button, 0.0, board.raised.gamma_multiply(light));
		}
		let last = i + 1 == segments.len();
		let colour = if last {
			board.silk
		} else {
			board.silk_dim.lerp_to_gamma(board.silk, light)
		};
		let at = pos2(button.left() + PAD, button.center().y - text.size().y / 2.0);
		ui.painter().galley(at, text, colour);
		if !last {
			let middle = pos2(button.right() + GAP / 2.0, button.center().y);
			let half = vec2(4.0, -4.0);
			ui.painter()
				.line_segment([middle - half, middle + half], Stroke::new(1.0, board.edge));
		}
		if response.clicked() {
			clicked = Some(PathClick::Segment(i));
		}
		x = button.right() + GAP;
	}
	clicked
}

// Lists.

/// Whether a row or a tile is chosen, and its neighbours are: the trace joins the pads of those.
#[derive(Clone, Copy, Default)]
pub struct Mark {
	pub chosen: bool,
	pub above: bool,
	pub below: bool,
	/// It is the only one, so [`Chosen`] draws its mark.
	pub alone: bool,
}

impl Mark {
	/// Of the row with this number.
	pub fn of(row: usize, chosen: impl Fn(usize) -> bool) -> Self {
		Self {
			chosen: chosen(row),
			above: row > 0 && chosen(row - 1),
			below: chosen(row + 1),
			alone: false,
		}
	}

	pub fn alone(chosen: bool) -> Self {
		Self {
			chosen,
			alone: true,
			..Self::default()
		}
	}
}

/// The mark of the one thing that is chosen in a list. It goes from the last one to the next.
pub struct Chosen {
	id: Id,
	band: ShapeIdx,
}

impl Chosen {
	/// Before the rows, because its band is below what is in them.
	pub fn new(ui: &Ui, id: Id) -> Self {
		let band = ui.painter().add(Shape::Noop);
		Self { id, band }
	}

	/// After the rows: the one with this key is here.
	pub fn row(self, ui: &Ui, key: Id, place: Rect) {
		let (board, painter) = (board(ui), ui.painter());
		let place = motion::glide(ui.ctx(), self.id, key, place, painter.clip_rect());
		painter.set(self.band, Shape::rect_filled(place, 0.0, board.raised));
		pad(painter, pad_place(place), board.gold, board.raised);
	}

	pub fn tile(self, ui: &Ui, key: Id, place: Rect) {
		let place = motion::glide(ui.ctx(), self.id, key, place, ui.clip_rect());
		let outline = Stroke::new(2.0, board(ui).gold);
		ui.painter()
			.add(cut_shape(place.shrink(3.0), TILE_CUT, Color32::TRANSPARENT, outline));
	}
}

/// The place of the pad in a row.
fn pad_place(row: Rect) -> Pos2 {
	pos2(row.left() + GUTTER / 2.0, row.center().y)
}

/// A row of a list, without what is in it: that starts after `GUTTER`. Like in any list, Tab stops at one row only.
pub fn row(ui: &mut Ui, id: Id, height: f32, mark: Mark, stop: bool) -> Response {
	let (place, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
	let response = ui.interact(place, id, if stop { Sense::click() } else { Sense::CLICK });
	if !ui.is_rect_visible(place) {
		return response;
	}
	focus_part(&response, place.shrink(3.0), [ui.scope_id(), id], ui.clip_rect());
	let (board, painter) = (board(ui), ui.painter());
	let [light, over] = lights(ui, &response, mark.chosen && !mark.alone);
	if light > 0.0 {
		painter.rect_filled(place, 0.0, board.raised.gamma_multiply(light));
	}
	let middle = pad_place(place);
	if mark.chosen && mark.alone {
		// `Chosen` draws the rest.
	} else if mark.chosen {
		let top = if mark.above { place.top() } else { middle.y };
		let bottom = if mark.below { place.bottom() } else { middle.y };
		if top < bottom {
			trace(painter, vec![pos2(middle.x, top), pos2(middle.x, bottom)], board.gold);
		}
		pad(painter, middle, board.gold, board.raised);
	} else if over > 0.0 {
		let colours = [board.edge, board.raised].map(|colour| colour.gamma_multiply(over));
		pad(painter, middle, colours[0], colours[1]);
	}
	response
}

/// How much light is on a row or a tile: on its ground, and of the pointer alone.
fn lights(ui: &Ui, response: &Response, chosen: bool) -> [f32; 2] {
	let (ctx, id) = (ui.ctx(), response.id);
	// What scrolls past a pointer that rests would leave a trail.
	let [comes, goes] = if ui.input(|i| i.pointer.is_still()) {
		[0.0; 2]
	} else {
		[motion::QUICK, motion::SOFT]
	};
	let over = motion::fade(ctx, id.with("over"), response.hovered(), comes, goes);
	[motion::lit(ctx, id.with("chosen"), chosen).max(over), over]
}

/// What stands for a thing: its picture, or a glyph while there is none.
#[derive(Clone, Copy)]
pub enum Thumb<'a> {
	/// With the time when it came.
	Picture(&'a TextureHandle, f64),
	Glyph(Glyph),
}

impl Thumb<'_> {
	/// Draw it as large as it fits. A picture has the cut corner.
	pub fn paint(self, ui: &Ui, place: Rect) {
		match self {
			Self::Picture(texture, since) => {
				let light = Color32::WHITE.gamma_multiply(motion::came(ui.ctx(), since));
				let size = texture.resolution_vec2();
				let scale = (place.size() / size).min_elem();
				let place = Align2::CENTER_CENTER.align_size_within_rect(size * scale, place);
				let mut mesh = Mesh::with_texture(texture.id());
				for at in cut(place, (place.width().min(place.height()) / 8.0).min(TILE_CUT)) {
					let uv = (at - place.min) / place.size();
					mesh.vertices.push(eframe::epaint::Vertex {
						pos: at,
						uv: uv.to_pos2(),
						color: light,
					});
				}
				for i in 1..4 {
					mesh.add_triangle(0, i, i + 1);
				}
				ui.painter().add(mesh);
			}
			Self::Glyph(glyph) => {
				let size = place.size().min_elem();
				// A small one stays on its grid, a large one leaves room around it.
				let size = if size <= 20.0 { 16.0 } else { (size * 0.6).round() };
				let place = Align2::CENTER_CENTER.align_size_within_rect(Vec2::splat(size), place);
				glyph.paint(ui.painter(), place, board(ui).silk_dim);
			}
		}
	}
}

/// The size of a tile.
pub const TILE: Vec2 = vec2(136.0, 168.0);

/// How many tiles are side by side.
pub fn tiles(width: f32) -> usize {
	((width / TILE.x) as usize).max(1)
}

/// Where the tile of a column starts. The free width is spread around the tiles: a rectangle starts there too.
pub fn tile_left(width: f32, column: usize) -> f32 {
	let each = width / tiles(width) as f32;
	(each * column as f32 + ((each - TILE.x) / 2.0).max(0.0)).round()
}

/// A tile: the picture, the name on up to two lines, and a second text.
pub fn tile(
	ui: &mut Ui,
	id: Id,
	place: Rect,
	thumb: Thumb<'_>,
	[name, second]: [&str; 2],
	mark: Mark,
	stop: bool,
) -> Response {
	let response = ui.interact(place, id, if stop { Sense::click() } else { Sense::CLICK });
	if !ui.is_rect_visible(place) {
		return response;
	}
	let board = board(ui);
	let ground = place.shrink(3.0);
	focus_part(&response, ground, [ui.scope_id(), id], ui.clip_rect());
	let [light, over] = lights(ui, &response, mark.chosen);
	if light > 0.0 {
		let outline = match (mark.chosen, mark.alone) {
			(true, false) => Stroke::new(2.0, board.gold),
			// The frame of `Chosen` comes over it.
			_ => Stroke::new(1.0, board.edge.gamma_multiply(over)),
		};
		let fill = board.raised.gamma_multiply(light);
		ui.painter().add(cut_shape(ground, TILE_CUT, fill, outline));
	}
	let inside = ground.shrink(9.0);
	let picture = Rect::from_min_size(inside.min, vec2(inside.width(), 96.0));
	thumb.paint(ui, picture);
	let mut job = LayoutJob::simple(name.to_owned(), body(ui), board.silk, inside.width());
	job.wrap.max_rows = if second.is_empty() { 3 } else { 2 };
	job.halign = Align::Center;
	let text = ui.fonts_mut(|f| f.layout_job(job));
	let below = pos2(inside.center().x, picture.bottom() + 6.0);
	let bottom = below.y + text.size().y;
	ui.painter().galley(below, text, board.silk);
	let rest = Rect::from_min_max(pos2(inside.left(), bottom + 1.0), inside.max);
	if !second.is_empty() {
		let font = TextStyle::Small.resolve(ui.style());
		write(ui, rest, Align2::CENTER_TOP, second, font, board.silk_dim);
	}
	response
}

// Over the window.

/// Cover the window with a hatch, so that it is clear that it does not take part.
fn hatch(painter: &Painter, place: Rect, colour: Color32) {
	const STEP: f32 = 7.0;
	let count = ((place.width() + place.height()) / STEP) as usize;
	for i in 0..=count {
		let at = i as f32 * STEP;
		let from = pos2(place.left() + at, place.top());
		let to = from + vec2(-place.height(), place.height());
		painter.line_segment([from, to], Stroke::new(3.9, colour));
	}
}

/// The sheet comes after the hatch and goes before it, so that its text is not seen through the text below.
fn sheet_light(light: f32) -> f32 {
	light.powi(3)
}

/// The last question as it was drawn, to go away.
#[derive(Clone)]
struct Leaving(Vec<ClippedShape>);

/// How much is there of a question and of the hatch behind it, from 0 to 1. Once in each pass, before [`question`].
pub fn asks(ctx: &Context, asks: bool) -> f32 {
	let id = Id::unique("question");
	let light = motion::fade(ctx, id, asks, motion::SOFT, motion::QUICK);
	if light > 0.0 {
		let mut painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Middle, id));
		let mask = look::of(&ctx.global_style().visuals).mask;
		hatch(&painter, ctx.content_rect(), mask.gamma_multiply(light));
		if let Some(Leaving(shapes)) = ctx.data(|d| d.get_temp(id)).filter(|_| !asks) {
			painter.set_opacity(sheet_light(light));
			for shape in shapes {
				painter.with_clip_rect(shape.clip_rect).add(shape.shape);
			}
		}
	} else {
		ctx.data_mut(|d| d.remove::<Leaving>(id));
	}
	light
}

/// A sheet over the window, which waits for an answer. `add` puts the text and the buttons in it. `light` is how much of
/// it is there.
pub fn question<R>(ctx: &Context, id: Id, light: f32, title: &str, add: impl FnOnce(&mut Ui) -> R) -> ModalResponse<R> {
	let whole = ctx.content_rect();
	let modal = Modal::new(id)
		.area(Modal::default_area(id).fade_in(false))
		.frame(Frame::NONE)
		.backdrop_color(Color32::TRANSPARENT)
		.show(ctx, |ui| {
			ui.multiply_opacity(sheet_light(light));
			let board = board(ui);
			let ground = ui.painter().add(Shape::Noop);
			let inside = Frame::new().inner_margin(18.0).show(ui, |ui| {
				ui.set_width((whole.width() - 72.0).min(440.0));
				ui.scope(|ui| {
					ui.set_max_width(ui.available_width() - SHEET_CUT);
					ui.label(RichText::new(title).font(look::semibold(18.0)));
				});
				add(ui)
			});
			let shape = cut_shape(
				inside.response.rect,
				SHEET_CUT,
				board.deep,
				Stroke::new(1.0, board.edge),
			);
			ui.painter().set(ground, shape);
			inside.inner
		});
	let layer = modal.response.layer_id;
	let shapes = ctx.graphics(|g| g.get(layer).map(|list| list.all_entries().cloned().collect()));
	ctx.data_mut(|d| d.insert_temp(Id::unique("question"), Leaving(shapes.unwrap_or_default())));
	modal
}

/// The buttons at the end of a question, from the right.
pub fn answers<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
	ui.add_space(8.0);
	ui.with_layout(Layout::right_to_left(Align::Min), add).inner
}

/// Say over the whole window what happens to files that are let go on it.
pub fn drop_here(ctx: &Context, text: &str) {
	let layer = egui::LayerId::new(egui::Order::Foreground, Id::unique("drop"));
	let (mut painter, place) = (ctx.layer_painter(layer), ctx.content_rect());
	painter.set_opacity(motion::lit(ctx, layer.id, true));
	let style = ctx.global_style();
	let board = look::of(&style.visuals);
	hatch(&painter, place, board.mask);
	let width = (place.width() - 80.0).min(440.0);
	let text = painter.layout(
		text.to_owned(),
		TextStyle::Body.resolve(&style),
		board.silk,
		width - 40.0,
	);
	let sheet = Rect::from_center_size(place.center(), vec2(width, text.size().y + 40.0));
	painter.add(cut_shape(sheet, SHEET_CUT, board.deep, Stroke::new(2.0, board.gold)));
	painter.galley(sheet.center() - text.size() / 2.0, text, board.silk);
}

/// What the line of `focus` goes around.
#[derive(Clone, Copy)]
struct Focus {
	place: Rect,
	key: Id,
	/// From where the line can come to it. Of a list, this is what shows.
	near: Rect,
	/// The list that it is a part of, if it is one. The line goes from one part to the next, and starts anew elsewhere.
	list: Option<Id>,
	/// The pass that drew it.
	seen: u64,
}

/// Mark the control that has the keyboard with a line around it. Once for the whole window, after everything else.
/// `light` is how much is there of a question.
pub fn focus(ctx: &Context, light: f32) {
	let Some(id) = ctx.memory(|m| m.focused()).filter(|_| ctx.input(|i| i.focused)) else {
		return;
	};
	let Some(control) = ctx.read_response(id) else { return };
	// A question is measured first, and nothing of it is seen until the next picture.
	let layer = control.layer_id;
	if layer.order != egui::Order::Background && !ctx.memory(|m| m.areas().visible_last_frame(&layer)) {
		return;
	}
	// Part of it can be scrolled away.
	let whole = control.interact_rect.size() == control.rect.size();
	let clip = if whole {
		ctx.content_rect()
	} else {
		control.interact_rect
	};
	let seen = ctx.cumulative_pass_nr();
	let focus = ctx.data(|d| d.get_temp(id)).unwrap_or(Focus {
		place: control.rect,
		key: id,
		near: near(control.rect),
		list: None,
		seen,
	});
	if focus.place == Rect::NOTHING || focus.seen != seen {
		return;
	}
	let clip = focus.list.map_or(clip, |_| clip.intersect(focus.near));
	let place = if focus.near == Rect::NOTHING {
		focus.place
	} else {
		let line = Id::unique(("focus", layer, focus.list));
		motion::glide(ctx, line, focus.key, focus.place, focus.near)
	};
	let mut painter = ctx.layer_painter(layer).with_clip_rect(clip);
	if layer.order != egui::Order::Background {
		painter.set_opacity(light);
	}
	let around = place.expand(3.0).intersect(clip);
	if !around.is_positive() {
		return;
	}
	let gold = look::of(&ctx.global_style().visuals).gold;
	painter.rect_stroke(around, 0.0, Stroke::new(2.0, gold), StrokeKind::Inside);
}

/// From how far the line of `focus` comes to a control at this place. It does not fly over the window, nor become as
/// large as a list or the picture.
fn near(place: Rect) -> Rect {
	if place.height() < 200.0 {
		place.expand(200.0)
	} else {
		Rect::NOTHING
	}
}

/// The line of `focus` goes around this place, and not around the whole control. `Rect::NOTHING`: there is no line.
pub fn focus_place(control: &Response, place: Rect) {
	put_focus(control, place, control.id, near(place), None);
}

/// The same for the part of this list with this key. `view` is what shows of the list.
pub fn focus_part(control: &Response, place: Rect, [list, key]: [Id; 2], view: Rect) {
	put_focus(control, place, key, view, Some(list));
}

fn put_focus(control: &Response, place: Rect, key: Id, near: Rect, list: Option<Id>) {
	let focus = Focus {
		place,
		key,
		near,
		list,
		seen: control.ctx.cumulative_pass_nr(),
	};
	// Without the focus too: it can come later in the same picture.
	control.ctx.data_mut(|d| d.insert_temp(control.id, focus));
}

/// The part of this list that has the focus, as far as it shows.
pub fn focused(ctx: &Context, list: Id) -> Option<Rect> {
	let focus = ctx.data(|d| d.get_temp::<Focus>(list))?;
	focus.list.map(|_| focus.place.intersect(focus.near))
}

#[cfg(test)]
mod tests {
	use super::*;

	/// Where the gold line is in the next picture.
	fn line(ctx: &Context, draw: impl FnMut(&mut Ui)) -> Option<Rect> {
		let gold = look::of(&ctx.global_style().visuals).gold;
		let input = egui::RawInput {
			focused: true,
			screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900.0, 600.0))),
			..Default::default()
		};
		let mut output = ctx.run_ui(input, draw);
		output.textures_delta.clear();
		output.shapes.iter().find_map(|s| match &s.shape {
			Shape::Rect(line) if line.stroke == Stroke::new(2.0, gold) => Some(line.rect),
			_ => None,
		})
	}

	#[test]
	fn the_line_goes_with_a_focus_that_comes_late() {
		let ctx = Context::default();
		look::apply(&ctx);
		let place = Rect::from_min_size(pos2(100.0, 200.0), vec2(50.0, 20.0));
		let line = line(&ctx, |ui| {
			let list = ui.interact(ui.max_rect(), Id::unique("list"), Sense::click());
			focus_place(&list, place);
			list.request_focus();
			focus(ui.ctx(), 1.0);
		});
		assert_eq!(line, Some(place.expand(3.0)));
	}

	#[test]
	fn a_question_that_is_not_seen_yet_has_no_line() {
		let ctx = Context::default();
		look::apply(&ctx);
		let draw = || {
			line(&ctx, |ui| {
				question(ui.ctx(), Id::unique("question"), 1.0, "Delete it?", |ui| {
					plain(ui, true, "Cancel").request_focus();
				});
				focus(ui.ctx(), 1.0);
			})
		};
		assert_eq!(draw(), None);
		assert!(draw().is_some());
	}
}
