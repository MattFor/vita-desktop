//! The console's sound, from its USB microphone to the speakers of this computer.
//!
//! The drift rule (some 25 ms ahead, at most 0.4 % faster or slower) follows vita-pc (MIT, Marcello Massardo).

use std::{
	sync::{
		Arc,
		atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering::*},
	},
	time::{Duration, Instant},
};

use cpal::{
	BufferSize, ErrorKind, Stream, StreamConfig,
	traits::{DeviceTrait, HostTrait, StreamTrait},
};

/// Samples a second, for each of the two channels.
pub const RATE: u32 = 48_000;

/// The least sound kept ready to play: 25 ms. With blocks of [`BLOCK`] it is 40 ms.
const AHEAD: usize = RATE as usize / 40;
/// Sound handed over at once: 11 ms. The system holds two such blocks, so a thread that wakes up later than that loses
/// sound; with half of it, a busy computer crackles.
const BLOCK: u32 = 512;
/// How much faster or slower than the console the speakers may play: too little to hear.
const BEND: f64 = 0.004;
/// An open device that gives nothing for this long is dead, whatever the system says.
const SILENT: Duration = Duration::from_secs(5);

/// Why there is no sound.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AudioError {
	/// The system lists no sound device of a console.
	#[error("no sound device of a console")]
	Missing,
	/// The system refuses this user or this app.
	#[error("no permission to open the console's sound")]
	Denied,
	/// Another program uses the console's sound.
	#[error("another program uses the console's sound")]
	Busy,
	/// This computer has nothing to play the sound on.
	#[error("no speakers")]
	NoOutput,
	/// Anything else, in the system's words.
	#[error("{0}")]
	Other(String),
}

/// Sound on its way from one thread to one other. Neither of them ever waits.
struct Ring {
	frames: Box<[AtomicU32]>,
	written: AtomicUsize,
	read: AtomicUsize,
}

impl Ring {
	/// `len` is a power of two.
	fn new(len: usize) -> Self {
		debug_assert!(len.is_power_of_two());
		Self {
			frames: (0..len).map(|_| AtomicU32::new(0)).collect(),
			written: 0.into(),
			read: 0.into(),
		}
	}

	fn len(&self) -> usize {
		self.written.load(Acquire).wrapping_sub(self.read.load(Acquire))
	}

	/// For the writing thread. A full ring drops the frame.
	fn push(&self, [left, right]: [i16; 2]) {
		let at = self.written.load(Relaxed);
		if at.wrapping_sub(self.read.load(Acquire)) < self.frames.len() {
			let both = u32::from(left as u16) << 16 | u32::from(right as u16);
			self.frames[at % self.frames.len()].store(both, Relaxed);
			self.written.store(at.wrapping_add(1), Release);
		}
	}

	/// For the reading thread.
	fn pop(&self) -> Option<[i16; 2]> {
		let at = self.read.load(Relaxed);
		if at == self.written.load(Acquire) {
			return None;
		}
		let both = self.frames[at % self.frames.len()].load(Relaxed);
		self.read.store(at.wrapping_add(1), Release);
		Some([(both >> 16) as i16, both as i16])
	}

	/// For the reading thread: drop all but the newest `keep` frames.
	fn trim(&self, keep: usize) {
		let written = self.written.load(Acquire);
		if written.wrapping_sub(self.read.load(Relaxed)) > keep {
			self.read.store(written.wrapping_sub(keep), Release);
		}
	}
}

/// A copy of the console's sound for a recording. It outlives each [`Player`], and volume and mute do not touch it.
#[derive(Clone)]
pub struct Tap(Arc<TapState>);

struct TapState {
	ring: Ring,
	on: AtomicBool,
}

impl Default for Tap {
	fn default() -> Self {
		Self::new()
	}
}

impl Tap {
	/// A tap that is off.
	pub fn new() -> Self {
		// 5.4 s: longer than a disk or an encoder holds up a recording.
		Self(Arc::new(TapState {
			ring: Ring::new(1 << 18),
			on: false.into(),
		}))
	}

	/// Start to collect, from now.
	pub fn start(&self) {
		self.0.ring.trim(0);
		self.0.on.store(true, Release);
	}

	/// Stop to collect.
	pub fn stop(&self) {
		self.0.on.store(false, Release);
	}

