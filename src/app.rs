//! The window: what it knows, what reaches it from the threads, and what is on every tab.

mod apps;
mod files;
mod fps;
mod glyph;
mod keys;
mod kit;
mod look;
mod motion;
mod questions;
mod rail;
mod screen;
mod setup;
mod sound;
mod transfers;
mod wifi;

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui::{
	Button, CentralPanel, Context, CursorIcon, Event as Input, Frame as Room, Id, Key, KeyboardShortcut, Margin,
	Modifiers, Panel, RawInput, RichText, Sides, TextWrapMode, Theme, Ui, Vec2, ViewportCommand, accesskit, vec2,
};
use eframe::{CreationContext, egui_wgpu, wgpu};
use vita_link::{Link, VitaPath};

use crate::audio::{AudioError, Player, Tap};
use crate::console::files::Download;
use crate::console::{Connect, Console, Job, Report, Target};
use crate::frame::Frame;
use crate::input::Controls;
use crate::record::{self, RecordError, Recorder};
use crate::state::usb::Usb;
use crate::state::{self, Camera, Facts, Port, Problem, Sound, VideoStart};
use crate::text::{self, StateLine};
use crate::video::paint::Painter;
use crate::video::{self, Listener, Viewer};

/// Takes the console that is on USB now, at every change. It answers `false` when nobody listens any more.
pub type UsbReport = Box<dyn FnMut(Option<Usb>) -> bool + Send>;

/// Opens the sound; `None` is silence that counts as sound, for the demo.
type OpenSound = Box<dyn Fn(&Tap) -> Result<Option<Player>, AudioError> + Send>;

type Daemon = Arc<dyn Fn() -> Option<vitad::Status> + Send + Sync>;

/// Opens a file with the system's program for it. `false`: there is none.
type OpenFile = Arc<dyn Fn(&Path) -> bool + Send + Sync>;

/// Everything outside the window. `--demo` and the tests have their own.
pub struct Backend {
	/// The console's camera.
	pub camera: video::Open,
	/// VitaCompanion.
	pub connect: Connect,
	/// The console to connect to first.
	pub target: Target,
	/// Looks for consoles on Wi-Fi.
	pub find: wifi::Find,
	/// Starts to watch USB.
	pub usb: Box<dyn FnOnce(UsbReport)>,
	/// The console's sound.
	pub sound: OpenSound,
	/// What the daemon does, if it runs.
	pub daemon: Daemon,
	/// The folder for photos and recordings.
	pub captures: PathBuf,
	/// The file for what the Files tab remembers. Those for Wi-Fi, for the keys, for the mouse and for the motion are
	/// beside it.
	pub settings: PathBuf,
	/// The folder for copies that the system's programs open. Nothing else is in it.
	pub copies: PathBuf,
	/// Opens such a copy.
	pub open: OpenFile,
}

/// What the threads tell the window.
enum Event {
	Usb(Option<Usb>),
	Camera(Camera),
	Sound(Sound),
	/// The desktop changed to light or dark. The window library tells it on other systems.
	#[cfg(target_os = "linux")]
	Theme(Theme),
	/// The desktop asks for less motion, or no longer.
	#[cfg(target_os = "linux")]
	Calm(bool),
	Ffmpeg(bool),
	/// The recording began.
	Started(Result<(), RecordError>),
	/// The recording is a file now.
	Recorded(Result<PathBuf, RecordError>),
	/// A photo or a screenshot is a file now.
	Saved(Result<PathBuf, RecordError>),
	Console(Report),
	/// The user chose these files or folders to send, to this folder if it is not the usual one.
	Picked(Vec<PathBuf>, Option<VitaPath>),
	/// The user chose the folder on this computer for these, or none.
	Target(Download, Option<PathBuf>),
	/// The user chose this in a dialog about the console of the connection with this number.
	About(u64, Box<Event>),
	/// The system has no program for the copy with this name.
	NotOpened(String),
	/// The consoles on Wi-Fi that answered a search.
	Found(Vec<vita_link::net::Found>),
	/// The settings cannot be written.
	NotSaved(String),
	Daemon(Option<vitad::Status>),
}

