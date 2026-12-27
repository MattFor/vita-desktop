//! What is wrong between this computer and the console, as one problem with one next step. Nothing here waits or looks
//! at a device: the app puts facts in and passes the time.

pub mod usb;

use std::net::Ipv4Addr;
use std::time::{Duration, Instant};

use vita_link::{Info, Link};

use crate::capture::CaptureError;
use usb::Usb;

/// After the camera opened, this long without a first picture is a problem.
pub const FIRST_PICTURE: Duration = Duration::from_secs(12);
/// This long without a new picture means that it stopped.
pub const STOPPED: Duration = Duration::from_secs(4);
/// `usb video` has this long to bring the camera.
const VIDEO_START: Duration = Duration::from_secs(25);

/// VitaCompanion got three requests in this time, and an answer takes a moment.
const ANSWER: Duration = Duration::from_secs(5);
/// VitaCompanion comes to the port of the video plugin 15 s after the home screen, and the camera can be there before.
const ATTACH: Duration = Duration::from_secs(30);

/// The camera.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Camera {
	/// Not wanted, or not tried yet.
	#[default]
	Closed,
	/// Wanted since then, and no picture came yet.
	Waiting(Instant),
	/// The last picture came then.
	Playing(Instant),
	/// It cannot be opened.
	Failed(CaptureError),
}

/// VitaCompanion.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Port {
	/// Not tried yet, or nothing to connect to.
	#[default]
	Unknown,
	/// It answers.
	Ready(Info),
	/// This user may not open the port.
	Denied(String),
	/// Another program uses it.
	Busy,
	/// The port opens, and nothing answers.
	Silent,
	/// Anything else, in words.
	Failed(String),
}

/// The connection over Wi-Fi that the user chose in the window.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Wifi {
	/// The console on USB is the one.
	#[default]
	Off,
	/// This address is in use, or tried.
	On(Ipv4Addr),
	/// Nothing answers there any more. The reason, if it is another one than silence.
	Gone(Ipv4Addr, Option<String>),
}

/// What became of `usb video`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum VideoStart {
	/// Not asked for.
	#[default]
	No,
	/// The user wants it, and the console was not told yet.
	Wanted,
	/// Asked for at that time.
	Asked(Instant),
	/// The console refused.
	Refused,
}

/// The sound.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Sound {
	/// Not wanted, or not tried yet.
	#[default]
	Closed,
	/// It plays.
	Playing,
	/// The console's microphone is not there or gives nothing, or this app may not use it.
	Missing,
	/// Anything else, in words.
	Failed(String),
}

/// Everything the app knows.
#[derive(Debug, Clone, Default)]
pub struct Facts {
	/// The console on USB.
	pub usb: Option<Usb>,
	/// The camera.
	pub camera: Camera,
	/// VitaCompanion.
	pub port: Port,
	/// When the console came or its port changed.
	pub since: Option<Instant>,
	/// How it is to be reached.
	pub wifi: Wifi,
	/// The start of the video plugin.
	pub video: VideoStart,
	/// The sound.
	pub sound: Sound,
	/// Whether ffmpeg is installed; `None` is not known yet.
	pub ffmpeg: Option<bool>,
	/// A picture came since the console was last seen gone.
	pub played: bool,
}

