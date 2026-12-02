//! The GPU run with the core or with the preview.
//!
//! [`GpuModel::new`] and [`GpuModel::with_params`] choose the air by the face
//! size, as [`isotherm_sim::Model`] does: the preview below
//! [`AirKind::CORE_FROM`], the core from it. [`GpuModel::with_core`] and
//! [`GpuModel::unspun`] always give the core. A restore keeps the kind of the
//! saved air.

use isotherm_fields::Means;
use isotherm_sim::model::{AirKind, air_state_len};
use isotherm_sim::preview::PREVIEW_TAG;
use isotherm_sim::{
    Circulation, Ledger, Params, RunEnd, RunState, Setup, State, Stepper, WaterState, YearSummary,
};
use isotherm_world::World;

use crate::Gpu;
use crate::model::GpuCoreModel;
use crate::preview::GpuPreviewModel;

pub enum GpuModel {
    Core(Box<GpuCoreModel>),
    Preview(Box<GpuPreviewModel>),
}

macro_rules! both {
    ($self:ident, $m:ident => $e:expr) => {
        match $self {
            GpuModel::Core($m) => $e,
            GpuModel::Preview($m) => $e,
        }
    };
}

impl GpuModel {
    /// A run that starts at the fixed initial state of `world`.
    pub fn new(gpu: &Gpu, world: &World, face_size: usize) -> Result<GpuModel, String> {
        GpuModel::with_params(gpu, world, face_size, Params::earth())
    }

    pub fn with_params(
        gpu: &Gpu,
        world: &World,
        face_size: usize,
        params: Params,
    ) -> Result<GpuModel, String> {
        match AirKind::for_face_size(face_size) {
            AirKind::Preview => {
                GpuPreviewModel::with_params(gpu, world, face_size, params).map(GpuModel::preview)
            }
            AirKind::Core => GpuCoreModel::with_params(gpu, world, face_size, params, None)
                .map(GpuModel::core_model),
        }
    }

    /// A core run on the core grid `core` (it divides the face size), or on
    /// the default core grid if `None`, at any face size.
    pub fn with_core(
        gpu: &Gpu,
        world: &World,
        face_size: usize,
        core: Option<usize>,
    ) -> Result<GpuModel, String> {
        GpuCoreModel::with_core(gpu, world, face_size, core).map(GpuModel::core_model)
    }

    /// A core run with no spin-up of the air.
    pub fn unspun(gpu: &Gpu, world: &World, face_size: usize) -> Result<GpuModel, String> {
        GpuCoreModel::unspun(gpu, world, face_size).map(GpuModel::core_model)
    }

    /// A run that continues a saved state on `world`.
    pub fn restore(gpu: &Gpu, world: &World, saved: RunState) -> Result<GpuModel, String> {
        GpuModel::restore_with_core(gpu, world, saved, None)
    }

    /// The same with the core grid `core`, or the kind of the saved air if
    /// `None`. A saved preview does not load on an explicit core.
    pub fn restore_with_core(
        gpu: &Gpu,
        world: &World,
        mut saved: RunState,
        core: Option<usize>,
    ) -> Result<GpuModel, String> {
        let n = saved.face_size;
        let core_len = air_state_len(n);
        if saved.air.last() == Some(&PREVIEW_TAG) && saved.air.len() != core_len {
            if core.is_some() {
                return Err("A saved preview run does not load on the core.".to_owned());
            }
            saved.air.pop();
            return GpuPreviewModel::restore(gpu, world, saved).map(GpuModel::preview);
        }
        let kind = if core.is_some() || saved.air.len() == core_len {
            AirKind::Core
        } else {
            AirKind::for_face_size(n)
        };
        match kind {
            AirKind::Preview => GpuPreviewModel::restore(gpu, world, saved).map(GpuModel::preview),
            AirKind::Core => {
                GpuCoreModel::restore_with_core(gpu, world, saved, core).map(GpuModel::core_model)
            }
        }
    }

    fn preview(m: GpuPreviewModel) -> GpuModel {
        GpuModel::Preview(Box::new(m))
    }

    fn core_model(m: GpuCoreModel) -> GpuModel {
        GpuModel::Core(Box::new(m))
    }

    /// The kind of air of the run.
    pub fn air_kind(&self) -> AirKind {
        match self {
            GpuModel::Core(_) => AirKind::Core,
            GpuModel::Preview(_) => AirKind::Preview,
        }
    }