/// How a thread tells the window something.
#[derive(Clone)]
struct Tell {
	events: Sender<Event>,
	ctx: Context,
}

impl Tell {
	/// `false` when the window is gone.
	fn send(&self, event: Event) -> bool {
		let open = self.events.send(event).is_ok();
		self.ctx.request_repaint();
		open
	}

	/// Do something slow on a thread of its own.
	fn run(&self, job: impl FnOnce() -> Event + Send + 'static) {
		let tell = self.clone();
		thread::spawn(move || tell.send(job()));
	}
}

/// The recording that runs. The camera thread feeds it.
type Slot = Arc<Mutex<Option<Recorder>>>;

fn lock(slot: &Slot) -> MutexGuard<'_, Option<Recorder>> {
	slot.lock().unwrap_or_else(PoisonError::into_inner)
}

struct CameraThread {
	tell: Tell,
	recorder: Slot,
}

impl Listener for CameraThread {
	fn camera(&mut self, camera: Camera) {
		self.tell.send(Event::Camera(camera));
	}

	fn picture(&mut self, frame: &Frame) {
		if let Some(recorder) = &*lock(&self.recorder) {
			recorder.push(frame);
		}
	}

	fn draw(&mut self) {
		self.tell.ctx.request_repaint();
	}
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
	Screen,
	Files,
	Apps,
	Transfers,
	Setup,
}

/// A little longer than from one picture of the console to the next.
const PICTURE: Duration = Duration::from_millis(34);

/// F11 shows the desktop on macOS and never comes here.
const FULL_SCREEN: KeyboardShortcut = if cfg!(target_os = "macos") {
	KeyboardShortcut::new(Modifiers::CTRL.plus(Modifiers::MAC_CMD), Key::F)
} else {
	KeyboardShortcut::new(Modifiers::NONE, Key::F11)
};

const TABS: [(Tab, Key); 5] = [
	(Tab::Screen, Key::Num1),
	(Tab::Files, Key::Num2),
	(Tab::Apps, Key::Num3),
	(Tab::Transfers, Key::Num4),
	(Tab::Setup, Key::Num5),
];

impl Tab {
	/// Its place on the rail.
	fn number(self) -> usize {
		TABS.iter().position(|(tab, _)| *tab == self).unwrap_or_default()
	}
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Recording {
	Off,
	Starting,
	On(Instant),
	Ending,
}

/// What the user can do about a problem right here.
#[derive(Clone, Copy)]
enum Remedy {
	StartVideo,
	Restart,
	CopyRule,
	/// Whatever [`App::wifi_buttons`] offers.
	Wifi,
}

/// Pictures a second, counted anew every second.
struct Rate {
	since: Instant,
	count: u64,
	fps: Option<u32>,
}

impl Rate {
	fn new(count: u64) -> Self {
		Self {
			since: Instant::now(),
			count,
			fps: None,
		}
	}

