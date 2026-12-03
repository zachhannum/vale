// The transport of the mixing ratio: the third-order Runge-Kutta step of
// each level in the mass fluxes of the steps since the last move, with the
// quadratic reconstruction and the flux limiter that keeps the tracer mass
// positive, and the vertical transport in the columns.
//
// Each level takes `tr_sub[k]` sub-steps. A kernel of sub-step `SUB.s` does
// nothing for a level that has fewer.

@compute @workgroup_size(64)
fn tr_mass_copy(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = gid(id);
    if x >= P.n * P.l { return; }
    tr_mass[x] = terms[x].x;
}

@compute @workgroup_size(64)
fn tr_work_init(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = gid(id);
    if x >= P.n * P.l { return; }
    trw[x] = tr_mass[x];
}

@compute @workgroup_size(64)
fn tr_clear(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = gid(id);
    if x >= P.ne * P.l { return; }
    tr_flux[x] = 0.0;
}

var<workgroup> red: array<f32, 256>;

// The most sub-steps of a level: the largest outflow of a cell as a share of
// its mass, at most 0.8 in a sub-step.
@compute @workgroup_size(256)
fn tr_courant(@builtin(local_invocation_id) lid: vec3<u32>, @builtin(workgroup_id) wid: vec3<u32>) {
    let k = wid.x;
    let l = P.l;
    var worst = 0.0;
    for (var i = lid.x; i < P.n; i += 256u) {
        var out = 0.0;
        for (var q = 0u; q < 4u; q++) {
            out += max(cA[i].sl[q] * tr_flux[cA[i].edges[q] * l + k], 0.0);
        }
        worst = max(worst, out * P.dt / (cA[i].misc.y * P.a * tr_mass[i * l + k]));
    }
    red[lid.x] = worst;
    workgroupBarrier();
    for (var s = 128u; s > 0u; s = s >> 1u) {
        if lid.x < s { red[lid.x] = max(red[lid.x], red[lid.x + s]); }
        workgroupBarrier();
    }
    if lid.x == 0u {
        tr_sub[k] = min(max(1u, u32(ceil(red[0] / 0.8))), P.sub_max);
    }
}

// The start of a sub-step: the mass and the tracer mass.
@compute @workgroup_size(64)
fn tr_start(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = gid(id);
    if x >= P.n * P.l { return; }
    if SUB.s >= tr_sub[x % P.l] { return; }
    tm_st[x] = trw[x];
    tq_st[x] = trw[x] * q[x];
}

fn tr_q(c: u32, k: u32) -> f32 {
    let xc = c * P.l + k;
    return tq_src[xc] / tm_src[xc];
}

// The upwind flux and the antidiffusive flux of each edge.
@compute @workgroup_size(64)
fn tr_edge_flux(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = gid(id);
    if x >= P.ne * P.l { return; }
    let l = P.l;
    let e = x / l;
    let k = x % l;
    if SUB.s >= tr_sub[k] { return; }
    let fl = tr_flux[x];
    var side = 0u;
    if fl < 0.0 { side = 1u; }
    let c = eT[e].cv[side];
    let slot = eT[e].slot[side];
    let qc = tr_q(c, k);
    var v = qc;
    for (var j = 0u; j < 8u; j++) {
        let cj = qd[c].c[j / 4u][j % 4u];
        let w = qd[c].w[slot * 2u + j / 4u][j % 4u];
        v += w * (tr_q(cj, k) - qc);
    }
    tr_low[x] = fl * qc;
    tr_anti[x] = fl * v - fl * qc;
}

// The share of the antidiffusive outflow that each cell can give.
@compute @workgroup_size(64)
fn tr_ratio_cells(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = gid(id);
    if x >= P.n * P.l { return; }
    let l = P.l;
    let i = x / l;
    let k = x % l;
    let ns = tr_sub[k];
    if SUB.s >= ns { return; }
    let h = P.dt / f32(ns);
    var dl = 0.0;
    var out = 0.0;
    for (var q = 0u; q < 4u; q++) {
        let ex = cA[i].edges[q] * l + k;
        dl += cA[i].divw[q] * tr_low[ex];
        out += max(cA[i].sl[q] * tr_anti[ex], 0.0);
    }
    let mqp = tq_src[x] - h * dl * P.inv_a;
    out = out * (h / (cA[i].misc.y * P.a));
    let pos = max(mqp, 0.0);
    var ratio = 1.0;
    if out > pos { ratio = pos / out; }
    tr_mqp[x] = mqp;
    tr_ratio[x] = ratio;
}

// One forward step of the mass and the tracer mass: (mass, tracer mass).
fn tr_out(x: u32, h: f32) -> vec2<f32> {
    let l = P.l;
    let i = x / l;
    let k = x % l;
    var da = 0.0;
    var dm = 0.0;
    for (var q = 0u; q < 4u; q++) {
        let e = cA[i].edges[q];
        let ex = e * l + k;
        let an = tr_anti[ex];
        var side = 0u;
        if an < 0.0 { side = 1u; }
        let donor = eT[e].cv[side];
        da += cA[i].divw[q] * an * tr_ratio[donor * l + k];
        dm += cA[i].divw[q] * tr_flux[ex];
    }
    return vec2<f32>(tm_src[x] - h * dm * P.inv_a, tr_mqp[x] - h * da * P.inv_a);
}

