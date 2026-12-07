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

    /// The bytes of the buffers of a run on the GPU at the face size `n`.
    pub fn bytes(n: usize) -> u64 {
        GpuPreviewModel::bytes(n)
    }

    /// The bytes that a run keeps on the host at the face size `n`.
    pub fn host_bytes(n: usize) -> u64 {
        GpuPreviewModel::host_bytes(n)
    }

    pub fn heap_bytes(&self) -> u64 {
        self.0.heap_bytes()
    }

    pub fn gpu_bytes(&self) -> u64 {
        self.0.gpu_bytes()
    }

    pub fn setup(&self) -> &Setup {
        self.0.setup()
    }

    pub fn ledger(&self) -> &Ledger {
        self.0.ledger()
    }

    /// The times of the parts of the steps so far.
    pub fn timing(&self) -> &isotherm_sim::Timing {
        self.0.timing()
    }

    pub fn ocean_iterations(&self) -> usize {
        self.0.ocean_iterations()
    }

    pub fn step(&mut self) {
        self.0.step()
    }

    pub fn state(&self) -> State {
        self.0.state()
    }

    pub fn try_state(&self) -> Result<State, String> {
        self.0.try_state()
    }

    pub fn try_water(&self) -> Result<WaterState, String> {
        self.0.try_water()
    }

    pub fn water(&self) -> WaterState {
        self.0.water()
    }

    pub fn set_water(&mut self, water: &WaterState) {
        self.0.set_water(water)
    }

    pub fn set_state(&mut self, state: &State) {
        self.0.set_state(state)
    }

    pub fn set_ledger(&mut self, ledger: Ledger, psi: &[f64]) {
        self.0.set_ledger(ledger, psi)
    }

    pub fn precipitation_and_cloud(&self) -> [Vec<f64>; 2] {
        self.0.precipitation_and_cloud()
    }

    pub fn wind_and_pressure(&self) -> (Vec<[f64; 3]>, Vec<f64>) {
        self.0.wind_and_pressure()
    }

    pub fn circulation(&self) -> &Circulation {
        self.0.circulation()
    }
}

impl Stepper for GpuModel {
    fn run(&mut self, steps: u64) -> u64 {
        self.0.run(steps)
    }

    fn timing(&self) -> Option<&isotherm_sim::Timing> {
        Some(self.0.timing())
    }

    fn end(&self) -> Option<RunEnd> {
        self.0.end()
    }

    fn years(&self) -> &[YearSummary] {
        self.0.years()
    }

    fn means(&self) -> &Means {
        self.0.means()
    }

    fn step_count(&self) -> u64 {
        self.0.step_count()
    }

    fn face_size(&self) -> usize {
        self.0.face_size()
    }

    fn settings_key(&self) -> u64 {
        self.0.settings_key()
    }

    fn set_settings_key(&mut self, key: u64) {
        self.0.set_settings_key(key)
    }

    fn iterations(&self) -> usize {
        self.0.iterations()
    }

    fn snapshot(&mut self) -> RunState {
        self.0.snapshot()
    }

    fn failure(&self) -> Option<String> {
        self.0.failure()
    }
}
