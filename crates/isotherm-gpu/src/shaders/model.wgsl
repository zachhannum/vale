// The transport of the heat of the sea on the GPU, as `Model::transport_ocean_heat`
// of the CPU: the drift of the sea ice, the diffusion of the open water, the
// advection by the currents, and the melt of the ice from below.

struct Consts {
    count: u32,
    pad_u0: u32,
    pad_u1: u32,
    pad_u2: u32,
    dt: f32,
    air_capacity: f32,
    ocean_capacity: f32,
    land_capacity: f32,
    lapse: f32,
    pressure_factor: f32,
    dry_tau: f32,
    ps: f32,
    cp: f32,
    lv: f32,
    rh: f32,
    q_ref: f32,
    k_h2o: f32,
    ground_exchange: f32,
    ground_wetness: f32,
    screen_weight: f32,
    freezing: f32,
    melting: f32,
    ice_conductivity: f32,
    ice_density: f32,
    fusion: f32,
    min_ice: f32,
    new_ice: f32,
    max_ice_fraction: f32,
    snow_density: f32,
    snow_conductivity: f32,
    snow_cover_m: f32,
    rain_snow: f32,
    temperature_sd: f32,
    degree_day: f32,
    max_snow: f32,
    diffusion: f32,
    base_diffusivity: f32,
    max_diffusivity: f32,
    eddy_exponent: f32,
    reference_gradient: f32,
    distance: f32,
    surface_layer: f32,
    radius: f32,
    gas_constant: f32,
    omega: f32,
    // The conductance of the mixed layer, `k`, in W/(m² K) on the unit
    // sphere.
    ocean_k: f32,
    // The column of humid air `ρ_a H_q`, in kg/m², and `ρ_a`, in kg/m³.
    column: f32,
    air_density: f32,
    // The share of the water above the threshold that falls in a step.
    rain_fall: f32,
    rain_humidity: f32,
    orographic: f32,
    // `H_t / H_q`.
    transport: f32,
    boundary_layer: f32,
    cloud_humidity: f32,
    cloud_shift: f32,
    cloud_speed: f32,
    convective_a: f32,
    convective_b: f32,
    max_convective: f32,
    day: f32,
    clear_reflectance: f32,
    air_reflectance: f32,
    mean_cloud: f32,
    air_absorption: f32,
    visible: f32,
    cloud_tau: f32,
    // `a` of the evaporation of the sea over `|U| (1 − a_ice)`, in 1/m, and
    // the square of the speed of the gusts.
    sea_exchange: f32,
    gust2: f32,
    // `a` of the evaporation of the ground over `β`, in 1/s.
    ground_evaporation: f32,
    // The soil water above which the soil is wet, and the field capacity,
    // in kg/m².
    wet_soil: f32,
    field_capacity: f32,
    growing_cold: f32,
    growing_warm: f32,
    lai_max: f32,
    // The share of the way to their targets that the leaves and the
    // canopy go in a step.
    lai_relax: f32,
    canopy_relax: f32,
    light_extinction: f32,
    // The speed of the drift of the sea ice over the speed of the wind, and
    // the angle between them, in radians.
    drift_factor: f32,
    drift_angle: f32,
    // `H_q`, in m.
    humidity_depth: f32,
    pad_f1: f32,
    pad_f2: f32,
    // The albedo of each surface, visible and infrared.
    albedo_land: vec2<f32>,
    albedo_snow: vec2<f32>,
    albedo_ice: vec2<f32>,
    albedo_sea: vec2<f32>,
    albedo_canopy: vec2<f32>,
    band_w: vec4<f32>,
}

struct Terrain {
    land: u32,
    height: f32,
    sin_lat: f32,
    cos_lat: f32,
    lon: f32,
    area: f32,
    band: u32,
    // The index of each edge in the edges of the neighbor, 2 bits each.
    back: u32,
    band_height: vec4<f32>,
    band_relief: vec4<f32>,
    // The gradient of the mean height, in m/m, and the share of the mass
    // of the air of sea level above the mean height.
    slope: vec4<f32>,
}

struct State {
    t: f32,
    g: f32,
    ice: f32,
    frac: f32,
    snow: vec4<f32>,
}

struct OceanCell {
    diag: f32,
    r: f32,
    d: f32,
    x: f32,
    water: u32,
    // The deep temperature at the start of a sub-step of the advection.
    old_deep: f32,
    pad1: u32,
    pad2: u32,
}

// The neighbor through each edge, and `L / d` of the edge on the unit
// sphere.
struct Edges {
    n: vec4<u32>,
    kw: vec4<f32>,
}

// The circulation of the month.

