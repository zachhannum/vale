// Draws the globe in passes, from the bottom of the layers: the plain ground,
// one pass for each raster layer, the graticule, and the edge of the globe.
// The passes before the edge have a hard edge, and the edge pass makes it
// soft one time. A layer pass reads the
// cube map of its layer and shows it as stepped tints, as a smooth ramp, or
// in greyscale. Each pass gives a color with its alpha multiplied in. The
// face layout matches `cube.rs` of `vale-terrain`.
//
// The sources of `tiles.wgsl` and `field.wgsl` of `vale-terrain` come before
// this file. Each read of a level goes through their `field`.

struct Band {
    // The color at the lower limit, then the lower limit, from 0 to 1.
    bottom: vec4<f32>,
    // The color at the upper limit, then the upper limit.
    top: vec4<f32>,
    // The color of the band, then the middle of the band. The smooth mode
    // has this color at the middle.
    solid: vec4<f32>,
}

struct StopLine {
    // The color, then half of the weight in pixels. A weight of 0 is no line.
    color: vec4<f32>,
    // The value of the stop, from 0 to 1, in x.
    at: vec4<f32>,
}

struct Uniforms {
    // Rows of the world-to-view rotation.
    rot0: vec4<f32>,
    rot1: vec4<f32>,
    rot2: vec4<f32>,
    // Center x and y and radius in pixels, then pixels per point. In the
    // flat view, the radius is the size of one unit of the projection.
    globe: vec4<f32>,
    // Face size in texels, the graticule step in radians, the preview mode,
    // and the band count. Only the graticule pass reads the step.
    params: vec4<f32>,
    // Sea level, from 0 to 1. The size of a face of the channel map in
    // texels, or 0 to hide the rivers. The point of the flat map at the
    // center, in z and w.
    flat: vec4<f32>,
    // The width and the height of the render target in pixels.
    screen: vec4<f32>,
    // The window of small rivers: 1 if the globe has one, the face that
    // gives its texel grid, and the first texel of the window on that face.
    window: vec4<f32>,
    // The number of texels along one side of a cell of the window, the
    // number of channel texels along one side of the window, the factor of
    // the width of a river line in pixels, and the opacity of the rivers and
    // the lakes, from 0 to 1.
    rivers: vec4<f32>,
    // The opacity of the layer, from 0 to 1, then 1 when the layer shows
    // only the lines of its stops, then 1 when `fit` maps the levels, then 1
    // when the layer shows its land in the color of the ground and no sea.
    layer: vec4<f32>,
    // The opacity of the hillshade, from 0 to 1, 1 for the highlights, the
    // height of the range of the values over the radius of the world, and
    // the radius of the world in meters.
    shade: vec4<f32>,
    // The direction of the light of the hillshade in east, north, and up,
    // and the exaggeration of the slopes.
    light: vec4<f32>,
    // The shade color of the hillshade.
    shadow: vec4<f32>,
    // The color of the ground below the layers.
    ground: vec4<f32>,
    // The color of the canvas around the globe.
    back: vec4<f32>,
    // The level of the smooth field, and the coarsest level of the map.
    detail: vec4<f32>,
    // 1 when the passes of `edges.wgsl` ran for this layer, then the radius
    // of their search in pixels.
    edges: vec4<f32>,
    // The cosine and the sine of the turn of the flat map, clockwise on the
    // screen, and the blend mode of the layer as a number of `BlendMode`.
    turn: vec4<f32>,
    // The value range of a raster mask, from 0 to 1: the lower limit, the
    // upper limit, then 1 for each limit that the range has.
    range: vec4<f32>,
    // The fit of an imported heightmap, from 0 to 1: the stored levels of the
    // black point, of sea level, and of the white point.
    fit_greys: vec4<f32>,
    // The shown values of the black point, of sea level, and of the white
    // point, from 0 to 1.
    fit: vec4<f32>,
    // The bands, from the lowest to the highest. The size is `BAND_SLOTS`
    // of `preview.rs`.
    bands: array<Band, 33>,
    // The lines of the stops, from the lowest stop to the highest. There is
    // one slot more than there are bands. The size is `LINE_SLOTS`.
    lines: array<StopLine, 34>,
    // The number of the stops with an edge, and the size of a texel of level
    // 0 in points.
    edge_info: vec4<f32>,
    // The stored values of the stops with an edge, from 0 to 1, in order. The
    // size is `STOP_VECTORS`.
    edge_stops: array<vec4<f32>, 9>,
    // For each slot of the water of the rivers: the first texel of its
    // window, the texels along one side of a cell, and its face plus 1, or 0
    // for a slot that shows the lines.
    flow: array<vec4<f32>, 2>,
    // The part of slot 1 in the picture, from 0 to 1, the logarithm of the
    // discharge where a river starts to show, 1 over the logarithms up to the
    // full color, and the factor of the width.
    flow_look: vec4<f32>,
}

const MODE_GREYSCALE: i32 = 0;
const MODE_SMOOTH: i32 = 2;

