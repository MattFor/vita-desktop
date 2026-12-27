use eframe::egui::{Frame, Modifiers, MouseWheelSource, Pos2, Sense, Shape, pos2};

use super::*;

const PICTURE: f64 = 1.0 / 60.0;

/// A window whose clock the test sets.
struct Film {
	ctx: Context,
	time: f64,
	on: bool,
	/// Whether the last picture asked for another one.
	more: bool,
	shapes: Vec<Shape>,
	clips: Vec<Rect>,
}

impl Film {
	fn new() -> Self {
		let ctx = Context::default();
		ctx.all_styles_mut(|style| style.animation_time = 0.0);
		Self {
			ctx,
			time: 0.0,
			on: true,
			more: false,
			shapes: Vec::new(),
			clips: Vec::new(),
		}
	}

	/// The next picture, so many seconds after the last one.
	fn after<R>(&mut self, seconds: f64, show: impl FnMut(&mut Ui) -> R) -> R {
		self.with(seconds, Vec::new(), show)
	}

	fn next<R>(&mut self, show: impl FnMut(&mut Ui) -> R) -> R {
		self.after(PICTURE, show)
	}

	fn with<R>(&mut self, seconds: f64, events: Vec<Event>, mut show: impl FnMut(&mut Ui) -> R) -> R {
		self.time += seconds;
		let input = RawInput {
			screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 300.0))),
			time: Some(self.time),
			events,
			..RawInput::default()
		};
		let (on, mut result) = (self.on, None);
		let mut output = self.ctx.run_ui(input, |ui| {
			begin(ui.ctx(), on.then_some(Duration::ZERO));
			result = Some(show(ui));
		});
		output.textures_delta.clear();
		self.more = output
			.viewport_output
			.values()
			.any(|output| output.repaint_delay < Duration::from_millis(1));
		(self.clips, self.shapes) = output.shapes.into_iter().map(|s| (s.clip_rect, s.shape)).unzip();
		result.unwrap()
	}

	/// The first picture asks for more by itself.
	fn started() -> Self {
		let mut film = Self::new();
		for _ in 0..3 {
			film.next(|_| ());
		}
		assert!(!film.more);
		film
	}
}

fn id() -> Id {
	Id::unique("moves")
}

#[test]
fn a_value_goes_softly_and_ends_on_time() {
	let mut film = Film::started();
	let go = |film: &mut Film, to: f32| film.next(|ui| go(ui.ctx(), id(), to, SOFT));
	assert_eq!(go(&mut film, 0.0), 0.0);
	assert!(!film.more);
	let mut values = vec![0.0];
	while *values.last().unwrap() != 100.0 {
		values.push(go(&mut film, 100.0));
		assert_eq!(film.more, *values.last().unwrap() != 100.0);
		assert!(values.len() < 20);
	}
	// The first picture shows something already, and each step is smaller than the one before.
	let steps: Vec<_> = values.windows(2).map(|pair| pair[1] - pair[0]).collect();
	assert!(steps[0] > 20.0, "{steps:?}");
	assert!(steps.windows(2).all(|pair| pair[1] < pair[0]), "{steps:?}");
	assert_eq!(steps.len(), (f64::from(SOFT) / PICTURE).ceil() as usize);
	go(&mut film, 100.0);
	assert!(!film.more);
}

#[test]
fn the_clock_counts_and_not_the_pictures() {
	let half = |pictures: u32| {
		let mut film = Film::started();
		film.next(|ui| go(ui.ctx(), id(), 0.0, SOFT));
		film.next(|ui| go(ui.ctx(), id(), 1.0, SOFT));
		let each = 0.06 / f64::from(pictures);
		(0..pictures).fold(0.0, |_, _| film.after(each, |ui| go(ui.ctx(), id(), 1.0, SOFT)))
	};
	assert!((half(1) - half(30)).abs() < 0.001);
}

