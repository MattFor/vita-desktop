use std::io::{Read, Write};
use std::sync::Mutex;
use std::sync::atomic::AtomicUsize;

use eframe::egui::vec2;
use vita_link::net::Net;
use vita_link::sim::State;
use vita_link::sim::net::Server;
use vita_link::{Access, Device, Entry, Info, Link};

use super::files::tests::{Happens, asks, ended, moody, moody_on, names};
use super::*;
use crate::demo;
use crate::input::mouse::{Feel, Turn};

/// A console thread on a simulated console, and what it tells.
struct Bench {
	console: Console,
	reports: Receiver<Report>,
	vita: State,
}

impl Bench {
	fn new() -> Self {
		let vita = State::new();
		demo::fill(&vita);
		let backend = vita.clone();
		let bench = Self::with(
			vita,
			Box::new(move |_, _| Ok(demo::device(&backend, Link::Usb, |_, reply| reply))),
		);
		bench.ready();
		bench
	}

	fn with(vita: State, connect: Connect) -> Self {
		Self::to(vita, connect, Target::Usb)
	}

	fn to(vita: State, connect: Connect, target: Target) -> Self {
		let (tell, reports) = channel();
		let console = Console::new(connect, target, move |report| {
			let _ = tell.send(report);
		});
		Self { console, reports, vita }
	}

	/// The first report that `pick` wants; the others before it are dropped.
	fn wait<T>(&self, mut pick: impl FnMut(Report) -> Option<T>) -> T {
		let end = Instant::now() + Duration::from_secs(10);
		loop {
			let left = end.saturating_duration_since(Instant::now());
			let report = self
				.reports
				.recv_timeout(left)
				.expect("the console thread tells what it did");
			// As the window does.
			if let Report::Port(_, number) = &report {
				self.console.shows(*number);
			}
			if let Some(found) = pick(report) {
				return found;
			}
		}
	}

	/// Seen on a real console: it takes commands, but has no memory for a file connection.
	fn failed(&self) -> String {
		self.wait(|r| match r {
			Report::Port(Port::Failed(why), _) => Some(why),
			_ => None,
		})
	}

	fn ready(&self) {
		self.wait(|r| matches!(r, Report::Port(Port::Ready(_), _)).then_some(()));
	}

	/// How transfer 1 ended.
	fn end(&self) -> Step {
		self.wait(|r| match r {
			Report::Step(1, step) if !matches!(step, Step::Runs(..)) => Some(step),
			_ => None,
		})
	}

	fn send(&self, upload: Upload) -> Step {
		self.console.send(Job::Send(1, upload, flag()));
		self.end()
	}

	fn inspect(&self, path: &Path) -> Result<Package, String> {
		self.console.send(Job::Inspect(path.to_owned()));
		self.wait(|r| match r {
			Report::Package(package) => Some(package),
			_ => None,
		})
	}

	fn install(&self, package: Package) -> Step {
		self.console.send(Job::Install(1, package, flag()));
		self.end()
	}

	/// The answer to a job that ends in a sentence.
	fn answer(&self, job: Job) -> String {
		self.console.send(job);
		self.wait(|r| match r {
			Report::Done(text) | Report::Failed(text) => Some(text),
			_ => None,
		})
	}

	fn commands(&self) -> String {
		self.vita.lock().commands.join("\n")
	}

	fn has(&self, path: &str) -> bool {
		self.vita.lock().get(path).is_ok()
	}
}

/// A console behind the daemon. While the flag is set, it is busy with another program.
fn shared() -> (Bench, Arc<AtomicBool>) {
	let (vita, busy) = (State::new(), Arc::new(AtomicBool::new(false)));
	demo::fill(&vita);
	let (backend, flag) = (vita.clone(), busy.clone());
	let connect: Connect = Box::new(move |_, _| {
		Ok(Box::new(Shared {
			inner: demo::device(&backend, Link::Usb, |_, reply| reply),
			busy: flag.clone(),
		}))
	});
	let bench = Bench::with(vita, connect);
	bench.ready();
	(bench, busy)
}

struct Shared {
	inner: Box<dyn Vita>,
	busy: Arc<AtomicBool>,
}

impl Shared {
	fn turn(&mut self) -> Result<&mut dyn Vita, Error> {
		if self.busy.load(Ordering::Relaxed) {
			return Err(Error::Busy("another program runs \"write ux0:data/film.mp4\"".into()));
		}
		Ok(self.inner.as_mut())
	}
}

impl Vita for Shared {
	fn info(&mut self) -> Result<Info, Error> {
		self.inner.info()
	}

	fn list(&mut self, dir: &VitaPath) -> Result<Vec<Entry>, Error> {
		self.turn()?.list(dir)
	}

	fn stat(&mut self, path: &VitaPath) -> Result<Entry, Error> {
		self.turn()?.stat(path)
	}

	fn read(&mut self, path: &VitaPath, offset: u64, len: u64, sink: &mut dyn Write) -> Result<u64, Error> {
		self.turn()?.read(path, offset, len, sink)
	}

	fn write(
		&mut self,
		path: &VitaPath,
		size: u64,
		source: &mut dyn Read,
		options: WriteOptions,
		progress: &mut dyn FnMut(Progress),
	) -> Result<(), Error> {
		self.turn()?.write(path, size, source, options, progress)
	}

	fn mkdir(&mut self, path: &VitaPath) -> Result<(), Error> {
		self.turn()?.mkdir(path)
	}

	fn remove(&mut self, path: &VitaPath) -> Result<(), Error> {
		self.turn()?.remove(path)
	}

	fn rename(&mut self, from: &VitaPath, to: &VitaPath) -> Result<(), Error> {
		self.turn()?.rename(from, to)
	}

	fn replace(&mut self, from: &VitaPath, to: &VitaPath) -> Result<(), Error> {
		self.turn()?.replace(from, to)
	}

	fn run(&mut self, commands: &[Command]) -> Result<String, Error> {
		self.turn()?.run(commands)
	}

	fn set_access(&mut self, access: Access) {
		self.inner.set_access(access);
	}

	fn set_cancel(&mut self, cancel: Option<Cancel>) {
		self.inner.set_cancel(cancel);
	}
}

fn flag() -> Arc<AtomicBool> {
	Arc::default()
}

fn upload(from: &Path) -> Upload {
	Upload {
		from: from.to_owned(),
		folder: "ux0:data/from_pc".parse().unwrap(),
		create: true,
		answer: Answer::default(),
		accepted: false,
	}
}

impl Bench {
	/// Send this with the answer to everything that it asks.
	fn send_over(&self, mut upload: Upload, skip: bool) -> Step {
		let found = asks(self.send(upload.clone()));
		upload.answer = Answer::new(&found, skip);
		self.send(upload)
	}
}

fn done(name: &str) -> Step {
	ended(&[name][usize::from(name.is_empty())..], &[], "")
}

/// `vshIoMount`, as `vita-formats` knows it.
pub const MOUNT: u32 = 0x3C52_2C35;

/// A package with this program.
pub fn package(dir: &Path, id: &str, version: &str, eboot: &[u8]) -> PathBuf {
	let path = dir.join(format!("{id}-{version}.vpk"));
	fs::write(&path, demo::package(id, "A Game", version, eboot)).unwrap();
	path
}

#[test]
fn says_why_a_console_that_answers_has_no_files() {
	use std::net::TcpListener;
	use vita_link::net::Settings;

	let server = Server::start(State::new()).unwrap();
	let closes = TcpListener::bind("127.0.0.1:0").unwrap();
	let settings = Settings {
		ftp_port: closes.local_addr().unwrap().port(),
		..server.settings()
	};
	thread::spawn(move || closes.incoming().for_each(drop));
	let connect =
		move |_: Option<&str>, _| Ok(Box::new(Device::new(Net::connect_with("127.0.0.1", settings)?)) as Box<dyn Vita>);
	let bench = Bench::with(State::new(), Box::new(connect));
	assert!(bench.failed().contains("out of memory"));
}

#[test]
fn asks_before_it_replaces_a_file() {
	let bench = Bench::new();
	let dir = tempfile::tempdir().unwrap();
	let file = dir.path().join("notes.txt");
	let on_vita = "ux0:data/from_pc/notes.txt";
	fs::write(&file, "one").unwrap();
	assert_eq!(bench.send(upload(&file)), done("notes.txt"));
	fs::write(&file, "two").unwrap();
	let read = || bench.vita.lock().read(on_vita).unwrap().to_vec();
	let mut replace = upload(&file);
	let found = asks(bench.send(replace.clone()));
	assert_eq!(
		(names(&found), found.others, found.again),
		(vec!["notes.txt"], 0, false)
	);
	assert_eq!(read(), b"one");
	// Somebody plays on. The answer was about the file before that.
	replace.answer = Answer::new(&found, false);
	bench.write(on_vita, b"an hour of play");
	let found = asks(bench.send(replace.clone()));
	assert_eq!((found.again, found.files[0].old.size), (true, 15));
	assert_eq!(read(), b"an hour of play");
	replace.answer = Answer::new(&found, false);
	assert_eq!(bench.send(replace), done("notes.txt"));
	assert_eq!(read(), b"two");
	let missing = bench.send(upload(&dir.path().join("none")));
	assert!(
		matches!(&missing, Step::Failed(why) if why.contains("none")),
		"{missing:?}"
	);
}

