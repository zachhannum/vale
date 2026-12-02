// The kernels of one step of the dry core: the tendency, the slow terms,
// the predictor, the update, the damping, and the forcing of Held and Suarez.
// Each kernel has the name of its phase in `docs`: see `core/step.rs`.

// ---------------------------------------------------------------- tendency

// (dp, lambda, alpha, p_up) of each cell-level.
@compute @workgroup_size(64)
fn terms_cells(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = gid(id);
    if x >= P.n * P.l { return; }
    terms[x] = terms_of(x % P.l, ps[x / P.l]);
}

// The vector of each cell from the covariant winds, as `covariant_to_cells`.
@compute @workgroup_size(64)
fn vbase_cells(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = gid(id);
    if x >= P.n * P.l { return; }
    vbase[x] = vec4<f32>(rec_u_u(x / P.l, x % P.l), 0.0);
}

fn vcorr(x: u32, ps_: u32) -> vec3<f32> {
    let i = x / P.l;
    let k = x % P.l;
    var vi = vbase[x].xyz;
    if ps_ == 1u { vi = vp[x].xyz; }
    var acc = vbase[x].xyz;
    for (var q = 0u; q < 4u; q++) {
        let nx = cA[i].nbr[q] * P.l + k;
        var nv = vbase[nx].xyz;
        if ps_ == 1u { nv = vp[nx].xyz; }
        let d = nv - vi;
        acc.x -= dot(cC[i].m[q * 3u].xyz, d);
        acc.y -= dot(cC[i].m[q * 3u + 1u].xyz, d);
        acc.z -= dot(cC[i].m[q * 3u + 2u].xyz, d);
    }
    return acc;
}

@compute @workgroup_size(64)
fn vcorr1(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = gid(id);
    if x >= P.n * P.l { return; }
    vp[x] = vec4<f32>(vcorr(x, 0u), 0.0);
}

// The second correction. The fourth component is the kinetic energy.
@compute @workgroup_size(64)
fn vcorr2(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = gid(id);
    if x >= P.n * P.l { return; }
    let v = vcorr(x, 1u);
    vf[x] = vec4<f32>(v, 0.5 * dot(v, v));
}

// The winds, the mass flux, and the temperature at the edges.
@compute @workgroup_size(64)
fn edge_diag(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = gid(id);
    if x >= P.ne * P.l { return; }
    let l = P.l;
    let e = x / l;
    let k = x % l;
    let s = eT[e].s.xyz;
    let tv = eT[e].t.xyz;
    var along = 0.0;
    var shift = 0.0;
    var mass = 0.0;
    var tt = 0.0;
    for (var j = 0u; j < 10u; j++) {
        let c = eM[e].c[j / 4u][j % 4u];
        let wm = eM[e].mw[j / 4u][j % 4u];
        let wg = eM[e].gw[j / 4u][j % 4u];
        let xc = c * l + k;
        let v = vf[xc].xyz;
        along += wm * dot(v, s);
        shift += wg * dot(v, tv);
        mass += wm * terms[xc].x;
        tt += wm * tabs(xc, k);
    }
    let ue = u[x];
    let unw = (ue - eT[e].a.z * along) * eT[e].a.y;
    let flux = mass * unw;
    edd[x] = vec4<f32>(flux, flux * tt, unw, ue + shift);
    let c1 = eT[e].cv.x;
    let c2 = eT[e].cv.y;
    un_cur[x] = normal_plain(e, k, ue, vbase[c1 * l + k].xyz, vbase[c2 * l + k].xyz);
}

// The potential vorticity at the vertices.
@compute @workgroup_size(64)
fn vert_diag(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = gid(id);
    if x >= P.nv * P.l { return; }
    let l = P.l;
    let v = x / l;
    let k = x % l;
    var z = 0.0;
    var d = 0.0;
    for (var j = 0u; j < 4u; j++) {
        z += vT[v].circ[j] * edd[vT[v].e[j] * l + k].w;
        d += vT[v].w[j] * terms[vT[v].c[j] * l + k].x;
    }
    qv[x] = (z * P.inv_a + vT[v].f.x) / d;
}