@group(0) @binding(0) var<uniform> u: Uniforms;
// The channel map of `vale-terrain`. The first two bytes of a texel are the
// distance to the nearest river, and the size of that river. The layers
// after the faces hold the lake levels, as in `lake_bytes` of
// `vale-terrain`.
@group(0) @binding(1) var channels: texture_2d_array<u32>;
// The channel window of `vale-terrain`, with the same two bytes.
@group(0) @binding(2) var window_channels: texture_2d<u32>;
// The layers below the layer pass, in a pass that blends. The color is
// multiplied by the alpha.
@group(0) @binding(3) var backdrop: texture_2d<f32>;

// The water of the rivers for each slot, in 4 numbers of 16 bits for each
// cell, as in `WaterWindow::cells` of `vale-terrain`.
@group(0) @binding(4) var<storage, read> water: array<vec2<u32>>;

// The stops for `edged` of `field.wgsl`.
fn band_stop_count() -> i32 {
    return i32(u.edge_info.x);
}

fn band_stop(i: i32) -> f32 {
    return u.edge_stops[i / 4][i % 4];
}

fn band_texel_points() -> f32 {
    return u.edge_info.y;
}

const PI: f32 = 3.14159265;
const RIVER_COLOR: vec3<f32> = vec3<f32>(0.16, 0.36, 0.62);
// The distance byte of the channel map for a distance of one channel texel.
const CHANNEL_SCALE: f32 = 32.0;
// The edge of a line is not farther from the river than this number of
// channel texels. The channel map holds no distance past 255 / 32 texels.
const CHANNEL_REACH: f32 = 7.5;
// The channel texels at each side of the window with no sure distance.
const WINDOW_MARGIN: f32 = 8.0;

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let x = f32(i32(i & 1u) * 4 - 1);
    let y = f32(i32(i >> 1u) * 4 - 1);
    return vec4<f32>(x, y, 0.0, 1.0);
}

// The change of the height across one pixel in x and in y. `slope` is the
// change across one texel from `shown`, and `dx` and `dy` are the change of
// the direction from one pixel to the next. The texels of a face are not the
// same size, so the slope goes through the place on the face and back to the
// sphere.
fn pixel_slope(d: vec3<f32>, slope: vec2<f32>, dx: vec3<f32>, dy: vec3<f32>) -> vec2<f32> {
    let a = abs(d);
    var axis = 2;
    if a.x >= a.y && a.x >= a.z {
        axis = 0;
    } else if a.y >= a.z {
        axis = 1;
    }
    let i = (axis + 1) % 3;
    let j = (axis + 2) % 3;
    let inv = 1.0 / a[axis];
    let flat = vec2<f32>(d[i], d[j]) * inv;
    // The change of the height for a change of the flat coordinates.
    let k = slope * u.params.x * (2.0 / PI) / (1.0 + flat * flat);
    var g = vec3<f32>(0.0);
    g[i] = k.x * inv;
    g[j] = k.y * inv;
    g[axis] = -dot(k, flat) * inv * sign(d[axis]);
    return vec2<f32>(dot(g, dx), dot(g, dy));
}

// True after `shown` read one field, at the levels that `hillshade` reads.
// `plain_field` then has the value for the hillshade.
var<private> plain_ready: bool;

// The value of the layer at a world direction, from 0 to 1, at the levels
// of the smoothing: the land level above sea level, with a blend to the sea
// level below it. Where a texel of such a level is smaller than a pixel, the
// value is from the one level where a texel is half a pixel to one pixel. `pixel` is
// the angle that one pixel covers there. The y and z parts are the change
// of the value across one texel.
fn shown(d: vec3<f32>, pixel: f32) -> vec3<f32> {
    let n = u32(u.params.x);
    let fine = floor(log2(pixel * u.params.x / (PI * 0.5)));
    let land = max(u.detail.x, fine);
    let sea = max(u.detail.z, fine);
    // From `fine` 0 up, the levels of the hillshade are between two levels.
    plain_ready = fine < 0.0 && land == sea;
    return fit_value(shown_field(d, n, land, sea, u32(u.detail.y), u.flat.x, u.detail.w, true));
}

// A value and its change across one texel through the fit, when the fit is
// on: a straight line from the black point to sea level, and from sea level
// to the white point. A level below the black point or above the white point
// is flat, and a flat value does not change.
fn fit_value(h: vec3<f32>) -> vec3<f32> {
    if u.layer.z < 0.5 {
        return h;
    }
    let b = u.fit_greys.x;
    let s = u.fit_greys.y;
    let w = u.fit_greys.z;
    let g = clamp(h.x, b, w);
    var v: f32;
    var k: f32;
    if g <= s {
        k = (u.fit.y - u.fit.x) / max(s - b, 1e-9);
        v = u.fit.x + (g - b) * k;
    } else {
        k = (u.fit.z - u.fit.y) / max(w - s, 1e-9);
        v = u.fit.y + (g - s) * k;
    }
    let inside = select(0.0, 1.0, h.x >= b && h.x <= w && v >= 0.0 && v <= 1.0);
    return vec3<f32>(clamp(v, 0.0, 1.0), h.yz * k * inside);
}

// The first two bytes of a texel of the channel map. A texel past the face gives
// the texel at the face edge.
fn channel(face: i32, x: i32, y: i32) -> vec2<f32> {
    let last = i32(u.flat.y) - 1;
    let c = clamp(vec2<i32>(x, y), vec2<i32>(0), vec2<i32>(last));
    return vec2<f32>(textureLoad(channels, c, face, 0).rg);
}

