//! Colours, fonts and lines: a circuit board in petrol or white, with gold for what is live or chosen.

use std::collections::BTreeMap;
use std::sync::Arc;

use eframe::egui::style::{HandleShape, ScrollStyle, Selection};
use eframe::egui::{
	Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Shadow, Stroke, Style, TextStyle,
	Ui, Visuals, vec2,
};
use eframe::{CreationContext, wgpu};
use fontique::{Collection, CollectionOptions, GenericFamily, QueryFont, QueryStatus, SourceCache};

use super::Tell;

/// The colours of one theme.
pub struct Board {
	/// The window.
	pub mask: Color32,
	/// Content: lists, text fields, what is around the picture.
	pub deep: Color32,
	/// Buttons, and what the pointer is on.
	pub raised: Color32,
	/// Lines that only divide.
	pub line: Color32,
	/// Outlines of controls, and traces that are not live.
	pub edge: Color32,
	/// Text.
	pub silk: Color32,
	/// Second text.
	pub silk_dim: Color32,
	/// Live or chosen, and nothing else.
	pub gold: Color32,
	/// Text on gold.
	pub on_gold: Color32,
	/// Errors, a broken trace, deleting.
	pub fault: Color32,
}

pub const DARK: Board = Board {
	mask: Color32::from_rgb(0x0F, 0x2A, 0x2E),
	deep: Color32::from_rgb(0x0A, 0x1E, 0x21),
	raised: Color32::from_rgb(0x17, 0x39, 0x3E),
	line: Color32::from_rgb(0x2B, 0x55, 0x5B),
	edge: Color32::from_rgb(0x4C, 0x86, 0x8D),
	silk: Color32::from_rgb(0xE8, 0xEF, 0xEA),
	silk_dim: Color32::from_rgb(0x9D, 0xB6, 0xB4),
	gold: Color32::from_rgb(0xE2, 0xB2, 0x53),
	on_gold: Color32::from_rgb(0x1B, 0x15, 0x03),
	fault: Color32::from_rgb(0xFF, 0x8A, 0x73),
};

pub const LIGHT: Board = Board {
	mask: Color32::from_rgb(0xEE, 0xF1, 0xEF),
	deep: Color32::from_rgb(0xFF, 0xFF, 0xFF),
	raised: Color32::from_rgb(0xDD, 0xE4, 0xE1),
	line: Color32::from_rgb(0xB4, 0xC2, 0xBE),
	edge: Color32::from_rgb(0x64, 0x7E, 0x7B),
	silk: Color32::from_rgb(0x10, 0x29, 0x2C),
	silk_dim: Color32::from_rgb(0x4A, 0x64, 0x66),
	gold: Color32::from_rgb(0x83, 0x59, 0x00),
	on_gold: Color32::from_rgb(0xFF, 0xFF, 0xFF),
	fault: Color32::from_rgb(0xA8, 0x20, 0x0D),
};

/// The colours of the theme that shows.
pub fn board(ui: &Ui) -> &'static Board {
	of(ui.visuals())
}

pub fn of(visuals: &Visuals) -> &'static Board {
	if visuals.dark_mode { &DARK } else { &LIGHT }
}

/// How much is left of a control that is off.
const OFF: f32 = 0.7;

const MEDIUM: &str = "Barlow Semi Condensed Medium";
const SEMIBOLD: &str = "Barlow Semi Condensed SemiBold";

/// Navigation and buttons.
pub fn medium(size: f32) -> FontId {
	FontId::new(size, FontFamily::Name(MEDIUM.into()))
}

/// Headings.
pub fn semibold(size: f32) -> FontId {
	FontId::new(size, FontFamily::Name(SEMIBOLD.into()))
}

pub fn apply(ctx: &Context) {
	ctx.set_fonts(fonts());
	ctx.all_styles_mut(style);
}

