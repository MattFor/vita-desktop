//! Every word the app shows.

use std::borrow::Cow;
use std::fmt;
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::time::Duration;

use eframe::egui::{Key, PointerButton};
use jiff::tz::TimeZone;
use vita_formats::Level;
use vita_link::command::Button;
use vita_link::{Error, Info, Link, VitaPath};

use crate::capture::Size;
use crate::console::files::{Found, Stamp};
use crate::files::{Area, Kind, Tally};
use crate::input::keys::{Act, Press};
use crate::state::{Check, Problem, Status};

/// A problem in words.
pub struct Words {
	/// What is wrong.
	pub what: Cow<'static, str>,
	/// What to do.
	pub fix: &'static str,
}

/// The words of a problem.
pub fn problem(problem: &Problem) -> Words {
	let words = |what: &'static str, fix| Words { what: what.into(), fix };
	let failed = |what: String, fix| Words { what: what.into(), fix };
	match problem {
		Problem::NoConsole => words(
			"No PS Vita found.",
			"Connect the Vita with a USB data cable and turn it on. If it is on and awake, try another cable: some \
			 cables only charge.",
		),
		Problem::Stopped => words(
			"The picture stopped. Waiting for the Vita.",
			"Press the power button on the Vita. The app continues by itself.",
		),
		Problem::StockUsb => words(
			"The Vita is in its normal USB mode.",
			"VitaCompanion is not installed, or its USB mode is off. If it is installed: in VitaShell, create an \
			 empty file ur0:tai/vitacompanion_usb.txt, then restart the Vita. Else see Set-up.",
		),
		Problem::CompanionOnly => words(
			"Connected. The video plugin is not running.",
			"It needs ur0:tai/vitastream.skprx on the Vita.",
		),
		Problem::VideoRefused => words(
			"The video plugin did not start.",
			"Copy vitastream.skprx to ur0:tai/, add it under *KERNEL in config.txt, restart the Vita.",
		),
		Problem::NoSerial => words(
			"Picture and sound only. Buttons and files are not available.",
			"In ur0:tai/vitastream.cfg, set serial=on, or update vitastream to 2.5. Restart the Vita.",
		),
		Problem::Awaited => words(
			"Waiting for VitaCompanion.",
			"It can take half a minute after a start of the Vita.",
		),
		Problem::Silent { video: true } => words(
			"Picture works. VitaCompanion does not answer.",
			"If it is installed: in VitaShell, create an empty file ur0:tai/vitacompanion_usb.txt, then restart the Vita.",
		),
		Problem::Silent { video: false } => words(
			"VitaCompanion does not answer.",
			"Unplug and connect the cable. If that does not help, restart the Vita.",
		),
		Problem::TooOld { version, feature } => failed(
			format!("VitaCompanion {version} is too old for {feature}."),
			"Install version 1.13 or later. Restart the Vita.",
		),
		Problem::PortDenied(_) => words(
			"No permission to open the Vita's port.",
			if cfg!(target_os = "linux") {
				"Install the udev rule from Set-up, then unplug and connect the Vita."
			} else {
				"Close other programs that use the Vita, then unplug and connect it."
			},
		),
		Problem::CameraDenied => {
			if cfg!(target_os = "macos") {
				words(
					"macOS blocks the camera. The Vita's picture arrives as a camera.",
					"System Settings, Privacy & Security, Camera: allow this app.",
				)
			} else if cfg!(windows) {
				words(
					"Windows blocks the camera. The Vita's picture arrives as a camera.",
					"Settings, Privacy & security, Camera: turn on the access for desktop apps.",
				)
			} else {
				words(
					"No permission to open the Vita's picture.",
					"Add the user to the video group, then log out and in.",
				)
			}
		}
		Problem::CameraBusy => words(
			"Another program shows the Vita's picture.",
			"Close it (OBS, a browser, another viewer). The app tries again.",
		),
		Problem::CameraFailed(why) => failed(
			format!("The Vita's picture cannot be opened: {}.", short(why)),
			"Unplug and connect the Vita. The app tries again.",
		),
		Problem::NoPicture => words(
			"The Vita sends no picture.",
			"Wake the Vita. If that does not help, restart it.",
		),
		Problem::PortBusy => words(
			"Another program uses the Vita's port.",
			"Close it, or wait. The app tries again.",
		),
		Problem::PortFailed(why) => failed(
			format!("The connection to VitaCompanion fails: {}", full_stop(why)),
			"Unplug and connect the Vita, or restart it. The app tries again.",
		),
		Problem::SoundMissing => words(
			"No sound from the Vita.",
			if cfg!(target_os = "linux") {
				"Unplug and connect the Vita."
			} else {
				"Allow the microphone for this app. Else unplug and connect the Vita."
			},
		),
		Problem::SoundFailed(why) => failed(
			format!("The sound does not play: {}.", short(why)),
			"Check the sound output of this computer. The app tries again.",
		),
		Problem::NoFfmpeg => words("Recording needs ffmpeg.", "Install ffmpeg, then try again."),
		Problem::NetworkOnly => words(
			"Connected over Wi-Fi. Files and apps work.",
			"Connect the cable for picture and sound.",
		),
		Problem::Connecting(address) => failed(connecting(*address), ""),
		Problem::NoAnswer(address, None) => failed(
			format!("No Vita answers at {address}."),
			"Wake the Vita and check that its Wi-Fi is on.",
		),
		Problem::NoAnswer(_, Some(why)) => failed(why.clone(), ""),
	}
}

pub const FEATURE_BUTTONS: &str = "buttons and touch";
pub const FEATURE_VIDEO: &str = "starting the video plugin";
pub const FEATURE_PANEL: &str = "darkening the Vita's screen";
pub const FEATURE_APPS: &str = "starting applications";
pub const FEATURE_INSTALL: &str = "installing applications";
pub const FEATURE_REMOVE: &str = "removing applications";
pub const FEATURE_SCREENSHOT: &str = "screenshots";

/// The name of a line in the list on the Set-up tab.
pub fn check(check: Check) -> &'static str {
	match check {
		Check::Console => "Vita on USB",
		Check::UsbMode => "USB mode of VitaCompanion",
		Check::Picture => "Picture",
		Check::Companion => "Connection to VitaCompanion",
		Check::Video => "Video plugin",
		Check::Version => "Version of VitaCompanion",
		Check::Sound => "Sound",
		Check::Recording => "ffmpeg, for recordings",
	}
}

/// How a check ended.
pub fn status(status: &Status) -> &'static str {
	match status {
		Status::Good => "OK",
		Status::Open | Status::Bad(Problem::Awaited) => "Not checked",
		Status::Bad(problem) if problem.is_fault() => "Problem",
		Status::Bad(_) => "To do",
	}
}

