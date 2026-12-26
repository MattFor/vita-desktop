//! Recordings and photos.
//!
//! `ffmpeg` runs as a process. The picture goes to a Matroska file and the sound to a WAV file, because both still play
//! when something stops in the middle. An MP4 file is made of them at the end. The encoder settings, the colour
//! conversion and the silence for lost sound follow vita-pc (MIT, Marcello Massardo).

use std::{
	env,
	fs::{self, File},
	io::{self, Read, Seek, SeekFrom, Write},
	path::{Path, PathBuf},
	process::{Child, Command, Stdio},
	sync::{
		Arc, Mutex, OnceLock, PoisonError,
		mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel},
	},
	thread::{self, JoinHandle},
	time::{Duration, Instant},
};

use crate::{
	audio::{RATE, Tap},
	frame::{Frame, Layout},
};

/// Pictures a second in a recording, whatever the console sends.
const PICTURES: u32 = 60;
/// How far the sound may be from the clock before it is corrected: a quarter of a second.
const SLACK: u64 = RATE as u64 / 4;
/// How long ffmpeg may take for a probe, and to end a recording.
const PROBE: Duration = Duration::from_secs(10);
const ENDING: Duration = Duration::from_secs(60);
/// How long the last step may take: it copies the whole file twice.
const JOINING: Duration = Duration::from_secs(30 * 60);

/// Why there is no recording or photo.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RecordError {
	/// There is no ffmpeg, or it has no video encoder that works here.
	#[error("recording needs ffmpeg")]
	NoFfmpeg,
	/// The recording ended before the first picture.
	#[error("no picture came")]
	Empty,
	/// The folder or the file cannot be written.
	#[error("{0}")]
	File(String),
	/// It broke off. What was recorded until then is in `kept`.
	#[error("{reason}")]
	Failed {
		/// The words of ffmpeg or of the system.
		reason: String,
		/// The files with the picture and the sound.
		kept: Vec<PathBuf>,
	},
}

impl From<io::Error> for RecordError {
	fn from(error: io::Error) -> Self {
		Self::File(error.to_string())
	}
}

struct Encoder {
	/// Options before the input.
	before: &'static [&'static str],
	/// The last step of the filter.
	format: &'static str,
	codec: &'static [&'static str],
}

/// Best first. The last one is part of every ffmpeg.
const ENCODERS: &[Encoder] = &[
	#[cfg(target_os = "macos")]
	Encoder {
		before: &[],
		format: "yuv420p",
		codec: &["h264_videotoolbox", "-b:v", "20M"],
	},
	#[cfg(not(target_os = "macos"))]
	Encoder {
		before: &[],
		format: "yuv420p",
		codec: &["h264_nvenc", "-preset", "p4", "-cq", "20", "-b:v", "0"],
	},
	Encoder {
		before: &[],
		format: "yuv420p",
		codec: &["libx264", "-preset", "veryfast", "-crf", "20"],
	},
	#[cfg(target_os = "linux")]
	Encoder {
		before: &["-init_hw_device", "vaapi"],
		format: "nv12,hwupload",
		codec: &["h264_vaapi", "-qp", "20"],
	},
	#[cfg(windows)]
	Encoder {
		before: &[],
		format: "yuv420p",
		codec: &["h264_mf", "-b:v", "20M"],
	},
	Encoder {
		before: &[],
		format: "yuv420p",
		codec: &["mpeg4", "-q:v", "2"],
	},
];