fn style(style: &mut Style) {
	style.animation_time = 0.0;
	style.text_styles = [
		(TextStyle::Small, FontId::proportional(13.0)),
		(TextStyle::Body, FontId::proportional(14.0)),
		(TextStyle::Button, medium(15.0)),
		(TextStyle::Heading, semibold(17.0)),
		(TextStyle::Monospace, FontId::monospace(13.0)),
	]
	.into();
	let spacing = &mut style.spacing;
	spacing.item_spacing = vec2(8.0, 6.0);
	spacing.button_padding = vec2(10.0, 4.0);
	spacing.interact_size.y = 28.0;
	spacing.slider_width = 96.0;
	spacing.scroll = ScrollStyle::solid();
	spacing.scroll.bar_width = 8.0;
	spacing.scroll.fade.strength = 0.0;

	let board = of(&style.visuals);
	let visuals = &mut style.visuals;
	visuals.window_shadow = Shadow::NONE;
	visuals.popup_shadow = Shadow::NONE;
	visuals.window_corner_radius = CornerRadius::ZERO;
	visuals.menu_corner_radius = CornerRadius::ZERO;
	visuals.window_fill = board.deep;
	visuals.window_stroke = Stroke::new(1.0, board.edge);
	visuals.panel_fill = board.mask;
	visuals.faint_bg_color = board.raised;
	visuals.extreme_bg_color = board.deep;
	visuals.weak_text_color = Some(board.silk_dim);
	visuals.hyperlink_color = board.silk;
	visuals.error_fg_color = board.fault;
	visuals.warn_fg_color = board.fault;
	visuals.selection = Selection {
		bg_fill: board.gold,
		stroke: Stroke::new(1.0, board.on_gold),
	};
	visuals.text_cursor.stroke = Stroke::new(2.0, board.gold);
	visuals.handle_shape = HandleShape::Circle;
	visuals.disabled_alpha = OFF;
	let widgets = &mut visuals.widgets;
	for (widget, fill, outline) in [
		(&mut widgets.noninteractive, Color32::TRANSPARENT, board.line),
		(&mut widgets.inactive, board.raised, board.edge),
		(&mut widgets.hovered, board.line, board.silk),
		(&mut widgets.active, board.line, board.silk),
		(&mut widgets.open, board.line, board.silk),
	] {
		widget.weak_bg_fill = fill;
		// The handle of a scroll bar and the line of a slider.
		widget.bg_fill = outline;
		widget.bg_stroke = Stroke::new(1.0, outline);
		widget.fg_stroke = Stroke::new(1.0, board.silk);
		widget.corner_radius = CornerRadius::ZERO;
		widget.expansion = 0.0;
	}
}

/// The system's own fonts, then egui's for what they lack. Names and headings have a font that comes with the app, and
/// fall back to the same ones.
pub fn fonts() -> FontDefinitions {
	let mut collection = Collection::new(CollectionOptions {
		shared: false,
		system_fonts: true,
	});
	let mut cache = SourceCache::default();
	let mut find = |families: &[GenericFamily]| {
		let mut found = None::<QueryFont>;
		let mut query = collection.query(&mut cache);
		query.set_families(families.iter().copied());
		query.matches_with(|font| {
			found = Some(font.clone());
			QueryStatus::Stop
		});
		found
	};
	let mut fonts = FontDefinitions::default();
	let system = [
		(
			"system",
			FontFamily::Proportional,
			find(&[GenericFamily::SystemUi, GenericFamily::SansSerif]),
		),
		("system mono", FontFamily::Monospace, find(&[GenericFamily::Monospace])),
	];
	for (name, family, font) in system {
		if let Some(font) = font {
			let data = FontData::from_blob(font.blob.into_raw_parts().0, font.index);
			fonts.font_data.insert(name.to_owned(), Arc::new(data));
			fonts.families.entry(family).or_default().insert(0, name.to_owned());
		}
	}
	let text = fonts
		.families
		.get(&FontFamily::Proportional)
		.cloned()
		.unwrap_or_default();
	let own: BTreeMap<&str, &'static [u8]> = [
		(
			MEDIUM,
			include_bytes!("../../packaging/fonts/BarlowSemiCondensed-Medium.ttf").as_slice(),
		),
		(
			SEMIBOLD,
			include_bytes!("../../packaging/fonts/BarlowSemiCondensed-SemiBold.ttf").as_slice(),
		),
	]
	.into();
	for (name, data) in own {
		fonts
			.font_data
			.insert(name.to_owned(), Arc::new(FontData::from_static(data)));
		let chain = [name.to_owned()].into_iter().chain(text.iter().cloned()).collect();
		fonts.families.insert(FontFamily::Name(name.into()), chain);
	}
	fonts
}

