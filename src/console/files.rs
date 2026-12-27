//! The files of the console: copies to this computer, deleting, counting, and a look into a file.

use std::collections::HashSet;
use std::fs::{self, File, Metadata, OpenOptions};
use std::io::{self, Cursor, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::thread;
use std::time::Instant;

use eframe::egui::{Color32, ColorImage};
use jiff::Timestamp;
use vita_formats::dump::Dump;
use vita_formats::{Finding, Sfo, Vpk, tai};
use vita_link::path::private;
use vita_link::{Entry, Error, Progress, Vita, VitaPath, ops};
use zune_jpeg::JpegDecoder;
use zune_jpeg::zune_core::bytestream::ZCursor;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::DecoderOptions;

use super::{Id, Step, few, title};
use crate::files::{Kind, Tally, Want, locked, within};
use crate::text;

/// Over USB a file up to this size is read twice, because only its contents tell that an application wrote it
/// meanwhile. A save is read twice at any size.
const TWICE: u64 = 4 << 20;
/// How many files are forced to the disk at once, at the end. 2,000 small files take 1 s then, and 12 s when each one is
/// forced before the next is copied.
const SYNCS: usize = 32;
/// The start of a text.
const TEXT: u64 = 16 << 10;
/// The most that is read for a picture, and for what `vita-formats` explains.
const PICTURE: u64 = 16 << 20;
const DETAILS: u64 = 32 << 20;
/// Pixels of the largest picture that is unpacked, more than a phone takes.
const PIXELS: usize = 24_000_000;
/// The longer side of a small picture and of one for the preview.
const SMALL: usize = 160;
const LARGE: usize = 640;

/// What tells two versions of a file apart. Over USB the console does not say when it was changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stamp {
	pub size: u64,
	pub modified: Option<Timestamp>,
}

impl Stamp {
	/// Whether nothing tells the two apart.
	pub fn is(&self, other: &Self) -> bool {
		self.size == other.size && self.modified.zip(other.modified).is_none_or(|(a, b)| a == b)
	}
}

impl From<&Entry> for Stamp {
	fn from(entry: &Entry) -> Self {
		Self {
			size: entry.size,
			modified: entry.modified.and_then(|time| Timestamp::from_second(time).ok()),
		}
	}
}

impl From<&Metadata> for Stamp {
	fn from(meta: &Metadata) -> Self {
		Self {
			size: meta.len(),
			modified: meta.modified().ok().and_then(|time| time.try_into().ok()),
		}
	}
}

/// A file that is where a transfer puts one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Clash {
	/// Its path in the folder that the transfer goes to.
	pub name: String,
	/// The one that is there.
	pub old: Stamp,
	/// The one that comes.
	pub new: Stamp,
}

/// What a transfer found where it goes. The user decides what becomes of it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Found {
	/// In the order of their names.
	pub files: Vec<Clash>,
	/// The folders to transfer that are there and not empty.
	pub folders: Vec<String>,
	/// How many files are not there yet.
	pub others: usize,
	/// The files came while the transfer ran. All others are done.
	pub came: bool,
	/// The user agreed already, but to something else.
	pub again: bool,
	/// When `came`: how it ends if these files stay.
	pub ended: Ended,
}

/// What became of the entries of a transfer, by their names on the side that they come from.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Ended {
	/// These are on the other side now, or a part of them.
	pub done: Vec<String>,
	/// Files of these exist there and were left as they are, so the transfer of these is not whole.
	pub left: Vec<String>,
	/// What else there is to say.
	pub more: String,
}

impl Ended {
	pub fn leaves(&self, path: &VitaPath) -> bool {
		self.left.iter().any(|name| name == path.name())
	}
}

impl Found {
	/// Ask about both together.
	pub fn add(&mut self, other: Self) {
		self.files.extend(other.files);
		self.folders.extend(other.folders);
		self.others += other.others;
		self.again |= other.again;
		self.ended.done.extend(other.ended.done);
		self.ended.left.extend(other.ended.left);
		self.ended.more = text::sentences([&self.ended.more, &other.ended.more]);
	}