    pub fn as_core(&mut self) -> Option<&mut GpuCoreModel> {
        match self {
            GpuModel::Core(m) => Some(m),
            GpuModel::Preview(_) => None,
        }
    }

    pub fn as_preview(&mut self) -> Option<&mut GpuPreviewModel> {
        match self {
            GpuModel::Core(_) => None,
            GpuModel::Preview(m) => Some(m),
        }
    }

    /// The bytes of the buffers of a run on the GPU at the face size `n`.
    pub fn bytes(n: usize) -> u64 {
        match AirKind::for_face_size(n) {
            AirKind::Preview => GpuPreviewModel::bytes(n),
            AirKind::Core => GpuCoreModel::bytes(n),
        }
    }

    /// The bytes that a run keeps on the host at the face size `n`.
    pub fn host_bytes(n: usize) -> u64 {
        match AirKind::for_face_size(n) {
            AirKind::Preview => GpuPreviewModel::host_bytes(n),
            AirKind::Core => GpuCoreModel::host_bytes(n),
        }
    }

    pub fn heap_bytes(&self) -> u64 {
        both!(self, m => m.heap_bytes())
    }

    pub fn gpu_bytes(&self) -> u64 {
        both!(self, m => m.gpu_bytes())
    }

    pub fn setup(&self) -> &Setup {
        both!(self, m => m.setup())
    }

    pub fn ledger(&self) -> &Ledger {
        both!(self, m => m.ledger())
    }

    pub fn ocean_iterations(&self) -> usize {
        both!(self, m => m.ocean_iterations())
    }

    /// The steps of the core in the last model step. A preview has none.
    pub fn core_steps(&self) -> usize {
        match self {
            GpuModel::Core(m) => m.core_steps(),
            GpuModel::Preview(_) => 0,
        }
    }

    /// The energy and the water of the air of a core run. A preview has no
    /// such totals.
    pub fn air_totals(&mut self) -> Result<(f64, f64, f64), String> {
        match self {
            GpuModel::Core(m) => m.air_totals(),
            GpuModel::Preview(_) => Err("The run has the preview, not the core.".to_owned()),
        }
    }

    pub fn step(&mut self) {
        both!(self, m => m.step())
    }

    pub fn state(&self) -> State {
        both!(self, m => m.state())
    }

    pub fn try_state(&self) -> Result<State, String> {
        both!(self, m => m.try_state())
    }

    pub fn try_water(&self) -> Result<WaterState, String> {
        both!(self, m => m.try_water())
    }

    pub fn water(&self) -> WaterState {
        both!(self, m => m.water())
    }

    pub fn set_water(&mut self, water: &WaterState) {
        both!(self, m => m.set_water(water))
    }

    pub fn set_state(&mut self, state: &State) {
        both!(self, m => m.set_state(state))
    }

    pub fn set_ledger(&mut self, ledger: Ledger, psi: &[f64]) {
        both!(self, m => m.set_ledger(ledger, psi))
    }

    pub fn precipitation_and_cloud(&self) -> [Vec<f64>; 2] {
        both!(self, m => m.precipitation_and_cloud())
    }

    pub fn wind_and_pressure(&self) -> (Vec<[f64; 3]>, Vec<f64>) {
        both!(self, m => m.wind_and_pressure())
    }

    pub fn circulation(&self) -> &Circulation {
        both!(self, m => m.circulation())
    }
}

impl Stepper for GpuModel {
    fn run(&mut self, steps: u64) -> u64 {
        both!(self, m => m.run(steps))
    }

    fn end(&self) -> Option<RunEnd> {
        both!(self, m => m.end())
    }

    fn years(&self) -> &[YearSummary] {
        both!(self, m => m.years())
    }

    fn means(&self) -> &Means {
        both!(self, m => m.means())
    }

    fn step_count(&self) -> u64 {
        both!(self, m => m.step_count())
    }

    fn face_size(&self) -> usize {
        both!(self, m => m.face_size())
    }

    fn settings_key(&self) -> u64 {
        both!(self, m => m.settings_key())
    }

    fn set_settings_key(&mut self, key: u64) {
        both!(self, m => m.set_settings_key(key))
    }

    fn iterations(&self) -> usize {
        both!(self, m => m.iterations())
    }

    fn snapshot(&mut self) -> RunState {
        both!(self, m => m.snapshot())
    }

    fn failure(&self) -> Option<String> {
        both!(self, m => m.failure())
    }
}