/// An error of the console, as a sentence.
pub fn error(error: &Error) -> String {
	match error {
		Error::Timeout(what) => sentence(&format!("the Vita did not answer: {}", short(what))),
		Error::Disconnected(why) => {
			let broke = "The connection to the Vita broke. The app connects again by itself.";
			// Between two steps of the driver, the only copy can have this name.
			if !why.contains(vita_link::path::OLD_SUFFIX) {
				return broke.to_owned();
			}
			let place = why.split_once("; ").map_or(why.as_str(), |(_, place)| place);
			format!("{broke} {}", sentence(&short(place)))
		}
		Error::StorageFull(path) => {
			let path = path.strip_suffix(vita_link::path::NEW_SUFFIX).unwrap_or(path);
			format!(
				"The memory card of the Vita is full. {} was not written. Delete something, then try again.",
				short(path)
			)
		}
		Error::Refused(what) => sentence(&with_code(&short(what))),
		e => sentence(&short(&e.to_string())),
	}
}

/// A line of the log about something small that failed again and again.
pub fn not_read(what: &str, why: &Error) -> String {
	format!("{what} was not read: {}", full_stop(&short(&why.to_string())))
}

/// Text from a console, a package or the system as one line that leaves room for the rest of the window.
pub fn short(text: &str) -> String {
	cut(text, 200)
}

/// One line of at most this many characters. The start and the end stay: an error has its file first and its reason last.
pub fn cut(text: &str, most: usize) -> String {
	let words = text.split(|c: char| c.is_whitespace() || hidden(c));
	let line = words.filter(|word| !word.is_empty()).collect::<Vec<_>>().join(" ");
	let count = line.chars().count();
	if count <= most {
		return line;
	}
	let start = most * 2 / 3;
	let end = most - start - 1;
	let (start, end) = (line.chars().take(start), line.chars().skip(count - end));
	start.chain(['…']).chain(end).collect()
}

/// Add the meaning of the first error code in a message of the console.
fn with_code(message: &str) -> String {
	let code = message
		.split(|c: char| !c.is_ascii_alphanumeric())
		.find(|word| word.starts_with("0x"));
	match code
		.and_then(vita_formats::error::parse)
		.and_then(vita_formats::error::describe)
	{
		Some(code) if code.name.is_some() || code.meaning.is_some() => {
			let meaning = code.meaning.or(code.name).unwrap_or_default();
			format!("the Vita refused: {message}: {meaning}")
		}
		_ => format!("the Vita refused: {message}"),
	}
}

/// A capital letter first and a full stop at the end. A path keeps its first letter.
pub fn sentence(text: &str) -> String {
	let first = text.split_whitespace().next().unwrap_or_default();
	if first.trim_end_matches(':').contains([':', '/', '\\']) {
		return full_stop(text);
	}
	let mut letters = text.trim().chars();
	let first = letters.next().map(|c| c.to_uppercase().to_string()).unwrap_or_default();
	full_stop(&(first + letters.as_str()))
}

/// A full stop at the end. The text after a colon, which can start with the name of a file, keeps its first letter.
pub fn full_stop(text: &str) -> String {
	let text = text.trim();
	format!("{text}{}", if text.ends_with(['.', '!', '?']) { "" } else { "." })
}

/// Bytes for a reader.
pub fn bytes(count: u64) -> String {
	match count {
		0..1_000_000 => format!("{} kB", count.div_ceil(1000)),
		1_000_000..1_000_000_000 => format!("{:.1} MB", count as f64 / 1e6),
		_ => format!("{:.2} GB", count as f64 / 1e9),
	}
}

/// Minutes and seconds.
pub fn time(time: Duration) -> String {
	format!("{}:{:02}", time.as_secs() / 60, time.as_secs() % 60)
}

/// What the state line tells.
#[derive(Debug, Default)]
pub struct StateLine {
	/// How the console is reached.
	pub link: Option<Link>,
	/// The video plugin is being started.
	pub starting: bool,
	/// Width and height of the picture.
	pub video: Option<(u32, u32)>,
	/// Pictures a second, once they are counted.
	pub rate: Option<u32>,
	/// For how long it has been recording.
	pub recording: Option<Duration>,
	/// Files are being sent, so no input is.
	pub paused: bool,
}

impl StateLine {
	/// Only the picture: its size, and how many a second.
	pub fn picture(&self) -> String {
		match (self.video, self.rate) {
			(Some((width, height)), Some(rate)) => format!("{width}x{height} · {rate} fps"),
			(Some((width, height)), None) => format!("{width}x{height}"),
			_ => String::new(),
		}
	}
}

impl fmt::Display for StateLine {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		f.write_str(self.link.map_or("No Vita", link))?;
		if self.starting {
			f.write_str(" · video starts")?;
		}
		if self.video.is_some() {
			write!(f, " · video {}", self.picture())?;
		}
		if let Some(since) = self.recording {
			write!(f, " · recording {}", time(since))?;
		}
		if self.paused {
			f.write_str(" · buttons paused")?;
		}
		Ok(())
	}
}

// The window.
pub const APP: &str = "Vita Desktop";
pub const VERSION_LINE: &str = concat!("Vita Desktop ", env!("CARGO_PKG_VERSION"));
pub const TABS: [&str; 5] = [SCREEN, FILES, APPS, TRANSFERS, SET_UP];
pub const SCREEN: &str = "Screen";
pub const FILES: &str = "Files";
pub const APPS: &str = "Apps";
pub const TRANSFERS: &str = "Transfers";
pub const SET_UP: &str = "Set-up";
/// The two ends of the link.
pub const COMPUTER: &str = "Computer";
pub const CONSOLE: &str = "Vita";
pub const NO_LINK: &str = "Not connected";
pub const DETAILS: &str = "Details";
pub const SHOW_IN_FOLDER: &str = "Show in folder";
pub const CANCEL: &str = "Cancel";
pub const CLOSE: &str = "Close";
pub const COPY: &str = "Copy";
pub const COPIED: &str = "Copied.";
pub const NOT_CONNECTED: &str = "The Vita is not connected.";
/// The next one can be another console, so nothing goes on by itself.
pub const OTHER_CONNECTION: &str = "The connection to the Vita broke before this was done. Try again.";
pub const TRY_AGAIN: &str = "Try again";

/// How the console is reached.
pub fn link(link: Link) -> &'static str {
	match link {
		Link::Usb => "USB",
		Link::Net => "Wi-Fi",
	}
}

/// The same while files go over it; `part` is from 0 to 1.
pub fn link_part(kind: Link, part: f32) -> String {
	format!("{} {} %", link(kind), percent(part))
}

pub fn percent(part: f32) -> u32 {
	(part.clamp(0.0, 1.0) * 100.0) as u32
}

