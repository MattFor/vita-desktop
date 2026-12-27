//! Motion: its times, its curve, and what moves a colour, a mark, a row or a list.
//!
//! What the user does counts at once, and only the drawing is on its way. The clock ends it, and the next change starts
//! from where the drawing is.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use std::{fs, io};

use eframe::egui::emath::easing::{cubic_out, linear};
use eframe::egui::layers::ShapeIdx;
use eframe::egui::scroll_area::ScrollAreaOutput;
use eframe::egui::{
	Color32, Context, Event, Id, MouseWheelUnit, RawInput, Rect, ScrollArea, TouchPhase, Ui, Vec2, lerp, vec2,
};

use crate::files::write_new;

/// Seconds for a light that goes on, and for a question that goes away.
pub const QUICK: f32 = 0.09;
/// For everything else.
pub const SOFT: f32 = 0.14;
/// The most for a long way on a trace.
pub const TRACE: f32 = 0.26;
/// How far beside its place new content starts.
pub const ASIDE: f32 = 10.0;
/// The most between two reports of a progress.
const REPORT: f32 = 0.25;

/// The user's switch. Until it is used, the system decides.
pub struct Switch {
	file: PathBuf,
	chosen: Option<bool>,
	/// The system asks for less motion.
	pub calm: bool,
}

impl Switch {
	pub fn new(file: PathBuf) -> Self {
		Self {
			chosen: Self::load(&file),
			file,
			calm: false,
		}
	}

	fn load(file: &Path) -> Option<bool> {
		match fs::read_to_string(file).ok()?.trim() {
			"animations on" => Some(true),
			"animations off" => Some(false),
			_ => None,
		}
	}

	pub fn on(&self) -> bool {
		self.chosen.unwrap_or(!self.calm)
	}

	pub fn set(&mut self, on: bool) -> io::Result<()> {
		self.chosen = Some(on);
		write_new(&self.file, if on { "animations on\n" } else { "animations off\n" })
	}
}

/// How the pictures of this pass go on.
#[derive(Clone, Copy)]
struct Pace {
	began: Instant,
	every: Duration,
}

/// Once in each pass, before everything else. A motion asks for its next picture after `every`. `None`: nothing moves.
pub fn begin(ctx: &Context, every: Option<Duration>) {
	let began = Instant::now();
	let pace = every.map(|every| Pace { began, every });
	ctx.data_mut(|d| {
		d.insert_temp(Id::NULL, pace);
		d.remove::<Asked>(Id::NULL);
	});
}

fn pace(ctx: &Context) -> Option<Pace> {
	ctx.data(|d| d.get_temp::<Option<Pace>>(Id::NULL)).flatten()
}

/// The time now and at the last picture. `None`: nothing moves.
fn clock(ctx: &Context) -> Option<(f64, f64)> {
	pace(ctx)?;
	Some(ctx.input(|i| (i.time, i.time - f64::from(i.predicted_dt))))
}

/// Ask for the next picture.
fn again(ctx: &Context) {
	if let Some(pace) = pace(ctx) {
		let rest = pace.every.saturating_sub(pace.began.elapsed());
		// Without a delay, egui draws two.
		ctx.request_repaint_after(rest.max(Duration::from_nanos(1)));
	}
}

pub trait Mix: Copy + PartialEq + Send + Sync + 'static {
	fn mix(self, to: Self, part: f32) -> Self;
}

impl Mix for f32 {
	fn mix(self, to: Self, part: f32) -> Self {
		lerp(self..=to, part)
	}
}

impl<const N: usize> Mix for [Color32; N] {
	fn mix(self, to: Self, part: f32) -> Self {
		std::array::from_fn(|i| self[i].lerp_to_gamma(to[i], part))
	}
}

/// A value on its way.
#[derive(Clone, Copy)]
struct Way<T> {
	from: T,
	to: T,
	since: f64,
	time: f32,
	curve: fn(f32) -> f32,
	/// The last pass that asked. What was away from the window in between does not move.
	seen: u64,
}

impl<T: Mix> Way<T> {
	fn still(to: T, seen: u64) -> Self {
		Self {
			from: to,
			to,
			since: f64::NEG_INFINITY,
			time: 0.0,
			curve: linear,
			seen,
		}
	}

