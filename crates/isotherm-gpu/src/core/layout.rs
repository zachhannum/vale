//! The buffers of the core and the roles that the kernels name them by.
//!
//! The WGSL of the kernels declares one global for each role, and the
//! binding of a role is its place in [`roles`]. A role is a buffer, or a
//! buffer that changes with the step (the history of the slow terms), or
//! with the stage of the tracer. [`physical`] gives the buffer of a role.

/// The element of a buffer in WGSL.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ty {
    F32,
    Vec4,
    U32,
    Atomic,
    /// A struct of the shader, with its size in bytes.
    Struct(&'static str, usize),
}

impl Ty {
    pub fn bytes(self) -> usize {
        match self {
            Ty::F32 | Ty::U32 | Ty::Atomic => 4,
            Ty::Vec4 => 16,
            Ty::Struct(_, b) => b,
        }
    }

    fn wgsl(self) -> String {
        match self {
            Ty::F32 => "f32".into(),
            Ty::Vec4 => "vec4<f32>".into(),
            Ty::U32 => "u32".into(),
            Ty::Atomic => "atomic<u32>".into(),
            Ty::Struct(s, _) => s.into(),
        }
    }
}

/// The number of elements of a buffer.
#[derive(Clone, Copy, Debug)]
pub enum Sz {
    /// One for each cell.
    C,
    /// One for each cell and level.
    CL,
    /// One for each edge.
    E,
    /// One for each edge and level.
    EL,
    /// One for each vertex.
    V,
    /// One for each vertex and level.
    VL,
    /// One for each cell and group of 4 modes.
    CG,
    /// A multiple of the number of levels.
    L(usize),
    /// The matrices and the eigenvalues of the implicit step.
    Imp,
    /// A fixed number.
    N(usize),
}

pub const PART: usize = 64 * 16;

use Sz::*;
use Ty::*;

/// The sizes of the mesh counts that the buffers depend on.
#[derive(Clone, Copy, Debug)]
pub struct Counts {
    pub cells: usize,
    pub edges: usize,
    pub verts: usize,
    pub levels: usize,
    pub groups: usize,
}

impl Sz {
    pub fn count(self, c: &Counts) -> usize {
        match self {
            C => c.cells,
            CL => c.cells * c.levels,
            E => c.edges,
            EL => c.edges * c.levels,
            V => c.verts,
            VL => c.verts * c.levels,
            CG => c.cells * c.groups,
            L(m) => c.levels * m,
            Imp => 4 * c.levels * c.levels + c.levels,
            N(n) => n,
        }
    }
}

/// The buffers of the core: name, element, and size.
pub const BUFFERS: &[(&str, Ty, Sz)] = &[
    // The state.
    ("ps", F32, C),
    ("pslo", F32, C),
    ("u", F32, EL),
    ("t", F32, CL),
    ("q", F32, CL),
    // The tables of the mesh and of the levels.
    ("cA", Struct("CellA", 96), C),
    ("cB", Struct("CellB", 128), C),
    ("cC", Struct("CellC", 192), C),
    ("qd", Struct("QuadT", 160), C),
    ("eT", Struct("EdgeT", 112), E),
    ("eM", Struct("EdgeM", 208), E),
    ("vT", Struct("VertT", 80), V),
    ("lev", Vec4, L(3)),
    ("imp", F32, Imp),
    // The tendency.
    ("terms", Vec4, CL),
    ("vbase", Vec4, CL),
    ("vp", Vec4, CL),
    ("vf", Vec4, CL),
    ("vcov", Vec4, CL),
    ("fcell", Vec4, CL),
    ("cc", Vec4, CL),
    ("edd", Vec4, EL),
    ("qv", F32, VL),
    ("divf", F32, CL),
    ("dpsdt", F32, C),
    ("nu", F32, EL),
    ("nt", F32, CL),
    ("g", F32, CL),
    ("dd", F32, CL),
    // The history of the linear terms and the normal wind, two buffers each.
    ("lin_u_p0", F32, EL),
    ("lin_u_p1", F32, EL),
    ("lin_t_p0", F32, CL),
    ("lin_t_p1", F32, CL),
    ("un_p0", F32, EL),
    ("un_p1", F32, EL),
    // The slow terms of the last three steps.
    ("slow_u_p0", F32, EL),
    ("slow_u_p1", F32, EL),
    ("slow_u_p2", F32, EL),
    ("slow_t_p0", F32, CL),
    ("slow_t_p1", F32, CL),
    ("slow_t_p2", F32, CL),
    ("slow_f_p0", F32, EL),
    ("slow_f_p1", F32, EL),
    ("slow_f_p2", F32, EL),
    // The predictor and the update.
    ("ustar", F32, EL),
    ("tstar", F32, CL),
    ("fstar", F32, EL),
    ("fsum", F32, E),
    ("psstar", F32, C),
    ("gstar", F32, CL),
    ("dstar", F32, CL),
    ("rho", Vec4, CG),
    ("modes", Vec4, CG),
    ("gnew", F32, CL),
    ("dnew", F32, CL),
    ("feff", F32, EL),
    // The damping.
    ("ke0", F32, CL),
    ("dcd", F32, CL),
    ("zv", F32, VL),
    ("e2", F32, EL),
    ("lapt", F32, CL),
    // The tracer.
    ("tr_flux", F32, EL),
    ("tr_mass", F32, CL),
    ("trw", F32, CL),
    ("trs_m", F32, CL),
    ("trs_q", F32, CL),
    ("tra_m", F32, CL),
    ("tra_q", F32, CL),
    ("trb_m", F32, CL),
    ("trb_q", F32, CL),
    ("tr_anti", F32, EL),
    ("tr_low", F32, EL),
    ("tr_ratio", F32, CL),
    ("tr_mqp", F32, CL),
    ("td", F32, CL),
    ("tr_sub", U32, L(1)),
    // The sums.
    ("part", U32, N(PART)),
    ("sum_out", U32, N(16)),
    ("wmax", Atomic, N(4)),
    ("probe", F32, CL),
];