pub fn drop_files(folder: &str) -> String {
	format!("Drop to send to {folder}. A .vpk file is installed.")
}

/// Why there is no window at all.
pub fn no_window(why: &str) -> String {
	format!("The window cannot be opened: {}", full_stop(why))
}

// The Screen tab.
pub const PICTURE: &str = "Screen of the Vita. While it has the focus, keys go to the Vita. Tab or Esc gives it back.";
pub const PHOTO: &str = "Photo";
pub const RECORD: &str = "Record";
pub const RECORD_STARTS: &str = "Starting…";
pub const RECORD_STOP: &str = "Stop recording";
pub const RECORD_ENDS: &str = "Saving…";
pub const FULL_SCREEN: &str = "Full screen";
pub const FPS: &str = "FPS mode";
pub const FPS_HINT: &str = "For games in the first person: the mouse turns the view, and its buttons aim and shoot.";
pub const FPS_ON: &str = "The mouse is the right stick. F4 or Esc frees it.";
/// On the picture in full screen.
pub const FPS_ENDS: &str = "F4 or Esc frees the mouse";
pub const VOLUME: &str = "Volume";
pub const MUTE: &str = "Mute";
/// The tick that makes the window silent while another one has the focus.
pub const QUIET: &str = "Mute in the background";
pub const PANEL_OFF: &str = "Vita panel off";
pub const PANEL_OFF_HINT: &str = "Turns off the light of the Vita's own screen. The game runs on.";
pub const PANEL_DARK: &str = "The Vita's own screen is off.";
pub const PANEL_LIT: &str = "The Vita's own screen is on.";
/// For the terminal: the window is gone when it is known.
pub const PANEL_STAYS_DARK: &str = "The Vita's own screen is still off, because the Vita did not answer in time. To \
	turn it on, start the app again, then check and uncheck \"Vita panel off\", or restart the Vita.";
pub const SIZE: &str = "Size";
pub const SIZES: [(Size, &str); 4] = [
	(Size::Light, "960x544, light"),
	(Size::Full, "960x544, sharp"),
	(Size::Medium, "864x488"),
	(Size::Small, "480x272"),
];
pub const SIZE_HINT: &str = "Light has half as many rows of colour and reaches 60 pictures a second. Sharp does not.";
pub const SIZE_LOCKED: &str = "Stop the recording to change the size.";
pub const WAITING: &str = "Waiting for the picture.";
pub const VIDEO_STARTS: &str = "The video plugin starts. This can take 25 seconds.";
pub const START_VIDEO: &str = "Start video";
pub const COPY_RULE: &str = "Copy the udev rule";

pub fn saved(path: &Path) -> String {
	format!("Saved {}.", path.display())
}

pub fn not_saved(why: &str) -> String {
	format!("Not saved: {}", full_stop(&short(why)))
}

pub fn not_recorded(why: &str, kept: &[PathBuf]) -> String {
	let mut text = format!("The recording failed: {}", full_stop(&short(why)));
	if !kept.is_empty() {
		let kept: Vec<_> = kept.iter().map(|path| path.display().to_string()).collect();
		text.push_str(&format!(" These parts were kept: {}.", kept.join(", ")));
	}
	text
}

// The Apps tab.
pub const LAUNCH: &str = "Launch";
pub const QUIT: &str = "Quit";
pub const QUIT_HINT: &str = "Ends the application. What it did not save is lost.";
pub const REMOVE: &str = "Remove…";
pub const REMOVE_NOW: &str = "Remove";
pub const REFRESH: &str = "Refresh";
pub const TILES: &str = "Tiles";
pub const LIST: &str = "List";
pub const INSTALL: &str = "Install package…";
pub const INSTALL_NOW: &str = "Install";
pub const REPLACE_NOW: &str = "Replace";
pub const NAME: &str = "Name";
pub const TITLE_ID: &str = "Title ID";
pub const VERSION: &str = "Version";
pub const NO_APPS: &str = "The Vita has no applications in ux0:app.";
pub const APPS_OFFLINE: &str = "The list appears when the Vita is connected.";
pub const APPS_READ: &str = "Reading the list.";
pub const VITASHELL_STAYS: &str = "VitaShell stays: it is what repairs a Vita";

pub fn app(name: &str, id: &str, version: &str) -> String {
	if version.is_empty() {
		format!("{name}, {id}")
	} else {
		format!("{name}, {id}, version {version}")
	}
}

pub fn launched(id: &str) -> String {
	format!("{id} was started.")
}

pub fn ended(id: &str) -> String {
	format!("{id} was ended.")
}

pub fn removed(id: &str) -> String {
	format!("{id} was removed.")
}

pub fn remove_title(name: &str) -> String {
	format!("Remove {name}?")
}

pub fn remove_text(id: &str) -> String {
	format!("{id} is ended and deleted from the Vita. This cannot be undone. Back up its saves first.")
}

pub fn not_a_package(path: &Path, why: &str) -> String {
	let name = path.file_name().unwrap_or_default().to_string_lossy();
	format!("{name} cannot be installed. {}", sentence(&short(why)))
}

pub fn install_title(name: &str) -> String {
	format!("Install {name}?")
}

pub fn cannot_install(name: &str) -> String {
	format!("{name} cannot be installed")
}

pub fn replaces(id: &str, installed: &str, version: &str) -> String {
	let known = |version: &str| {
		if version.is_empty() {
			"unknown".to_owned()
		} else {
			version.to_owned()
		}
	};
	format!(
		"{id} is installed already, version {}. This package, version {}, replaces it. If it runs, it is ended first. This \
		 can replace its whole folder, ux0:app/{id}. To keep files that were added there, copy them first.",
		known(installed),
		known(version),
	)
}

pub const BRICKS: &str = "This package can brick the Vita, so this app does not install it.";
pub const DOES_NOT_WORK: &str = "The Vita would refuse this package.";
pub const FINDINGS: &str = "What the app found in the package:";

pub fn level(level: Level) -> &'static str {
	match level {
		Level::Warning => "Warning",
		Level::Error => "Error",
		Level::Danger => "Danger",
	}
}

// The Transfers tab.
pub const DESTINATION: &str = "Folder on the Vita";
pub const SEND_FILES: &str = "Send files…";
pub const SEND_FOLDER: &str = "Send folder…";
pub const OPEN_DRIVE: &str = "Open drive";
pub const NO_DRIVE: &str = "The Vita is not mounted as a drive. The program vitad does that.";
pub const FAILED_SAVES: &str = "Saved on the drive, but not on the Vita:";
pub const OPEN_CAPTURES: &str = "Open captures folder";
pub const CLEAR: &str = "Clear finished";
pub const DROP_HERE: &str = "Drop files or folders on this window to send them. A .vpk file is installed.";
pub const NOTHING_SENT: &str = "No files are on their way.";
pub const WAITS: &str = "Waits";
pub const DONE: &str = "Done.";
pub const CANCELLED: &str = "Cancelled.";
pub const CANCELLED_FILES: &str = "Cancelled. Files that were complete stay on the Vita.";
pub const CANCELLED_COPY: &str = "Cancelled. Files that were complete stay on this computer.";
pub const NOTHING_DELETED: &str = "Cancelled. Nothing was deleted.";
pub const SKIP: &str = "Skip";

