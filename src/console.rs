//! The one thread that talks to VitaCompanion. Inputs go first, then the jobs of the user one by one, then the names of
//! the applications when nothing else is to do.

use std::collections::{HashSet, VecDeque};
use std::fs::{self, File};
use std::io::{self, Seek};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use eframe::egui::ColorImage;
use vita_formats::vpk::is_archive;
use vita_formats::{Finding, Level, Sfo, Vpk};
use vita_link::command::{Button, Input, Panel, UsbMode};
use vita_link::{Cancel, Command, Error, Progress, TitleId, Vita, VitaPath, WriteOptions, ops};

use crate::input::{Controls, HOLD};
use crate::state::Port;
use crate::text;

/// Connects to a console.
pub type Connect = Box<dyn FnMut() -> Result<Box<dyn Vita>, Error> + Send>;

/// How often a console is looked for, and how often a quiet one is asked whether it is still there.
const LOOK: Duration = Duration::from_secs(3);
/// How often it is asked again while another program sends a file.
const PAUSED: Duration = Duration::from_millis(500);
/// The time between two reports of progress.
const REPORT: Duration = Duration::from_millis(50);
/// Far more than an icon of 128 x 128 pixels or a `param.sfo` has.
const SMALL_FILE: u64 = 1 << 20;

/// The number of a transfer, given by the window.
pub type Id = u64;

/// Something to do.
pub enum Job {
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
	/// The folder on the console, which is created.
	pub folder: VitaPath,
	/// The files on the console that the user agreed to replace, in order.
	pub replace: Vec<String>,
	/// The user saw what is unsafe about it. A file that can brick the console is refused all the same.
	pub accepted: bool,
}

/// What became of a transfer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
	/// It runs: the file, and the bytes of everything.
	Runs(String, Progress),
	/// It is done; the text says more, if there is more to say.
	Done(String),
	/// These files exist already, in order. Nothing was replaced.
	Exists(Vec<String>),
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
	/// Whether the console answers.
	Port(Port),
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
	/// A screenshot, as the file that the console wrote.
	Screenshot(Vec<u8>),
	/// A job is done.
	Done(String),
	/// A job failed.
	Failed(String),
}

enum Message {
	/// There is input to send.
	Input,
	/// The devices on USB changed. Whether the console sends video now.
	Look(bool),
	Job(Job),
	Quit,
}

/// The handle of the thread.
pub struct Console {
	messages: Sender<Message>,
	stop: Arc<AtomicBool>,
	owed: Arc<AtomicBool>,
	dark: Arc<AtomicBool>,
	thread: Option<JoinHandle<()>>,
	/// The inputs, for the window and the pads.
	pub controls: Arc<Controls>,
}

impl Console {
	/// Start the thread. It looks for a console by itself.
	pub fn new(connect: Connect, report: impl Fn(Report) + Send + 'static) -> Self {
		let (messages, inbox) = channel();
		let wake = messages.clone();
		let controls = Arc::new(Controls::new(move || {
			let _ = wake.send(Message::Input);
		}));
		let [stop, owed, dark] = [(); 3].map(|()| Arc::new(AtomicBool::new(false)));
		let worker = Worker {
			connect,
			report: Box::new(report),
			inbox,
			controls: controls.clone(),
			stop: stop.clone(),
			vita: None,
			port: Port::Unknown,
			input: false,
			paused: false,
			look: Instant::now(),
			jobs: VecDeque::new(),
			unread: VecDeque::new(),
			resting: false,
			video: None,
			owed: owed.clone(),
			dark: dark.clone(),
		};
		Self {
			messages,
			stop,
			owed,
			dark,
			thread: Some(thread::spawn(move || worker.run())),
			controls,
		}
	}

	/// Queue a job.
	pub fn send(&self, job: Job) {
		let _ = self.messages.send(Message::Job(job));
	}

	/// Look for the console now: a device came or went. `video` tells whether the console sends video.
	pub fn look(&self, video: bool) {
		let _ = self.messages.send(Message::Look(video));
	}
}