#[test]
fn a_program_that_can_brick_the_console_is_never_sent() {
	let bench = Bench::new();
	let dir = tempfile::tempdir().unwrap();
	let folder = dir.path().join("patch");
	fs::create_dir_all(folder.join("deep")).unwrap();
	fs::write(folder.join("readme.txt"), "text").unwrap();
	let bad = folder.join("deep/eboot.bin");
	fs::write(&bad, demo::module("SceVshBridge", MOUNT)).unwrap();
	// Alone, in a folder, into an installed application, and also when the user agreed to everything.
	for from in [&bad, &folder] {
		for accepted in [false, true] {
			let step = bench.send(Upload {
				folder: "ux0:app/DEMO00001".parse().unwrap(),
				answer: Answer {
					skip: true,
					..Answer::default()
				},
				accepted,
				..upload(from)
			});
			let Step::Failed(why) = step else {
				panic!("{from:?} {accepted}: {step:?}")
			};
			assert!(
				why.starts_with("Not sent, because it can brick the Vita: ") && why.contains("eboot.bin"),
				"{why}"
			);
		}
	}
	let bad = fs::read(&bad).unwrap();
	assert!(bench.vita.lock().read("ux0:app/DEMO00001/eboot.bin").unwrap() != bad);
	assert!(!bench.has("ux0:app/DEMO00001/patch"));
}

#[test]
fn an_unsafe_program_is_sent_only_after_a_question() {
	let bench = Bench::new();
	let dir = tempfile::tempdir().unwrap();
	let plugin = dir.path().join("plugin.suprx");
	fs::write(&plugin, demo::module("ScePromoterUtil", 1)).unwrap();
	let step = bench.send(upload(&plugin));
	assert!(
		matches!(&step, Step::Unsafe(f) if f.len() == 1 && f[0].text.contains("plugin.suprx")),
		"{step:?}"
	);
	assert!(!bench.has("ux0:data/from_pc"));
	let accepted = Upload {
		accepted: true,
		..upload(&plugin)
	};
	assert_eq!(bench.send(accepted), done("plugin.suprx"));
	assert!(bench.has("ux0:data/from_pc/plugin.suprx"));
	// An ordinary program raises no question.
	let plain = dir.path().join("plain.suprx");
	fs::write(&plain, demo::module("SceLibKernel", 1)).unwrap();
	assert_eq!(bench.send(upload(&plain)), done("plain.suprx"));
}

#[test]
fn a_transfer_shows_progress_and_can_be_cancelled() {
	let bench = Bench::new();
	let dir = tempfile::tempdir().unwrap();
	let folder = dir.path().join("big");
	fs::create_dir(&folder).unwrap();
	fs::write(folder.join("a"), "small").unwrap();
	fs::write(folder.join("b"), vec![7; 20 << 20]).unwrap();
	let cancel = flag();
	bench.console.send(Job::Send(1, upload(&folder), cancel.clone()));
	let total = bench.wait(|r| match r {
		Report::Step(1, Step::Runs(_, p)) if p.done > 1 << 20 => Some(p.total),
		_ => None,
	});
	assert_eq!(total, (20 << 20) + 5);
	cancel.store(true, Ordering::Relaxed);
	assert_eq!(bench.end(), Step::Cancelled);
	assert!(!bench.has("ux0:data/from_pc/big/b"));
	// The next job is not cancelled with it.
	assert_eq!(bench.send(upload(&folder.join("a"))), done("a"));
}

#[test]
fn buttons_are_let_go_for_a_transfer_and_at_the_end() {
	let bench = Bench::new();
	let press = eframe::egui::Event::Key {
		key: eframe::egui::Key::X,
		physical_key: None,
		pressed: true,
		repeat: false,
		modifiers: Default::default(),
	};
	let keys = crate::input::keys::Keys::default();
	let held = crate::input::Board::default().event(&press, &keys, eframe::egui::Rect::NOTHING, false);
	bench.console.controls.focus(true, true);
	bench.console.controls.board(held.unwrap());
	while !bench.commands().contains("press cross") {
		thread::sleep(Duration::from_millis(1));
	}
	let dir = tempfile::tempdir().unwrap();
	let file = dir.path().join("f");
	fs::write(&file, "x").unwrap();
	assert_eq!(bench.send(upload(&file)), done("f"));
	assert_eq!(bench.answer(Job::Dark(true)), text::PANEL_DARK);
	let vita = bench.vita.clone();
	drop(bench);
	// How many commands go in one line depends on the moment.
	let lines = vita.lock().commands.join("; ");
	let sent: Vec<_> = lines.split("; ").filter(|l| !["version", "help"].contains(l)).collect();
	assert_eq!(
		sent,
		[
			"release all",
			"press cross",
			"release cross",
			"release all",
			"press cross",
			"panel off",
			"release cross",
			"panel on"
		]
	);
}

/// The console is in the middle of a command for as long as the test wants, so no speed of a machine counts.
#[test]
fn a_slow_console_is_not_behind_the_mouse() {
	let vita = State::new();
	let backend = vita.clone();
	let ((began, begins), (done, waits)) = (channel(), channel::<()>());
	let mut gate = Some((began, waits));
	let connect: Connect = Box::new(move |_, _| {
		let (began, waits) = gate.take().expect("one connection");
		Ok(demo::device(&backend, Link::Usb, move |line, reply| {
			if line.contains("stick") {
				let _ = began.send(line.to_owned());
				let _ = waits.recv();
			}
			reply
		}))
	});
	let bench = Bench::with(vita, connect);
	bench.ready();
	let controls = &bench.console.controls;
	controls.focus(true, true);
	let next = || begins.recv_timeout(Duration::from_secs(10)).expect("a command");
	let mut turn = None;
	let mut mouse = |x, now| {
		let (by, feel) = (vec2(x, 0.0), Feel::default());
		turn = Turn::new(turn, by, feel, now);
		controls.turn(by, feel, now);
		let [x, y] = turn.unwrap().stick();
		format!("press right-stick {x} {y}")
	};
	// No turn of this time ends by itself.
	let later = Instant::now() + Duration::from_secs(3600);
	let first = mouse(10.0, later);
	assert!(next().ends_with(&first));
	for round in 0..20 {
		let by = if round % 2 == 0 { 1.0 } else { -1.0 };
		let places: Vec<_> = (0..50).map(|_| mouse(by, later)).collect();
		done.send(()).unwrap();
		assert_eq!(next(), places[49], "only the newest place");
	}
	// The mouse stops, and nobody says so.
	let last = mouse(1.0, Instant::now());
	done.send(()).unwrap();
	assert_eq!(next(), last);
	done.send(()).unwrap();
	assert_eq!(next(), "release right-stick");
	done.send(()).unwrap();
	assert!(!controls.holds());
}

#[test]
fn a_console_that_is_ready_takes_the_mouse() {
	let vita = State::new();
	let ((told, hears), (done, waits)) = (channel(), channel::<()>());
	let waits = Mutex::new(waits);
	let console = Console::new(
		Box::new(move |_, _| Ok(demo::device(&vita, Link::Usb, |_, reply| reply))),
		Target::Usb,
		move |report| {
			if matches!(report, Report::Port(Port::Ready(_), _)) {
				let _ = told.send(());
				let _ = waits.lock().unwrap().recv();
			}
		},
	);
	hears.recv_timeout(Duration::from_secs(10)).unwrap();
	// The thread did nothing after its word.
	console.controls.focus(true, true);
	console.controls.turn(vec2(300.0, 0.0), Feel::default(), Instant::now());
	assert!(console.controls.holds());
	done.send(()).unwrap();
}

#[test]
fn lists_applications_with_name_and_icon() {
	let bench = Bench::new();
	bench.console.send(Job::Apps);
	let ids = bench.wait(|r| match r {
		Report::Apps(ids) => Some(ids),
		_ => None,
	});
	assert_eq!(ids.len(), 9);
	let app = bench.wait(|r| match r {
		Report::App(app) if app.id.as_str() == "DEMO00004" => Some(app),
		_ => None,
	});
	assert_eq!((app.name.as_str(), app.version.as_str()), ("星の旅", "01.00"));
	assert_eq!(app.icon.unwrap().resolution(), [128, 128]);
}

