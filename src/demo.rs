//! `--demo`: the app on a synthetic camera and a simulated console, in any of the states a real one can be in.

mod files;
mod scene;

use std::io::{Read, Write};
use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use vita_link::net::Found;
use vita_link::sim::{Memory, State};
use vita_link::{Cancel, Device, Entry, Error, Link, Result, Transport, Vita};

use crate::app::{Backend, UsbReport, open_with_system};
use crate::audio::AudioError;
use crate::console::Target;
use crate::frame::Frame;
use crate::state::usb::Usb;
use crate::video::synthetic::{Fault, Synthetic};
#[cfg(test)]
pub use files::{MANY, PHOTO, module, package};
use scene::Scene;

/// What the simulated console is like.
#[derive(Clone, Copy)]
struct World {
	usb: Option<Usb>,
	picture: Fault,
	line: Line,
	sound: bool,
}

/// How VitaCompanion answers.
#[derive(Clone, Copy, PartialEq)]
enum Line {
	Works,
	Net,
	/// Without the newer commands.
	Old,
	Nothing,
	Denied,
	Busy,
	Silent,
}

const VIDEO: Option<Usb> = Some(Usb::new(Usb::VIDEO, 0x0101));
/// Where the simulated console is on Wi-Fi.
pub const HERE: Ipv4Addr = Ipv4Addr::new(192, 168, 1, 20);

const WORKS: World = World {
	usb: VIDEO,
	picture: Fault::None,
	line: Line::Works,
	sound: true,
};

const fn offline(usb: Option<Usb>) -> World {
	World {
		usb,
		line: Line::Nothing,
		..WORKS
	}
}

const fn line(line: Line) -> World {
	World { line, ..WORKS }
}

const fn picture(picture: Fault) -> World {
	World { picture, ..WORKS }
}

/// The states by name; the first is the default.
const STATES: [(&str, World); 14] = [
	("playing", WORKS),
	("no-console", offline(None)),
	("stock", offline(Some(Usb::new(Usb::STOCK, 0x0100)))),
	(
		"companion",
		World {
			usb: Some(Usb::new(Usb::COMPANION, 0x0100)),
			..WORKS
		},
	),
	("no-serial", offline(Some(Usb::new(Usb::VIDEO, 0x0100)))),
	("silent", line(Line::Silent)),
	("old", line(Line::Old)),
	("port-denied", line(Line::Denied)),
	("port-busy", line(Line::Busy)),
	("camera-denied", picture(Fault::Denied)),
	("camera-busy", picture(Fault::Busy)),
	("no-picture", picture(Fault::Stall)),
	("no-sound", World { sound: false, ..WORKS }),
	(
		"wifi",
		World {
			usb: None,
			..line(Line::Net)
		},
	),
];

/// Everything the app needs, for the state of this name. An unknown name is an error that lists the names.
pub fn backend(name: Option<&str>, console: State) -> std::result::Result<Backend, String> {
	let found = STATES.iter().find(|(n, _)| name.is_none_or(|name| name == *n));
	let Some((_, world)) = found else {
		let names: Vec<_> = STATES.iter().map(|(name, _)| *name).collect();
		return Err(format!(
			"--demo {}: the states are {}",
			name.unwrap_or_default(),
			names.join(", ")
		));
	};
	let world = *world;
	fill(&console);
	let (watched, shown) = (console.clone(), console.clone());
	let fault = Arc::new(Mutex::new(world.picture));
	let searches = AtomicUsize::new(0);
	Ok(Backend {
		camera: Box::new(move |size| {
			let mut scene = Scene::new(shown.clone());
			let draw = move |frame: &mut Frame, size, number| scene.draw(frame, size, number);
			Synthetic::open(size, fault.clone(), Box::new(draw))
		}),
		target: match world.line {
			Line::Net => Target::Wifi(HERE),
			_ => Target::Usb,
		},
		// One, two, none, and from the start.
		find: Arc::new(move || {
			thread::sleep(Duration::from_secs(1));
			let found = |address, companion: &str| Found {
				address,
				companion: companion.to_owned(),
			};
			let mut all = vec![found(HERE, "1.13"), found(Ipv4Addr::new(192, 168, 1, 34), "1.08")];
			all.truncate([1, 2, 0][searches.fetch_add(1, Ordering::Relaxed) % 3]);
			all
		}),
		connect: Box::new(move |address, _| match world.line {
			_ if address == Some(HERE.to_string().as_str()) => Ok(device(&console, Link::Net, |_, reply| reply)),
			_ if let Some(address) = address => {
				thread::sleep(Duration::from_secs(1));
				Err(Error::Disconnected(format!("no answer at {address}")))
			}
			Line::Works => Ok(device(&console, Link::Usb, |_, reply| reply)),
			Line::Old => Ok(device(&console, Link::Usb, old)),
			Line::Net | Line::Nothing => Err(Error::Disconnected("no console".into())),
			Line::Denied => Err(Error::PermissionDenied("/dev/ttyACM0".into())),
			Line::Busy => Err(Error::Busy("/dev/ttyACM0".into())),
			Line::Silent => Err(Error::Timeout("/dev/ttyACM0".into())),
		}),
		usb: Box::new(move |report| watch(world.usb, watched, report)),
		sound: Box::new(move |_| {
			if world.sound {
				Ok(None)
			} else {
				Err(AudioError::Missing)
			}
		}),
		// One save that the daemon could not bring to the console.
		daemon: Arc::new(|| {
			Some(vitad::Status {
				version: String::new(),
				consoles: Vec::new(),
				failed_uploads: vec![vitad::FailedUpload {
					path: "ux0:data/notes/list.txt".into(),
					file: std::env::temp_dir().join("vita-desktop-demo/list.txt"),
				}],
			})
		}),
		captures: std::env::temp_dir().join("vita-desktop-demo"),
		settings: std::env::temp_dir().join("vita-desktop-demo/files"),
		copies: std::env::temp_dir().join("vita-desktop-demo/copies"),
		open: Arc::new(open_with_system),
	})
}

