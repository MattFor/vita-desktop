//! What the simulated console shows: a lamp that walks past hills in the evening. Left and right move it, and Cross makes
//! it jump.
//!
//! Each layer is a list of spans of one colour, so that a picture is nothing but copies of bytes.

use std::f32::consts::TAU;
use std::ops::Range;
use std::time::Instant;

use vita_link::sim::State;

use crate::capture::Size;
use crate::frame::{Frame, Layout};
use crate::video::chroma_step;

/// The screen of the console in cells of 4 by 4 pixels. Places across count in half cells, which scroll more smoothly.
const ROWS: usize = 136;
const WIDE: usize = 480;
/// The first row of the path.
const PATH: usize = 116;
/// Pictures between two steps of the lamp, and pictures that a jump takes.
const STEP: u32 = 12;
const JUMP: u32 = 44;
/// The highest point of a jump in rows.
const HIGH: u32 = 30;

/// The colours in RGB.
const COLOURS: [[u8; 3]; 13] = [
	[0x1E, 0x55, 0x60],
	[0x2F, 0x74, 0x7A],
	[0xF1, 0xC4, 0x6A],
	[0x20, 0x5A, 0x5F],
	[0x15, 0x43, 0x48],
	[0x0F, 0x32, 0x37],
	[0x5C, 0x7F, 0x72],
	[0x3C, 0x5E, 0x57],
	[0x0A, 0x1E, 0x21],
	[0xE8, 0xEF, 0xEA],
	[0xE2, 0xB2, 0x53],
	[0xFF, 0xF1, 0xC2],
	[0x9A, 0x9C, 0x72],
];
const SKY: u8 = 0;
const DUSK: u8 = 1;
const SUN: u8 = 2;
const FAR: u8 = 3;
const NEAR: u8 = 4;
const TREES: u8 = 5;
const GRASS: u8 = 6;
const SOIL: u8 = 7;
const DEEP: u8 = 8;
const FRAME: u8 = 9;
const GLASS: u8 = 10;
const FLAME: u8 = 11;
const LIT: u8 = 12;

/// The lamp, one letter for a cell, and its legs in both steps.
const LAMP: [&[u8]; 10] = [
	b"...fff...",
	b"..f...f..",
	b"..fffff..",
	b".fffffff.",
	b"..ggwgg..",
	b"..gwwgg..",
	b"..gwwwg..",
	b"..ggwgg..",
	b".fffffff.",
	b"..f...f..",
];
const LEGS: [[&[u8]; 3]; 2] = [
	[b"..f...f..", b".f.....f.", b".ff....ff"],
	[b"...f.f...", b"...f.f...", b"...ffff.."],
];
/// Its size in rows and in half cells.
const TALL: usize = LAMP.len() + LEGS[0].len();
const BROAD: usize = 18;

/// Something that scrolls past, and comes again after `wide` half cells.
struct Layer {
	/// Pictures for one half cell; 0 stands still.
	slow: u32,
	wide: usize,
	rows: Vec<Vec<(Range<usize>, u8)>>,
}

impl Layer {
	/// `cell` tells the colour at a column and a row, where this layer has one.
	fn new(slow: u32, cells: usize, cell: impl Fn(usize, usize) -> Option<u8>) -> Self {
		let row = |y| {
			let mut spans: Vec<(Range<usize>, u8)> = Vec::new();
			for x in 0..cells {
				let Some(colour) = cell(x, y) else { continue };
				match spans.last_mut() {
					Some((span, last)) if *last == colour && span.end == x * 2 => span.end += 2,
					_ => spans.push((x * 2..x * 2 + 2, colour)),
				}
			}
			spans
		};
		Self {
			slow,
			wide: cells * 2,
			rows: (0..ROWS).map(row).collect(),
		}
	}
}

/// The rows of a picture that is being drawn.
struct Canvas<'a> {
	luma: &'a mut [u8],
	/// U and V of half as many columns, one row for each row of cells.
	chroma: &'a mut [u8],
	/// Bytes in a row, half cells in a pixel pair, and the first row that shows.
	width: usize,
	halves: usize,
	top: usize,
	/// Rows of pixels, and of colour, in a row of cells.
	high: [usize; 2],
	ink: &'a [[Vec<u8>; 2]],
}

