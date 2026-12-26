//! The console's picture: a thread that reads the camera, the newest frame for whoever draws, and the way from the
//! console's colours to RGB.

pub mod paint;
pub mod synthetic;

use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::capture::{CaptureError, Size, Source};
use crate::frame::{Frame, Layout};
use crate::state::Camera;

/// Opens a camera; the synthetic source stands in for it in `--demo` and in tests.
pub type Open = Box<dyn FnMut(Size) -> Result<Box<dyn Source>, CaptureError> + Send>;

/// How long to wait before the camera is tried again.
const RETRY: Duration = Duration::from_secs(1);
/// How long a stream without pictures stays open. A console that wakes up goes on in it, and each new stream can get
/// stuck in the old udcd_uvc plugin, so this is long.
const SILENT: Duration = Duration::from_secs(60);
/// The longest wait for the camera to close. The system closes it anyway when the program ends.
const CLOSE: Duration = Duration::from_secs(2);

/// The rows of Y that share one row of U and V.
pub fn chroma_step(layout: Layout) -> u32 {
	match layout {
		Layout::Nv12 => 2,
		Layout::Light => 4,
	}
}

/// The newest frame. There is no queue: a frame that nobody drew before the next one came is lost, so what is on the
/// screen is never old.
#[derive(Default)]
pub struct Latest(Mutex<Slot>);

#[derive(Default)]
struct Slot {
	frame: Option<Frame>,
	count: u64,
}

impl Latest {
	fn lock(&self) -> MutexGuard<'_, Slot> {
		self.0.lock().unwrap_or_else(PoisonError::into_inner)
	}

	/// Put a frame in, and take the old one's buffer out for the next frame.
	fn put(&self, frame: &mut Frame) {
		let mut slot = self.lock();
		slot.count += 1;
		match &mut slot.frame {
			Some(old) => std::mem::swap(old, frame),
			None => slot.frame = Some(frame.clone()),
		}
	}

	/// How many frames came so far, and when the last one did.
	pub fn count(&self) -> (u64, Option<Instant>) {
		let slot = self.lock();
		(slot.count, slot.frame.as_ref().map(|f| f.at))
	}

	/// Width and height of the newest frame.
	pub fn size(&self) -> Option<(u32, u32)> {
		self.lock().frame.as_ref().map(|f| (f.width, f.height))
	}

	/// A copy of the newest frame, for a photo.
	pub fn copy(&self) -> Option<Frame> {
		self.lock().frame.clone()
	}

	/// Look at the newest frame, unless it is still number `seen`, and return its number.
	fn newer(&self, seen: u64, look: impl FnOnce(&Frame)) -> u64 {
		let slot = self.lock();
		if let Some(frame) = slot.frame.as_ref().filter(|_| slot.count != seen) {
			look(frame);
		}
		slot.count
	}
}

/// What the camera thread tells the app.
pub trait Listener: Send + 'static {
	/// The state of the camera changed. [`Camera::Playing`] comes with the first picture only.
	fn camera(&mut self, camera: Camera);
	/// A picture came; for the recorder.
	fn picture(&mut self, frame: &Frame);
	/// It is in [`Latest`] now: draw it.
	fn draw(&mut self);
}

#[derive(Default)]
struct Want {
	/// The size to show; `None` closes the camera.
	size: Option<Size>,
	quit: bool,
}

type Shared = Arc<(Mutex<Want>, Condvar)>;

fn want(shared: &Shared) -> MutexGuard<'_, Want> {
	shared.0.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The camera thread. Dropping it closes the camera.
pub struct Viewer {
	/// The newest frame.
	pub latest: Arc<Latest>,
	shared: Shared,
	thread: Option<JoinHandle<()>>,
}

impl Viewer {
	/// Start the thread; the camera stays closed until [`Viewer::show`].
	pub fn new(open: Open, listener: impl Listener) -> Self {
		let latest = Arc::new(Latest::default());
		let shared = Shared::default();
		let run = (shared.clone(), latest.clone());
		Self {
			latest,
			shared,
			thread: Some(thread::spawn(move || run_camera(&run.0, &run.1, open, listener))),
		}
	}

	/// Show the picture in this size, or close the camera.
	pub fn show(&self, size: Option<Size>) {
		let mut want = want(&self.shared);
		if want.size != size {
			want.size = size;
			self.shared.1.notify_all();
		}
	}
}

impl Viewer {
	/// Close the camera and end the thread, by this time at the latest.
	pub fn close(&mut self, until: Instant) {
		want(&self.shared).quit = true;
		self.shared.1.notify_all();
		if let Some(thread) = self.thread.take() {
			crate::wait_for(&thread, until.min(Instant::now() + CLOSE), || false);
		}
	}
}