pub fn bad_folder(why: &str) -> String {
	format!("This folder cannot be used: {}", full_stop(why))
}

/// These one after the other, without the empty ones.
pub fn sentences<const N: usize>(parts: [&str; N]) -> String {
	let parts: Vec<_> = parts.into_iter().filter(|part| !part.is_empty()).collect();
	parts.join(" ")
}

/// What a transfer found where it goes: `here`, or on the console.
pub fn exists(found: &Found, here: bool) -> String {
	let first = found.files.first().map_or("", |clash| last_part(&clash.name));
	let first = short(&name(first));
	let (files, others) = (found.files.len(), found.others);
	let when = |is: bool, text| if is { text } else { "" };
	let again = when(found.again, "The files changed since the last answer.");
	if found.came {
		let came = match files {
			1 => format!("{first} appeared during the transfer and was not replaced."),
			_ => format!(
				"{} files appeared during the transfer and were not replaced, such as {first}.",
				number(files)
			),
		};
		let done = when(!found.ended.done.is_empty(), "All others are done.");
		return sentences([again, &came, done, &found.ended.more]);
	}
	let place = if here { "on this computer" } else { "on the Vita" };
	let folder = found.folders.first().map(|folder| short(&name(folder)));
	let there = match (folder, found.folders.len()) {
		(None, _) if files == 1 => format!("{first} exists {place} already."),
		(None, _) => format!("{} files exist {place} already, such as {first}.", number(files)),
		(Some(folder), 1) => format!("The folder {folder} exists {place} already and is not empty."),
		(Some(folder), count) => format!(
			"{} folders exist {place} already and are not empty, such as {folder}.",
			number(count)
		),
	};
	let count = |files| plural(files, "file", "files");
	let effect = match (found.folders.is_empty(), files, others) {
		(true, _, 0) => String::new(),
		(true, ..) => format!("{} new.", plural(others, "other is", "others are")),
		(false, 0, _) => format!("This adds {}.", count(others)),
		(false, _, 0) => format!("This replaces {}.", count(files)),
		(false, ..) => format!("This adds {} and replaces {}.", count(others), count(files)),
	};
	let stays = when(!found.folders.is_empty(), "Files that are only there stay.");
	let nothing = when(here, "Nothing was copied yet.");
	sentences([
		again,
		&there,
		&effect,
		stays,
		nothing,
		when(!here, "Nothing was sent yet."),
	])
}

/// The name in a path of this computer or of the console.
fn last_part(path: &str) -> &str {
	path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// Where the two versions of a file are. The first one is there already, and the second one comes.
pub fn sides(here: bool) -> [&'static str; 2] {
	if here {
		["On this computer", "From the Vita"]
	} else {
		["On the Vita", "From this computer"]
	}
}

/// The size of a file, and when it was changed.
pub fn stamp(stamp: &Stamp, zone: &TimeZone) -> String {
	let size = match usize::try_from(stamp.size) {
		Ok(size @ 0..10_000) => plural(size, "byte", "bytes"),
		_ => bytes(stamp.size),
	};
	match stamp.modified {
		Some(time) => format!("{size}, {}", date(time.as_second(), zone)),
		None => size,
	}
}

pub const OWN_CLOCK: &str = "Each device has its own clock.";

/// Files that stay as they are.
pub fn kept(files: usize) -> String {
	match files {
		0 => String::new(),
		_ => format!(
			"{} not replaced.",
			plural(files, "file that exists was", "files that exist were")
		),
	}
}

/// Large files that an application can have changed during the copy.
pub fn read_once(files: usize) -> String {
	let them = if files == 1 { "it" } else { "them" };
	match files {
		0 => String::new(),
		_ => format!(
			"{} read only once over USB. If an application wrote to {them} meanwhile, copy {them} again.",
			plural(files, "large file was", "large files were"),
		),
	}
}

pub fn not_sent(danger: &str, more: usize) -> String {
	let more = match more {
		0 => String::new(),
		_ => format!(" The app found {more} more."),
	};
	format!("Not sent, because it can brick the Vita: {}{more}", full_stop(danger))
}

/// A finding.
pub fn unchecked(name: &str, why: &str) -> String {
	format!("{name} is a ZIP archive, which VitaShell can install as a package. It cannot be checked: {why}")
}

/// The last line of a long list of findings.
pub fn more(count: usize) -> String {
	format!("{} more", number(count))
}

pub const UNSAFE: &str = "Nothing was sent yet. What the app found:";
pub const SEND_ANYWAY: &str = "Send anyway";

pub fn send_title(name: &str) -> String {
	format!("Send {name}?")
}

pub fn unsafe_programs(name: &str) -> String {
	format!("{name} may not be safe for the Vita. It waits for an answer.")
}

pub fn not_installed_yet(name: &str) -> String {
	format!("{name} was not installed yet. It waits for an answer.")
}

pub const NONE_SENT: &str = "Nothing was sent.";
pub const NONE_COPIED: &str = "Nothing was copied.";

pub fn sent(name: &str) -> String {
	format!("{name} was sent.")
}

pub fn installed(name: &str) -> String {
	format!("{name} was installed.")
}

pub const MAY_INSTALL: &str = "The Vita had the whole package already and may still install it. To see it, refresh the \
	Apps tab in a minute.";

/// `count`: how many entries `name` names.
pub fn cancelled(name: &str, count: usize) -> String {
	format!("{name} {} cancelled.", was(count))
}

fn was(count: usize) -> &'static str {
	if count == 1 { "was" } else { "were" }
}

fn is(count: usize) -> &'static str {
	if count == 1 { "is" } else { "are" }
}

/// `what` is what runs: "a.bin is sent".
pub fn buttons_paused(what: &str) -> String {
	format!("Buttons are paused while {what}. Video can lose pictures.")
}

pub fn is_sent(name: &str) -> String {
	format!("{name} is sent")
}

pub fn is_copied(name: &str, count: usize) -> String {
	format!("{name} {} copied", is(count))
}

pub fn is_deleted(name: &str, count: usize) -> String {
	format!("{name} {} deleted", is(count))
}

/// How far deleting is.
pub fn deletes(path: &str, done: u64, total: u64) -> String {
	format!("{} of {total}: {}", done.min(total), name(path))
}