impl Console {
	/// Let every button go, turn the panel on again and end the thread, by this time at the latest. A thread that has
	/// nothing to put right on the console is not waited for.
	pub fn close(&mut self, until: Instant) {
		self.stop.store(true, Ordering::Relaxed);
		let _ = self.messages.send(Message::Quit);
		let Some(thread) = self.thread.take() else { return };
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
	report: Box<dyn Fn(Report) + Send>,
	inbox: Receiver<Message>,
	controls: Arc<Controls>,
	stop: Arc<AtomicBool>,
	vita: Option<Box<dyn Vita>>,
	port: Port,
	/// The console took the last input.
	input: bool,
	/// The window was told so.
	paused: bool,
	/// When to look for the console, or after it, again.
	look: Instant,
	jobs: VecDeque<Job>,
	/// Applications whose name was not read yet.
	unread: VecDeque<TitleId>,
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
			let busy = !self.jobs.is_empty() || !self.unread.is_empty() && !self.resting;
			let wait = if busy {
				Duration::ZERO
			} else {
				self.look.saturating_duration_since(Instant::now())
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
					Message::Look(video) => {
						self.look = Instant::now();
						if video {
							self.video = Some(self.look);
						}
					}
					Message::Job(job) => self.jobs.push_back(job),
					Message::Quit => return self.end(),
				}
			}
			if self.look <= Instant::now() {
				self.look_for_console();
			}
			self.send_input();
			self.count_debts(false);
			if let Some(job) = self.jobs.pop_front() {
				self.work(job);
			} else if !self.resting
				&& let Some(id) = self.unread.pop_front()
			{
				self.read_app(id);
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
	fn end(mut self) {
		self.controls.pause();
		self.send_input();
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
			return self.open_input();
		}
		let connected = (self.connect)().map(|mut vita| (vita.info(), vita));
		match connected {
			// It takes commands, so the reason is worth more than "not connected".
			Ok((Err(Error::Disconnected(why)), _)) => self.tell_port(Port::Failed(text::short(&why))),
			Ok((Err(e), _)) => self.tell_port(port_of(&e)),
			Ok((Ok(mut info), mut vita)) => {
				info.companion = text::short(&info.companion);
				if self.is_dark() {
					let _ = vita.run(&[Command::Panel(false)]);
				}
				self.vita = Some(vita);
				self.tell_port(Port::Ready(info));
				self.start_input();
			}
			Err(e) => self.tell_port(port_of(&e)),
		}
	}

	fn tell_port(&mut self, port: Port) {
		if self.port != port {
			self.port = port.clone();
			(self.report)(Report::Port(port));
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

	/// The console is gone. The next look may find it again.
	fn lost(&mut self, why: &Error) {
		self.vita = None;
		self.unread.clear();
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
			let commands = self.controls.take();
			if commands.is_empty() {
				return;
			}
			if let Err(e) = vita.run(&commands) {
				return self.input_failed(&e);
			}
			if self.controls.waiting() {
				thread::sleep(HOLD);
			}
		}
	}

	fn work(&mut self, job: Job) {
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
			let why = text::NOT_CONNECTED.to_owned();
			if let Job::Dark(_) = job {
				(self.report)(Report::Dark(self.is_dark()));
			}
			return (self.report)(match job {
				Job::Install(id, ..) | Job::Send(id, ..) => Report::Step(id, Step::Failed(why)),
				Job::StartVideo(_) => Report::VideoNotAsked(why),
				_ => Report::Failed(why),
			});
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
					// Never a package that can brick the console.
					vita_formats::install(vita, &vpk, false, progress)?;
					Ok(Step::Done(String::new()))
				});
				(self.report)(Report::Step(id, step));
				self.jobs.push_back(Job::Apps);
				return;
			}
			Job::Send(id, upload, cancel) => {
				let step = self.transfer(id, &cancel, |vita, cancelled, progress| {
					send(vita, &upload, cancelled, progress)
				});
				return (self.report)(Report::Step(id, step));
			}
			Job::Apps => list_apps(vita).map(|apps| {
				self.unread = apps.iter().cloned().collect();
				Report::Apps(apps)
			}),
			Job::Launch(id) => ops::launch(vita, &id).map(|_| Report::Done(text::launched(id.as_str()))),
			Job::Quit(id) => vita
				.run(&[Command::Quit(id.clone())])
				.map(|_| Report::Done(text::ended(id.as_str()))),
			Job::Remove(id) => remove(vita, &id).map(|()| {
				self.jobs.push_front(Job::Apps);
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
			Job::Inspect(_) => return,
		};
		match result {
			Ok(report) => (self.report)(report),
			Err(e) => {
				(self.report)(Report::Failed(text::error(&e)));
				self.check();
			}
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
			Err(vita_formats::Error::Vita(Error::AlreadyExists(path))) => Step::Exists(vec![path]),
			Err(vita_formats::Error::Vita(e)) => Step::Failed(text::error(&e)),
			Err(e) => Step::Failed(text::sentence(&text::short(&e.to_string()))),
		};
		if !matches!(step, Step::Done(_)) {
			self.check();
		}
		if self.vita.is_some() {
			self.start_input();
		}
		step
	}

	fn read_app(&mut self, id: TitleId) {
		let Some(vita) = self.vita.as_deref_mut() else { return };
		let app = read_sfo(vita, &id).map(|sfo| Installed {
			name: sfo.as_ref().and_then(title).unwrap_or_else(|| id.to_string()),
			version: version(sfo.as_ref()),
			icon: None,
			id: id.clone(),
		});
		let app = app.and_then(|app| {
			let icon = read_small(vita, &app_file(&id, "sce_sys/icon0.png")?)?;
			Ok(Installed {
				icon: icon.and_then(|png| picture(&png)),
				..app
			})
		});
		match app {
			Ok(app) => (self.report)(Report::App(app)),
			Err(e) => {
				if matches!(e, Error::Busy(_)) {
					self.unread.push_front(id);
					self.resting = true;
				}
				self.check();
			}
		}
	}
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
		return Ok(Step::Unsafe(found));
	}
	let name = upload.from.file_name().unwrap_or_default().to_str();
	let name = name.ok_or_else(|| Error::InvalidPath(format!("{} is not a UTF-8 name", upload.from.display())))?;
	let to = upload.folder.join(name)?;
	let there = existing(vita, &upload.from, &to, cancelled)?;
	if there.iter().any(|path| upload.replace.binary_search(path).is_err()) {
		return Ok(Step::Exists(there));
	}
	ops::make_dirs(vita, &upload.folder)?;
	let options = WriteOptions {
		overwrite: !there.is_empty(),
		..WriteOptions::default()
	};
	let skipped = ops::upload_tree(vita, &upload.from, &to, options, progress)?;
	Ok(Step::Done(text::skipped(&skipped)))
}