@compute @workgroup_size(64)
fn tr_apply0(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = gid(id);
    if x >= P.n * P.l { return; }
    let ns = tr_sub[x % P.l];
    if SUB.s >= ns { return; }
    let o = tr_out(x, P.dt / f32(ns));
    tm_dst[x] = o.x;
    tq_dst[x] = o.y;
}

@compute @workgroup_size(64)
fn tr_apply1(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = gid(id);
    if x >= P.n * P.l { return; }
    let ns = tr_sub[x % P.l];
    if SUB.s >= ns { return; }
    let o = tr_out(x, P.dt / f32(ns));
    tm_dst[x] = 0.75 * tm_st[x] + 0.25 * o.x;
    tq_dst[x] = 0.75 * tq_st[x] + 0.25 * o.y;
}

@compute @workgroup_size(64)
fn tr_apply2(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = gid(id);
    if x >= P.n * P.l { return; }
    let ns = tr_sub[x % P.l];
    if SUB.s >= ns { return; }
    let o = tr_out(x, P.dt / f32(ns));
    let m = (tm_st[x] + 2.0 * o.x) / 3.0;
    trw[x] = m;
    q[x] = (tq_st[x] + 2.0 * o.y) / 3.0 / m;
}

@compute @workgroup_size(64)
fn tr_divf(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = gid(id);
    if x >= P.n * P.l { return; }
    let l = P.l;
    let i = x / l;
    let k = x % l;
    var d = 0.0;
    for (var qq = 0u; qq < 4u; qq++) {
        d += cA[i].divw[qq] * tr_flux[cA[i].edges[qq] * l + k];
    }
    td[x] = d * P.inv_a;
}

var<workgroup> shq: array<f32, 32>;
var<workgroup> shm: array<f32, 32>;
var<workgroup> shf: array<f32, 32>;
var<workgroup> shc: array<f32, 32>;
var<workgroup> shn: u32;

// The vertical transport of each column with the mass flux between the
// levels, in sub-steps of at most 0.9 of the mass of a level. A negative
// value borrows from the level below.
@compute @workgroup_size(32)
fn tr_vert(@builtin(local_invocation_id) lid: vec3<u32>, @builtin(workgroup_id) wid: vec3<u32>) {
    let i = col_of(wid);
    if i >= P.n { return; }
    let l = P.l;
    let k = lid.x;
    let act = k < l;
    let x = i * l + k;
    var m = 1.0;
    var qq = 0.0;
    var dv = 0.0;
    var bu = 0.0;
    var bd = 0.0;
    if act {
        m = trw[x];
        qq = q[x];
        dv = td[x];
        bu = lv0(k).y;
        bd = lv0(k).w;
    }
    let incl = scan_incl(k, dv);
    var excl = 0.0;
    if k > 0u { excl = sc0[k - 1u]; }
    let total = sc0[l - 1u];
    var mu = 0.0;
    var md = 0.0;
    if act {
        if k > 0u { mu = bu * total - excl; }
        if k + 1u < l { md = bd * total - incl; }
    }
    var c = 0.0;
    if act { c = max(abs(mu), abs(md)) * P.dt / m; }
    shc[k] = c;
    workgroupBarrier();
    for (var s = 16u; s > 0u; s = s >> 1u) {
        if k < s { shc[k] = max(shc[k], shc[k + s]); }
        workgroupBarrier();
    }
    if k == 0u { shn = min(max(1u, u32(ceil(shc[0] / 0.9))), 4096u); }
    let nsub = workgroupUniformLoad(&shn);
    let h = P.dt / f32(nsub);
    for (var s = 0u; s < nsub; s++) {
        shq[k] = qq;
        workgroupBarrier();
        var fq = 0.0;
        if act && k >= 1u {
            var upwind = qq;
            if mu > 0.0 { upwind = shq[k - 1u]; }
            fq = mu * upwind;
        }
        shf[k] = fq;
        workgroupBarrier();
        var fnext = 0.0;
        if act && k + 1u < l { fnext = shf[k + 1u]; }
        if act {
            let mq = m * qq - h * (fnext - fq);
            m -= h * (md - mu);
            qq = mq / m;
        }
        workgroupBarrier();
    }
    shq[k] = qq;
    shm[k] = m;
    workgroupBarrier();
    if k == 0u {
        for (var kk = 0u; kk < l; kk++) {
            if shq[kk] < 0.0 {
                if kk + 1u < l { shq[kk + 1u] += shq[kk] * shm[kk] / shm[kk + 1u]; }
                shq[kk] = 0.0;
            }
        }
    }
    workgroupBarrier();
    if act {
        trw[x] = m;
        q[x] = shq[k];
    }
}
