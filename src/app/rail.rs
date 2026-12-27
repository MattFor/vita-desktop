//! The rail at the left: the sections, and at its foot the link between the computer and the console.

use std::time::Instant;

use eframe::egui::{Align2, Color32, Id, Rect, RectAlign, Role, Sense, Tooltip, Ui, WidgetInfo, pos2, vec2};

use super::kit::{self, Flow, Glyph};
use super::look::{self, board};
use super::{App, Recording, TABS, Tab, motion};
use crate::state::Problem;
use crate::text;

/// The rail, and what is left of it in a narrow window.
const WIDE: f32 = 176.0;
const NARROW: f32 = 48.0;
/// A window that is narrower than this is narrow.
const ROOM: f32 = 760.0;
/// The height of a section on the rail.
const STEP: f32 = 42.0;
/// The height of the link at its foot.
const FOOT: f32 = 104.0;

pub fn width(window: f32) -> f32 {
	if window < ROOM { NARROW } else { WIDE }
}

fn glyph(tab: Tab) -> Glyph {
	match tab {
		Tab::Screen => Glyph::Screen,
		Tab::Files => Glyph::Folder,
		Tab::Apps => Glyph::App,
		Tab::Transfers => Glyph::Transfers,
		Tab::Setup => Glyph::Setup,
	}
}

impl App {
	pub fn rail(&mut self, ui: &mut Ui) {
		let (board, place) = (board(ui), ui.max_rect());
		let narrow = place.width() < WIDE;
		let bus = place.right() - if narrow { 11.0 } else { 26.0 };
		let joint = |i: f32| pos2(bus, place.top() + 30.0 + STEP * i);
		let computer = pos2(bus, place.bottom() - FOOT + 14.0);
		let live = self.link_kind().is_some();
		let (ctx, id) = (ui.ctx().clone(), Id::unique("rail"));
		// The joint that the light is at on its way to the open section, and how far it has come from the computer.
		let time = motion::SOFT + 0.03 * self.way.abs() as f32;
		let at = motion::go(
			&ctx,
			id.with("joint"),
			self.tab.number() as f32,
			time.min(motion::TRACE),
		);
		let light = motion::go(&ctx, id.with("light"), f32::from(u8::from(live)), motion::TRACE);

		// The trace from the computer to the open section is live as long as there is a console.
		let painter = ui.painter();
		kit::trace(painter, vec![joint(0.0), computer], board.edge);
		if light > 0.0 {
			kit::trace(
				painter,
				vec![computer + (joint(at) - computer) * light, computer],
				board.gold,
			);
		}
		// The open section goes on into its sheet.
		let edge = place.right();
		let turn = joint(at) + vec2(edge - bus - 8.0, edge - bus - 8.0);
		kit::trace(painter, vec![joint(at), turn, pos2(edge, turn.y)], board.gold);
		let contact = Rect::from_min_max(pos2(edge - 4.0, turn.y - 11.0), pos2(edge, turn.y + 11.0));
		painter.rect_filled(contact, 0.0, board.gold);

		for (i, ((tab, _), name)) in TABS.into_iter().zip(text::TABS).enumerate() {
			let (far, at) = (i as f32 - at, joint(i as f32));
			let row = Rect::from_min_max(pos2(place.left() + 4.0, at.y - 18.0), pos2(bus + 7.0, at.y + 18.0));
			let response = ui.interact(row, Id::unique(("section", name)), Sense::click());
			let chosen = tab == self.tab;
			response.widget_info(|| WidgetInfo::selected(Role::Tab, true, chosen, name));
			if chosen && std::mem::take(&mut self.focus_tab) {
				response.request_focus();
			}
			let bright = motion::lit(&ctx, response.id, chosen || response.hovered());
			let colour = board.silk_dim.lerp_to_gamma(board.silk, bright);
			let left = place.left() + if narrow { 9.0 } else { 14.0 };
			let label = row.with_max_x(bus - 9.0).shrink2(vec2(2.0, 3.0));
			kit::focus_place(&response, label);
			let picture = Rect::from_min_size(pos2(left, at.y - 8.0), vec2(16.0, 16.0));
			glyph(tab).paint(ui.painter(), picture, colour);
			if live && light == 1.0 && far > 0.5 && !response.hovered() {
				// The live trace runs through: a joint in its colour, no ring that breaks it.
				ui.painter().circle_filled(at, 3.5, board.gold);
			} else {
				let over = motion::lit(&ctx, response.id.with("ring"), response.hovered() && !chosen);
				let ring = board.edge.lerp_to_gamma(board.silk, over);
				let gold = (1.0 - far.abs()).max(0.0);
				kit::pad(ui.painter(), at, ring.lerp_to_gamma(board.gold, gold), board.mask);
			}
			if !narrow {
				let rest = Rect::from_min_max(pos2(left + 26.0, row.top()), pos2(bus - 14.0, row.bottom()));
				let font = if chosen {
					look::semibold(17.0)
				} else {
					look::medium(17.0)
				};
				kit::write(ui, rest, Align2::LEFT_CENTER, name, font, colour);
				if let (Tab::Screen, Recording::On(since)) = (tab, self.recording) {
					let time = text::time(Instant::now().saturating_duration_since(since));
					kit::write(ui, rest, Align2::RIGHT_CENTER, &time, look::medium(15.0), board.fault);
				}
			}
			if narrow {
				// Beside the rail, not on the next section.
				let mut tip = Tooltip::for_enabled(&response);
				tip.popup = tip.popup.align(RectAlign::RIGHT);
				tip.show(|ui| ui.label(name));
			}
			if response.clicked() {
				self.open_tab(tab);
			}
		}
		self.foot(ui, narrow, computer, light);
	}