impl Canvas<'_> {
	/// Fill a part of one row of cells. What is outside of the picture is left out.
	fn fill(&mut self, y: usize, from: usize, to: usize, colour: u8) {
		let (from, to) = (from / self.halves * 2, (to / self.halves * 2).min(self.width));
		let Some(row) = y.checked_sub(self.top) else { return };
		if from >= to || (row + 1) * self.high[0] * self.width > self.luma.len() {
			return;
		}
		let [luma, chroma] = &self.ink[usize::from(colour)];
		let start = row * self.high[0] * self.width;
		self.luma[start + from..start + to].copy_from_slice(&luma[from..to]);
		let start = row * self.high[1] * self.width;
		self.chroma[start + from..start + to].copy_from_slice(&chroma[from..to]);
	}

	/// The other rows of pixels are the same.
	fn repeat(&mut self) {
		for (plane, high) in [(&mut *self.luma, self.high[0]), (&mut *self.chroma, self.high[1])] {
			for rows in plane.chunks_exact_mut(high * self.width) {
				let (first, rest) = rows.split_at_mut(self.width);
				rest.chunks_exact_mut(self.width)
					.for_each(|row| row.copy_from_slice(first));
			}
		}
	}
}

/// The lamp, and what the buttons do to it.
struct Lamp {
	/// Its left side in half cells.
	x: usize,
	left: bool,
	right: bool,
	/// Where the left stick points: -1, 0 or 1.
	stick: i32,
	/// The picture of the jump.
	jump: Option<u32>,
}

impl Lamp {
	fn obey(&mut self, command: &str) {
		let mut words = command.split_whitespace();
		let press = words.next() == Some("press");
		match words.next() {
			Some("left") => self.left = press,
			Some("right") => self.right = press,
			Some("left-stick") => {
				let x = words.next().and_then(|x| x.parse().ok()).unwrap_or(128);
				self.stick = i32::from(x > 192) - i32::from(x < 64);
			}
			Some("cross") if press => drop(self.jump.get_or_insert(0)),
			Some("all") => (self.left, self.right, self.stick) = (false, false, 0),
			_ => {}
		}
	}

	/// The next picture. How far it is above the path, in rows.
	fn go(&mut self) -> usize {
		let way = (i32::from(self.right) - i32::from(self.left) + self.stick).signum();
		let x = self.x.saturating_add_signed(way as isize * 2);
		self.x = x.clamp(BROAD, WIDE - 4 * BROAD);
		self.jump = self.jump.map(|t| t + 1).filter(|t| *t < JUMP);
		self.jump
			.map_or(0, |t| (4 * HIGH * t * (JUMP - t) / (JUMP * JUMP)) as usize)
	}
}

/// The picture of the simulated console.
pub struct Scene {
	console: State,
	/// How many lines of commands were read.
	read: usize,
	layers: [Layer; 4],
	lamp: Lamp,
	/// A row of Y and one of U and V in each colour.
	ink: Vec<[Vec<u8>; 2]>,
}

impl Scene {
	/// Its buttons are the ones of this console.
	pub fn new(console: State) -> Self {
		let read = console.lock().commands.len();
		Self {
			console,
			read,
			layers: [sky(), far(), near(), ground()],
			lamp: Lamp {
				x: 120,
				left: false,
				right: false,
				stick: 0,
				jump: None,
			},
			ink: COLOURS.iter().map(|rgb| ink(*rgb)).collect(),
		}
	}

	/// Draw picture `number`, and do what the buttons said since the last one.
	pub fn draw(&mut self, frame: &mut Frame, size: Size, number: u32) {
		{
			let console = self.console.lock();
			let new = console.commands.iter().skip(self.read);
			new.flat_map(|line| line.split(';'))
				.for_each(|command| self.lamp.obey(command));
			self.read = console.commands.len();
		}
		let (width, height, layout) = match size {
			Size::Light => (960, 544, Layout::Light),
			Size::Full => (960, 544, Layout::Nv12),
			Size::Medium => (864, 488, Layout::Nv12),
			Size::Small => (480, 272, Layout::Nv12),
		};
		(frame.width, frame.height, frame.layout, frame.at) = (width, height, layout, Instant::now());
		frame.data.resize(layout.bytes(width, height), 0);
		let (small, pixels) = (size == Size::Small, width as usize * height as usize);
		let high = if small { 2 } else { 4 };
		let (luma, chroma) = frame.data.split_at_mut(pixels);
		let mut canvas = Canvas {
			luma,
			chroma,
			width: width as usize,
			halves: if small { 2 } else { 1 },
			// The smaller sizes with fewer rows leave a part of the sky out.
			top: ROWS - height as usize / high,
			high: [high, high / chroma_step(layout) as usize],
			ink: &self.ink,
		};
		for layer in &self.layers {
			let at = number.checked_div(layer.slow).unwrap_or(0) as usize % layer.wide;
			for (y, spans) in layer.rows.iter().enumerate() {
				for (span, colour) in spans {
					for again in [0, layer.wide] {
						let (from, to) = (span.start + again, span.end + again);
						if to > at && from < at + WIDE {
							canvas.fill(y, from.saturating_sub(at), to - at, *colour);
						}
					}
				}
			}
		}
		let up = self.lamp.go();
		let (x, feet) = (self.lamp.x, PATH + 1);
		// Its light on the path, which is wider the higher it is.
		let wide = 4 + up / 2;
		(PATH..PATH + 2).for_each(|y| canvas.fill(y, x.saturating_sub(wide), x + BROAD + wide, LIT));
		let step = if up > 0 { 0 } else { number / STEP % 2 };
		for (i, row) in LAMP.iter().chain(&LEGS[step as usize]).enumerate() {
			for (column, letter) in row.iter().enumerate() {
				let colour = match letter {
					b'f' => FRAME,
					b'g' => GLASS,
					b'w' => FLAME,
					_ => continue,
				};
				canvas.fill(feet - TALL - up + i, x + column * 2, x + column * 2 + 2, colour);
			}
		}
		canvas.repeat();
	}
}

