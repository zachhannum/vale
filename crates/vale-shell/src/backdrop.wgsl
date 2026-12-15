// The glass of the cards of the iPad layout. The frame drawn so far is
// copied to a texture at half the size, and two passes give it a light
// blur. Each card draws the blurred copy through its glass, and clear glass
// draws a sharp copy at the full size.
//
// A veil copies one region of the frame at half the size, and blurs it more
// toward the top of the region. Then it draws the blurred region, and fades
// it toward the glass below the content.

struct Globals {
    // The left and the top of the canvas on the screen, then its width and
    // its height, in pixels.
    canvas: vec4<f32>,
    // The width and the height of the copy in pixels, then the direction of
    // the blur pass.
    copy: vec4<f32>,
    // The standard deviation of the blur in pixels, then the floor and the
    // range of the band of grey of the glass.
    blur: vec4<f32>,
    // For a veil: the place in the small copy of the frame of the top left
    // pixel of its textures, then the size of the small copy.
    region: vec4<f32>,
    // For a veil: the top and the bottom of the band where the blur fades
    // out in its textures, then the standard deviation of the blur above
    // that band, in pixels.
    band: vec4<f32>,
    // For a veil: the left, the top, the right, and the bottom of the region
    // in its textures. The blur reads no pixel outside it.
    limit: vec4<f32>,
}

@group(0) @binding(0) var<uniform> g: Globals;
@group(0) @binding(1) var source: texture_2d<f32>;
@group(0) @binding(2) var bilinear: sampler;
// The sharp copy of the frame.
@group(0) @binding(3) var sharp: texture_2d<f32>;

// The largest distance of a blur tap from the center, in pixels.
const MAX_REACH: i32 = 48;

// One triangle that covers the viewport.
fn corner(i: u32) -> vec4<f32> {
    let x = f32(i32(i & 1u) * 4 - 1);
    let y = f32(i32(i >> 1u) * 4 - 1);
    return vec4<f32>(x, y, 0.0, 1.0);
}

@vertex
fn vs_full(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    return corner(i);
}

fn gauss(x: f32, sigma: f32) -> f32 {
    return exp(-0.5 * x * x / (sigma * sigma));
}

// One direction of the Gaussian blur. One tap between two pixels reads both
// of them.
@fragment
fn fs_blur(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let sigma = max(g.blur.x, 0.01);
    let reach = min(i32(ceil(sigma * 2.5)), MAX_REACH);
    let uv = frag.xy / g.copy.xy;
    let tap = g.copy.zw / g.copy.xy;
    var sum = textureSampleLevel(source, bilinear, uv, 0.0);
    var total = 1.0;
    for (var i = 1; i <= reach; i += 2) {
        let near = gauss(f32(i), sigma);
        let far = gauss(f32(i + 1), sigma);
        let weight = near + far;
        let offset = (f32(i) * near + f32(i + 1) * far) / weight * tap;
        sum += textureSampleLevel(source, bilinear, uv + offset, 0.0) * weight;
        sum += textureSampleLevel(source, bilinear, uv - offset, 0.0) * weight;
        total += 2.0 * weight;
    }
    return sum / total;
}

// The standard deviation of the blur of a veil at the row `y`: all of it
// above the band, and none at the bottom of the band.
fn band_sigma(y: f32) -> f32 {
    let s = clamp((g.band.y - y) / max(g.band.y - g.band.x, 1.0), 0.0, 1.0);
    return smoothstep(0.0, 1.0, s) * g.band.z;
}

// One direction of the blur of a veil. The strength of the blur changes
// from row to row, and the taps stay inside the region.
@fragment
fn fs_region_blur(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let sigma = band_sigma(frag.y);
    let low = (g.limit.xy + 0.5) / g.copy.xy;
    let high = (g.limit.zw - 0.5) / g.copy.xy;
    let uv = frag.xy / g.copy.xy;
    var sum = textureSampleLevel(source, bilinear, clamp(uv, low, high), 0.0);
    if sigma < 0.3 {
        return sum;
    }
    let reach = min(i32(ceil(sigma * 2.5)), MAX_REACH);
    let tap = g.copy.zw / g.copy.xy;
    var total = 1.0;
    for (var i = 1; i <= reach; i += 2) {
        let near = gauss(f32(i), sigma);
        let far = gauss(f32(i + 1), sigma);
        let weight = near + far;
        let offset = (f32(i) * near + f32(i + 1) * far) / weight * tap;
        sum += textureSampleLevel(source, bilinear, clamp(uv + offset, low, high), 0.0) * weight;
        sum += textureSampleLevel(source, bilinear, clamp(uv - offset, low, high), 0.0) * weight;
        total += 2.0 * weight;
    }
    return sum / total;
}

