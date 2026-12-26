//! The camera through Video4Linux. `uvcvideo` hands over the bytes as the console sent them, so the full range stays.

use std::{
	fs, io,
	path::{Path, PathBuf},
	time::Instant,
};

use linuxvideo::{
	Device, Fract,
	format::{PixFormat, PixelFormat},
	stream::ReadStream,
};
use rustix::{
	event::{PollFd, PollFlags, Timespec, poll},
	io::Errno,
};

use super::{CaptureError, Plane, Source, Transfer, WAIT};
use crate::frame::Frame;

const NV12: PixelFormat = PixelFormat::from_fourcc(*b"NV12");
const NODES: &str = "/sys/class/video4linux";

struct Camera {
	stream: ReadStream,
	transfer: Transfer,
	stride: usize,
}

pub fn open(transfers: &[Transfer]) -> Result<Box<dyn Source>, CaptureError> {
	start(&find(Path::new(NODES)).ok_or(CaptureError::Gone)?, transfers)
}

/// The device file of the console's camera: node 0 of its USB interface, because node 1 carries metadata.
fn find(nodes: &Path) -> Option<PathBuf> {
	let read = |path: PathBuf| fs::read_to_string(path).unwrap_or_default().trim().to_owned();
	fs::read_dir(nodes).ok()?.flatten().find_map(|node| {
		let interface = fs::canonicalize(node.path().join("device")).ok()?;
		let device = interface.parent()?;
		let ours = read(device.join("idVendor")) == "054c"
			&& read(device.join("idProduct")) == "1337"
			&& read(node.path().join("index")) == "0";
		ours.then(|| Path::new("/dev").join(node.file_name()))
	})
}

fn start(node: &Path, transfers: &[Transfer]) -> Result<Box<dyn Source>, CaptureError> {
	for &transfer in transfers {
		// linuxvideo gives the device away with the format, so each try opens it again.
		let wanted = PixFormat::new(transfer.width, transfer.height, NV12);
		let camera = Device::open(node)
			.and_then(|device| device.video_capture(wanted))
			.map_err(failure)?;
		let got = camera.format();
		if (got.width(), got.height(), got.pixel_format()) != (transfer.width, transfer.height, NV12) {
			continue;
		}
		let stride = got.bytes_per_line().max(transfer.width) as usize;
		// Not fatal: the camera also works at the rate that it chose itself.
		let _ = camera.set_frame_interval(Fract::new(1, 60));
		let stream = camera.into_stream().map_err(failure)?;
		return Ok(Box::new(Camera {
			stream,
			transfer,
			stride,
		}));
	}
	Err(CaptureError::Other(
		"the camera does not offer this picture size".into(),
	))
}

fn failure(error: io::Error) -> CaptureError {
	match Errno::from_io_error(&error) {
		Some(Errno::ACCESS | Errno::PERM) => CaptureError::Denied,
		Some(Errno::BUSY) => CaptureError::Busy,
		// `IO` is how the kernel ends a stream whose device went away.
		Some(Errno::NOENT | Errno::NODEV | Errno::NXIO | Errno::IO) => CaptureError::Gone,
		_ => CaptureError::Other(error.to_string()),
	}
}

impl Source for Camera {
	fn next(&mut self, frame: &mut Frame) -> Result<(), CaptureError> {
		let end = Instant::now() + WAIT;
		loop {
			let left = Timespec::try_from(end.saturating_duration_since(Instant::now())).unwrap_or_default();
			match poll(&mut [PollFd::new(&self.stream, PollFlags::IN)], Some(&left)) {
				Ok(0) => return Err(CaptureError::Timeout),
				Ok(_) => {}
				Err(Errno::INTR) => continue,
				Err(error) => return Err(failure(error.into())),
			}
			let (transfer, stride) = (self.transfer, self.stride);
			let whole = self.stream.dequeue(|bytes| {
				let plane = Plane {
					bytes: &bytes,
					stride,
					rows: transfer.rows(),
				};
				Ok(!bytes.is_error() && transfer.fill(frame, &[plane]))
			});
			if whole.map_err(failure)? {
				return Ok(());
			}
		}
	}
}

#[cfg(test)]
mod tests {
	use std::os::unix::fs::symlink;

	use super::*;
	use crate::{capture::Size, frame::Layout};

