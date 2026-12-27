//! The one thread that talks to VitaCompanion. Inputs go first, then the folder that the user opens, then the jobs one by
//! one, then small things for what is on the window, then the names of the applications when nothing else is to do.

pub mod files;

use std::collections::{HashMap, VecDeque};
use std::fs::{self, File};
use std::io::{self, Read, Seek, Write};
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use eframe::egui::ColorImage;
use vita_formats::vpk::is_archive;
use vita_formats::{Finding, Level, Sfo, Vpk};
use vita_link::command::{Button, Input, Panel, UsbMode};
use vita_link::{
	Access, Cancel, Command, Entry, Error, Info, Link, Progress, TitleId, Vita, VitaPath, WriteOptions, ops,
};

use crate::files::{Area, Item, Kind, Tally, Want, locked};
use crate::input::{Controls, HOLD};
use crate::state::Port;
use crate::text;
use files::{Answer, Clash, Count, Download, Ended, Found, Look, Removal, Stamp, at};

/// Connects to the console with this address or name, or to the one on USB. The check ends the wait for one on USB.
pub type Connect = Box<dyn FnMut(Option<&str>, Cancel) -> Result<Box<dyn Vita>, Error> + Send>;

/// Which console it is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Target {
	/// The one on USB.
	#[default]
	Usb,
	/// The one that the command line names. Like the one on USB, it is looked for until it answers.
	Named(String),
	/// The one that the user chose on Wi-Fi. When it does not answer, the user decides what is next.
	Wifi(Ipv4Addr),
}

/// How often a console is looked for, and how often a quiet one is asked whether it is still there.
const LOOK: Duration = Duration::from_secs(3);
/// How long the end waits for a port that is being opened. To leave one takes some 300 ms.
const LEAVE: Duration = Duration::from_secs(1);
/// How often it is asked again while another program sends a file.
const PAUSED: Duration = Duration::from_millis(500);
/// How often something small is read before it counts as unreadable.
const TRIES: u8 = 3;
/// The most findings that go to the window, which lays all of them out in each pass. A file can have one for each of
/// its parts.
pub const FINDINGS: usize = 100;
/// The time between two reports of progress.
const REPORT: Duration = Duration::from_millis(50);
/// Far more than an icon of 128 x 128 pixels or a `param.sfo` has.
const SMALL_FILE: u64 = 1 << 20;
/// A small thing is read in pieces of this size, with input between them. Over Wi-Fi each piece is a new connection.
const PIECES: [(Link, u64); 2] = [(Link::Usb, 256 << 10), (Link::Net, 2 << 20)];

/// The number of a transfer, given by the window.
pub type Id = u64;

/// Something to do.
pub enum Job {
	/// Leave this console as it was found, and go to another one. What was queued before is done first.
	Connect(Target),
	/// List the installed applications.
	Apps,
	/// Start an application.
	Launch(TitleId),
	/// End an application.
	Quit(TitleId),
	/// Remove an application. The user was asked.
	Remove(TitleId),
	/// Read a package and say what is wrong with it.
	Inspect(PathBuf),
	/// Install a package. The user saw it like this and agreed to everything that there was to ask.
	Install(Id, Package, Arc<AtomicBool>),
	/// Send a file or folder.
	Send(Id, Upload, Arc<AtomicBool>),
	/// Copy files and folders to this computer.
	Fetch(Id, Download, Arc<AtomicBool>),
	/// Delete files and folders. The user saw them like this and agreed.
	Delete(Id, Removal, Arc<AtomicBool>),
	/// Create this folder.
	Folder(VitaPath),
	/// Give a file or folder this other name.
	Rename(VitaPath, VitaPath),
	/// See which of the places in [`Area::PLACES`] the console has.
	Places,
	/// Take a screenshot on the console.
	Screenshot,
	/// Start the video plugin. The user asked for it at that time.
	StartVideo(Instant),
	/// Turn the light of the console's panel off or on.
	Dark(bool),
	/// Unlock the console.
	Unlock,
	/// Restart the console. The user was asked.
	Restart,
}

/// A file or folder on its way to the console.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Upload {
	/// On this computer.
	pub from: PathBuf,
	/// The folder on the console.
	pub folder: VitaPath,
	/// The folder is created. Without it a missing one is an error: the user saw it, and it was renamed or deleted.
	pub create: bool,
	pub answer: Answer,
	/// The user saw what is unsafe about it. A file that can brick the console is refused all the same.
	pub accepted: bool,
}

/// What became of a transfer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
	/// It runs: the file, and the bytes of everything.
	Runs(String, Progress),
	/// It is done. Only a transfer of files names its entries.
	Done(Ended),
	/// This is there already, and the user has to decide about it. Nothing of it was replaced.
	Exists(Found),
	/// The files to delete are others than those that the user saw. Nothing was deleted.
	Recount(Tally),
	/// The user has to see the package like this first. Nothing was sent.
	Ask(Box<Package>),
	/// It has programs that are unsafe. Nothing was sent.
	Unsafe(Vec<Finding>),
	/// The user ended it.
	Cancelled,
	/// It failed.
	Failed(String),
}

/// An installed application.
#[derive(Debug, Clone, PartialEq)]
pub struct Installed {
	/// Its title ID.
	pub id: TitleId,
	/// Its name; empty until it was read.
	pub name: String,
	/// Its version.
	pub version: String,
	/// Its picture.
	pub icon: Option<ColorImage>,
}

/// A package on this computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Package {
	/// Where it is.
	pub path: PathBuf,
	/// The name of the application, or of the file.
	pub name: String,
	/// The title ID; empty when it has none.
	pub id: String,
	/// Its version.
	pub version: String,
	/// The version of the same application on the console, which would be replaced.
	pub installed: Option<String>,
	/// What the user should know.
	pub findings: Vec<Finding>,
}

impl Package {
	/// The worst of the findings.
	pub fn level(&self) -> Option<Level> {
		self.findings.iter().map(|f| f.level).max()
	}

	/// Whether there is something that the user has to agree to.
	pub fn asks(&self) -> bool {
		self.installed.is_some() || !self.findings.is_empty()
	}
}

/// What the thread tells the window.
#[derive(Debug, Clone, PartialEq)]
pub enum Report {
	/// Whether the console answers, and the number of this connection, which is 0 without one.
	Port(Port, u64),
	/// Nothing works at this address on Wi-Fi, for this reason, and it is not tried again. Whether it is just silent.
	NoAnswer(Ipv4Addr, String, bool),
	/// Another program sends a file through the daemon, and the console takes no input until that is done.
	Paused(bool),
	/// The console was asked to start the video plugin, and did not refuse.
	VideoAsked,
	/// It refused.
	VideoRefused,
	/// It could not be asked, for this reason.
	VideoNotAsked(String),
	/// Whether its panel is dark, after [`Job::Dark`].
	Dark(bool),
	/// The title IDs of all applications. Their names follow.
	Apps(Vec<TitleId>),
	/// One application, read.
	App(Installed),
	/// The result of [`Job::Inspect`], or why it is no package.
	Package(Result<Package, String>),
	/// A step of a transfer.
	Step(Id, Step),
	/// What is in a folder, for this listing.
	Listed(u64, Result<Vec<Item>, NotListed>),
	/// How much there is, for this count, and whether that is all.
	Counted(u64, Result<(Tally, bool), String>),
	/// What is in a file, read in the connection with this number.
	Seen(u64, Want, Look),
	/// The places that the console has.
	Places(Vec<Area>),
	/// Something in this folder was to change. The entry that has a new name, and what became of it in words.
	Changed(VitaPath, Option<String>, String),
	/// A screenshot, as the file that the console wrote.
	Screenshot(Vec<u8>),
	/// A line for the log.
	Note(String),
	/// A job is done.
	Done(String),
	/// A job failed.
	Failed(String),
}

