//! The mouse as the right stick. A mouse tells how far and a stick how fast, so each move becomes a short turn that ends
//! by itself.

use std::path::Path;
use std::time::{Duration, Instant};
use std::{fs, io};

use eframe::egui::Vec2;

use super::HOLD;
use crate::files::write_new;

/// So many counts of the mouse in a second are the whole stick, with the sensitivity in the middle.
const FULL: f32 = 3000.0;
/// The longest turn after the last move. The rest of a flick that needs more is lost.
const REST: Duration = Duration::from_millis(100);
/// The console knows so many places from the middle of a stick to its end.
const STEPS: f32 = 128.0;

/// What a game needs, each from 0 to 100.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Feel {
	/// 20 more is twice as fast.
	pub sensitivity: f32,
	/// The part of the stick that the game ignores, in percent.
	pub dead: f32,
}

impl Default for Feel {
	fn default() -> Self {
		Self {
			sensitivity: 50.0,
			dead: 20.0,
		}
	}
}

impl Feel {
	/// A line that makes no sense is left out.
	fn parse(text: &str) -> Self {
		let mut feel = Self::default();
		for line in text.lines() {
			let Some((name, number)) = line.split_once(' ') else {
				continue;
			};
			let Some(number) = number.parse().ok().filter(|n| (0.0..=100.0).contains(n)) else {
				continue;
			};
			match name {
				"sensitivity" => feel.sensitivity = number,
				"dead-zone" => feel.dead = number,
				_ => {}
			}
		}
		feel
	}

	pub fn load(file: &Path) -> Self {
		fs::read_to_string(file).map_or_else(|_| Self::default(), |text| Self::parse(&text))
	}

	pub fn save(self, file: &Path) -> io::Result<()> {
		write_new(
			file,
			&format!("sensitivity {}\ndead-zone {}\n", self.sensitivity, self.dead),
		)
	}
}

/// A move of the mouse that the stick makes from one moment to another.
#[derive(Debug, Clone, Copy)]
pub struct Turn {
	/// How far, in seconds of the whole stick.
	way: Vec2,
	dead: f32,
	from: Instant,
	pub end: Instant,
}

impl Turn {
	/// The mouse went on by `counts`. What is left of the turn `before` comes with it.
	pub fn new(before: Option<Self>, counts: Vec2, feel: Feel, now: Instant) -> Option<Self> {
		let left = before.map_or(Vec2::ZERO, |turn| {
			turn.way * (turn.end.saturating_duration_since(now).as_secs_f32() / turn.long()).min(1.0)
		});
		let way = left + counts * ((feel.sensitivity - 50.0) / 20.0).exp2() / FULL;
		let far = way.length();
		(far > 0.0).then(|| Self {
			way: way * (REST.as_secs_f32() / far).min(1.0),
			dead: feel.dead / 100.0,
			from: now,
			// Each turn is long enough for one picture of the game, and slower for that.
			end: now + Duration::from_secs_f32(far.min(1.0)).clamp(HOLD, REST),
		})
	}

	fn long(&self) -> f32 {
		(self.end - self.from).as_secs_f32()
	}

	/// Where the stick is until the end. The game sees it from the first step on.
	pub fn stick(&self) -> [u8; 2] {
		let speed = self.way.length() / self.long();
		let out = (self.dead + (1.0 - self.dead) * speed).clamp((self.dead + 1.0 / STEPS).min(1.0), 1.0);
		let place = self.way.normalized() * out * STEPS;
		// The cast ends at 255.
		[place.x, place.y].map(|v| (STEPS + v).round() as u8)
	}
}

#[cfg(test)]
mod tests {
	use eframe::egui::vec2;

	use super::*;

	const FRAME: Duration = Duration::from_millis(16);

	fn feel(sensitivity: f32, dead: f32) -> Feel {
		Feel { sensitivity, dead }
	}

	/// Move the mouse by so many counts, one move in each frame. The turns, with how long each one lasts.
	fn turns(moves: &[Vec2], feel: Feel) -> Vec<(Turn, Duration)> {
		let (mut now, mut before) = (Instant::now(), None);
		let mut all: Vec<(Turn, Duration)> = Vec::new();
		for counts in moves {
			before = Turn::new(before, *counts, feel, now);
			let turn = before.unwrap();
			all.push((turn, (turn.end - now).min(FRAME)));
			now += FRAME;
		}
		let last = all.last_mut().unwrap();
		last.1 = last.0.end - last.0.from;
		all
	}

