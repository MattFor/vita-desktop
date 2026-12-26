//! Puts the icon and the name into the Windows program.

fn main() -> std::io::Result<()> {
	println!("cargo::rerun-if-changed=packaging/icon/vita-desktop.ico");
	#[cfg(windows)]
	winresource::WindowsResource::new()
		.set_icon("packaging/icon/vita-desktop.ico")
		.set("ProductName", "Vita Desktop")
		.set("FileDescription", "Vita Desktop")
		.set("LegalCopyright", "Copyright (c) 2026 MattFor")
		.compile()?;
	Ok(())
}
