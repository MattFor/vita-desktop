//! Game pads. Dead zones, trigger points and the 32 steps of a stick follow vita-pc (MIT, Marcello Massardo).

use std::sync::{Arc, Weak};
use std::thread;
use std::time::Duration;

use gilrs::{Axis, Button as Pad, Gamepad, Gilrs};
use vita_link::command::Button;

use super::{Controls, Held};

/// Out of 32767.
const DEAD: i32 = 6100;
const TRIGGER: f32 = 7700.0 / 32767.0;

const BUTTONS: [(Pad, Button); 15] = [
	(Pad::DPadUp, Button::Up),
	(Pad::DPadDown, Button::Down),
	(Pad::DPadLeft, Button::Left),
	(Pad::DPadRight, Button::Right),
	(Pad::South, Button::Cross),
	(Pad::East, Button::Circle),
	(Pad::West, Button::Square),
	(Pad::North, Button::Triangle),
	(Pad::LeftTrigger, Button::L1),
	(Pad::RightTrigger, Button::R1),
	(Pad::LeftThumb, Button::L3),
	(Pad::RightThumb, Button::R3),
	(Pad::Start, Button::Start),
	(Pad::Select, Button::Select),
	(Pad::Mode, Button::Ps),
];

/// Watch every pad until `controls` is gone.
pub fn watch(controls: &Arc<Controls>) {
	let controls = Arc::downgrade(controls);
	thread::spawn(move || run(&controls));
}

fn run(controls: &Weak<Controls>) {
	// Without pads on this system there is nothing to watch.
	let Ok(mut gilrs) = Gilrs::new() else { return };
	loop {
		let event = gilrs.next_event_blocking(Some(Duration::from_secs(1)));
		let Some(controls) = controls.upgrade() else { return };
		if event.is_some() {
			while gilrs.next_event().is_some() {}
			let pads = gilrs.gamepads().map(|(_, pad)| read(&pad));
			controls.pads(pads.fold(Held::default(), Held::and));
		}
	}
}

fn read(pad: &Gamepad<'_>) -> Held {
	held(
		|button| pad.is_pressed(button),
		|button| pad.button_data(button).map_or(0.0, |data| data.value()),
		|axis| pad.value(axis),
	)
}

fn held(pressed: impl Fn(Pad) -> bool, pull: impl Fn(Pad) -> f32, axis: impl Fn(Axis) -> f32) -> Held {
	let mut held = Held::default();
	for (pad, button) in BUTTONS {
		held.set(button, pressed(pad));
	}
	held.set(Button::L2, pull(Pad::LeftTrigger2) > TRIGGER);
	held.set(Button::R2, pull(Pad::RightTrigger2) > TRIGGER);
	// Up is positive on a pad and 0 on the console.
	held.sticks = [
		stick(axis(Axis::LeftStickX), -axis(Axis::LeftStickY)),
		stick(axis(Axis::RightStickX), -axis(Axis::RightStickY)),
	];
	held
}

/// 32 steps for each direction, or the line to the console is never quiet.
fn stick(x: f32, y: f32) -> Option<[u8; 2]> {
	let place = [x, y].map(|v| (v * 32767.0) as i32);
	let moved = place.iter().any(|v| v.abs() > DEAD);
	moved.then(|| place.map(|v| ((v + 32768) >> 8 & 0xF8) as u8))
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn sticks_have_a_dead_zone_and_32_steps() {
		assert_eq!(stick(0.18, -0.18), None);
		assert_eq!(stick(0.19, 0.0), Some([152, 128]));
		assert_eq!(stick(-1.0, 1.0), Some([0, 248]));
		let steps: std::collections::BTreeSet<_> =
			(-1000..=1000).filter_map(|v| stick(v as f32 / 1000.0, 1.0)).collect();
		assert_eq!(steps.len(), 32);
	}

	#[test]
	fn a_pad_becomes_the_console() {
		let held = held(
			|b| matches!(b, Pad::South | Pad::Mode),
			|b| if b == Pad::RightTrigger2 { 0.3 } else { 0.2 },
			|a| if a == Axis::LeftStickY { 1.0 } else { 0.0 },
		);
		let texts: Vec<_> = super::super::changes(Held::default(), held)
			.map(|c| c.to_string())
			.collect();
		assert_eq!(texts, ["press r2", "press cross", "press ps", "press left-stick 128 0"]);
	}
}
