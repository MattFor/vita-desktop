//! The thread that opens the console's sound: that takes too long for the window.

use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

use super::{Event, OpenSound, Tell};
use crate::audio::{AudioError, Tap};
use crate::state::Sound;
use crate::text;

/// How often it is tried again, and looked at.
const LOOK: Duration = Duration::from_secs(1);
/// The sound device can come some seconds after the picture. Until then its absence is no problem.
const PATIENCE: Duration = Duration::from_secs(8);

#[derive(Clone, Copy)]
struct Wish {
	on: bool,
	volume: f32,
	muted: bool,
}

pub struct Handle {
	wishes: Sender<Wish>,
	wish: Wish,
}

impl Handle {
	pub fn new(open: OpenSound, tap: Tap, tell: Tell) -> Self {
		let (wishes, inbox) = channel();
		let wish = Wish {
			on: false,
			volume: 1.0,
			muted: false,
		};
		thread::spawn(move || run(&open, &tap, &tell, &inbox, wish));
		Self { wishes, wish }
	}

	/// Play, or close the console's sound.
	pub fn want(&mut self, on: bool) {
		if self.wish.on != on {
			self.wish.on = on;
			let _ = self.wishes.send(self.wish);
		}
	}

	/// Volume from 0 to 1.
	pub fn set(&mut self, volume: f32, muted: bool) {
		(self.wish.volume, self.wish.muted) = (volume, muted);
		let _ = self.wishes.send(self.wish);
	}
}

fn run(open: &OpenSound, tap: &Tap, tell: &Tell, inbox: &Receiver<Wish>, mut wish: Wish) {
	let mut player = None;
	let mut since = Instant::now();
	let mut told = Sound::Closed;
	loop {
		let message = if wish.on {
			inbox.recv_timeout(LOOK)
		} else {
			inbox.recv().map_err(|_| RecvTimeoutError::Disconnected)
		};
		match message {
			Ok(new) => {
				if new.on && !wish.on {
					since = Instant::now();
				}
				wish = new;
			}
			Err(RecvTimeoutError::Timeout) => {}
			Err(RecvTimeoutError::Disconnected) => return,
		}
		let mut sound = Sound::Closed;
		if !wish.on {
			player = None;
		} else {
			if !matches!(&player, Some(p) if Option::as_ref(p).is_none_or(crate::audio::Player::alive)) {
				player = None;
				match open(tap) {
					Ok(new) => player = Some(new),
					Err(_) if since.elapsed() < PATIENCE => {}
					Err(AudioError::Missing | AudioError::Denied) => sound = Sound::Missing,
					Err(e) => sound = Sound::Failed(text::sentence(&e.to_string())),
				}
			}
			if let Some(player) = &player {
				sound = Sound::Playing;
				if let Some(player) = player {
					player.set_volume(wish.volume);
					player.set_muted(wish.muted);
				}
			}
		}
		if sound != told {
			told = sound.clone();
			tell.send(Event::Sound(sound));
		}
	}
}