	/// Whether files are left when the ones that are there stay as they are.
	pub fn can_skip(&self) -> bool {
		!self.came && !self.files.is_empty() && self.others > 0
	}

	/// The console did not tell a time, so only the size shows that a file changed.
	pub fn untimed(&self) -> bool {
		self.files
			.iter()
			.any(|clash| clash.old.modified.is_none() || clash.new.modified.is_none())
	}
}

/// What the user decided about the files that are there.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Answer {
	/// These are replaced, as long as they are what the user saw. In the order of their names.
	pub replace: Vec<Clash>,
	/// These folders get files, though they are not empty.
	pub folders: Vec<String>,
	/// Files that are there stay as they are.
	pub skip: bool,
	/// Only the files to replace are transferred. The others are done.
	pub only: bool,
	/// The entries of the transfer that are done, or a part of them.
	pub done: Vec<String>,
}

impl Answer {
	pub fn new(found: &Found, skip: bool) -> Self {
		Self {
			replace: if skip { Vec::new() } else { found.files.clone() },
			folders: found.folders.clone(),
			skip,
			only: found.came,
			done: found.ended.done.clone(),
		}
	}

	/// What the user agreed to replace under this name.
	pub fn agreed(&self, name: &str) -> Option<&Clash> {
		let at = self.replace.binary_search_by(|clash| clash.name.as_str().cmp(name));
		at.ok().map(|at| &self.replace[at])
	}

	/// Whether it says what to do with all of this.
	pub fn covers(&self, found: &Found) -> bool {
		let agreed = |clash: &Clash| self.agreed(&clash.name).is_some_and(|seen| seen.old.is(&clash.old));
		let nothing = found.files.is_empty() && found.others == 0;
		(self.skip || found.files.iter().all(agreed))
			&& (self.only || nothing || found.folders.iter().all(|folder| self.folders.contains(folder)))
	}
}

/// Files and folders on their way to this computer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Download {
	/// On the console, each with its name on this computer. Account and licence files are left out.
	pub from: Vec<(VitaPath, String)>,
	/// What the user chose too, and only the console can name.
	pub strange: Vec<String>,
	/// A folder that is there.
	pub to: PathBuf,
	pub answer: Answer,
	/// The dialog that asks for the folder.
	pub dialog: Id,
}

impl Download {
	/// What the user chose on the console.
	pub fn paths(&self) -> impl Iterator<Item = &VitaPath> {
		self.from.iter().map(|(path, _)| path)
	}

	/// The entries that are copied.
	pub fn open(&self) -> impl Iterator<Item = &(VitaPath, String)> {
		self.from.iter().filter(|(path, _)| !private(path))
	}

	/// Where the first one goes.
	pub fn first(&self) -> PathBuf {
		self.open()
			.next()
			.map_or_else(|| self.to.clone(), |(_, name)| self.to.join(name))
	}
}

/// Entries to delete, as the user saw them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Removal {
	pub paths: Vec<VitaPath>,
	pub tally: Tally,
}

/// Name the local path in an error.
pub fn at(path: &Path) -> impl Fn(io::Error) -> vita_formats::Error {
	let path = path.display().to_string();
	move |e| vita_formats::Error::Io(io::Error::new(e.kind(), format!("{path}: {e}")))
}

fn invalid(why: String) -> vita_formats::Error {
	vita_formats::Error::Invalid(why)
}