	/// The computer, the console, and what is between them. `light` is how far the light has come to the console.
	fn foot(&self, ui: &mut Ui, narrow: bool, computer: eframe::egui::Pos2, light: f32) {
		let (board, place) = (board(ui), ui.max_rect());
		let console = pos2(computer.x, place.bottom() - 18.0);
		let kind = self.link_kind();
		let part = self.transfers.part();
		let fault = self.problem.as_ref().is_some_and(Problem::is_fault);
		let flow = match (kind, part) {
			(None, _) if fault => Flow::Broken,
			(None, _) => Flow::Open,
			(_, Some(part)) => {
				let part = motion::follow(ui.ctx(), Id::unique("link part"), part);
				Flow::Part(part.min(light))
			}
			_ if light < 1.0 => Flow::Part(light),
			_ => Flow::Live,
		};
		kit::link(ui, [computer, console], flow, board.mask, light);
		let all = Rect::from_min_max(pos2(place.left() + 4.0, computer.y - 10.0), console + vec2(7.0, 10.0));
		let line = self.state_line().to_string();
		let response = ui.interact(all, Id::unique("link"), Sense::hover());
		response.widget_info(|| WidgetInfo::labeled(Role::Image, true, &line));
		if !narrow {
			let label = |y: f32, text: &str, colour: Color32| {
				let row = Rect::from_min_max(pos2(place.left() + 14.0, y - 10.0), pos2(computer.x - 14.0, y + 10.0));
				kit::write(ui, row, Align2::RIGHT_CENTER, text, look::medium(15.0), colour);
			};
			label(computer.y, text::COMPUTER, board.silk_dim);
			label(console.y, text::CONSOLE, board.silk_dim);
			let (between, colour) = match (kind, part) {
				(None, _) if fault => (text::NO_LINK.to_owned(), board.fault),
				(None, _) => (text::NO_LINK.to_owned(), board.silk_dim),
				(Some(kind), Some(part)) => (text::link_part(kind, part), board.silk),
				(Some(kind), None) => (text::link(kind).to_owned(), board.silk),
			};
			label((computer.y + console.y) / 2.0, &between, colour);
		}
		response.on_hover_text(line);
	}
}
