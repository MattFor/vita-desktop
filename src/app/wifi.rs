//! The connection over Wi-Fi: the question that finds a console or takes its address, and when the cable wins.

use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::{Align2, Button, Id, Key, Role, ScrollArea, Ui, WidgetInfo};
use vita_link::Link;
use vita_link::net::Found;

use super::kit::{self, Kind, Mark};
use super::look::board;
use super::questions::Question;
use super::{App, Event, Tell, live};
use crate::console::{Job, Target};
use crate::state::{Problem, Wifi as Choice};
use crate::text;
use crate::wifi::{Settings, address};

/// Asks every address of this computer's networks for a console. It ends by itself.
pub type Find = Arc<dyn Fn() -> Vec<Found> + Send + Sync>;

const ROW: f32 = 32.0;
/// The least height for what a search found: three lines, or a line and two rows.
const RESULT: f32 = 92.0;

pub struct Wifi {
	tell: Tell,
	find: Find,
	file: PathBuf,
	pub settings: Settings,
	/// Connect to the last address as soon as it is known that no console is on USB.
	pub start: bool,
	/// A console came on USB after the user chose Wi-Fi.
	pub cable: bool,
	/// What the last search found; `None` while it runs.
	found: Option<Vec<Found>>,
	/// The address in the field, and what is wrong with it.
	typed: String,
	wrong: Option<String>,
	/// The field takes the focus, to be corrected.
	correct: bool,
}

impl Wifi {
	pub fn new(tell: Tell, find: Find, file: PathBuf) -> Self {
		let settings = Settings::load(&file);
		Self {
			tell,
			find,
			file,
			start: settings.at_start,
			settings,
			cable: false,
			found: Some(Vec::new()),
			typed: String::new(),
			wrong: None,
			correct: false,
		}
	}

	fn is_wrong(&mut self, why: String) {
		(self.wrong, self.correct) = (Some(why), true);
	}

	/// Whether there is no address to connect to yet.
	pub fn is_empty(&self) -> bool {
		self.typed.is_empty()
	}

	/// The button that searches again.
	pub fn again(&mut self, ui: &mut Ui, tries: bool) {
		if kit::plain(ui, self.found.is_some() && !tries, text::SEARCH_AGAIN).clicked() {
			self.search();
		}
	}

	fn search(&mut self) {
		// The last search may still run behind a question that was closed.
		if self.found.take().is_some() {
			let find = self.find.clone();
			self.tell.run(move || Event::Found(find()));
		}
	}

	pub fn found(&mut self, found: Vec<Found>) {
		if let [only] = found.as_slice()
			&& self.typed.is_empty()
		{
			self.typed = only.address.to_string();
		}
		self.found = Some(found);
	}

	/// The consoles to choose from, the last one first, and what is known about each.
	fn choices(&self) -> Vec<(Ipv4Addr, String)> {
		let found = self.found.iter().flatten();
		let last = self.settings.last;
		let version = |address| {
			let same = found.clone().find(|found| found.address == address);
			same.map(|found| found.companion.as_str())
		};
		let first = last.map(|last| (last, text::found(version(last), true)));
		let others = found.clone().filter(|found| Some(found.address) != last);
		let others = others.map(|found| (found.address, text::found(Some(&found.companion), false)));
		first.into_iter().chain(others).collect()
	}

	/// What the question asks, or which address it tries now. Whether the user wants to connect; `first` is its first
	/// pass.
	pub fn form(&mut self, ui: &mut Ui, tries: Option<Ipv4Addr>, first: bool) -> bool {
		let height = (ui.ctx().content_rect().height() - 130.0).max(80.0);
		let list = ScrollArea::vertical().animated(false).max_height(height);
		list.show(ui, |ui| self.fields(ui, tries, first)).inner
	}

	fn fields(&mut self, ui: &mut Ui, tries: Option<Ipv4Addr>, first: bool) -> bool {
		// Nothing below moves away from the pointer when the search ends.
		let choose = ui.scope(|ui| {
			ui.set_min_height(RESULT);
			let state = ui.label(match (tries, self.found.as_deref()) {
				(Some(address), _) => text::connecting(address),
				(None, None) => text::SEARCHES.to_owned(),
				(None, Some([])) => text::FOUND_NONE.to_owned(),
				(None, Some(_)) => text::FOUND.to_owned(),
			});
			live(ui, &state);
			if tries.is_some() {
				ui.disable();
			}
			self.list(ui)
		});
		if tries.is_some() {
			ui.disable();
		}
		let mut go = false;
		if let Some((address, now)) = choose.inner {
			(self.typed, self.wrong) = (address.to_string(), None);
			go = now;
		}
		ui.horizontal(|ui| {
			let name = ui.label(text::ADDRESS);
			let field = kit::field(ui, &mut self.typed, 180.0, text::ADDRESS_HINT, self.wrong.is_some());
			let field = field.labelled_by(name.id);
			// The first pass of a question only measures it, and the focus of that pass is lost.
			let empty = self.typed.is_empty() && (first || ui.memory(|m| m.focused().is_none()));
			if std::mem::take(&mut self.correct) || empty {
				field.request_focus();
			}
			if field.changed() {
				self.wrong = None;
			}
			go |= field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
		});
		if let Some(wrong) = &self.wrong {
			let wrong = ui.colored_label(board(ui).fault, wrong);
			live(ui, &wrong);
		}
		self.at_start(ui);
		ui.label(text::WIFI_TRUST);
		go
	}