// The lake level of a cell of the flow, with the border cells at -1 and at
// the number of cells. A face of the lakes has a border of one cell from the
// faces next to it.
fn lake_cell(face: i32, x: i32, y: i32) -> f32 {
    let size = i32(u.flat.y);
    let side = size / 2 + 2;
    let c = clamp(vec2<i32>(x, y) + 1, vec2<i32>(0), vec2<i32>(side - 1));
    let i = (face * side + c.y) * side + c.x;
    let t = i / 2;
    let layer = 6 + t / (size * size);
    let at = t % (size * size);
    let texel = textureLoad(channels, vec2<i32>(at % size, at / size), layer, 0);
    let pair = select(texel.rg, texel.ba, i % 2 == 1);
    return f32(pair.x + pair.y * 256u);
}

// The lake level at a world direction from 0 to 1, or 0 for no lake. The
// level is a blend of the 4 cells around the place, as in `lake_level` of
// `vale-terrain`.
fn lake_level(d: vec3<f32>) -> f32 {
    let p = place(d);
    let f = p.at * (u.flat.y * 0.5) - 0.5;
    let i = vec2<i32>(floor(f));
    let t = f - floor(f);
    let c00 = lake_cell(p.face, i.x, i.y);
    let c10 = lake_cell(p.face, i.x + 1, i.y);
    let c01 = lake_cell(p.face, i.x, i.y + 1);
    let c11 = lake_cell(p.face, i.x + 1, i.y + 1);
    return mix(mix(c00, c10, t.x), mix(c01, c11, t.x), t.y) / 65535.0;
}

// The place of a world direction on the texel grid of a face, which
// continues past the edges of the face. The third number is 0 for a direction
// that is too far from the face.
fn face_texel(d: vec3<f32>, face: i32) -> vec3<f32> {
    let axis = face / 2;
    let depth = d[axis] * (1.0 - 2.0 * f32(face % 2));
    if depth <= 0.2 {
        return vec3<f32>(0.0);
    }
    let flat = vec2<f32>(d[(axis + 1) % 3], d[(axis + 2) % 3]) / depth;
    return vec3<f32>((atan(flat) * (4.0 / PI) + 1.0) * 0.5 * u.params.x, 1.0);
}

// The distance from a world direction to the nearest river of the window in
// channel texels of the window, and the size of that river from 0 to 255.
// The third number is 1 if the window covers the direction, and 0 if not.
// Each of the first two is a blend of the 4 texels around the place, as in
// `stamp/rivers.wgsl` of `vale-terrain`.
fn window_river(d: vec3<f32>) -> vec3<f32> {
    if u.window.x < 0.5 {
        return vec3<f32>(0.0);
    }
    let at = face_texel(d, i32(u.window.y));
    if at.z < 0.5 {
        return vec3<f32>(0.0);
    }
    let texel = at.xy;
    let c = (texel - u.window.zw) * 2.0 / u.rivers.x - 0.5;
    let last = u.rivers.y - 1.0 - WINDOW_MARGIN;
    if any(c < vec2<f32>(WINDOW_MARGIN)) || any(c > vec2<f32>(last)) {
        return vec3<f32>(0.0);
    }
    let i = vec2<i32>(floor(c));
    let t = c - floor(c);
    let c00 = vec2<f32>(textureLoad(window_channels, i, 0).rg);
    let c10 = vec2<f32>(textureLoad(window_channels, i + vec2<i32>(1, 0), 0).rg);
    let c01 = vec2<f32>(textureLoad(window_channels, i + vec2<i32>(0, 1), 0).rg);
    let c11 = vec2<f32>(textureLoad(window_channels, i + vec2<i32>(1, 1), 0).rg);
    let both = mix(mix(c00, c10, t.x), mix(c01, c11, t.x), t.y);
    return vec3<f32>(both.x / CHANNEL_SCALE, both.y, 1.0);
}

// The distance from a world direction to the nearest river of the channel
// map in channel texels, and the size of that river from 0 to 255. The
// distance is a blend of the 4 texels around the place, and the size is the
// largest of the 4, as in `stamp/rivers.wgsl` of `vale-terrain`.
fn map_river(d: vec3<f32>) -> vec2<f32> {
    let p = place(d);
    let f = p.at * u.flat.y - 0.5;
    let i = vec2<i32>(floor(f));
    let t = f - floor(f);
    let c00 = channel(p.face, i.x, i.y);
    let c10 = channel(p.face, i.x + 1, i.y);
    let c01 = channel(p.face, i.x, i.y + 1);
    let c11 = channel(p.face, i.x + 1, i.y + 1);
    let flow = max(max(c00.y, c10.y), max(c01.y, c11.y));
    let distance = mix(mix(c00.x, c10.x, t.x), mix(c01.x, c11.x, t.x), t.y) / CHANNEL_SCALE;
    return vec2<f32>(distance, flow);
}