#[test]
fn a_value_turns_round_where_it_is() {
	let mut film = Film::started();
	film.next(|ui| go(ui.ctx(), id(), 0.0, SOFT));
	let there = (0..4).fold(0.0, |_, _| film.next(|ui| go(ui.ctx(), id(), 1.0, SOFT)));
	// The clock stands still, so what is left is the jump.
	let turned = film.after(0.0, |ui| go(ui.ctx(), id(), 0.0, SOFT));
	assert!(turned < there && turned > there * 0.6, "{there} {turned}");
	let mut last = turned;
	while last > 0.0 {
		let next = film.next(|ui| go(ui.ctx(), id(), 0.0, SOFT));
		assert!(next < last);
		last = next;
	}
}

#[test]
fn a_long_picture_ends_every_motion() {
	let mut film = Film::started();
	let (left, right) = ([pos2(0.0, 0.0), pos2(9.0, 9.0)], [pos2(90.0, 0.0), pos2(99.0, 9.0)]);
	let show = |film: &mut Film, seconds: f64, on: bool| {
		let [min, max] = if on { right } else { left };
		film.after(seconds, |ui| {
			let (ctx, place) = (ui.ctx(), Rect::from_min_max(min, max));
			(
				go(ctx, id(), f32::from(u8::from(on)), TRACE),
				lit(ctx, id().with("lit"), on),
				fresh(ctx, id(), id().with(on)),
				glide(ctx, id(), id().with(on), place, Rect::EVERYTHING).left(),
			)
		})
	};
	assert_eq!(show(&mut film, PICTURE, false), (0.0, 0.0, 1.0, 0.0));
	let (value, light, part, left) = show(&mut film, PICTURE, true);
	assert!(value < 0.5 && light < 1.0 && part < 1.0 && left < 90.0);
	assert_eq!(show(&mut film, 0.3, true), (1.0, 1.0, 1.0, 90.0));
	assert!(!film.more);
}

#[test]
fn without_motion_all_is_at_its_end() {
	let mut film = Film::started();
	film.on = false;
	for on in [false, true, false] {
		let part = f32::from(u8::from(on));
		let all = film.next(|ui| {
			let (ctx, place) = (ui.ctx(), Rect::from_min_size(pos2(part, 0.0), Vec2::splat(9.0)));
			[
				go(ctx, id(), part, SOFT),
				lit(ctx, id(), on),
				follow(ctx, id(), part),
				glide(ctx, id(), id().with(on), place, Rect::EVERYTHING).left(),
				came(ctx, now(ctx)) - 1.0 + part,
				fresh(ctx, id(), id().with(on)) - 1.0 + part,
			]
		});
		assert_eq!(all, [part; 6]);
		assert!(!film.more);
	}
}

#[test]
fn what_was_away_does_not_move() {
	let mut film = Film::started();
	film.next(|ui| go(ui.ctx(), id(), 0.0, SOFT));
	film.next(|_| ());
	assert_eq!(film.next(|ui| go(ui.ctx(), id(), 1.0, SOFT)), 1.0);
	assert!(!film.more);
}

#[test]
fn a_progress_is_never_ahead_of_its_reports() {
	let mut film = Film::started();
	let mut shown: Vec<f32> = Vec::new();
	let reports = [0.0, 0.1, 0.25, 0.27, 0.6, 0.6, 0.9, 1.0, 1.0, 1.0];
	for report in reports {
		// Three pictures from one report to the next.
		for _ in 0..3 {
			let part = film.next(|ui| follow(ui.ctx(), id(), report));
			assert!(part <= report, "{part} of {report}");
			assert!(shown.last().is_none_or(|last| *last <= part));
			shown.push(part);
		}
	}
	assert_eq!(shown.last(), Some(&1.0));
	// It does not jump to a report.
	assert!(shown.windows(2).all(|pair| pair[1] - pair[0] < 0.2), "{shown:?}");
	// Another file starts again.
	assert_eq!(film.next(|ui| follow(ui.ctx(), id(), 0.05)), 0.05);
}