/// Follow the system's choice of light or dark. The window library does it, except on Linux.
#[cfg(not(target_os = "linux"))]
pub fn follow_system(_tell: &Tell, _theme: bool) {}

/// Light or dark, as the settings portal says it. 0 is no preference, which desktops show as light.
#[cfg(target_os = "linux")]
fn scheme(value: &zbus::zvariant::Value<'_>) -> Option<eframe::egui::Theme> {
	use eframe::egui::Theme;
	use zbus::zvariant::Value;

	match value {
		// Older portals wrap the value twice.
		Value::Value(inner) => scheme(inner),
		Value::U32(1) => Some(Theme::Dark),
		Value::U32(_) => Some(Theme::Light),
		_ => None,
	}
}

/// Whether the desktop asks for less motion: the portal says it with a number, and GNOME with a switch for animations.
#[cfg(target_os = "linux")]
fn calm(value: &zbus::zvariant::Value<'_>) -> Option<bool> {
	use zbus::zvariant::Value;

	match value {
		Value::Value(inner) => calm(inner),
		Value::U32(reduced) => Some(*reduced == 1),
		Value::Bool(animations) => Some(!animations),
		_ => None,
	}
}

/// Follow the desktop's choice of less motion and, if `theme`, of light or dark, as its settings portal tells it. Without
/// a portal it stays dark.
#[cfg(target_os = "linux")]
pub fn follow_system(tell: &Tell, theme: bool) {
	use zbus::blocking::{Connection, Proxy};
	use zbus::zvariant::{OwnedValue, Value};

	use super::Event;

	const SCHEME: (&str, &str) = ("org.freedesktop.appearance", "color-scheme");
	const CALM: [(&str, &str); 2] = [
		("org.freedesktop.appearance", "reduced-motion"),
		("org.gnome.desktop.interface", "enable-animations"),
	];
	let tell = tell.clone();
	let follow = move || -> zbus::Result<()> {
		let bus = Connection::session()?;
		let portal = Proxy::new(
			&bus,
			"org.freedesktop.portal.Desktop",
			"/org/freedesktop/portal/desktop",
			"org.freedesktop.portal.Settings",
		)?;
		let changes = portal.receive_signal("SettingChanged")?;
		let mut asks = [false; 2];
		let mut follow = |setting: (&str, &str), value: &Value<'_>| {
			if theme
				&& setting == SCHEME
				&& let Some(theme) = scheme(value)
			{
				return tell.send(Event::Theme(theme));
			}
			let at = CALM.iter().position(|calm| *calm == setting);
			match at.zip(calm(value)) {
				Some((at, calm)) if asks[at] != calm => {
					asks[at] = calm;
					tell.send(Event::Calm(asks.contains(&true)))
				}
				_ => true,
			}
		};
		for setting in [SCHEME].into_iter().chain(CALM) {
			// Not every desktop has them all.
			if let Ok(value) = portal.call::<_, _, OwnedValue>("Read", &setting) {
				follow(setting, &value);
			}
		}
		for change in changes {
			let body = change.body();
			let (space, key, value): (&str, &str, Value<'_>) = body.deserialize()?;
			if !follow((space, key), &value) {
				break;
			}
		}
		Ok(())
	};
	std::thread::spawn(follow);
}