// The part of a pixel that a river covers at a world direction, from 0 to 1.
// `pixel` is the angle that one pixel covers there. The river comes from the
// window where the window covers the direction, and from the channel map on
// the other ground.
fn river(d: vec3<f32>, pixel: f32) -> f32 {
    let in_window = window_river(d);
    var found = in_window.xy;
    // The angle of one channel texel.
    var angle = u.rivers.x * PI / 4.0 / u.params.x;
    if in_window.z < 0.5 {
        found = map_river(d);
        angle = PI / 2.0 / u.flat.y;
    }
    let flow = found.y / 255.0;
    if flow <= 0.0 {
        return 0.0;
    }
    // The size of one channel texel in pixels.
    let texel = angle / pixel;
    // Half of the width of the line in pixels. A large river has a wide
    // line. A line that is thin against the texels has steps, so a line has
    // a smallest width in texels, and a factor below 1 makes it smaller.
    let half = max((0.6 + 1.4 * flow) * u.rivers.z, 0.7 * texel * min(u.rivers.z, 1.0));
    let edge = min(half + 0.5, CHANNEL_REACH * texel);
    return clamp(edge - found.x * texel, 0.0, 1.0);
}

// The cells along one side of a window of the water, and the places where the
// lines change into the water, in cells from the side of the window.
const WATER_CELLS: i32 = 512;
const WATER_FROM: f32 = 4.0;
const WATER_TO: f32 = 14.0;
// `SMALLEST_RIVER` of `vale-terrain`.
const WATER_SMALLEST: f32 = 3.8;
// Half of the width of the smallest and of the largest river in points, and
// the smallest half width in cells. A thinner river has steps.
const WATER_HALF: vec2<f32> = vec2<f32>(0.6, 2.4);
const WATER_HALF_CELLS: f32 = 0.5;
// The largest step of the logarithm of the discharge along one river, from
// one cell to the next, that has a smooth blend.
const WATER_STEP: f32 = 0.7;
// The square of the largest distance in the 4 x 4 cells around a place that
// has only one main river. It is above that of each place that a river covers,
// and below that of the cells where one main river changes to another.
const WATER_ONE: f32 = 25.0;

// The weights of a Catmull-Rom spline for the 4 cells around a place. It is
// exact for the square of a distance.
fn spline(t: f32) -> vec4<f32> {
    let s = 1.0 - t;
    let near = 1.0 + t * t * (1.5 * t - 2.5);
    let far = 1.0 + s * s * (1.5 * s - 2.5);
    return vec4<f32>(-0.5 * t * s * s, near, far, -0.5 * s * t * t);
}

// The logarithms of the discharge of the main river and of the nearest river
// at a place of a slot, and then the distances to them in cells.
fn water_at(slot: i32, at: vec2<f32>) -> vec4<f32> {
    let c = at - 0.5;
    let i = vec2<i32>(floor(c)) - 1;
    let t = c - floor(c);
    let wx = spline(t.x);
    let wy = spline(t.y);
    // The size changes at once from one river to the next, so it has a plain
    // blend of the 4 nearest cells. A small river does not get the size of a
    // large one beside it.
    let lx = vec4<f32>(0.0, 1.0 - t.x, t.x, 0.0);
    let ly = vec4<f32>(0.0, 1.0 - t.y, t.y, 0.0);
    var size = vec2<f32>(0.0);
    var least = vec2<f32>(100.0);
    var square = vec2<f32>(0.0);
    var most = 0.0;
    for (var y = 0; y < 4; y++) {
        let row = (slot * WATER_CELLS + i.y + y) * WATER_CELLS + i.x;
        for (var x = 0; x < 4; x++) {
            let cell = water[row + x];
            let main = unpack2x16float(cell.x);
            let near = unpack2x16float(cell.y);
            let sizes = vec2<f32>(main.x, near.x);
            size += lx[x] * ly[y] * sizes;
            if x % 3 != 0 && y % 3 != 0 {
                least = min(least, sizes);
            }
            most = max(most, main.y);
            square += wx[x] * wy[y] * vec2<f32>(main.y, near.y);
        }
    }
    size = min(size, least + WATER_STEP);
    if most > WATER_ONE {
        size.x = 0.0;
    }
    return vec4<f32>(size, sqrt(max(square, vec2<f32>(0.0))));
}

// The part of a pixel that a river covers, times its color. `size` is the
// logarithm of its discharge, `far` is the distance to it in cells, and
// `cell` is the size of a cell in pixels.
fn water_line(size: f32, far: f32, cell: f32) -> f32 {
    let look = clamp((size - WATER_SMALLEST) * u.flow_look.zw, vec2<f32>(0.0), vec2<f32>(1.0));
    let half = max(mix(WATER_HALF.x, WATER_HALF.y, look.y) * u.flow_look.y, WATER_HALF_CELLS * cell);
    return look.x * clamp(half + 0.5 - far * cell, 0.0, 1.0);
}

// The part of the color of a river in one slot. `lines` is the part that the
// lines give, for the ground that the slot does not cover.
fn water_part(slot: i32, d: vec3<f32>, pixel: f32, lines: f32) -> f32 {
    let window = u.flow[slot];
    if window.w < 0.5 {
        return lines;
    }
    let texel = face_texel(d, i32(window.w) - 1);
    let at = (texel.xy - window.xy) / window.z;
    let near = min(at, f32(WATER_CELLS) - at);
    let inside = smoothstep(WATER_FROM, WATER_TO, min(near.x, near.y)) * texel.z;
    if inside <= 0.0 {
        return lines;
    }
    let river = water_at(slot, at);
    // The size of one cell in pixels.
    let cell = window.z * PI / 2.0 / u.params.x / pixel;
    let color = max(water_line(river.x, river.z, cell), water_line(river.y, river.w, cell));
    return mix(lines, color, inside);
}

