//! A camera without a console, for `--demo` and for tests, with faults. The tests have colour bars, a moving line and the
//! number of the frame on it.

use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

#[cfg(test)]
use super::chroma_step;
use crate::capture::{CaptureError, Size, Source};
use crate::frame::Frame;
#[cfg(test)]
use crate::frame::Layout;

/// What goes wrong.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Fault {
	/// Nothing.
	#[default]
	None,
	/// No pictures come.
	Stall,
	/// Every frame is cut short.
	Short,
	/// The system refuses it.
	Denied,
	/// Another program has it.
	Busy,
}

/// Draws the picture with this number.
pub type Draw = Box<dyn FnMut(&mut Frame, Size, u32) + Send>;

/// The camera. The fault can change while it runs.
pub struct Synthetic {
	draw: Draw,
	size: Size,
	fault: Arc<Mutex<Fault>>,
	number: u32,
	next: Instant,
}

/// Y, U and V of white, yellow, cyan, green, magenta, red, blue and black, at 75 %.
#[cfg(test)]
const BARS: [[u8; 3]; 8] = [
	[191, 128, 128],
	[169, 32, 143],
	[134, 160, 32],
	[112, 65, 48],
	[79, 191, 208],
	[57, 96, 223],
	[22, 223, 113],
	[0, 128, 128],
];

/// The digits 0 to 9, 3 by 5 dots, one row for 3 bits.
#[cfg(test)]
const DIGITS: [u16; 10] = [
	0b111_101_101_101_111,
	0b010_110_010_010_111,
	0b111_001_111_100_111,
	0b111_001_111_001_111,
	0b101_101_111_001_001,
	0b111_100_111_001_111,
	0b111_100_111_101_111,
	0b111_001_010_010_010,
	0b111_101_111_101_111,
	0b111_101_111_001_111,
];

const FRAME_TIME: Duration = Duration::from_nanos(16_666_667);

impl Synthetic {
	/// Open the camera, or fail as `fault` says.
	pub fn open(size: Size, fault: Arc<Mutex<Fault>>, draw: Draw) -> Result<Box<dyn Source>, CaptureError> {
		match *fault.lock().unwrap_or_else(PoisonError::into_inner) {
			Fault::Denied => return Err(CaptureError::Denied),
			Fault::Busy => return Err(CaptureError::Busy),
			Fault::None | Fault::Stall | Fault::Short => {}
		}
		Ok(Box::new(Self {
			draw,
			size,
			fault,
			number: 0,
			next: Instant::now(),
		}))
	}
}

/// Draw the bars and `number`.
#[cfg(test)]
pub fn draw(frame: &mut Frame, size: Size, number: u32) {
	let (width, height, layout) = match size {
		Size::Light => (960, 544, Layout::Light),
		Size::Full => (960, 544, Layout::Nv12),
		Size::Medium => (864, 488, Layout::Nv12),
		Size::Small => (480, 272, Layout::Nv12),
	};
	(frame.width, frame.height, frame.layout, frame.at) = (width, height, layout, Instant::now());
	frame.data.clear();
	let (wide, high) = (width as usize, height as usize);
	let bar = |x: usize| BARS[x * BARS.len() / wide];
	let row: Vec<u8> = (0..wide).map(|x| bar(x)[0]).collect();
	for _ in 0..high {
		frame.data.extend(&row);
	}
	let colours: Vec<u8> = (0..wide / 2).flat_map(|x| [bar(x * 2)[1], bar(x * 2)[2]]).collect();
	for _ in 0..high / chroma_step(layout) as usize {
		frame.data.extend(&colours);
	}
	// A line that crosses the picture once in 4 seconds shows a frame that is late or twice there.
	let line = number as usize % 240 * wide / 240;
	for y in 0..high {
		frame.data[y * wide + line] = 255;
	}
	// The number in white on a black box of 26 by 8 dots, at a place that starts on a sample of colour in every layout.
	let dot = wide / 160;
	let text = format!("{:06}", number % 1_000_000);
	let (left, top) = ((wide / 2 - 13 * dot) & !1, (high / 2 - 4 * dot) & !3);
	for y in 0..8 * dot {
		for x in 0..26 * dot {
			let (column, line) = ((x / dot).wrapping_sub(1), (y / dot).wrapping_sub(1));
			let digit = text.as_bytes().get(column / 4).map(|c| DIGITS[usize::from(c - b'0')]);
			let on = column % 4 < 3 && line < 5 && digit.is_some_and(|d| d >> (14 - line * 3 - column % 4) & 1 == 1);
			frame.data[(top + y) * wide + left + x] = if on { 255 } else { 0 };
		}
	}
	let step = chroma_step(layout) as usize;
	for y in top / step..(top + 8 * dot) / step {
		let start = wide * (high + y) + left;
		frame.data[start..start + 26 * dot].fill(128);
	}
}

impl Source for Synthetic {
	fn next(&mut self, frame: &mut Frame) -> Result<(), CaptureError> {
		let fault = *self.fault.lock().unwrap_or_else(PoisonError::into_inner);
		match fault {
			Fault::Denied => return Err(CaptureError::Denied),
			Fault::Busy => return Err(CaptureError::Busy),
			Fault::Stall => {
				thread::sleep(Duration::from_millis(200));
				return Err(CaptureError::Timeout);
			}
			Fault::None | Fault::Short => {}
		}
		let now = Instant::now();
		thread::sleep(self.next.saturating_duration_since(now));
		self.next = self.next.max(now) + FRAME_TIME;
		(self.draw)(frame, self.size, self.number);
		self.number += 1;
		if fault == Fault::Short {
			frame.data.truncate(1000);
		}
		Ok(())
	}
}