/// Why there is no listing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotListed {
	/// The console has no such folder.
	Missing,
	/// Another program uses the console.
	Busy,
	/// Anything else, in words.
	Failed(String),
}

enum Message {
	/// There is input to send.
	Input,
	/// List this folder instead of the last one.
	List(u64, VitaPath),
	/// Count these instead of the last ones.
	Count(u64, Vec<VitaPath>),
	/// Look into these instead of the last ones, the first one first.
	Look(Vec<Want>),
	/// The look into a file is over.
	Looked,
	/// Read the names of these applications first.
	Names(Vec<TitleId>),
	/// The devices on USB changed. Whether the console sends video now.
	Usb(bool),
	/// A job for the console of this connection, or with 0 for any one.
	Job(u64, Job),
	Quit,
}

/// The handle of the thread.
pub struct Console {
	messages: Sender<Message>,
	stop: Arc<AtomicBool>,
	/// How often another console was asked for.
	moves: Arc<AtomicU64>,
	opens: Arc<AtomicBool>,
	owed: Arc<AtomicBool>,
	dark: Arc<AtomicBool>,
	/// The number of the newest listing, and of the newest count.
	listing: Arc<AtomicU64>,
	counting: AtomicU64,
	/// The number of the connection that the window shows; 0 while it shows none.
	known: AtomicU64,
	thread: Option<JoinHandle<()>>,
	/// The inputs, for the window and the pads.
	pub controls: Arc<Controls>,
}

impl Console {
	/// Start the thread. It looks for the console by itself.
	pub fn new(connect: Connect, target: Target, report: impl Fn(Report) + Send + Sync + 'static) -> Self {
		let (messages, inbox) = channel();
		let wake = messages.clone();
		let controls = Arc::new(Controls::new(move || {
			let _ = wake.send(Message::Input);
		}));
		let [stop, opens, owed, dark] = [(); 4].map(|()| Arc::new(AtomicBool::new(false)));
		let [listing, moves] = [(); 2].map(|()| Arc::new(AtomicU64::new(0)));
		let worker = Worker {
			connect,
			target,
			gone: false,
			number: 1,
			report: Arc::new(report),
			messages: messages.clone(),
			inbox,
			controls: controls.clone(),
			stop: stop.clone(),
			moves: moves.clone(),
			moved: 0,
			opens: opens.clone(),
			vita: None,
			mark: None,
			port: Port::Unknown,
			input: false,
			paused: false,
			look: Instant::now(),
			jobs: VecDeque::new(),
			newest: listing.clone(),
			list: None,
			count: None,
			wants: Vec::new(),
			reading: None,
			looking: false,
			unread: VecDeque::new(),
			failed: Vec::new(),
			later: Vec::new(),
			tried: HashMap::new(),
			resting: false,
			video: None,
			owed: owed.clone(),
			dark: dark.clone(),
		};
		Self {
			messages,
			stop,
			moves,
			opens,
			owed,
			dark,
			listing,
			counting: AtomicU64::new(0),
			known: AtomicU64::new(0),
			thread: Some(thread::spawn(move || worker.run())),
			controls,
		}
	}

	/// Queue a job for the console that the window shows. It does nothing on the next one: that can be another console
	/// with the same files, and nothing tells them apart. While the window shows none, the job is for any.
	pub fn send(&self, job: Job) {
		if matches!(job, Job::Connect(_)) {
			self.moves.fetch_add(1, Ordering::Relaxed);
		}
		let _ = self.messages.send(Message::Job(self.known(), job));
	}

	/// The window shows the console of this connection now.
	pub fn shows(&self, number: u64) {
		self.known.store(number, Ordering::Relaxed);
	}

	/// The number of the connection that the window shows.
	pub fn known(&self) -> u64 {
		self.known.load(Ordering::Relaxed)
	}

	/// List a folder. Nobody waits for the last one any more. The number is in the answer.
	pub fn list(&self, path: VitaPath) -> u64 {
		let ticket = self.listing.fetch_add(1, Ordering::Relaxed) + 1;
		let _ = self.messages.send(Message::List(ticket, path));
		ticket
	}

	/// Count what is in these, and stop the last count. The number is in the answers.
	pub fn count(&self, paths: Vec<VitaPath>) -> u64 {
		let ticket = self.counting.fetch_add(1, Ordering::Relaxed) + 1;
		let _ = self.messages.send(Message::Count(ticket, paths));
		ticket
	}

	/// Look into these files, which are on the window now, and into no others.
	pub fn want(&self, wants: Vec<Want>) {
		let _ = self.messages.send(Message::Look(wants));
	}

	/// Read the names of these applications, which are on the window now, before the others.
	pub fn name(&self, ids: Vec<TitleId>) {
		let _ = self.messages.send(Message::Names(ids));
	}

	/// Look for the console now: a device came or went. `video` tells whether the console sends video.
	pub fn look(&self, video: bool) {
		let _ = self.messages.send(Message::Usb(video));
	}
}

impl Console {
	/// Let every button go, turn the panel on again and end the thread, by this time at the latest. A thread that has
	/// nothing to put right on the console is not waited for.
	pub fn close(&mut self, until: Instant) {
		self.stop.store(true, Ordering::Relaxed);
		let _ = self.messages.send(Message::Quit);
		let Some(thread) = self.thread.take() else { return };
		// Linux holds the end of the process for 30 s when a port is left open that nobody reads.
		let soon = until.min(Instant::now() + LEAVE);
		crate::wait_for(&thread, soon, || !self.opens.load(Ordering::Relaxed));
		crate::wait_for(&thread, until, || !self.owed.load(Ordering::Relaxed));
		if self.dark.load(Ordering::Relaxed) {
			eprintln!("{}", text::PANEL_STAYS_DARK);
		}
	}
}

impl Drop for Console {
	fn drop(&mut self) {
		self.close(Instant::now() + crate::QUIT);
	}
}

