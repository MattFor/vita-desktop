//! Draws the newest frame inside egui's pass.

use std::sync::Arc;

use eframe::egui::{PaintCallbackInfo, Rect, Vec2, pos2, vec2};
use eframe::egui_wgpu::{CallbackResources, CallbackTrait, ScreenDescriptor};
use eframe::wgpu;

use super::{Latest, chroma_step};
use crate::frame::{Frame, Layout};

/// The largest rectangle of the picture's shape inside `space`, in its middle and on whole pixels.
pub fn letterbox(space: Rect, picture: (u32, u32), pixels_per_point: f32) -> Rect {
	let picture = vec2(picture.0.max(1) as f32, picture.1.max(1) as f32);
	let scale = (space.width() / picture.x).min(space.height() / picture.y).max(0.0);
	let whole = |v: f32| (v * pixels_per_point).round() / pixels_per_point;
	let size = Vec2::new(whole(picture.x * scale), whole(picture.y * scale)).min(space.size());
	let corner = space.center() - size / 2.0;
	Rect::from_min_size(pos2(whole(corner.x), whole(corner.y)), size).intersect(space)
}

/// The pipeline and the textures. One for the window, kept in egui's renderer.
pub struct Painter {
	pipeline: wgpu::RenderPipeline,
	sampler: wgpu::Sampler,
	picture: Option<Picture>,
	/// The number of the frame in the textures.
	seen: u64,
}

struct Picture {
	shape: (u32, u32, Layout),
	luma: wgpu::Texture,
	chroma: wgpu::Texture,
	group: wgpu::BindGroup,
}

impl Painter {
	/// For a target of this format.
	pub fn new(device: &wgpu::Device, target: wgpu::TextureFormat) -> Self {
		let shader = device.create_shader_module(wgpu::include_wgsl!("shader.wgsl"));
		let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
			label: Some("picture"),
			layout: None,
			vertex: wgpu::VertexState {
				module: &shader,
				entry_point: Some("corner"),
				compilation_options: Default::default(),
				buffers: &[],
			},
			fragment: Some(wgpu::FragmentState {
				module: &shader,
				entry_point: Some(if target.is_srgb() { "srgb" } else { "plain" }),
				compilation_options: Default::default(),
				targets: &[Some(target.into())],
			}),
			primitive: Default::default(),
			depth_stencil: None,
			multisample: Default::default(),
			multiview_mask: None,
			cache: None,
		});
		let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
			mag_filter: wgpu::FilterMode::Linear,
			min_filter: wgpu::FilterMode::Linear,
			..Default::default()
		});
		Self {
			pipeline,
			sampler,
			picture: None,
			seen: 0,
		}
	}

	/// Put the frame into the textures.
	pub fn load(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, frame: &Frame) {
		let shape = (frame.width, frame.height, frame.layout);
		if self.picture.as_ref().is_none_or(|p| p.shape != shape) {
			self.picture = Some(self.textures(device, shape));
		}
		let Some(picture) = &self.picture else { return };
		let (luma, chroma) = frame.data.split_at(frame.width as usize * frame.height as usize);
		for (texture, data) in [(&picture.luma, luma), (&picture.chroma, chroma)] {
			let rows = wgpu::TexelCopyBufferLayout {
				offset: 0,
				// Half as many samples of two bytes give the same length.
				bytes_per_row: Some(frame.width),
				rows_per_image: None,
			};
			queue.write_texture(texture.as_image_copy(), data, rows, texture.size());
		}
	}

	fn textures(&self, device: &wgpu::Device, shape: (u32, u32, Layout)) -> Picture {
		let (width, height, layout) = shape;
		let texture = |label, width, height, format| {
			device.create_texture(&wgpu::TextureDescriptor {
				label: Some(label),
				size: wgpu::Extent3d {
					width,
					height,
					depth_or_array_layers: 1,
				},
				mip_level_count: 1,
				sample_count: 1,
				dimension: wgpu::TextureDimension::D2,
				format,
				usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
				view_formats: &[],
			})
		};
		let luma = texture("luma", width, height, wgpu::TextureFormat::R8Unorm);
		let rows = height / chroma_step(layout);
		let chroma = texture("chroma", width / 2, rows, wgpu::TextureFormat::Rg8Unorm);
		let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
			label: Some("picture"),
			layout: &self.pipeline.get_bind_group_layout(0),
			entries: &[
				wgpu::BindGroupEntry {
					binding: 0,
					resource: wgpu::BindingResource::TextureView(&luma.create_view(&Default::default())),
				},
				wgpu::BindGroupEntry {
					binding: 1,
					resource: wgpu::BindingResource::TextureView(&chroma.create_view(&Default::default())),
				},
				wgpu::BindGroupEntry {
					binding: 2,
					resource: wgpu::BindingResource::Sampler(&self.sampler),
				},
			],
		});
		Picture {
			shape,
			luma,
			chroma,
			group,
		}
	}

	/// Draw what was loaded over the viewport of `pass`.
	pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
		if let Some(picture) = &self.picture {
			pass.set_pipeline(&self.pipeline);
			pass.set_bind_group(0, &picture.group, &[]);
			pass.draw(0..3, 0..1);
		}
	}
}

/// Draws the newest frame at the moment egui paints, not the one from when the window was laid out.
pub struct Paint(pub Arc<Latest>);