// The mass divergence, the vector of the flux, and the horizontal part of
// the temperature tendency.
@compute @workgroup_size(64)
fn cell_div(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = gid(id);
    if x >= P.n * P.l { return; }
    let l = P.l;
    let i = x / l;
    let k = x % l;
    var m = 0.0;
    var ft = 0.0;
    var fc = vec3<f32>(0.0);
    for (var q = 0u; q < 4u; q++) {
        let ex = edd[cA[i].edges[q] * l + k];
        let w = cA[i].divw[q];
        m += w * ex.x;
        ft += w * ex.y;
        fc += cB[i].rn[q].xyz * ex.x;
    }
    m *= P.inv_a;
    divf[x] = m;
    fcell[x] = vec4<f32>(fc, 0.0);
    nt[x] = -(ft * P.inv_a - tabs(x, k) * m) / terms[x].x;
}

// The columns: the surface pressure tendency, the geopotential, omega / p,
// and the vertical mass flux through the two interfaces of each level.
@compute @workgroup_size(32)
fn columns(@builtin(local_invocation_id) lid: vec3<u32>, @builtin(workgroup_id) wid: vec3<u32>) {
    let i = col_of(wid);
    if i >= P.n { return; }
    let l = P.l;
    let k = lid.x;
    let act = k < l;
    let x = i * l + k;
    var m = 0.0;
    var tm = vec4<f32>(1.0, 0.0, 0.0, 0.0);
    var tk = 0.0;
    var vgs = 0.0;
    if act {
        m = divf[x];
        tm = terms[x];
        tk = tdev(x, k);
        for (var q = 0u; q < 4u; q++) {
            let e = cA[i].edges[q];
            let pe = 0.5 * (ps[eT[e].cv.x] + ps[eT[e].cv.y]);
            vgs += cA[i].divw[q] * (pe - ps[i]) * edd[e * l + k].z;
        }
        vgs *= P.inv_a;
    }
    let incl = scan_incl(k, m);
    var above = 0.0;
    if k > 0u { above = sc0[k - 1u]; }
    let total = sc0[l - 1u];
    let dps = -total;
    var omp = 0.0;
    if act {
        let l1 = lv1(k);
        omp = -(tm.y * above + tm.z * m) / tm.x
            + (l1.y + l1.z / tm.x * tm.y) / tm.x * vgs;
    }
    // The geopotential less that of the reference profile at the level,
    // from the ground up.
    var pos = k;
    var lt = 0.0;
    if act {
        pos = l - 1u - k;
        lt = R_GAS * tk * tm.y;
    }
    let sfx = scan_incl(pos, lt);
    var below = 0.0;
    if act && k + 1u < l {
        below = sc0[pos - 1u];
    }
    if act {
        let base = cA[i].misc.w - ref_phi(log(ps[i] / P.ref_p0));
        let phi = base + below + tm.z * R_GAS * tk;
        let l0 = lv0(k);
        var mdn = 0.0;
        if k + 1u < l {
            mdn = -l0.w * dps - incl;
        }
        let mup = -l0.y * dps - above;
        cc[x] = vec4<f32>(phi, omp, mup, mdn);
        if k == 0u { dpsdt[i] = dps; }
    }
}

// The tendency of the wind.
@compute @workgroup_size(64)
fn tend_u(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = gid(id);
    if x >= P.ne * P.l { return; }
    let l = P.l;
    let e = x / l;
    let k = x % l;
    let c1 = eT[e].cv.x;
    let c2 = eT[e].cv.y;
    let x1 = c1 * l + k;
    let x2 = c2 * l + k;
    let inv_d = eT[e].a.x * P.inv_a;
    let qe = 0.5 * (qv[eT[e].cv.z * l + k] + qv[eT[e].cv.w * l + k]);
    // The tangential mass flux from the antisymmetric weights of the mesh.
    var tend = 0.0;
    for (var j = 0u; j < 6u; j++) {
        let e2 = eM[e].ce[j / 4u][j % 4u];
        let q2 = 0.5 * (qv[eT[e2].cv.z * l + k] + qv[eT[e2].cv.w * l + k]);
        tend += eM[e].cw[j / 4u][j % 4u] * 0.5 * (qe + q2) * edd[e2 * l + k].x;
    }
    let b1 = vf[x1].w + cc[x1].x;
    let b2 = vf[x2].w + cc[x2].x;
    // -R T δ ln p of the deviation from the reference profile, with
    // δ ln p_{k+1/2} from B_{k+1/2} times the difference of the surface
    // pressures, with no cancellation.
    let tbar = 0.5 * (tdev(x1, k) + tdev(x2, k));
    let t1 = terms[x1];
    let t2 = terms[x2];
    let inv_dp = 1.0 / (0.5 * (t1.x + t2.x));
    let dps_e = ps[c2] - ps[c1];
    let dl = log1p_(lv0(k).w * dps_e / (t1.w + t1.x)) - (t2.z - t1.z);
    let force = -R_GAS * tbar * dl;
    tend = tend - (b2 - b1) * inv_d + force * inv_d;
    let ue = u[x];
    var adv = 0.0;
    if k + 1u < l {
        adv += 0.5 * (cc[x1].w + cc[x2].w) * (u[x + 1u] - ue);
    }
    if k > 0u {
        adv += 0.5 * (cc[x1].z + cc[x2].z) * (ue - u[x - 1u]);
    }
    tend -= adv * (0.5 * inv_dp);
    nu[x] = tend;
}