struct Worker {
	connect: Connect,
	target: Target,
	/// The console on Wi-Fi did not answer.
	gone: bool,
	/// The number of this connection, or of the next one.
	number: u64,
	report: Arc<dyn Fn(Report) + Send + Sync>,
	messages: Sender<Message>,
	inbox: Receiver<Message>,
	controls: Arc<Controls>,
	stop: Arc<AtomicBool>,
	/// How often another console was asked for, and how often the thread went to one.
	moves: Arc<AtomicU64>,
	moved: u64,
	/// A port is being opened.
	opens: Arc<AtomicBool>,
	vita: Option<Box<dyn Vita>>,
	/// What tells this console from another one that gets its address on Wi-Fi.
	mark: Option<Stamp>,
	port: Port,
	/// The console took the last input.
	input: bool,
	/// The window was told so.
	paused: bool,
	/// When to look for the console, or after it, again.
	look: Instant,
	jobs: VecDeque<(u64, Job)>,
	/// The number of the listing that somebody waits for.
	newest: Arc<AtomicU64>,
	list: Option<(u64, VitaPath)>,
	count: Option<Count>,
	/// Files to look into, and the one that is being read.
	wants: Vec<Want>,
	reading: Option<(Want, Vec<u8>)>,
	/// A look runs on a thread of its own.
	looking: bool,
	/// Applications whose name was not read yet, and how often that failed.
	unread: VecDeque<(TitleId, u8)>,
	/// The ones that failed. The next look tries them again, up to `TRIES` times.
	failed: Vec<(TitleId, u8)>,
	/// Files that failed just now, for the next look.
	later: Vec<Want>,
	/// How often these files failed.
	tried: HashMap<Want, u8>,
	/// Another program was busy when the last name was read. The next look ends the rest.
	resting: bool,
	/// When the video plugin was asked for last, or was seen to run. An older wish for it is done.
	video: Option<Instant>,
	/// The console is there, and something has to be put right on it before the thread ends.
	owed: Arc<AtomicBool>,
	/// The console's panel is dark.
	dark: Arc<AtomicBool>,
}

impl Worker {
	fn run(mut self) {
		loop {
			self.count_debts(false);
			let small = !self.unread.is_empty() || !self.looking && !self.wants.is_empty();
			let now = self.list.is_some() || self.count.is_some() || !self.jobs.is_empty();
			let turns = self.controls.turns_until();
			let busy = now || small && !self.resting && turns.is_none();
			let wait = if busy {
				Duration::ZERO
			} else {
				let next = turns.map_or(self.look, |end| end.min(self.look));
				next.saturating_duration_since(Instant::now())
			};
			let first = match self.inbox.recv_timeout(wait) {
				Ok(message) => Some(message),
				Err(RecvTimeoutError::Timeout) => None,
				Err(RecvTimeoutError::Disconnected) => Some(Message::Quit),
			};
			let more: Vec<_> = first.into_iter().chain(self.inbox.try_iter()).collect();
			for message in more {
				match message {
					Message::Input => {}
					Message::Usb(video) => {
						self.look = Instant::now();
						if video {
							self.video = Some(self.look);
						}
					}
					Message::Job(number, job) => {
						// One is enough, however long F5 is held.
						if matches!(job, Job::Places) {
							self.jobs.retain(|(_, job)| !matches!(job, Job::Places));
						}
						self.jobs.push_back((number, job));
					}
					Message::List(ticket, path) => self.list = Some((ticket, path)),
					Message::Count(ticket, paths) => {
						self.count = (!paths.is_empty()).then(|| Count::new(ticket, paths));
					}
					Message::Look(wants) => {
						self.reading = self.reading.take().filter(|(want, _)| wants.contains(want));
						self.later.retain(|want| wants.contains(want));
						self.wants = wants;
						self.wants.retain(|want| !self.later.contains(want));
					}
					Message::Looked => self.looking = false,
					Message::Names(ids) => {
						let (first, rest) = self.unread.drain(..).partition(|(id, _)| ids.contains(id));
						self.unread = first;
						self.unread.extend::<VecDeque<_>>(rest);
					}
					Message::Quit => return self.leave(),
				}
			}
			if self.look <= Instant::now() {
				self.look_for_console();
			}
			self.send_input();
			self.count_debts(false);
			if let Some((ticket, path)) = self.list.take() {
				self.list(ticket, &path);
			} else if self.count.is_some() {
				self.count();
			} else if let Some((number, job)) = self.jobs.pop_front() {
				self.work(number, job);
			} else if self.resting || self.controls.turns_until().is_some() {
				// Another program is busy, or the mouse turns the view and a small thing would hold it up.
			} else if !self.looking && !self.wants.is_empty() {
				self.read_piece();
			} else if let Some((id, tries)) = self.unread.pop_front() {
				self.read_app(id, tries);
			}
		}
	}

	fn is_dark(&self) -> bool {
		self.dark.load(Ordering::Relaxed)
	}

	/// Note what the window has to wait for when it closes. `sends` means that a part of a file may have to be deleted.
	fn count_debts(&self, sends: bool) {
		let owed = self.vita.is_some() && (sends || self.is_dark() || self.controls.holds());
		self.owed.store(owed, Ordering::Relaxed);
	}

	/// Leave the console as it was found.
	fn leave(&mut self) {
		self.controls.pause();
		self.send_input();
		self.light();
	}

	/// Turn the panel on again, if it is dark.
	fn light(&mut self) {
		if self.is_dark()
			&& let Some(vita) = &mut self.vita
			&& vita.run(&[Command::Panel(true)]).is_ok()
		{
			self.dark.store(false, Ordering::Relaxed);
		}
	}

	fn look_for_console(&mut self) {
		self.look = Instant::now() + LOOK;
		self.resting = false;
		if self.vita.is_some() {
			self.check();
			self.unread
				.extend(self.failed.extract_if(.., |(_, tries)| *tries < TRIES));
			self.wants.append(&mut self.later);
			return self.open_input();
		}
		if self.gone {
			return;
		}
		let address = match &self.target {
			Target::Usb => None,
			Target::Named(name) => Some(name.clone()),
			Target::Wifi(address) => Some(address.to_string()),
		};
		let (stop, moves, moved) = (self.stop.clone(), self.moves.clone(), self.moved);
		let cancel: Cancel = Arc::new(move || stop.load(Ordering::Relaxed) || moves.load(Ordering::Relaxed) != moved);
		self.opens
			.store(!matches!(self.target, Target::Wifi(_)), Ordering::Relaxed);
		let connected = (self.connect)(address.as_deref(), cancel).map(|mut vita| (vita.info(), vita));
		self.opens.store(false, Ordering::Relaxed);
		let error = match connected {
			Err(Error::Cancelled) => return,
			Ok((Ok(mut info), mut vita)) => {
				info.companion = text::short(&info.companion);
				self.mark = mark(vita.as_mut()).ok().filter(|_| info.link == Link::Net);
				self.mark = self.mark.filter(|mark| mark.modified.is_some());
				self.vita = Some(vita);
				if self.is_dark() {
					// It can be another console, and nobody asked for a dark panel on that one.
					self.light();
					(self.report)(Report::Dark(self.is_dark()));
				}
				// Before the word: a move of the mouse that comes between them is lost.
				self.start_input();
				return self.tell_port(Port::Ready(info));
			}
			// It takes commands, so the reason is worth more than "not connected".
			Ok((Err(Error::Disconnected(why)), _)) => Error::Io(io::Error::other(why)),
			Ok((Err(e), _)) | Err(e) => e,
		};
		match (&self.target, error) {
			(Target::Wifi(address), e) => {
				let silent = matches!(e, Error::Disconnected(_) | Error::Timeout(_));
				let why = text::sentence(&text::short(&e.to_string()));
				let report = Report::NoAnswer(*address, why, silent);
				self.gone = true;
				self.tell_port(Port::Unknown);
				(self.report)(report);
			}
			// No device on USB tells about this console, so the reason is all that the user gets.
			(Target::Named(_), Error::Disconnected(why)) => self.tell_port(Port::Failed(text::short(&why))),
			(_, e) => self.tell_port(port_of(&e)),
		}
	}