	/// How far a game with this dead zone turns, in seconds of the whole stick.
	fn turned(moves: &[Vec2], feel: Feel) -> Vec2 {
		let dead = feel.dead / 100.0;
		let one = |(turn, long): (Turn, Duration)| {
			let [x, y] = turn.stick().map(|v| (f32::from(v) - 128.0) / 128.0);
			let out = vec2(x, y);
			out.normalized() * ((out.length() - dead).max(0.0) / (1.0 - dead)) * long.as_secs_f32()
		};
		turns(moves, feel)
			.into_iter()
			.map(one)
			.fold(Vec2::ZERO, |all, one| all + one)
	}

	/// Whether both are the same, but for the steps of the stick.
	fn close(a: f32, b: f32) -> bool {
		(a - b).abs() <= 0.13 * b.abs()
	}

	#[test]
	fn a_slow_move_turns_as_far_as_the_mouse_went() {
		for (counts, frames) in [(1.0, 200), (4.0, 50), (20.0, 20), (40.0, 6)] {
			let far = turned(&vec![vec2(counts, 0.0); frames], Feel::default()).x;
			let went = counts * frames as f32 / FULL;
			assert!(close(far, went), "{counts}: {far} for {went}");
		}
		// The smallest move is past the dead zone, by one step of the console.
		let turn = Turn::new(None, vec2(1.0, 0.0), feel(30.0, 25.0), Instant::now()).unwrap();
		assert_eq!(turn.stick(), [161, 128]);
	}

	#[test]
	fn the_stick_is_let_go_when_the_mouse_stops() {
		for (moves, most) in [(4.0, HOLD), (25.0, HOLD), (400.0, REST)] {
			let (_, rest) = turns(&[vec2(moves, 0.0); 10], Feel::default()).pop().unwrap();
			assert!(rest <= most && rest >= HOLD, "{moves}: {rest:?}");
		}
		assert!(Turn::new(None, Vec2::ZERO, Feel::default(), Instant::now()).is_none());
	}

	#[test]
	fn a_flick_is_the_whole_stick_for_a_moment_longer() {
		let flick = [vec2(-150.0, 0.0); 5];
		let all = turns(&flick, Feel::default());
		assert!(all[1..].iter().all(|(turn, _)| turn.stick() == [0, 128]));
		let far = turned(&flick, Feel::default()).x;
		assert!(close(far, -(4 * FRAME + REST).as_secs_f32()), "{far}");
		// A move back does not wait for it.
		let (turn, _) = turns(&[flick[0], flick[0], vec2(400.0, 0.0)], Feel::default())
			.pop()
			.unwrap();
		assert!(turn.stick()[0] > 128);
	}

	#[test]
	fn a_diagonal_is_as_fast_as_a_straight_line() {
		let straight = turned(&[vec2(20.0, 0.0); 20], Feel::default()).length();
		let slant = turned(&[vec2(12.0, -16.0); 20], Feel::default());
		assert!(
			close(slant.length(), straight) && close(slant.x * 4.0, slant.y * -3.0),
			"{slant:?}"
		);
		let (corner, _) = turns(&[Vec2::splat(500.0); 3], Feel::default()).pop().unwrap();
		assert_eq!(corner.stick(), [219, 219]);
	}

	#[test]
	fn the_sensitivity_changes_the_way() {
		let far = |sensitivity| turned(&[vec2(8.0, 0.0); 40], feel(sensitivity, 20.0)).x;
		assert!(close(far(70.0), 2.0 * far(50.0)) && close(far(50.0), 2.0 * far(30.0)));
	}

	#[test]
	fn every_setting_has_a_stick() {
		for sensitivity in [0.0, 100.0] {
			for dead in [0.0, 100.0] {
				for counts in [vec2(0.0, 1.0), vec2(1.0, -1.0), vec2(1e9, 1e9)] {
					let turn = Turn::new(None, counts, feel(sensitivity, dead), Instant::now()).unwrap();
					assert_ne!(turn.stick(), [128, 128], "{sensitivity} {dead} {counts:?}");
				}
			}
		}
	}

	#[test]
	fn the_file_has_both_numbers() {
		let dir = tempfile::tempdir().unwrap();
		let file = dir.path().join("vita-desktop/mouse");
		assert_eq!(Feel::load(&file), Feel::default());
		feel(65.0, 12.0).save(&file).unwrap();
		assert_eq!(fs::read_to_string(&file).unwrap(), "sensitivity 65\ndead-zone 12\n");
		assert_eq!(Feel::load(&file), feel(65.0, 12.0));
		for wrong in [
			"sensitivity NaN",
			"sensitivity 101",
			"sensitivity -1",
			"sensitivity",
			"speed 3",
		] {
			assert_eq!(
				Feel::parse(&format!("{wrong}\ndead-zone 7")),
				feel(50.0, 7.0),
				"{wrong}"
			);
		}
	}
}