/// Copy files and folders to this computer. Nothing is written outside of the folder that the user chose, and an
/// existing file is replaced only when the user agreed to that one.
pub fn fetch(
	vita: &mut dyn Vita,
	download: &Download,
	progress: &mut dyn FnMut(&str, Progress),
) -> Result<Step, vita_formats::Error> {
	let answer = &download.answer;
	let (mut plan, mut strange, mut secret) = (Vec::new(), download.strange.clone(), 0);
	for (top, (from, name)) in download.from.iter().enumerate() {
		let tree = ops::walk(vita, from)?;
		strange.extend(tree.skipped);
		for (path, entry) in tree.entries {
			if private(&path) {
				secret += usize::from(!entry.is_dir);
				continue;
			}
			let below = path.as_str().get(from.as_str().len()..).unwrap_or_default().split('/');
			let below = below.filter(|name| !name.is_empty()).map(ops::local_name);
			let local = below.fold(download.to.join(name), |folder, name| folder.join(name));
			plan.push((top, path, entry, local));
		}
	}
	let left_out = text::left_out(secret, &strange);
	let names = |tops: &HashSet<usize>| {
		let from = download.from.iter().enumerate();
		let from = from.filter(|(top, (path, _))| tops.contains(top) && !private(path));
		from.map(|(_, (path, _))| path.name().to_owned()).collect::<Vec<_>>()
	};
	let name = |local: &Path| local.strip_prefix(&download.to).unwrap_or(local).display().to_string();
	plan.retain(|(_, _, entry, local)| !answer.only || entry.is_dir || answer.agreed(&name(local)).is_some());
	let (mut seen, mut found) = (HashSet::new(), Found::default());
	for (_, _, entry, local) in &plan {
		if !seen.insert(local.to_string_lossy().to_lowercase()) {
			return Err(invalid(text::same_name(local)));
		}
		// A link counts as a file here: nothing is written through it.
		match local.symlink_metadata() {
			Ok(meta) if meta.is_dir() != entry.is_dir => return Err(invalid(text::other_kind(local))),
			Ok(meta) if !meta.is_dir() => found.files.push(Clash {
				name: name(local),
				old: (&meta).into(),
				new: entry.into(),
			}),
			Ok(_) if local.parent() == Some(&download.to) && !is_empty(local) => found.folders.push(name(local)),
			_ => found.others += usize::from(!entry.is_dir),
		}
	}
	found.files.sort_by(|a, b| a.name.cmp(&b.name));
	if !answer.covers(&found) {
		if answer.only {
			let files = plan.iter().filter(|(_, _, entry, _)| !entry.is_dir);
			found.came = true;
			found.ended = Ended {
				done: answer.done.clone(),
				left: names(&files.map(|(top, ..)| *top).collect()),
				more: left_out,
			};
		}
		return Ok(Step::Exists(Found {
			again: *answer != Answer::default(),
			..found
		}));
	}

	let all = plan.iter().filter(|(_, _, entry, _)| !entry.is_dir).count();
	let total = plan
		.iter()
		.fold(0, |sum: u64, (_, _, entry, _)| sum.saturating_add(entry.size));
	let (mut before, mut failed, mut why) = (0_u64, 0, None);
	let (mut came, mut written, mut kept, mut once) = (Vec::new(), Vec::new(), 0, 0);
	let (mut folders, mut got, mut left) = (HashSet::new(), HashSet::new(), HashSet::new());
	for (top, path, entry, local) in &plan {
		if entry.is_dir {
			match fs::create_dir(local) {
				Err(_) if local.symlink_metadata().is_ok_and(|meta| meta.is_dir()) => {}
				// Then each file in it has a name that is too long for this computer too.
				Err(e) if e.kind() == io::ErrorKind::InvalidFilename => {
					why.get_or_insert(at(local)(e).to_string());
				}
				result => result.map_err(at(local))?,
			}
			folders.extend(local.parent());
			continue;
		}
		let mut report = |done| {
			let done = before.saturating_add(done).min(total);
			progress(path.as_str(), Progress { done, total });
		};
		report(0);
		let name = name(local);
		let result = match local.symlink_metadata() {
			Ok(meta) if answer.skip => Ok(Some((&meta).into())),
			_ => receive(vita, path, local, answer.agreed(&name), &mut report),
		};
		match result {
			Ok(None) => {
				written.push(local.as_path());
				folders.extend(local.parent());
				got.insert(*top);
				once += usize::from(entry.modified.is_none() && !twice(path, entry.size));
			}
			Ok(Some(old)) => {
				left.insert(*top);
				if answer.skip {
					kept += 1;
				} else {
					// Somebody wrote it meanwhile, and nobody was asked about it.
					let new = entry.into();
					came.push(Clash { name, old, new });
				}
			}
			// Only this file. The others are still worth having.
			Err(
				vita_formats::Error::Invalid(first)
				| vita_formats::Error::Vita(Error::NotFound(first) | Error::Refused(first) | Error::Protocol(first)),
			) if all > 1 => {
				failed += 1;
				why.get_or_insert(first);
			}
			Err(vita_formats::Error::Io(e)) if all > 1 && e.kind() == io::ErrorKind::InvalidFilename => {
				failed += 1;
				why.get_or_insert(e.to_string());
			}
			Err(e) => return Err(e),
		}
		before = before.saturating_add(entry.size);
	}
	settle(&written, &folders.into_iter().collect::<Vec<_>>())?;
	let earlier = |path: &VitaPath| answer.done.iter().any(|name| name == path.name());
	let from = download.from.iter().enumerate();
	got.extend(from.filter_map(|(top, (path, _))| (earlier(path) || !left.contains(&top)).then_some(top)));
	let more = text::sentences([&text::kept(kept), &left_out, &text::read_once(once)]);
	let (done, left) = (names(&got), names(&left));
	Ok(match why {
		Some(why) => {
			let failed = text::partly_copied(failed + came.len(), all, &text::short(&why));
			Step::Failed(text::sentences([&failed, &more]))
		}
		None => over(came, Ended { done, left, more }),
	})
}