	/// Leave this console, and go to another one.
	fn go_to(&mut self, target: Target) {
		self.moved += 1;
		self.leave();
		(self.report)(Report::Dark(self.is_dark()));
		self.lost(&Error::Disconnected(String::new()));
		(self.target, self.gone) = (target, false);
		self.look_for_console();
	}

	fn tell_port(&mut self, port: Port) {
		if self.port != port {
			self.port = port.clone();
			let number = if matches!(port, Port::Ready(_)) { self.number } else { 0 };
			(self.report)(Report::Port(port, number));
		}
	}

	fn start_input(&mut self) {
		self.input = true;
		self.tell_paused(false);
		self.controls.start();
	}

	/// Input failed before. Does it work again?
	fn open_input(&mut self) {
		if self.input {
			return;
		}
		let Some(vita) = &mut self.vita else { return };
		match vita.run(&[Command::ReleaseAll]) {
			Ok(_) => self.start_input(),
			Err(e) => self.input_failed(&e),
		}
	}

	/// What the console holds now is not known. Nothing is sent until a look finds that it works again.
	fn input_failed(&mut self, why: &Error) {
		self.input = false;
		self.controls.lost();
		if matches!(why, Error::Busy(_)) {
			self.tell_paused(true);
			self.look = Instant::now() + PAUSED;
		} else {
			self.check();
		}
	}

	fn tell_paused(&mut self, paused: bool) {
		if self.paused != paused {
			self.paused = paused;
			(self.report)(Report::Paused(paused));
		}
	}

	/// The console is gone. The next look may find it again, or another one.
	fn lost(&mut self, why: &Error) {
		self.vita = None;
		self.number += 1;
		self.count = None;
		self.unread.clear();
		self.failed.clear();
		self.wants.clear();
		self.later.clear();
		self.tried.clear();
		self.reading = None;
		self.input = false;
		self.tell_paused(false);
		self.controls.lost();
		self.look = Instant::now() + LOOK;
		self.tell_port(port_of(why));
	}

	/// After a failure: is it the job or the connection?
	fn check(&mut self) {
		if let Some(vita) = &mut self.vita
			&& let Err(e) = alive(vita.as_mut())
		{
			self.lost(&e);
		}
	}

	fn send_input(&mut self) {
		while let Some(vita) = &mut self.vita {
			let (commands, left) = self.controls.take(Instant::now());
			if commands.is_empty() {
				return;
			}
			if let Err(e) = vita.run(&commands) {
				return self.input_failed(&e);
			}
			if left {
				thread::sleep(HOLD);
			}
		}
	}

	/// List a folder, unless the user went on to another one.
	fn list(&mut self, ticket: u64, path: &VitaPath) {
		let (newest, stop) = (self.newest.clone(), self.stop.clone());
		let late = move || newest.load(Ordering::Relaxed) != ticket || stop.load(Ordering::Relaxed);
		if late() {
			return;
		}
		if self.vita.is_none() {
			self.look_for_console();
		}
		let Some(vita) = self.vita.as_deref_mut() else {
			let why = NotListed::Failed(text::NOT_CONNECTED.to_owned());
			return (self.report)(Report::Listed(ticket, Err(why)));
		};
		vita.set_cancel(Some(Arc::new(late)));
		let entries = vita.list(path);
		vita.set_cancel(None);
		let result = match entries {
			Ok(entries) => Ok(entries.into_iter().map(|entry| Item::new(path, entry)).collect()),
			Err(Error::Cancelled) => return,
			Err(Error::NotFound(_) | Error::NotDirectory(_)) => Err(NotListed::Missing),
			Err(Error::Busy(_)) => Err(NotListed::Busy),
			Err(e) => {
				self.check();
				Err(NotListed::Failed(text::error(&e)))
			}
		};
		(self.report)(Report::Listed(ticket, result));
	}

	/// Go on with the count by one request.
	fn count(&mut self) {
		let Some(count) = &mut self.count else { return };
		let ticket = count.ticket;
		let step = match self.vita.as_deref_mut() {
			Some(vita) => count.step(vita).map(|more| (count.tally, !more)),
			None => Err(Error::Disconnected(String::new())),
		};
		match step {
			Ok((_, false)) if count.told.is_some_and(|told| told.elapsed() < REPORT) => {}
			Ok((tally, done)) => {
				count.told = Some(Instant::now());
				if done {
					self.count = None;
				}
				(self.report)(Report::Counted(ticket, Ok((tally, done))));
			}
			Err(e) => {
				self.count = None;
				(self.report)(Report::Counted(ticket, Err(text::error(&e))));
				self.check();
			}
		}
	}

	/// Read a piece of the first file that the window wants to know about, and look into it when it is there.
	fn read_piece(&mut self) {
		let next = self.wants.first().map(|want| (want.clone(), Vec::new()));
		let Some((want, mut data)) = self.reading.take().or(next) else {
			return;
		};
		let kind = Kind::of(Some(&want.path), want.path.name(), false);
		let most = files::amount(kind, want.size, want.large, want.path.name()).unwrap_or_default();
		let link = match &self.port {
			Port::Ready(info) => info.link,
			_ => Link::Usb,
		};
		let piece = PIECES
			.iter()
			.find(|(l, _)| *l == link)
			.map_or(1 << 18, |(_, piece)| *piece);
		let left = most - (data.len() as u64).min(most);
		let read = match self.vita.as_deref_mut() {
			Some(vita) => vita.read(&want.path, data.len() as u64, piece.min(left), &mut data),
			None => return self.wants.clear(),
		};
		match read {
			Ok(got) if got > 0 && (data.len() as u64) < most => self.reading = Some((want, data)),
			Err(Error::Busy(_)) => {
				// At the end, because it may be this file only that is in use.
				self.done_with(&want);
				self.wants.push(want);
				self.resting = true;
				self.look = self.look.min(Instant::now() + PAUSED);
			}
			Err(e) => {
				self.done_with(&want);
				let missing = matches!(e, Error::NotFound(_));
				let tries = self.tried.remove(&want).unwrap_or_default() + 1;
				if tries < TRIES && !missing {
					self.tried.insert(want.clone(), tries);
					self.later.push(want);
				} else {
					if !missing {
						(self.report)(Report::Note(text::not_read(want.path.as_str(), &e)));
					}
					let look = Look {
						note: text::FILE_NOT_READ,
						..Look::default()
					};
					(self.report)(Report::Seen(self.number, want, look));
				}
				self.check();
			}
			Ok(_) => {
				self.done_with(&want);
				self.tried.remove(&want);
				self.looking = true;
				let (report, messages, number) = (self.report.clone(), self.messages.clone(), self.number);
				thread::spawn(move || {
					let look = files::look(&want, data);
					report(Report::Seen(number, want, look));
					let _ = messages.send(Message::Looked);
				});
			}
		}
	}

	fn done_with(&mut self, want: &Want) {
		self.wants.retain(|w| w != want);
	}