#[test]
fn a_mark_goes_with_a_list_that_scrolls() {
	let mut film = Film::started();
	let row = |i: f32, offset: f32| Rect::from_min_size(pos2(0.0, i * 30.0 - offset), vec2(100.0, 30.0));
	let view = Rect::from_min_size(Pos2::ZERO, vec2(100.0, 90.0));
	let mut show =
		|i: f32, offset: f32| film.next(|ui| glide(ui.ctx(), id(), id().with(i as u8), row(i, offset), view).top());
	assert_eq!(show(0.0, 0.0), 0.0);
	let first = show(1.0, 0.0);
	assert!(first > 0.0 && first < 30.0);
	// The list went on by 50, and the mark with it.
	assert!(show(1.0, 50.0) < first - 25.0);
	for _ in 0..10 {
		show(1.0, 300.0);
	}
	// It does not come from a place that nobody sees.
	assert_eq!(show(9.0, 260.0), 10.0);
}

/// The tops of the rows as they are drawn.
fn tops(film: &Film) -> Vec<f32> {
	let rects = film.shapes.iter().filter_map(|shape| match shape {
		Shape::Rect(rect) if rect.fill == Color32::RED => Some(rect.rect.top()),
		_ => None,
	});
	rects.collect()
}

#[test]
fn rows_come_and_go_without_a_jump() {
	let mut film = Film::started();
	let above = 50.0;
	let mut show = |ids: &[u32]| {
		let hits = film.next(|ui| {
			let mut hits = Vec::new();
			Frame::NONE.show(ui, |ui| {
				ui.spacing_mut().item_spacing.y = 0.0;
				ui.add_space(above);
				rows(ui, ids.iter().map(Id::unique), |ui, _| {
					let (place, _) = ui.allocate_exact_size(vec2(50.0, 20.0), Sense::click());
					ui.painter().rect_filled(place, 0.0, Color32::RED);
					hits.push(place.top() - above);
				});
			});
			hits
		});
		// What is above the rows stays free. The first shape is of the frame.
		assert!(
			film.clips[1..].iter().all(|clip| clip.top() == above),
			"{:?}",
			film.clips
		);
		(hits, tops(&film).into_iter().map(|top| top - above).collect::<Vec<_>>())
	};
	assert_eq!(show(&[1, 2]).1, [0.0, 20.0]);
	// The new one comes from above, and nothing is on another row.
	let (hits, drawn) = show(&[3, 1, 2]);
	assert_eq!(hits, [0.0, 20.0, 40.0]);
	assert!(drawn[0] < 0.0 && drawn[1] > 0.0 && drawn[1] < 20.0, "{drawn:?}");
	assert!((drawn[1] - drawn[0] - 20.0).abs() < 0.01 && (drawn[2] - drawn[1] - 20.0).abs() < 0.01);
	for _ in 0..10 {
		show(&[3, 1, 2]);
	}
	assert_eq!(show(&[3, 1, 2]).1, [0.0, 20.0, 40.0]);
	// Two go, and the last one follows from where it was.
	let (hits, drawn) = show(&[2]);
	assert_eq!(hits, [0.0]);
	assert!(drawn[0] > 20.0 && drawn[0] < 40.0, "{drawn:?}");
}

/// A list of 100 rows, and where it is drawn. `to` is the row that a key went to.
fn list(film: &mut Film, events: Vec<Event>, to: Option<u32>) -> f32 {
	let mut to = to;
	film.with(PICTURE, events, |ui| {
		let area = ScrollArea::vertical().animated(false).auto_shrink(false);
		let out = scroll(ui, id(), area, |ui, area| {
			area.show(ui, |ui| {
				ui.spacing_mut().item_spacing.y = 0.0;
				let (place, _) = ui.allocate_exact_size(vec2(100.0, 3000.0), Sense::hover());
				if let Some(row) = to.take() {
					reveal(ui.ctx());
					let row = Rect::from_min_size(place.min + vec2(0.0, 30.0 * row as f32), vec2(100.0, 30.0));
					ui.scroll_to_rect(row, None);
				}
				place.top()
			})
		});
		out.inner_rect.top() - out.inner
	})
}