// The tendency of the temperature, with the vertical advection and the
// pressure work.
@compute @workgroup_size(64)
fn tend_t(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = gid(id);
    if x >= P.n * P.l { return; }
    let l = P.l;
    let k = x % l;
    let ti = tabs(x, k);
    let inv_dp = 1.0 / terms[x].x;
    var vadv = 0.0;
    if k + 1u < l {
        vadv += cc[x].w * (tabs(x + 1u, k + 1u) - ti);
    }
    if k > 0u {
        vadv += cc[x].z * (ti - tabs(x - 1u, k - 1u));
    }
    nt[x] = nt[x] - vadv * (0.5 * inv_dp) + KAPPA * ti * cc[x].y;
}

// ---------------------------------------------------------------- slow terms

// G = R T_r (ps - p_0) / p_r + sum_j gamma_kj (T_j - T_r), from a surface
// pressure and a temperature, with p_0 the reference pressure of the levels.
fn g_of(i: u32, k: u32, s: f32, tsrc: u32) -> f32 {
    let l = P.l;
    var sum = P.rtr * (s - P.p_ref);
    for (var j = 0u; j < l; j++) {
        var tv = t[i * l + j];
        if tsrc == 1u { tv = tstar[i * l + j]; }
        sum += imp[k * l + j] * (tv + lv2(j).y);
    }
    return sum;
}

@compute @workgroup_size(64)
fn lin_g(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = gid(id);
    if x >= P.n * P.l { return; }
    let i = x / P.l;
    g[x] = g_of(i, x % P.l, ps[i], 0u);
}

@compute @workgroup_size(64)
fn lin_div(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = gid(id);
    if x >= P.n * P.l { return; }
    let l = P.l;
    let i = x / l;
    let k = x % l;
    var d = 0.0;
    for (var q = 0u; q < 4u; q++) {
        d += cA[i].divw[q] * un_cur[cA[i].edges[q] * l + k];
    }
    dd[x] = d * P.inv_a;
}

@compute @workgroup_size(64)
fn slow_edges(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = gid(id);
    if x >= P.ne * P.l { return; }
    let l = P.l;
    let e = x / l;
    let k = x % l;
    let lu = -(g[eT[e].cv.y * l + k] - g[eT[e].cv.x * l + k]) * (eT[e].a.x * P.inv_a);
    lin_u_cur[x] = lu;
    slow_u0[x] = nu[x] - lu;
    slow_f0[x] = edd[x].x - lv1(k).w * un_cur[x];
}

@compute @workgroup_size(64)
fn slow_cells(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = gid(id);
    if x >= P.n * P.l { return; }
    let l = P.l;
    let i = x / l;
    let k = x % l;
    var lt = 0.0;
    for (var j = 0u; j < l; j++) {
        lt -= imp[l * l + k * l + j] * dd[i * l + j];
    }
    lin_t_cur[x] = lt;
    slow_t0[x] = nt[x] - lt;
}

// ---------------------------------------------------------------- predictor

@compute @workgroup_size(64)
fn star_u(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = gid(id);
    if x >= P.ne * P.l { return; }
    let su = P.w0 * slow_u0[x] + P.w1 * slow_u1[x] + P.w2 * slow_u2[x];
    var lin = lin_u_old[x];
    if P.trap != 0u { lin = lin_u_cur[x]; }
    ustar[x] = u[x] + P.dt * (su + P.old * lin);
}

