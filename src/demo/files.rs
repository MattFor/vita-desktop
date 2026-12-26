//! The files of the simulated console: what a console that is in use has, and what is hard for a file manager.

use std::io::Write;

use vita_link::sim::Console;

/// How many files the large folder has.
pub const MANY: usize = 5000;

const NOTES: &str = "Next time\n\n- Save before the bridge: the keeper does not come back.\n- The third lamp needs \
	oil from the mill.\n- Ask in Harbour for the night train.\n";

const PLUGINS: &str = "# For all applications\n*KERNEL\nur0:tai/vitacompanion_kernel.skprx\nur0:tai/vitastream.skprx\n\
	\n# The home screen\n*main\nur0:tai/henkaku.suprx\nur0:tai/vitacompanion.suprx\n\n# One application\n\
	*DEMO00002\nur0:tai/night_colours.suprx\n";

/// A picture that a camera took.
pub const PHOTO: &[u8] = include_bytes!("photo.jpg");

/// Put the files on the console. The applications are there already.
pub fn fill(console: &mut Console) {
	let mut put = |path: &str, data: Vec<u8>| {
		for (end, _) in path.match_indices('/') {
			// It is there already, or the file cannot be created either.
			let _ = console.mkdir(&path[..end]);
		}
		let _ = console.write(path, data);
	};
	for (i, (id, name, _)) in super::APPS.iter().enumerate().take(6) {
		let save = format!("ux0:user/00/savedata/{id}");
		let sfo = super::sfo(&[("TITLE", name), ("TITLE_ID", id)]);
		put(&format!("{save}/sce_sys/param.sfo"), sfo);
		put(&format!("{save}/slot1.dat"), blank(48_000 + 9_000 * i));
		put(&format!("{save}/slot2.dat"), blank(48_000 + 9_000 * i));
		put(&format!("ux0:app/{id}/eboot.bin"), module("SceLibKernel", 1));
		put(&format!("ux0:app/{id}/data/level1.dat"), blank(900_000));
		put(&format!("ux0:app/{id}/sce_sys/package/work.bin"), blank(512));
	}
	put(
		"ux0:license/app/DEMO00001/6488b73b912a753a492e2714e9b38bc7.rif",
		blank(512),
	);

	for i in 0..8 {
		let name = format!("ux0:picture/SCREENSHOT/2026-12-{:02}-{:02}1500.png", 10 + i, 9 + i);
		put(&name, scene(i));
	}
	for (i, name) in [
		"Lighthouse.png",
		"Mill at night.png",
		"駅のホーム.png",
		"Święto żeglarzy.png",
	]
	.into_iter()
	.enumerate()
	{
		put(&format!("ux0:picture/Holiday/{name}"), scene(8 + i as u8));
	}
	put("ux0:picture/Holiday/Coast.jpg", PHOTO.to_vec());
	put("ux0:picture/Holiday/Not whole.png", scene(3)[..600].to_vec());
	for (name, size) in [
		("Tide", 3_100_000),
		("Rail and Rain", 4_200_000),
		("燈台守の歌", 2_800_000),
	] {
		put(&format!("ux0:music/{name}.mp3"), blank(size));
	}
	put("ux0:video/Crossing the bay.mp4", blank(21_000_000));

	put("ux0:data/notes/next time.txt", NOTES.into());
	put("ux0:data/notes/買い物.txt", "牛乳\n卵\nパン\n".into());
	put(
		"ux0:data/notes/Zażółć gęślą jaźń.txt",
		"Pchnąć w tę łódź jeża lub ośm skrzyń fig.\n".into(),
	);
	put("ux0:data/notes/empty.txt", Vec::new());
	let longest = format!(
		"{}.txt",
		"a long name that goes on "
			.repeat(11)
			.trim_end()
			.get(..251)
			.unwrap_or("a")
	);
	put(&format!("ux0:data/notes/{longest}"), NOTES.into());
	// It looks like a picture, and is none.
	put("ux0:data/notes/photo\u{202E}gnp.exe", blank(4_000));
	put("ux0:data/notes/what?.txt", NOTES.into());
	let new = package("DEMO00001", "Harbour", "01.10", &module("SceLibKernel", 1));
	put("ux0:data/packages/Harbour 1.10.vpk", new);
	put("ux0:data/packages/Broken.vpk", blank(80_000));
	put(
		"ux0:data/marbles/settings.ini",
		"[sound]\nmusic = 80\neffects = 100\n".into(),
	);
	put("ux0:data/marbles/scores.bin", blank(2_048));
	for i in 1..=MANY {
		put(
			&format!("ux0:data/levels/level {i}.bin"),
			vec![i as u8 | 0x80; 64 + i % 700],
		);
	}

	put("ur0:tai/config.txt", PLUGINS.into());
	put("ur0:tai/boot_config.txt", "# Read by the boot loader.\n".into());
	for name in [
		"vitacompanion_kernel.skprx",
		"vitacompanion.suprx",
		"vitastream.skprx",
		"henkaku.suprx",
		"night_colours.suprx",
	] {
		put(&format!("ur0:tai/{name}"), module("SceLibKernel", 1));
	}
	put("ux0:id.dat", blank(256));
}

/// Bytes that mean nothing.
fn blank(size: usize) -> Vec<u8> {
	vec![0; size]
}