	/// From where it is now.
	fn turned(&self, to: T, now: f64, since: f64, time: f32) -> Self {
		Self {
			from: self.at(now),
			to,
			since,
			time,
			curve: cubic_out,
			seen: self.seen,
		}
	}

	fn at(&self, now: f64) -> T {
		let part = (now - self.since) as f32 / self.time;
		if part < 1.0 {
			self.from.mix(self.to, (self.curve)(part.max(0.0)))
		} else {
			self.to
		}
	}
}

/// Where a value is that goes to `to`. `turn` gives it a new way, from the time now and at the last picture.
fn walk<T: Mix>(ctx: &Context, id: Id, to: T, turn: impl FnOnce(&Way<T>, f64, f64) -> Way<T>) -> T {
	let Some((now, last)) = clock(ctx) else { return to };
	let pass = ctx.cumulative_pass_nr();
	let value = ctx.data_mut(|d| {
		let way = d.get_temp_mut_or(id, Way::still(to, pass));
		if way.seen + 1 < pass {
			*way = Way::still(to, pass);
		} else if way.to != to {
			*way = turn(way, now, last);
		}
		way.seen = pass;
		way.at(now)
	});
	if value != to {
		again(ctx);
	}
	value
}

/// Go to this value in this time.
pub fn go<T: Mix>(ctx: &Context, id: Id, to: T, time: f32) -> T {
	walk(ctx, id, to, |way, now, last| way.turned(to, now, last, time))
}

/// How much light is on something, from 0 to 1: it comes quickly and goes softly. What was not there before was dark.
pub fn lit(ctx: &Context, id: Id, on: bool) -> f32 {
	fade(ctx, id, on, QUICK, SOFT)
}

/// The same with other times.
pub fn fade(ctx: &Context, id: Id, on: bool, comes: f32, goes: f32) -> f32 {
	let full = f32::from(u8::from(on));
	if clock(ctx).is_none() {
		return full;
	}
	let pass = ctx.cumulative_pass_nr();
	let way = ctx.data(|d| d.get_temp::<Way<f32>>(id));
	if way.is_none_or(|way| way.seen + 1 < pass) {
		if !on {
			return 0.0;
		}
		ctx.data_mut(|d| d.insert_temp(id, Way::still(0.0_f32, pass)));
	}
	let light = go(ctx, id, full, if on { comes } else { goes });
	if light == 0.0 {
		// A folder can have thousands of rows.
		ctx.data_mut(|d| d.remove::<Way<f32>>(id));
	}
	light
}

/// A part from 0 to 1 that is known from reports. It goes evenly from one to the next, and never ahead of the last.
pub fn follow(ctx: &Context, id: Id, part: f32) -> f32 {
	walk(ctx, id, part, |way, now, _| {
		let shown = way.at(now);
		if part <= shown {
			return Way::still(part, way.seen);
		}
		Way {
			from: shown,
			to: part,
			since: now,
			// A little longer than the last one took, so that it does not stop when the next one is late.
			time: ((now - way.since) as f32 * 1.5).min(REPORT),
			curve: linear,
			seen: way.seen,
		}
	})
}

/// The time for [`came`].
pub fn now(ctx: &Context) -> f64 {
	clock(ctx).map_or(f64::NEG_INFINITY, |(_, last)| last)
}

/// How much is there of what came at this time, from 0 to 1.
pub fn came(ctx: &Context, since: f64) -> f32 {
	let Some((now, _)) = clock(ctx) else { return 1.0 };
	let part = (now - since) as f32 / SOFT;
	if part >= 1.0 {
		return 1.0;
	}
	again(ctx);
	cubic_out(part.max(0.0))
}

/// The same for what is new as soon as its key is another one.
pub fn fresh(ctx: &Context, id: Id, key: Id) -> f32 {
	#[derive(Clone, Copy)]
	struct Last {
		key: Id,
		since: f64,
		seen: u64,
	}
	let (pass, now) = (ctx.cumulative_pass_nr(), now(ctx));
	let since = ctx.data_mut(|d| {
		let since = f64::NEG_INFINITY;
		let last = d.get_temp_mut_or(id, Last { key, since, seen: pass });
		if last.seen + 1 < pass {
			last.since = since;
		} else if last.key != key {
			last.since = now;
		}
		(last.key, last.seen) = (key, pass);
		last.since
	});
	came(ctx, since)
}