// The copy of the region of a veil, at half the size of the frame.
@fragment
fn fs_region_copy(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let uv = (frag.xy + g.region.xy) / g.region.zw;
    return textureSampleLevel(source, bilinear, uv, 0.0);
}

// A copy of the frame at the size of the copy. At half the size, each
// sample falls between four pixels and gives their mean.
@fragment
fn fs_copy(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    return textureSampleLevel(source, bilinear, frag.xy / g.copy.xy, 0.0);
}

struct CardVertex {
    @builtin(position) position: vec4<f32>,
    // The center of the card, then half of its width and height, in pixels.
    @location(0) @interpolate(flat) rect: vec4<f32>,
    // The corner radii in pixels: top left, top right, bottom left, bottom right.
    @location(1) @interpolate(flat) radii: vec4<f32>,
    // The pixels per point, the radius of the curve of the rim in pixels,
    // and 1 for clear glass or 0 for the glass of a card.
    @location(2) @interpolate(flat) glass: vec4<f32>,
    // A capsule that joins the card with a smooth outline, such as the
    // handle of the dock: its center, then half of its width and height,
    // in pixels. A width of 0: no capsule.
    @location(3) @interpolate(flat) blob: vec4<f32>,
}

// egui sets the viewport to the card, so the triangle covers the card.
@vertex
fn vs_card(
    @builtin(vertex_index) i: u32,
    @location(0) rect: vec4<f32>,
    @location(1) radii: vec4<f32>,
    @location(2) glass: vec4<f32>,
    @location(3) blob: vec4<f32>,
) -> CardVertex {
    return CardVertex(corner(i), rect, radii, glass, blob);
}

// The glass follows the shader of the liquidglass library by Yassine
// Bouane (MIT). Its lengths in pixels are for a screen with 3 pixels per
// point, so `unit` scales them. The settings are the settings of the
// library, but the curve of the rim has the radius of the corners of the
// card, so that the rim has no seams.
const REFRACTION: f32 = 1.42;
const CHROMA: f32 = 0.05;
const EDGE_HIGHLIGHT: f32 = 0.05;
const FRESNEL: f32 = 1.0;
const DISTORTION: f32 = 0.05;
const INDEX: f32 = 1.5;

// The signed distance of `p` from the edge of a rounded rectangle, with
// `p` relative to the center.
fn rounded(p: vec2<f32>, half: vec2<f32>, radii: vec4<f32>) -> f32 {
    let side = mix(radii.xz, radii.yw, vec2<f32>(step(0.0, p.x)));
    let radius = min(mix(side.x, side.y, step(0.0, p.y)), min(half.x, half.y));
    let q = abs(p) - half + radius;
    return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - radius;
}

// The height of the rim at the distance `d` inside the edge: a quarter
// circle of the radius `z`.
fn bevel(d: f32, z: f32) -> f32 {
    if d <= 0.0 {
        return 0.0;
    }
    if d >= z {
        return z;
    }
    return sqrt(d * (2.0 * z - d));
}

// The distance from the joined outline of a card and a capsule. `q` is the
// place relative to the card, and `b` the place relative to the capsule of
// half the size `blob`. The two shapes join over the distance `k`.
fn shape(q: vec2<f32>, half: vec2<f32>, radii: vec4<f32>, b: vec2<f32>, blob: vec2<f32>, k: f32) -> f32 {
    let card = rounded(q, half, radii);
    if blob.x <= 0.0 {
        return card;
    }
    let capsule = rounded(b, blob, vec4<f32>(min(blob.x, blob.y)));
    let h = clamp(0.5 + 0.5 * (capsule - card) / k, 0.0, 1.0);
    return mix(capsule, card, h) - k * h * (1.0 - h);
}

// The distance in points over which a card and its capsule join.
const JOIN: f32 = 10.0;

fn hash(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453);
}