/// What is wrong. [`crate::text::problem`] has the words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
	/// Nothing on USB.
	NoConsole,
	/// Pictures came and stopped, or the console went away while it played.
	Stopped,
	/// Content Manager's USB mode.
	StockUsb,
	/// VitaCompanion's own USB device: no video plugin.
	CompanionOnly,
	/// `usb video` failed, or brought nothing.
	VideoRefused,
	/// The video plugin offers no serial port.
	NoSerial,
	/// VitaCompanion does not answer yet, as after each start of the console.
	Awaited,
	/// VitaCompanion does not answer; whether the picture works all the same.
	Silent {
		/// The video plugin runs.
		video: bool,
	},
	/// VitaCompanion lacks a command.
	TooOld {
		/// Its version.
		version: String,
		/// What does not work without the command.
		feature: &'static str,
	},
	/// This user may not open the port.
	PortDenied(String),
	/// This user may not open the camera.
	CameraDenied,
	/// Another program shows the picture.
	CameraBusy,
	/// The camera fails in another way.
	CameraFailed(String),
	/// The camera is open and gives nothing.
	NoPicture,
	/// Another program uses the port.
	PortBusy,
	/// The port fails in another way.
	PortFailed(String),
	/// No sound device of the console, or one that gives nothing.
	SoundMissing,
	/// The sound fails in another way.
	SoundFailed(String),
	/// Recording is not possible.
	NoFfmpeg,
	/// Connected over Wi-Fi only.
	NetworkOnly,
	/// This address on Wi-Fi is tried.
	Connecting(Ipv4Addr),
	/// Nothing answers at this address on Wi-Fi. The reason, if it is another one than silence.
	NoAnswer(Ipv4Addr, Option<String>),
}

impl Problem {
	/// Whether something is broken. The rest is how things are, and what could be done next.
	pub fn is_fault(&self) -> bool {
		!matches!(
			self,
			Self::NoConsole
				| Self::StockUsb
				| Self::CompanionOnly
				| Self::NoSerial
				| Self::NetworkOnly
				| Self::Awaited
				| Self::Connecting(_)
		)
	}
}

/// One line of the list on the Set-up tab, in the order in which they are found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Check {
	/// A console is connected.
	Console,
	/// VitaCompanion's USB mode is on.
	UsbMode,
	/// The picture arrives.
	Picture,
	/// VitaCompanion answers.
	Companion,
	/// The video plugin runs.
	Video,
	/// VitaCompanion is new enough.
	Version,
	/// The sound arrives.
	Sound,
	/// ffmpeg is there.
	Recording,
}

/// The result of a [`Check`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
	/// Fine.
	Good,
	/// Not known, because something before it is missing or it is still being tried.
	Open,
	/// Not fine.
	Bad(Problem),
}

use Status::{Bad, Good, Open};

/// The commands the app uses, and what does not work without them.
const NEEDED: [(&str, &str); 8] = [
	("press", crate::text::FEATURE_BUTTONS),
	("release", crate::text::FEATURE_BUTTONS),
	("usb", crate::text::FEATURE_VIDEO),
	("panel", crate::text::FEATURE_PANEL),
	("launch", crate::text::FEATURE_APPS),
	("promote", crate::text::FEATURE_INSTALL),
	("uninstall", crate::text::FEATURE_REMOVE),
	("screenshot", crate::text::FEATURE_SCREENSHOT),
];

impl Facts {
	/// Every check, in order.
	pub fn checks(&self, now: Instant) -> [(Check, Status); 8] {
		[
			(Check::Console, self.console(now)),
			(Check::UsbMode, self.usb_mode()),
			(Check::Picture, self.picture(now)),
			(Check::Companion, self.companion(now)),
			(Check::Video, self.video(now)),
			(Check::Version, self.version()),
			(Check::Sound, self.sound()),
			(Check::Recording, self.recording()),
		]
	}

	/// What to tell the user first. A missing ffmpeg waits until somebody wants to record.
	pub fn problem(&self, now: Instant) -> Option<Problem> {
		self.checks(now)
			.into_iter()
			.filter(|(check, _)| *check != Check::Recording)
			.find_map(|(_, status)| match status {
				Bad(problem) => Some(problem),
				_ => None,
			})
	}

	/// Whether time alone can change the answer.
	pub fn waits(&self, now: Instant) -> bool {
		matches!(self.camera, Camera::Waiting(_) | Camera::Playing(_))
			|| matches!(self.video, VideoStart::Asked(_))
			|| self.port == Port::Unknown && self.usb.is_some_and(Usb::has_port) && self.waited(now) < ATTACH
	}