#[test]
fn a_bought_game_has_the_picture_of_the_home_screen() {
	let bench = Bench::new();
	let id = demo::BOUGHT[1];
	let read = |path: String| {
		read_small(
			demo::device(&bench.vita, Link::Usb, |_, r| r).as_mut(),
			&path.parse().unwrap(),
		)
	};
	let own = read(format!("ux0:app/{id}/sce_sys/icon0.png")).unwrap().unwrap();
	assert!(picture(&own).is_none(), "it is encrypted");
	bench.console.send(Job::Apps);
	let icon = bench.wait(|r| match r {
		Report::App(app) if app.id.as_str() == id => Some(app.icon),
		_ => None,
	});
	let plain = read(format!("ur0:appmeta/{id}/icon0.png")).unwrap().unwrap();
	assert!(icon.is_some() && icon == picture(&plain));
}

/// A console over Wi-Fi where this happens before a file is read.
fn wireless(hook: impl Fn(&str) -> Result<(), Error> + Clone + Send + 'static) -> Bench {
	let vita = State::new();
	demo::fill(&vita);
	let backend = vita.clone();
	let connect: Connect = Box::new(move |_, _| {
		let hook = hook.clone();
		Ok(Box::new(moody_on(Link::Net, &backend, move |what, path| {
			if what == "get" { hook(path) } else { Ok(()) }
		})))
	});
	let bench = Bench::to(vita, connect, Target::Wifi(Ipv4Addr::new(192, 168, 1, 20)));
	bench.ready();
	bench
}

#[test]
fn an_application_keeps_its_own_picture_when_the_home_screen_cannot_be_read() {
	let bench = wireless(|path| {
		if path.starts_with("ur0:") {
			return Err(Error::Refused("550 Could not open the file".into()));
		}
		Ok(())
	});
	bench.console.send(Job::Apps);
	let icon = bench.wait(|r| match r {
		Report::App(app) if app.id.as_str() == "DEMO00004" => Some(app.icon),
		_ => None,
	});
	assert!(icon.is_some());
}

/// The same, and the first reads of one file fail. It counts all reads of that file.
fn flaky(file: &'static str, times: usize) -> (Bench, Arc<AtomicUsize>) {
	let reads = Arc::new(AtomicUsize::new(0));
	let count = reads.clone();
	let bench = wireless(move |path| {
		if path == file && count.fetch_add(1, Ordering::Relaxed) < times {
			return Err(Error::Refused("550 Could not open the file".into()));
		}
		Ok(())
	});
	(bench, reads)
}

const SFO: &str = "ux0:app/DEMO00002/sce_sys/param.sfo";

#[test]
fn a_name_that_was_not_read_is_read_again() {
	let (bench, reads) = flaky(SFO, usize::from(TRIES) - 1);
	bench.console.send(Job::Apps);
	let mut noted = false;
	let name = bench.wait(|r| match r {
		Report::App(app) if app.id.as_str() == "DEMO00002" => Some(app.name),
		Report::Note(_) => {
			noted = true;
			None
		}
		_ => None,
	});
	assert_eq!((name.as_str(), noted), ("Night Train", false));
	assert_eq!(reads.load(Ordering::Relaxed), usize::from(TRIES));
}

#[test]
fn a_name_that_cannot_be_read_gets_one_line_in_the_log() {
	let (bench, reads) = flaky(SFO, usize::from(TRIES));
	bench.console.send(Job::Apps);
	let note = bench.wait(|r| match r {
		Report::Note(text) => Some(text),
		_ => None,
	});
	assert!(note.starts_with("DEMO00002 was not read: "), "{note}");
	assert_eq!(reads.load(Ordering::Relaxed), usize::from(TRIES));
	bench.console.look(false);
	bench.answer(Job::Unlock);
	assert_eq!(reads.load(Ordering::Relaxed), usize::from(TRIES), "it stays away");
	// F5 reads it again.
	bench.console.send(Job::Places);
	bench.wait(|r| matches!(r, Report::App(app) if app.name == "Night Train").then_some(()));
}

#[test]
fn a_file_that_was_not_read_is_read_again() {
	let seen = |bench: &Bench, want: &Want| {
		bench.console.want(vec![want.clone()]);
		let mut notes = Vec::new();
		let look = bench.wait(|r| match r {
			Report::Seen(_, _, look) => Some(look),
			Report::Note(text) => {
				notes.push(text);
				None
			}
			_ => None,
		});
		(look, notes)
	};
	const FILE: &str = "ux0:data/small.txt";
	let (bench, _) = flaky(FILE, usize::from(TRIES) - 1);
	let want = bench.write(FILE, b"text");
	let (look, notes) = seen(&bench, &want);
	assert_eq!((look.text.as_str(), look.note, notes.len()), ("text", "", 0));

	let (bench, reads) = flaky(FILE, usize::MAX);
	let want = bench.write(FILE, b"text");
	let (look, notes) = seen(&bench, &want);
	assert_eq!((look.text.as_str(), look.note), ("", text::FILE_NOT_READ));
	assert!(notes.len() == 1 && notes[0].starts_with("ux0:data/small.txt was not read: "));
	assert_eq!(reads.load(Ordering::Relaxed), usize::from(TRIES));

	// One that is gone is not asked for again.
	let (bench, reads) = flaky(FILE, 0);
	let (look, notes) = seen(&bench, &want);
	assert_eq!((look.note, notes.len()), (text::FILE_NOT_READ, 0));
	assert_eq!(reads.load(Ordering::Relaxed), 1);
}

#[test]
fn names_on_the_window_come_first() {
	let bench = wireless(|_| {
		thread::sleep(Duration::from_millis(20));
		Ok(())
	});
	bench.console.send(Job::Apps);
	bench.wait(|r| matches!(r, Report::Apps(_)).then_some(()));
	bench.console.name(vec!["VITASHELL".parse().unwrap()]);
	let mut before = 0;
	bench.wait(|r| match r {
		Report::App(app) if app.id.as_str() == "VITASHELL" => Some(()),
		Report::App(_) => {
			before += 1;
			None
		}
		_ => None,
	});
	assert!(before < 4, "{before} came before it");
}

#[test]
fn starts_ends_and_removes_applications() {
	let bench = Bench::new();
	let id: TitleId = "DEMO00001".parse().unwrap();
	assert_eq!(bench.answer(Job::Launch(id.clone())), "DEMO00001 was started.");
	assert_eq!(
		bench.answer(Job::Launch("NOTTHERE1".parse().unwrap())),
		"No such file or directory: ux0:app/NOTTHERE1; NOTTHERE1 is not installed."
	);
	assert_eq!(bench.answer(Job::Quit(id.clone())), "DEMO00001 was ended.");
	assert_eq!(bench.answer(Job::Remove(id)), "DEMO00001 was removed.");
	assert_eq!(
		bench.answer(Job::Remove("VITASHELL".parse().unwrap())),
		"Not allowed: VitaShell stays: it is what repairs a Vita."
	);
	let commands = bench.commands();
	assert!(commands.contains("uninstall DEMO00001") && !commands.contains("uninstall VITASHELL"));
}

#[test]
fn inspects_a_package_and_installs_it() {
	let bench = Bench::new();
	let dir = tempfile::tempdir().unwrap();
	let inspect = |path: &Path| bench.inspect(path).unwrap();
	let plain = demo::module("SceLibKernel", 1);
	let first = package(dir.path(), "GAME00001", "01.00", &plain);
	let seen = inspect(&first);
	assert_eq!((seen.name.as_str(), seen.id.as_str()), ("A Game", "GAME00001"));
	assert_eq!((seen.installed.as_deref(), seen.level()), (None, None), "{seen:?}");
	assert_eq!(bench.install(seen), done(""));
	assert!(bench.has("ux0:app/GAME00001/eboot.bin"));
	let second = package(dir.path(), "GAME00001", "01.10", &plain);
	assert_eq!(inspect(&second).installed.as_deref(), Some("01.00"));

	// Even a job that nobody should send is refused.
	let bad = package(dir.path(), "BAD000001", "01.00", &demo::module("SceVshBridge", MOUNT));
	let bad = inspect(&bad);
	assert_eq!(bad.level(), Some(Level::Danger));
	assert!(matches!(bench.install(bad), Step::Failed(why) if why.contains("brick")));
	assert!(!bench.has("ux0:app/BAD000001"));

	let text = dir.path().join("text.vpk");
	fs::write(&text, "no package").unwrap();
	let why = bench.inspect(&text).unwrap_err();
	assert!(why.starts_with("text.vpk cannot be installed. "), "{why}");
}

