use super::*;

const SIZES: [Size; 4] = [Size::Light, Size::Full, Size::Medium, Size::Small];

fn picture(scene: &mut Scene, size: Size, number: u32) -> Frame {
	let mut frame = Frame {
		width: 0,
		height: 0,
		layout: Layout::Nv12,
		data: Vec::new(),
		at: Instant::now(),
	};
	scene.draw(&mut frame, size, number);
	frame
}

/// The first row of cells with the white of the lamp, and its first column of pixels there.
fn lamp(frame: &Frame) -> (usize, usize) {
	let white = ink(COLOURS[usize::from(FRAME)])[0][0];
	let at = frame.data.iter().position(|y| *y == white).unwrap();
	(at / 960 / 4, at % 960)
}

#[test]
fn every_size_is_whole_and_the_same_again() {
	for size in SIZES {
		let mut scene = Scene::new(State::new());
		// The layers come again after 1024, 2880 and 5400 pictures, and all of them after this many.
		let again = 691_200;
		let (first, other, last) = (
			picture(&mut scene, size, 0),
			picture(&mut scene, size, 5),
			picture(&mut scene, size, again),
		);
		assert_eq!(first.data.len(), first.layout.bytes(first.width, first.height));
		assert!(first.data == last.data, "{size:?}: a jump in the loop");
		assert!(first.data != other.data, "{size:?}: nothing moves");
		let mut old = first;
		old.data.fill(77);
		scene.draw(&mut old, size, again);
		assert!(old.data == last.data, "{size:?}: a part of the last picture stays");
	}
}

#[test]
fn the_buttons_move_the_lamp() {
	let console = State::new();
	console.lock().commands.push("press left".into());
	let mut scene = Scene::new(console.clone());
	let mut after = |line: &str, pictures: u32| {
		if !line.is_empty() {
			console.lock().commands.push(line.to_owned());
		}
		let mut frames = (0..pictures).map(|_| lamp(&picture(&mut scene, Size::Light, 0)));
		let first = frames.next().unwrap();
		frames.fold(first, |_, last| last)
	};
	let start = after("", 5);
	assert_eq!(after("", 5), start, "an old command moved it");
	let right = after("press right", 10);
	assert_eq!(right, (start.0, start.1 + 40));
	assert_eq!(after("press start; release right", 10), right);
	assert_eq!(after("press left-stick 0 128", 5), (start.0, right.1 - 20));
	assert_eq!(after("release left-stick", 5), (start.0, right.1 - 20));
	let left = after("press left", 500);
	assert!(left.0 == start.0 && left.1 < 100, "{left:?}");
	after("release all", 1);

	// It jumps and lands, also when Cross is let go at once.
	let top = after("press cross; wait 80ms; release cross", JUMP / 2);
	assert_eq!(top.0, start.0 - HIGH as usize);
	assert_eq!(after("", JUMP).0, start.0);
}
