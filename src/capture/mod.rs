//! Where pictures come from: vitastream is a standard USB camera, which each system opens in its own way.

#[cfg(target_os = "linux")]
#[path = "linux.rs"]
mod system;
#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod system;
#[cfg(windows)]
#[path = "windows.rs"]
mod system;

use std::time::{Duration, Instant};

use crate::frame::{Frame, Layout};

#[cfg(target_os = "macos")]
pub use system::{microphone_allowed, quit_by_window};

/// How long [`Source::next`] waits.
const WAIT: Duration = Duration::from_millis(200);

/// The sizes vitastream offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Size {
	/// 960x544 with half the colour rows; the only full size that reaches 60 pictures a second.
	#[default]
	Light,
	/// 960x544.
	Full,
	/// 864x488.
	Medium,
	/// 480x272.
	Small,
}

/// Why there is no picture. Each has its own text and fix in the app.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CaptureError {
	/// No picture came in time; the source is still open.
	#[error("no picture in time")]
	Timeout,
	/// No camera of a console, or it went away.
	#[error("the camera is gone")]
	Gone,
	/// The system refuses this user or this app.
	#[error("no permission to open the camera")]
	Denied,
	/// Another program uses it.
	#[error("another program uses the camera")]
	Busy,
	/// Anything else, in the system's words.
	#[error("{0}")]
	Other(String),
}

/// An open camera.
pub trait Source: Send {
	/// Wait for the next picture, at most about 200 ms, and put it into `frame`, whose buffer is reused.
	fn next(&mut self, frame: &mut Frame) -> Result<(), CaptureError>;
}

/// Open the console's camera. A dropped source lets go of it at once.
///
/// A plugin that does not know the light transfer gives [`Layout::Nv12`] for [`Size::Light`]. On macOS the first call
/// waits up to a minute for the answer to the permission question.
pub fn open(size: Size) -> Result<Box<dyn Source>, CaptureError> {
	system::open(size.transfers())
}

/// One way to ask the camera for a picture, in the size that the camera itself names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Transfer {
	width: u32,
	height: u32,
	layout: Layout,
}

const LIGHT: Transfer = Transfer {
	width: 800,
	height: 544,
	layout: Layout::Light,
};
const FULL: Transfer = Transfer {
	width: 960,
	height: 544,
	layout: Layout::Nv12,
};
const MEDIUM: Transfer = Transfer {
	width: 864,
	height: 488,
	layout: Layout::Nv12,
};
const SMALL: Transfer = Transfer {
	width: 480,
	height: 272,
	layout: Layout::Nv12,
};

impl Size {
	/// What to ask for, best first.
	fn transfers(self) -> &'static [Transfer] {
		match self {
			Self::Light => &[LIGHT, FULL],
			Self::Full => &[FULL],
			Self::Medium => &[MEDIUM],
			Self::Small => &[SMALL],
		}
	}
}

/// A part of a picture as the system hands it over.
struct Plane<'a> {
	bytes: &'a [u8],
	/// Bytes from one row to the next.
	stride: usize,
	rows: usize,
}

impl Transfer {
	/// Rows of the NV12 picture that the camera says it sends: Y, then U and V.
	#[cfg(any(not(target_os = "macos"), test))]
	fn rows(self) -> usize {
		self.height as usize * 3 / 2
	}

	/// Put one transfer into `frame` without the padding between rows. False when it was cut short.
	fn fill(self, frame: &mut Frame, planes: &[Plane]) -> bool {
		let row = self.width as usize;
		// The light transfer calls itself 800x544, but its bytes are rows of 960.
		frame.width = if self.layout == Layout::Light {
			FULL.width
		} else {
			self.width
		};
		frame.height = self.height;
		frame.layout = self.layout;
		frame.at = Instant::now();
		frame.data.clear();
		for plane in planes {
			if plane.stride < row {
				return false;
			}
			if plane.stride == row {
				frame
					.data
					.extend_from_slice(&plane.bytes[..plane.bytes.len().min(row * plane.rows)]);
			} else {
				for line in plane.bytes.chunks(plane.stride).take(plane.rows) {
					frame.data.extend_from_slice(&line[..line.len().min(row)]);
				}
			}
		}
		frame.data.len() == self.layout.bytes(frame.width, frame.height)
	}
}