struct Circ {
    // The time of a sub-step of the advection, in s, and the share of the
    // step of each sub-step.
    h: f32,
    share: f32,
    // The time of a sub-step of the advection of the humidity, in s.
    hq: f32,
    // The heat capacity of the deep layer, in J/(m² K).
    deep_capacity: f32,
}

struct Chebyshev {
    c1: f32,
    c2: f32,
    pad0: f32,
    pad1: f32,
}


@group(0) @binding(0) var<uniform> C: Consts;
@group(0) @binding(2) var<storage, read> terrain: array<Terrain>;
@group(0) @binding(3) var<storage, read_write> state: array<State>;
@group(0) @binding(13) var<storage, read_write> ocean: array<OceanCell>;
@group(0) @binding(14) var<uniform> O: Chebyshev;
@group(0) @binding(15) var<storage, read> edges: array<Edges>;
@group(0) @binding(16) var<uniform> A: Circ;
// The rate of the inflow of heat into the surface layer through each edge,
// in 1/s, the rate of the upwelling into it in `c.x`, and the rate of the
// downwelling into the deep layer in `c.y`, in 1/s of the deep layer.
struct Rates {
    edge: vec4<f32>,
    c: vec4<f32>,
}
@group(0) @binding(19) var<storage, read> rates: array<Rates>;
// The temperature of the deep layer of each cell, in K.
@group(0) @binding(20) var<storage, read_write> deep: array<f32>;
// The rate of the inflow into the deep layer through each edge, in 1/s of
// the deep layer.
@group(0) @binding(21) var<storage, read> deep_rates: array<vec4<f32>>;
// The outward unit normal of each edge on the unit sphere and its length,
// and the unit center of the cell.
struct DriftGeo {
    e: array<vec4<f32>, 4>,
    center: vec4<f32>,
}
@group(0) @binding(22) var<storage, read> drift_geo: array<DriftGeo>;
// The drift of a cell: the velocity of the ice, in m/s, the share of the
// content that may leave in the step, the thickness, the share, the mass of
// the snow, and the temperature of the floes at the start of the step, and the
// share of the inflow that the cell takes, in two slots for the passes.
struct DriftCell {
    v: vec3<f32>,
    limit: f32,
    old: vec4<f32>,
    take: f32,
    take_b: f32,
    pad1: f32,
    pad2: f32,
}
@group(0) @binding(23) var<storage, read_write> drift: array<DriftCell>;
// The air of the model cells, by field.
@group(0) @binding(24) var<storage, read> cell_air: array<f32>;
const A_WIND: u32 = 19u;

const LAND: u32 = 0u;
const OPEN: u32 = 1u;
const FROZEN: u32 = 2u;

fn water_of(j: u32) -> u32 {
    if terrain[j].land != 0u {
        return LAND;
    }
    return select(OPEN, FROZEN, state[j].ice > 0.0);
}

// The drift of the sea ice, as `ice_drift::Drift::step` of the CPU. Each
// kernel reads what the kernel before wrote at the neighbors.

// The area of the unit sphere that crosses edge `k` of cell `i` toward the
// neighbor `j` in the step.
fn drift_moved(i: u32, k: u32, j: u32) -> f32 {
    if terrain[i].land != 0u || terrain[j].land != 0u {
        return 0.0;
    }
    let e = drift_geo[i].e[k];
    return dot(0.5 * (drift[i].v + drift[j].v), e.xyz) * e.w * (C.dt / C.radius);
}

// The velocity of the ice of each cell, and its state at the start.
@compute @workgroup_size(64)
fn drift_velocity(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= C.count {
        return;
    }
    var v = vec3<f32>(0.0);
    if terrain[i].land == 0u {
        let n = C.count;
        let r = drift_geo[i].center.xyz;
        let w = vec3<f32>(
            cell_air[A_WIND * n + i],
            cell_air[(A_WIND + 1u) * n + i],
            cell_air[(A_WIND + 2u) * n + i],
        );
        // The turn is to the right in the north.
        let phi = select(C.drift_angle, -C.drift_angle, r.z >= 0.0);
        v = C.drift_factor * (cos(phi) * w + sin(phi) * cross(r, w));
    }
    let st = state[i];
    var h = 0.0;
    var a = 0.0;
    if st.ice > 0.0 {
        h = st.ice;
        a = st.frac;
    }
    drift[i] = DriftCell(v, 1.0, vec4<f32>(h, a, a * st.snow.x, st.g), 0.0, 0.0, 0.0, 0.0);
}

// The outflow of each cell, as a share of its content, at most 1.
@compute @workgroup_size(64)
fn drift_limit(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= C.count {
        return;
    }
    let e = edges[i];
    var out = 0.0;
    for (var k = 0u; k < 4u; k++) {
        out += max(drift_moved(i, k, e.n[k]), 0.0);
    }
    out /= terrain[i].area;
    drift[i].limit = select(1.0, 1.0 / out, out > 1.0);
}