@compute @workgroup_size(64)
fn star_f(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = gid(id);
    if x >= P.ne * P.l { return; }
    let k = x % P.l;
    let sf = P.w0 * slow_f0[x] + P.w1 * slow_f1[x] + P.w2 * slow_f2[x];
    var uo = un_old[x];
    if P.trap != 0u { uo = un_cur[x]; }
    fstar[x] = sf + P.old * lv1(k).w * uo;
}

@compute @workgroup_size(64)
fn star_cells(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = gid(id);
    if x >= P.n * P.l { return; }
    let st = P.w0 * slow_t0[x] + P.w1 * slow_t1[x] + P.w2 * slow_t2[x];
    var lin = lin_t_old[x];
    if P.trap != 0u { lin = lin_t_cur[x]; }
    tstar[x] = t[x] + P.dt * (st + P.old * lin);
}

// The sum over the levels of the mass flux of each edge.
@compute @workgroup_size(64)
fn fsum_star(@builtin(global_invocation_id) id: vec3<u32>) {
    let e = gid(id);
    if e >= P.ne { return; }
    var s = 0.0;
    for (var k = 0u; k < P.l; k++) { s += fstar[e * P.l + k]; }
    fsum[e] = s;
}

@compute @workgroup_size(64)
fn fsum_new(@builtin(global_invocation_id) id: vec3<u32>) {
    let e = gid(id);
    if e >= P.ne { return; }
    var s = 0.0;
    for (var k = 0u; k < P.l; k++) { s += feff[e * P.l + k]; }
    fsum[e] = s;
}

@compute @workgroup_size(64)
fn star_ps(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = gid(id);
    if i >= P.n { return; }
    var d = 0.0;
    for (var q = 0u; q < 4u; q++) { d += cA[i].divw[q] * fsum[cA[i].edges[q]]; }
    psstar[i] = ps[i] - P.dt * d * P.inv_a;
}

@compute @workgroup_size(64)
fn star_g(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = gid(id);
    if x >= P.n * P.l { return; }
    let i = x / P.l;
    gstar[x] = g_of(i, x % P.l, psstar[i], 1u);
}

// The vector of each cell from the covariant wind of a generic source, in
// `vcov`: the fourth component is the kinetic energy.
fn cov_body(x: u32, which: u32) -> vec4<f32> {
    let i = x / P.l;
    let k = x % P.l;
    var v = rec_u_u(i, k);
    if which == 0u { v = rec_u_ustar(i, k); }
    if which == 2u { v = rec_u_e2(i, k); }
    return vec4<f32>(v, 0.5 * dot(v, v));
}

@compute @workgroup_size(64)
fn cov_star(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = gid(id);
    if x >= P.n * P.l { return; }
    vcov[x] = cov_body(x, 0u);
}

@compute @workgroup_size(64)
fn cov_new(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = gid(id);
    if x >= P.n * P.l { return; }
    vcov[x] = cov_body(x, 1u);
}

@compute @workgroup_size(64)
fn cov_d0(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = gid(id);
    if x >= P.n * P.l { return; }
    let v = cov_body(x, 1u);
    vcov[x] = v;
    ke0[x] = v.w;
}

@compute @workgroup_size(64)
fn cov_e2(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = gid(id);
    if x >= P.n * P.l { return; }
    vcov[x] = cov_body(x, 2u);
}

// The divergence of the normal wind of a source and the vectors in `vcov`.
fn div_body(x: u32, which: u32) -> f32 {
    let l = P.l;
    let i = x / l;
    let k = x % l;
    var d = 0.0;
    for (var q = 0u; q < 4u; q++) {
        let e = cA[i].edges[q];
        let c1 = eT[e].cv.x;
        let c2 = eT[e].cv.y;
        let ue = usrc(which, e * l + k);
        d += cA[i].divw[q] * normal_plain(e, k, ue, vcov[c1 * l + k].xyz, vcov[c2 * l + k].xyz);
    }
    return d * P.inv_a;
}

@compute @workgroup_size(64)
fn div_star(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = gid(id);
    if x >= P.n * P.l { return; }
    dstar[x] = div_body(x, 0u);
}

@compute @workgroup_size(64)
fn div_new(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = gid(id);
    if x >= P.n * P.l { return; }
    dnew[x] = div_body(x, 1u);
}

@compute @workgroup_size(64)
fn div_d1(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = gid(id);
    if x >= P.n * P.l { return; }
    dcd[x] = div_body(x, 1u);
}

@compute @workgroup_size(64)
fn div_d2(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = gid(id);
    if x >= P.n * P.l { return; }
    dcd[x] = div_body(x, 2u);
}