type Tools = (PathBuf, &'static Encoder);

/// The ffmpeg and the encoder that work here. Only a success is kept, so that ffmpeg can be installed while the app runs.
fn tools() -> Option<Tools> {
	static FOUND: Mutex<Option<Tools>> = Mutex::new(None);
	let mut found = FOUND.lock().unwrap_or_else(PoisonError::into_inner);
	if found.is_none() {
		let beside = env::current_exe()
			.ok()
			.and_then(|app| Some(app.parent()?.join("ffmpeg")));
		// A Mac app that is started from the Finder has no useful PATH.
		let usual = ["ffmpeg", "/opt/homebrew/bin/ffmpeg", "/usr/local/bin/ffmpeg"].map(PathBuf::from);
		*found = beside.into_iter().chain(usual).find_map(|ffmpeg| {
			let works = |encoder: &&Encoder| {
				let mut probe = command(&ffmpeg);
				probe
					.args(encoder.before)
					.args(["-f", "lavfi", "-i", "color=s=640x480:r=60:d=0.1"]);
				probe
					.args(["-vf", &format!("format={}", encoder.format), "-c:v"])
					.args(encoder.codec);
				probe.args(["-f", "null", "-"]);
				run(probe, PROBE).is_ok()
			};
			Some((ffmpeg.clone(), ENCODERS.iter().find(works)?))
		});
	}
	found.clone()
}

/// Whether a recording can be made here. The first call tries the encoders and can take seconds.
pub fn available() -> bool {
	tools().is_some()
}

fn command(ffmpeg: &Path) -> Command {
	let mut command = Command::new(ffmpeg);
	command.args(["-hide_banner", "-nostats", "-loglevel", "error", "-y"]);
	command
		.stdin(Stdio::null())
		.stdout(Stdio::null())
		.stderr(Stdio::piped());
	#[cfg(windows)]
	{
		use std::os::windows::process::CommandExt;
		const CREATE_NO_WINDOW: u32 = 0x0800_0000;
		command.creation_flags(CREATE_NO_WINDOW);
	}
	command
}

/// A running ffmpeg, whose error text is collected so that it never waits for a reader.
struct Process {
	child: Child,
	errors: JoinHandle<String>,
}

impl Process {
	fn start(mut command: Command) -> io::Result<Self> {
		let mut child = command.spawn()?;
		let stderr = child.stderr.take();
		let errors = thread::spawn(move || {
			let mut text = Vec::new();
			if let Some(mut stderr) = stderr {
				let _ = stderr.by_ref().take(4096).read_to_end(&mut text);
				let _ = io::copy(&mut stderr, &mut io::sink());
			}
			String::from_utf8_lossy(&text).trim().to_owned()
		});
		Ok(Self { child, errors })
	}

	/// Wait for its end, at most for `limit`. The error is its own text.
	fn finish(mut self, limit: Duration) -> Result<(), String> {
		let end = Instant::now() + limit;
		let status = loop {
			match self.child.try_wait() {
				Ok(Some(status)) => break status.to_string(),
				Ok(None) if Instant::now() < end => thread::sleep(Duration::from_millis(5)),
				Ok(None) => {
					let _ = self.child.kill();
					let _ = self.child.wait();
					return Err(format!("ffmpeg did not end in {} s", limit.as_secs()));
				}
				Err(error) => return Err(error.to_string()),
			}
		};
		if self.child.wait().is_ok_and(|status| status.success()) {
			return Ok(());
		}
		let text = self.errors.join().unwrap_or_default();
		Err(if text.is_empty() {
			format!("ffmpeg stopped: {status}")
		} else {
			text
		})
	}
}

fn run(command: Command, limit: Duration) -> Result<(), String> {
	Process::start(command)
		.map_err(|error| error.to_string())?
		.finish(limit)
}

/// The names of one recording: `base` and what follows it.
struct Names {
	dir: PathBuf,
	base: String,
}

impl Names {
	const PARTS: [&str; 3] = [".part.mkv", ".part.wav", ".part.mp4"];

	/// Take a name that nothing in `dir` uses yet.
	fn reserve(dir: &Path) -> io::Result<Self> {
		fs::create_dir_all(dir)?;
		let stem = stem();
		let mut number = 1;
		loop {
			let names = Self {
				dir: dir.to_owned(),
				base: numbered(&stem, number),
			};
			let used = Self::PARTS
				.iter()
				.chain(&[".mp4"])
				.any(|ending| names.path(ending).exists());
			if !used {
				match File::create_new(names.path(".part.mkv")) {
					Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
					Err(error) => return Err(error),
					Ok(_) => return Ok(names),
				}
			}
			number += 1;
		}
	}

	fn path(&self, ending: &str) -> PathBuf {
		self.dir.join(format!("{}{ending}", self.base))
	}

	/// The parts that hold something.
	fn kept(&self) -> Vec<PathBuf> {
		let full = |path: &PathBuf| fs::metadata(path).is_ok_and(|file| file.len() > 0);
		Self::PARTS
			.iter()
			.map(|ending| self.path(ending))
			.filter(full)
			.collect()
	}

	fn remove(&self) {
		for ending in Self::PARTS {
			let _ = fs::remove_file(self.path(ending));
		}
	}
}

fn stem() -> String {
	jiff::ZonedDateTime::now().strftime("vita_%Y%m%d_%H%M%S").to_string()
}

fn numbered(stem: &str, number: u32) -> String {
	if number == 1 {
		stem.to_owned()
	} else {
		format!("{stem}_{number}")
	}
}

/// Create a new file, with a number after the name when it exists already.
fn create(dir: &Path, stem: &str, ending: &str) -> io::Result<(PathBuf, File)> {
	let mut number = 1;
	loop {
		let path = dir.join(numbered(stem, number) + ending);
		match File::create_new(&path) {
			Err(error) if error.kind() == io::ErrorKind::AlreadyExists => number += 1,
			result => return result.map(|file| (path, file)),
		}
	}
}

/// A recording that runs. Dropped without [`Recorder::stop`], it leaves its parts, whole.
pub struct Recorder {
	// Before `worker`: its end is the end of the recording.
	frames: SyncSender<Frame>,
	worker: JoinHandle<io::Result<Fed>>,
	/// The moment of [`Recorder::stop`]. The worker may be behind it.
	end: Arc<OnceLock<Instant>>,
	tap: Tap,
	ffmpeg: Process,
	program: PathBuf,
	names: Names,
}

impl Recorder {
	/// Record pictures of `size` and the sound of `tap` to a new file in `dir`. The first picture starts both.
	pub fn start(size: (u32, u32), tap: &Tap, dir: &Path) -> Result<Self, RecordError> {
		let (program, encoder) = tools().ok_or(RecordError::NoFfmpeg)?;
		let names = Names::reserve(dir)?;
		let started = (|| {
			let sound = Wav::new(File::create_new(names.path(".part.wav"))?)?;
			let mut ffmpeg = command(&program);
			ffmpeg.stdin(Stdio::piped()).args(encoder.before);
			ffmpeg.args([
				"-f",
				"rawvideo",
				"-pix_fmt",
				"nv12",
				"-video_size",
				&format!("{}x{}", size.0, size.1),
			]);
			ffmpeg.args(["-framerate", &PICTURES.to_string(), "-i", "-", "-vf"]);
			let colour = "scale=in_range=full:in_color_matrix=bt601:out_range=tv:out_color_matrix=bt709";
			ffmpeg.arg(format!("{colour},format={}", encoder.format));
			ffmpeg.args([
				"-colorspace",
				"bt709",
				"-color_primaries",
				"bt709",
				"-color_trc",
				"bt709",
			]);
			ffmpeg
				.args(["-color_range", "tv", "-g", "120", "-c:v"])
				.args(encoder.codec);
			// A kill loses the last second, not the last five.
			ffmpeg.args(["-f", "matroska", "-cluster_time_limit", "1000", "-flush_packets", "1"]);
			let mut ffmpeg = Process::start({
				ffmpeg.arg(names.path(".part.mkv"));
				ffmpeg
			})?;
			let video = ffmpeg.child.stdin.take().ok_or(io::ErrorKind::BrokenPipe)?;
			let (frames, queue) = sync_channel(4);
			let end = Arc::new(OnceLock::new());
			let (ears, over) = (tap.clone(), end.clone());
			let worker = thread::Builder::new().name("record".into()).spawn(move || {
				let fed = feed(&queue, &over, size, &ears, video, sound);
				ears.stop();
				fed
			})?;
			io::Result::Ok((frames, worker, end, ffmpeg))
		})();
		match started {
			Ok((frames, worker, end, ffmpeg)) => Ok(Self {
				frames,
				worker,
				end,
				tap: tap.clone(),
				ffmpeg,
				program,
				names,
			}),
			Err(error) => {
				names.remove();
				Err(error.into())
			}
		}
	}

	/// Add a picture. Never waits: when the disk or the encoder is behind, the picture before it stays longer.
	pub fn push(&self, frame: &Frame) {
		let _ = self.frames.try_send(frame.clone());
	}

	/// False when it broke off. [`Recorder::stop`] says why.
	pub fn alive(&self) -> bool {
		!self.worker.is_finished()
	}

	/// End the recording and make the MP4 file. Takes seconds.
	pub fn stop(self) -> Result<PathBuf, RecordError> {
		let Self {
			frames,
			worker,
			end,
			tap,
			mut ffmpeg,
			program,
			names,
		} = self;
		// Both end now, even when the worker still has something to write.
		tap.stop();
		let _ = end.set(Instant::now());
		drop(frames);
		let end = Instant::now() + ENDING;
		while !worker.is_finished() {
			if Instant::now() > end {
				// It hangs with a full pipe.
				let _ = ffmpeg.child.kill();
				break;
			}
			thread::sleep(Duration::from_millis(5));
		}
		let fed = worker.join().unwrap_or_else(|_| Err(io::ErrorKind::Other.into()));
		let encoded = ffmpeg.finish(ENDING);
		if fed.as_ref().is_ok_and(|fed| fed.pictures == 0) {
			names.remove();
			return Err(RecordError::Empty);
		}
		let failed = |reason: String| RecordError::Failed {
			reason,
			kept: names.kept(),
		};
		// First the words of ffmpeg: ours would only say that the pipe broke.
		encoded.map_err(failed)?;
		let sound = fed.map_err(|error| failed(error.to_string()))?.sound > 0;

		let whole = names.path(".part.mp4");
		let mut join = command(&program);
		join.arg("-i").arg(names.path(".part.mkv"));
		if sound {
			join.args(["-ignore_length", "1", "-i"]).arg(names.path(".part.wav"));
			join.args(["-c:a", "aac", "-b:a", "192k"]);
		}
		join.args(["-c:v", "copy", "-movflags", "+faststart"]).arg(&whole);
		if let Err(reason) = run(join, JOINING) {
			let _ = fs::remove_file(&whole);
			return Err(failed(reason));
		}
		// The empty file holds the name; the rename puts the recording in its place.
		let placed = create(&names.dir, &names.base, ".mp4").and_then(|(path, _)| {
			fs::rename(&whole, &path).inspect_err(|_| {
				let _ = fs::remove_file(&path);
			})?;
			Ok(path)
		});
		let path = placed.map_err(|error| failed(error.to_string()))?;
		names.remove();
		Ok(path)
	}
}

/// What went into the parts.
struct Fed {
	pictures: u64,
	sound: u64,
}

/// The worker of a recording: exactly [`PICTURES`] pictures and [`RATE`] sounds for each second of the clock.
fn feed(
	queue: &Receiver<Frame>,
	end: &OnceLock<Instant>,
	size: (u32, u32),
	tap: &Tap,
	mut video: impl Write,
	mut sound: Wav,
) -> io::Result<Fed> {
	let slots = |time: Duration| time.as_secs_f64() * f64::from(PICTURES);
	// Asked again each time, because a write can take long.
	let now = || end.get().copied().unwrap_or_else(Instant::now);
	let (mut start, mut picture, mut place, mut pictures) = (None, Vec::new(), 0, 0);
	let mut heard = Vec::new();
	loop {
		let next = queue.recv_timeout(Duration::from_millis(50));
		let until = match &next {
			Ok(frame) if (frame.width, frame.height) == size => {
				if let Some(start) = start {
					place = slot(slots(frame.at.saturating_duration_since(start)), place);
				} else {
					start = Some(frame.at);
					tap.start();
				}
				place
			}
			// The last pictures may be lost to a full queue: the one before them stays until the end.
			Err(RecvTimeoutError::Disconnected) => start.map_or(0, |start| {
				(slots(now().saturating_duration_since(start)).round() as u64).max(place + 1)
			}),
			// No picture for a while. One may still be on its way: stay 100 ms behind.
			_ => start.map_or(0, |start| {
				slots(now().saturating_duration_since(start + Duration::from_millis(100))) as u64
			}),
		};
		// The picture before this one stays until now.
		while pictures < until {
			video.write_all(&picture)?;
			pictures += 1;
		}
		if let Ok(frame) = &next
			&& (frame.width, frame.height) == size
		{
			nv12(frame, &mut picture);
		}
		if let Some(start) = start {
			tap.take(&mut heard);
			let due = now().saturating_duration_since(start).as_secs_f64() * f64::from(RATE);
			sound.add(&heard, due as u64)?;
			heard.clear();
		}
		if matches!(next, Err(RecvTimeoutError::Disconnected)) {
			sound.write_size()?;
			return Ok(Fed {
				pictures,
				sound: sound.frames,
			});
		}
	}
}

/// The slot of a picture that came at `ideal`, after one in slot `last`. A picture that is only a little early or late
/// takes the next slot: with plain rounding it would be lost, and its neighbour shown twice.
fn slot(ideal: f64, last: u64) -> u64 {
	let next = last + 1;
	if (-1. ..0.75).contains(&(ideal - next as f64)) {
		next
	} else {
		ideal.round() as u64
	}
}

/// The picture as NV12. Each colour row of the light transfer becomes two: 3/4 of it and 1/4 of its neighbour.
fn nv12(frame: &Frame, out: &mut Vec<u8>) {
	out.clear();
	if frame.layout == Layout::Nv12 {
		out.extend_from_slice(&frame.data);
		return;
	}
	let width = frame.width as usize;
	let (luma, colour) = frame.data.split_at(width * frame.height as usize);
	out.extend_from_slice(luma);
	let rows: Vec<&[u8]> = colour.chunks_exact(width).collect();
	for (at, row) in rows.iter().enumerate() {
		for other in [at.saturating_sub(1), (at + 1).min(rows.len() - 1)] {
			let mixed = row
				.iter()
				.zip(rows[other])
				.map(|(&near, &far)| ((3 * u16::from(near) + u16::from(far) + 2) / 4) as u8);
			out.extend(mixed);
		}
	}
}

/// A stereo WAV file whose header is right at every moment, so that it plays even when the app is killed.
struct Wav {
	file: File,
	frames: u64,
	/// `frames` when the header was last written.
	sized: u64,
}

impl Wav {
	fn new(mut file: File) -> io::Result<Self> {
		let mut header = Vec::from(*b"RIFF\0\0\0\0WAVEfmt ");
		header.extend(16u32.to_le_bytes());
		header.extend([1u16, 2].map(u16::to_le_bytes).as_flattened()); // PCM, stereo
		header.extend([RATE, RATE * 4].map(u32::to_le_bytes).as_flattened());
		header.extend([4u16, 16].map(u16::to_le_bytes).as_flattened()); // bytes a frame, bits a sample
		header.extend(*b"data\0\0\0\0");
		file.write_all(&header)?;
		let mut wav = Self {
			file,
			frames: 0,
			sized: 0,
		};
		wav.write_size()?;
		Ok(wav)
	}

	/// Add `heard`, after which the file should hold `due` frames. Lost sound becomes silence and too much is dropped,
	/// or all that follows would be out of step with the picture.
	fn add(&mut self, heard: &[i16], due: u64) -> io::Result<()> {
		if heard.is_empty() {
			return Ok(());
		}
		let after = self.frames + heard.len() as u64 / 2;
		let mut skip = 0;
		if after + SLACK < due {
			let silence = due - after;
			io::copy(&mut io::repeat(0).take(silence * 4), &mut self.file)?;
			self.frames += silence;
		} else if after > due + SLACK {
			skip = ((after - due) as usize * 2).min(heard.len());
		}
		let heard = &heard[skip..];
		let bytes: Vec<u8> = heard.iter().flat_map(|sample| sample.to_le_bytes()).collect();
		self.file.write_all(&bytes)?;
		self.frames += heard.len() as u64 / 2;
		if self.frames - self.sized > u64::from(RATE) {
			self.write_size()?;
		}
		Ok(())
	}

	fn write_size(&mut self) -> io::Result<()> {
		// After 6 hours the size no longer fits. The last step does not read it.
		let bytes = u32::try_from(self.frames * 4).unwrap_or(u32::MAX - 36);
		self.file.seek(SeekFrom::Start(4))?;
		self.file.write_all(&bytes.saturating_add(36).to_le_bytes())?;
		self.file.seek(SeekFrom::Start(40))?;
		self.file.write_all(&bytes.to_le_bytes())?;
		self.file.seek(SeekFrom::End(0))?;
		self.sized = self.frames;
		Ok(())
	}
}

/// Write `frame` as a new PNG file in `dir`.
pub fn photo(frame: &Frame, dir: &Path) -> Result<PathBuf, RecordError> {
	let mut bytes = Vec::new();
	let mut encoder = png::Encoder::new(&mut bytes, frame.width, frame.height);
	encoder.set_color(png::ColorType::Rgb);
	encoder.set_depth(png::BitDepth::Eight);
	encoder.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
	let mut writer = encoder.write_header().map_err(io::Error::from)?;
	writer
		.write_image_data(&crate::video::to_rgb(frame))
		.map_err(io::Error::from)?;
	writer.finish().map_err(io::Error::from)?;
	screenshot(&bytes, dir)
}

/// Write a picture that is a PNG file already, under a name like that of [`photo`].
pub fn screenshot(png: &[u8], dir: &Path) -> Result<PathBuf, RecordError> {
	fs::create_dir_all(dir)?;
	let (path, mut file) = create(dir, &stem(), ".png")?;
	if let Err(error) = file.write_all(png) {
		let _ = fs::remove_file(&path);
		return Err(error.into());
	}
	Ok(path)
}

#[cfg(test)]
mod tests {
	use super::*;

	fn frame(layout: Layout, [y, u, v]: [u8; 3]) -> Frame {
		let mut data = vec![y; 960 * 544];
		while data.len() < layout.bytes(960, 544) {
			data.extend([u, v]);
		}
		Frame {
			width: 960,
			height: 544,
			layout,
			data,
			at: Instant::now(),
		}
	}

	const BLACK: [u8; 3] = [0, 128, 128];
	const WHITE: [u8; 3] = [255, 128, 128];

	/// The answer of ffprobe, as `key=value` lines.
	fn probe(path: &Path) -> String {
		let mut ffprobe = Command::new(tools().unwrap().0.with_file_name("ffprobe"));
		ffprobe
			.args(["-v", "error", "-count_packets", "-show_streams", "-show_format"])
			.arg(path);
		let output = ffprobe.output().unwrap();
		assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
		String::from_utf8(output.stdout).unwrap()
	}

	fn numbers(probe: &str, key: &str) -> Vec<f64> {
		let lines = probe
			.lines()
			.filter_map(|line| line.strip_prefix(key)?.strip_prefix('='));
		lines.filter_map(|value| value.parse().ok()).collect()
	}

	fn decode(path: &Path, options: &[&str]) -> Vec<u8> {
		let mut ffmpeg = Command::new(tools().unwrap().0);
		ffmpeg.args(["-v", "error", "-i"]).arg(path).args(options).arg("-");
		let output = ffmpeg.output().unwrap();
		eprint!("{}", String::from_utf8_lossy(&output.stderr));
		output.stdout
	}

	fn names(dir: &Path) -> Vec<String> {
		let mut names: Vec<_> = fs::read_dir(dir)
			.unwrap()
			.map(|f| f.unwrap().file_name().into_string().unwrap())
			.collect();
		names.sort();
		names
	}

	/// Stand in for the console for `seconds`: 60 pictures and 48,000 sounds a second, from the real clock.
	fn play(recorder: &Recorder, tap: &Tap, seconds: f64, picture: &Frame, loud: i16) {
		let start = Instant::now();
		let mut sounds = 0;
		for n in 0.. {
			let at = f64::from(n) / 60.;
			if at >= seconds {
				break;
			}
			thread::sleep(Duration::from_secs_f64(at).saturating_sub(start.elapsed()));
			recorder.push(&Frame {
				at: Instant::now(),
				..picture.clone()
			});
			while f64::from(sounds) < start.elapsed().as_secs_f64().min(seconds) * f64::from(RATE) {
				tap.hear([if sounds / 24 % 2 == 0 { loud } else { -loud }; 2]);
				sounds += 1;
			}
		}
	}

	#[test]
	fn the_picture_stays_until_the_end_when_the_last_ones_are_lost() {
		let now = Instant::now();
		let (sender, queue) = sync_channel(1);
		sender
			.send(Frame {
				at: now - Duration::from_secs(1),
				..frame(Layout::Nv12, BLACK)
			})
			.unwrap();
		drop(sender);
		let sound = Wav::new(tempfile::tempfile().unwrap()).unwrap();
		let mut video = Vec::new();
		let fed = feed(&queue, &OnceLock::from(now), (960, 544), &Tap::new(), &mut video, sound).unwrap();
		assert_eq!(fed.pictures, 60);
		assert_eq!(video.len(), 60 * 960 * 544 * 3 / 2);
	}

	#[test]
	fn a_recording_stays_in_step_over_a_gap() {
		if !available() {
			eprintln!("no ffmpeg: skipped");
			return;
		}
		let (dir, tap) = (tempfile::tempdir().unwrap(), Tap::new());
		let recorder = Recorder::start((960, 544), &tap, &dir.path().join("new/folder")).unwrap();
		let start = Instant::now();
		play(&recorder, &tap, 0.5, &frame(Layout::Light, BLACK), 0);
		// The console is gone, then comes back with the other layout: at once bright and loud.
		thread::sleep(Duration::from_millis(900));
		play(&recorder, &tap, 0.8, &frame(Layout::Nv12, WHITE), 20_000);
		let real = start.elapsed().as_secs_f64();
		let path = recorder.stop().unwrap();

		let folder = path.parent().unwrap();
		assert_eq!(names(folder), [path.file_name().unwrap().to_str().unwrap()]);
		let found = probe(&path);
		for wanted in [
			"codec_type=video",
			"codec_type=audio",
			"width=960",
			"height=544",
			"color_space=bt709",
			"color_range=tv",
		] {
			assert!(found.contains(wanted), "{wanted} in {found}");
		}
		let durations = numbers(&found, "duration");
		assert_eq!(durations.len(), 3, "{found}");
		assert!(
			durations.iter().all(|&d| (d - real).abs() < 0.25),
			"{durations:?} for {real}"
		);

		let light = decode(&path, &["-an", "-vf", "scale=2:2,format=gray", "-f", "rawvideo"]);
		let white = light.chunks(4).position(|p| p[0] > 128).unwrap() as f64 / 60.;
		let sound = decode(&path, &["-vn", "-ac", "1", "-f", "s16le"]);
		let sound: Vec<i16> = sound
			.as_chunks::<2>()
			.0
			.iter()
			.map(|&b| i16::from_le_bytes(b))
			.collect();
		let loud = sound.iter().position(|s| s.unsigned_abs() > 8_000).unwrap() as f64 / f64::from(RATE);
		assert!((white - loud).abs() < 0.06, "bright at {white}, loud at {loud}");
		assert!((1.3..1.7).contains(&white), "bright at {white}");
	}

	#[test]
	fn full_range_colours_survive_the_recording() {
		if !available() {
			eprintln!("no ffmpeg: skipped");
			return;
		}
		// No sound came, so the file has none.
		for (colour, want) in [
			([76, 85, 255], [254, 0, 0]),
			(BLACK, [0; 3]),
			(WHITE, [255; 3]),
			([128; 3], [128; 3]),
		] {
			let dir = tempfile::tempdir().unwrap();
			let recorder = Recorder::start((960, 544), &Tap::new(), dir.path()).unwrap();
			recorder.push(&frame(Layout::Light, colour));
			// Another size is not for this recording.
			recorder.push(&Frame {
				width: 480,
				height: 272,
				..frame(Layout::Nv12, WHITE)
			});
			thread::sleep(Duration::from_millis(100));
			let path = recorder.stop().unwrap();
			assert!(!probe(&path).contains("codec_type=audio"));
			let rgb = decode(
				&path,
				&["-frames:v", "1", "-vf", "crop=2:2,format=rgb24", "-f", "rawvideo"],
			);
			let near = rgb[..3].iter().zip(want).all(|(&got, want)| got.abs_diff(want) <= 4);
			assert!(near, "{colour:?} became {:?}, not {want:?}", &rgb[..3]);
		}
	}

	#[test]
	fn a_killed_recording_still_plays_and_is_kept() {
		if !available() {
			eprintln!("no ffmpeg: skipped");
			return;
		}
		let (dir, tap) = (tempfile::tempdir().unwrap(), Tap::new());
		let mut recorder = Recorder::start((960, 544), &tap, dir.path()).unwrap();
		let mut picture = frame(Layout::Light, WHITE);
		// Noise, because a still picture is too small to reach the disk.
		let mut seed = 1u32;
		picture.data.fill_with(|| {
			seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
			(seed >> 24) as u8
		});
		let part = |dir: &Path, ending: &str| {
			let name = names(dir).into_iter().find(|name| name.ends_with(ending));
			dir.join(name.unwrap())
		};
		let pictures = |dir: &Path| {
			let video = part(dir, ".part.mkv");
			decode(&video, &["-vf", "scale=2:2,format=gray", "-f", "rawvideo"]).len() / 4
		};
		let copy = tempfile::tempdir().unwrap();
		let mut played = 0.;
		// The encoder holds its first pictures back: on a busy computer for some seconds.
		while played < 20. && (played == 0. || pictures(copy.path()) <= 60) {
			play(&recorder, &tap, 2., &picture, 9_000);
			played += 2.;
			assert!(recorder.alive());
			// As the parts are at this moment, so they are when the whole computer stops.
			for part in names(dir.path()) {
				fs::copy(dir.path().join(&part), copy.path().join(&part)).unwrap();
			}
		}
		recorder.ffmpeg.child.kill().unwrap();
		thread::sleep(Duration::from_millis(300));
		recorder.push(&picture);
		thread::sleep(Duration::from_millis(100));
		assert!(!recorder.alive());
		let Err(RecordError::Failed { reason, kept }) = recorder.stop() else {
			panic!("it was killed")
		};
		assert!(!reason.is_empty());
		assert_eq!(kept.len(), 2, "{kept:?}");
		for dir in [dir.path(), copy.path()] {
			let pictures = pictures(dir);
			assert!(pictures > 60, "{pictures} pictures");
			let seconds = numbers(&probe(&part(dir, ".part.wav")), "duration")[0];
			assert!((1. ..30.).contains(&seconds), "{seconds} s of sound");
		}
	}

	#[test]
	fn no_picture_leaves_no_file() {
		if !available() {
			eprintln!("no ffmpeg: skipped");
			return;
		}
		let dir = tempfile::tempdir().unwrap();
		let recorder = Recorder::start((960, 544), &Tap::new(), dir.path()).unwrap();
		assert_eq!(recorder.stop(), Err(RecordError::Empty));
		assert_eq!(names(dir.path()), [""; 0]);
	}

	#[test]
	fn no_file_is_ever_overwritten() {
		let dir = tempfile::tempdir().unwrap();
		let make = |ending| create(dir.path(), "vita_20261226_120000", ending).unwrap().0;
		assert!(make(".mp4").ends_with("vita_20261226_120000.mp4"));
		assert!(make(".mp4").ends_with("vita_20261226_120000_2.mp4"));
		assert!(make(".mp4").ends_with("vita_20261226_120000_3.mp4"));
		assert!(make(".png").ends_with("vita_20261226_120000.png"));

		let taken = [Names::reserve(dir.path()).unwrap(), Names::reserve(dir.path()).unwrap()];
		assert_ne!(taken[0].base, taken[1].base);
		assert!(Names::reserve(&dir.path().join("vita_20261226_120000.png")).is_err());
	}

	#[test]
	fn a_photo_is_a_png_of_the_picture() {
		let dir = tempfile::tempdir().unwrap();
		let red = frame(Layout::Light, [76, 85, 255]);
		let paths = [photo(&red, dir.path()).unwrap(), photo(&red, dir.path()).unwrap()];
		assert_ne!(paths[0], paths[1]);
		let decoder = png::Decoder::new(io::BufReader::new(File::open(&paths[0]).unwrap()));
		let mut reader = decoder.read_info().unwrap();
		let mut rgb = vec![0; reader.output_buffer_size().unwrap()];
		let info = reader.next_frame(&mut rgb).unwrap();
		assert_eq!(
			(info.width, info.height, info.color_type),
			(960, 544, png::ColorType::Rgb)
		);
		assert!(rgb[0] > 250 && rgb[1] < 5 && rgb[2] < 5, "{:?}", &rgb[..3]);
	}

	#[test]
	fn a_picture_that_comes_early_or_late_takes_the_next_slot() {
		// 59.94 pictures a second with 5 ms of jitter: one is shown twice every 1000, and none is lost.
		let (mut last, mut twice) = (0, 0);
		for n in 1..6_000u32 {
			let jitter = f64::from(n * 7_919 % 11) / 11. * 0.6 - 0.3;
			let place = slot(f64::from(n) * 60. / 59.94 + jitter, last);
			assert!(place > last, "picture {n} was lost");
			twice += place - last - 1;
			last = place;
		}
		assert!((5..=7).contains(&twice), "{twice}");
		assert_eq!(slot(302.2, 100), 302);
		assert_eq!(slot(99.9, 100), 100);
	}

	#[test]
	fn the_light_form_gets_its_missing_colour_rows() {
		let mut light = frame(Layout::Light, [1, 100, 200]);
		let rows = 960 * 544;
		light.data[rows + 960..rows + 1920].fill(180);
		let mut out = Vec::new();
		nv12(&light, &mut out);
		assert_eq!(out.len(), Layout::Nv12.bytes(960, 544));
		assert_eq!(out[..rows], light.data[..rows]);
		let u: Vec<u8> = (0..6).map(|row| out[rows + row * 960]).collect();
		assert_eq!(u, [100, 120, 160, 160, 120, 100]);
	}

	#[test]
	fn lost_sound_becomes_silence_and_too_much_is_dropped() {
		let dir = tempfile::tempdir().unwrap();
		let path = dir.path().join("a.wav");
		let mut wav = Wav::new(File::create_new(&path).unwrap()).unwrap();
		let block = [7; 960]; // 10 ms
		wav.add(&[], 1_000_000).unwrap();
		assert_eq!(wav.frames, 0);
		wav.add(&block, 480).unwrap();
		wav.add(&block, 480 + SLACK).unwrap();
		assert_eq!(wav.frames, 960);
		wav.add(&block, 48_000).unwrap();
		assert_eq!(wav.frames, 48_000);
		wav.add(&block, 48_480 - SLACK).unwrap();
		assert_eq!(wav.frames, 48_480);
		wav.add(&[7; 48_000], 54_480).unwrap();
		assert_eq!(wav.frames, 54_480);
		wav.write_size().unwrap();
		let bytes = fs::read(&path).unwrap();
		assert_eq!(bytes.len(), 44 + 54_480 * 4);
		assert_eq!(bytes[40..44], (54_480u32 * 4).to_le_bytes());
		assert_eq!(bytes[44 + 960 * 4..][..4], [0; 4]);
		assert_eq!(bytes[bytes.len() - 4..], [7, 0, 7, 0]);
	}
}