	fn update(&mut self, count: u64, now: Instant) {
		let passed = now.saturating_duration_since(self.since).as_secs_f64();
		if passed >= 1.0 {
			let fps = (count.saturating_sub(self.count) as f64 / passed).round() as u32;
			(self.since, self.count, self.fps) = (now, count, Some(fps));
		}
	}
}

/// The last message: what it says, and the file it is about.
#[derive(Default)]
struct Message {
	text: String,
	file: Option<PathBuf>,
	/// It is about what is being typed in the Files tab.
	typed: bool,
}

/// The window.
pub struct App {
	tell: Tell,
	inbox: Receiver<Event>,
	facts: Facts,
	/// The problem of the last look; the log has it.
	problem: Option<Problem>,
	viewer: Viewer,
	console: Console,
	sound: sound::Handle,
	tap: Tap,
	recorder: Slot,
	recording: Recording,
	captures: PathBuf,
	daemon: Daemon,
	/// Another program sends files, so the console takes no input.
	paused: bool,
	rate: Rate,
	tab: Tab,
	/// How many places down the rail the last change of the tab went.
	way: isize,
	motion: motion::Switch,
	message: Message,
	log: Vec<String>,
	/// The Set-up tab opens at the log.
	show_log: bool,
	questions: VecDeque<questions::Question>,
	/// The first question, once it was on the window.
	shown: Option<questions::Shown>,
	/// While there are questions: what had the focus before them, if anything had.
	before: Option<Option<Id>>,
	/// The tab that was opened by a shortcut takes the focus.
	focus_tab: bool,
	screen: screen::Screen,
	keys: keys::Table,
	fps: fps::Fps,
	files: files::Files,
	open_file: OpenFile,
	apps: apps::Apps,
	transfers: transfers::Transfers,
	wifi: wifi::Wifi,
	/// Photos and screenshots that are being written.
	saves: usize,
	/// The window closes as soon as nothing would be lost.
	quit: bool,
	/// How pictures reach the screen; set once, with the first picture of the window.
	present: Option<wgpu::PresentMode>,
}

impl App {
	/// Open the window's parts and start the threads. Without a theme, it is the system's.
	pub fn new(cc: &CreationContext<'_>, backend: Backend, theme: Option<Theme>) -> Self {
		let ctx = &cc.egui_ctx;
		look::apply(ctx);
		let (events, inbox) = channel();
		let tell = Tell {
			events,
			ctx: ctx.clone(),
		};
		if let Some(theme) = theme {
			ctx.set_theme(theme);
		}
		if !cfg!(test) {
			look::follow_system(&tell, theme.is_none());
		}
		if let Some(render) = &cc.wgpu_render_state {
			let painter = Painter::new(&render.device, render.target_format);
			render.renderer.write().callback_resources.insert(painter);
		}
		let recorder = Slot::default();
		let camera = CameraThread {
			tell: tell.clone(),
			recorder: recorder.clone(),
		};
		let (reports, usb) = (tell.clone(), tell.clone());
		(backend.usb)(Box::new(move |console| usb.send(Event::Usb(console))));
		tell.run(|| Event::Ffmpeg(record::available()));
		let tap = Tap::new();
		let mut wifi = wifi::Wifi::new(tell.clone(), backend.find, backend.settings.with_file_name("wifi"));
		// The command line knows better.
		wifi.start &= backend.target == Target::Usb;
		let mut app = Self {
			inbox,
			facts: Facts {
				wifi: match backend.target {
					Target::Wifi(address) => state::Wifi::On(address),
					Target::Usb | Target::Named(_) => state::Wifi::Off,
				},
				..Facts::default()
			},
			problem: None,
			viewer: Viewer::new(backend.camera, camera),
			console: Console::new(backend.connect, backend.target, move |report| {
				reports.send(Event::Console(report));
			}),
			sound: sound::Handle::new(
				backend.sound,
				tap.clone(),
				tell.clone(),
				backend.settings.with_file_name("sound"),
			),
			tap,
			recorder,
			recording: Recording::Off,
			captures: backend.captures,
			daemon: backend.daemon,
			paused: false,
			rate: Rate::new(0),
			tab: Tab::Screen,
			way: 0,
			motion: motion::Switch::new(backend.settings.with_file_name("motion")),
			message: Message::default(),
			log: Vec::new(),
			show_log: false,
			questions: VecDeque::new(),
			shown: None,
			before: None,
			focus_tab: false,
			screen: screen::Screen::default(),
			keys: keys::Table::new(&backend.settings),
			fps: fps::Fps::new(ctx, backend.settings.with_file_name("mouse")),
			files: files::Files::new(backend.settings, backend.copies),
			open_file: backend.open,
			apps: apps::Apps::default(),
			transfers: transfers::Transfers::default(),
			wifi,
			saves: 0,
			quit: false,
			present: look::present_mode(cc),
			tell,
		};
		app.note(&text::started());
		app
	}

	/// The console's inputs, for the pads.
	pub fn controls(&self) -> &Arc<Controls> {
		&self.console.controls
	}

	/// Tell the user something. It stays until the next message, and in the log.
	fn say(&mut self, text: impl Into<String>) {
		let text = text::name(&text.into());
		self.note(&text);
		self.message = Message {
			text,
			..Message::default()
		};
	}

	fn say_saved(&mut self, file: PathBuf) {
		self.say(text::saved(&file));
		self.message.file = Some(file);
	}