/// Whether a Media Foundation device path is the console's camera.
#[cfg(any(windows, test))]
fn is_console_path(path: &str) -> bool {
	path.to_ascii_lowercase().contains("usb#vid_054c&pid_1337")
}

/// Whether an AVFoundation model name is the console's camera: macOS writes the USB ids in decimal.
#[cfg(any(target_os = "macos", test))]
fn is_console_model(model: &str) -> bool {
	model.split_whitespace().any(|word| word == "VendorID_1356")
		&& model.split_whitespace().any(|word| word == "ProductID_4919")
}

#[cfg(test)]
mod tests {
	use super::*;

	fn empty() -> Frame {
		Frame {
			width: 0,
			height: 0,
			layout: Layout::Nv12,
			data: Vec::new(),
			at: Instant::now(),
		}
	}

	/// `rows` rows of `row` counted bytes, each followed by `padding` bytes of 0xEE.
	fn padded(row: usize, rows: usize, padding: usize) -> Vec<u8> {
		let mut bytes = Vec::new();
		for y in 0..rows {
			bytes.extend((0..row).map(|x| ((y * row + x) % 251) as u8));
			bytes.extend(std::iter::repeat_n(0xEE, padding));
		}
		bytes
	}

	#[test]
	fn row_padding_is_removed_in_both_layouts() {
		for (transfer, width) in [(LIGHT, 960), (FULL, 960), (MEDIUM, 864), (SMALL, 480)] {
			let (row, height) = (transfer.width as usize, transfer.height as usize);
			assert_eq!(
				transfer.layout.bytes(width, transfer.height),
				row * transfer.rows(),
				"{transfer:?}"
			);
			let want = padded(row, transfer.rows(), 0);
			for padding in [0, 32] {
				let mut frame = empty();
				let whole = padded(row, transfer.rows(), padding);
				let stride = row + padding;
				assert!(transfer.fill(
					&mut frame,
					&[Plane {
						bytes: &whole,
						stride,
						rows: transfer.rows()
					}]
				));
				assert!(frame.data == want, "{transfer:?} in one plane, padding {padding}");
				assert_eq!(
					(frame.width, frame.height, frame.layout),
					(width, transfer.height, transfer.layout)
				);

				let (luma, chroma) = whole.split_at(stride * height);
				let planes = [
					Plane {
						bytes: luma,
						stride,
						rows: height,
					},
					Plane {
						bytes: chroma,
						stride,
						rows: height / 2,
					},
				];
				assert!(transfer.fill(&mut frame, &planes));
				assert!(frame.data == want, "{transfer:?} in two planes, padding {padding}");
			}
		}
	}

	#[test]
	fn a_transfer_may_be_longer_but_not_shorter() {
		let rows = SMALL.rows();
		let whole = padded(480, rows + 1, 0);
		let mut frame = empty();
		assert!(SMALL.fill(
			&mut frame,
			&[Plane {
				bytes: &whole,
				stride: 480,
				rows
			}]
		));
		for short in [0, 1, 480 * rows - 1] {
			for stride in [480, 512] {
				assert!(!SMALL.fill(
					&mut frame,
					&[Plane {
						bytes: &whole[..short],
						stride,
						rows
					}]
				));
			}
		}
		assert!(!SMALL.fill(
			&mut frame,
			&[Plane {
				bytes: &whole,
				stride: 479,
				rows
			}]
		));
	}

	#[test]
	fn only_the_ids_of_the_plugin_match() {
		let path =
			|start: &str| format!(r"\\?\{start}#6&1c2d3e4f&0&0000#{{e5323777-f976-4f5b-9b55-b94699c46e44}}\global");
		assert!(is_console_path(&path("usb#vid_054c&pid_1337&mi_00")));
		assert!(is_console_path(&path("USB#VID_054C&PID_1337&MI_00")));
		assert!(!is_console_path(&path("usb#vid_054c&pid_1338&mi_00")));
		assert!(!is_console_path(&path("usb#vid_5986&pid_2169&mi_00")));
		assert!(is_console_model("UVC Camera VendorID_1356 ProductID_4919"));
		assert!(!is_console_model("UVC Camera VendorID_1356 ProductID_49190"));
		assert!(!is_console_model("UVC Camera VendorID_1133 ProductID_4919"));
		assert!(!is_console_model("FaceTime HD Camera"));
	}
}