/// The files on the console that an upload would replace, in order.
fn existing(vita: &mut dyn Vita, from: &Path, to: &VitaPath, cancelled: &Cancel) -> Result<Vec<String>, Error> {
	if fs::metadata(from)?.is_file() {
		return match vita.stat(to) {
			Ok(entry) if !entry.is_dir => Ok(vec![to.to_string()]),
			Ok(_) | Err(Error::NotFound(_)) => Ok(Vec::new()),
			Err(e) => Err(e),
		};
	}
	let mut found = Vec::new();
	let mut left = vec![(from.to_owned(), to.clone())];
	while let Some((folder, target)) = left.pop() {
		let there: HashSet<_> = match vita.list(&target) {
			Ok(entries) => entries.into_iter().map(|e| (e.is_dir, e.name.to_lowercase())).collect(),
			Err(Error::NotFound(_)) => continue,
			Err(e) => return Err(e),
		};
		for child in fs::read_dir(&folder)? {
			if cancelled() {
				return Err(Error::Cancelled);
			}
			let child = child?;
			let (is_dir, name) = (child.metadata()?.is_dir(), child.file_name());
			// The upload itself refuses a name that is not UTF-8.
			let Some(name) = name
				.to_str()
				.filter(|name| there.contains(&(is_dir, name.to_lowercase())))
			else {
				continue;
			};
			let target = target.join(name)?;
			if is_dir {
				left.push((child.path(), target));
			} else {
				found.push(target.to_string());
			}
		}
	}
	found.sort();
	Ok(found)
}

/// Look at every program in a file or folder, as it is done for a package: a single file can replace one in an installed
/// application. The worst comes first. Links are not followed, because they are not sent.
fn check_modules(top: &Path, cancelled: &Cancel) -> Result<Vec<Finding>, vita_formats::Error> {
	// The system's words do not say which file it is.
	let at = |path: &Path| {
		let path = path.display().to_string();
		move |e: io::Error| vita_formats::Error::Io(io::Error::new(e.kind(), format!("{path}: {e}")))
	};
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

fn app_file(id: &TitleId, name: &str) -> Result<VitaPath, Error> {
	VitaPath::parse(&format!("ux0:app/{id}/{name}"))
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
	let data = read_small(vita, &app_file(id, "sce_sys/param.sfo")?)?;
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
	let mut findings = vpk.findings().to_vec();
	findings.iter_mut().for_each(brief);
	Ok(Package {
		name: sfo
			.and_then(title)
			.unwrap_or_else(|| path.file_name().unwrap_or_default().to_string_lossy().into_owned()),
		version: version(sfo),
		findings,
		path: path.to_owned(),
		id,
		installed,
	})
}

/// Decode an icon. A picture that is damaged or no icon is left out.
fn picture(data: &[u8]) -> Option<ColorImage> {
	let mut decoder = png::Decoder::new(std::io::Cursor::new(data));
	decoder.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
	let mut reader = decoder.read_info().ok()?;
	let (width, height) = reader.info().size();
	if width > 512 || height > 512 {
		return None;
	}
	let mut pixels = vec![0; reader.output_buffer_size()?];
	let info = reader.next_frame(&mut pixels).ok()?;
	let size = [width as usize, height as usize];
	match info.color_type {
		png::ColorType::Rgba => Some(ColorImage::from_rgba_unmultiplied(size, &pixels)),
		png::ColorType::GrayscaleAlpha => {
			let rgba: Vec<_> = pixels
				.as_chunks::<2>()
				.0
				.iter()
				.flat_map(|p| [p[0], p[0], p[0], p[1]])
				.collect();
			Some(ColorImage::from_rgba_unmultiplied(size, &rgba))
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
