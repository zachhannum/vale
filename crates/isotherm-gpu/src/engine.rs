//! The GPU run with the statistical-dynamical air of
//! [`isotherm_sim::preview`].

use isotherm_fields::Means;
use isotherm_sim::{
    Circulation, Ledger, Params, RunEnd, RunState, Setup, State, Stepper, WaterState, YearSummary,
};
use isotherm_world::World;

use crate::Gpu;
use crate::preview::GpuPreviewModel;

pub struct GpuModel(Box<GpuPreviewModel>);

macro_rules! both {
    ($self:ident, $m:ident => $e:expr) => {
        match $self {
            GpuModel($m) => $e,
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
        GpuPreviewModel::with_params(gpu, world, face_size, params).map(GpuModel::preview)
    }

    /// A run that continues a saved state on `world`. A saved air of
    /// another model or size restores with a cold start of the air.
    pub fn restore(gpu: &Gpu, world: &World, saved: RunState) -> Result<GpuModel, String> {
        GpuPreviewModel::restore(gpu, world, saved).map(GpuModel::preview)
    }

    fn preview(m: GpuPreviewModel) -> GpuModel {
        GpuModel(Box::new(m))
    }

    pub fn as_preview(&mut self) -> &mut GpuPreviewModel {
        &mut self.0
    }

    /// The bytes of the buffers of a run on the GPU at the face size `n`.
    pub fn bytes(n: usize) -> u64 {
        GpuPreviewModel::bytes(n)
    }

    /// The bytes that a run keeps on the host at the face size `n`.
    pub fn host_bytes(n: usize) -> u64 {
        GpuPreviewModel::host_bytes(n)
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