/// A picture of hills under a sky with a sun, in the proportions of the console's screen.
fn scene(number: u8) -> Vec<u8> {
	const WIDTH: u32 = 240;
	const HEIGHT: u32 = 136;
	const SKIES: [[u8; 3]; 4] = [[126, 178, 200], [236, 176, 128], [40, 52, 92], [188, 206, 190]];
	let sky = SKIES[usize::from(number) % SKIES.len()];
	let land = [70 + number * 9, 104 - number * 4, 84 + number * 3];
	let mut palette = sky.to_vec();
	palette.extend(sky.map(|c| c.saturating_add(26)));
	palette.extend([250, 232, 190]);
	palette.extend(land);
	palette.extend(land.map(|c| c / 2));
	let (n, sun) = (
		f32::from(number),
		(40 + 17 * u32::from(number) % 170, 30 + 5 * u32::from(number) % 34),
	);
	let ridge = |x: u32, base: f32, high: f32, wide: f32| {
		base + high * ((x as f32 / wide + n).sin() + 0.4 * (x as f32 / wide * 2.7 + n).sin())
	};
	let pixels: Vec<u8> = (0..WIDTH * HEIGHT)
		.map(|i| {
			let (x, y) = (i % WIDTH, i / WIDTH);
			let far = x.abs_diff(sun.0).pow(2) + y.abs_diff(sun.1).pow(2);
			match y as f32 {
				y if y > ridge(x, 112.0, 9.0, 31.0) => 4,
				y if y > ridge(x, 88.0, 13.0, 47.0) => 3,
				_ if far < 170 => 2,
				y if y > 62.0 => 1,
				_ => 0,
			}
		})
		.collect();
	let mut out = Vec::new();
	let mut encoder = png::Encoder::new(&mut out, WIDTH, HEIGHT);
	encoder.set_color(png::ColorType::Indexed);
	encoder.set_depth(png::BitDepth::Eight);
	encoder.set_compression(png::Compression::Fast);
	encoder.set_palette(palette);
	// Writing to memory does not fail.
	if let Ok(mut writer) = encoder.write_header() {
		let _ = writer.write_image_data(&pixels);
	}
	out
}

/// A package with this program.
pub fn package(id: &str, name: &str, version: &str, eboot: &[u8]) -> Vec<u8> {
	let files = [
		("eboot.bin", eboot.to_vec()),
		(
			"sce_sys/param.sfo",
			super::sfo(&[("APP_VER", version), ("TITLE", name), ("TITLE_ID", id)]),
		),
		("sce_sys/icon0.png", super::icon(1)),
	];
	let mut out = Vec::new();
	let mut archive = rawzip::ZipArchiveWriter::new(&mut out);
	// Writing to memory does not fail.
	let mut write = || -> Result<(), rawzip::Error> {
		for (name, data) in &files {
			let (mut entry, config) = archive.new_file(name).start()?;
			let mut writer = config.wrap(&mut entry);
			writer.write_all(data)?;
			let (_, descriptor) = writer.finish()?;
			entry.finish(descriptor)?;
		}
		Ok(())
	};
	let _ = write();
	let _ = archive.finish();
	out
}

fn put(data: &mut [u8], at: usize, value: &[u8]) {
	data[at..at + value.len()].copy_from_slice(value);
}

/// A program that imports one function by number from a library. Only what the check reads is there.
pub fn module(library: &str, function: u32) -> Vec<u8> {
	const BASE: u32 = 0x8100_0000;
	const TABLE: usize = 0x80;
	const ROW: usize = 0x34;
	let mut code = vec![0; 0x200];
	put(&mut code, 0x10 + 44, &(TABLE as u32).to_le_bytes());
	put(&mut code, 0x10 + 48, &((TABLE + ROW) as u32).to_le_bytes());
	code[TABLE] = ROW as u8;
	put(&mut code, TABLE + 6, &1_u16.to_le_bytes());
	put(&mut code, TABLE + 20, &(BASE + 0x100).to_le_bytes());
	put(&mut code, TABLE + 28, &(BASE + 0x180).to_le_bytes());
	put(&mut code, 0x100, library.as_bytes());
	put(&mut code, 0x180, &function.to_le_bytes());

	let mut out = vec![0; 0x1000];
	put(&mut out, 0, b"SCE\0\x03\0\0\0");
	let (elf, programs, segments, info) = (0xA0_usize, 0xE0_usize, 0x120_usize, 0x80_usize);
	let numbers: [(usize, u64); 9] = [
		(0x38, info as u64),
		(0x40, elf as u64),
		(0x48, programs as u64),
		(0x58, segments as u64),
		(info, 0x2F00_0000_0000_0002),
		(segments, 0x1000),
		(segments + 8, code.len() as u64),
		(segments + 16, 1),
		(segments + 24, 2),
	];
	for (at, value) in numbers {
		put(&mut out, at, &value.to_le_bytes());
	}
	put(&mut out, elf, b"\x7FELF\x01\x01\x01");
	put(&mut out, elf + 16, &0xFE04_u16.to_le_bytes());
	put(&mut out, elf + 24, &0x10_u32.to_le_bytes());
	put(&mut out, elf + 28, &0x34_u32.to_le_bytes());
	put(&mut out, elf + 42, &32_u16.to_le_bytes());
	put(&mut out, elf + 44, &1_u16.to_le_bytes());
	for (i, value) in [1, 0x1000, BASE, 0, code.len() as u32, code.len() as u32, 5, 0x10]
		.iter()
		.enumerate()
	{
		put(&mut out, programs + 4 * i, &value.to_le_bytes());
	}
	out.extend(code);
	out
}