// The color of the canvas at `at`: the sharp copy for clear glass, and the
// blurred copy for the glass of a card.
fn canvas(at: vec2<f32>, clear: f32) -> vec3<f32> {
    if clear > 0.5 {
        return textureSampleLevel(sharp, bilinear, at, 0.0).rgb;
    }
    return textureSampleLevel(source, bilinear, at, 0.0).rgb;
}

// The canvas below a card of glass. The card is a slab of glass whose rim
// is curved, and light refracts at its top and bottom surfaces. `place` is
// the place relative to the center, `card` is half the size of the card, and
// `pixels` is the pixels per point, `z` is the radius of the curve of the
// rim in pixels, and `blob` is the capsule that joins the card. Clear glass,
// for a small control such as the knob of a slider, keeps the colors of the
// canvas, has no blur, and has a brighter rim.
fn glass(pos: vec2<f32>, place: vec2<f32>, card: vec2<f32>, radii: vec4<f32>, pixels: f32, z: f32, blob: vec4<f32>, clear: f32) -> vec3<f32> {
    let unit = pixels / 3.0;
    // A side at the edge of the screen has no rim: the glass goes on past
    // the screen.
    let low = pos - place - card <= g.canvas.xy + 1.0;
    let high = pos - place + card >= g.canvas.xy + g.canvas.zw - 1.0;
    let grow_low = select(vec2<f32>(0.0), vec2<f32>(z), low);
    let grow_high = select(vec2<f32>(0.0), vec2<f32>(z), high);
    let half = card + (grow_low + grow_high) * 0.5;
    let p = place + (grow_low - grow_high) * 0.5;
    // The place relative to the capsule is `p + to_blob`.
    let to_blob = pos - p - blob.xy;
    let k = JOIN * pixels;
    let sdf = shape(p, half, radii, p + to_blob, blob.zw, k);
    let inside = -sdf;
    let edge = smoothstep(min(half.x, half.y) * 0.35, 0.0, inside);

    // The normal of the top surface, from the slope of the rim.
    let e = 2.0 * unit;
    let dx = vec2<f32>(e, 0.0);
    let dy = vec2<f32>(0.0, e);
    let height = array<f32, 4>(
        bevel(-shape(p + dx, half, radii, p + dx + to_blob, blob.zw, k), z),
        bevel(-shape(p - dx, half, radii, p - dx + to_blob, blob.zw, k), z),
        bevel(-shape(p + dy, half, radii, p + dy + to_blob, blob.zw, k), z),
        bevel(-shape(p - dy, half, radii, p - dy + to_blob, blob.zw, k), z),
    );
    let slope = vec2<f32>(height[0] - height[1], height[2] - height[3]) / (2.0 * e);
    let normal = normalize(vec3<f32>(-slope, 1.0));
    let depth = smoothstep(0.0, z, inside);

    // The ray bends at the top and at the bottom surface, and more where
    // the glass is thick. The whole card also pulls the canvas a little
    // toward its center.
    let power = 1.0 - 1.0 / INDEX;
    let thick = bevel(inside, z) / max(z, 1.0);
    var shift = slope * power * (2.0 + 0.5 * thick) * REFRACTION * 30.0 * unit;
    shift += -p / max(half, vec2<f32>(1.0)) * REFRACTION * 4.0 * unit * depth;
    let noise = p / unit * 0.08;
    shift += (vec2<f32>(hash(noise), hash(noise + vec2<f32>(37.0))) - 0.5) * DISTORTION * 4.0 * unit;

    // Red bends outward and blue inward.
    let fringe = normal.xy * CHROMA * 36.0 * (edge * 0.7 + 0.3) * unit;
    let scale = 1.0 / g.copy.xy;
    let at = (pos + shift - g.canvas.xy) * scale;
    var color = vec3<f32>(
        canvas(at + fringe * scale, clear).r,
        canvas(at, clear).g,
        canvas(at - fringe * scale, clear).b,
    );
    // The glass maps the canvas into a band of grey from the floor to the
    // floor plus the range.
    let tinted = g.blur.y + g.blur.z * color;
    let lit = 0.04 + 1.02 * color;
    color = mix(tinted, lit, clear) * (1.0 + 0.06 * depth);
    let light = EDGE_HIGHLIGHT * (1.0 + 5.0 * clear);

    // The light on the glass: a reflection that grows where the surface is
    // steep, a thin line inside the edge that is brighter at the top, and
    // a glow along the rim.
    let fresnel = pow(1.0 - abs(normal.z), 4.0) * FRESNEL;
    let border = 1.5 * unit;
    var line = smoothstep(-border - unit, -border, sdf) * (1.0 - smoothstep(-unit, 0.0, sdf));
    line *= 0.4 + 0.6 * (0.5 - 0.5 * p.y / half.y);
    let rim = edge * light * 0.22;
    let glow = smoothstep(5.0 * unit, 0.0, inside) * light * 0.15;
    let reflection = (normal.y * 0.5 + 0.5) * fresnel * 0.08;
    color += vec3<f32>(rim + glow + line * light * 0.55 + reflection);
    color = mix(color, vec3<f32>(1.0), fresnel * 0.2);
    return clamp(color, vec3<f32>(0.0), vec3<f32>(1.0));
}