/// How a transfer ends: with a question about the files that came while it ran, or without one.
pub fn over(mut came: Vec<Clash>, ended: Ended) -> Step {
	if came.is_empty() {
		return Step::Done(ended);
	}
	came.sort_by(|a, b| a.name.cmp(&b.name));
	Step::Exists(Found {
		files: came,
		came: true,
		ended,
		..Found::default()
	})
}

fn is_empty(folder: &Path) -> bool {
	fs::read_dir(folder).is_ok_and(|mut entries| entries.next().is_none())
}

/// Wait until these files are on the disk, with their names in these folders. Before that a power cut can take them.
fn settle(files: &[&Path], folders: &[&Path]) -> Result<(), vita_formats::Error> {
	let sync = |paths: &[&Path], each: fn(&Path) -> io::Result<()>| {
		let next = AtomicUsize::new(0);
		let some = || {
			while let Some(path) = paths.get(next.fetch_add(1, Ordering::Relaxed)) {
				each(path).map_err(at(path))?;
			}
			Ok::<_, vita_formats::Error>(())
		};
		thread::scope(|scope| {
			let threads: Vec<_> = (0..paths.len().min(SYNCS)).map(|_| scope.spawn(some)).collect();
			let mut results = threads
				.into_iter()
				.map(|thread| thread.join().expect("nothing in it panics"));
			results.try_for_each(|result| result)
		})
	};
	// Windows does this only for a file that is open for writing.
	sync(files, |file| {
		on_disk(OpenOptions::new().write(true).open(file)?.sync_all())
	})?;
	// Windows opens no folder, and has another error for each kind of them.
	let folders = if cfg!(unix) { folders } else { &[] };
	sync(folders, |folder| match File::open(folder) {
		Err(e) if e.kind() == io::ErrorKind::PermissionDenied => Ok(()),
		folder => on_disk(folder?.sync_all()),
	})
}

/// Not every place can say when something is on its disk: a share refuses it on macOS. A fault of the disk is told.
fn on_disk(synced: io::Result<()>) -> io::Result<()> {
	synced.or_else(|e| match e.kind() {
		io::ErrorKind::Unsupported | io::ErrorKind::InvalidInput => Ok(()),
		_ => Err(e),
	})
}