	/// Write a picture on a thread of its own. The window stays open until it is done.
	fn save(&mut self, write: impl FnOnce(&Path) -> Result<PathBuf, RecordError> + Send + 'static) {
		self.saves += 1;
		let dir = self.captures.clone();
		self.tell.run(move || Event::Saved(write(&dir)));
	}

	/// Add a line to the log.
	fn note(&mut self, text: &str) {
		const LINES: usize = 500;
		if self.log.len() == LINES {
			self.log.remove(0);
		}
		// Texts from outside are shorter already. A list of paths may be this long.
		let text = text::cut(text, 1000);
		self.log
			.push(format!("{} {text}", jiff::ZonedDateTime::now().strftime("%H:%M:%S")));
	}

	fn event(&mut self, event: Event) {
		match event {
			Event::Usb(usb) => {
				(self.facts.usb, self.facts.since) = (usb, Some(Instant::now()));
				let product = usb.map(|usb| usb.product);
				match product {
					Some(Usb::VIDEO) => self.facts.video = VideoStart::No,
					Some(_) => self.facts.played = false,
					// `usb video` itself takes the console off USB. Any other time, the next one was not asked yet.
					None if !self.facts.video_starts(Instant::now()) => self.facts.video = VideoStart::No,
					None => {}
				}
				self.console.look(product == Some(Usb::VIDEO));
				let port = usb.is_some_and(Usb::has_port);
				self.wifi.cable = port && self.facts.wifi != state::Wifi::Off;
				if std::mem::take(&mut self.wifi.start)
					&& !port
					&& let Some(last) = self.wifi.settings.last
				{
					self.connect_wifi(last);
				}
			}
			Event::Camera(camera) => {
				if matches!(camera, Camera::Playing(_)) {
					self.facts.played = true;
					self.rate = Rate::new(self.viewer.latest.count().0);
				}
				self.facts.camera = camera;
			}
			Event::Sound(sound) => self.facts.sound = sound,
			#[cfg(target_os = "linux")]
			Event::Theme(theme) => self.tell.ctx.set_theme(theme),
			#[cfg(target_os = "linux")]
			Event::Calm(calm) => self.motion.calm = calm,
			Event::Ffmpeg(found) => self.facts.ffmpeg = Some(found),
			Event::Started(Ok(())) => {
				self.facts.ffmpeg = Some(true);
				self.recording = Recording::On(Instant::now());
			}
			Event::Started(Err(e)) => {
				self.recording = Recording::Off;
				if e == RecordError::NoFfmpeg {
					self.facts.ffmpeg = Some(false);
					let words = text::problem(&Problem::NoFfmpeg);
					self.say(format!("{} {}", words.what, words.fix));
				} else {
					self.say(text::not_recorded(&e.to_string(), &[]));
				}
			}
			Event::Recorded(result) => {
				self.recording = Recording::Off;
				// The window stays open for the bad news.
				self.quit &= result.is_ok();
				match result {
					Ok(file) => self.say_saved(file),
					Err(RecordError::Failed { reason, kept }) => self.say(text::not_recorded(&reason, &kept)),
					Err(e) => self.say(text::not_recorded(&e.to_string(), &[])),
				}
			}
			Event::Saved(result) => {
				self.saves -= 1;
				self.quit &= result.is_ok();
				match result {
					Ok(file) => self.say_saved(file),
					Err(e) => self.say(text::not_saved(&e.to_string())),
				}
			}
			Event::Console(report) => self.report(report),
			Event::Picked(paths, to) => self.receive(paths, to),
			Event::Target(download, to) => {
				let open = self.transfers.chosen(&download);
				match to {
					Some(to) if open => self.fetch(Download { to, ..download }),
					Some(_) => self.say(text::DIALOG_ENDED),
					None => {}
				}
			}
			Event::About(number, event) if number == self.console.known() => self.event(*event),
			Event::About(_, event) => {
				if let Event::Target(download, _) = *event {
					self.transfers.chosen(&download);
				}
				self.say(text::OTHER_CONNECTION);
			}
			Event::NotOpened(name) => self.say(text::no_program(&name)),
			Event::Found(found) => self.wifi.found(found),
			Event::NotSaved(why) => self.say(text::not_saved(&why)),
			Event::Daemon(status) => self.transfers.daemon = status,
		}
	}