/// Answer like VitaCompanion 1.08.
fn old(line: &str, reply: Result<String>) -> Result<String> {
	match line {
		"version" => Ok("vitacompanion 1.08\n".into()),
		"help" => Ok(reply?.replace("panel", "beep")),
		_ => reply,
	}
}

/// `usb video` brings the video plugin, as on a console that has it.
fn watch(usb: Option<Usb>, console: State, mut report: UsbReport) {
	if !report(usb) || usb.is_none_or(|usb| usb.product != Usb::COMPANION) {
		return;
	}
	thread::spawn(move || {
		while !console.lock().commands.iter().any(|c| c == "usb video") {
			thread::sleep(Duration::from_millis(100));
		}
		thread::sleep(Duration::from_secs(2));
		report(VIDEO);
	});
}

/// Installed applications. The names show that long ones and other scripts fit.
const APPS: [(&str, &str, &str); 9] = [
	("DEMO00001", "Harbour", "01.02"),
	("DEMO00002", "Night Train", "01.00"),
	("DEMO00003", "Paper Planes", "02.10"),
	("DEMO00004", "星の旅", "01.00"),
	(
		"DEMO00005",
		"The Very Long Name of a Small Game About a Lighthouse and Its Keeper",
		"01.31",
	),
	("DEMO00006", "Zażółć Gęślą Jaźń", "00.90"),
	("DEMO00007", "Marbles", "01.05"),
	("DEMO00008", "Terminal", "03.00"),
	("VITASHELL", "VitaShell", "02.02"),
];

/// Bought ones have an encrypted picture, and a plain one for the home screen.
pub const BOUGHT: [&str; 2] = ["DEMO00001", "DEMO00005"];

/// Put the applications and the files on a simulated console.
pub fn fill(console: &State) {
	let mut console = console.lock();
	for (i, (id, name, version)) in APPS.iter().enumerate() {
		let folder = format!("ux0:app/{id}");
		// VitaShell is there already.
		let _ = console.mkdir(&folder);
		let _ = console.mkdir(&format!("{folder}/sce_sys"));
		let sfo = sfo(&[("APP_VER", version), ("TITLE", name), ("TITLE_ID", id)]);
		let _ = console.write(&format!("{folder}/sce_sys/param.sfo"), sfo);
		let mut own = icon(i as u8);
		if BOUGHT.contains(id) {
			let meta = format!("ur0:appmeta/{id}");
			let _ = console.mkdir("ur0:appmeta");
			let _ = console.mkdir(&meta);
			let _ = console.write(&format!("{meta}/icon0.png"), own.clone());
			// Not readable, like an encrypted one.
			own.iter_mut().for_each(|byte| *byte ^= 0xA5);
		}
		let _ = console.write(&format!("{folder}/sce_sys/icon0.png"), own);
	}
	files::fill(&mut console);
}

/// A `param.sfo` with these texts.
pub fn sfo(values: &[(&str, &str)]) -> Vec<u8> {
	let (mut table, mut keys, mut data) = (Vec::new(), Vec::new(), Vec::new());
	for (key, value) in values {
		table.extend((keys.len() as u16).to_le_bytes());
		table.extend([4, 2]);
		for field in [value.len() + 1, value.len() + 1, data.len()] {
			table.extend((field as u32).to_le_bytes());
		}
		keys.extend(key.bytes().chain([0]));
		data.extend(value.bytes().chain([0]));
	}
	keys.resize(keys.len().next_multiple_of(4), 0);
	let start = 20 + table.len();
	let mut out = b"\0PSF\x01\x01\0\0".to_vec();
	for field in [start, start + keys.len(), values.len()] {
		out.extend((field as u32).to_le_bytes());
	}
	[out, table, keys, data].concat()
}