// The share of the inflow that each cell has room for, from the take of the
// pass before at the neighbors. The passes alternate between the two slots,
// and the last pass writes `take`.
fn drift_room(i: u32, b_to_a: bool) -> f32 {
    let e = edges[i];
    let a = drift[i].old.y;
    var out = 0.0;
    var inflow = 0.0;
    for (var k = 0u; k < 4u; k++) {
        let j = e.n[k];
        let m = drift_moved(i, k, j);
        if m > 0.0 {
            let take = select(drift[j].take, drift[j].take_b, b_to_a);
            out += m * drift[i].limit * a * take;
        } else {
            inflow += -m * drift[j].limit * drift[j].old.y;
        }
    }
    let room = max((C.max_ice_fraction - a) * terrain[i].area + out, 0.0);
    return select(1.0, room / inflow, inflow > room);
}

@compute @workgroup_size(64)
fn drift_take(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= C.count {
        return;
    }
    drift[i].take = drift_room(i, true);
}

@compute @workgroup_size(64)
fn drift_take_b(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= C.count {
        return;
    }
    drift[i].take_b = drift_room(i, false);
}

// The new ice of each sea cell.
@compute @workgroup_size(64)
fn drift_apply(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= C.count || terrain[i].land != 0u {
        return;
    }
    let area = terrain[i].area;
    let own = drift[i].old;
    var vol = own.x * area;
    var cover = own.y * area;
    var snow_mass = own.z * area;
    var heat = 0.0;
    var stay = cover;
    let e = edges[i];
    for (var k = 0u; k < 4u; k++) {
        let j = e.n[k];
        let m = drift_moved(i, k, j);
        if m > 0.0 {
            let w = -m * drift[i].limit * drift[j].take;
            vol += w * own.x;
            cover += w * own.y;
            snow_mass += w * own.z;
            stay += w * own.y;
        } else {
            let c = drift[j].old;
            let w = -m * drift[j].limit * drift[i].take;
            vol += w * c.x;
            cover += w * c.y;
            snow_mass += w * c.z;
            heat += w * c.y * c.w;
        }
    }
    if vol <= 0.0 || cover <= 0.0 {
        state[i].ice = 0.0;
        state[i].frac = 0.0;
        state[i].snow.x = 0.0;
        return;
    }
    let a1 = min(cover / area, C.max_ice_fraction);
    let h = vol / area;
    let s = max(snow_mass / area, 0.0) / a1;
    state[i].g = (max(stay, 0.0) * own.w + heat) / cover;
    // If the heat of the water above the freezing point melts the ice and
    // its snow, they melt at once and the water stays open.
    let t = state[i].t;
    if t > C.freezing {
        let need = h * C.ice_density * C.fusion + a1 * s * C.fusion;
        let warmth = C.ocean_capacity * (t - C.freezing);
        if warmth >= need {
            state[i].ice = 0.0;
            state[i].frac = 0.0;
            state[i].snow.x = 0.0;
            state[i].t = C.freezing + (warmth - need) / C.ocean_capacity;
            return;
        }
    }
    state[i].ice = h;
    state[i].frac = a1;
    state[i].snow.x = s;
}

// The diagonal of the diffusion of the open water and its residual at the
// temperature of the step, the start of a solve for the change of each
// open cell.
@compute @workgroup_size(64)
fn ocean_build(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= C.count {
        return;
    }
    let water = water_of(i);
    var cell = OceanCell(1.0, 0.0, 0.0, 0.0, water, 0.0, 0u, 0u);
    if water == OPEN {
        let t = state[i].t;
        var diag = terrain[i].area * C.ocean_capacity / C.dt;
        var r = 0.0;
        let e = edges[i];
        for (var k = 0u; k < 4u; k++) {
            let j = e.n[k];
            let other = water_of(j);
            let kw = C.ocean_k * e.kw[k];
            if other == OPEN {
                diag += kw;
                r += kw * (state[j].t - t);
            } else if other == FROZEN {
                diag += kw;
                r += kw * (C.freezing - t);
            }
        }
        cell.diag = diag;
        cell.r = r;
        cell.d = r / diag;
    } else if water == FROZEN && state[i].t > C.freezing {
        // The ice that drifted into open water takes the heat of the water
        // above the freezing point, in W/m², which melts it from below.
        cell.r = C.ocean_capacity * (state[i].t - C.freezing) / C.dt;
        state[i].t = C.freezing;
    }
    ocean[i] = cell;
}

