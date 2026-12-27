//! The thread that opens the console's sound: that takes too long for the window.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};
use std::{fs, io, thread};

use super::{Event, OpenSound, Tell};
use crate::audio::{AudioError, Player, Tap};
use crate::files::write_new;
use crate::state::Sound;
use crate::text;

/// How often the device is looked at.
const LOOK: Duration = Duration::from_millis(100);
/// The least time from one try to open the device to the next.
const AGAIN: Duration = Duration::from_secs(1);
/// The sound device can come some seconds after the picture. Until then its absence is no problem.
const PATIENCE: Duration = Duration::from_secs(8);
/// So often in a row the device may open and give nothing before that is a problem. With vitastream 2.5 on a real
/// console, the first open after a stream always did.
const SILENT: u32 = 5;
/// The pause before the next try after that. Each one can hold up the picture for a second.
const PAUSE: Duration = Duration::from_secs(30);

/// What the app wants from the console's sound.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Want {
	/// There is none.
	Closed,
	/// Nobody watches or records. The device stays open, because the next open can bring no sound.
	Ready,
	/// Somebody watches, with the window in the background.
	Quiet,
	Loud,
}

#[derive(Clone, Copy)]
struct Wish {
	want: Want,
	volume: f32,
	muted: bool,
}

pub struct Handle {
	wishes: Sender<Wish>,
	wish: Wish,
	/// The window is silent in the background.
	pub quiet: bool,
	/// The file that remembers it.
	file: PathBuf,
}

impl Handle {
	pub fn new(open: OpenSound, tap: Tap, tell: Tell, file: PathBuf) -> Self {
		let (wishes, inbox) = channel();
		let wish = Wish {
			want: Want::Closed,
			volume: 1.0,
			muted: false,
		};
		thread::spawn(move || run(&open, &tap, &tell, &inbox, wish));
		Self {
			wishes,
			wish,
			quiet: load(&file),
			file,
		}
	}

	/// Whether the console on the cable has sound, whether somebody watches or records, and whether the window has the
	/// focus.
	pub fn want(&mut self, there: bool, watched: bool, focused: bool) {
		let want = match () {
			() if !there => Want::Closed,
			() if !watched => Want::Ready,
			() if self.quiet && !focused => Want::Quiet,
			() => Want::Loud,
		};
		if self.wish.want != want {
			self.wish.want = want;
			let _ = self.wishes.send(self.wish);
		}
	}

	/// Volume from 0 to 1.
	pub fn set(&mut self, volume: f32, muted: bool) {
		(self.wish.volume, self.wish.muted) = (volume, muted);
		let _ = self.wishes.send(self.wish);
	}

	pub fn set_quiet(&mut self, quiet: bool) -> io::Result<()> {
		self.quiet = quiet;
		write_new(&self.file, if quiet { "background off\n" } else { "background on\n" })
	}
}

/// A line that makes no sense is left out.
fn load(file: &Path) -> bool {
	fs::read_to_string(file).map_or(true, |text| !text.lines().any(|line| line == "background on"))
}

fn run(open: &OpenSound, tap: &Tap, tell: &Tell, inbox: &Receiver<Wish>, mut wish: Wish) {
	let mut player = None::<Option<Player>>;
	let mut since = Instant::now();
	let mut next = since;
	// How often in a row the device gave nothing.
	let mut silent = 0;
	let mut problem = Sound::Closed;
	let mut told = Sound::Closed;
	loop {
		let message = if wish.want == Want::Closed {
			inbox.recv().map_err(|_| RecvTimeoutError::Disconnected)
		} else {
			inbox.recv_timeout(LOOK)
		};
		match message {
			Ok(new) => {
				if wish.want == Want::Closed {
					since = Instant::now();
					(next, silent, problem) = (since, 0, Sound::Closed);
				}
				wish = new;
			}
			Err(RecvTimeoutError::Timeout) => {}
			Err(RecvTimeoutError::Disconnected) => return,
		}
		if wish.want == Want::Closed {
			player = None;
		} else {
			if matches!(&player, Some(Some(player)) if !player.alive()) {
				player = None;
				silent += 1;
				if silent >= SILENT {
					problem = Sound::Missing;
					next = Instant::now() + PAUSE;
				}
			}
			if player.is_none() && Instant::now() >= next {
				let opened = open(tap);
				next = Instant::now() + AGAIN;
				match opened {
					Ok(new) => player = Some(new),
					Err(error) => {
						problem = match error {
							_ if since.elapsed() < PATIENCE => Sound::Closed,
							AudioError::Missing | AudioError::Denied => Sound::Missing,
							e => Sound::Failed(text::sentence(&e.to_string())),
						};
					}
				}
			}
		}
		if let Some(Some(player)) = &player {
			player.set_volume(wish.volume);
			player.set_muted(wish.muted);
			player.set_loud(wish.want == Want::Loud);
		}
		// `None` in it is the sound of the demo.
		let plays = matches!(&player, Some(player) if player.as_ref().is_none_or(Player::plays));
		if plays {
			(silent, problem) = (0, Sound::Closed);
		}
		let sound = match wish.want {
			_ if plays => Sound::Playing,
			Want::Closed | Want::Ready => Sound::Closed,
			Want::Quiet | Want::Loud => problem.clone(),
		};
		if sound != told {
			told = sound.clone();
			tell.send(Event::Sound(sound));
		}
	}
}

#[cfg(test)]
mod tests;