// The part of the color of the rivers at a world direction, in the style of
// the lines or of the flow, or between the two during a change.
fn river_part(d: vec3<f32>, pixel: f32) -> f32 {
    let lines = river(d, pixel);
    if u.flow[0].w + u.flow[1].w < 0.5 {
        return lines;
    }
    let part = u.flow_look.x;
    var color = 0.0;
    if part < 1.0 {
        color += (1.0 - part) * water_part(0, d, pixel, lines);
    }
    if part > 0.0 {
        color += part * water_part(1, d, pixel, lines);
    }
    return color;
}

fn band_color(i: i32, h: f32, mode: i32) -> vec3<f32> {
    let band = u.bands[i];
    if mode != MODE_SMOOTH {
        return band.solid.rgb;
    }
    let mid = band.solid.a;
    if h < mid {
        let t = (h - band.bottom.a) / max(mid - band.bottom.a, 1e-6);
        return mix(band.bottom.rgb, band.solid.rgb, clamp(t, 0.0, 1.0));
    }
    let t = (h - mid) / max(band.top.a - mid, 1e-6);
    return mix(band.solid.rgb, band.top.rgb, clamp(t, 0.0, 1.0));
}

// The part of a pixel above the limit `at`. `width` is the change of the
// height across one pixel. It makes the limit one pixel soft, with the
// limit in the middle.
fn over_limit(h: f32, width: f32, at: f32) -> f32 {
    // Flat ground at the limit is in the upper band.
    var over = select(0.0, 1.0, h >= at);
    if width > 1e-6 {
        over = clamp((h - at) / width + 0.5, 0.0, 1.0);
    }
    return over;
}

// The color of a height. `width` is the change of the height across one
// pixel. The limits go up, so a search finds the last limit that the pixel
// is fully above. The color starts as the color of its band, and only the
// soft limits after it blend in.
fn tint(h: f32, width: f32, mode: i32) -> vec3<f32> {
    let count = i32(u.params.w);
    var low = 0;
    var high = count;
    while high - low > 1 {
        let mid = (low + high) / 2;
        if over_limit(h, width, u.bands[mid].bottom.a) >= 1.0 {
            low = mid;
        } else {
            high = mid;
        }
    }
    var color = band_color(low, h, mode);
    for (var i = low + 1; i < count; i++) {
        let over = over_limit(h, width, u.bands[i].bottom.a);
        if over <= 0.0 {
            break;
        }
        color = mix(color, band_color(i, h, mode), over);
    }
    return color;
}

// The ground size of one pixel, in meters, that shows the slopes at their
// true height. A larger pixel makes the slopes steeper by the square root of
// the ratio, so the relief shows at each scale.
const RELIEF_REF_M: f32 = 100.0;

// 1 where the smooth field and the shown value are on the same side of each
// stop. On the other side of a band edge, the slope of the smooth field is
// the slope of the ground past the edge, so this goes to 0 at the end of the
// zone where the shown value is next to the stop.
fn same_side(field: f32, value: f32) -> f32 {
    var part = 1.0;
    if abs(field - value) < 1e-6 {
        return part;
    }
    let count = band_stop_count();
    for (var i = 0; i < count; i++) {
        // The stop after the fit, and the change of the value in the zone.
        let at = fit_value(vec3<f32>(band_stop(i), edge_rise(i, count), 0.0));
        if (field < at.x) != (value < at.x) {
            part *= 1.0 - smoothstep(0.0, 1.0, abs(value - at.x) / max(at.y, 1e-9));
        }
    }
    return part;
}

// The shade of the slope at a world direction, from 0 to 1. Flat ground has
// 0.5. Without the highlights, the shade is 0.5 at most. `pixel` is the
// angle that one pixel covers there, and `value` is the shown value.
fn hillshade(d: vec3<f32>, pixel: f32, value: f32) -> f32 {
    var east = cross(vec3<f32>(0.0, 0.0, 1.0), d);
    if length(east) < 1e-5 {
        east = vec3<f32>(0.0, 1.0, 0.0);
    }
    east = normalize(east);
    let north = cross(d, east);
    // The slope of the field at the shown levels, or at the level where one
    // texel is one pixel if that is coarser.
    let fine = log2(pixel * u.params.x / (PI * 0.5));
    let land = max(u.detail.x, fine);
    let sea = max(u.detail.z, fine);
    let n = u32(u.params.x);
    var plain = plain_field;
    if !plain_ready {
        plain = shown_field(d, n, land, sea, u32(u.detail.y), u.flat.x, u.detail.w, false);
    }
    let h = fit_value(plain);
    // The change of the value in one radian to the east and to the north.
    let g = pixel_slope(d, h.yz, east, north) * same_side(h.x, value);
    let z = max(1.0, sqrt(pixel * u.shade.w / RELIEF_REF_M));
    let s = g * u.shade.z * z * u.light.w;
    let normal = normalize(vec3<f32>(-s, 1.0));
    let top = select(0.5, 1.0, u.shade.y > 0.5);
    return clamp(0.5 + dot(normal, u.light.xyz) - u.light.z, 0.0, top);
}

