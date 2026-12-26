//! Which console is on USB. It reads the system's list of devices and opens none.

use std::thread;
use std::time::Duration;

use futures_lite::{StreamExt, future};
use nusb::MaybeFuture;

/// Sony's vendor id. Its pads have it too, so only the products below count.
const SONY: u16 = 0x054C;

/// A console on USB.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Usb {
	/// What it shows itself as.
	pub product: u16,
	/// `bcdDevice`.
	pub version: u16,
}

impl Usb {
	/// Content Manager: neither plugin uses the port.
	pub const STOCK: u16 = 0x04E4;
	/// vitastream: picture, sound, and since 2.5 VitaCompanion's port.
	pub const VIDEO: u16 = 0x1337;
	/// VitaCompanion alone.
	pub const COMPANION: u16 = 0x1338;

	/// A device with this product id and `bcdDevice`.
	pub const fn new(product: u16, version: u16) -> Self {
		Self { product, version }
	}

	/// Whether a device of the video plugin has a serial port.
	pub fn has_serial(self) -> bool {
		self.version > 0x0100
	}

	/// Whether VitaCompanion can be reached through it.
	pub fn has_port(self) -> bool {
		self.product == Self::COMPANION || self.product == Self::VIDEO && self.has_serial()
	}
}

/// The most useful console of a list of vendor id, product id and `bcdDevice`.
fn choose(devices: impl Iterator<Item = (u16, u16, u16)>) -> Option<Usb> {
	devices
		.filter(|(vendor, ..)| *vendor == SONY)
		.filter_map(|(_, product, version)| {
			let rank = [Usb::STOCK, Usb::COMPANION, Usb::VIDEO]
				.iter()
				.position(|p| *p == product)?;
			Some((rank, Usb { product, version }))
		})
		.max_by_key(|(rank, _)| *rank)
		.map(|(_, usb)| usb)
}

fn look() -> Option<Usb> {
	let devices = nusb::list_devices().wait().ok()?;
	choose(devices.map(|d| (d.vendor_id(), d.product_id(), d.device_version())))
}

/// Call `report` with the present console, and again at every change, until it returns `false`.
pub fn watch(mut report: impl FnMut(Option<Usb>) -> bool + Send + 'static) {
	thread::spawn(move || {
		// Watch before the first look, so that nothing is lost between them.
		let mut events = nusb::watch_devices().ok();
		let mut last = look();
		let mut go_on = report(last);
		while go_on {
			let event = events.as_mut().and_then(|e| future::block_on(e.next()));
			if event.is_none() {
				// No events on this system: look now and then.
				thread::sleep(Duration::from_secs(2));
			}
			let now = look();
			if now != last {
				last = now;
				go_on = report(now);
			}
		}
	});
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn chooses_the_console_and_no_pad() {
		let pad = (SONY, 0x0CE6, 0x0100);
		let stock = (SONY, Usb::STOCK, 0x0100);
		let video = (SONY, Usb::VIDEO, 0x0101);
		assert_eq!(choose([pad, (0x1234, Usb::VIDEO, 1)].into_iter()), None);
		assert_eq!(choose([stock, pad].into_iter()), Some(Usb::new(Usb::STOCK, 0x0100)));
		let both = choose([video, stock].into_iter()).unwrap();
		assert!(both.product == Usb::VIDEO && both.has_serial());
		assert!(!Usb::new(Usb::VIDEO, 0x0100).has_serial());
		let ports = [
			(Usb::STOCK, 1),
			(Usb::VIDEO, 0x0100),
			(Usb::VIDEO, 0x0101),
			(Usb::COMPANION, 0x0100),
		];
		let ports = ports.map(|(product, version)| Usb::new(product, version).has_port());
		assert_eq!(ports, [false, false, true, true]);
	}
}