	/// This job does not run, for this reason.
	fn refuse(&self, job: &Job, why: &str) {
		let why = why.to_owned();
		(self.report)(match job {
			Job::Install(id, _, cancel)
			| Job::Send(id, _, cancel)
			| Job::Fetch(id, _, cancel)
			| Job::Delete(id, _, cancel) => {
				let cancelled = cancel.load(Ordering::Relaxed);
				Report::Step(*id, if cancelled { Step::Cancelled } else { Step::Failed(why) })
			}
			Job::StartVideo(_) => Report::VideoNotAsked(why),
			_ => Report::Failed(why),
		});
	}

	/// The driver opens a lost session again without a word, and by then the address can be the one of another console.
	fn recognise(&mut self) {
		let (Some(known), Some(vita)) = (self.mark, self.vita.as_deref_mut()) else {
			return;
		};
		let same = match mark(vita) {
			Ok(now) => now == known,
			Err(e) => !matches!(e, Error::NotFound(_)),
		};
		if !same {
			self.lost(&Error::Disconnected(String::new()));
		}
	}

	fn work(&mut self, number: u64, job: Job) {
		if !matches!(job, Job::Connect(_) | Job::Inspect(_)) {
			self.recognise();
		}
		// These are for whichever console is there.
		let any = matches!(
			job,
			Job::Connect(_) | Job::Inspect(_) | Job::StartVideo(_) | Job::Dark(_)
		);
		if !any && number != 0 && number != self.number {
			// The window asks the next console for these by itself.
			if !matches!(job, Job::Apps | Job::Places) {
				self.refuse(&job, text::OTHER_CONNECTION);
			}
			return;
		}
		if let Job::Connect(target) = job {
			return self.go_to(target);
		}
		// A package can be read without a console.
		if let Job::Inspect(path) = job {
			let vpk = File::open(&path).map_err(vita_formats::Error::from).and_then(Vpk::open);
			let report = match vpk.and_then(|vpk| describe(&path, &vpk, self.vita.as_deref_mut())) {
				Ok(package) => Ok(package),
				Err(e) => Err(text::not_a_package(&path, &e.to_string())),
			};
			return (self.report)(Report::Package(report));
		}
		if matches!(job, Job::StartVideo(wish) if self.video.is_some_and(|video| wish <= video)) {
			return;
		}
		if self.vita.is_none() {
			self.look_for_console();
		}
		let Some(vita) = self.vita.as_deref_mut() else {
			if let Job::Dark(_) = job {
				(self.report)(Report::Dark(self.is_dark()));
			}
			return self.refuse(&job, text::NOT_CONNECTED);
		};
		let result = match job {
			Job::Install(id, seen, cancel) => {
				let step = self.transfer(id, &cancel, |vita, _, progress| {
					let vpk = Vpk::open(File::open(&seen.path)?)?;
					let now = describe(&seen.path, &vpk, Some(vita))?;
					// Nobody was asked yet, or the answer was about something else.
					if now != seen && now.asks() {
						return Ok(Step::Ask(Box::new(now)));
					}
					if let Ok(app) = now.id.parse() {
						end_app(vita, &app);
					}
					let mut watched = Watched::new(vita, None);
					// Never a package that can brick the console.
					match vita_formats::install(&mut watched, &vpk, false, progress) {
						Err(vita_formats::Error::Vita(Error::Cancelled | Error::Disconnected(_)))
							if watched.promoted =>
						{
							Ok(Step::Failed(text::MAY_INSTALL.to_owned()))
						}
						result => result.map(|_| Step::Done(Ended::default())),
					}
				});
				(self.report)(Report::Step(id, step));
				self.jobs.push_back((self.number, Job::Apps));
				return;
			}
			Job::Send(id, upload, cancel) => {
				let step = self.transfer(id, &cancel, |vita, cancelled, progress| {
					send(vita, &upload, cancelled, progress)
				});
				return (self.report)(Report::Step(id, step));
			}
			Job::Fetch(id, download, cancel) => {
				let step = self.transfer(id, &cancel, |vita, _, progress| files::fetch(vita, &download, progress));
				return (self.report)(Report::Step(id, step));
			}
			Job::Delete(id, removal, cancel) => {
				let step = self.transfer(id, &cancel, |vita, _, progress| files::delete(vita, &removal, progress));
				return (self.report)(Report::Step(id, step));
			}
			Job::Folder(path) => {
				let result = vita.mkdir(&path).map(|()| text::created(path.name()));
				return self.changed(&path, result);
			}
			Job::Rename(from, to) => {
				let result = match locked(&from) {
					Some(why) => Err(Error::NotAllowed(why)),
					None => vita.rename(&from, &to).map(|()| text::renamed(from.name(), to.name())),
				};
				return self.changed(&to, result);
			}
			Job::Places => {
				// The window reads the folder again, so names that failed get new tries.
				self.failed.iter_mut().for_each(|(_, tries)| *tries = 0);
				let mut has = |place: &str| match vita.stat(&VitaPath::parse(place)?) {
					Ok(entry) => Ok(entry.is_dir),
					Err(Error::NotFound(_)) => Ok(false),
					Err(e) => Err(e),
				};
				let mut places = Vec::new();
				let found = Area::PLACES.iter().try_for_each(|(area, place, _)| {
					places.extend(has(place)?.then_some(*area));
					Ok(())
				});
				found.map(|()| Report::Places(places))
			}
			Job::Apps => list_apps(vita).map(|apps| {
				self.unread = apps.iter().map(|id| (id.clone(), 0)).collect();
				self.failed.clear();
				Report::Apps(apps)
			}),
			Job::Launch(id) => ops::launch(vita, &id).map(|_| Report::Done(text::launched(id.as_str()))),
			Job::Quit(id) => vita
				.run(&[Command::Quit(id.clone())])
				.map(|_| Report::Done(text::ended(id.as_str()))),
			Job::Remove(id) => remove(vita, &id).map(|()| {
				self.jobs.push_front((self.number, Job::Apps));
				Report::Done(text::removed(id.as_str()))
			}),
			Job::Screenshot => ops::screenshot(vita).map(|(_, picture)| Report::Screenshot(picture)),
			// The console leaves USB for a moment to do it, so the answer may be lost.
			Job::StartVideo(_) => Ok(match vita.run(&[Command::Usb(UsbMode::Video)]) {
				Ok(_) | Err(Error::Disconnected(_) | Error::Timeout(_)) => {
					self.video = Some(Instant::now());
					Report::VideoAsked
				}
				Err(e @ Error::Busy(_)) => Report::VideoNotAsked(text::error(&e)),
				Err(_) => Report::VideoRefused,
			}),
			Job::Dark(dark) => {
				let result = vita.run(&[Command::Panel(!dark)]);
				match &result {
					Ok(_) => self.dark.store(dark, Ordering::Relaxed),
					// Nobody knows, and a dark panel is the one that has to be put right.
					Err(Error::Disconnected(_) | Error::Timeout(_)) => self.dark.store(true, Ordering::Relaxed),
					Err(_) => {}
				}
				(self.report)(Report::Dark(self.is_dark()));
				result.map(|_| Report::Done(if dark { text::PANEL_DARK } else { text::PANEL_LIT }.to_owned()))
			}
			Job::Unlock => vita.run(&unlock()).map(|_| Report::Done(text::UNLOCKED.to_owned())),
			Job::Restart => match vita.run(&[Command::Reboot]) {
				Ok(_) | Err(Error::Disconnected(_) | Error::Timeout(_)) => Ok(Report::Done(text::RESTARTS.to_owned())),
				Err(e) => Err(e),
			},
			Job::Inspect(_) | Job::Connect(_) => return,
		};
		match result {
			Ok(report) => (self.report)(report),
			Err(e) => {
				(self.report)(Report::Failed(text::error(&e)));
				self.check();
			}
		}
	}