// One step of the Chebyshev iteration: x += d and r −= M d.
@compute @workgroup_size(64)
fn ocean_advance(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= C.count || ocean[i].water != OPEN {
        return;
    }
    let e = edges[i];
    var md = ocean[i].diag * ocean[i].d;
    for (var k = 0u; k < 4u; k++) {
        let j = e.n[k];
        if ocean[j].water == OPEN {
            md -= C.ocean_k * e.kw[k] * ocean[j].d;
        }
    }
    ocean[i].x += ocean[i].d;
    ocean[i].r -= md;
}

// The next direction of the Chebyshev iteration.
@compute @workgroup_size(64)
fn ocean_direction(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= C.count || ocean[i].water != OPEN {
        return;
    }
    let c = ocean[i];
    ocean[i].d = O.c1 * c.d + O.c2 * c.r / c.diag;
}

// Adds the change of the diffusion to each open cell.
@compute @workgroup_size(64)
fn ocean_apply(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= C.count || ocean[i].water != OPEN {
        return;
    }
    state[i].t += ocean[i].x;
}

// Keeps the temperature of each open cell before a sub-step of the
// advection in `x`, and the deep temperature of each sea cell in `old_deep`.
@compute @workgroup_size(64)
fn advect_copy(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= C.count || ocean[i].water == LAND {
        return;
    }
    ocean[i].old_deep = deep[i];
    if ocean[i].water == OPEN {
        ocean[i].x = state[i].t;
    }
}

// One upwind sub-step of the advection of the surface and the deep layer
// by the currents. The heat that flows into a frozen cell adds to its `r`,
// in W/m².
@compute @workgroup_size(64)
fn advect(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= C.count {
        return;
    }
    let water = ocean[i].water;
    if water == LAND {
        return;
    }
    let e = edges[i];
    let rate = rates[i].edge;
    let deep_rate = deep_rates[i];
    let own = select(C.freezing, ocean[i].x, water == OPEN);
    let own_deep = ocean[i].old_deep;
    var sum = 0.0;
    var deep_sum = 0.0;
    for (var k = 0u; k < 4u; k++) {
        let j = e.n[k];
        let other = ocean[j].water;
        if other == LAND {
            continue;
        }
        let value = select(C.freezing, ocean[j].x, other == OPEN);
        sum += rate[k] * (value - own);
        deep_sum += deep_rate[k] * (ocean[j].old_deep - own_deep);
    }
    sum += rates[i].c.x * (own_deep - own);
    deep_sum += rates[i].c.y * (own - own_deep);
    deep[i] = own_deep + A.h * deep_sum;
    if water == OPEN {
        state[i].t = own + A.h * sum;
    } else {
        ocean[i].r += sum * C.ocean_capacity * A.share;
    }
}

// The heat that reaches a cell under ice by the diffusion, the currents,
// and a deep layer warmer than the freezing point melts the ice from below.
@compute @workgroup_size(64)
fn ocean_melt(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= C.count || ocean[i].water != FROZEN {
        return;
    }
    if deep[i] > C.freezing {
        ocean[i].r += A.deep_capacity * (deep[i] - C.freezing) / C.dt;
        deep[i] = C.freezing;
    }
    let e = edges[i];
    var sum = 0.0;
    for (var k = 0u; k < 4u; k++) {
        let j = e.n[k];
        if ocean[j].water == OPEN {
            sum += C.ocean_k * e.kw[k] * (state[j].t - C.freezing);
        }
    }
    let heat = sum / terrain[i].area + ocean[i].r;
    let latent = C.ice_density * C.fusion;
    let capacity = C.ocean_capacity;
    let melt = C.dt * heat / latent;
    let ice = state[i].ice;
    // The snow of the floes has the mass `a S`, which a change of the cover
    // keeps. It melts in the sea when the ice is gone.
    let a = state[i].frac;
    let mass = a * state[i].snow.x;
    if melt >= ice {
        state[i].ice = 0.0;
        state[i].frac = 0.0;
        state[i].snow.x = 0.0;
        state[i].t = C.freezing + ((melt - ice) * latent - mass * C.fusion) / capacity;
    } else {
        let a1 = max(a - a / (2.0 * ice) * melt, 1e-3);
        state[i].frac = a1;
        state[i].ice = ice - melt;
        state[i].snow.x = mass / a1;
    }
}

// Mixes a deep layer that is warmer than the open water above it into it
// (the convective adjustment of Codron 2012, Sect. 2.3).
@compute @workgroup_size(64)
fn ocean_mix(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= C.count || ocean[i].water != OPEN {
        return;
    }
    let t = state[i].t;
    let d = deep[i];
    if d > t {
        let mixed = (C.ocean_capacity * t + A.deep_capacity * d) / (C.ocean_capacity + A.deep_capacity);
        state[i].t = mixed;
        deep[i] = mixed;
    }
}