	/// How long VitaCompanion had to answer. One try to connect can take 25 s of it.
	fn waited(&self, now: Instant) -> Duration {
		self.since
			.map_or(Duration::ZERO, |since| now.saturating_duration_since(since))
	}

	/// Whether pictures arrive now.
	pub fn playing(&self, now: Instant) -> bool {
		matches!(self.camera, Camera::Playing(last) if now.saturating_duration_since(last) < STOPPED)
	}

	/// Whether `usb video` is on its way and may still bring the picture.
	pub fn video_starts(&self, now: Instant) -> bool {
		match self.video {
			VideoStart::Wanted => true,
			VideoStart::Asked(at) => now.saturating_duration_since(at) < VIDEO_START,
			VideoStart::No | VideoStart::Refused => false,
		}
	}

	/// VitaCompanion's answers, when it is connected.
	pub fn info(&self) -> Option<&Info> {
		match &self.port {
			Port::Ready(info) => Some(info),
			_ => None,
		}
	}

	fn product(&self) -> Option<u16> {
		self.usb.map(|usb| usb.product)
	}

	fn console(&self, now: Instant) -> Status {
		match (self.usb, self.info()) {
			(Some(_), _) => Good,
			// `usb video` takes the console off USB for a moment.
			_ if self.video_starts(now) => Open,
			(None, Some(info)) if info.link == Link::Net => Bad(Problem::NetworkOnly),
			// The port noticed the console before the list of USB devices did.
			(None, Some(_)) => Open,
			(None, None) if let Some(problem) = self.wifi() => Bad(problem),
			(None, None) if self.played => Bad(Problem::Stopped),
			// Over Wi-Fi there is a reason, and a cable would not help.
			(None, None) => Bad(match &self.port {
				Port::Failed(why) => Problem::PortFailed(why.clone()),
				Port::Busy => Problem::PortBusy,
				_ => Problem::NoConsole,
			}),
		}
	}

	/// What to say about a connection over Wi-Fi that does not work now.
	fn wifi(&self) -> Option<Problem> {
		match &self.wifi {
			Wifi::Off => None,
			Wifi::On(address) => Some(Problem::Connecting(*address)),
			Wifi::Gone(address, why) => Some(Problem::NoAnswer(*address, why.clone())),
		}
	}

	fn usb_mode(&self) -> Status {
		match self.product() {
			None => Open,
			Some(Usb::STOCK) => Bad(Problem::StockUsb),
			// This port is the one of the video plugin, so only an answer through it tells.
			Some(Usb::VIDEO) if self.info().is_none_or(|info| info.link == Link::Net) => Open,
			Some(_) => Good,
		}
	}

	fn picture(&self, now: Instant) -> Status {
		if self.product() != Some(Usb::VIDEO) {
			return Open;
		}
		match &self.camera {
			Camera::Closed => Open,
			Camera::Waiting(since) if now.saturating_duration_since(*since) < FIRST_PICTURE => Open,
			Camera::Waiting(_) | Camera::Failed(CaptureError::Timeout | CaptureError::Gone) => Bad(Problem::NoPicture),
			Camera::Playing(_) if self.playing(now) => Good,
			Camera::Playing(_) => Bad(Problem::Stopped),
			Camera::Failed(CaptureError::Denied) => Bad(Problem::CameraDenied),
			Camera::Failed(CaptureError::Busy) => Bad(Problem::CameraBusy),
			Camera::Failed(CaptureError::Other(why)) => Bad(Problem::CameraFailed(why.clone())),
		}
	}