impl Drop for Viewer {
	fn drop(&mut self) {
		self.close(Instant::now() + CLOSE);
	}
}

fn run_camera(shared: &Shared, latest: &Latest, mut open: Open, mut listener: impl Listener) {
	let mut frame = Frame {
		width: 0,
		height: 0,
		layout: Layout::Nv12,
		data: Vec::new(),
		at: Instant::now(),
	};
	// Whether the app was told that the camera is wanted, and whether it was told of a failure since.
	let (mut open_told, mut failed) = (false, false);
	loop {
		let size = {
			let mut want = want(shared);
			loop {
				if want.quit {
					return;
				}
				if let Some(size) = want.size {
					break size;
				}
				if std::mem::take(&mut open_told) {
					drop(want);
					listener.camera(Camera::Closed);
					want = self::want(shared);
					continue;
				}
				want = shared.1.wait(want).unwrap_or_else(PoisonError::into_inner);
			}
		};
		let wanted = || {
			let want = want(shared);
			!want.quit && want.size == Some(size)
		};
		if !open_told {
			listener.camera(Camera::Waiting(Instant::now()));
		}
		open_told = true;
		let source = open(size);
		if failed && matches!(source, Ok(_) | Err(CaptureError::Gone)) {
			failed = false;
			listener.camera(Camera::Waiting(Instant::now()));
		}
		let end = match source {
			Ok(mut source) => play(source.as_mut(), &mut frame, latest, &mut listener, &wanted),
			Err(e) => Some(e),
		};
		match end {
			// Closed by the app, or another size.
			None => continue,
			// It may come back by itself. The app knows for how long there is no picture.
			Some(CaptureError::Gone | CaptureError::Timeout) => {}
			Some(e) => {
				failed = true;
				listener.camera(Camera::Failed(e));
			}
		}
		let guard = want(shared);
		if !guard.quit && guard.size == Some(size) {
			let _ = shared.1.wait_timeout(guard, RETRY);
		}
	}
}

/// Read until the app wants something else (`None`) or the camera fails.
fn play(
	source: &mut dyn Source,
	frame: &mut Frame,
	latest: &Latest,
	listener: &mut impl Listener,
	wanted: &dyn Fn() -> bool,
) -> Option<CaptureError> {
	let mut last = Instant::now();
	let mut playing = false;
	while wanted() {
		match source.next(frame) {
			// A frame that was cut short on the way is not shown.
			Ok(()) if frame.data.len() < frame.layout.bytes(frame.width, frame.height) || frame.data.is_empty() => {}
			Ok(()) => {
				last = Instant::now();
				if !playing {
					playing = true;
					listener.camera(Camera::Playing(last));
				}
				listener.picture(frame);
				latest.put(frame);
				listener.draw();
			}
			// A camera that gives nothing for so long is opened again.
			Err(CaptureError::Timeout) if last.elapsed() < SILENT => {}
			Err(e) => return Some(e),
		}
	}
	None
}

/// Convert to RGB, 3 bytes a pixel. The shader does the same, and a test compares the two.
///
/// Between the centres of the colour samples it interpolates, like the graphics card.
pub fn to_rgb(frame: &Frame) -> Vec<u8> {
	let (width, height) = (frame.width as usize, frame.height as usize);
	let step = chroma_step(frame.layout) as usize;
	let (across, down) = (width / 2, height / step);
	let (luma, chroma) = frame.data.split_at(width * height);
	// The two samples around a position and the weight of the second.
	let around = |at: usize, step: usize, count: usize| {
		let at = ((at as f32 + 0.5) / step as f32 - 0.5).clamp(0.0, (count - 1) as f32);
		let first = at as usize;
		(first, (first + 1).min(count - 1), at.fract())
	};
	let columns: Vec<_> = (0..width).map(|x| around(x, 2, across)).collect();
	let mut rgb = Vec::with_capacity(width * height * 3);
	for y in 0..height {
		let (top, bottom, below) = around(y, step, down);
		let (top, bottom) = (&chroma[top * width..], &chroma[bottom * width..]);
		for (x, &(left, right, beside)) in columns.iter().enumerate() {
			let sample = |part: usize| {
				let mix = |row: &[u8]| {
					let (a, b) = (f32::from(row[left * 2 + part]), f32::from(row[right * 2 + part]));
					a + (b - a) * beside
				};
				let (a, b) = (mix(top), mix(bottom));
				a + (b - a) * below - 128.0
			};
			let (l, u, v) = (f32::from(luma[y * width + x]), sample(0), sample(1));
			// A cast of a float clamps.
			rgb.extend([
				(l + 1.402 * v).round() as u8,
				(l - 0.344_136 * u - 0.714_136 * v).round() as u8,
				(l + 1.772 * u).round() as u8,
			]);
		}
	}
	rgb
}