	/// Add what was heard since the last call to `out`: left, right, left, right.
	pub fn take(&self, out: &mut Vec<i16>) {
		while let Some(frame) = self.0.ring.pop() {
			out.extend(frame);
		}
	}

	/// The input side: one block of the console's sound.
	pub(crate) fn hear(&self, frame: [i16; 2]) {
		if self.0.on.load(Acquire) {
			self.0.ring.push(frame);
		}
	}
}

/// What the two callbacks and the app share.
struct Shared {
	ring: Ring,
	volume: AtomicU32,
	muted: AtomicBool,
	dead: AtomicBool,
	/// The largest block that the console's side delivered at once.
	block: AtomicUsize,
	opened: Instant,
	/// Milliseconds after `opened` at which the last block came.
	heard: AtomicU64,
}

impl Shared {
	fn new() -> Self {
		Self {
			// 680 ms: more than the 200 ms at which `Speaker` gives up on what is queued.
			ring: Ring::new(1 << 15),
			volume: 1f32.to_bits().into(),
			muted: false.into(),
			dead: false.into(),
			block: 0.into(),
			opened: Instant::now(),
			heard: 0.into(),
		}
	}

	fn gain(&self) -> f32 {
		if self.muted.load(Relaxed) {
			0.
		} else {
			f32::from_bits(self.volume.load(Relaxed))
		}
	}
}

/// The output side: plays the ring a little faster or slower, so that it always holds the same amount. The clocks of
/// the console and of this computer are never quite the same.
struct Speaker {
	shared: Arc<Shared>,
	/// Frames of the console for each frame of the speakers.
	step: f64,
	/// Frames that the ring should hold.
	ahead: usize,
	/// Frames that it does hold, smoothed.
	depth: f64,
	/// Waiting until the ring holds enough.
	dry: bool,
	/// The two frames around the place that plays now, and that place between them.
	around: [[f32; 2]; 2],
	at: f64,
}

impl Speaker {
	fn new(shared: Arc<Shared>, rate: u32) -> Self {
		let step = f64::from(RATE) / f64::from(rate);
		Self {
			shared,
			step,
			ahead: AHEAD,
			depth: 0.,
			dry: true,
			around: [[0.; 2]; 2],
			at: 0.,
		}
	}

	fn play(&mut self, out: &mut [f32], channels: usize) {
		out.fill(0.);
		let ring = &self.shared.ring;
		let gain = self.shared.gain();
		let need = (out.len() as f64 / channels as f64 * self.step) as usize;
		// Large blocks need more in reserve than 25 ms, and a quarter on top for the largest drift.
		let blocks = need + 2 * self.shared.block.load(Relaxed);
		self.ahead = self.ahead.max(blocks * 5 / 4).min(ring.frames.len() / 4);
		let mut queued = ring.len();
		// This computer was asleep or busy.
		if queued > 8 * AHEAD {
			ring.trim(self.ahead);
			queued = self.ahead;
			self.depth = queued as f64;
		}
		if self.dry {
			if queued < self.ahead {
				return;
			}
			self.dry = false;
			self.depth = queued as f64;
		}
		self.depth += (queued as f64 - self.depth) * 0.02;
		let ahead = self.ahead as f64;
		let speed = self.step * (1. + ((self.depth - ahead) / ahead * BEND).clamp(-BEND, BEND));
		for frame in out.chunks_exact_mut(channels) {
			self.at += speed;
			while self.at >= 1. {
				let Some(next) = ring.pop() else {
					self.dry = true;
					self.around = [[0.; 2]; 2];
					self.at = 0.;
					return;
				};
				self.around = [self.around[1], next.map(|sample| f32::from(sample) / 32_768.)];
				self.at -= 1.;
			}
			let [from, to] = self.around;
			let [left, right] = [0, 1].map(|side| (from[side] + (to[side] - from[side]) * self.at as f32) * gain);
			match frame {
				[one] => *one = (left + right) / 2.,
				[first, second, ..] => (*first, *second) = (left, right),
				[] => {}
			}
		}
	}
}

/// The console's sound, playing.
pub struct Player {
	shared: Arc<Shared>,
	// Dropping these stops them.
	_input: Stream,
	_output: Stream,
}