	/// Tell that a folder changed, or why it did not. Either way the window looks again.
	fn changed(&mut self, path: &VitaPath, result: Result<String, Error>) {
		let Some(folder) = path.parent() else { return };
		let name = result.is_ok().then(|| path.name().to_owned());
		let failed = result.is_err();
		let text = result.unwrap_or_else(|e| text::error(&e));
		(self.report)(Report::Changed(folder, name, text));
		if failed {
			self.check();
		}
	}

	/// Run something that sends files. The console takes no input meanwhile, so everything is let go first.
	fn transfer(
		&mut self,
		id: Id,
		cancel: &Arc<AtomicBool>,
		job: impl FnOnce(&mut dyn Vita, &Cancel, &mut dyn FnMut(&str, Progress)) -> Result<Step, vita_formats::Error>,
	) -> Step {
		// It was cancelled while it waited.
		if cancel.load(Ordering::Relaxed) {
			return Step::Cancelled;
		}
		self.controls.pause();
		self.send_input();
		self.count_debts(true);
		let Some(vita) = self.vita.as_deref_mut() else {
			return Step::Failed(text::NOT_CONNECTED.to_owned());
		};
		let (cancel, stop) = (cancel.clone(), self.stop.clone());
		let check: Cancel = Arc::new(move || cancel.load(Ordering::Relaxed) || stop.load(Ordering::Relaxed));
		vita.set_cancel(Some(check.clone()));
		let mut last = None::<Instant>;
		let result = job(vita, &check, &mut |file, progress| {
			if progress.done == progress.total || last.is_none_or(|l| l.elapsed() >= REPORT) {
				last = Some(Instant::now());
				(self.report)(Report::Step(id, Step::Runs(file.to_owned(), progress)));
			}
		});
		vita.set_cancel(None);
		let step = match result {
			Ok(step) => step,
			Err(vita_formats::Error::Vita(Error::Cancelled)) => Step::Cancelled,
			Err(vita_formats::Error::Vita(e)) => Step::Failed(text::error(&e)),
			Err(e) => Step::Failed(text::sentence(&text::short(&e.to_string()))),
		};
		if !matches!(step, Step::Done(..)) {
			self.check();
		}
		if self.vita.is_some() {
			self.start_input();
		}
		step
	}

	/// Read the name and the picture of an application. `tries` is how often that failed before.
	fn read_app(&mut self, id: TitleId, tries: u8) {
		let Some(vita) = self.vita.as_deref_mut() else { return };
		let sfo = read_sfo(vita, &id).map(|sfo| Installed {
			name: sfo.as_ref().and_then(title).unwrap_or_else(|| id.to_string()),
			version: version(sfo.as_ref()),
			icon: None,
			id: id.clone(),
		});
		let result = sfo.and_then(|mut app| {
			let icon = read_icon(vita, &id);
			let failed = icon.map(|icon| app.icon = icon).err();
			// The name is worth something without the picture too.
			(self.report)(Report::App(app));
			failed.map_or(Ok(()), Err)
		});
		let Err(why) = result else { return };
		match why {
			Error::Busy(_) => {
				self.unread.push_back((id, tries));
				self.resting = true;
			}
			why => {
				if tries + 1 == TRIES {
					(self.report)(Report::Note(text::not_read(id.as_str(), &why)));
				}
				self.failed.push((id, tries + 1));
			}
		}
		self.check();
	}
}

/// The size and the time of the file that every memory card has for its console. Its contents are private and not read.
fn mark(vita: &mut dyn Vita) -> Result<Stamp, Error> {
	vita.stat(&VitaPath::parse("ux0:id.dat")?)
		.map(|entry| Stamp::from(&entry))
}

/// Ask for the smallest thing there is.
fn alive(vita: &mut dyn Vita) -> Result<(), Error> {
	match vita.stat(&VitaPath::parse("ux0:")?) {
		// Without a memory card it still answered.
		// `Busy` comes from the daemon, which serves another program at the moment.
		Err(e @ (Error::Disconnected(_) | Error::Timeout(_) | Error::Protocol(_))) => Err(e),
		_ => Ok(()),
	}
}

fn port_of(why: &Error) -> Port {
	match why {
		Error::Disconnected(_) | Error::NotFound(_) => Port::Unknown,
		Error::PermissionDenied(port) => Port::Denied(port.clone()),
		Error::Busy(_) => Port::Busy,
		Error::Timeout(_) => Port::Silent,
		e => Port::Failed(text::short(&e.to_string())),
	}
}

/// Whether the app offers to remove an application: VitaShell is what repairs a console.
pub fn removable(id: &TitleId) -> bool {
	id.as_str() != "VITASHELL"
}

/// End an application, so that nothing of it is in use. It is no error when it does not run.
fn end_app(vita: &mut dyn Vita, id: &TitleId) {
	let _ = vita.run(&[Command::Quit(id.clone())]);
}

fn remove(vita: &mut dyn Vita, id: &TitleId) -> Result<(), Error> {
	if !removable(id) {
		return Err(Error::NotAllowed(text::VITASHELL_STAYS.to_owned()));
	}
	end_app(vita, id);
	vita.run(&[Command::Uninstall(id.clone())]).map(|_| ())
}

fn send(
	vita: &mut dyn Vita,
	upload: &Upload,
	cancelled: &Cancel,
	progress: &mut dyn FnMut(&str, Progress),
) -> Result<Step, vita_formats::Error> {
	let found = check_modules(&upload.from, cancelled)?;
	if let Some(worst) = found.first().filter(|f| f.level == Level::Danger) {
		let dangers = found.iter().filter(|f| f.level == Level::Danger).count();
		return Ok(Step::Failed(text::not_sent(&worst.text, dangers - 1)));
	}
	if !found.is_empty() && !upload.accepted {
		return Ok(Step::Unsafe(few(found)));
	}
	let name = upload.from.file_name().unwrap_or_default().to_str();
	let name = name.ok_or_else(|| Error::InvalidPath(format!("{} is not a UTF-8 name", upload.from.display())))?;
	let to = upload.folder.join(name)?;
	if upload.create {
		ops::make_dirs(vita, &upload.folder)?;
	} else if !vita.stat(&upload.folder)?.is_dir {
		return Err(Error::NotDirectory(upload.folder.to_string()).into());
	}
	let answer = &upload.answer;
	if !answer.only {
		let found = existing(vita, upload, &to, cancelled)?;
		if !answer.covers(&found) {
			return Ok(Step::Exists(Found {
				again: *answer != Answer::default(),
				..found
			}));
		}
	}
	let mut watched = Watched::new(vita, Some(upload));
	let skipped = ops::upload_tree(&mut watched, &upload.from, &to, WriteOptions::default(), progress)?;
	let more = text::sentences([&text::kept(watched.kept), &text::skipped(&skipped)]);
	let left = watched.kept > 0 || !watched.came.is_empty();
	let done = watched.sent > 0 || !left || !answer.done.is_empty();
	let named = |is: bool| is.then(|| name.to_owned()).into_iter().collect();
	let (done, left) = (named(done), named(left));
	Ok(files::over(watched.came, Ended { done, left, more }))
}