	fn companion(&self, now: Instant) -> Status {
		if self.info().is_some() {
			return Good;
		}
		if let Some(problem) = self.wifi().filter(|_| self.usb.is_some()) {
			return Bad(problem);
		}
		let video = match self.usb {
			Some(usb) if usb.product == Usb::VIDEO => {
				if !usb.has_serial() {
					// With a serial port missing, a connection that fails is the one over Wi-Fi.
					return Bad(match &self.port {
						Port::Failed(why) => Problem::PortFailed(why.clone()),
						_ => Problem::NoSerial,
					});
				}
				true
			}
			Some(usb) if usb.product == Usb::COMPANION => false,
			_ => return Open,
		};
		match &self.port {
			Port::Unknown if self.waited(now) < ANSWER => Open,
			Port::Unknown if video && self.waited(now) < ATTACH => Bad(Problem::Awaited),
			Port::Unknown | Port::Silent => Bad(Problem::Silent { video }),
			Port::Ready(_) => Open,
			Port::Denied(port) => Bad(Problem::PortDenied(port.clone())),
			Port::Busy => Bad(Problem::PortBusy),
			Port::Failed(why) => Bad(Problem::PortFailed(why.clone())),
		}
	}

	fn video(&self, now: Instant) -> Status {
		match (self.product(), &self.video) {
			(Some(Usb::VIDEO), _) => Good,
			(Some(Usb::COMPANION), _) if self.info().is_none() => Open,
			(Some(Usb::COMPANION), VideoStart::No) => Bad(Problem::CompanionOnly),
			(Some(Usb::COMPANION), _) if self.video_starts(now) => Open,
			(Some(Usb::COMPANION), _) => Bad(Problem::VideoRefused),
			_ => Open,
		}
	}

	fn version(&self) -> Status {
		let Some(info) = self.info() else {
			return Open;
		};
		let lacks = |command: &str| !info.commands.iter().any(|c| c == command);
		match NEEDED.iter().find(|(command, _)| lacks(command)) {
			Some((_, feature)) => Bad(Problem::TooOld {
				version: info.companion.clone(),
				feature,
			}),
			None => Good,
		}
	}

	fn sound(&self) -> Status {
		match &self.sound {
			Sound::Closed => Open,
			Sound::Playing => Good,
			Sound::Missing => Bad(Problem::SoundMissing),
			Sound::Failed(why) => Bad(Problem::SoundFailed(why.clone())),
		}
	}