	/// A copy of what sysfs shows for one USB camera: two nodes, both with a link to their interface.
	fn camera(root: &Path, port: &str, vendor: &str, product: &str, first: u32) {
		let device = root.join("devices/usb1").join(port);
		let interface = device.join(format!("{port}:1.0"));
		fs::create_dir_all(&interface).unwrap();
		fs::write(device.join("idVendor"), format!("{vendor}\n")).unwrap();
		fs::write(device.join("idProduct"), format!("{product}\n")).unwrap();
		for index in 0..2 {
			let name = format!("video{}", first + index);
			let node = interface.join("video4linux").join(&name);
			fs::create_dir_all(&node).unwrap();
			fs::write(node.join("index"), format!("{index}\n")).unwrap();
			symlink("../../../".to_owned() + &format!("{port}:1.0"), node.join("device")).unwrap();
			fs::create_dir_all(root.join("class")).unwrap();
			symlink(&node, root.join("class").join(name)).unwrap();
		}
	}

	#[test]
	fn the_console_is_found_by_its_usb_ids_and_never_another_camera() {
		let root = tempfile::tempdir().unwrap();
		let class = root.path().join("class");
		assert_eq!(find(&class), None);
		camera(root.path(), "1-1", "5986", "2169", 0);
		camera(root.path(), "1-2", "054c", "1338", 2);
		assert_eq!(find(&class), None);
		camera(root.path(), "1-3", "054c", "1337", 4);
		assert_eq!(find(&class), Some("/dev/video4".into()));
	}

	/// `modprobe vivid n_devs=1 num_inputs=1 input_types=1`, then run with `VITA_VIVID=/dev/videoN` and `--ignored`.
	#[test]
	#[ignore = "needs the kernel's virtual camera, vivid"]
	fn a_virtual_camera_gives_whole_pictures_until_it_goes() {
		let Ok(node) = std::env::var("VITA_VIVID").map(PathBuf::from) else {
			return;
		};
		for size in [Size::Light, Size::Full, Size::Medium, Size::Small] {
			let mut camera = start(&node, size.transfers()).unwrap();
			assert_eq!(start(&node, size.transfers()).err(), Some(CaptureError::Busy));
			let mut frame = Frame {
				width: 0,
				height: 0,
				layout: Layout::Nv12,
				data: Vec::new(),
				at: Instant::now(),
			};
			let (begin, mut late) = (Instant::now(), 0);
			for _ in 0..60 {
				match camera.next(&mut frame) {
					Ok(()) => assert_eq!(frame.data.len(), frame.layout.bytes(frame.width, frame.height)),
					Err(error) => {
						assert_eq!(error, CaptureError::Timeout);
						late += 1;
					}
				}
			}
			let (width, height, layout) = (frame.width, frame.height, frame.layout);
			eprintln!("{width}x{height} {layout:?}: 60 in {:?}, {late} late", begin.elapsed());
			if size == Size::Small {
				let control = |change: &str| {
					let done = std::process::Command::new("v4l2-ctl")
						.arg("-d")
						.arg(&node)
						.args(["-c", change])
						.status();
					assert!(done.unwrap().success());
				};
				let mut ten = |change: &str| {
					let begin = Instant::now();
					for _ in 0..10 {
						control(change);
						camera.next(&mut frame).unwrap();
					}
					begin.elapsed()
				};
				let usual = ten("percentage_of_dropped_buffers=0");
				let broken = ten("inject_v4l2_buf_flag_error=1");
				assert!(
					broken > usual * 3 / 2,
					"broken pictures were not skipped: {broken:?} and {usual:?}"
				);
				control("disconnect=1");
				let end = (0..10).find_map(|_| camera.next(&mut frame).err().filter(|e| *e != CaptureError::Timeout));
				assert_eq!(end, Some(CaptureError::Gone));
			}
		}
	}

	#[test]
	fn each_refusal_has_its_own_error() {
		let error = |code: Errno| failure(code.into());
		assert_eq!(error(Errno::ACCESS), CaptureError::Denied);
		assert_eq!(error(Errno::BUSY), CaptureError::Busy);
		assert_eq!(error(Errno::NODEV), CaptureError::Gone);
		assert!(matches!(error(Errno::INVAL), CaptureError::Other(_)));
		let missing = start(Path::new("/dev/video-that-is-not-there"), Size::Light.transfers());
		assert_eq!(missing.err(), Some(CaptureError::Gone));
	}
}