/// Copy one file under a temporary name beside `to`, and rename it when it is whole. When another file is there than the
/// one that the user agreed to replace, that one stays, and is the answer.
fn receive(
	vita: &mut dyn Vita,
	from: &VitaPath,
	to: &Path,
	replace: Option<&Clash>,
	report: &mut dyn FnMut(u64),
) -> Result<Option<Stamp>, vita_formats::Error> {
	static NEXT: AtomicU32 = AtomicU32::new(0);
	let (part, mut file) = loop {
		let n = NEXT.fetch_add(1, Ordering::Relaxed);
		let part = to.with_file_name(format!(".vita-{}-{n}.part", std::process::id()));
		match File::create_new(&part) {
			Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
			file => break (part, file.map_err(at(to))?),
		}
	};
	let mut result = Err(invalid(text::changes(from.as_str())));
	// An application of the console may write the file meanwhile.
	for _ in 0..2 {
		result = whole(vita, from, &mut file, report);
		if !matches!(result, Err(vita_formats::Error::Invalid(_))) {
			break;
		}
	}
	let result = result.and_then(|()| {
		if replace.is_some() {
			on_disk(file.sync_all()).map_err(at(to))?;
		}
		// Windows does not rename an open file.
		drop(file);
		// Somebody may have written one meanwhile.
		let there = to.symlink_metadata().ok().map(|meta| Stamp::from(&meta));
		match there {
			Some(there) if !replace.is_some_and(|seen| seen.old.is(&there)) => Ok(Some(there)),
			_ => fs::rename(&part, to).map_err(at(to)).map(|()| None),
		}
	});
	if !matches!(result, Ok(None)) {
		let _ = fs::remove_file(&part);
	}
	result
}

/// Whether a file without a time is read again to see that nobody wrote it meanwhile.
fn twice(path: &VitaPath, size: u64) -> bool {
	size <= TWICE || VitaPath::parse("ux0:user").is_ok_and(|saves| within(path, &saves))
}

/// Write the whole file from its start. When it changed on the way, that is [`vita_formats::Error::Invalid`].
fn whole(
	vita: &mut dyn Vita,
	from: &VitaPath,
	file: &mut File,
	report: &mut dyn FnMut(u64),
) -> Result<(), vita_formats::Error> {
	file.set_len(0)?;
	file.rewind()?;
	let before = vita.stat(from)?;
	let mut read = vita.read(from, 0, before.size, &mut Counted { file, done: 0, report });
	let mut same = true;
	if read.is_ok() && before.modified.is_none() && twice(from, before.size) {
		file.rewind()?;
		let mut again = Compared { file, same };
		read = vita.read(from, 0, before.size, &mut again);
		same = again.same;
	}
	let after = vita.stat(from)?;
	let same = same && (before.size, before.modified) == (after.size, after.modified);
	match read {
		Ok(got) if same && got == before.size => Ok(()),
		Ok(_) => Err(invalid(text::changes(from.as_str()))),
		Err(Error::Protocol(_)) if !same => Err(invalid(text::changes(from.as_str()))),
		Err(e) => Err(e.into()),
	}
}

struct Counted<'a> {
	file: &'a mut File,
	done: u64,
	report: &'a mut dyn FnMut(u64),
}

impl Write for Counted<'_> {
	fn write(&mut self, data: &[u8]) -> io::Result<usize> {
		let n = self.file.write(data)?;
		self.done += n as u64;
		(self.report)(self.done);
		Ok(n)
	}

	fn flush(&mut self) -> io::Result<()> {
		self.file.flush()
	}
}

/// Compares what comes with what is in the file.
struct Compared<'a> {
	file: &'a mut File,
	same: bool,
}

impl Write for Compared<'_> {
	fn write(&mut self, data: &[u8]) -> io::Result<usize> {
		let mut there = vec![0; data.len()];
		self.same = self.same && self.file.read_exact(&mut there).is_ok() && there == data;
		Ok(data.len())
	}

	fn flush(&mut self) -> io::Result<()> {
		Ok(())
	}
}