/// Where the mark is of the one thing with this key, which is at `place`. It goes there from the last one, if that was
/// `within` what shows.
pub fn glide(ctx: &Context, id: Id, key: Id, place: Rect, within: Rect) -> Rect {
	#[derive(Clone, Copy)]
	struct Mark {
		key: Id,
		/// What was missing to the place when the key changed. So the mark stays with a place that moves itself.
		off: [Vec2; 2],
		since: f64,
		shown: Rect,
		seen: u64,
	}
	let Some((now, last)) = clock(ctx) else { return place };
	let pass = ctx.cumulative_pass_nr();
	let still = Mark {
		key,
		off: [Vec2::ZERO; 2],
		since: f64::NEG_INFINITY,
		shown: place,
		seen: pass,
	};
	let (shown, moves) = ctx.data_mut(|d| {
		let mark = d.get_temp_mut_or(id, still);
		if mark.seen + 1 < pass || mark.key != key && !within.intersects(mark.shown) {
			*mark = still;
		} else if mark.key != key {
			// Of a long way, only the end is seen.
			let off = (mark.shown.min - place.min).clamp(-within.size(), within.size());
			*mark = Mark {
				key,
				off: [off, off + mark.shown.size() - place.size()],
				since: last,
				..*mark
			};
		}
		let part = ((now - mark.since) as f32 / SOFT).min(1.0);
		let left = 1.0 - cubic_out(part);
		mark.shown = Rect::from_min_max(place.min + mark.off[0] * left, place.max + mark.off[1] * left);
		mark.seen = pass;
		(mark.shown, part < 1.0)
	});
	if moves {
		again(ctx);
	}
	shown
}

/// How many shapes the layer of this `Ui` has.
fn shapes(ui: &Ui) -> usize {
	ui.graphics(|g| g.get(ui.layer_id()).map_or(0, |list| list.next_idx().0))
}

/// Draw these shapes beside their place.
fn shift(ui: &Ui, shapes: std::ops::Range<usize>, aside: Vec2) {
	if aside != Vec2::ZERO {
		ui.graphics_mut(|g| {
			let list = g.entry(ui.layer_id());
			for i in shapes {
				list.mutate_shape(ShapeIdx(i), |shape| shape.shape.translate(aside));
			}
		});
	}
}

/// Draw what `add` draws beside its place, and weaker. It takes input at its place.
pub fn drawn<R>(ui: &mut Ui, aside: Vec2, light: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
	let (first, opacity) = (shapes(ui), ui.opacity());
	ui.multiply_opacity(light);
	let inner = add(ui);
	ui.set_opacity(opacity);
	shift(ui, first..shapes(ui), aside);
	inner
}

/// Where the next thing in this `Ui` is from its top. In a window that gets another width the text breaks elsewhere,
/// which is no motion.
fn top(ui: &Ui, id: Id) -> f32 {
	let width = ui.available_width();
	ui.data_mut(|d| {
		if d.get_temp(id) != Some(width) {
			d.insert_temp(id, width);
			d.remove::<Way<f32>>(id);
		}
	});
	ui.cursor().top() - ui.min_rect().top()
}

/// How far beside its place the next thing in this `Ui` is drawn, when what is above it came, went or got another height.
pub fn slide(ui: &Ui, id: Id) -> Vec2 {
	let top = top(ui, id);
	vec2(0.0, go(ui.ctx(), id, top, SOFT) - top)
}