impl Player {
	/// Find the console's sound device and play it on the default speakers, at full volume. Can take some 100 ms, and on
	/// macOS up to a minute while the permission question is open.
	pub fn open(tap: &Tap) -> Result<Self, AudioError> {
		#[cfg(target_os = "macos")]
		if !crate::capture::microphone_allowed() {
			return Err(AudioError::Denied);
		}
		let host = cpal::default_host();
		let input = console(&host).ok_or(AudioError::Missing)?;
		let output = host.default_output_device().ok_or(AudioError::NoOutput)?;
		Self::connect(&input, &output, tap)
	}

	fn connect(input: &cpal::Device, output: &cpal::Device, tap: &Tap) -> Result<Self, AudioError> {
		let shared = Arc::new(Shared::new());
		let heard = {
			let (shared, tap) = (shared.clone(), tap.clone());
			move |block: &[f32], _: &_| {
				shared.block.fetch_max(block.len() / 2, Relaxed);
				shared.heard.store(shared.opened.elapsed().as_millis() as u64, Relaxed);
				for frame in block.as_chunks::<2>().0 {
					// A cast from a float to an integer stops at the limits.
					let frame = frame.map(|sample| (sample * 32_768.).round() as i16);
					shared.ring.push(frame);
					tap.hear(frame);
				}
			}
		};
		let input = small_blocks(2, RATE, |config| {
			input.build_input_stream(config, heard.clone(), failed(&shared), None)
		})
		.map_err(no_input)?;

		let (channels, rate) = speakers(output).map_err(no_output)?;
		let output = small_blocks(channels, rate, |config| {
			let mut speaker = Speaker::new(shared.clone(), rate);
			let play = move |block: &mut [f32], _: &_| speaker.play(block, usize::from(channels));
			output.build_output_stream(config, play, failed(&shared), None)
		})
		.map_err(no_output)?;
		input.play().map_err(no_input)?;
		output.play().map_err(no_output)?;
		Ok(Self {
			shared,
			_input: input,
			_output: output,
		})
	}

	/// From 0 to 1.
	pub fn set_volume(&self, volume: f32) {
		self.shared.volume.store(volume.clamp(0., 1.).to_bits(), Relaxed);
	}

	/// Silence, without a change of the volume.
	pub fn set_muted(&self, muted: bool) {
		self.shared.muted.store(muted, Relaxed);
	}

	/// False when a device went away or fell silent: drop this and open a new one.
	pub fn alive(&self) -> bool {
		let heard = Duration::from_millis(self.shared.heard.load(Relaxed));
		!self.shared.dead.load(Relaxed) && self.shared.opened.elapsed().saturating_sub(heard) < SILENT
	}
}

/// The console's sound device. Never the default microphone: that one is the user's own.
#[cfg(target_os = "linux")]
fn console(host: &cpal::Host) -> Option<cpal::Device> {
	let card = card(std::path::Path::new("/proc/asound"))?;
	host.device_by_id(&cpal::DeviceId::new(host.id(), format!("plughw:CARD={card},DEV=0")))
}

/// The number of the ALSA card with the console's USB ids.
#[cfg(target_os = "linux")]
fn card(cards: &std::path::Path) -> Option<u32> {
	std::fs::read_dir(cards).ok()?.flatten().find_map(|entry| {
		let number = entry.file_name().to_str()?.strip_prefix("card")?.parse().ok()?;
		let ids = std::fs::read_to_string(entry.path().join("usbid")).ok()?;
		(ids.trim() == "054c:1337").then_some(number)
	})
}

/// The console's sound device. Never the default microphone: that one is the user's own. cpal does not give the USB
/// ids here, but the name of the plugin is part of the device's name.
#[cfg(not(target_os = "linux"))]
fn console(host: &cpal::Host) -> Option<cpal::Device> {
	host.input_devices()
		.ok()?
		.find(|device| device.description().is_ok_and(|text| is_console(text.name())))
}

#[cfg(any(not(target_os = "linux"), test))]
fn is_console(name: &str) -> bool {
	name.to_ascii_lowercase().contains("vitastream")
}

/// Channels and rate for the speakers: 48 kHz where they offer it, because it needs no conversion.
fn speakers(output: &cpal::Device) -> Result<(u16, u32), cpal::Error> {
	let usual = output.default_output_config()?;
	let same = |range: &cpal::SupportedStreamConfigRange| {
		range.channels() == usual.channels() && (range.min_sample_rate()..=range.max_sample_rate()).contains(&RATE)
	};
	let exact = output.supported_output_configs()?.any(|range| same(&range));
	Ok((usual.channels(), if exact { RATE } else { usual.sample_rate() }))
}