/// Delete entries with everything in them. All of it is listed first. If that is not what the user agreed to, or
/// something in it is protected, nothing is deleted.
pub fn delete(
	vita: &mut dyn Vita,
	removal: &Removal,
	progress: &mut dyn FnMut(&str, Progress),
) -> Result<Step, vita_formats::Error> {
	let (mut trees, mut now) = (Vec::new(), Tally::default());
	for path in &removal.paths {
		let tree = match ops::walk(vita, path) {
			// Only when it is gone itself, and not a folder somewhere in it.
			Err(Error::NotFound(_)) if matches!(vita.stat(path), Err(Error::NotFound(_))) => continue,
			tree => tree?,
		};
		for (path, entry) in &tree.entries {
			if let Some(why) = locked(path) {
				return Err(Error::NotAllowed(why).into());
			}
			now.add(path, entry);
		}
		if let Some(name) = tree.skipped.first() {
			return Err(invalid(text::only_vita_deletes(name)));
		}
		trees.push(tree.entries);
	}
	if trees.is_empty() {
		return Ok(Step::Done(Ended {
			more: text::GONE_ALREADY.to_owned(),
			..Ended::default()
		}));
	}
	if now != removal.tally {
		return Ok(Step::Recount(now));
	}
	let total = now.entries() as u64;
	let (mut done, mut gone) = (0, Vec::new());
	for entries in &trees {
		let top = entries[0].0.name();
		// What is in a folder comes after it in the list.
		for (i, (path, _)) in entries.iter().rev().enumerate() {
			progress(path.as_str(), Progress { done, total });
			match vita.remove(path) {
				Ok(()) | Err(Error::NotFound(_)) => done += 1,
				Err(e) if done == 0 && !matches!(e, Error::Timeout(_) | Error::Disconnected(_)) => return Err(e.into()),
				Err(e) => {
					let why = match &e {
						Error::Cancelled => text::STOPPED.to_owned(),
						Error::Timeout(_) | Error::Disconnected(_) => {
							format!("{} {}", text::MAYBE_GONE, text::error(&e))
						}
						_ => text::error(&e),
					};
					return Ok(Step::Failed(text::half_deleted(&gone, top, i, entries.len(), &why)));
				}
			}
		}
		gone.push(top);
	}
	progress(removal.paths[0].as_str(), Progress { done, total });
	Ok(Step::Done(Ended::default()))
}

/// Entries that are being counted, one request at a time, so that input goes on.
pub struct Count {
	pub ticket: u64,
	/// Not looked at yet.
	left: Vec<VitaPath>,
	/// Not listed yet.
	folders: Vec<VitaPath>,
	pub tally: Tally,
	/// When the window heard of it last.
	pub told: Option<Instant>,
}

impl Count {
	pub fn new(ticket: u64, left: Vec<VitaPath>) -> Self {
		Self {
			ticket,
			left,
			folders: Vec::new(),
			tally: Tally::default(),
			told: None,
		}
	}

	/// Go on. `false` when everything is counted.
	pub fn step(&mut self, vita: &mut dyn Vita) -> Result<bool, Error> {
		let mut add = |path: VitaPath, entry: &vita_link::Entry, folders: &mut Vec<VitaPath>| {
			self.tally.add(&path, entry);
			if entry.is_dir {
				folders.push(path);
			}
		};
		if let Some(folder) = self.folders.pop() {
			let entries = match vita.list(&folder) {
				// Deleted meanwhile. Whoever deletes the rest looks again.
				Err(Error::NotFound(_)) => Vec::new(),
				entries => entries?,
			};
			for entry in entries {
				if let Ok(path) = folder.join(&entry.name) {
					add(path, &entry, &mut self.folders);
				}
			}
		} else if let Some(path) = self.left.pop() {
			let entry = vita.stat(&path)?;
			add(path, &entry, &mut self.folders);
		}
		Ok(!self.folders.is_empty() || !self.left.is_empty())
	}
}

