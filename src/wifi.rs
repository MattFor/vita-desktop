//! The address of a console on Wi-Fi: which ones are allowed, and which one is remembered.

use std::net::Ipv4Addr;
use std::path::Path;
use std::{fs, io};

use crate::files::write_new;
use crate::text;

/// Whether this address stays in the user's own network. VitaCompanion has no password, so a public one is refused.
fn is_near(address: Ipv4Addr) -> bool {
	// 100.64.0.0/10: Tailscale, which encrypts.
	let tailnet = matches!(address.octets(), [100, 64..=127, ..]);
	address.is_private() || address.is_link_local() || address.is_loopback() || tailnet
}

/// The address that the user typed, or what is wrong with it.
pub fn address(typed: &str) -> Result<Ipv4Addr, String> {
	let typed = typed.trim();
	match typed.parse() {
		Ok(address) if is_near(address) => Ok(address),
		Ok(address) => Err(text::public_address(address)),
		Err(_) => Err(text::NO_ADDRESS.to_owned()),
	}
}

/// The console that the command line names: an address like above, a name in the network, or a serial port.
pub fn named(name: String) -> Result<String, String> {
	match name.trim().parse::<Ipv4Addr>() {
		Ok(_) => address(&name).map(|_| name),
		Err(_) => Ok(name),
	}
}

/// What is remembered for the next time.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Settings {
	/// The last address that worked.
	pub last: Option<Ipv4Addr>,
	/// Connect to it when the app starts.
	pub at_start: bool,
}

impl Settings {
	/// A line for each setting. A line that makes no sense is left out.
	fn parse(text: &str) -> Self {
		let mut settings = Self::default();
		for line in text.lines() {
			match line.split_once(' ') {
				Some(("address", word)) => settings.last = address(word).ok(),
				Some(("start", word)) => settings.at_start = word == "on",
				_ => {}
			}
		}
		settings
	}

	pub fn load(file: &Path) -> Self {
		fs::read_to_string(file).map_or_else(|_| Self::default(), |text| Self::parse(&text))
	}

	pub fn save(&self, file: &Path) -> io::Result<()> {
		let last = self.last.map(|last| format!("address {last}\n")).unwrap_or_default();
		let start = if self.at_start { "on" } else { "off" };
		write_new(file, &format!("{last}start {start}\n"))
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn only_addresses_of_the_own_network_are_allowed() {
		for good in [
			"192.168.1.20",
			" 10.0.0.7 ",
			"172.16.0.1",
			"169.254.3.4",
			"127.0.0.1",
			"100.64.0.1",
			"100.127.255.254",
		] {
			assert_eq!(address(good), Ok(good.trim().parse().unwrap()));
			assert_eq!(named(good.into()), Ok(good.into()));
		}
		for public in [
			"8.8.8.8",
			"172.32.0.1",
			"192.0.2.7",
			"100.63.255.255",
			"100.128.0.1",
			"0.0.0.0",
			"255.255.255.255",
		] {
			let why = text::public_address(public.parse().unwrap());
			assert_eq!(address(public), Err(why.clone()));
			assert_eq!(named(public.into()), Err(why));
		}
		for wrong in [
			"",
			"192.168.1",
			"192.168.1.256",
			"192.168.1.20:1338",
			"vita.local",
			"/dev/ttyACM0",
			"::1",
		] {
			assert_eq!(address(wrong), Err(text::NO_ADDRESS.to_owned()), "{wrong}");
		}
		// The command line takes these too, as the driver does.
		for name in ["vita.local", "/dev/ttyACM0", "COM3"] {
			assert_eq!(named(name.into()), Ok(name.into()));
		}
	}

	#[test]
	fn remembers_the_address_and_the_start() {
		let dir = tempfile::tempdir().unwrap();
		let file = dir.path().join("vita-desktop/wifi");
		assert_eq!(Settings::load(&file), Settings::default());
		let settings = Settings {
			last: Some(Ipv4Addr::new(192, 168, 1, 20)),
			at_start: true,
		};
		settings.save(&file).unwrap();
		assert_eq!(Settings::load(&file), settings);
		// Somebody changed the file.
		assert_eq!(
			Settings::parse("address 8.8.8.8\nstart maybe\nnew x\n\n"),
			Settings::default()
		);
	}
}