/// Open a stream with blocks of [`BLOCK`], or with the system's own size when it refuses them.
fn small_blocks(
	channels: u16,
	sample_rate: u32,
	open: impl Fn(StreamConfig) -> Result<Stream, cpal::Error>,
) -> Result<Stream, cpal::Error> {
	let config = |buffer_size| StreamConfig {
		channels,
		sample_rate,
		buffer_size,
	};
	open(config(BufferSize::Fixed(BLOCK))).or_else(|_| open(config(BufferSize::Default)))
}

fn failed(shared: &Arc<Shared>) -> impl FnMut(cpal::Error) + Send + 'static {
	let shared = shared.clone();
	move |error| {
		if !matches!(
			error.kind(),
			ErrorKind::Xrun | ErrorKind::DeviceChanged | ErrorKind::RealtimeDenied
		) {
			shared.dead.store(true, Relaxed);
		}
	}
}

fn no_input(error: cpal::Error) -> AudioError {
	match error.kind() {
		ErrorKind::PermissionDenied => AudioError::Denied,
		ErrorKind::DeviceBusy => AudioError::Busy,
		ErrorKind::DeviceNotAvailable => AudioError::Missing,
		// E_ACCESSDENIED, which cpal does not translate: the microphone setting of Windows is off.
		_ if error.to_string().contains("os error -2147024891") => AudioError::Denied,
		_ => AudioError::Other(error.to_string()),
	}
}