/// What is in a file, as far as it was read.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Look {
	pub picture: Option<ColorImage>,
	/// Names and values.
	pub facts: Vec<(&'static str, String)>,
	pub findings: Vec<Finding>,
	/// The start of a text, or a report.
	pub text: String,
	/// There is more of the text.
	pub more: bool,
	/// Why there is nothing to see.
	pub note: &'static str,
}

/// How many bytes a look needs. `None` when there is nothing to look for, or too much.
pub fn amount(kind: Kind, size: u64, large: bool, name: &str) -> Option<u64> {
	match kind {
		Kind::Picture if pictured(name) => (size <= PICTURE).then_some(size),
		_ if !large => None,
		Kind::Text | Kind::Other => Some(size.min(TEXT)),
		Kind::Package | Kind::Description | Kind::Dump => (size <= DETAILS).then_some(size),
		_ => None,
	}
}

/// The kinds of pictures that the app can show.
fn pictured(name: &str) -> bool {
	let name = name.to_lowercase();
	[".png", ".jpg", ".jpeg"].iter().any(|end| name.ends_with(end))
}

/// Look at what was read of a file. This can take long, and a decoder may have a fault.
pub fn look(want: &Want, data: Vec<u8>) -> Look {
	let nothing = |note| Look {
		note,
		..Look::default()
	};
	let kind = Kind::of(Some(&want.path), want.path.name(), false);
	let name = want.path.name().to_owned();
	let config = want.path.rest().eq_ignore_ascii_case("tai/config.txt");
	let (size, large) = (want.size, want.large);
	guard(&name, move || match kind {
		_ if data.is_empty() => nothing(text::EMPTY_FILE),
		Kind::Picture => match picture(&data, if large { LARGE } else { SMALL }) {
			Some((picture, [width, height])) => Look {
				picture: Some(picture),
				facts: vec![(text::PIXELS, format!("{width} x {height}"))],
				..Look::default()
			},
			None => nothing(text::NO_PICTURE),
		},
		Kind::Description => match Sfo::parse(&data) {
			Ok(sfo) => Look {
				facts: describe(&sfo),
				..Look::default()
			},
			Err(_) => nothing(text::DAMAGED),
		},
		Kind::Package => match Vpk::open(Cursor::new(&data)) {
			Ok(vpk) => {
				let mut facts = vpk.sfo().map(describe).unwrap_or_default();
				facts.push((text::UNPACKED, text::bytes(vpk.size())));
				Look {
					facts,
					findings: few(vpk.findings().to_vec()),
					..Look::default()
				}
			}
			Err(_) => nothing(text::DAMAGED),
		},
		Kind::Dump => match Dump::read(Cursor::new(&data)) {
			Ok(dump) => Look {
				text: plain(&dump.report(None)),
				..Look::default()
			},
			Err(_) => nothing(text::DAMAGED),
		},
		_ => match start(&data, kind == Kind::Text) {
			Some(text) => {
				let more = size > data.len() as u64;
				// A part of it would get findings that are not true.
				let findings = if config && !more { tai::check(&data) } else { Vec::new() };
				Look {
					text,
					findings: few(findings),
					more,
					..Look::default()
				}
			}
			None => Look::default(),
		},
	})
}

/// A decoder with a fault ends only this look: the thread that waits for it would wait for ever.
fn guard(name: &str, look: impl FnOnce() -> Look + std::panic::UnwindSafe) -> Look {
	std::panic::catch_unwind(look).unwrap_or_else(|_| {
		eprintln!("a look into {name:?} failed");
		Look {
			note: text::DAMAGED,
			..Look::default()
		}
	})
}

fn describe(sfo: &Sfo) -> Vec<(&'static str, String)> {
	let short = |text: &str| text::short(text);
	let facts = [
		(text::NAME, title(sfo)),
		(text::TITLE_ID, sfo.title_id().map(short)),
		(text::VERSION, sfo.version().map(short)),
		(text::CONTENT_ID, sfo.content_id().map(short)),
	];
	facts
		.into_iter()
		.filter_map(|(name, value)| Some((name, value.filter(|v| !v.is_empty())?)))
		.collect()
}