impl CallbackTrait for Paint {
	fn prepare(
		&self,
		device: &wgpu::Device,
		queue: &wgpu::Queue,
		_screen: &ScreenDescriptor,
		_encoder: &mut wgpu::CommandEncoder,
		resources: &mut CallbackResources,
	) -> Vec<wgpu::CommandBuffer> {
		if let Some(painter) = resources.get_mut::<Painter>() {
			painter.seen = self.0.newer(painter.seen, |frame| painter.load(device, queue, frame));
		}
		Vec::new()
	}

	fn paint(&self, _info: PaintCallbackInfo, pass: &mut wgpu::RenderPass<'static>, resources: &CallbackResources) {
		if let Some(painter) = resources.get::<Painter>() {
			painter.draw(pass);
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::capture::Size;
	use crate::video::{synthetic, to_rgb};

	#[test]
	fn the_picture_keeps_its_shape() {
		let space = Rect::from_min_size(pos2(10.0, 20.0), vec2(1000.0, 1000.0));
		let wide = letterbox(space, (960, 544), 1.0);
		assert_eq!((wide.width(), wide.height()), (1000.0, 567.0));
		// 433 pixels are left: 217 above and 216 below.
		assert_eq!((wide.left(), wide.top()), (10.0, 237.0));
		let high = letterbox(
			Rect::from_min_size(pos2(0.0, 0.0), vec2(3000.0, 544.0)),
			(960, 544),
			2.0,
		);
		assert_eq!((high.width(), high.height(), high.left()), (960.0, 544.0, 1020.0));
		assert!(letterbox(Rect::from_min_size(pos2(0.0, 0.0), Vec2::ZERO), (960, 544), 1.0).area() == 0.0);
	}

	/// Any graphics card or software renderer; the test ends early on a machine without one.
	fn device() -> Option<(wgpu::Device, wgpu::Queue)> {
		let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
		let adapter = futures_lite::future::block_on(instance.request_adapter(&Default::default())).ok()?;
		futures_lite::future::block_on(adapter.request_device(&Default::default())).ok()
	}

	/// Draw `frame` on a target of its own size and read it back.
	fn render(device: &wgpu::Device, queue: &wgpu::Queue, frame: &Frame, format: wgpu::TextureFormat) -> Vec<u8> {
		let mut painter = Painter::new(device, format);
		painter.load(device, queue, frame);
		let target = device.create_texture(&wgpu::TextureDescriptor {
			label: None,
			size: wgpu::Extent3d {
				width: frame.width,
				height: frame.height,
				depth_or_array_layers: 1,
			},
			mip_level_count: 1,
			sample_count: 1,
			dimension: wgpu::TextureDimension::D2,
			format,
			usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
			view_formats: &[],
		});
		let row = (frame.width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
		let buffer = device.create_buffer(&wgpu::BufferDescriptor {
			label: None,
			size: u64::from(row * frame.height),
			usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
			mapped_at_creation: false,
		});
		let mut encoder = device.create_command_encoder(&Default::default());
		{
			let view = target.create_view(&Default::default());
			let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
				color_attachments: &[Some(wgpu::RenderPassColorAttachment {
					view: &view,
					depth_slice: None,
					resolve_target: None,
					ops: wgpu::Operations {
						load: wgpu::LoadOp::Clear(wgpu::Color::GREEN),
						store: wgpu::StoreOp::Store,
					},
				})],
				..Default::default()
			});
			painter.draw(&mut pass);
		}
		let rows = wgpu::TexelCopyBufferLayout {
			offset: 0,
			bytes_per_row: Some(row),
			rows_per_image: None,
		};
		let to = wgpu::TexelCopyBufferInfo {
			buffer: &buffer,
			layout: rows,
		};
		encoder.copy_texture_to_buffer(target.as_image_copy(), to, target.size());
		queue.submit([encoder.finish()]);
		buffer
			.slice(..)
			.map_async(wgpu::MapMode::Read, |result| result.expect("the picture can be read"));
		device
			.poll(wgpu::PollType::wait_indefinitely())
			.expect("the picture is drawn");
		let pixels = buffer.slice(..).get_mapped_range().expect("the picture is mapped");
		let rows = pixels.chunks(row as usize).map(|row| &row[..frame.width as usize * 4]);
		rows.flat_map(|row| row.chunks(4))
			.flat_map(|p| [p[0], p[1], p[2]])
			.collect()
	}

	#[test]
	fn the_shader_gives_the_colours_of_the_reference() {
		let Some((device, queue)) = device() else {
			eprintln!("skipped: no graphics adapter");
			return;
		};
		let mut frame = Frame {
			width: 0,
			height: 0,
			layout: Layout::Nv12,
			data: Vec::new(),
			at: std::time::Instant::now(),
		};
		for size in [Size::Light, Size::Full, Size::Small] {
			synthetic::draw(&mut frame, size, 1234);
			// Noise in every byte, where a wrong place or weight shows at once.
			let mut seed = 1_u32;
			for byte in frame.data.iter_mut().skip(7).step_by(3) {
				seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
				*byte = (seed >> 16) as u8;
			}
			let want = to_rgb(&frame);
			for format in [wgpu::TextureFormat::Rgba8Unorm, wgpu::TextureFormat::Rgba8UnormSrgb] {
				let got = render(&device, &queue, &frame, format);
				let worst = want.iter().zip(&got).map(|(a, b)| a.abs_diff(*b)).max();
				assert!(
					want.len() == got.len() && worst <= Some(3),
					"{size:?} {format:?}: off by {worst:?}"
				);
			}
		}
	}
}