pub const OTHERS_PAUSE: &str = "Buttons are paused while another program sends files to the Vita.";

pub fn failed_save(path: &str, file: &Path) -> String {
	format!("{path}. Its copy on this computer is {}.", file.display())
}

pub fn progress(file: &str, done: u64, total: u64) -> String {
	format!("{} of {}: {}", bytes(done), bytes(total), name(file))
}

pub fn skipped(paths: &[PathBuf]) -> String {
	match paths {
		[] => String::new(),
		[one] => format!("{} was not sent: it is a link or a special file.", one.display()),
		[first, rest @ ..] => {
			format!(
				"{} and {} more were not sent: they are links or special files.",
				first.display(),
				rest.len()
			)
		}
	}
}

pub const QUIT_TITLE: &str = "Quit before all transfers are done?";
pub const QUIT_TEXT: &str = "All transfers are cancelled, also those that wait. A file or package that is only partly \
	sent is not kept on the Vita.";

// The Files tab.
// Wi-Fi.
pub const WIFI: &str = "Connect over Wi-Fi";
pub const WIFI_OPEN: &str = "Connect over Wi-Fi…";
pub const WIFI_TRUST: &str = "VitaCompanion has no password and no encryption: use Wi-Fi only in a trusted network.";
pub const SEARCHES: &str = "Searching this network. This takes up to 8 seconds.";
pub const SEARCH_AGAIN: &str = "Search again";
pub const FOUND: &str = "Choose a Vita, or type its address.";
/// Where the console itself shows its address is not certain, so only the router is named.
pub const FOUND_NONE: &str = "No Vita answered. It must be awake, in this network, and run VitaCompanion. If a search \
                              does not find it, type its address below. The router lists the addresses of its devices.";
pub const ADDRESS: &str = "Address";
pub const ADDRESS_HINT: &str = "like 192.168.1.20";
pub const NO_ADDRESS: &str = "This is not an address. An address is like 192.168.1.20.";
pub const AT_START: &str = "Connect at start";
pub const CONNECT: &str = "Connect";
pub const CONNECT_AGAIN: &str = "Connect again";
pub const DISCONNECT: &str = "Disconnect";
pub const DISCONNECTED: &str = "The connection over Wi-Fi is closed.";
pub const CABLE_COMES: &str = "A Vita is on USB. The app uses the cable now.";
pub const CABLE_WAITS: &str = "A Vita is on USB. The app changes to the cable after the transfers.";

pub fn public_address(address: Ipv4Addr) -> String {
	format!(
		"{address} is not in a private network. VitaCompanion has no password, so only private addresses are allowed."
	)
}

pub fn connecting(address: Ipv4Addr) -> String {
	format!("Connecting to {address}.")
}

/// What is known about a console on Wi-Fi.
pub fn found(companion: Option<&str>, last: bool) -> String {
	let companion = companion.map(|version| format!("VitaCompanion {}", short(version)));
	let last = last.then(|| "used last".to_owned());
	companion.into_iter().chain(last).collect::<Vec<_>>().join(", ")
}

pub const FILES_OFFLINE: &str = "The files appear when the Vita is connected.";
pub const COPY_OUT: &str = "Copy to computer…";
pub const NEW_FOLDER: &str = "New folder";
pub const DELETE: &str = "Delete…";
pub const DELETE_NOW: &str = "Delete";
pub const MORE: &str = "More";
pub const PREVIEW: &str = "Preview";
pub const BACK: &str = "Back";
pub const FORWARD: &str = "Forward";
pub const UP: &str = "One folder up";
pub const FILTER: &str = "Filter";
pub const CLEAR_FILTER: &str = "Clear the filter";
pub const TYPE_PATH: &str = "Path of the folder";
pub const OPEN: &str = "Open";
pub const RENAME: &str = "Rename";
pub const NEW_NAME: &str = "New name";
pub const INSTALL_HERE: &str = "Install…";
pub const COPY_PATH: &str = "Copy the path";
pub const COUNT: &str = "Count the files";
pub const CHOOSE_ALL: &str = "Choose all";
pub const PIN: &str = "Pin to the places";
pub const UNPIN: &str = "Unpin";
pub const KIND: &str = "Kind";
pub const CHANGED: &str = "Changed";
pub const PROTECTED: &str = "Protected";
pub const FOLDERS: &str = "Folders";
pub const SIZE_OF_FILES: &str = "Size of these files";
pub const ONLY_THE_START: &str = "Only the start of the file shows.";
pub const EMPTY_FOLDER: &str = "The folder is empty.";
pub const DROP_IN: &str = "Drop files or folders here to send them.";
pub const READS_FOLDER: &str = "Reading the folder.";
pub const READS_FILE: &str = "Reading the file.";
pub const READS_LATER: &str = "The folder shows when the transfer is done.";
pub const SHOW_TRANSFERS: &str = "Show the transfers";
pub const OTHER_PROGRAM: &str = "Another program uses the Vita.";
pub const OTHER_PROGRAM_FIX: &str = "The folder shows when that program is done.";
pub const NOT_READ: &str = "The folder cannot be read.";
pub const RECOUNT: &str = "The files changed since they were counted. Nothing was deleted.";
pub const ICON_STAYS: &str = "The icon of the application stays on the home screen. To remove both, use Remove on the \
	Apps tab.";

pub fn area(area: Area) -> &'static str {
	match area {
		Area::Applications => "Applications",
		Area::Saves => "Saves",
		Area::Pictures => "Pictures",
		Area::Music => "Music",
		Area::Videos => "Videos",
		Area::Data => "Homebrew data",
		Area::Plugins => "Plugins",
		Area::Other => FILES,
	}
}

pub fn kind(kind: Kind) -> &'static str {
	match kind {
		Kind::Folder => "Folder",
		Kind::Application => "Application",
		Kind::Save => "Save",
		Kind::Picture => "Picture",
		Kind::Text => "Text",
		Kind::Sound => "Sound",
		Kind::Film => "Film",
		Kind::Package => "Package",
		Kind::Plugin => "Plugin",
		Kind::Program => "Program",
		Kind::Description => "Description",
		Kind::Dump => "Crash report",
		Kind::Other => "File",
	}
}

pub fn files_in(folder: &str) -> String {
	format!("Files in {folder}")
}

/// What a click on the head of a column does. `down` tells how it sorts now, if it does.
pub fn sorts(column: &str, down: Option<bool>) -> String {
	match down {
		None => format!("Sort by {column}"),
		Some(false) => format!("Sort by {column}, sorted from the first to the last"),
		Some(true) => format!("Sort by {column}, sorted from the last to the first"),
	}
}