// The width in points of the band inside the edge that takes 8 samples
// in each pixel.
const RIM_SAMPLES_BAND: f32 = 3.0;
// The places of the 8 samples in a pixel, relative to its center.
const RIM_GRID = array<vec2<f32>, 8>(
    vec2<f32>(-0.375, -0.125),
    vec2<f32>(-0.125, 0.375),
    vec2<f32>(0.125, -0.375),
    vec2<f32>(0.375, 0.125),
    vec2<f32>(-0.4375, 0.3125),
    vec2<f32>(-0.1875, -0.4375),
    vec2<f32>(0.1875, 0.4375),
    vec2<f32>(0.4375, -0.3125),
);

// The glass inside the outline of a card.
@fragment
fn fs_card(in: CardVertex) -> @location(0) vec4<f32> {
    let p = in.position.xy - in.rect.xy;
    let b = in.position.xy - in.blob.xy;
    let distance = shape(p, in.rect.zw, in.radii, b, in.blob.zw, JOIN * in.glass.x);
    let cover = clamp(0.5 - distance, 0.0, 1.0);
    // Near the edge, the bend of the ray changes by many pixels from one
    // pixel to the next, so the edge takes the mean of 8 samples in the
    // pixel, on a rotated grid.
    var color = vec3<f32>(0.0);
    if -distance < RIM_SAMPLES_BAND * in.glass.x {
        var grid = RIM_GRID;
        for (var i = 0; i < 8; i++) {
            let o = grid[i];
            color += glass(in.position.xy + o, p + o, in.rect.zw, in.radii, in.glass.x, in.glass.y, in.blob, in.glass.z);
        }
        color /= 8.0;
    } else {
        color = glass(in.position.xy, p, in.rect.zw, in.radii, in.glass.x, in.glass.y, in.blob, in.glass.z);
    }
    return vec4<f32>(color * cover, cover);
}

// The veil over the top of a pane. `rect` is the region, and `glass` holds
// the pixels per point, the fade of the veil, how much of the content goes
// at the top edge of the pane, and the height of the band at the bottom,
// where the blur fades out. The content dims more toward the top edge. `blob` and `radii` are the rounded rectangle
// of the card of the pane, and a width of 0 is no card. The content blurs
// and fades toward the top, to the glass of the card below it.
@fragment
fn fs_veil(in: CardVertex) -> @location(0) vec4<f32> {
    let pos = in.position.xy;
    let top = in.rect.y - in.rect.w;
    let bottom = in.rect.y + in.rect.w;
    let s = clamp((bottom - pos.y) / max(min(in.glass.w, bottom - top), 1.0), 0.0, 1.0);
    let content = textureSampleLevel(source, bilinear, (pos * 0.5 - g.region.xy) / g.copy.xy, 0.0).rgb;
    // The glass of the card with no content: the blurred copy of the canvas
    // below the card, in the band of grey of the glass.
    let below = textureSampleLevel(sharp, bilinear, pos / g.canvas.zw, 0.0).rgb;
    let empty = (g.blur.y + g.blur.z * below) * 1.06;
    let t = clamp((bottom - pos.y) / max(bottom - top, 1.0), 0.0, 1.0);
    let color = mix(content, empty, in.glass.z * t * t);
    // At the bottom of the band, the blur is small, and the veil shows the
    // sharp content of the frame.
    var alpha = in.glass.y * smoothstep(0.0, 0.25, s);
    if in.blob.z > 0.0 {
        alpha *= clamp(0.5 - rounded(pos - in.blob.xy, in.blob.zw, in.radii), 0.0, 1.0);
    }
    return vec4<f32>(color * alpha, alpha);
}