// The blend color of a shade `s`: below 0.5, a mix of the shade color and
// grey, so the slopes away from the light blend toward the shade color.
fn shade_blend(s: f32) -> vec3<f32> {
    if s >= 0.5 {
        return vec3<f32>(s);
    }
    return mix(u.shadow.rgb, vec3<f32>(0.5), 2.0 * s);
}

// The soft light blend of `s` over the color `b`, as in the W3C compositing
// rules. A grey of 0.5 keeps the color.
fn soft_light(b: vec3<f32>, s: vec3<f32>) -> vec3<f32> {
    let dark = b - (1.0 - 2.0 * s) * b * (1.0 - b);
    let dd = select(sqrt(b), ((16.0 * b - 12.0) * b + 4.0) * b, b <= vec3<f32>(0.25));
    let light = b + (2.0 * s - 1.0) * (dd - b);
    return select(light, dark, s <= vec3<f32>(0.5));
}

// The part of a pixel above the sea level.
fn land_part(h: f32, width: f32) -> f32 {
    return clamp((h - u.flat.x) / max(width, 1e-6) + 1.0, 0.0, 1.0);
}

// The land of the layer in the color of the ground.
fn land_only(h: vec2<f32>) -> vec4<f32> {
    let alpha = land_part(h.x, h.y) * u.layer.x;
    return vec4<f32>(u.ground.rgb * alpha, alpha);
}

// The part of a pixel that a lake covers. The ground below the lake level
// is water, with a soft shore of one pixel. A layer with no channel map has
// no lakes.
fn lake_part(h: f32, width: f32, d: vec3<f32>) -> f32 {
    if u.flat.y <= 0.5 {
        return 0.0;
    }
    let level = lake_level(d);
    let lake = clamp((level - h) / max(width, 1e-6) + 0.5, 0.0, 1.0);
    return select(0.0, lake * land_part(h, width), level > 0.0);
}

// The color of a layer in a world direction: the tint of the height, the
// hillshade, the rivers and the lakes, and the lines of the stops. `width` is the change of the height
// across one pixel. `pixel` is the angle that one pixel covers there.
// `frag` is the place of the pixel on the render target. When the passes of
// `edges.wgsl` ran, the band edges and the lines come from their textures.
fn ground(h: f32, width: f32, d: vec3<f32>, pixel: f32, frag: vec2<f32>) -> vec3<f32> {
    let mode = i32(u.params.z);
    let p = vec2<i32>(floor(frag));
    let screen = u.edges.x > 0.5;
    var color = vec3<f32>(h);
    if screen {
        color = tint_screen(p, h, width, mode);
    } else if mode != MODE_GREYSCALE {
        color = tint(h, width, mode);
    }
    if u.shade.x > 0.0 {
        color = mix(color, soft_light(color, shade_blend(hillshade(d, pixel, h))), u.shade.x);
    }
    if u.flat.y > 0.5 {
        // A river stops at the coast.
        let land = land_part(h, width);
        let lake = lake_part(h, width, d);
        // One blend for both, so no seam shows where a river meets a lake.
        let wet = lake + land * river_part(d, pixel) * (1.0 - lake);
        color = mix(color, RIVER_COLOR, u.rivers.w * wet);
    }
    if screen {
        let line = line_cover(p);
        color = mix(color, line.rgb, line.a);
    }
    return color;
}

const GRATICULE_COLOR: vec3<f32> = vec3<f32>(0.08, 0.12, 0.18);

// The part of a pixel that a line of the graticule covers in a world
// direction, from 0 to 1. `wlat` and `wlon` are the latitude and the
// longitude that one pixel covers there.
fn graticule(d: vec3<f32>, wlat: f32, wlon: f32) -> f32 {
    let grat = u.params.y;
    if grat <= 0.0 {
        return 0.0;
    }
    let lat = asin(clamp(d.z, -1.0, 1.0));
    let lon = atan2(d.y, d.x);
    let dlat = abs(fract(lat / grat + 0.5) - 0.5) * grat;
    let dlon = abs(fract(lon / grat + 0.5) - 0.5) * grat;
    // Meridians stop near the poles, where they crowd together.
    let keep = step(abs(lat), PI * 0.5 - grat * 0.5);
    let line = max(1.0 - smoothstep(0.0, wlat * 1.5, dlat),
                   keep * (1.0 - smoothstep(0.0, wlon * 1.5, dlon)));
    return line * 0.22;
}

struct Disk {
    // The part of the pixel that the globe covers, from 0 to 1.
    cover: f32,
    // The shade toward the limb, so the disk reads as a ball. Each pass has
    // the same shade, so a blend of two passes has it one time.
    shade: f32,
    // The world direction of the place.
    d: vec3<f32>,
    // The angle that one pixel covers at the place.
    px: f32,
    // The longitude that one pixel covers at the place.
    wlon: f32,
    // The change of `d` from one pixel to the next in x and in y.
    dx: vec3<f32>,
    dy: vec3<f32>,
}