// The right-hand side of each mode: E^-1 (G* - beta lambda_m D*).
@compute @workgroup_size(64)
fn star_rhs(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = gid(id);
    if x >= P.n * P.g { return; }
    let l = P.l;
    let i = x / P.g;
    let gr = x % P.g;
    var r = vec4<f32>(0.0);
    for (var c = 0u; c < 4u; c++) {
        let m = gr * 4u + c;
        if m < l {
            let ed = P.beta * imp[4u * l * l + m];
            var s = 0.0;
            for (var k = 0u; k < l; k++) {
                let ei = imp[3u * l * l + m * l + k];
                s += ei * gstar[i * l + k] - ei * ed * dstar[i * l + k];
            }
            r[c] = s;
        }
    }
    rho[x] = r;
}

// ---------------------------------------------------------------- update

@compute @workgroup_size(64)
fn back_g(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = gid(id);
    if x >= P.n * P.l { return; }
    let l = P.l;
    let i = x / l;
    let k = x % l;
    var s = 0.0;
    for (var m = 0u; m < l; m++) {
        s += imp[2u * l * l + k * l + m] * modes[i * P.g + m / 4u][m % 4u];
    }
    gnew[x] = s;
}

@compute @workgroup_size(64)
fn new_u(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = gid(id);
    if x >= P.ne * P.l { return; }
    let l = P.l;
    let e = x / l;
    let k = x % l;
    let grad = (gnew[eT[e].cv.y * l + k] - gnew[eT[e].cv.x * l + k]) * (eT[e].a.x * P.inv_a);
    u[x] = ustar[x] - P.beta * grad;
}

// The effective mass flux of the step, which the tracers add up.
@compute @workgroup_size(64)
fn new_feff(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = gid(id);
    if x >= P.ne * P.l { return; }
    let l = P.l;
    let e = x / l;
    let k = x % l;
    let c1 = eT[e].cv.x;
    let c2 = eT[e].cv.y;
    let un = normal_plain(e, k, u[x], vcov[c1 * l + k].xyz, vcov[c2 * l + k].xyz);
    let f = fstar[x] + P.bco * lv1(k).w * un;
    feff[x] = f;
    tr_flux[x] += f;
}

@compute @workgroup_size(64)
fn new_t(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = gid(id);
    if x >= P.n * P.l { return; }
    let l = P.l;
    let i = x / l;
    let k = x % l;
    var s = tstar[x];
    for (var j = 0u; j < l; j++) {
        s -= P.beta * imp[l * l + k * l + j] * dnew[i * l + j];
    }
    t[x] = s;
}

// The surface pressure from the sum of the mass fluxes, in a compensated
// pair. The new value goes through memory and a barrier, so that the compiler
// cannot simplify `inc - (hi + inc - hi)` to 0.
@compute @workgroup_size(64)
fn new_ps(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = gid(id);
    let act = i < P.n;
    var inc = 0.0;
    var hi = 0.0;
    if act {
        var d = 0.0;
        for (var q = 0u; q < 4u; q++) { d += cA[i].divw[q] * fsum[cA[i].edges[q]]; }
        inc = -P.dt * d * P.inv_a + pslo[i];
        hi = ps[i];
        ps[i] = hi + inc;
    }
    storageBarrier();
    if act {
        pslo[i] = inc - (ps[i] - hi);
    }
}

// ---------------------------------------------------------------- damping

@compute @workgroup_size(64)
fn zeta_d1(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = gid(id);
    if x >= P.nv * P.l { return; }
    let l = P.l;
    let v = x / l;
    let k = x % l;
    var z = 0.0;
    for (var j = 0u; j < 4u; j++) { z += vT[v].circ[j] * u[vT[v].e[j] * l + k]; }
    zv[x] = z * P.inv_a;
}

@compute @workgroup_size(64)
fn zeta_d2(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = gid(id);
    if x >= P.nv * P.l { return; }
    let l = P.l;
    let v = x / l;
    let k = x % l;
    var z = 0.0;
    for (var j = 0u; j < 4u; j++) { z += vT[v].circ[j] * e2[vT[v].e[j] * l + k]; }
    zv[x] = z * P.inv_a;
}