/// An answer counts for what the question showed, and for nothing that changed after it.
#[test]
fn installs_only_what_the_user_saw() {
	let bench = Bench::new();
	let dir = tempfile::tempdir().unwrap();
	let version = |bench: &Bench| {
		let app = "DEMO00001".parse().unwrap();
		let sfo = read_sfo(demo::device(&bench.vita, Link::Usb, |_, reply| reply).as_mut(), &app);
		sfo.unwrap().unwrap().version().unwrap().to_owned()
	};
	let path = package(dir.path(), "DEMO00001", "00.01", &demo::module("SceLibKernel", 1));
	let seen = bench.inspect(&path).unwrap();
	assert_eq!(seen.installed.as_deref(), Some("01.02"));
	// Nobody was asked: the console was away when the package was looked at.
	let unknown = Package {
		installed: None,
		..seen.clone()
	};
	assert_eq!(bench.install(unknown), Step::Ask(Box::new(seen.clone())));
	// Another version than the one on the question.
	let other = Package {
		installed: Some("01.00".into()),
		..seen.clone()
	};
	assert_eq!(bench.install(other), Step::Ask(Box::new(seen.clone())));
	assert_eq!(version(&bench), "01.02");
	assert!(!bench.commands().contains("destroy") && !bench.commands().contains("kill"));
	// The file changed since.
	fs::copy(
		package(dir.path(), "DEMO00001", "00.02", &demo::module("ScePromoterUtil", 1)),
		&path,
	)
	.unwrap();
	let Step::Ask(now) = bench.install(seen) else {
		panic!("it was installed")
	};
	assert_eq!((now.version.as_str(), now.level()), ("00.02", Some(Level::Warning)));
	assert_eq!(bench.install(*now), done(""));
	assert_eq!(version(&bench), "00.02");
}

#[test]
fn a_package_is_not_called_new_while_nobody_can_look() {
	let (bench, busy) = shared();
	let dir = tempfile::tempdir().unwrap();
	let path = package(dir.path(), "DEMO00001", "00.01", &demo::module("SceLibKernel", 1));
	busy.store(true, Ordering::Relaxed);
	let why = bench.inspect(&path).unwrap_err();
	assert!(why.contains("another program"), "{why}");
}

#[test]
fn a_package_is_checked_under_any_name_and_in_a_folder() {
	let bench = Bench::new();
	let dir = tempfile::tempdir().unwrap();
	let folder = dir.path().join("downloads");
	fs::create_dir(&folder).unwrap();
	let bad = package(&folder, "BAD000001", "01.00", &demo::module("SceVshBridge", MOUNT));
	let zip = dir.path().join("game.zip");
	fs::copy(&bad, &zip).unwrap();
	for from in [&folder, &zip] {
		let accepted = Upload {
			accepted: true,
			..upload(from)
		};
		let step = bench.send(accepted);
		assert!(
			matches!(&step, Step::Failed(why) if why.starts_with("Not sent, because it can brick the Vita: ")),
			"{step:?}"
		);
	}
	// One that cannot be checked is a question.
	let mut damaged = fs::read(&bad).unwrap();
	let directory = damaged.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
	damaged[directory] = b'X';
	fs::write(&zip, damaged).unwrap();
	let step = bench.send(upload(&zip));
	assert!(
		matches!(&step, Step::Unsafe(f) if f.len() == 1 && f[0].text.contains("game.zip is a ZIP archive")),
		"{step:?}"
	);
	assert!(!bench.has("ux0:data/from_pc"));
	let accepted = Upload {
		accepted: true,
		..upload(&zip)
	};
	assert_eq!(bench.send(accepted), done("game.zip"));
	// An ordinary archive raises no question.
	let plain = dir.path().join("pictures.zip");
	let mut archive = rawzip::ZipArchiveWriter::new(File::create(&plain).unwrap());
	archive.new_dir("empty/").create().unwrap();
	archive.finish().unwrap();
	assert_eq!(bench.send(upload(&plain)), done("pictures.zip"));
}

#[test]
fn counts_every_file_that_an_upload_would_replace() {
	let bench = Bench::new();
	let dir = tempfile::tempdir().unwrap();
	let folder = dir.path().join("saves");
	fs::create_dir_all(folder.join("deep")).unwrap();
	for name in ["b.bin", "a.bin", "deep/c.bin"] {
		fs::write(folder.join(name), "one").unwrap();
	}
	assert_eq!(bench.send(upload(&folder)), done("saves"));
	fs::write(folder.join("new.bin"), "two").unwrap();
	let found = asks(bench.send(upload(&folder)));
	assert_eq!(names(&found), ["saves/a.bin", "saves/b.bin", "saves/deep/c.bin"]);
	assert_eq!((found.folders.as_slice(), found.others), (&["saves".to_owned()][..], 1));
	assert!(
		!bench.has("ux0:data/from_pc/saves/new.bin"),
		"a part was sent before the question"
	);
	// Agreed to fewer files than there are now.
	let mut two = upload(&folder);
	two.answer = Answer::new(&found, false);
	two.answer.replace.truncate(2);
	assert_eq!(names(&asks(bench.send(two))), names(&found));
	assert_eq!(bench.send_over(upload(&folder), false), done("saves"));
	assert!(bench.has("ux0:data/from_pc/saves/new.bin"));
}

#[test]
fn skip_sends_the_files_that_are_not_there() {
	let bench = Bench::new();
	let dir = tempfile::tempdir().unwrap();
	let folder = dir.path().join("saves");
	fs::create_dir(&folder).unwrap();
	fs::write(folder.join("a.bin"), "one").unwrap();
	assert_eq!(bench.send(upload(&folder)), done("saves"));
	fs::write(folder.join("a.bin"), "two").unwrap();
	fs::write(folder.join("new.bin"), "two").unwrap();
	assert_eq!(
		bench.send_over(upload(&folder), true),
		ended(&["saves"], &["saves"], &text::kept(1))
	);
	let read = |name: &str| {
		bench
			.vita
			.lock()
			.read(&format!("ux0:data/from_pc/saves/{name}"))
			.unwrap()
			.to_vec()
	};
	assert_eq!([read("a.bin"), read("new.bin")], [b"one", b"two"]);
}

#[test]
fn asks_before_it_adds_to_a_folder_of_the_console() {
	let bench = Bench::new();
	let dir = tempfile::tempdir().unwrap();
	let folder = dir.path().join("saves");
	fs::create_dir_all(folder.join("deep")).unwrap();
	fs::write(folder.join("deep/new.bin"), "new").unwrap();
	let path = "ux0:data/from_pc/saves";
	for folder in ["ux0:data/from_pc", path] {
		bench.vita.lock().mkdir(folder).unwrap();
	}
	// An empty one is nobody's.
	assert_eq!(bench.send(upload(&folder)), done("saves"));
	bench.vita.lock().remove(&format!("{path}/deep/new.bin")).unwrap();
	bench.write(&format!("{path}/last year"), b"old");
	let found = asks(bench.send(upload(&folder)));
	assert_eq!((found.folders.as_slice(), found.others), (&["saves".to_owned()][..], 1));
	assert!(found.files.is_empty() && !bench.has(&format!("{path}/deep/new.bin")));
	assert_eq!(bench.send_over(upload(&folder), false), done("saves"));
	assert!(bench.has(&format!("{path}/deep/new.bin")) && bench.has(&format!("{path}/last year")));
}

/// A port that never answers: the try to connect goes on until it is cancelled. It tells which address was tried.
fn silent() -> (Connect, Receiver<Option<String>>) {
	let (tell, tries) = channel();
	let connect: Connect = Box::new(move |address, cancel| {
		let _ = tell.send(address.map(str::to_owned));
		while address.is_none() && !cancel() {
			thread::sleep(Duration::from_millis(1));
		}
		let _ = tell.send(Some("left".to_owned()));
		Err(Error::Cancelled)
	});
	(connect, tries)
}

#[test]
fn a_port_that_never_answers_is_left_for_another_console_and_at_the_end() {
	let next = || Some("left".to_owned());
	let wait = |tries: &Receiver<_>| tries.recv_timeout(Duration::from_secs(10)).expect("a try");
	let (connect, tries) = silent();
	let bench = Bench::with(State::new(), connect);
	assert_eq!(wait(&tries), None);
	bench
		.console
		.send(Job::Connect(Target::Wifi(Ipv4Addr::new(192, 168, 1, 20))));
	assert_eq!((wait(&tries), wait(&tries)), (next(), Some("192.168.1.20".to_owned())));
	assert_eq!(wait(&tries), next());
	bench.console.send(Job::Connect(Target::Usb));
	assert_eq!(wait(&tries), None);
	// The process may end now, so the port must be closed.
	drop(bench);
	assert_eq!(tries.try_recv(), Ok(next()));
}