// The place of a pixel on the disk of the globe.
fn disk(frag: vec4<f32>) -> Disk {
    let radius = u.globe.z;
    let p = vec2<f32>(frag.x - u.globe.x, u.globe.y - frag.y) / radius;
    let r = length(p);
    // One pixel of soft edge at the limb.
    let cover = clamp((1.0 - r) * radius + 0.5, 0.0, 1.0);
    let rr = min(r, 1.0);
    let v = vec3<f32>(p / max(r, 1e-6) * rr, sqrt(max(1.0 - rr * rr, 0.0)));
    let d = v.x * u.rot0.xyz + v.y * u.rot1.xyz + v.z * u.rot2.xyz;
    let px = 1.0 / (radius * max(v.z, 0.05));
    let coslat = max(sqrt(max(1.0 - d.z * d.z, 0.0)), 1e-4);
    // The view direction changes with p, and its z part keeps it on the
    // sphere. The pixel rows go down.
    let vz = max(v.z, 0.05);
    let vx = vec3<f32>(1.0, 0.0, -v.x / vz) / radius;
    let vy = vec3<f32>(0.0, -1.0, v.y / vz) / radius;
    let dx = vx.x * u.rot0.xyz + vx.y * u.rot1.xyz + vx.z * u.rot2.xyz;
    let dy = vy.x * u.rot0.xyz + vy.y * u.rot1.xyz + vy.z * u.rot2.xyz;
    return Disk(cover, mix(0.80, 1.0, pow(v.z, 0.6)), d, px, px / coslat, dx, dy);
}

// The value of the layer at a place of the disk, and its change across one
// pixel. A derivative of the height is wrong where the pixels of a quad
// read different faces, so the change comes from the slope of the texels.
fn disk_height(at: Disk) -> vec2<f32> {
    let h = shown(at.d, at.px);
    return vec2<f32>(h.x, length(pixel_slope(at.d, h.yz, at.dx, at.dy)));
}

// The value of the layer at a direction of the flat view, and its change
// across one pixel, from the change of the direction across one pixel. A
// face has 2 / PI of its texels in one radian.
fn flat_height(d: vec3<f32>, dx: vec3<f32>, dy: vec3<f32>) -> vec2<f32> {
    let h = shown(d, max(length(dx), length(dy)));
    return vec2<f32>(h.x, length(pixel_slope(d, h.yz, dx, dy)));
}

// The blend function of a mode for one channel, as in the W3C compositing
// rules. `b` is the backdrop, and `s` is the layer.
fn hard_light(b: vec3<f32>, s: vec3<f32>) -> vec3<f32> {
    let multiply = b * 2.0 * s;
    let screen = b + (2.0 * s - 1.0) - b * (2.0 * s - 1.0);
    return select(screen, multiply, s <= vec3<f32>(0.5));
}

fn color_dodge(b: vec3<f32>, s: vec3<f32>) -> vec3<f32> {
    let dodge = min(vec3<f32>(1.0), b / max(1.0 - s, vec3<f32>(1e-6)));
    let high = select(dodge, vec3<f32>(1.0), s >= vec3<f32>(1.0));
    return select(high, vec3<f32>(0.0), b <= vec3<f32>(0.0));
}

fn color_burn(b: vec3<f32>, s: vec3<f32>) -> vec3<f32> {
    let burn = 1.0 - min(vec3<f32>(1.0), (1.0 - b) / max(s, vec3<f32>(1e-6)));
    let low = select(burn, vec3<f32>(0.0), s <= vec3<f32>(0.0));
    return select(low, vec3<f32>(1.0), b >= vec3<f32>(1.0));
}

fn blend_function(mode: i32, b: vec3<f32>, s: vec3<f32>) -> vec3<f32> {
    switch mode {
        case 1: { return b * s; }
        case 2: { return b + s - b * s; }
        case 3: { return hard_light(s, b); }
        case 4: { return min(b, s); }
        case 5: { return max(b, s); }
        case 6: { return color_dodge(b, s); }
        case 7: { return color_burn(b, s); }
        case 8: { return hard_light(b, s); }
        case 9: { return soft_light(b, s); }
        case 10: { return abs(b - s); }
        case 11: { return b + s - 2.0 * b * s; }
        default: { return s; }
    }
}

// The layer `color` with `alpha`, mixed with the layers below it by the
// blend mode. The result replaces the pixel, so the pass has no blend state.
fn blended(frag: vec2<f32>, color: vec3<f32>, alpha: f32) -> vec4<f32> {
    let below = textureLoad(backdrop, vec2<i32>(floor(frag)), 0);
    let ab = below.a;
    let cb = select(vec3<f32>(0.0), below.rgb / ab, ab > 0.0);
    let mixed = (1.0 - ab) * color + ab * blend_function(i32(u.turn.z), cb, color);
    return vec4<f32>(alpha * mixed + (1.0 - alpha) * below.rgb, alpha + ab * (1.0 - alpha));
}

// The lines of the stops alone, multiplied by the alpha, for a layer that
// shows only its lines. The lines come from the passes of `edges.wgsl`.
fn lines_only(frag: vec2<f32>) -> vec4<f32> {
    if u.edges.x < 0.5 {
        return vec4<f32>(0.0);
    }
    let line = line_cover(vec2<i32>(floor(frag)));
    let alpha = line.a * u.layer.x;
    return vec4<f32>(line.rgb * alpha, alpha);
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let at = disk(frag);
    if at.cover <= 0.0 {
        discard;
    }
    if u.layer.y > 0.5 {
        return lines_only(frag.xy);
    }
    var h = edge_shown(frag.xy);
    if h.x < 0.0 {
        h = disk_height(at);
    }
    if u.layer.w > 0.5 {
        return land_only(h);
    }
    let color = ground(h.x, h.y, at.d, at.px, frag.xy) * at.shade;
    let alpha = u.layer.x;
    return vec4<f32>(color * alpha, alpha);
}