/// Draw rows one below the other. Each goes to its place from where it was, and a new one comes with the one below it.
pub fn rows(ui: &mut Ui, ids: impl Iterator<Item = Id>, mut add: impl FnMut(&mut Ui, usize)) {
	let (mut all, clip) = (Vec::new(), ui.clip_rect());
	// A row that comes from above is not drawn over what is there.
	ui.set_clip_rect(clip.with_min_y(clip.top().max(ui.cursor().top())));
	for (i, id) in ids.enumerate() {
		all.push((id, top(ui, id), shapes(ui)));
		add(ui, i);
	}
	ui.set_clip_rect(clip);
	let (ctx, mut end) = (ui.ctx().clone(), shapes(ui));
	let (Some((now, _)), pass) = (clock(&ctx), ctx.cumulative_pass_nr()) else {
		return;
	};
	let mut below = None::<Way<f32>>;
	for (id, top, first) in all.into_iter().rev() {
		if let Some(way) = below
			&& ctx
				.data(|d| d.get_temp::<Way<f32>>(id))
				.is_none_or(|way| way.seen + 1 < pass)
		{
			let (from, to) = (top + way.from - way.to, top);
			ctx.data_mut(|d| d.insert_temp(id, Way { from, to, ..way }));
		}
		let at = go(&ctx, id, top, SOFT);
		shift(ui, first..end, vec2(0.0, at - top));
		(end, below) = (
			first,
			ctx.data(|d| d.get_temp(id))
				.filter(|way: &Way<f32>| way.at(now) != way.to),
		);
	}
}

/// A list has to show what a key went to.
#[derive(Clone, Copy, Default)]
struct Asked;

/// Go softly to what `scroll_to_rect` or `scroll_to_me` asks the list for in this pass.
pub fn reveal(ctx: &Context) {
	ctx.data_mut(|d| d.insert_temp(Id::NULL, Asked));
}

/// The offset of a list.
#[derive(Clone, Copy)]
struct Offset(Way<f32>);

/// Show a list that goes softly to what [`reveal`] is about. The wheel and the bar take it over at any time.
pub fn scroll<R>(
	ui: &mut Ui,
	id: Id,
	area: ScrollArea,
	show: impl FnOnce(&mut Ui, ScrollArea) -> ScrollAreaOutput<R>,
) -> ScrollAreaOutput<R> {
	let ctx = ui.ctx().clone();
	let Some((now, last)) = clock(&ctx) else {
		return show(ui, area);
	};
	let pass = ctx.cumulative_pass_nr();
	let old = ctx.data(|d| d.get_temp::<Offset>(id));
	let old = old.map(|old| old.0).filter(|way| way.seen + 1 >= pass);
	let set = old.map(|way| way.at(now));
	let out = show(
		ui,
		match set {
			Some(offset) => area.vertical_scroll_offset(offset),
			None => area,
		},
	);
	let offset = out.state.unclamped_offset().y;
	let asked = ctx.data_mut(|d| d.remove_temp::<Asked>(Id::NULL)).is_some();
	let mut way = match (old, set) {
		(Some(way), Some(from)) if asked => {
			let page = out.inner_rect.height().max(0.0);
			let mut way = way.turned(offset, now, last, SOFT);
			// Of a long way, only the end is seen.
			way.from = from.clamp(offset - page, offset + page);
			way
		}
		(Some(way), Some(from)) if from == offset => way,
		_ => Way::still(offset, pass),
	};
	way.seen = pass;
	ctx.data_mut(|d| d.insert_temp(id, Offset(way)));
	if asked && set != Some(offset) {
		ctx.request_discard("a list goes to where a key went");
	}
	if way.at(now) != offset {
		again(&ctx);
	}
	out
}

/// A trackpad under X11 tells parts of a line. egui would smooth them again, and does not do that to short ways in
/// points. Without motion, a wheel gets where it goes at once too.
pub fn wheel(input: &mut RawInput, line: f32, on: bool) {
	const DIRECT: f32 = 7.0;
	let events = std::mem::take(&mut input.events);
	for event in events {
		match event {
			Event::MouseWheel {
				unit: MouseWheelUnit::Line,
				delta,
				phase: phase @ TouchPhase::Move,
				source,
				modifiers,
			} if !on || (delta - delta.round()).length() > 0.01 => {
				let way = delta * line;
				let count = (way.length() / DIRECT).ceil().max(1.0);
				let part = Event::MouseWheel {
					unit: MouseWheelUnit::Point,
					delta: way / count,
					phase,
					source,
					modifiers,
				};
				input.events.extend(std::iter::repeat_n(part, count as usize));
			}
			event => input.events.push(event),
		}
	}
}

#[cfg(test)]
mod tests;
