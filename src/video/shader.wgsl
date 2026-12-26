// The console's picture: BT.601, full range, in one texture of Y and a smaller one of U and V.

@group(0) @binding(0) var luma: texture_2d<f32>;
@group(0) @binding(1) var chroma: texture_2d<f32>;
@group(0) @binding(2) var smooth_edges: sampler;

struct Corner {
	@builtin(position) place: vec4f,
	@location(0) at: vec2f,
}

// One triangle over the whole viewport, which is the rectangle of the picture.
@vertex
fn corner(@builtin(vertex_index) index: u32) -> Corner {
	let at = vec2f(f32((index << 1u) & 2u), f32(index & 2u));
	return Corner(vec4f(at.x * 2.0 - 1.0, 1.0 - at.y * 2.0, 0.0, 1.0), at);
}

fn colour(at: vec2f) -> vec3f {
	// The rows of colour may be a half or a quarter of the rows of Y: the sampler does not care.
	let y = textureSampleLevel(luma, smooth_edges, at, 0.0).r;
	let uv = textureSampleLevel(chroma, smooth_edges, at, 0.0).rg - 128.0 / 255.0;
	return clamp(vec3f(
		y + 1.402 * uv.y,
		y - 0.344136 * uv.x - 0.714136 * uv.y,
		y + 1.772 * uv.x,
	), vec3f(0.0), vec3f(1.0));
}

// For a target that stores what it gets.
@fragment
fn plain(corner: Corner) -> @location(0) vec4f {
	return vec4f(colour(corner.at), 1.0);
}

// For an sRGB target, which encodes what it gets: hand it linear light, so that the encoding gives the same bytes.
@fragment
fn srgb(corner: Corner) -> @location(0) vec4f {
	let c = colour(corner.at);
	let linear = select(pow((c + 0.055) / 1.055, vec3f(2.4)), c / 12.92, c <= vec3f(0.04045));
	return vec4f(linear, 1.0);
}