@fragment
fn fs_main_blend(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let below = textureLoad(backdrop, vec2<i32>(floor(frag.xy)), 0);
    let at = disk(frag);
    if at.cover <= 0.0 {
        return below;
    }
    if u.layer.y > 0.5 {
        let line = lines_only(frag.xy);
        return line + (1.0 - line.a) * below;
    }
    var h = edge_shown(frag.xy);
    if h.x < 0.0 {
        h = disk_height(at);
    }
    let color = ground(h.x, h.y, at.d, at.px, frag.xy) * at.shade;
    return blended(frag.xy, color, u.layer.x);
}

// The plain ground below the layers.
@fragment
fn fs_ground(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let at = disk(frag);
    if at.cover <= 0.0 {
        discard;
    }
    return vec4<f32>(u.ground.rgb * at.shade, 1.0);
}

// The soft edge of the globe: the color of the canvas over the pixels of
// the edge, by the part of each pixel that the globe does not cover.
@fragment
fn fs_rim(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let at = disk(frag);
    if at.cover <= 0.0 || at.cover >= 1.0 {
        discard;
    }
    let alpha = 1.0 - at.cover;
    return vec4<f32>(u.back.rgb * alpha, alpha);
}

// The graticule above the raster layers.
@fragment
fn fs_graticule(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let at = disk(frag);
    let alpha = graticule(at.d, at.px, at.wlon);
    if at.cover <= 0.0 || alpha <= 0.0 {
        discard;
    }
    return vec4<f32>(GRATICULE_COLOR * at.shade * alpha, alpha);
}

struct FlatVertex {
    @builtin(position) position: vec4<f32>,
    @location(0) dir: vec3<f32>,
}

// One corner of the mesh of the flat view: a point of the map, and the world
// direction of the place there.
@vertex
fn vs_flat(@location(0) point: vec2<f32>, @location(1) dir: vec3<f32>) -> FlatVertex {
    let offset = vec2<f32>(point.x - u.flat.z, point.y - u.flat.w);
    let c = u.turn.x;
    let s = u.turn.y;
    let turned = vec2<f32>(offset.x * c + offset.y * s, offset.x * s - offset.y * c);
    let pixel = u.globe.xy + turned * u.globe.z;
    let ndc = vec2<f32>(pixel.x / u.screen.x * 2.0 - 1.0, 1.0 - pixel.y / u.screen.y * 2.0);
    return FlatVertex(vec4<f32>(ndc, 0.0, 1.0), dir);
}

// The latitude and the longitude that one pixel covers at a world direction
// of the flat view.
fn flat_widths(d: vec3<f32>) -> vec2<f32> {
    let lat = asin(clamp(d.z, -1.0, 1.0));
    // The longitude jumps at the 180 degree meridian. Its sine and its
    // cosine do not, and they change by the same angle.
    let east = normalize(vec2<f32>(d.x, d.y) + vec2<f32>(1e-9, 0.0));
    return vec2<f32>(fwidth(lat), length(fwidth(east)));
}

@fragment
fn fs_flat(in: FlatVertex) -> @location(0) vec4<f32> {
    if u.layer.y > 0.5 {
        return lines_only(in.position.xy);
    }
    let d = normalize(in.dir);
    let dx = dpdx(d);
    let dy = dpdy(d);
    // A derivative of the height is wrong at an edge of a triangle of the
    // mesh, so the width comes from the slope of the texels.
    var h = edge_shown(in.position.xy);
    if h.x < 0.0 {
        h = flat_height(d, dx, dy);
    }
    if u.layer.w > 0.5 {
        return land_only(h);
    }
    let angle = max(length(dx), length(dy));
    let alpha = u.layer.x;
    return vec4<f32>(ground(h.x, h.y, d, angle, in.position.xy) * alpha, alpha);
}

@fragment
fn fs_flat_blend(in: FlatVertex) -> @location(0) vec4<f32> {
    if u.layer.y > 0.5 {
        let below = textureLoad(backdrop, vec2<i32>(floor(in.position.xy)), 0);
        let line = lines_only(in.position.xy);
        return line + (1.0 - line.a) * below;
    }
    let d = normalize(in.dir);
    let dx = dpdx(d);
    let dy = dpdy(d);
    var h = edge_shown(in.position.xy);
    if h.x < 0.0 {
        h = flat_height(d, dx, dy);
    }
    let angle = max(length(dx), length(dy));
    return blended(in.position.xy, ground(h.x, h.y, d, angle, in.position.xy), u.layer.x);
}

@fragment
fn fs_flat_ground(in: FlatVertex) -> @location(0) vec4<f32> {
    return vec4<f32>(u.ground.rgb, 1.0);
}

@fragment
fn fs_flat_graticule(in: FlatVertex) -> @location(0) vec4<f32> {
    let d = normalize(in.dir);
    let widths = flat_widths(d);
    let alpha = graticule(d, widths.x, widths.y);
    return vec4<f32>(GRATICULE_COLOR * alpha, alpha);
}