/// The console has the order to install already when the user cancels, or when the connection breaks.
#[test]
fn an_installation_that_can_go_on_is_not_called_cancelled() {
	for cancels in [true, false] {
		let vita = State::new();
		demo::fill(&vita);
		let (backend, cancel) = (vita.clone(), flag());
		let late = cancel.clone();
		let connect: Connect = Box::new(move |_, _| {
			let late = late.clone();
			Ok(demo::device(&backend, Link::Net, move |line, reply| {
				if !line.starts_with("promote") {
					return reply;
				}
				late.store(cancels, Ordering::Relaxed);
				if cancels {
					reply
				} else {
					Err(Error::Disconnected("asleep".into()))
				}
			}))
		});
		let bench = Bench::with(vita, connect);
		bench.ready();
		let dir = tempfile::tempdir().unwrap();
		let new = package(dir.path(), "DEMO00001", "09.99", &demo::module("SceLibKernel", 1));
		let seen = bench.inspect(&new).unwrap();
		bench.console.send(Job::Install(1, seen, cancel));
		assert_eq!(bench.end(), Step::Failed(text::MAY_INSTALL.into()), "{cancels}");
		bench.wait(|r| matches!(r, Report::Apps(_)).then_some(()));
		assert_eq!(bench.inspect(&new).unwrap().installed.unwrap(), "09.99");
	}
}

/// Another console gets the address of the first one, and the driver opens its lost session again without a word.
#[test]
fn another_console_at_the_same_address_is_another_one() {
	let (here, away) = (State::new(), State::new());
	for (state, what) in [(&here, "first"), (&away, "second")] {
		let mut vita = state.lock();
		vita.write("ux0:data/note", what.into()).unwrap();
		vita.write("ux0:id.dat", b"the same size".to_vec()).unwrap();
		vita.mkdir("ux0:app/ABCD00001").unwrap();
	}
	// Written at another time.
	away.lock().write("ux0:id.dat", b"the same size".to_vec()).unwrap();
	let server = Server::start(here.clone()).unwrap();
	let settings = server.settings();
	let connect: Connect =
		Box::new(move |_, _| Ok(Box::new(Device::new(Net::connect_with("127.0.0.1", settings)?)) as Box<dyn Vita>));
	let bench = Bench::to(here.clone(), connect, Target::Wifi(Ipv4Addr::LOCALHOST));
	bench.ready();
	let rename = |to: &str| {
		let path = |name: &str| format!("ux0:data/{name}").parse().unwrap();
		bench.console.send(Job::Rename(path("note"), path(to)));
	};
	// The same console after a break.
	server.disconnect();
	bench.console.send(Job::Folder("ux0:data/new".parse().unwrap()));
	assert_eq!(bench.wait(changed), text::created("new"));

	// From now on the address is the one of the second console.
	std::mem::swap(&mut *here.lock(), &mut *away.lock());
	server.disconnect();
	rename("other");
	bench.console.send(Job::Remove("ABCD00001".parse().unwrap()));
	for _ in 0..2 {
		let failed = |r| match r {
			Report::Failed(why) => Some(why),
			_ => None,
		};
		assert_eq!(bench.wait(failed), text::OTHER_CONNECTION);
	}
	assert!(bench.has("ux0:data/note") && !bench.commands().contains("uninstall"));
	// What is asked for now is about this one.
	bench.console.look(false);
	bench.ready();
	rename("other");
	assert_eq!(bench.wait(changed), text::renamed("note", "other"));
}

fn changed(report: Report) -> Option<String> {
	match report {
		Report::Changed(_, _, text) => Some(text),
		_ => None,
	}
}

#[test]
fn names_the_leftover_of_a_change_of_capitals_and_keeps_an_older_one() {
	let vita = State::new();
	let breaks = flag();
	let cuts = breaks.clone();
	let bench = uneasy(vita, move |request, path| {
		match request == "rename" && path.ends_with(".vita-old") && cuts.load(Ordering::Relaxed) {
			true => Err(Error::Disconnected("the cable".into())),
			false => Ok(()),
		}
	});
	let dir = tempfile::tempdir().unwrap();
	let file = dir.path().join("a.txt");
	fs::write(&file, "new").unwrap();
	bench.vita.lock().mkdir("ux0:data/from_pc").unwrap();
	bench.write("ux0:data/from_pc/a.txt", b"now");
	bench.write("ux0:data/from_pc/a.txt.vita-old", b"the only good one");
	assert_eq!(bench.send_over(upload(&file), false), done("a.txt"));
	let kept = bench
		.vita
		.lock()
		.read("ux0:data/from_pc/a.txt.vita-old-1")
		.map(<[u8]>::to_vec);
	assert_eq!(kept.unwrap(), b"the only good one");

	breaks.store(true, Ordering::Relaxed);
	bench.write("ux0:data/Save.bin", b"the only one");
	let path = |name: &str| format!("ux0:data/{name}").parse().unwrap();
	bench.console.send(Job::Rename(path("Save.bin"), path("save.bin")));
	let said = bench.wait(changed);
	assert!(said.contains("Save.bin.vita-old"), "{said}");
}

/// The panel was turned off on the first console. Nobody asked for it on the second one.
#[test]
fn the_next_console_keeps_its_panel_on() {
	let (first, second, gone) = (State::new(), State::new(), flag());
	let (a, b, away) = (first.clone(), second.clone(), gone.clone());
	let connect: Connect = Box::new(move |_, _| {
		if away.load(Ordering::Relaxed) {
			return Ok(demo::device(&b, Link::Net, |_, reply| reply));
		}
		let away = away.clone();
		Ok(Box::new(moody(&a, move |_, _| match away.load(Ordering::Relaxed) {
			true => Err(Error::Disconnected("it went".into())),
			false => Ok(()),
		})))
	});
	let bench = Bench::with(first, connect);
	bench.ready();
	bench.console.send(Job::Dark(true));
	bench.wait(|r| (r == Report::Dark(true)).then_some(()));
	gone.store(true, Ordering::Relaxed);
	bench.console.look(false);
	bench.wait(|r| matches!(r, Report::Port(_, 0)).then_some(()));
	bench.console.look(false);
	bench.wait(|r| (r == Report::Dark(false)).then_some(()));
	bench.ready();
	let asked = second.lock().commands.join("; ");
	assert!(!asked.contains("panel off"), "{asked}");
}

#[test]
fn asks_for_the_video_plugin_once() {
	let bench = Bench::new();
	let asked = |bench: &Bench| bench.commands().matches("usb video").count();
	let click = Instant::now();
	bench.console.send(Job::StartVideo(click));
	bench.console.send(Job::StartVideo(click));
	bench.wait(|r| (r == Report::VideoAsked).then_some(()));
	assert_eq!(bench.answer(Job::Unlock), text::UNLOCKED);
	assert_eq!(asked(&bench), 1);
	// Tried again later, and once more just before the video came by itself.
	bench.console.send(Job::StartVideo(Instant::now()));
	bench.wait(|r| (r == Report::VideoAsked).then_some(()));
	let old = Instant::now();
	bench.console.look(true);
	bench.console.send(Job::StartVideo(old));
	assert_eq!(bench.answer(Job::Unlock), text::UNLOCKED);
	assert_eq!(asked(&bench), 2);
}

#[test]
fn a_busy_console_did_not_refuse_the_video_plugin() {
	let (bench, busy) = shared();
	busy.store(true, Ordering::Relaxed);
	bench.console.send(Job::StartVideo(Instant::now()));
	let told = bench.wait(|r| match r {
		Report::VideoAsked | Report::VideoRefused | Report::VideoNotAsked(_) => Some(r),
		_ => None,
	});
	assert!(
		matches!(&told, Report::VideoNotAsked(why) if why.contains("another program")),
		"{told:?}"
	);
}

#[test]
fn names_of_applications_come_when_another_program_is_done() {
	let (bench, busy) = shared();
	bench.console.send(Job::Apps);
	bench.wait(|r| matches!(r, Report::Apps(_)).then_some(()));
	busy.store(true, Ordering::Relaxed);
	thread::sleep(Duration::from_millis(200));
	busy.store(false, Ordering::Relaxed);
	bench.wait(|r| matches!(r, Report::App(app) if app.id.as_str() == "VITASHELL").then_some(()));
}

#[test]
fn the_panel_is_what_the_console_says() {
	let vita = State::new();
	let backend = vita.clone();
	let refuse = Arc::new(AtomicBool::new(true));
	let refuses = refuse.clone();
	let bench = Bench::with(
		vita,
		Box::new(move |_, _| {
			let refuse = refuse.clone();
			Ok(demo::device(&backend, Link::Usb, move |line, reply| {
				if line.starts_with("panel") && refuse.load(Ordering::Relaxed) {
					return Err(Error::Refused("no such function".into()));
				}
				reply
			}))
		}),
	);
	bench.ready();
	let dark = |dark| {
		bench.console.send(Job::Dark(dark));
		bench.wait(|r| match r {
			Report::Dark(dark) => Some(dark),
			_ => None,
		})
	};
	assert!(!dark(true));
	refuses.store(false, Ordering::Relaxed);
	assert!(dark(true));
	refuses.store(true, Ordering::Relaxed);
	assert!(dark(false), "it could not be lit");
}