	fn report(&mut self, report: Report) {
		match report {
			Report::Port(port, number) => {
				self.console.shows(number);
				match &port {
					Port::Ready(info) => {
						let line = text::companion(info);
						self.note(&line);
						self.console.send(Job::Apps);
						self.files.arrived(&info.partitions);
						if let (state::Wifi::On(address), Link::Net) = (&self.facts.wifi, info.link) {
							self.wifi.works(*address);
						}
						self.close_wifi(info.link);
					}
					_ => {
						self.apps.forget();
						self.files.forget();
						// The next one can be another one, so nothing that was asked is about it.
						if self.facts.info().is_some() {
							self.forget_questions();
						}
					}
				}
				(self.facts.port, self.facts.since) = (port, Some(Instant::now()));
			}
			Report::NoAnswer(address, why, silent) => self.no_answer(address, why, silent),
			Report::Paused(paused) => self.paused = paused,
			// A late answer changes nothing: the picture came already, or went again.
			Report::VideoAsked if self.facts.video != VideoStart::Wanted => {}
			Report::VideoAsked => {
				self.facts.video = VideoStart::Asked(Instant::now());
				self.note(text::VIDEO_STARTS);
			}
			Report::VideoRefused => self.facts.video = VideoStart::Refused,
			Report::VideoNotAsked(why) => {
				self.facts.video = VideoStart::No;
				self.say(why);
			}
			Report::Dark(dark) => self.screen.dark = dark,
			Report::Apps(ids) => self.apps.list(ids),
			Report::App(app) => {
				self.files.named(&app.id, &app.name);
				self.apps.read(&self.tell.ctx, app);
			}
			Report::Package(package) => self.package(package),
			Report::Step(id, step) => self.step(id, step),
			Report::Listed(ticket, items) => self.listed(ticket, items),
			Report::Counted(ticket, tally) => self.count_told(ticket, tally),
			Report::Seen(number, want, look) => {
				if number == self.console.known() {
					self.seen(want, look);
				}
			}
			Report::Places(places) => self.files.places(places),
			Report::Changed(folder, name, text) => self.changed(&folder, name, text),
			Report::Screenshot(png) => self.save(move |dir| record::screenshot(&png, dir)),
			Report::Note(text) => self.note(&text),
			Report::Done(text) | Report::Failed(text) => self.say(text),
		}
	}

	/// Bring everything up to the present: time passes without events.
	fn refresh(&mut self, ctx: &Context) {
		let now = Instant::now();
		if self.message.typed && !self.files.types() {
			self.message = Message::default();
		}
		self.prefer_cable();
		if let Camera::Playing(last) = &mut self.facts.camera {
			let (count, at) = self.viewer.latest.count();
			*last = at.unwrap_or(*last);
			self.rate.update(count, now);
		}
		// The camera is open only while somebody watches or records.
		let there = self.facts.usb.is_some_and(|usb| usb.product == Usb::VIDEO);
		let watch = there && (self.tab == Tab::Screen || self.recording != Recording::Off);
		self.viewer.show(watch.then_some(self.screen.size));
		self.sound.want(there, watch, ctx.input(|i| i.raw.focused));
		if matches!(self.recording, Recording::On(_)) && !lock(&self.recorder).as_ref().is_some_and(Recorder::alive) {
			self.stop_recording();
		}
		let problem = self.facts.problem(now);
		if self.problem != problem {
			if let Some(problem) = &problem {
				self.note(&text::problem(problem).what);
			}
			self.problem = problem;
		}
		if self.facts.waits(now) || self.recording != Recording::Off {
			ctx.request_repaint_after(Duration::from_secs(1));
		}
	}