#[cfg(test)]
mod tests {
	use std::sync::mpsc::{Receiver, Sender, channel};

	use super::synthetic::{Fault, Synthetic, draw};
	use super::*;

	struct Told(Sender<Camera>);

	impl Listener for Told {
		fn camera(&mut self, camera: Camera) {
			let _ = self.0.send(camera);
		}

		fn picture(&mut self, _: &Frame) {}

		fn draw(&mut self) {}
	}

	fn viewer(fault: Fault) -> (Viewer, Receiver<Camera>, Arc<Mutex<Fault>>) {
		let fault = Arc::new(Mutex::new(fault));
		let (tell, told) = channel();
		let source = fault.clone();
		let open: Open = Box::new(move |size| Synthetic::open(size, source.clone(), Box::new(draw)));
		(Viewer::new(open, Told(tell)), told, fault)
	}

	fn next(told: &Receiver<Camera>) -> Camera {
		told.recv_timeout(Duration::from_secs(5))
			.expect("the camera thread tells something")
	}

	#[test]
	fn opens_plays_changes_size_and_closes() {
		let (viewer, told, _) = viewer(Fault::None);
		viewer.show(Some(Size::Light));
		assert!(matches!(next(&told), Camera::Waiting(_)));
		assert!(matches!(next(&told), Camera::Playing(_)));
		viewer.show(Some(Size::Small));
		assert!(matches!(next(&told), Camera::Playing(_)));
		while viewer.latest.size() != Some((480, 272)) {
			thread::sleep(Duration::from_millis(5));
		}
		viewer.show(None);
		assert_eq!(next(&told), Camera::Closed);
		let count = viewer.latest.count();
		thread::sleep(Duration::from_millis(60));
		assert_eq!(viewer.latest.count(), count);
	}

	#[test]
	fn tells_why_there_is_no_picture_and_tries_again() {
		let (viewer, told, fault) = viewer(Fault::Denied);
		viewer.show(Some(Size::Light));
		assert!(matches!(next(&told), Camera::Waiting(_)));
		assert_eq!(next(&told), Camera::Failed(CaptureError::Denied));
		*fault.lock().unwrap() = Fault::None;
		assert!(matches!(next(&told), Camera::Waiting(_)));
		assert!(matches!(next(&told), Camera::Playing(_)));
	}

	#[test]
	fn a_short_frame_is_not_shown() {
		let (viewer, told, _) = viewer(Fault::Short);
		viewer.show(Some(Size::Light));
		assert!(matches!(next(&told), Camera::Waiting(_)));
		thread::sleep(Duration::from_millis(100));
		assert!(told.try_recv().is_err());
		assert_eq!(viewer.latest.count(), (0, None));
	}

	#[test]
	fn only_the_newest_frame_is_kept() {
		let latest = Latest::default();
		let mut frame = Frame {
			width: 2,
			height: 2,
			layout: Layout::Nv12,
			data: vec![0; 6],
			at: Instant::now(),
		};
		for n in 1..=3 {
			frame.data = vec![n; 6];
			latest.put(&mut frame);
		}
		let mut seen = Vec::new();
		let number = latest.newer(0, |f| seen.push(f.data[0]));
		latest.newer(number, |f| seen.push(f.data[0]));
		assert_eq!((number, seen), (3, vec![3]));
	}

	#[test]
	fn converts_full_range_bt601() {
		let one = |y, u, v, layout: Layout| {
			let (width, height) = (4, 4);
			let mut data = vec![y; 16];
			data.extend([u, v].repeat((layout.bytes(width, height) - 16) / 2));
			let rgb = to_rgb(&Frame {
				width,
				height,
				layout,
				data,
				at: Instant::now(),
			});
			assert!(rgb.len() == 48 && rgb.chunks(3).all(|p| p == &rgb[..3]));
			[rgb[0], rgb[1], rgb[2]]
		};
		for layout in [Layout::Nv12, Layout::Light] {
			assert_eq!(one(76, 85, 255, layout), [254, 0, 0]);
			assert_eq!(one(0, 128, 128, layout), [0, 0, 0]);
			assert_eq!(one(255, 128, 128, layout), [255, 255, 255]);
			assert_eq!(one(29, 255, 107, layout), [0, 0, 254]);
		}
	}
}
