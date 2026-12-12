// Erases the corners of the window outside a rounded rectangle. The blend
// multiplies the frame by one less the alpha, so the alpha is the coverage
// of the corner.

struct Params {
    // The size of the frame and the radius of the corners, in pixels.
    size: vec2<f32>,
    radius: f32,
    pad: f32,
};

@group(0) @binding(0) var<uniform> params: Params;

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    // One triangle that covers the frame.
    let uv = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4<f32>(uv * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0);
}

@fragment
fn fs_main(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let r = params.radius;
    let half = params.size * 0.5;
    // The distance from the rounded rectangle, positive outside it.
    let q = abs(position.xy - half) - (half - vec2<f32>(r));
    let d = length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - r;
    let coverage = clamp(d + 0.5, 0.0, 1.0);
    return vec4<f32>(0.0, 0.0, 0.0, coverage);
}