/// Mailbox shows the newest picture without tearing and without a queue. egui does not ask whether the screen offers it,
/// so a second look at the window is needed. OpenGL allows only one, and Metal has no Mailbox.
pub fn present_mode(cc: &CreationContext<'_>) -> Option<wgpu::PresentMode> {
	let render = cc.wgpu_render_state.as_ref()?;
	if !matches!(
		render.adapter.get_info().backend,
		wgpu::Backend::Vulkan | wgpu::Backend::Dx12
	) {
		return None;
	}
	let surface = render.instance.create_surface(cc.winit_window()?.clone()).ok()?;
	let offered = surface.get_capabilities(&render.adapter).present_modes;
	offered
		.contains(&wgpu::PresentMode::Mailbox)
		.then_some(wgpu::PresentMode::Mailbox)
}

#[cfg(test)]
mod tests {
	use eframe::egui::{Color32, Rgba};

	use super::{DARK, LIGHT, OFF};

	fn contrast(a: Color32, b: Color32) -> f32 {
		let light = |c| {
			let c = Rgba::from(c);
			0.2126 * c.r() + 0.7152 * c.g() + 0.0722 * c.b() + 0.05
		};
		let (a, b) = (light(a), light(b));
		a.max(b) / a.min(b)
	}

	#[test]
	fn every_colour_can_be_read() {
		for (theme, b) in [("dark", DARK), ("light", LIGHT)] {
			let check = |what: &str, colour: Color32, on: Color32, least: f32| {
				let contrast = contrast(colour, on);
				assert!(contrast >= least, "{theme} {what}: {contrast:.2}, not {least}");
			};
			for (name, ground) in [("mask", b.mask), ("deep", b.deep), ("raised", b.raised)] {
				check(&format!("silk on {name}"), b.silk, ground, 4.5);
				check(&format!("silk_dim on {name}"), b.silk_dim, ground, 4.5);
				check(&format!("gold on {name}"), b.gold, ground, 4.5);
				check(&format!("fault on {name}"), b.fault, ground, 4.5);
				let off = |i: usize| (f32::from(b.silk[i]) * OFF + f32::from(ground[i]) * (1.0 - OFF)) as u8;
				check(
					&format!("off on {name}"),
					Color32::from_rgb(off(0), off(1), off(2)),
					ground,
					4.5,
				);
			}
			check("on_gold", b.on_gold, b.gold, 4.5);
			// What the pointer is on.
			check("silk on line", b.silk, b.line, 4.5);
			check("edge on mask", b.edge, b.mask, 3.0);
			check("edge on deep", b.edge, b.deep, 3.0);
		}
	}

	#[cfg(target_os = "linux")]
	#[test]
	fn no_preference_is_light() {
		use eframe::egui::Theme;
		use zbus::zvariant::Value;

		use super::scheme;

		let themes = [Theme::Light, Theme::Dark, Theme::Light];
		for (value, theme) in (0_u32..).zip(themes) {
			assert_eq!(scheme(&Value::U32(value)), Some(theme));
			assert_eq!(scheme(&Value::Value(Box::new(Value::U32(value)))), Some(theme));
		}
		assert_eq!(scheme(&Value::Bool(true)), None);
	}

	#[cfg(target_os = "linux")]
	#[test]
	fn the_desktop_can_ask_for_less_motion() {
		use zbus::zvariant::Value;

		use super::calm;

		for (value, asks) in [
			(Value::U32(0), Some(false)),
			(Value::U32(1), Some(true)),
			(Value::Bool(true), Some(false)),
			(Value::Bool(false), Some(true)),
			(Value::Value(Box::new(Value::U32(1))), Some(true)),
			(Value::from("reduce"), None),
		] {
			assert_eq!(calm(&value), asks, "{value:?}");
		}
	}
}