/// The roles that name a buffer of [`BUFFERS`] by another name. The buffer
/// depends on the variant: see [`physical`].
pub const ALIASES: &[(&str, Ty)] = &[
    ("slow_u0", F32),
    ("slow_u1", F32),
    ("slow_u2", F32),
    ("slow_t0", F32),
    ("slow_t1", F32),
    ("slow_t2", F32),
    ("slow_f0", F32),
    ("slow_f1", F32),
    ("slow_f2", F32),
    ("lin_u_cur", F32),
    ("lin_u_old", F32),
    ("lin_t_cur", F32),
    ("lin_t_old", F32),
    ("un_cur", F32),
    ("un_old", F32),
    ("tm_src", F32),
    ("tq_src", F32),
    ("tm_dst", F32),
    ("tq_dst", F32),
    ("tm_st", F32),
    ("tq_st", F32),
];

/// The buffers that only a role can name.
fn hidden(name: &str) -> bool {
    [
        "slow_", "lin_u_p", "lin_t_p", "un_p", "trs_", "tra_", "trb_",
    ]
    .iter()
    .any(|p| name.starts_with(p))
        && !name.starts_with("slow_u0")
}

/// The roles, in the order of their bindings. Binding 0 is the parameters
/// and binding 1 the index of the sub-step.
pub fn roles() -> Vec<(&'static str, Ty)> {
    let mut v: Vec<(&'static str, Ty)> = BUFFERS
        .iter()
        .filter(|(n, _, _)| !hidden(n))
        .map(|(n, t, _)| (*n, *t))
        .collect();
    v.extend_from_slice(ALIASES);
    v
}

/// The binding of a role.
pub fn binding_of(roles: &[(&'static str, Ty)], name: &str) -> Option<u32> {
    roles
        .iter()
        .position(|(n, _)| *n == name)
        .map(|p| p as u32 + 2)
}

/// The WGSL declarations of the parameters and of all roles.
pub fn declarations() -> String {
    let mut s = String::new();
    s.push_str("@group(0) @binding(0) var<uniform> P: Params;\n");
    s.push_str("@group(0) @binding(1) var<uniform> SUB: SubIdx;\n");
    for (i, (name, ty)) in roles().iter().enumerate() {
        s.push_str(&format!(
            "@group(0) @binding({}) var<storage, read_write> {}: array<{}>;\n",
            i + 2,
            name,
            ty.wgsl()
        ));
    }
    s
}

/// The sub-steps of the tracer in a move.
pub const SUB_MAX: usize = 4;

/// What a role needs to know of the step and of the stage.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Variant {
    /// The step of the history, modulo 6.
    pub par: usize,
    /// The stage of the Runge-Kutta step of the tracer.
    pub stage: usize,
    /// The sub-step of the tracer.
    pub sub: usize,
}

/// The axes of the variants that a role has: 1 for the step, 2 for the
/// stage, 4 for the sub-step.
pub fn axes_of(name: &str) -> u8 {
    match name {
        "SUB" => 4,
        "tm_src" | "tq_src" | "tm_dst" | "tq_dst" => 2,
        "un_cur" | "un_old" => 1,
        n if n.starts_with("slow_") || n.starts_with("lin_") => 1,
        _ => 0,
    }
}

/// The buffer of a role in a variant. A step `n` writes the slow terms to
/// the buffer `n mod 3`, so that the role `slow_u<j>` is the step `n - j`.
/// The linear terms of the step are in the buffer `n mod 2`, and those of the
/// step before in the other.
pub fn physical(role: &str, v: Variant) -> String {
    let three = |base: &str, j: usize| format!("{base}_p{}", (v.par % 3 + 3 - j) % 3);
    let two = |base: &str, old: bool| format!("{base}_p{}", (v.par + usize::from(old)) % 2);
    match role {
        "slow_u0" => three("slow_u", 0),
        "slow_u1" => three("slow_u", 1),
        "slow_u2" => three("slow_u", 2),
        "slow_t0" => three("slow_t", 0),
        "slow_t1" => three("slow_t", 1),
        "slow_t2" => three("slow_t", 2),
        "slow_f0" => three("slow_f", 0),
        "slow_f1" => three("slow_f", 1),
        "slow_f2" => three("slow_f", 2),
        "lin_u_cur" => two("lin_u", false),
        "lin_u_old" => two("lin_u", true),
        "lin_t_cur" => two("lin_t", false),
        "lin_t_old" => two("lin_t", true),
        "un_cur" => two("un", false),
        "un_old" => two("un", true),
        "tm_src" => ["trs_m", "tra_m", "trb_m"][v.stage].into(),
        "tq_src" => ["trs_q", "tra_q", "trb_q"][v.stage].into(),
        "tm_dst" => ["tra_m", "trb_m", "tra_m"][v.stage].into(),
        "tq_dst" => ["tra_q", "trb_q", "tra_q"][v.stage].into(),
        "tm_st" => "trs_m".into(),
        "tq_st" => "trs_q".into(),
        other => other.into(),
    }
}