// The divergent and the rotational parts of the Laplacian of the wind.
fn lap_parts(x: u32) -> vec2<f32> {
    let l = P.l;
    let e = x / l;
    let k = x % l;
    let dv = (dcd[eT[e].cv.y * l + k] - dcd[eT[e].cv.x * l + k]) * (eT[e].a.x * P.inv_a);
    let rt = (zv[eT[e].cv.w * l + k] - zv[eT[e].cv.z * l + k]) * (eT[e].b.z * P.inv_a);
    return vec2<f32>(dv, rt);
}

@compute @workgroup_size(64)
fn lap_e2(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = gid(id);
    if x >= P.ne * P.l { return; }
    let p = lap_parts(x);
    e2[x] = p.x + p.y;
}

@compute @workgroup_size(64)
fn apply_u(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = gid(id);
    if x >= P.ne * P.l { return; }
    let p = lap_parts(x);
    u[x] -= P.h * P.nu4 * (P.fdiv * p.x + p.y);
}

// The temperature of cell i at level k less the reference profile, plus
// the mean temperature of the level.
fn t_damped(i: u32, k: u32) -> f32 {
    let r = ref_t(x_full(terms_of(k, ps[i])));
    return t[i * P.l + k] - (r - lv2(k).x);
}

fn lap_cell(i: u32, k: u32, src: u32) -> f32 {
    let l = P.l;
    var ti = 0.0;
    if src == 0u { ti = t_damped(i, k); }
    if src == 1u { ti = lapt[i * l + k]; }
    var s = 0.0;
    for (var q = 0u; q < 4u; q++) {
        let nb = cA[i].nbr[q];
        let nx = nb * l + k;
        var tn = 0.0;
        if src == 0u { tn = t_damped(nb, k); }
        if src == 1u { tn = lapt[nx]; }
        s += cA[i].lapw[q] * (tn - ti);
    }
    return s * (cA[i].misc.x * P.inv_a * P.inv_a);
}

@compute @workgroup_size(64)
fn lap_t1(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = gid(id);
    if x >= P.n * P.l { return; }
    lapt[x] = lap_cell(x / P.l, x % P.l, 0u);
}

@compute @workgroup_size(64)
fn lap_t2(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = gid(id);
    if x >= P.n * P.l { return; }
    t[x] -= P.h * P.nu4 * lap_cell(x / P.l, x % P.l, 1u);
}

// The sponge on the wind of the top level.
@compute @workgroup_size(64)
fn sponge_u(@builtin(global_invocation_id) id: vec3<u32>) {
    let e = gid(id);
    if e >= P.ne { return; }
    u[e * P.l] *= P.sponge;
}

// The heat of the kinetic energy that the damping removed.
@compute @workgroup_size(64)
fn heat_t(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = gid(id);
    if x >= P.n * P.l { return; }
    t[x] += (ke0[x] - vcov[x].w) / CP;
}

// ---------------------------------------------------------------- Held and Suarez

fn hs_sigma(k: u32, s: f32) -> f32 {
    let tm = terms_of(k, s);
    return (tm.w + 0.5 * tm.x) / s;
}

@compute @workgroup_size(64)
fn hs_t(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = gid(id);
    if x >= P.n * P.l { return; }
    let i = x / P.l;
    let k = x % P.l;
    let s = ps[i];
    let sg = hs_sigma(k, s);
    let p = sg * s;
    let lat = cA[i].misc.z;
    let sn = sin(lat);
    let cs = cos(lat);
    let w = max((sg - P.hs_sb) / (1.0 - P.hs_sb), 0.0);
    let rate = P.hs_ka + (P.hs_ks - P.hs_ka) * w * cs * cs * cs * cs;
    let pr = p / P.hs_p0;
    var eq = (315.0 - P.hs_dt * sn * sn - P.hs_dth * log(pr) * cs * cs) * pow(pr, P.kappa);
    eq = max(eq, P.hs_tmin);
    let tm = lv2(k).x;
    let tn = (t[x] + tm + P.dt * rate * eq) / (1.0 + P.dt * rate);
    t[x] = tn - tm;
}

@compute @workgroup_size(64)
fn hs_u(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = gid(id);
    if x >= P.ne * P.l { return; }
    let l = P.l;
    let e = x / l;
    let k = x % l;
    let sg = 0.5 * (hs_sigma(k, ps[eT[e].cv.x]) + hs_sigma(k, ps[eT[e].cv.y]));
    let fr = P.hs_kf * max((sg - P.hs_sb) / (1.0 - P.hs_sb), 0.0);
    u[x] = u[x] / (1.0 + P.dt * fr);
}