/// A console on which one command takes some seconds, and which has a dark panel.
fn slow(seconds: u64) -> Bench {
	let vita = State::new();
	demo::fill(&vita);
	let backend = vita.clone();
	let connect: Connect = Box::new(move |_, _| {
		Ok(demo::device(&backend, Link::Usb, move |line, reply| {
			if line.starts_with("launch") {
				thread::sleep(Duration::from_secs(seconds));
			}
			reply
		}))
	});
	let bench = Bench::with(vita, connect);
	bench.ready();
	bench
}

#[test]
fn the_panel_is_lit_again_when_the_window_closes_during_a_long_job() {
	let mut bench = slow(6);
	let vita = bench.vita.clone();
	bench.console.send(Job::Dark(true));
	bench.wait(|r| (r == Report::Dark(true)).then_some(()));
	bench.console.send(Job::Launch("DEMO00001".parse().unwrap()));
	thread::sleep(Duration::from_millis(200));
	bench.console.close(Instant::now() + crate::QUIT);
	assert!(vita.lock().commands.join("; ").ends_with("panel on"));
	assert!(!bench.console.dark.load(Ordering::Relaxed));
}

#[test]
fn closing_waits_only_for_what_has_to_be_put_right() {
	let quick = |console: &mut Console, until: Duration| {
		let start = Instant::now();
		console.close(start + until);
		start.elapsed()
	};
	// Nothing answers behind the port.
	let mut silent = Bench::with(
		State::new(),
		Box::new(|_, cancel| {
			while !cancel() {
				thread::sleep(Duration::from_millis(5));
			}
			Err(Error::Cancelled)
		}),
	);
	thread::sleep(Duration::from_millis(50));
	let time = quick(&mut silent.console, crate::QUIT);
	assert!(time < Duration::from_secs(1), "{time:?}");
	// Something runs that needs nobody.
	let mut bench = slow(5);
	bench.console.send(Job::Launch("DEMO00001".parse().unwrap()));
	thread::sleep(Duration::from_millis(200));
	let time = quick(&mut bench.console, crate::QUIT);
	assert!(time < Duration::from_secs(1), "{time:?}");
	// The limit holds, and then the panel is known to be dark.
	let mut bench = slow(5);
	bench.console.send(Job::Dark(true));
	bench.wait(|r| (r == Report::Dark(true)).then_some(()));
	bench.console.send(Job::Launch("DEMO00001".parse().unwrap()));
	thread::sleep(Duration::from_millis(200));
	let time = quick(&mut bench.console, Duration::from_millis(300));
	assert!(time < Duration::from_secs(1), "{time:?}");
	assert!(bench.console.dark.load(Ordering::Relaxed));
}

#[test]
fn quitting_ends_the_look_at_a_large_folder() {
	let bench = Bench::new();
	let dir = tempfile::tempdir().unwrap();
	for n in 0..20_000 {
		File::create(dir.path().join(n.to_string())).unwrap();
	}
	bench.console.send(Job::Send(1, upload(dir.path()), flag()));
	thread::sleep(Duration::from_millis(20));
	bench.console.stop.store(true, Ordering::Relaxed);
	assert_eq!(bench.end(), Step::Cancelled);
}

#[test]
fn tells_what_is_wrong_with_the_line_and_connects_again() {
	let (vita, denied) = (State::new(), Arc::new(AtomicBool::new(true)));
	let (backend, refuse) = (vita.clone(), denied.clone());
	let connect: Connect = Box::new(move |_, _| {
		if refuse.load(Ordering::Relaxed) {
			Err(Error::PermissionDenied("/dev/ttyACM0".into()))
		} else {
			Ok(demo::device(&backend, Link::Usb, |_, reply| reply))
		}
	});
	let bench = Bench::with(vita, connect);
	assert_eq!(bench.wait(Some), Report::Port(Port::Denied("/dev/ttyACM0".into()), 0));
	assert_eq!(bench.answer(Job::Unlock), text::NOT_CONNECTED);
	denied.store(false, Ordering::Relaxed);
	bench.console.look(false);
	bench.ready();
	assert_eq!(bench.answer(Job::Unlock), text::UNLOCKED);
	let commands = bench.commands();
	assert!(commands.contains("press front-touch 0 1805 109") && commands.contains("press front-touch 0 864 653"));
	assert!(commands.ends_with("release front-touch 0"), "{commands}");
	bench.console.send(Job::Screenshot);
	assert!(matches!(bench.wait(Some), Report::Screenshot(png) if png.starts_with(b"\x89PNG")));
}

#[test]
fn a_console_on_wifi_is_tried_again_only_when_somebody_asks() {
	let (vita, tries) = (State::new(), Arc::new(Mutex::new(Vec::new())));
	let (backend, log, awake) = (vita.clone(), tries.clone(), Arc::new(AtomicBool::new(false)));
	let answers = awake.clone();
	let connect: Connect = Box::new(move |address, _| {
		log.lock().unwrap().push(address.map(str::to_owned));
		let answers = answers.clone();
		if address.is_none() || !answers.load(Ordering::Relaxed) {
			return Err(Error::Disconnected("nobody".into()));
		}
		Ok(Box::new(moody_on(Link::Net, &backend, move |_, _| {
			if answers.load(Ordering::Relaxed) {
				Ok(())
			} else {
				Err(Error::Disconnected("asleep".into()))
			}
		})))
	});
	let here = Ipv4Addr::new(192, 168, 1, 20);
	let bench = Bench::to(vita, connect, Target::Wifi(here));
	let gone = || {
		bench.wait(|r| match r {
			Report::NoAnswer(address, why, silent) => Some((address, why, silent)),
			_ => None,
		})
	};
	assert_eq!(gone(), (here, "No connection to the console: nobody.".to_owned(), true));
	// Neither a device on USB nor a job tries it again.
	bench.console.look(false);
	assert_eq!(bench.answer(Job::Unlock), text::NOT_CONNECTED);
	assert_eq!(tries.lock().unwrap().len(), 1);

	awake.store(true, Ordering::Relaxed);
	bench.console.send(Job::Connect(Target::Wifi(here)));
	bench.ready();
	bench.console.send(Job::Dark(true));
	bench.wait(|r| (r == Report::Dark(true)).then_some(()));

	// It goes away: one more try, and then no more.
	awake.store(false, Ordering::Relaxed);
	bench.console.look(false);
	bench.wait(|r| (r == Report::Port(Port::Unknown, 0)).then_some(()));
	bench.console.look(false);
	gone();
	assert_eq!(tries.lock().unwrap().len(), 3);

	// The console is left as it was found.
	awake.store(true, Ordering::Relaxed);
	bench.console.send(Job::Connect(Target::Wifi(here)));
	bench.ready();
	bench.console.send(Job::Dark(true));
	bench.console.send(Job::Unlock);
	bench.console.send(Job::Connect(Target::Usb));
	for done in [text::PANEL_DARK, text::UNLOCKED] {
		assert_eq!(
			bench.wait(|r| matches!(r, Report::Done(_)).then_some(r)),
			Report::Done(done.into())
		);
	}
	bench.wait(|r| (r == Report::Port(Port::Unknown, 0)).then_some(()));
	assert!(bench.commands().ends_with("panel on"), "{}", bench.commands());
	assert_eq!(bench.answer(Job::Unlock), text::NOT_CONNECTED);
	assert_eq!(tries.lock().unwrap().last(), Some(&None));
}

#[test]
fn a_console_that_the_command_line_names_has_a_reason() {
	let connect: Connect = Box::new(|name, _| Err(Error::Disconnected(format!("no answer at {}", name.unwrap()))));
	let bench = Bench::to(State::new(), connect, Target::Named("vita.local".into()));
	assert_eq!(bench.failed(), "no answer at vita.local");
}

#[test]
fn input_pauses_while_another_program_sends_files() {
	let (vita, busy) = (State::new(), Arc::new(AtomicBool::new(false)));
	let (backend, daemon) = (vita.clone(), busy.clone());
	let connect: Connect = Box::new(move |_, _| {
		let daemon = daemon.clone();
		Ok(demo::device(&backend, Link::Usb, move |line, reply| {
			let live = line.starts_with("press") || line.starts_with("release");
			if live && daemon.load(Ordering::Relaxed) {
				return Err(Error::Busy("another program runs \"write ux0:data/a\"".into()));
			}
			reply
		}))
	});
	let bench = Bench::with(vita, connect);
	bench.ready();
	busy.store(true, Ordering::Relaxed);
	bench.console.controls.start();
	assert_eq!(bench.wait(Some), Report::Paused(true));
	// The connection stays, and other work goes on.
	assert_eq!(
		bench.answer(Job::Launch("VITASHELL".parse().unwrap())),
		"VITASHELL was started."
	);
	busy.store(false, Ordering::Relaxed);
	assert_eq!(bench.wait(Some), Report::Paused(false));
}