pub fn drop_in(folder: &str) -> String {
	format!("Drop to send to {folder}, or on a folder in the list to send to that one.")
}

pub fn no_folder(path: &str) -> String {
	format!("The Vita has no folder {}.", cut(path, 100))
}

pub fn no_match(filter: &str) -> String {
	format!("No name has {} in it.", cut(filter, 60))
}

pub fn some_entries(shown: usize, all: usize) -> String {
	format!("{} of {}", number(shown), entries(all))
}

pub fn chosen(count: usize, size: u64) -> String {
	match size {
		0 => format!("{} chosen", number(count)),
		_ => format!("{} chosen, {}", number(count), bytes(size)),
	}
}

pub fn counting(so_far: &Tally) -> String {
	format!("Counting. So far: {}.", tally(so_far))
}

pub fn not_counted(why: &str) -> String {
	format!("The files cannot be counted. {why}")
}

pub fn name_taken(name: &str) -> String {
	format!("{} exists in this folder already. Type another name.", short(name))
}

pub fn bad_name(why: &str) -> String {
	format!("This name cannot be used: {}", full_stop(&short(why)))
}

pub fn no_program(name: &str) -> String {
	format!("This computer has no program that opens {name}. Copy it to the computer instead.")
}

pub fn opened(name: &str) -> String {
	format!("{name} opens as a copy that cannot be changed. Nothing goes back to the Vita.")
}

pub fn copied(name: &str, count: usize, folder: &Path) -> String {
	format!("{name} {} copied to {}.", was(count), folder.display())
}

pub fn deleted(name: &str, count: usize) -> String {
	format!("{name} {} deleted.", was(count))
}

pub fn delete_title<'a>(entries: impl ExactSizeIterator<Item = &'a str> + Clone) -> String {
	match entries.len() {
		1 => format!("Delete {}?", names(entries)),
		count => format!("Delete {}?", self::entries(count)),
	}
}

/// What is deleted, and where it is.
pub fn from_folder(paths: &[VitaPath]) -> String {
	let folder = paths.first().and_then(VitaPath::parent);
	let folder = folder.map(|folder| short(folder.as_str())).unwrap_or_default();
	let folder = folder.trim_end_matches(':');
	match paths {
		[_] => format!("It is in {folder}."),
		_ => format!("{}, all in {folder}.", names(paths.iter().map(VitaPath::name))),
	}
}

pub fn goes(all: &Tally) -> String {
	format!("{} go from the Vita. This cannot be undone.", tally(all))
}

/// About files that were counted over USB.
pub const UNTIMED: &str = "Over USB the app does not see every change to a file. If an application still uses these \
	files, end it first.";

pub fn replace_title(found: &Found) -> String {
	match (found.files.as_slice(), found.folders.as_slice()) {
		([], [folder]) => format!("Add files to {}?", short(&name(folder))),
		([], folders) => format!("Add files to {} folders?", number(folders.len())),
		([file], _) => format!("Replace {}?", short(&name(last_part(&file.name)))),
		(files, _) => format!("Replace {} files?", number(files.len())),
	}
}

pub const ADD_NOW: &str = "Add";
pub const SKIP_HINT: &str = "Leaves the files that exist and transfers all others.";

pub fn copy_opens() -> String {
	format!(
		"Nothing was changed, because a dialog still asks for the folder of a copy. Answer it. If there is none, click \
		 {CLEAR} on the Transfers tab."
	)
}

pub const DIALOG_ENDED: &str =
	"Nothing was copied, because that dialog was cancelled before its answer. Copy the files again.";

/// Deleting and renaming have to wait for a copy with this name.
pub fn copy_runs(name: &str) -> String {
	format!("Nothing was changed, because the copy of {name} to this computer is not done yet. Wait for it first.")
}

pub fn copy_asks(name: &str) -> String {
	format!("Nothing was changed, because the copy of {name} waits for an answer on the Transfers tab.")
}

pub fn copy_failed(name: &str) -> String {
	format!(
		"Nothing was changed, because the last copy of {name} to this computer is not complete. Copy it again, or click \
		 {CLEAR} on the Transfers tab."
	)
}

pub fn copy_left(name: &str) -> String {
	format!(
		"Nothing was changed, because the last copy of {name} did not replace all files that exist on this computer. Copy \
		 it into another folder, or click {CLEAR} on the Transfers tab."
	)
}

pub const ONLY_THE_VITA: &str = "Only the Vita itself can use this name.";
pub const PRIVATE: &str = "This is account or licence data. The app does not read or copy it.";
pub const NOT_OPENED: &str = "Only pictures, sound, films, texts and PDF files open here, because another file can be a \
	program. Copy it to the computer.";
pub const GONE_ALREADY: &str = "It was not on the Vita any more.";
pub const EMPTY_FILE: &str = "The file is empty.";
pub const TOO_LARGE: &str = "The file is too large to look into. Copy it to the computer.";
pub const FILE_NOT_READ: &str = "The file was not read. To try again, press F5.";
pub const NO_PICTURE: &str = "The picture is damaged, or of a kind that the app cannot show.";
pub const DAMAGED: &str = "The file is damaged.";
pub const PIXELS: &str = "Pixels";
pub const UNPACKED: &str = "Unpacked";
pub const CONTENT_ID: &str = "Content ID";

/// A name from the console as it is shown: characters that change the direction of text or that nobody sees could make
/// it look like another one.
pub fn name(name: &str) -> String {
	name.chars().map(|c| if hidden(c) { '\u{FFFD}' } else { c }).collect()
}

fn hidden(c: char) -> bool {
	c.is_control()
		|| matches!(c, '\u{61C}' | '\u{200B}'..='\u{200F}' | '\u{2028}'..='\u{202E}' | '\u{2060}'..='\u{206F}' | '\u{FEFF}')
}

pub fn closed(folder: &str) -> String {
	format!("The app puts nothing into {folder}: it belongs to the system of the Vita.")
}

/// The day and the time in this zone. The console tells its times in UTC.
pub fn date(seconds: i64, zone: &TimeZone) -> String {
	jiff::Timestamp::from_second(seconds)
		.map(|time| {
			time.to_zoned_datetime(zone.clone())
				.strftime("%Y-%m-%d %H:%M")
				.to_string()
		})
		.unwrap_or_default()
}

/// A number with a space between its thousands.
pub fn number(count: usize) -> String {
	let digits = count.to_string();
	let mut out = String::new();
	for (i, digit) in digits.chars().enumerate() {
		if i > 0 && (digits.len() - i).is_multiple_of(3) {
			out.push('\u{A0}');
		}
		out.push(digit);
	}
	out
}

fn plural(count: usize, one: &str, many: &str) -> String {
	format!("{} {}", number(count), if count == 1 { one } else { many })
}