/// The path of a file below the folder that an upload goes to.
fn below(path: &VitaPath, folder: &VitaPath) -> String {
	let rest = path.as_str().get(folder.as_str().len()..).unwrap_or_default();
	rest.trim_start_matches('/').to_owned()
}

/// A console that gets files. Of an upload it replaces only what the user agreed to: another file can come at any time.
struct Watched<'a> {
	vita: &'a mut dyn Vita,
	upload: Option<&'a Upload>,
	/// Files that came, and were left as they are.
	came: Vec<Clash>,
	/// How many files were sent, and how many were left because the user wants that.
	sent: usize,
	kept: usize,
	/// It was asked to install a package.
	promoted: bool,
}

impl<'a> Watched<'a> {
	fn new(vita: &'a mut dyn Vita, upload: Option<&'a Upload>) -> Self {
		Self {
			vita,
			upload,
			came: Vec::new(),
			sent: 0,
			kept: 0,
			promoted: false,
		}
	}

	/// The file that is there now stays.
	fn leave(&mut self, upload: &Upload, name: String, size: u64, old: &Entry) {
		if upload.answer.skip {
			self.kept += 1;
			return;
		}
		let local = upload.from.parent().unwrap_or(&upload.from).join(&name);
		let modified = fs::metadata(local).ok().and_then(|meta| Stamp::from(&meta).modified);
		self.came.push(Clash {
			name,
			old: old.into(),
			new: Stamp { size, modified },
		});
	}
}

impl Vita for Watched<'_> {
	fn write(
		&mut self,
		path: &VitaPath,
		size: u64,
		source: &mut dyn Read,
		options: WriteOptions,
		progress: &mut dyn FnMut(Progress),
	) -> Result<(), Error> {
		let Some(upload) = self.upload else {
			return self.vita.write(path, size, source, options, progress);
		};
		let name = below(path, &upload.folder);
		let agreed = upload.answer.agreed(&name);
		if upload.answer.only && agreed.is_none() {
			return Ok(());
		}
		if let Some(seen) = agreed {
			match self.vita.stat(path) {
				Ok(now) if !seen.old.is(&(&now).into()) => {
					self.leave(upload, name, size, &now);
					return Ok(());
				}
				Ok(_) | Err(Error::NotFound(_)) => {}
				Err(e) => return Err(e),
			}
		}
		let overwrite = agreed.is_some();
		let options = WriteOptions { overwrite, ..options };
		match self.vita.write(path, size, source, options, progress) {
			Err(Error::AlreadyExists(there)) if there == path.as_str() => {
				let now = self.vita.stat(path)?;
				self.leave(upload, name, size, &now);
				Ok(())
			}
			result => {
				self.sent += 1;
				result
			}
		}
	}

	fn info(&mut self) -> Result<Info, Error> {
		self.vita.info()
	}

	fn list(&mut self, dir: &VitaPath) -> Result<Vec<Entry>, Error> {
		self.vita.list(dir)
	}

	fn stat(&mut self, path: &VitaPath) -> Result<Entry, Error> {
		self.vita.stat(path)
	}

	fn read(&mut self, path: &VitaPath, offset: u64, len: u64, sink: &mut dyn Write) -> Result<u64, Error> {
		self.vita.read(path, offset, len, sink)
	}

	fn mkdir(&mut self, path: &VitaPath) -> Result<(), Error> {
		self.vita.mkdir(path)
	}

	fn remove(&mut self, path: &VitaPath) -> Result<(), Error> {
		self.vita.remove(path)
	}

	fn rename(&mut self, from: &VitaPath, to: &VitaPath) -> Result<(), Error> {
		self.vita.rename(from, to)
	}

	fn replace(&mut self, from: &VitaPath, to: &VitaPath) -> Result<(), Error> {
		self.vita.replace(from, to)
	}

	fn run(&mut self, commands: &[Command]) -> Result<String, Error> {
		self.promoted |= commands.iter().any(|command| matches!(command, Command::Promote(_)));
		self.vita.run(commands)
	}

	fn set_access(&mut self, access: Access) {
		self.vita.set_access(access);
	}

	fn set_cancel(&mut self, cancel: Option<Cancel>) {
		self.vita.set_cancel(cancel);
	}
}

/// What is on the console where an upload goes.
fn existing(vita: &mut dyn Vita, upload: &Upload, to: &VitaPath, cancelled: &Cancel) -> Result<Found, Error> {
	let mut found = Found::default();
	let clash = |target: &VitaPath, old: &Entry, new: &fs::Metadata| Clash {
		name: below(target, &upload.folder),
		old: old.into(),
		new: new.into(),
	};
	let meta = fs::metadata(&upload.from)?;
	if meta.is_file() {
		match vita.stat(to) {
			Ok(old) if !old.is_dir => found.files.push(clash(to, &old, &meta)),
			Ok(_) | Err(Error::NotFound(_)) => found.others = 1,
			Err(e) => return Err(e),
		}
		return Ok(found);
	}
	let mut left = vec![(upload.from.clone(), to.clone(), true)];
	while let Some((folder, target, listed)) = left.pop() {
		let entries = match listed.then(|| vita.list(&target)) {
			None | Some(Err(Error::NotFound(_))) => Vec::new(),
			Some(entries) => entries?,
		};
		if target == *to && !entries.is_empty() {
			found.folders.push(to.name().to_owned());
		}
		let there: HashMap<_, _> = entries
			.into_iter()
			.map(|entry| ((entry.is_dir, entry.name.to_lowercase()), entry))
			.collect();
		for child in fs::read_dir(&folder)? {
			if cancelled() {
				return Err(Error::Cancelled);
			}
			let child = child?;
			let (meta, name) = (child.metadata()?, child.file_name());
			// A link is not sent, and the upload itself refuses a name that is not UTF-8.
			let Some(name) = name.to_str().filter(|_| meta.is_dir() || meta.is_file()) else {
				continue;
			};
			let target = target.join(name)?;
			let old = there.get(&(meta.is_dir(), name.to_lowercase()));
			match old {
				_ if meta.is_dir() => left.push((child.path(), target, old.is_some())),
				Some(old) => found.files.push(clash(&target, old, &meta)),
				None => found.others += 1,
			}
		}
	}
	found.files.sort_by(|a, b| a.name.cmp(&b.name));
	Ok(found)
}