#[test]
fn icons_of_every_kind() {
	assert_eq!(picture(&demo::icon(3)).unwrap().resolution(), [128, 128]);
	assert_eq!(picture(b"\x89PNG\r\n\x1a\nsimulated"), None);
	for colour in [png::ColorType::Grayscale, png::ColorType::Rgb, png::ColorType::Rgba] {
		let mut out = Vec::new();
		let mut encoder = png::Encoder::new(&mut out, 2, 2);
		encoder.set_color(colour);
		let mut writer = encoder.write_header().unwrap();
		writer.write_image_data(&vec![200; 4 * colour.samples()]).unwrap();
		writer.finish().unwrap();
		let icon = picture(&out).unwrap();
		assert_eq!(icon.resolution(), [2, 2]);
	}
}

impl Bench {
	fn listed(&self, ticket: u64) -> Result<Vec<String>, NotListed> {
		self.wait(|r| match r {
			Report::Listed(t, items) if t == ticket => {
				Some(items.map(|items| items.into_iter().map(|item| item.name).collect()))
			}
			_ => None,
		})
	}

	fn list(&self, path: &str) -> Result<Vec<String>, NotListed> {
		self.listed(self.console.list(path.parse().unwrap()))
	}

	fn counted(&self, ticket: u64) -> Result<Tally, String> {
		self.wait(|r| match r {
			Report::Counted(t, Ok((tally, true))) if t == ticket => Some(Ok(tally)),
			Report::Counted(t, Err(why)) if t == ticket => Some(Err(why)),
			_ => None,
		})
	}

	fn write(&self, path: &str, data: &[u8]) -> Want {
		self.vita.lock().write(path, data.to_vec()).unwrap();
		Want {
			path: path.parse().unwrap(),
			size: data.len() as u64,
			modified: None,
			large: true,
		}
	}
}

#[test]
fn lists_only_the_folder_that_somebody_waits_for() {
	let bench = Bench::new();
	assert!(bench.list("ux0:app/DEMO00001").unwrap().contains(&"sce_sys".to_owned()));
	assert_eq!(bench.list("ux0:none"), Err(NotListed::Missing));
	assert_eq!(bench.list("ur0:tai/config.txt"), Err(NotListed::Missing));

	let (bench, busy) = shared();
	busy.store(true, Ordering::Relaxed);
	assert_eq!(bench.list("ux0:app"), Err(NotListed::Busy));
	busy.store(false, Ordering::Relaxed);
	let tickets = ["ux0:app", "ux0:data", "ur0:tai"].map(|path| bench.console.list(path.parse().unwrap()));
	assert!(bench.listed(tickets[2]).unwrap().contains(&"config.txt".to_owned()));
	// The first one may have been on its way already.
	assert!(!bench.reports.try_iter().any(|r| matches!(r, Report::Listed(..))));
}

/// A console on USB where this happens before a request.
fn uneasy(vita: State, hook: impl Fn(&str, &str) -> Happens + Clone + Send + 'static) -> Bench {
	let backend = vita.clone();
	let bench = Bench::with(vita, Box::new(move |_, _| Ok(Box::new(moody(&backend, hook.clone())))));
	bench.ready();
	bench
}

/// Wait in a hook until the test goes on.
fn hold(until: &AtomicBool) {
	let end = Instant::now() + Duration::from_secs(10);
	while !until.load(Ordering::Relaxed) && Instant::now() < end {
		thread::sleep(Duration::from_millis(2));
	}
}

#[test]
fn a_listing_that_nobody_waits_for_stops() {
	let (begun, go) = (flag(), flag());
	let (begins, goes) = (begun.clone(), go.clone());
	let bench = uneasy(State::new(), move |request, path| {
		if (request, path) == ("list", "ux0:data") {
			begins.store(true, Ordering::Relaxed);
			hold(&goes);
		}
		Ok(())
	});
	bench.console.list("ux0:data".parse().unwrap());
	hold(&begun);
	let new = bench.console.list("ur0:tai".parse().unwrap());
	go.store(true, Ordering::Relaxed);
	let first = bench.wait(|r| match r {
		Report::Listed(ticket, _) => Some(ticket),
		_ => None,
	});
	assert_eq!(first, new);
}

/// Nothing tells two consoles apart, and both can have a save file with the same name, size and time.
#[test]
fn work_for_a_console_that_went_away_is_not_done_on_the_next_one() {
	let (a, b) = (State::new(), State::new());
	for state in [&a, &b] {
		let mut vita = state.lock();
		for file in ["game.srm", "note", "big"] {
			vita.write(&format!("ux0:data/{file}"), vec![1; 9]).unwrap();
		}
	}
	let (go, pulled) = (flag(), flag());
	let (first, second, goes, gone) = (a.clone(), b.clone(), go.clone(), pulled.clone());
	let connect: Connect = Box::new(move |_, _| {
		if gone.load(Ordering::Relaxed) {
			return Ok(Box::new(moody(&second, |_, _| Ok(()))));
		}
		let (goes, gone) = (goes.clone(), gone.clone());
		Ok(Box::new(moody(&first, move |request, _| {
			if request == "get" {
				hold(&goes);
				gone.store(true, Ordering::Relaxed);
			}
			match gone.load(Ordering::Relaxed) {
				true => Err(Error::Disconnected("the cable was pulled".into())),
				false => Ok(()),
			}
		})))
	});
	let bench = Bench::with(a.clone(), connect);
	bench.ready();
	let path = |name: &str| format!("ux0:data/{name}").parse::<VitaPath>().unwrap();
	let paths = vec![path("game.srm")];
	let tally = bench.counted(bench.console.count(paths.clone())).unwrap();
	let dir = tempfile::tempdir().unwrap();
	let file = dir.path().join("sent.bin");
	fs::write(&file, "sent").unwrap();
	let download = Download {
		from: vec![(path("big"), "big".to_owned())],
		to: dir.path().to_owned(),
		..Download::default()
	};
	bench.console.send(Job::Fetch(7, download, flag()));
	let removal = Removal { paths, tally };
	bench.console.send(Job::Delete(1, removal.clone(), flag()));
	bench.console.send(Job::Send(1, upload(&file), flag()));
	bench.console.send(Job::Rename(path("note"), path("renamed")));
	bench.console.send(Job::Folder(path("new")));
	bench.console.send(Job::Remove("VITASHELL".parse().unwrap()));
	go.store(true, Ordering::Relaxed);
	let other = || text::OTHER_CONNECTION.to_owned();
	assert_eq!(
		[bench.end(), bench.end()],
		[Step::Failed(other()), Step::Failed(other())]
	);
	for _ in 0..3 {
		assert_eq!(bench.wait(Some), Report::Failed(other()));
	}
	bench.console.look(false);
	bench.ready();
	for state in [&a, &b] {
		let vita = state.lock();
		assert!(vita.get("ux0:data/game.srm").is_ok() && vita.get("ux0:data/note").is_ok());
		assert!(vita.get("ux0:data/new").is_err() && vita.get("ux0:data/from_pc").is_err());
	}
	// What the user asks for now is about this one.
	bench.console.send(Job::Delete(1, removal, flag()));
	assert!(matches!(bench.end(), Step::Done(..) | Step::Recount(_)));
}

#[test]
fn an_upload_replaces_only_the_files_that_the_user_agreed_to() {
	let vita = State::new();
	let names = ["a.txt", "y.txt", "z.txt"];
	let target = |name: &str| format!("ux0:data/tree/{name}");
	{
		let mut vita = vita.lock();
		vita.mkdir("ux0:data/tree").unwrap();
		vita.write(&target(names[0]), b"old".to_vec()).unwrap();
	}
	// An application on the console saves while the first file is sent.
	let (console, puts) = (vita.clone(), Arc::new(AtomicUsize::new(0)));
	let count = puts.clone();
	let bench = uneasy(vita, move |request, path| {
		if request == "put" && count.fetch_add(1, Ordering::Relaxed) == 0 {
			for name in &names[1..] {
				if !path.contains(name) {
					let _ = console.lock().write(&target(name), b"mine".to_vec());
				}
			}
		}
		Ok(())
	});
	let dir = tempfile::tempdir().unwrap();
	let tree = dir.path().join("tree");
	fs::create_dir(&tree).unwrap();
	names.iter().for_each(|name| fs::write(tree.join(name), "new").unwrap());
	let read = |path: &str| bench.vita.lock().read(path).unwrap().to_vec();
	let folder = "ux0:data".parse().unwrap();
	let mut agreed = Upload {
		folder,
		..upload(&tree)
	};
	agreed.answer = Answer::new(&asks(bench.send(agreed.clone())), false);
	let found = asks(bench.send(agreed.clone()));
	let came: Vec<_> = found.files.iter().map(|clash| clash.name.as_str()).collect();
	assert!(found.came && !came.is_empty() && came.is_sorted() && !came.contains(&"tree/a.txt"));
	assert_eq!(found.ended.done, ["tree"]);
	assert!(
		found
			.files
			.iter()
			.all(|clash| (clash.old.size, clash.new.size) == (4, 3))
	);
	assert!(found.files.iter().all(|clash| clash.new.modified.is_some()));
	for name in names {
		let expected: &[u8] = if came.contains(&format!("tree/{name}").as_str()) {
			b"mine"
		} else {
			b"new"
		};
		assert_eq!(read(&target(name)), expected, "{name}");
	}
	// The next answer is about those only, and as they are.
	bench.write(&target(names[0]), b"played");
	bench.write(&format!("ux0:data/{}", came[0]), b"played too");
	agreed.answer = Answer::new(&found, false);
	let again = asks(bench.send(agreed.clone()));
	assert!(again.came && again.files.len() == 1 && again.files[0].name == came[0]);
	assert_eq!(again.ended.done, ["tree"]);
	agreed.answer = Answer::new(&again, false);
	assert_eq!(bench.send(agreed), done("tree"));
	assert_eq!(names.map(|name| read(&target(name))), [&b"played"[..], b"new", b"new"]);
}