/// A row of Y, and one of U and V, as BT.601 in the full range.
fn ink(rgb: [u8; 3]) -> [Vec<u8>; 2] {
	let [r, g, b] = rgb.map(f32::from);
	let y = 0.299 * r + 0.587 * g + 0.114 * b;
	let (u, v) = (128.0 + 0.564 * (b - y), 128.0 + 0.713 * (r - y));
	[
		vec![y.round() as u8; WIDE * 2],
		[u.round() as u8, v.round() as u8].repeat(WIDE),
	]
}

fn sky() -> Layer {
	Layer::new(0, WIDE / 2, |x, y| {
		let sun = x.abs_diff(168).pow(2) + y.abs_diff(63).pow(2) < 240;
		Some(match y {
			_ if sun => SUN,
			0..62 => SKY,
			_ => DUSK,
		})
	})
}

/// The top of hills that are the same again after `cells` columns.
fn ridge(x: usize, cells: usize, base: f32, high: f32, waves: [f32; 2]) -> usize {
	let at = x as f32 / cells as f32 * TAU;
	(base - high * ((at * waves[0]).sin() + 0.4 * (at * waves[1] + 1.0).sin())) as usize
}

fn far() -> Layer {
	const CELLS: usize = 300;
	Layer::new(9, CELLS, |x, y| {
		(y >= ridge(x, CELLS, 82.0, 12.0, [2.0, 5.0])).then_some(FAR)
	})
}

fn near() -> Layer {
	const CELLS: usize = 360;
	const TREE: usize = 15;
	let top = |x| ridge(x, CELLS, 101.0, 6.0, [3.0, 7.0]);
	Layer::new(4, CELLS, move |x, y| {
		// A tree is wider in the lower part of each of its three steps.
		let tree = [22, 31, 37, 118, 171, 180, 188, 262, 270, 331].iter().any(|at| {
			let foot = top(*at) + 1;
			let down = (y + TREE).wrapping_sub(foot);
			down < TREE && x.abs_diff(*at) <= down % 5 / 2 + down / 5
		});
		match y {
			_ if tree => Some(TREES),
			_ if y >= top(x) => Some(NEAR),
			_ => None,
		}
	})
}

fn ground() -> Layer {
	const CELLS: usize = 256;
	Layer::new(2, CELLS, |x, y| {
		// Posts at the path, a blade of grass here and there, and stones in the soil.
		let post = x % 64 < 2 && y >= PATH - 9;
		let rail = y == PATH - 7;
		let blade = [9, 11, 27, 45, 48, 73, 90, 92, 121, 139, 143, 160, 185, 203, 207, 230].contains(&x);
		let stones = [
			(12, 120),
			(41, 122),
			(77, 119),
			(104, 126),
			(133, 121),
			(171, 123),
			(196, 129),
			(238, 120),
		];
		let stone = stones.iter().any(|(at, row)| y == *row && (x == *at || x == at + 1));
		match y {
			_ if y < PATH && (post || rail) => Some(DEEP),
			_ if y + 2 >= PATH && y < PATH && blade => Some(GRASS),
			_ if y < PATH => None,
			_ if y < PATH + 2 => Some(GRASS),
			_ if y < PATH + 8 => Some(if stone { GRASS } else { SOIL }),
			_ => Some(if stone { SOIL } else { DEEP }),
		}
	})
}

#[cfg(test)]
mod tests;