fn wheel_event(unit: MouseWheelUnit, y: f32) -> Event {
	Event::MouseWheel {
		unit,
		delta: vec2(0.0, y),
		phase: TouchPhase::Move,
		source: MouseWheelSource::Unknown,
		modifiers: Modifiers::NONE,
	}
}

#[test]
fn a_list_goes_softly_to_what_a_key_went_to() {
	let mut film = Film::started();
	list(&mut film, vec![Event::PointerMoved(pos2(50.0, 50.0))], None);
	assert_eq!(list(&mut film, Vec::new(), None), 0.0);
	// A page is 300 high here, and a long way starts at its last page.
	let mut last = list(&mut film, Vec::new(), Some(99));
	assert!(last > 2400.0 && last < 2700.0, "{last}");
	for _ in 0..10 {
		let next = list(&mut film, Vec::new(), None);
		assert!(next >= last);
		last = next;
	}
	assert_eq!(last, 2700.0);
	list(&mut film, Vec::new(), None);
	assert!(!film.more);
	// The wheel takes it over.
	list(&mut film, Vec::new(), Some(80));
	let there = list(&mut film, Vec::new(), None);
	assert!(there > 2400.0);
	list(&mut film, vec![wheel_event(MouseWheelUnit::Point, 5.0)], None);
	let stopped = list(&mut film, Vec::new(), None);
	for _ in 0..5 {
		assert_eq!(list(&mut film, Vec::new(), None), stopped);
	}
}

#[test]
fn a_held_key_keeps_up() {
	let mut film = Film::started();
	list(&mut film, Vec::new(), None);
	// 30 rows a second, each in two pictures.
	for row in 0..60_u32 {
		list(&mut film, Vec::new(), Some(row));
		let at = list(&mut film, Vec::new(), None);
		let missing = 30.0 * (row + 1) as f32 - 300.0 - at;
		assert!(missing < 45.0, "row {row} is {missing} away");
	}
}

#[test]
fn a_trackpad_is_not_smoothed_twice() {
	let through = |y: f32, on: bool| {
		let mut input = RawInput {
			events: vec![Event::PointerGone, wheel_event(MouseWheelUnit::Line, y), Event::Copy],
			..RawInput::default()
		};
		wheel(&mut input, 40.0, on);
		assert_eq!(
			(&input.events[0], input.events.last()),
			(&Event::PointerGone, Some(&Event::Copy))
		);
		input.events[1..input.events.len() - 1].to_vec()
	};
	assert_eq!(through(-1.0, true), [wheel_event(MouseWheelUnit::Line, -1.0)]);
	for (y, on) in [(-0.3, true), (0.05, true), (2.5, true), (-3.0, false)] {
		let mut sum = 0.0;
		for event in through(y, on) {
			let Event::MouseWheel { unit, delta, .. } = event else {
				panic!("{event:?}")
			};
			// egui takes less than 8 points as they are.
			assert!(unit == MouseWheelUnit::Point && delta.length() < 8.0);
			sum += delta.y;
		}
		assert!((sum - 40.0 * y).abs() < 0.01, "{y}: {sum}");
	}
}

#[test]
fn the_switch_is_remembered_and_wins_over_the_system() {
	let dir = tempfile::tempdir().unwrap();
	let file = dir.path().join("settings/motion");
	let mut switch = Switch::new(file.clone());
	assert!(switch.on());
	switch.calm = true;
	assert!(!switch.on());
	for on in [true, false] {
		switch.set(on).unwrap();
		assert_eq!(switch.on(), on);
		let mut again = Switch::new(file.clone());
		again.calm = on;
		assert_eq!(again.on(), on);
	}
	fs::write(&file, "nonsense").unwrap();
	assert!(Switch::new(file).on());
}