#[test]
fn a_folder_that_is_gone_is_not_created_again() {
	let bench = Bench::new();
	let dir = tempfile::tempdir().unwrap();
	let file = dir.path().join("a.bin");
	fs::write(&file, "one").unwrap();
	let open = Upload {
		create: false,
		..upload(&file)
	};
	let step = bench.send(open.clone());
	assert!(
		matches!(&step, Step::Failed(why) if why.contains("from_pc")),
		"{step:?}"
	);
	assert!(!bench.has("ux0:data/from_pc"));
	assert_eq!(bench.send(upload(&file)), done("a.bin"));
	assert_eq!(bench.send_over(open, false), done("a.bin"));
}

#[test]
fn reloads_do_not_pile_up() {
	let (go, looks) = (flag(), Arc::new(AtomicUsize::new(0)));
	let (goes, count) = (go.clone(), looks.clone());
	let bench = uneasy(State::new(), move |request, path| {
		match (request, path) {
			("mkdir", _) => hold(&goes),
			("stat", "ux0:app") => drop(count.fetch_add(1, Ordering::Relaxed)),
			_ => {}
		}
		Ok(())
	});
	let folder = |name: &str| Job::Folder(format!("ux0:data/{name}").parse().unwrap());
	bench.console.send(folder("first"));
	(0..300).for_each(|_| bench.console.send(Job::Places));
	bench.console.send(folder("last"));
	go.store(true, Ordering::Relaxed);
	bench.wait(|r| matches!(r, Report::Changed(_, Some(name), _) if name == "last").then_some(()));
	assert!(looks.load(Ordering::Relaxed) <= 2, "{looks:?}");
}

#[test]
fn a_long_list_of_findings_is_cut() {
	let finding = |level, n: usize| Finding {
		level,
		line: Some(n),
		text: format!("finding {n}"),
	};
	let short: Vec<_> = (0..FINDINGS).map(|n| finding(Level::Warning, n)).collect();
	assert_eq!(few(short.clone()), short);
	let mut long: Vec<_> = (0..100_000).map(|n| finding(Level::Warning, n)).collect();
	long.push(finding(Level::Danger, 7));
	let cut = few(long);
	assert_eq!(cut.len(), FINDINGS + 1);
	assert_eq!((cut[0].level, cut[1].text.as_str()), (Level::Danger, "finding 0"));
	assert_eq!(
		(cut[FINDINGS].line, cut[FINDINGS].text.as_str()),
		(None, "99\u{A0}901 more")
	);
}

#[test]
fn a_listing_comes_between_the_pieces_of_a_file() {
	let bench = Bench::new();
	// Four seconds long.
	let want = bench.write("ux0:picture/large.png", &vec![1; 16 << 20]);
	bench.console.want(vec![want.clone()]);
	thread::sleep(Duration::from_millis(100));
	let ticket = bench.console.list("ur0:tai".parse().unwrap());
	let first = |r| match r {
		Report::Listed(t, _) => Some(t == ticket),
		Report::Seen(..) => Some(false),
		_ => None,
	};
	assert!(bench.wait(first));
	// Nobody looks at it any more, so what comes next does not wait for it.
	let small = bench.write("ux0:data/small.txt", b"text");
	let since = Instant::now();
	bench.console.want(vec![small.clone()]);
	let seen = bench.wait(|r| match r {
		Report::Seen(_, want, look) => Some((want, look.text)),
		_ => None,
	});
	assert_eq!(seen, (small, "text".to_owned()));
	assert!(since.elapsed() < Duration::from_secs(1));
}

#[test]
fn copies_from_the_console_and_can_be_cancelled() {
	let bench = Bench::new();
	bench.write("ux0:data/big", &vec![7; 20 << 20]);
	let dir = tempfile::tempdir().unwrap();
	let download = Download {
		from: vec![("ux0:data/big".parse().unwrap(), "big".to_owned())],
		to: dir.path().to_owned(),
		..Download::default()
	};
	let cancel = flag();
	bench.console.send(Job::Fetch(1, download.clone(), cancel.clone()));
	bench.wait(|r| matches!(r, Report::Step(1, Step::Runs(_, p)) if p.done > 1 << 20).then_some(()));
	cancel.store(true, Ordering::Relaxed);
	assert_eq!(bench.end(), Step::Cancelled);
	assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
	bench.console.send(Job::Fetch(1, download, flag()));
	assert_eq!(bench.end(), ended(&["big"], &[], &text::read_once(1)));
	assert_eq!(fs::metadata(dir.path().join("big")).unwrap().len(), 20 << 20);
}

#[test]
fn counts_then_deletes() {
	let bench = Bench::new();
	bench.write("ux0:data/one", b"1");
	let paths = vec!["ux0:data/one".parse().unwrap()];
	let old = bench.console.count(vec!["ux0:app".parse().unwrap()]);
	let tally = bench.counted(bench.console.count(paths.clone())).unwrap();
	assert_eq!((tally.files, tally.bytes), (1, 1));
	let late = bench.reports.try_iter();
	assert!(!late.into_iter().any(|r| matches!(r, Report::Counted(t, _) if t == old)));
	bench.console.send(Job::Delete(
		1,
		Removal {
			paths: paths.clone(),
			tally,
		},
		flag(),
	));
	assert_eq!(bench.end(), done(""));
	assert!(!bench.has("ux0:data/one"));
	assert!(bench.counted(bench.console.count(paths)).is_err());
}

#[test]
fn creates_and_renames() {
	let bench = Bench::new();
	let changed = |job| {
		bench.console.send(job);
		bench.wait(|r| match r {
			Report::Changed(folder, name, text) => Some((folder.to_string(), name, text)),
			_ => None,
		})
	};
	let path = |path: &str| path.parse::<VitaPath>().unwrap();
	let (folder, name, _) = changed(Job::Folder(path("ux0:data/New")));
	assert_eq!((folder.as_str(), name.as_deref()), ("ux0:data", Some("New")));
	assert_eq!(changed(Job::Folder(path("ux0:data/new"))).1, None);
	let (_, name, _) = changed(Job::Rename(path("ux0:data/New"), path("ux0:data/Zażółć")));
	assert_eq!(name.as_deref(), Some("Zażółć"));
	assert!(bench.has("ux0:data/Zażółć") && !bench.has("ux0:data/New"));
	// What is there is not replaced, and what belongs to the system is not touched.
	bench.write("ux0:data/a", b"a");
	bench.write("ux0:data/b", b"b");
	assert_eq!(changed(Job::Rename(path("ux0:data/a"), path("ux0:data/b"))).1, None);
	assert_eq!(bench.vita.lock().read("ux0:data/b").unwrap(), b"b");
	assert_eq!(changed(Job::Rename(path("ur0:tai"), path("ur0:old"))).1, None);
	assert!(bench.has("ur0:tai/config.txt"));
	// The driver would do this.
	let (_, name, why) = changed(Job::Rename(path("ux0:app/VITASHELL"), path("ux0:app/OTHER")));
	assert!(name.is_none() && why.contains(text::VITASHELL_STAYS), "{why}");
	assert!(bench.has("ux0:app/VITASHELL"));
}

#[test]
fn finds_the_places_that_there_are() {
	let bench = Bench::new();
	bench.console.send(Job::Places);
	let places = bench.wait(|r| match r {
		Report::Places(places) => Some(places),
		_ => None,
	});
	assert!(places.contains(&Area::Applications) && places.contains(&Area::Plugins));
	assert_eq!(places.contains(&Area::Music), bench.has("ux0:music"));
}