/// Look at every program in a file or folder, as it is done for a package: a single file can replace one in an installed
/// application. The worst comes first. Links are not followed, because they are not sent.
fn check_modules(top: &Path, cancelled: &Cancel) -> Result<Vec<Finding>, vita_formats::Error> {
	let mut found = Vec::new();
	let mut left = vec![(top.to_owned(), fs::metadata(top).map_err(at(top))?)];
	while let Some((path, meta)) = left.pop() {
		if cancelled() {
			return Err(Error::Cancelled.into());
		}
		if meta.is_dir() {
			for child in fs::read_dir(&path).map_err(at(&path))? {
				let child = child.map_err(at(&path))?;
				left.push((child.path(), child.metadata().map_err(at(&path))?));
			}
		} else if meta.is_file() {
			let name = path.strip_prefix(top.parent().unwrap_or(top)).unwrap_or(&path);
			let name = name.to_string_lossy();
			let mut file = File::open(&path).map_err(at(&path))?;
			// VitaShell can install a package under any name.
			if is_archive(&file).map_err(at(&path))? {
				found.extend(check_archive(&name, &file));
			}
			file.rewind().map_err(at(&path))?;
			found.extend(vita_formats::check_module(&name, file).map_err(at(&path))?);
		}
	}
	found.iter_mut().for_each(brief);
	found.sort_by_key(|f| std::cmp::Reverse(f.level));
	Ok(found)
}

/// What is unsafe in a ZIP archive. That the console would refuse it as a package is no fault: it is sent as a file.
fn check_archive(name: &str, file: &File) -> Vec<Finding> {
	match Vpk::open(file) {
		Ok(vpk) => {
			let unsafe_ones = vpk.findings().iter().filter(|f| f.level != Level::Error);
			let inside = |f: &Finding| Finding {
				text: format!("{name}: {}", f.text),
				..f.clone()
			};
			unsafe_ones.map(inside).collect()
		}
		Err(e) => vec![Finding {
			level: Level::Warning,
			line: None,
			text: text::unchecked(name, &e.to_string()),
		}],
	}
}

fn brief(finding: &mut Finding) {
	finding.text = text::short(&finding.text);
}

/// The worst findings, and how many more there are.
fn few(mut findings: Vec<Finding>) -> Vec<Finding> {
	let more = findings.len().saturating_sub(FINDINGS);
	if more > 0 {
		findings.sort_by_key(|f| std::cmp::Reverse(f.level));
		findings.truncate(FINDINGS + 1);
	}
	findings.iter_mut().for_each(brief);
	if let Some(last) = findings.get_mut(FINDINGS) {
		(last.line, last.text) = (None, text::more(more));
	}
	findings
}

fn title(sfo: &Sfo) -> Option<String> {
	sfo.title().map(|title| text::short(&title))
}

/// Empty when it has none.
fn version(sfo: Option<&Sfo>) -> String {
	text::short(sfo.and_then(Sfo::version).unwrap_or_default())
}

fn list_apps(vita: &mut dyn Vita) -> Result<Vec<TitleId>, Error> {
	let entries = vita.list(&VitaPath::parse("ux0:app")?)?;
	let folders = entries.iter().filter(|e| e.is_dir);
	Ok(folders.filter_map(|e| e.name.parse().ok()).collect())
}

/// The picture of an application. Bought ones have it encrypted in their own folder, and the home screen has a plain
/// copy of almost every one.
fn read_icon(vita: &mut dyn Vita, id: &TitleId) -> Result<Option<ColorImage>, Error> {
	let mut found = Ok(None);
	for path in [
		format!("ur0:appmeta/{id}/icon0.png"),
		format!("ux0:app/{id}/sce_sys/icon0.png"),
	] {
		match read_small(vita, &VitaPath::parse(&path)?) {
			Ok(data) => {
				if let Some(icon) = data.and_then(|png| picture(&png)) {
					return Ok(Some(icon));
				}
			}
			// The other one may be there.
			Err(e) => found = Err(e),
		}
	}
	found
}

/// A small file; `None` if there is none.
fn read_small(vita: &mut dyn Vita, path: &VitaPath) -> Result<Option<Vec<u8>>, Error> {
	let mut data = Vec::new();
	match vita.read(path, 0, SMALL_FILE, &mut data) {
		Ok(_) => Ok(Some(data)),
		Err(Error::NotFound(_)) => Ok(None),
		Err(e) => Err(e),
	}
}

fn read_sfo(vita: &mut dyn Vita, id: &TitleId) -> Result<Option<Sfo>, Error> {
	let data = read_small(vita, &VitaPath::parse(&format!("ux0:app/{id}/sce_sys/param.sfo"))?)?;
	Ok(data.and_then(|data| Sfo::parse(&data).ok()))
}

/// What the user should know about a package. Without a console nobody knows yet whether it replaces something; the
/// installation looks again.
fn describe(path: &Path, vpk: &Vpk<File>, vita: Option<&mut (dyn Vita + '_)>) -> Result<Package, vita_formats::Error> {
	let sfo = vpk.sfo();
	let id = sfo.and_then(Sfo::title_id).unwrap_or_default().to_owned();
	let mut installed = None;
	if let (Some(vita), Ok(id)) = (vita, id.parse::<TitleId>()) {
		match vita.stat(&VitaPath::parse(&format!("ux0:app/{id}"))?) {
			Ok(_) => installed = Some(version(read_sfo(vita, &id)?.as_ref())),
			Err(Error::NotFound(_)) => {}
			Err(e) => return Err(e.into()),
		}
	}
	Ok(Package {
		name: sfo
			.and_then(title)
			.unwrap_or_else(|| path.file_name().unwrap_or_default().to_string_lossy().into_owned()),
		version: version(sfo),
		findings: few(vpk.findings().to_vec()),
		path: path.to_owned(),
		id,
		installed,
	})
}

/// Decode an icon. A picture that is damaged or no icon is left out.
fn picture(data: &[u8]) -> Option<ColorImage> {
	png(data, 512 * 512).map(|(pixels, size)| ColorImage::from_rgba_unmultiplied(size, &pixels))
}

/// The RGBA pixels of a PNG picture that has at most this many of them, and its width and height.
fn png(data: &[u8], most: usize) -> Option<(Vec<u8>, [usize; 2])> {
	let mut decoder = png::Decoder::new(std::io::Cursor::new(data));
	decoder.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
	let mut reader = decoder.read_info().ok()?;
	let (width, height) = reader.info().size();
	let size = [width as usize, height as usize];
	if size[0].checked_mul(size[1])? > most {
		return None;
	}
	let mut pixels = vec![0; reader.output_buffer_size()?];
	let info = reader.next_frame(&mut pixels).ok()?;
	match info.color_type {
		png::ColorType::Rgba => Some((pixels, size)),
		png::ColorType::GrayscaleAlpha => {
			let grey = pixels.as_chunks::<2>().0.iter();
			Some((grey.flat_map(|p| [p[0], p[0], p[0], p[1]]).collect(), size))
		}
		_ => None,
	}
}

/// PS, then the page of the lock screen from its corner to the middle. The path follows vita-pc (MIT, Marcello
/// Massardo).
fn unlock() -> Vec<Command> {
	const STEPS: u16 = 13;
	let ps = Input::Button(Button::Ps);
	let finger = |x, y| Input::Touch(Panel::Front, 0, x, y);
	let mut commands = vec![
		Command::Press(ps),
		Command::Wait(Duration::from_millis(100)),
		Command::Release(ps),
		Command::Wait(Duration::from_secs(1)),
	];
	for step in 0..=STEPS {
		let (x, y) = (1805 - (1805 - 864) * step / STEPS, 109 + (653 - 109) * step / STEPS);
		commands.extend([Command::Press(finger(x, y)), Command::Wait(Duration::from_millis(30))]);
	}
	commands.push(Command::Release(finger(0, 0)));
	commands
}

#[cfg(test)]
pub mod tests;
