// Exact global sums. Each term is added to a fixed-point number of 96 bits
// with `P.frac` fractional bits, as 8 digits of 12 bits, one number for the
// positive terms and one for the negative terms. The sum of integers does
// not depend on the order. A workgroup adds its terms with atomics in
// workgroup memory, and `sum_final` adds the digits of the workgroups.

var<workgroup> wg_digits: array<atomic<u32>, 16>;
var<private> wg_lid: u32;

fn add_fixed(x: f32) {
    if x == 0.0 { return; }
    let b = bitcast<u32>(abs(x));
    var neg = 0u;
    if x < 0.0 { neg = 8u; }
    let ex = i32((b >> 23u) & 255u);
    var mant = b & 0x7FFFFFu;
    if ex > 0 { mant = mant | 0x800000u; }
    let s = max(ex, 1) - 150 + i32(P.frac);
    if s >= 0 {
        let r = u32(s) % 12u;
        let d0 = u32(s) / 12u;
        let a0 = (mant << r) & 0xFFFu;
        let a1 = (mant >> (12u - r)) & 0xFFFu;
        let a2 = (mant >> (24u - r)) & 0xFFFu;
        if a0 != 0u && d0 < 8u { atomicAdd(&wg_digits[neg + d0], a0); }
        if a1 != 0u && d0 + 1u < 8u { atomicAdd(&wg_digits[neg + d0 + 1u], a1); }
        if a2 != 0u && d0 + 2u < 8u { atomicAdd(&wg_digits[neg + d0 + 2u], a2); }
    } else {
        let sh = u32(-s);
        if sh < 24u {
            let m2 = mant >> sh;
            let a0 = m2 & 0xFFFu;
            let a1 = (m2 >> 12u) & 0xFFFu;
            if a0 != 0u { atomicAdd(&wg_digits[neg], a0); }
            if a1 != 0u { atomicAdd(&wg_digits[neg + 1u], a1); }
        }
    }
}

// The digits of a workgroup, with the carries of its 12-bit digits, to
// `part`.
fn store_digits(wg: u32) {
    workgroupBarrier();
    if wg_lid == 0u {
        for (var h = 0u; h < 2u; h++) {
            var carry = 0u;
            for (var d = 0u; d < 8u; d++) {
                let v = atomicLoad(&wg_digits[h * 8u + d]) + carry;
                if d < 7u {
                    part[wg * 16u + h * 8u + d] = v & 0xFFFu;
                    carry = v >> 12u;
                } else {
                    part[wg * 16u + h * 8u + d] = v;
                }
            }
        }
    }
}

fn clear_digits(lid: u32) {
    wg_lid = lid;
    if lid < 16u { atomicStore(&wg_digits[lid], 0u); }
    workgroupBarrier();
}

// The area of the cells and the surface pressure: the mass of the air.
@compute @workgroup_size(256)
fn sum_mass(@builtin(local_invocation_id) lid: vec3<u32>, @builtin(workgroup_id) wid: vec3<u32>, @builtin(num_workgroups) nwg: vec3<u32>) {
    clear_digits(lid.x);
    for (var i = wid.x * 256u + lid.x; i < P.n; i += nwg.x * 256u) {
        let a = cA[i].misc.y;
        let hi = ps[i];
        let p = a * hi;
        add_fixed(p);
        add_fixed(fma(a, hi, -p));
        add_fixed(a * pslo[i]);
    }
    store_digits(wid.x);
}

fn term_cell_level(x: u32, which: u32) -> f32 {
    let l = P.l;
    let i = x / l;
    let k = x % l;
    let m = cA[i].misc.y * terms_of(k, ps[i]).x;
    if which == 0u {
        let v = rec_u_u(i, k);
        return m * 0.5 * dot(v, v);
    }
    if which == 1u { return m * CP * tabs(x, k); }
    if which == 2u { return m * cA[i].misc.w; }
    return m * q[x];
}

@compute @workgroup_size(256)
fn sum_kinetic(@builtin(local_invocation_id) lid: vec3<u32>, @builtin(workgroup_id) wid: vec3<u32>, @builtin(num_workgroups) nwg: vec3<u32>) {
    clear_digits(lid.x);
    for (var x = wid.x * 256u + lid.x; x < P.n * P.l; x += nwg.x * 256u) { add_fixed(term_cell_level(x, 0u)); }
    store_digits(wid.x);
}

@compute @workgroup_size(256)
fn sum_internal(@builtin(local_invocation_id) lid: vec3<u32>, @builtin(workgroup_id) wid: vec3<u32>, @builtin(num_workgroups) nwg: vec3<u32>) {
    clear_digits(lid.x);
    for (var x = wid.x * 256u + lid.x; x < P.n * P.l; x += nwg.x * 256u) { add_fixed(term_cell_level(x, 1u)); }
    store_digits(wid.x);
}

@compute @workgroup_size(256)
fn sum_potential(@builtin(local_invocation_id) lid: vec3<u32>, @builtin(workgroup_id) wid: vec3<u32>, @builtin(num_workgroups) nwg: vec3<u32>) {
    clear_digits(lid.x);
    for (var x = wid.x * 256u + lid.x; x < P.n * P.l; x += nwg.x * 256u) { add_fixed(term_cell_level(x, 2u)); }
    store_digits(wid.x);
}

@compute @workgroup_size(256)
fn sum_tracer(@builtin(local_invocation_id) lid: vec3<u32>, @builtin(workgroup_id) wid: vec3<u32>, @builtin(num_workgroups) nwg: vec3<u32>) {
    clear_digits(lid.x);
    for (var x = wid.x * 256u + lid.x; x < P.n * P.l; x += nwg.x * 256u) { add_fixed(term_cell_level(x, 3u)); }
    store_digits(wid.x);
}

// The sum of the values of `probe`, a buffer of `P.n * P.l` floats, for the tests.
@compute @workgroup_size(256)
fn sum_probe(@builtin(local_invocation_id) lid: vec3<u32>, @builtin(workgroup_id) wid: vec3<u32>, @builtin(num_workgroups) nwg: vec3<u32>) {
    clear_digits(lid.x);
    for (var i = wid.x * 256u + lid.x; i < P.n * P.l; i += nwg.x * 256u) { add_fixed(probe[i]); }
    store_digits(wid.x);
}

// The largest wind speed, as the largest square of the speed, by the bits of
// a positive float, which sort as integers.
@compute @workgroup_size(64)
fn max_wind(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = gid(id);
    if x >= P.n * P.l { return; }
    let v = rec_u_u(x / P.l, x % P.l);
    atomicMax(&wmax[0], bitcast<u32>(dot(v, v)));
}

// The digits of the workgroups added: 16 numbers.
@compute @workgroup_size(16)
fn sum_final(@builtin(local_invocation_id) lid: vec3<u32>) {
    var s = 0u;
    for (var w = 0u; w < P.nwg; w++) { s += part[w * 16u + lid.x]; }
    sum_out[lid.x] = s;
}

// The test of the compensated surface pressure: adds the increment
// `probe[0]` to the pair of each cell, `P.steps` times, as `new_ps` does.
@compute @workgroup_size(64)
fn ps_add_test(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = gid(id);
    let act = i < P.n;
    for (var s = 0u; s < P.steps; s++) {
        var inc = 0.0;
        var hi = 0.0;
        if act {
            inc = probe[0] + pslo[i];
            hi = ps[i];
            ps[i] = hi + inc;
        }
        storageBarrier();
        if act {
            pslo[i] = inc - (ps[i] - hi);
        }
        storageBarrier();
    }
}
