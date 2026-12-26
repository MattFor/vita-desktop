//! Fonts, lines and colours: the system's fonts, light or dark like the system, square and without motion.

use eframe::egui::epaint::text::{FontInsert, FontPriority, InsertFontFamily};
use eframe::egui::style::{HandleShape, ScrollStyle};
use eframe::egui::{Color32, Context, CornerRadius, FontData, FontFamily, FontId, Shadow, Stroke, TextStyle, vec2};
use eframe::{CreationContext, wgpu};
use fontique::{Collection, CollectionOptions, GenericFamily, QueryFont, QueryStatus, SourceCache};

use super::Tell;

pub fn apply(ctx: &Context) {
	fonts(ctx);
	ctx.all_styles_mut(|style| {
		style.animation_time = 0.0;
		style.text_styles = [
			(TextStyle::Small, FontId::proportional(11.0)),
			(TextStyle::Body, FontId::proportional(13.0)),
			(TextStyle::Button, FontId::proportional(13.0)),
			(TextStyle::Heading, FontId::proportional(15.0)),
			(TextStyle::Monospace, FontId::monospace(12.0)),
		]
		.into();
		style.spacing.item_spacing = vec2(6.0, 5.0);
		style.spacing.button_padding = vec2(7.0, 3.0);
		style.spacing.slider_width = 90.0;
		style.spacing.scroll = ScrollStyle::solid();
		style.spacing.scroll.bar_width = 10.0;
		style.spacing.scroll.fade.strength = 0.0;
		let visuals = &mut style.visuals;
		visuals.window_shadow = Shadow::NONE;
		visuals.popup_shadow = Shadow::NONE;
		visuals.window_corner_radius = CornerRadius::ZERO;
		visuals.menu_corner_radius = CornerRadius::ZERO;
		visuals.handle_shape = HandleShape::Rect { aspect_ratio: 0.5 };
		// Full contrast, and buttons that look like buttons.
		let (text, line) = if visuals.dark_mode {
			(Color32::from_gray(224), Color32::from_gray(92))
		} else {
			(Color32::from_gray(16), Color32::from_gray(150))
		};
		// egui's own red is hard to read on both.
		visuals.error_fg_color = if visuals.dark_mode {
			Color32::from_rgb(255, 125, 115)
		} else {
			Color32::from_rgb(170, 0, 0)
		};
		visuals.widgets.noninteractive.fg_stroke.color = text;
		visuals.widgets.inactive.fg_stroke.color = text;
		visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, line);
		// The handle of a scroll bar and the line of a slider.
		visuals.widgets.inactive.bg_fill = Color32::from_gray(if visuals.dark_mode { 84 } else { 200 });
		if !visuals.dark_mode {
			visuals.hyperlink_color = Color32::from_rgb(0, 85, 175);
		}
		// The widget with the focus has a dark line, and does not look chosen.
		visuals.widgets.active.weak_bg_fill = visuals.widgets.hovered.weak_bg_fill;
		visuals.widgets.active.bg_stroke = Stroke::new(1.0, text);
		let widgets = &mut visuals.widgets;
		for widget in [
			&mut widgets.noninteractive,
			&mut widgets.inactive,
			&mut widgets.hovered,
			&mut widgets.active,
			&mut widgets.open,
		] {
			widget.corner_radius = CornerRadius::ZERO;
			widget.expansion = 0.0;
		}
	});
}

/// The system's own fonts come first; egui's stay for what they lack.
fn fonts(ctx: &Context) {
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
	let wanted = [
		(
			"system",
			FontFamily::Proportional,
			find(&[GenericFamily::SystemUi, GenericFamily::SansSerif]),
		),
		("system mono", FontFamily::Monospace, find(&[GenericFamily::Monospace])),
	];
	for (name, family, font) in wanted {
		if let Some(font) = font {
			let place = InsertFontFamily {
				family,
				priority: FontPriority::Highest,
			};
			ctx.add_font(FontInsert::new(
				name,
				FontData::from_blob(font.blob.into_raw_parts().0, font.index),
				vec![place],
			));
		}
	}
}

/// Follow the system's choice of light or dark. The window library does it, except on Linux.
#[cfg(not(target_os = "linux"))]
pub fn follow_system(_tell: &Tell) {}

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

/// Follow the desktop's choice of light or dark, as its settings portal tells it. Without a portal it stays dark.
#[cfg(target_os = "linux")]
pub fn follow_system(tell: &Tell) {
	use zbus::blocking::{Connection, Proxy};
	use zbus::zvariant::{OwnedValue, Value};

	use super::Event;

	const SPACE: &str = "org.freedesktop.appearance";
	const KEY: &str = "color-scheme";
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
		let now: OwnedValue = portal.call("Read", &(SPACE, KEY))?;
		if let Some(theme) = scheme(&now) {
			tell.send(Event::Theme(theme));
		}
		for change in changes {
			let body = change.body();
			let (space, key, value): (&str, &str, Value<'_>) = body.deserialize()?;
			if (space, key) == (SPACE, KEY)
				&& let Some(theme) = scheme(&value)
				&& !tell.send(Event::Theme(theme))
			{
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

#[cfg(all(test, target_os = "linux"))]
mod tests {
	use eframe::egui::Theme;
	use zbus::zvariant::Value;

	use super::scheme;

	#[test]
	fn no_preference_is_light() {
		let themes = [Theme::Light, Theme::Dark, Theme::Light];
		for (value, theme) in (0_u32..).zip(themes) {
			assert_eq!(scheme(&Value::U32(value)), Some(theme));
			assert_eq!(scheme(&Value::Value(Box::new(Value::U32(value)))), Some(theme));
		}
		assert_eq!(scheme(&Value::Bool(true)), None);
	}
}
