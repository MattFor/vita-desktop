//! One picture of the console.

use std::time::Instant;

/// How the bytes of a [`Frame`] are laid out. Both are 8-bit, BT.601, full range: the console does not say so itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
	/// NV12: every row of Y, then half as many rows of interleaved U and V.
	Nv12,
	/// vitastream's light transfer, sent as "800x544": 544 rows of 960 Y, then 136 rows of U and V. At 60 pictures a
	/// second it fits the cable; NV12 at 960x544 does not.
	Light,
}

/// One picture.
#[derive(Debug, Clone)]
pub struct Frame {
	/// Pixels across.
	pub width: u32,
	/// Pixels down.
	pub height: u32,
	/// The layout of `data`.
	pub layout: Layout,
	/// The bytes, without padding between rows.
	pub data: Vec<u8>,
	/// When it arrived.
	pub at: Instant,
}

impl Layout {
	/// Bytes of one picture.
	pub fn bytes(self, width: u32, height: u32) -> usize {
		let luma = width as usize * height as usize;
		match self {
			Self::Nv12 => luma * 3 / 2,
			Self::Light => luma * 5 / 4,
		}
	}
}