/// `12 files in 3 folders, 4.5 MB`.
pub fn tally(tally: &Tally) -> String {
	let (files, size) = (plural(tally.files, "file", "files"), bytes(tally.bytes));
	match tally.folders {
		0 => format!("{files}, {size}"),
		folders => format!("{files} in {}, {size}", plural(folders, "folder", "folders")),
	}
}

pub fn entries(count: usize) -> String {
	plural(count, "entry", "entries")
}

/// Up to three names, and how many more there are.
pub fn names<'a>(names: impl ExactSizeIterator<Item = &'a str>) -> String {
	const MOST: usize = 3;
	let more = names.len().saturating_sub(MOST);
	let mut list: Vec<_> = names.take(MOST).map(|n| cut(&name(n), 60)).collect();
	let last = match more {
		0 => list.pop().unwrap_or_default(),
		_ => format!("{} more", number(more)),
	};
	match list.is_empty() {
		true => last,
		false => format!("{} and {last}", list.join(", ")),
	}
}

pub fn created(name: &str) -> String {
	format!("The folder {} was created.", short(name))
}

pub fn renamed(from: &str, to: &str) -> String {
	format!("{} is now {}.", short(from), short(to))
}

pub fn changes(path: &str) -> String {
	format!(
		"{} changes while it is copied. End the application that writes it, then try again",
		short(path)
	)
}

pub fn other_kind(path: &Path) -> String {
	format!(
		"{} exists on this computer already, and is not of the same kind. Choose another folder",
		short(&path.display().to_string())
	)
}

pub fn same_name(path: &Path) -> String {
	format!(
		"Two of the files would have the name {} on this computer. Copy one after the other",
		short(&path.display().to_string())
	)
}

/// What was left out of a copy.
pub fn left_out(private: usize, strange: &[String]) -> String {
	let mut text = String::new();
	if private > 0 {
		let files = plural(private, "account or licence file was", "account or licence files were");
		text = format!("{files} left out. ");
	}
	if let Some(first) = strange.first() {
		let count = plural(strange.len(), "name", "names");
		text.push_str(&format!("{count} only the Vita can use, such as {}.", short(first)));
	}
	text.trim_end().to_owned()
}

/// Some files of many could not be copied.
pub fn partly_copied(failed: usize, all: usize, first: &str) -> String {
	format!(
		"{} of {} were not copied. {}",
		number(failed),
		plural(all, "file", "files"),
		full_stop(first)
	)
}

pub fn only_vita_deletes(name: &str) -> String {
	format!(
		"{} has a name that only the Vita can delete. Nothing was deleted. Delete it in VitaShell",
		short(name)
	)
}

/// Deleting ended in the middle: what is gone, and what became of the entry that it was at.
pub fn half_deleted(gone: &[&str], at: &str, done: usize, all: usize, why: &str) -> String {
	let mut text = String::new();
	if !gone.is_empty() {
		text = format!("Deleted: {}. ", names(gone.iter().copied()));
	}
	let at = short(&name(at));
	match (done, all) {
		(0, _) => text.push_str(&format!("{at} and everything after it is still there. ")),
		_ => text.push_str(&format!(
			"Of {at}, {} of {} are deleted; everything after it is still there. ",
			number(done),
			entries(all)
		)),
	}
	text + why
}

pub const STOPPED: &str = "It was cancelled.";
pub const MAYBE_GONE: &str = "The last one may be gone too.";

// The Set-up tab.
pub const CHECKS: &str = "Checks";
pub const LINUX_ACCESS: &str = "Access on Linux";
pub const LINUX_ACCESS_TEXT: &str = "Save this line as /etc/udev/rules.d/70-ps-vita.rules. Run \"udevadm control \
	--reload\" as root. Then unplug and connect the Vita.";
pub const VITA: &str = "The Vita";
pub const NO_INFO: &str = "VitaCompanion does not answer yet.";
pub const UNLOCK: &str = "Unlock";
pub const UNLOCK_HINT: &str = "Presses PS and turns the page of the lock screen.";
pub const UNLOCKED: &str = "The Vita was asked to unlock.";
pub const RESTART: &str = "Restart…";
pub const RESTART_NOW: &str = "Restart";
pub const RESTART_TITLE: &str = "Restart the Vita?";
pub const RESTART_TEXT: &str = "The running application ends. What it did not save is lost.";
pub const RESTARTS: &str = "The Vita restarts. This takes about a minute.";
pub const PLUGINS: &str = "Plugins";
pub const PLUGINS_TEXT: [&str; 4] = [
	"The Vita needs HENkaku or h-encore, and two plugins: VitaCompanion 1.13 for buttons and files, vitastream 2.5 for \
	 picture and sound.",
	"With VitaShell, copy vitacompanion.suprx, vitacompanion_kernel.skprx and vitastream.skprx to ur0:tai/.",
	"In ur0:tai/config.txt, add the two .skprx files under *KERNEL and vitacompanion.suprx under *main, as below.",
	"Create an empty file ur0:tai/vitacompanion_usb.txt, so that VitaCompanion uses the cable. Restart the Vita.",
];
pub const CONFIG: &str = "*KERNEL\nur0:tai/vitacompanion_kernel.skprx\nur0:tai/vitastream.skprx\n\n*main\n\
	ur0:tai/vitacompanion.suprx\n";
pub const PLUGIN_PAGES: [&str; 2] = [
	"https://github.com/devnoname120/vitacompanion",
	"https://github.com/devnoname120/vitastream",
];
pub const WINDOW: &str = "Window";
/// The tick that turns all motion on and off.
pub const ANIMATIONS: &str = "Animations";
pub const KEYS: &str = "Keys";
pub const KEYS_TEXT: &str = "By their place on a US keyboard, while the picture has the focus. Drag with the left mouse \
	button for the front touch panel, with the right one for the rear.";
pub const KEYS_CHANGE: &str = "To change a key, click it. A button has up to two.";
pub const KEYS_USUAL: &str = "Normal";
pub const FPS_TEXT: &str = "In FPS mode the mouse is the right stick, and its buttons are keys. F4 on Screen starts and \
	ends it.";
pub const FPS_CHANGE: &str = "To change a key, click it. Then press a key, or a mouse button on the same place. A \
	button has up to two.";
pub const SENSITIVITY: &str = "Sensitivity";
pub const DEAD_ZONE: &str = "Dead zone";
pub const DEAD_ZONE_TEXT: &str = "The dead zone is the part of the stick that a game ignores. Raise it when a slow \
	mouse does not turn the view. Lower it when the view jumps.";
pub const PRESS_KEY: &str = "Press a key";
pub const RESET_KEYS: &str = "Reset keys";
pub const LOG: &str = "Log";