/// A picture of two colours with a palette, as the console wants it.
pub fn icon(number: u8) -> Vec<u8> {
	let mut out = Vec::new();
	let mut encoder = png::Encoder::new(&mut out, 128, 128);
	encoder.set_color(png::ColorType::Indexed);
	encoder.set_depth(png::BitDepth::Eight);
	let base = [40 + number * 13, 90 + number * 7, 150 - number * 9];
	encoder.set_palette([base, base.map(|c| c + 60)].concat());
	let pixels: Vec<u8> = (0..128 * 128)
		.map(|i| u8::from((i % 128 + i / 128 * 2) % 192 < 64))
		.collect();
	// Writing to memory does not fail.
	if let Ok(mut writer) = encoder.write_header() {
		let _ = writer.write_image_data(&pixels);
	}
	out
}

/// A connection to a simulated console. `answer` may change what it says to a line of commands.
pub fn device(
	console: &State,
	link: Link,
	answer: impl Fn(&str, Result<String>) -> Result<String> + Send + 'static,
) -> Box<dyn Vita> {
	let mut inner = Memory::new(console.clone());
	inner.link = link;
	Box::new(Device::new(Slow {
		inner,
		console: console.clone(),
		cancel: None,
		answer: Box::new(answer),
	}))
}

/// The simulated console says that it uninstalled an application, and keeps its folder.
fn remove(console: &mut vita_link::sim::Console, path: &str) {
	let inside = console
		.list(path)
		.unwrap_or_default()
		.into_iter()
		.map(|node| node.path.clone());
	for path in inside.collect::<Vec<_>>() {
		remove(console, &path);
	}
	let _ = console.remove(path);
}

type Answer = Box<dyn Fn(&str, Result<String>) -> Result<String> + Send>;

/// The simulated console at about the speed of a cable, so that progress shows and can be cancelled.
struct Slow {
	inner: Memory,
	console: State,
	cancel: Option<Cancel>,
	answer: Answer,
}

impl Slow {
	/// USB does not tell when a file was changed.
	fn dated(&self, entry: Entry) -> Entry {
		let modified = entry.modified.filter(|_| self.inner.link == Link::Net);
		Entry { modified, ..entry }
	}
}

const PIECE: u64 = 1 << 18;
const PIECE_TIME: Duration = Duration::from_millis(20);

impl Transport for Slow {
	fn link(&self) -> Link {
		self.inner.link()
	}

	fn address(&self) -> String {
		self.inner.address()
	}

	fn max_command(&self) -> usize {
		self.inner.max_command()
	}

	fn list(&mut self, path: &str) -> Result<Vec<Entry>> {
		let entries = self.inner.list(path)?;
		Ok(entries.into_iter().map(|entry| self.dated(entry)).collect())
	}

	fn stat(&mut self, path: &str) -> Result<Entry> {
		let entry = self.inner.stat(path)?;
		Ok(self.dated(entry))
	}

	fn get(&mut self, path: &str, offset: u64, len: u64, sink: &mut dyn Write) -> Result<u64> {
		let mut got = 0;
		while got < len {
			if self.cancel.as_ref().is_some_and(|c| c()) {
				return Err(Error::Cancelled);
			}
			let piece = PIECE.min(len - got);
			let read = self.inner.get(path, offset + got, piece, sink)?;
			got += read;
			thread::sleep(PIECE_TIME.mul_f64(read as f64 / PIECE as f64));
			if read < piece {
				break;
			}
		}
		Ok(got)
	}

	fn put(&mut self, path: &str, size: u64, source: &mut dyn Read, sent: &mut dyn FnMut(u64)) -> Result<()> {
		let mut data = Vec::new();
		while (data.len() as u64) < size {
			if self.cancel.as_ref().is_some_and(|c| c()) {
				return Err(Error::Cancelled);
			}
			let piece = PIECE.min(size - data.len() as u64);
			if source.take(piece).read_to_end(&mut data)? == 0 {
				break;
			}
			sent(data.len() as u64);
			thread::sleep(PIECE_TIME);
		}
		self.inner.put(path, size, &mut data.as_slice(), &mut |_| {})
	}

	fn mkdir(&mut self, path: &str) -> Result<()> {
		self.inner.mkdir(path)
	}

	fn remove(&mut self, path: &str) -> Result<()> {
		self.inner.remove(path)
	}

	fn rename(&mut self, from: &str, to: &str) -> Result<()> {
		self.inner.rename(from, to)
	}

	fn command(&mut self, line: &str, wait: Duration) -> Result<String> {
		let reply = (self.answer)(line, self.inner.command(line, wait));
		if let (Ok(_), Some(id)) = (&reply, line.strip_prefix("uninstall ")) {
			remove(&mut self.console.lock(), &format!("ux0:app/{id}"));
		}
		reply
	}

	fn set_cancel(&mut self, cancel: Option<Cancel>) {
		self.cancel.clone_from(&cancel);
		self.inner.set_cancel(cancel);
	}
}