	/// The user wants to close the window: first make sure that nothing is lost.
	fn close(&mut self, ctx: &Context) {
		let done = self.recording == Recording::Off && self.saves == 0;
		if ctx.input(|i| i.viewport().close_requested()) {
			if !self.quit && self.transfers.unfinished() {
				ctx.send_viewport_cmd(ViewportCommand::CancelClose);
				return self.ask_to_quit();
			}
			if done {
				self.let_go();
				// `on_exit` may have to wait for the console. Wayland cannot hide a window.
				return ctx.send_viewport_cmd(ViewportCommand::Visible(false));
			}
			ctx.send_viewport_cmd(ViewportCommand::CancelClose);
			self.quit = true;
		}
		if self.quit && done {
			ctx.send_viewport_cmd(ViewportCommand::Close);
		} else if self.quit && matches!(self.recording, Recording::On(_)) {
			self.stop_recording();
		}
	}

	/// The keys that work everywhere.
	fn shortcuts(&mut self, ctx: &Context, full: bool) {
		let pressed = |modifiers, key| pressed(ctx, modifiers, key);
		// There it gives a file another name.
		if self.tab != Tab::Files && pressed(Modifiers::NONE, Key::F2) {
			self.photo();
		}
		if pressed(Modifiers::NONE, Key::F3) {
			self.record();
		}
		if pressed(FULL_SCREEN.modifiers, FULL_SCREEN.logical_key) || full && pressed(Modifiers::NONE, Key::Escape) {
			self.open_tab(Tab::Screen);
			ctx.send_viewport_cmd(ViewportCommand::Fullscreen(!full));
		}
		if pressed(Modifiers::COMMAND, Key::Q) {
			ctx.send_viewport_cmd(ViewportCommand::Close);
		}
		if self.tab != Tab::Files && pressed(Modifiers::COMMAND, Key::O) {
			self.transfers.pick(transfers::Pick::Files(None));
		}
		for (tab, key) in TABS {
			if pressed(Modifiers::COMMAND, key) {
				if full {
					ctx.send_viewport_cmd(ViewportCommand::Fullscreen(false));
				}
				self.open_tab(tab);
				// The picture takes the focus itself.
				self.focus_tab = tab != Tab::Screen || !self.facts.playing(Instant::now());
			}
		}
	}

	fn open_tab(&mut self, tab: Tab) {
		if tab != self.tab {
			self.way = tab.number().cast_signed() - self.tab.number().cast_signed();
		}
		self.tab = tab;
		self.screen.take_focus();
		self.files.take_focus();
	}

	fn state_line(&self) -> StateLine {
		let now = Instant::now();
		let playing = self.facts.playing(now);
		StateLine {
			link: self.link_kind(),
			starting: self.facts.video_starts(now),
			video: playing.then(|| self.viewer.latest.size()).flatten(),
			rate: self.rate.fps,
			recording: match self.recording {
				Recording::On(since) => Some(now.saturating_duration_since(since)),
				_ => None,
			},
			paused: self.paused || self.transfers.running().is_some(),
		}
	}

	/// How the console is reached, if it is.
	fn link_kind(&self) -> Option<Link> {
		let usb = self.facts.usb.is_some().then_some(Link::Usb);
		usb.or(self.facts.info().map(|info| info.link))
	}

	/// The problem, unless the tab itself shows it, and the last message.
	fn bottom(&mut self, ui: &mut Ui) {
		let elsewhere = match self.tab {
			Tab::Screen => !self.facts.playing(Instant::now()),
			Tab::Setup => true,
			Tab::Files | Tab::Apps | Tab::Transfers => false,
		};
		if let Some(problem) = self.problem.clone().filter(|_| !elsewhere) {
			let words = text::problem(&problem);
			// It is in the middle of these, when they have nothing else to show.
			let there = matches!(self.tab, Tab::Files | Tab::Apps) && self.facts.info().is_none();
			ui.horizontal_wrapped(|ui| {
				let board = look::board(ui);
				let colour = if problem.is_fault() { board.fault } else { board.silk };
				let what = ui.label(RichText::new(&*words.what).color(colour));
				live(ui, &what);
				if !words.fix.is_empty() {
					ui.label(words.fix);
				}
				if !(there && matches!(self.remedy(&problem), Some(Remedy::Wifi))) {
					self.remedy_button(ui, &problem);
				}
			});
		} else {
			// The buttons below keep their ids when a problem comes, or a click at that moment is lost.
			ui.skip_ahead_auto_ids(1);
		}
		let message = match (self.keys.asks(), self.transfers.running()) {
			(Some(asks), _) => asks,
			(_, Some(what)) if self.wifi.cable => format!("{} {}", text::buttons_paused(&what), text::CABLE_WAITS),
			(_, Some(what)) => text::buttons_paused(&what),
			(_, None) if self.paused => text::OTHERS_PAUSE.to_owned(),
			(_, None) => self.message.text.clone(),
		};
		let sides = Sides::new().shrink_left().wrap_mode(TextWrapMode::Wrap);
		let light = motion::fresh(ui.ctx(), Id::unique("message"), Id::unique(&message));
		sides.show(
			ui,
			|ui| {
				let message = motion::drawn(ui, Vec2::ZERO, light, |ui| ui.label(message));
				live(ui, &message);
			},
			|ui| {
				if kit::plain(ui, true, text::DETAILS).clicked() {
					self.open_tab(Tab::Setup);
					self.show_log = true;
				}
				if let Some(file) = &self.message.file
					&& kit::plain(ui, true, text::SHOW_IN_FOLDER).clicked()
				{
					open(file.parent().unwrap_or(file));
				}
			},
		);
	}