/// The first line of the log, for reports.
pub fn started() -> String {
	format!("{VERSION_LINE} on {}", std::env::consts::OS)
}

/// The udev rule of vita-driver.
pub const UDEV_RULE: &str = include_str!("../packaging/linux/70-ps-vita.rules");

pub fn companion(info: &Info) -> String {
	format!(
		"VitaCompanion {} on {}, partitions {}",
		info.companion,
		info.address,
		info.partitions.join(", ")
	)
}

/// A key as it is written on the keyboard.
pub fn key(key: Key) -> String {
	match key {
		Key::ArrowUp => "Arrow up".to_owned(),
		Key::ArrowDown => "Arrow down".to_owned(),
		Key::ArrowLeft => "Arrow left".to_owned(),
		Key::ArrowRight => "Arrow right".to_owned(),
		Key::Quote => "'".to_owned(),
		// "PageUp" is "Page up".
		key => key
			.symbol_or_name()
			.chars()
			.enumerate()
			.fold(String::new(), |name, (i, c)| {
				if i > 0 && c.is_ascii_uppercase() {
					name + " " + &c.to_ascii_lowercase().to_string()
				} else {
					name + &c.to_string()
				}
			}),
	}
}

/// A key, or a button of the mouse.
pub fn press(press: Press) -> String {
	let mouse = match press {
		Press::Key(key) => return self::key(key),
		Press::Mouse(PointerButton::Primary) => "Left click",
		Press::Mouse(PointerButton::Secondary) => "Right click",
		Press::Mouse(PointerButton::Middle) => "Middle click",
		Press::Mouse(PointerButton::Extra1) => "Mouse 4",
		Press::Mouse(PointerButton::Extra2) => "Mouse 5",
	};
	mouse.to_owned()
}

/// A button, or a stick in one of its directions.
pub fn act(act: Act) -> String {
	match act {
		Act::Button(button) => self::button(button).to_owned(),
		Act::Stick(side, way) => {
			let (side, way) = (["Left", "Right"][side], ["up", "left", "down", "right"][way]);
			format!("{side} stick {way}")
		}
	}
}

/// What a screen reader says for a place in the table of keys. An empty one is free.
pub fn key_of(act: Act, shown: &str) -> String {
	format!(
		"{}: {}",
		self::act(act),
		if shown.is_empty() { "no key" } else { shown }
	)
}

/// What to do while a button waits for its key. `old` goes away with it.
pub fn press_key(act: Act, old: Option<Press>) -> String {
	let delete = old.map(|old| format!("Delete takes {} away, ", press(old)));
	format!(
		"Press a key for {}. {}Esc cancels.",
		self::act(act),
		delete.unwrap_or_default()
	)
}

pub fn key_refused(key: Key) -> String {
	format!("{} is a key of the app. Press another one, or Esc.", self::key(key))
}

pub fn key_moved(key: Press, before: Act) -> String {
	format!("{} was {}.", press(key), act(before))
}

pub fn button(button: Button) -> &'static str {
	match button {
		Button::Up => "Up",
		Button::Down => "Down",
		Button::Left => "Left",
		Button::Right => "Right",
		Button::Cross => "Cross",
		Button::Circle => "Circle",
		Button::Square => "Square",
		Button::Triangle => "Triangle",
		Button::L1 => "L",
		Button::R1 => "R",
		Button::L2 => "L2",
		Button::R2 => "R2",
		Button::L3 => "L3",
		Button::R3 => "R3",
		Button::Start => "Start",
		Button::Select => "Select",
		Button::Ps => "PS",
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn keys_have_the_names_of_the_keyboard() {
		let names = [
			Key::ArrowUp,
			Key::X,
			Key::PageDown,
			Key::ShiftLeft,
			Key::F12,
			Key::OpenBracket,
			Key::Num1,
		]
		.map(key);
		assert_eq!(names, ["Arrow up", "X", "Page down", "Shift left", "F12", "[", "1"]);
	}

	/// The console tells UTC, and a file of this computer beside it has the same zone.
	#[test]
	fn times_are_in_the_zone_of_this_computer() {
		let zone = TimeZone::fixed(jiff::tz::offset(1));
		let seconds = 1_798_330_860;
		assert_eq!(date(seconds, &zone), "2026-12-27 01:21");
		let modified = jiff::Timestamp::from_second(seconds).ok();
		assert_eq!(stamp(&Stamp { size: 9, modified }, &zone), "9 bytes, 2026-12-27 01:21");
	}

	#[test]
	fn the_state_line() {
		let line = StateLine {
			link: Some(Link::Usb),
			video: Some((960, 544)),
			rate: Some(59),
			..StateLine::default()
		};
		assert_eq!(line.to_string(), "USB · video 960x544 · 59 fps");
		assert_eq!(StateLine::default().to_string(), "No Vita");
		let line = StateLine {
			recording: Some(Duration::from_secs(72)),
			paused: true,
			..line
		};
		assert_eq!(
			line.to_string(),
			"USB · video 960x544 · 59 fps · recording 1:12 · buttons paused"
		);
	}

	#[test]
	fn several_names_make_a_sentence() {
		let sentence = |list: &[&str]| copied(&names(list.iter().copied()), list.len(), Path::new("/x"));
		assert_eq!(sentence(&["a"]), "a was copied to /x.");
		assert_eq!(sentence(&["a", "b"]), "a and b were copied to /x.");
		assert_eq!(sentence(&["a", "b", "c"]), "a, b and c were copied to /x.");
		assert_eq!(sentence(&["a", "b", "c", "d"]), "a, b, c and 1 more were copied to /x.");
	}

	#[test]
	fn text_from_outside_is_one_short_line() {
		assert_eq!(short(" a\r\n\0 b\t c "), "a b c");
		assert_eq!(cut("0123456789", 10), "0123456789");
		assert_eq!(cut("0123456789a", 10), "012345…89a");
		let long = short(&format!("/home/x: {}: ż", "ł".repeat(1 << 20)));
		assert_eq!(long.chars().count(), 200);
		assert!(long.starts_with("/home/x: ł") && long.ends_with("ł: ż"), "{long}");
	}

	#[test]
	fn errors_are_sentences_with_a_meaning() {
		let refused = Error::Refused("ux0:data/x (0x8001001C)".into());
		assert_eq!(
			error(&refused),
			"The Vita refused: ux0:data/x (0x8001001C): no space left on the device."
		);
		assert_eq!(
			error(&Error::NotFound("ux0:x".into())),
			"No such file or directory: ux0:x."
		);
		assert_eq!(sentence("is it so?"), "Is it so?");
		assert_eq!(
			(bytes(0), bytes(1), bytes(2_340_000)),
			("0 kB".into(), "1 kB".into(), "2.3 MB".into())
		);
	}
}
