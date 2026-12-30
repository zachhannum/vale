//! The GPU for the erode brush with particles.

use std::sync::{Arc, OnceLock};
use std::thread::JoinHandle;

use eframe::egui_wgpu::{RenderState, wgpu};
use vale_terrain::{GpuParticles, RunWater};

/// The GPU of the particles. Its shader compiles on a thread, and until it is
/// ready, the CPU runs the particles. The ground is equal with both.
#[derive(Default)]
pub struct ParticleGpu {
    /// `None`: there is no GPU that can run the particles.
    device: Option<(wgpu::Device, wgpu::Queue)>,
    ready: Arc<OnceLock<Option<Arc<GpuParticles>>>>,
    compile: Option<JoinHandle<()>>,
    /// The same GPU for the rivers, so the brush does not wait for them.
    rivers: OnceLock<Arc<GpuParticles>>,
    /// The CPU runs the particles, for a comparison of the times.
    pub off: bool,
}

impl ParticleGpu {
    pub fn attach(&mut self, render_state: &RenderState) {
        self.wait();
        let device = &render_state.device;
        let supported = GpuParticles::supports(&render_state.adapter, device);
        self.device = supported.then(|| (device.clone(), render_state.queue.clone()));
        self.ready = Arc::default();
        self.rivers = OnceLock::new();
    }

    /// Whether the device can run the particles.
    pub fn supported(&self) -> bool {
        self.device.is_some()
    }

    /// The GPU for the next step. `None`: the CPU runs the particles. The
    /// first call starts the compile, and with `wait` it waits for its end.
    pub fn get(&mut self, wait: bool) -> Option<Arc<dyn RunWater>> {
        Some(self.ready(wait)?)
    }

    /// The same as `get`, for the worker of the rivers.
    pub fn for_rivers(&mut self, wait: bool) -> Option<Arc<dyn RunWater>> {
        let ready = self.ready(wait)?;
        let rivers = self.rivers.get_or_init(|| Arc::new(ready.sibling()));
        Some(rivers.clone())
    }

    fn ready(&mut self, wait: bool) -> Option<Arc<GpuParticles>> {
        if self.off {
            return None;
        }
        let (device, queue) = self.device.as_ref()?;
        if self.compile.is_none() && self.ready.get().is_none() {
            let (device, queue) = (device.clone(), queue.clone());
            let ready = self.ready.clone();
            let compile = move || {
                let _span = tracing::info_span!("particles.compile").entered();
                let made = GpuParticles::new(&device, &queue);
                let made =
                    made.inspect_err(|e| tracing::warn!("the particles do not compile: {e}"));
                let _ = ready.set(made.ok().map(Arc::new));
            };
            self.compile = std::thread::Builder::new()
                .name("vale-particles".to_string())
                .spawn(compile)
                .ok();
        }
        if wait {
            self.wait();
        }
        // A request comes from a frame, so the app is in the foreground.
        GpuParticles::pause(false);
        self.ready.get()?.clone()
    }

    fn wait(&mut self) {
        if let Some(compile) = self.compile.take() {
            let _ = compile.join();
        }
    }
}

impl Drop for ParticleGpu {
    /// No compile outlives the device of the window.
    fn drop(&mut self) {
        self.wait();
    }
}