fn no_output(error: cpal::Error) -> AudioError {
	match error.kind() {
		ErrorKind::DeviceNotAvailable | ErrorKind::HostUnavailable => AudioError::NoOutput,
		_ => AudioError::Other(error.to_string()),
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn the_ring_keeps_order_and_drops_what_does_not_fit() {
		let ring = Ring::new(8);
		assert_eq!(ring.pop(), None);
		for round in 0..5i16 {
			for n in 0..10 {
				ring.push([round * 10 + n, -n]);
			}
			assert_eq!(ring.len(), 8);
			for n in 0..8 {
				assert_eq!(ring.pop(), Some([round * 10 + n, -n]));
			}
			assert_eq!(ring.pop(), None);
		}
		for n in 0..6 {
			ring.push([n, i16::MIN]);
		}
		ring.trim(2);
		assert_eq!(
			[ring.pop(), ring.pop(), ring.pop()],
			[Some([4, i16::MIN]), Some([5, i16::MIN]), None]
		);
	}

	#[test]
	fn the_ring_carries_sound_between_two_threads() {
		let ring = Ring::new(64);
		std::thread::scope(|scope| {
			scope.spawn(|| {
				for n in 0..20_000u32 {
					while ring.len() == 64 {
						std::thread::yield_now();
					}
					ring.push([n as i16, (n >> 8) as i16]);
				}
			});
			for n in 0..20_000u32 {
				let frame = std::iter::repeat_with(|| ring.pop().or_else(|| (std::thread::yield_now(), None).1));
				assert_eq!(frame.flatten().next(), Some([n as i16, (n >> 8) as i16]));
			}
		});
	}

	/// One device calling back with blocks of `block` frames at `rate`, by a clock that starts at `next` seconds.
	struct Clock {
		next: f64,
		block: usize,
		rate: f64,
	}

	/// Play a 440 Hz tone for `seconds` of simulated time. `gap` is a time in which the console sends nothing. Gives
	/// the output, the times at which the ring ran dry, and the largest and smallest amount queued in the last half.
	fn simulate(
		seconds: f64,
		mut input: Clock,
		mut output: Clock,
		gap: std::ops::Range<f64>,
	) -> (Vec<f32>, Vec<f64>, [usize; 2]) {
		let shared = Arc::new(Shared::new());
		let mut speaker = Speaker::new(shared.clone(), output.rate.round() as u32);
		let (mut sent, mut heard, mut dry) = (0u64, Vec::new(), Vec::new());
		let mut queued = [usize::MAX, 0];
		let mut block = vec![0.; output.block * 2];
		while input.next < seconds {
			if input.next <= output.next {
				if !gap.contains(&input.next) {
					shared.block.fetch_max(input.block, Relaxed);
					for _ in 0..input.block {
						let angle = sent as f64 * 440. / f64::from(RATE) * std::f64::consts::TAU;
						shared.ring.push([(angle.sin() * 20_000.) as i16; 2]);
						sent += 1;
					}
				}
				input.next += input.block as f64 / input.rate;
			} else {
				let was = speaker.dry;
				speaker.play(&mut block, 2);
				if speaker.dry && !was {
					dry.push(output.next);
				}
				if output.next > seconds / 2. {
					queued = [queued[0].min(shared.ring.len()), queued[1].max(shared.ring.len())];
				}
				heard.extend(block.iter().step_by(2));
				output.next += output.block as f64 / output.rate;
			}
		}
		(heard, dry, queued)
	}

	const NO_GAP: std::ops::Range<f64> = 0. ..0.;

	#[test]
	fn different_clocks_never_run_dry_and_never_pile_up() {
		// Real clocks differ by about 0.01 %; USB allows 0.05 %.
		for drift in [-0.0005, 0., 0.0005] {
			for (block, speakers) in [(256, 256), (512, 512), (256, 1024), (1024, 256), (48, 2048)] {
				let input = Clock {
					next: 0.,
					block,
					rate: f64::from(RATE) * (1. + drift),
				};
				let output = Clock {
					next: 0.003,
					block: speakers,
					rate: f64::from(RATE),
				};
				let (heard, dry, [least, most]) = simulate(40., input, output, NO_GAP);
				let what = format!("drift {drift}, blocks {block} and {speakers}: {least} to {most} queued");
				assert!(dry.is_empty(), "{what}");
				assert!(most < 5 * AHEAD, "{what}");
				// A lost or repeated sample is a jump that a 440 Hz tone never makes.
				let steepest = heard
					.windows(2)
					.skip(RATE as usize)
					.map(|w| (w[1] - w[0]).abs())
					.fold(0., f32::max);
				assert!(steepest < 0.04, "{what}: a step of {steepest}");
			}
		}
	}

	#[test]
	fn the_sound_stays_close_behind() {
		for (block, ms) in [(256, 25), (BLOCK as usize, 40)] {
			let input = Clock {
				next: 0.,
				block,
				rate: f64::from(RATE) * 1.0002,
			};
			let output = Clock {
				next: 0.003,
				block,
				rate: 48_000.,
			};
			let (_, _, [least, most]) = simulate(40., input, output, NO_GAP);
			let ahead = ms * 48;
			assert!(least > ahead / 3 && most < ahead * 3 / 2, "{block}: {least} to {most}");
		}
	}

	#[test]
	fn a_pause_of_the_console_costs_one_restart() {
		let input = Clock {
			next: 0.,
			block: 256,
			rate: f64::from(RATE),
		};
		let output = Clock {
			next: 0.003,
			block: 256,
			rate: f64::from(RATE),
		};
		let (heard, dry, _) = simulate(20., input, output, 5. ..8.);
		assert_eq!(dry.len(), 1);
		assert!((5. ..5.1).contains(&dry[0]), "{dry:?}");
		let second = |from: f64| &heard[(from * 48_000.) as usize..][..4_800];
		assert!(second(6.).iter().all(|&sample| sample == 0.));
		assert!(second(8.5).iter().any(|&sample| sample > 0.5));
	}

	#[test]
	fn speakers_at_44100_hear_the_same_tone() {
		let input = Clock {
			next: 0.,
			block: 256,
			rate: f64::from(RATE),
		};
		let (heard, dry, _) = simulate(
			12.,
			input,
			Clock {
				next: 0.003,
				block: 256,
				rate: 44_100.,
			},
			NO_GAP,
		);
		assert!(dry.is_empty());
		let last = &heard[heard.len() - 441_000..];
		let rises = last.windows(2).filter(|w| w[0] < 0. && w[1] >= 0.).count();
		assert!((4_390..=4_410).contains(&rises), "{rises} periods in 10 s");
	}

	#[test]
	fn a_queue_of_a_busy_computer_is_dropped() {
		let shared = Arc::new(Shared::new());
		let mut speaker = Speaker::new(shared.clone(), RATE);
		for _ in 0..9 * AHEAD {
			shared.ring.push([1, 1]);
		}
		speaker.play(&mut [0.; 512], 2);
		assert!(shared.ring.len() < AHEAD, "{}", shared.ring.len());
	}

	#[test]
	fn volume_and_mute_act_on_the_speakers_and_not_on_the_tap() {
		let (shared, tap) = (Arc::new(Shared::new()), Tap::new());
		let mut speaker = Speaker::new(shared.clone(), RATE);
		let mut play = |volume: f32, muted: bool, channels: usize| {
			shared.volume.store(volume.to_bits(), Relaxed);
			shared.muted.store(muted, Relaxed);
			for _ in 0..2 * AHEAD {
				shared.ring.push([16_384, -8_192]);
				tap.hear([16_384, -8_192]);
			}
			let mut block = vec![9.; 256 * channels];
			speaker.play(&mut block, channels);
			block[block.len() - channels..].to_vec()
		};
		tap.start();
		assert_eq!(play(1., false, 2), [0.5, -0.25]);
		assert_eq!(play(0.5, false, 2), [0.25, -0.125]);
		assert_eq!(play(0.5, true, 2), [0., 0.]);
		tap.stop();
		assert_eq!(play(1., false, 1), [0.125]);
		assert_eq!(play(1., false, 6), [0.5, -0.25, 0., 0., 0., 0.]);
		let mut heard = vec![7];
		tap.take(&mut heard);
		assert_eq!(heard.len(), 1 + 3 * 2 * AHEAD * 2);
		assert_eq!(heard[..3], [7, 16_384, -8_192]);
		tap.start();
		tap.take(&mut heard);
		assert_eq!(heard.len(), 1 + 3 * 2 * AHEAD * 2);
	}

	/// `modprobe snd-aloop`, play something into `VITA_SOUND_IN`'s other end, and run with `--ignored`. Both variables
	/// are ALSA names, such as `plughw:CARD=Loopback,DEV=1`.
	#[cfg(target_os = "linux")]
	#[test]
	#[ignore = "needs the kernel's virtual sound card, snd-aloop"]
	fn a_virtual_sound_card_plays() {
		let (Ok(input), Ok(output)) = (std::env::var("VITA_SOUND_IN"), std::env::var("VITA_SOUND_OUT")) else {
			return;
		};
		let host = cpal::default_host();
		let device = |name: &str| host.device_by_id(&cpal::DeviceId::new(host.id(), name)).unwrap();
		let tap = Tap::new();
		let player = Player::connect(&device(&input), &device(&output), &tap).unwrap();
		std::thread::sleep(Duration::from_secs(1));
		tap.start();
		let (mut least, mut most) = (usize::MAX, 0);
		let start = Instant::now();
		let mut heard = Vec::new();
		while start.elapsed() < Duration::from_secs(20) {
			std::thread::sleep(Duration::from_millis(5));
			tap.take(&mut heard);
			let queued = player.shared.ring.len();
			(least, most) = (least.min(queued), most.max(queued));
		}
		let rate = heard.len() as f64 / 2. / start.elapsed().as_secs_f64();
		let loud = heard.iter().filter(|s| s.unsigned_abs() > 1_000).count() as f64 / heard.len() as f64;
		eprintln!(
			"{rate:.0} frames a second, {least} to {most} queued, {:.0} % loud",
			loud * 100.
		);
		assert!(player.alive());
		assert!((47_500. ..48_500.).contains(&rate));
		assert!(most < 8 * AHEAD);
	}

	#[test]
	fn only_the_plugin_is_the_consoles_sound() {
		assert!(is_console("Line (vitastream)"));
		assert!(is_console("vitastream"));
		assert!(!is_console("Microphone (Realtek(R) Audio)"));
	}

	#[cfg(target_os = "linux")]
	#[test]
	fn the_card_is_found_by_its_usb_ids() {
		let cards = tempfile::tempdir().unwrap();
		// Card 0 is the computer's own and has no `usbid`.
		for (name, ids) in [
			("card0", None),
			("card1", Some("0d8c:0014\n")),
			("seq", None),
			("card12", Some("054c:1337\n")),
		] {
			let card = cards.path().join(name);
			std::fs::create_dir(&card).unwrap();
			if let Some(ids) = ids {
				std::fs::write(card.join("usbid"), ids).unwrap();
			}
		}
		assert_eq!(card(cards.path()), Some(12));
		std::fs::remove_dir_all(cards.path().join("card12")).unwrap();
		assert_eq!(card(cards.path()), None);
	}
}