	fn recording(&self) -> Status {
		match self.ffmpeg {
			None => Open,
			Some(true) => Good,
			Some(false) => Bad(Problem::NoFfmpeg),
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::text;

	const VIDEO: Option<Usb> = Some(Usb::new(Usb::VIDEO, 0x0101));
	const COMPANION: Option<Usb> = Some(Usb::new(Usb::COMPANION, 0x0100));
	const HERE: Ipv4Addr = Ipv4Addr::new(192, 168, 1, 20);

	fn info(link: Link) -> Info {
		Info {
			link,
			address: "/dev/ttyACM0".into(),
			companion: "1.13".into(),
			commands: NEEDED.iter().map(|(command, _)| (*command).to_owned()).collect(),
			partitions: vec!["ux0".into()],
		}
	}

	/// Every row of the table of states: the facts, the problem, and the exact words.
	#[test]
	fn every_state_has_its_text_and_fix() {
		let start = Instant::now();
		let later = |seconds| start + Duration::from_secs(seconds);
		let ready = Port::Ready(info(Link::Usb));
		let mut old = info(Link::Net);
		old.companion = "1.08".into();
		old.commands.retain(|command| command != "panel");
		let failed = |error| Camera::Failed(error);
		let facts = |usb, camera, port| Facts {
			usb,
			camera,
			port,
			..Facts::default()
		};
		let rows = [
			(
				Facts::default(),
				0,
				"No PS Vita found.",
				"Connect the Vita with a USB data cable and turn it on. If it is on and awake, try another cable: some \
				 cables only charge.",
			),
			(
				Facts {
					played: true,
					..Facts::default()
				},
				0,
				"The picture stopped. Waiting for the Vita.",
				"Press the power button on the Vita. The app continues by itself.",
			),
			(
				facts(VIDEO, Camera::Playing(start), ready.clone()),
				4,
				"The picture stopped. Waiting for the Vita.",
				"Press the power button on the Vita. The app continues by itself.",
			),
			(
				facts(Some(Usb::new(Usb::STOCK, 0x0100)), Camera::Closed, Port::Unknown),
				0,
				"The Vita is in its normal USB mode.",
				"VitaCompanion is not installed, or its USB mode is off. If it is installed: in VitaShell, create an \
				 empty file ur0:tai/vitacompanion_usb.txt, then restart the Vita. Else see Set-up.",
			),
			(
				facts(COMPANION, Camera::Closed, ready.clone()),
				0,
				"Connected. The video plugin is not running.",
				"It needs ur0:tai/vitastream.skprx on the Vita.",
			),
			(
				Facts {
					video: VideoStart::Refused,
					..facts(COMPANION, Camera::Closed, ready.clone())
				},
				0,
				"The video plugin did not start.",
				"Copy vitastream.skprx to ur0:tai/, add it under *KERNEL in config.txt, restart the Vita.",
			),
			(
				Facts {
					video: VideoStart::Asked(start),
					..facts(COMPANION, Camera::Closed, ready.clone())
				},
				25,
				"The video plugin did not start.",
				"Copy vitastream.skprx to ur0:tai/, add it under *KERNEL in config.txt, restart the Vita.",
			),
			(
				facts(
					Some(Usb::new(Usb::VIDEO, 0x0100)),
					Camera::Playing(start),
					Port::Unknown,
				),
				0,
				"Picture and sound only. Buttons and files are not available.",
				"In ur0:tai/vitastream.cfg, set serial=on, or update vitastream to 2.5. Restart the Vita.",
			),
			(
				facts(
					Some(Usb::new(Usb::VIDEO, 0x0100)),
					Camera::Playing(start),
					Port::Failed("out of memory".into()),
				),
				0,
				"The connection to VitaCompanion fails: out of memory.",
				"Unplug and connect the Vita, or restart it. The app tries again.",
			),
			(
				facts(None, Camera::Closed, Port::Failed("no answer at 192.0.2.7".into())),
				0,
				"The connection to VitaCompanion fails: no answer at 192.0.2.7.",
				"Unplug and connect the Vita, or restart it. The app tries again.",
			),
			(
				facts(None, Camera::Closed, Port::Busy),
				0,
				"Another program uses the Vita's port.",
				"Close it, or wait. The app tries again.",
			),
			(
				facts(VIDEO, Camera::Playing(start), Port::Silent),
				0,
				"Picture works. VitaCompanion does not answer.",
				"If it is installed: in VitaShell, create an empty file ur0:tai/vitacompanion_usb.txt, then restart the Vita.",
			),
			(
				Facts {
					since: Some(start),
					..facts(VIDEO, Camera::Waiting(start), Port::Unknown)
				},
				5,
				"Waiting for VitaCompanion.",
				"It can take half a minute after a start of the Vita.",
			),
			(
				Facts {
					since: Some(start),
					..facts(COMPANION, Camera::Closed, Port::Unknown)
				},
				5,
				"VitaCompanion does not answer.",
				"Unplug and connect the cable. If that does not help, restart the Vita.",
			),
			(
				facts(COMPANION, Camera::Closed, Port::Silent),
				0,
				"VitaCompanion does not answer.",
				"Unplug and connect the cable. If that does not help, restart the Vita.",
			),
			(
				facts(None, Camera::Closed, Port::Ready(old.clone())),
				0,
				"Connected over Wi-Fi. Files and apps work.",
				"Connect the cable for picture and sound.",
			),
			(
				facts(VIDEO, Camera::Playing(start), Port::Ready(old)),
				0,
				"VitaCompanion 1.08 is too old for darkening the Vita's screen.",
				"Install version 1.13 or later. Restart the Vita.",
			),
			(
				facts(VIDEO, Camera::Playing(start), Port::Denied("/dev/ttyACM0".into())),
				0,
				"No permission to open the Vita's port.",
				if cfg!(target_os = "linux") {
					"Install the udev rule from Set-up, then unplug and connect the Vita."
				} else {
					"Close other programs that use the Vita, then unplug and connect it."
				},
			),
			(
				facts(VIDEO, failed(CaptureError::Denied), ready.clone()),
				0,
				if cfg!(target_os = "macos") {
					"macOS blocks the camera. The Vita's picture arrives as a camera."
				} else if cfg!(windows) {
					"Windows blocks the camera. The Vita's picture arrives as a camera."
				} else {
					"No permission to open the Vita's picture."
				},
				if cfg!(target_os = "macos") {
					"System Settings, Privacy & Security, Camera: allow this app."
				} else if cfg!(windows) {
					"Settings, Privacy & security, Camera: turn on the access for desktop apps."
				} else {
					"Add the user to the video group, then log out and in."
				},
			),
			(
				facts(VIDEO, failed(CaptureError::Busy), ready.clone()),
				0,
				"Another program shows the Vita's picture.",
				"Close it (OBS, a browser, another viewer). The app tries again.",
			),
			(
				facts(VIDEO, failed(CaptureError::Other("bad ioctl".into())), ready.clone()),
				0,
				"The Vita's picture cannot be opened: bad ioctl.",
				"Unplug and connect the Vita. The app tries again.",
			),
			(
				facts(VIDEO, Camera::Waiting(start), ready.clone()),
				12,
				"The Vita sends no picture.",
				"Wake the Vita. If that does not help, restart it.",
			),
			(
				facts(VIDEO, Camera::Playing(start), Port::Busy),
				0,
				"Another program uses the Vita's port.",
				"Close it, or wait. The app tries again.",
			),
			(
				facts(VIDEO, Camera::Playing(start), Port::Failed("bad reply".into())),
				0,
				"The connection to VitaCompanion fails: bad reply.",
				"Unplug and connect the Vita, or restart it. The app tries again.",
			),
			(
				Facts {
					sound: Sound::Missing,
					..facts(VIDEO, Camera::Playing(start), ready.clone())
				},
				0,
				"No sound from the Vita.",
				if cfg!(target_os = "linux") {
					"Unplug and connect the Vita."
				} else {
					"Allow the microphone for this app. Else unplug and connect the Vita."
				},
			),
			(
				Facts {
					sound: Sound::Failed("no output device".into()),
					..facts(VIDEO, Camera::Playing(start), ready.clone())
				},
				0,
				"The sound does not play: no output device.",
				"Check the sound output of this computer. The app tries again.",
			),
			(
				facts(None, Camera::Closed, Port::Ready(info(Link::Net))),
				0,
				"Connected over Wi-Fi. Files and apps work.",
				"Connect the cable for picture and sound.",
			),
			(
				Facts {
					wifi: Wifi::On(HERE),
					played: true,
					..Facts::default()
				},
				0,
				"Connecting to 192.168.1.20.",
				"",
			),
			(
				Facts {
					wifi: Wifi::Gone(HERE, None),
					..Facts::default()
				},
				0,
				"No Vita answers at 192.168.1.20.",
				"Wake the Vita and check that its Wi-Fi is on.",
			),
			(
				Facts {
					wifi: Wifi::Gone(HERE, Some("It is too old.".into())),
					..facts(VIDEO, Camera::Playing(start), Port::Unknown)
				},
				0,
				"It is too old.",
				"",
			),
		];
		for (facts, seconds, what, fix) in rows {
			let problem = facts.problem(later(seconds)).expect(what);
			let words = text::problem(&problem);
			assert_eq!((words.what.as_ref(), words.fix), (what, fix));
		}
	}

	#[test]
	fn no_problem_while_it_plays_or_is_still_trying() {
		let start = Instant::now();
		let ready = Port::Ready(info(Link::Usb));
		let playing = Facts {
			usb: VIDEO,
			camera: Camera::Playing(start),
			port: ready.clone(),
			sound: Sound::Playing,
			ffmpeg: Some(false),
			..Facts::default()
		};
		assert_eq!(playing.problem(start + Duration::from_secs(3)), None);
		assert!(playing.playing(start) && playing.waits(start));
		let missing = playing.checks(start)[7].1.clone();
		assert_eq!(missing, Bad(Problem::NoFfmpeg));
		assert_eq!(text::problem(&Problem::NoFfmpeg).what, "Recording needs ffmpeg.");
		assert_eq!(text::problem(&Problem::NoFfmpeg).fix, "Install ffmpeg, then try again.");

		let waiting = Facts {
			camera: Camera::Waiting(start),
			sound: Sound::Closed,
			..playing.clone()
		};
		assert_eq!(waiting.problem(start + Duration::from_secs(11)), None);
		let starting = Facts {
			usb: COMPANION,
			camera: Camera::Closed,
			video: VideoStart::Asked(start),
			port: ready,
			..Facts::default()
		};
		assert_eq!(starting.problem(start + Duration::from_secs(24)), None);
		// Another tab is open: nobody looks at the picture, so nothing is wrong with it.
		let elsewhere = Facts {
			camera: Camera::Closed,
			..playing
		};
		assert_eq!(elsewhere.problem(start), None);
	}

	#[test]
	fn a_port_that_never_answers_is_told_after_a_moment() {
		let start = Instant::now();
		let mut facts = Facts {
			usb: VIDEO,
			since: Some(start),
			..Facts::default()
		};
		let check = |facts: &Facts, seconds, number: usize| {
			let now = start + Duration::from_secs(seconds);
			(facts.checks(now)[number].1.clone(), facts.waits(now))
		};
		const MODE: usize = 1;
		const LINE: usize = 3;
		assert_eq!(check(&facts, 4, LINE), (Open, true));
		assert_eq!(check(&facts, 5, LINE), (Bad(Problem::Awaited), true));
		assert_eq!(check(&facts, 29, LINE), (Bad(Problem::Awaited), true));
		let silent = |video| Bad(Problem::Silent { video });
		assert_eq!(check(&facts, 30, LINE), (silent(true), false));
		facts.usb = COMPANION;
		assert_eq!(check(&facts, 4, LINE).0, Open);
		assert_eq!(check(&facts, 5, LINE).0, silent(false));
		facts.usb = VIDEO;
		// The port is the one of the video plugin.
		assert_eq!(check(&facts, 5, MODE).0, Open);
		facts.port = Port::Ready(info(Link::Net));
		assert_eq!(check(&facts, 5, MODE).0, Open);
		facts.port = Port::Ready(info(Link::Usb));
		assert_eq!((check(&facts, 5, MODE).0, check(&facts, 5, LINE).0), (Good, Good));
	}

	#[test]
	fn a_state_is_not_a_fault() {
		use Problem as P;
		let states = [
			P::NoConsole,
			P::StockUsb,
			P::CompanionOnly,
			P::NoSerial,
			P::NetworkOnly,
			P::Awaited,
			P::Connecting(HERE),
		];
		assert!(!states.iter().any(P::is_fault));
		let faults = [
			P::Stopped,
			P::VideoRefused,
			P::Silent { video: true },
			P::PortBusy,
			P::CameraDenied,
			P::NoAnswer(HERE, None),
		];
		assert!(faults.iter().all(P::is_fault));
	}

	#[test]
	fn what_blocks_the_rest_comes_first() {
		let start = Instant::now();
		let everything = Facts {
			usb: COMPANION,
			port: Port::Denied("COM3".into()),
			sound: Sound::Missing,
			ffmpeg: Some(false),
			video: VideoStart::Refused,
			..Facts::default()
		};
		// The video plugin cannot be started through a port that does not open.
		assert_eq!(everything.problem(start), Some(Problem::PortDenied("COM3".into())));
	}
}