/// The start of a file as text, if it is one. `sure` when its name says so.
fn start(data: &[u8], sure: bool) -> Option<String> {
	let text = match std::str::from_utf8(data) {
		Ok(text) => text,
		// A letter that was cut at the end.
		Err(e) if e.error_len().is_none() => std::str::from_utf8(&data[..e.valid_up_to()]).ok()?,
		Err(_) if sure => return Some(plain(&String::from_utf8_lossy(data))),
		Err(_) => return None,
	};
	let odd = |c: char| c.is_control() && !matches!(c, '\n' | '\r' | '\t');
	(sure || !text.contains(odd)).then(|| plain(text))
}

/// Text of many lines without what nobody sees.
fn plain(text: &str) -> String {
	let text = text.replace("\r\n", "\n").replace('\t', "    ");
	let lines: Vec<_> = text.lines().map(text::name).collect();
	lines.join("\n")
}

/// Unpack a PNG or JPEG picture, make it fit, and tell how large it was.
fn picture(data: &[u8], most: usize) -> Option<(ColorImage, [usize; 2])> {
	let (pixels, size) = if data.starts_with(b"\xFF\xD8") {
		jpeg(data)?
	} else {
		super::png(data, PIXELS)?
	};
	Some((shrink(&pixels, size, most), size))
}

fn jpeg(data: &[u8]) -> Option<(Vec<u8>, [usize; 2])> {
	const SIDE: usize = 1 << 14;
	let options = DecoderOptions::default()
		.set_max_width(SIDE)
		.set_max_height(SIDE)
		.jpeg_set_out_colorspace(ColorSpace::RGBA);
	let mut decoder = JpegDecoder::new_with_options(ZCursor::new(data), options);
	decoder.decode_headers().ok()?;
	let info = decoder.info()?;
	let size = [usize::from(info.width), usize::from(info.height)];
	// Without a height in its head it would take the memory for the largest one.
	if size[1] == 0 || size[0] * size[1] > PIXELS {
		return None;
	}
	let pixels = decoder.decode().ok()?;
	(pixels.len() == size[0] * size[1] * 4).then_some((pixels, size))
}

/// Make a picture of RGBA pixels smaller, so that its longer side has at most this many. Each new pixel is the mean of
/// the ones that it stands for.
fn shrink(rgba: &[u8], [width, height]: [usize; 2], most: usize) -> ColorImage {
	let longer = width.max(height);
	let fit = |side: usize| {
		if longer > most {
			(side * most / longer).max(1)
		} else {
			side
		}
	};
	let (w, h) = (fit(width), fit(height));
	let mut pixels = Vec::with_capacity(w * h);
	for y in 0..h {
		let rows = y * height / h..((y + 1) * height / h).max(y * height / h + 1);
		for x in 0..w {
			let columns = x * width / w..((x + 1) * width / w).max(x * width / w + 1);
			let (mut sum, count) = ([0_u64; 4], (rows.len() * columns.len()) as u64);
			for row in rows.clone() {
				for pixel in rgba[(row * width + columns.start) * 4..(row * width + columns.end) * 4]
					.as_chunks::<4>()
					.0
				{
					// What is transparent has no colour to give.
					let [r, g, b, alpha] = pixel.map(u64::from);
					for (sum, value) in sum.iter_mut().zip([r * alpha, g * alpha, b * alpha, 255 * alpha]) {
						*sum += value;
					}
				}
			}
			let [r, g, b, a] = sum.map(|sum| (sum / count / 255) as u8);
			pixels.push(Color32::from_rgba_premultiplied(r, g, b, a));
		}
	}
	ColorImage::new([w, h], pixels)
}

#[cfg(test)]
pub mod tests;