	/// The consoles to choose from. The one that was clicked, and whether to connect to it at once.
	fn list(&self, ui: &mut Ui) -> Option<(Ipv4Addr, bool)> {
		ui.spacing_mut().item_spacing.y = 0.0;
		let choices = self.choices();
		let chosen = |i: usize| choices.get(i).is_some_and(|(at, _)| self.typed == at.to_string());
		let mut choose = None;
		let (mark, mut place) = (kit::Chosen::new(ui, Id::unique("chosen console")), None);
		for (i, (address, known)) in choices.iter().enumerate() {
			let row = kit::row(ui, Id::unique(("wifi", address)), ROW, Mark::alone(chosen(i)), true);
			if chosen(i) {
				place = Some((row.id, row.rect));
			}
			let name = format!("{address}, {known}");
			row.widget_info(|| WidgetInfo::selected(Role::ListBoxOption, true, chosen(i), &name));
			let place = row
				.rect
				.with_min_x(row.rect.left() + kit::GUTTER)
				.with_max_x(row.rect.right() - 6.0);
			let (font, board, address_text) = (kit::body(ui), board(ui), address.to_string());
			kit::write(ui, place, Align2::LEFT_CENTER, &address_text, font.clone(), board.silk);
			let rest = place.with_min_x(place.left() + 130.0);
			kit::write(ui, rest, Align2::RIGHT_CENTER, known, font, board.silk_dim);
			if row.clicked() {
				choose = Some((*address, row.double_clicked()));
			}
		}
		if let Some((key, place)) = place {
			mark.row(ui, key, place);
		}
		choose
	}

	/// The tick for the next start.
	pub fn at_start(&mut self, ui: &mut Ui) {
		if kit::check(ui, &mut self.settings.at_start, text::AT_START, true).changed() {
			self.save();
		}
	}

	fn save(&self) {
		if let Err(e) = self.settings.save(&self.file) {
			self.tell.send(Event::NotSaved(e.to_string()));
		}
	}

	/// The console at this address answers.
	pub fn works(&mut self, address: Ipv4Addr) {
		if self.settings.last.replace(address) != Some(address) {
			self.save();
		}
	}
}

impl App {
	/// Ask for the console, and search at once.
	fn ask_for_wifi(&mut self) {
		self.wifi.typed = self.wifi.settings.last.map(|last| last.to_string()).unwrap_or_default();
		self.wifi.wrong = None;
		self.wifi.search();
		self.questions.push_back(Question::Wifi);
	}

	/// Whether that question is open.
	fn asks_for_wifi(&self) -> bool {
		self.questions.iter().any(|question| matches!(question, Question::Wifi))
	}

	/// A console answers, so nobody has to look for one.
	pub fn close_wifi(&mut self, link: Link) {
		if !self.asks_for_wifi() {
			return;
		}
		if matches!(self.questions.front(), Some(Question::Wifi)) {
			self.shown = None;
		}
		self.questions.retain(|question| !matches!(question, Question::Wifi));
		if link == Link::Usb {
			self.say(text::CABLE_COMES);
		}
	}

	/// The user agreed to the address in the field.
	pub fn answer_wifi(&mut self) {
		match address(&self.wifi.typed) {
			Ok(address) => self.connect_wifi(address),
			Err(why) => self.wifi.is_wrong(why),
		}
	}

	pub fn connect_wifi(&mut self, address: Ipv4Addr) {
		self.wifi.cable = false;
		self.wifi.wrong = None;
		// What was on USB is not waited for any more.
		self.facts.played = false;
		self.facts.wifi = Choice::On(address);
		self.console.send(Job::Connect(Target::Wifi(address)));
	}

	/// Go back to the console on USB, if there is one.
	pub fn leave_wifi(&mut self) {
		self.wifi.cable = false;
		self.facts.wifi = Choice::Off;
		self.console.send(Job::Connect(Target::Usb));
	}

	/// The console on Wi-Fi does not work, and is not tried again.
	pub fn no_answer(&mut self, address: Ipv4Addr, why: String, silent: bool) {
		self.note(&why);
		if self.facts.wifi != Choice::On(address) {
			return;
		}
		let why = (!silent).then_some(why);
		if self.asks_for_wifi() {
			let words = text::problem(&Problem::NoAnswer(address, why));
			self.wifi
				.is_wrong(format!("{} {}", words.what, words.fix).trim_end().to_owned());
			self.leave_wifi();
		} else {
			self.facts.wifi = Choice::Gone(address, why);
		}
	}

	/// The cable wins, but never in the middle of something.
	pub fn prefer_cable(&mut self) {
		let asked = self
			.questions
			.iter()
			.any(|question| !matches!(question, Question::Wifi));
		if self.wifi.cable && !asked && !self.transfers.unfinished() {
			self.leave_wifi();
			self.say(text::CABLE_COMES);
		}
	}

	/// What can be done about the connection over Wi-Fi now.
	pub fn wifi_buttons(&mut self, ui: &mut Ui) {
		let gold = |ui: &mut Ui, name| kit::button(ui, Kind::Gold, true, Button::new(name)).clicked();
		match (self.facts.info().map(|info| info.link), &self.facts.wifi) {
			(Some(Link::Net), _) => {
				if kit::plain(ui, !self.transfers.unfinished(), text::DISCONNECT).clicked() {
					self.leave_wifi();
					self.say(text::DISCONNECTED);
				}
			}
			(None, &Choice::Gone(address, _)) => {
				if gold(ui, text::CONNECT_AGAIN) {
					self.connect_wifi(address);
				}
				if kit::plain(ui, true, text::WIFI_OPEN).clicked() {
					self.ask_for_wifi();
				}
			}
			(None, Choice::Off) => {
				if gold(ui, text::WIFI_OPEN) {
					self.ask_for_wifi();
				}
			}
			(None, Choice::On(_)) | (Some(Link::Usb), _) => {}
		}
	}
}

#[cfg(test)]
mod tests;