	fn remedy(&self, problem: &Problem) -> Option<Remedy> {
		match problem {
			Problem::CompanionOnly | Problem::VideoRefused => Some(Remedy::StartVideo),
			Problem::NoPicture if self.facts.info().is_some() => Some(Remedy::Restart),
			Problem::PortDenied(_) if cfg!(target_os = "linux") => Some(Remedy::CopyRule),
			Problem::NoConsole | Problem::NetworkOnly | Problem::NoAnswer(..) => Some(Remedy::Wifi),
			_ => None,
		}
	}

	fn remedy_button(&mut self, ui: &mut Ui, problem: &Problem) {
		let Some(remedy) = self.remedy(problem) else { return };
		let name = match remedy {
			Remedy::StartVideo => text::START_VIDEO,
			Remedy::Restart => text::RESTART,
			Remedy::CopyRule => text::COPY_RULE,
			Remedy::Wifi => return self.wifi_buttons(ui),
		};
		if kit::button(ui, kit::Kind::Gold, true, Button::new(name)).clicked() {
			match remedy {
				Remedy::StartVideo => {
					self.facts.video = VideoStart::Wanted;
					self.console.send(Job::StartVideo(Instant::now()));
				}
				Remedy::Restart => self.ask_to_restart(),
				Remedy::CopyRule => self.copy(text::UDEV_RULE),
				Remedy::Wifi => {}
			}
		}
	}

	fn copy(&mut self, text: &str) {
		self.tell.ctx.copy_text(text.to_owned());
		self.say(text::COPIED);
	}
}

impl eframe::App for App {
	fn raw_input_hook(&mut self, ctx: &Context, input: &mut RawInput) {
		let line = ctx.options(|o| o.input_options.line_scroll_speed);
		motion::wheel(input, line, self.motion.on());
	}

	fn logic(&mut self, ctx: &Context, frame: &mut eframe::Frame) {
		if let Some(present_mode) = self.present.take() {
			frame.set_wgpu_surface_config(egui_wgpu::SurfaceConfig {
				present_mode,
				..egui_wgpu::SurfaceConfig::LOW_LATENCY
			});
		}
		// While the picture plays, a motion goes with its frames, and draws its own only when they stay away.
		let plays = self.tab == Tab::Screen && self.facts.playing(Instant::now());
		let every = if plays { PICTURE } else { Duration::ZERO };
		motion::begin(ctx, self.motion.on().then_some(every));
		while let Ok(event) = self.inbox.try_recv() {
			self.event(event);
		}
		self.refresh(ctx);
		self.close(ctx);
		if ctx.input(|i| i.viewport().visible() == Some(false) || !i.raw.focused) {
			// Nothing may be drawn, so nothing else would notice that the focus is gone. Wayland tells only the focus.
			self.let_go();
			self.keys.cancel();
		}
	}

	fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
		let ctx = ui.ctx().clone();
		let full = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
		if self.tab == Tab::Setup && self.questions.is_empty() {
			self.take_key(&ctx);
		} else {
			self.keys.cancel();
		}
		let window = ctx.input(|i| i.focused);
		self.fps_keys(&ctx, window);
		if self.questions.is_empty() {
			self.shortcuts(&ctx, full);
		}
		if self.tab != Tab::Screen {
			self.let_go();
		}
		if self.tab != Tab::Files {
			self.files_hidden();
		}
		if full {
			// The ground is black in both themes.
			ui.set_style(ctx.style_of(Theme::Dark));
			self.screen_tab(ui, full, window);
		} else {
			let mask = Room::new().fill(look::board(ui).mask);
			Panel::left("rail")
				.exact_size(rail::width(ui.max_rect().width()))
				.resizable(false)
				.show_separator_line(false)
				.frame(mask)
				.show(ui, |ui| self.rail(ui));
			let margin = Margin {
				left: 2,
				right: 8,
				top: 6,
				bottom: 6,
			};
			let bottom = Panel::bottom("bottom")
				.show_separator_line(false)
				.frame(mask.inner_margin(margin))
				.show(ui, |ui| self.bottom(ui));
			// It has the height of the last pass, so a line that comes pushes the buttons out of the window for one.
			if bottom.response.rect.bottom() > ctx.content_rect().bottom() {
				ctx.request_discard("the bottom panel grew");
			}
			let margin = Margin {
				right: 8,
				top: 8,
				..Margin::ZERO
			};
			CentralPanel::no_frame()
				.frame(mask.inner_margin(margin))
				.show(ui, |ui| {
					let mut light = motion::fresh(&ctx, Id::unique("section"), Id::unique(self.tab.number()));
					if self.tab == Tab::Screen {
						// The picture is there at once.
						light = 1.0;
					}
					let aside = vec2(0.0, self.way.signum() as f32 * motion::ASIDE * (1.0 - light));
					let show = |ui: &mut Ui| match self.tab {
						Tab::Screen => self.screen_tab(ui, full, window),
						Tab::Files => self.files_tab(ui),
						Tab::Apps => self.apps_tab(ui),
						Tab::Transfers => self.transfers_tab(ui),
						Tab::Setup => self.setup_tab(ui),
					};
					kit::sheet(ui, |ui| motion::drawn(ui, aside, light, show));
				});
		}
		let light = kit::asks(&ctx, !self.questions.is_empty());
		self.ask(&ctx, light);
		self.drops(&ctx);
		kit::focus(&ctx, light);
		if self.fps.on {
			ctx.set_cursor_icon(CursorIcon::None);
		}
		self.choose_files(frame);
	}

	fn on_exit(&mut self) {
		let until = Instant::now() + crate::QUIT;
		self.console.close(until);
		if let Some(recorder) = lock(&self.recorder).take() {
			let _ = recorder.stop();
		}
		self.viewer.close(until);
		self.files.copies.clean();
	}
}

/// Whether a shortcut was pressed now. Its repeats are nothing.
fn pressed(ctx: &Context, modifiers: Modifiers, key: Key) -> bool {
	ctx.input_mut(|i| {
		let first = |e: &Input| matches!(e, Input::Key { key: k, repeat: false, .. } if *k == key);
		let first = i.events.iter().any(first);
		i.consume_key(modifiers, key) && first
	})
}

/// Read this out when it changes.
fn live(ui: &Ui, label: &eframe::egui::Response) {
	ui.ctx()
		.accesskit_node_builder(label.id, |node| node.set_live(accesskit::Live::Polite));
}

/// Open a folder in the system's file manager, or a file with the program for it. `false`: there is none.
pub fn open_with_system(path: &Path) -> bool {
	let program = match () {
		() if cfg!(windows) => "explorer",
		() if cfg!(target_os = "macos") => "open",
		() => "xdg-open",
	};
	// It is waited for, so that it leaves no zombie. Explorer always says that it failed.
	let status = Command::new(program).arg(path).status();
	status.is_ok_and(|status| status.success() || cfg!(windows))
}

/// Show a folder in the system's file manager.
fn open(folder: &Path) {
	let folder = folder.to_owned();
	thread::spawn(move || open_with_system(&folder));
}

#[cfg(test)]
mod tests;
