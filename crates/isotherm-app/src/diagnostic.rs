//! The diagnostic climate of the open world: the first result that the
//! app shows. It is not saved in the world file. The app computes it again
//! when it opens a world.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

use isotherm_sim::Params;
use isotherm_sim::diag::{self, Tune};
use isotherm_world::World;

use crate::finish::Finishing;
use crate::run::Maps;

/// The count of results that the app keeps, so that an undo shows the
/// result of the settings before at once.
const KEPT: usize = 2;

/// The time from the last change of a setting to the start of a
/// computation in a window.
pub const SETTLE: Duration = Duration::from_millis(500);

/// The diagnostic climate of one set of settings.
#[derive(Clone)]
pub struct Computed {
    /// The settings key of the world and the grid.
    pub key: u64,
    /// The maps of the grid, with the maps of the finishing step.
    pub maps: Maps,
    /// The time of each stage, in s.
    pub times: Vec<(&'static str, f64)>,
    /// The months whose water did not settle, from 0 for January.
    pub unsettled: Vec<usize>,
    /// The time of the climate and of the finishing step, in s.
    pub climate_s: f64,
    pub finish_s: f64,
}

/// The constants of the diagnostic climate.
pub fn params() -> Params {
    Params::earth()
}

/// True if the diagnostic climate applies to `world`.
pub fn applies(world: &World) -> bool {
    diag::applies(&world.planet, &params())
}

/// Computes the diagnostic climate of `world` on the grid of face size
/// `grid`, and finishes it with `finishing`.
pub fn compute(world: &World, grid: usize, key: u64, finishing: Option<&Finishing>) -> Computed {
    let start = Instant::now();
    let climate = diag::climate(world, grid, params(), &Tune::default());
    let (outputs, fields) = climate.fields.into_iter().unzip();
    let mut maps = Maps {
        outputs,
        fields,
        finished: None,
    };
    let climate_s = start.elapsed().as_secs_f64();
    let start = Instant::now();
    if let Some(f) = finishing {
        maps.finished = f.maps(&maps).map(Box::new);
    }
    Computed {
        key,
        maps,
        times: climate.times,
        unsettled: climate.unsettled,
        climate_s,
        finish_s: start.elapsed().as_secs_f64(),
    }
}

/// `computed` with the maps of the finishing step of `finishing`.
pub fn refinish(computed: &Computed, finishing: Option<&Finishing>) -> Computed {
    let start = Instant::now();
    let mut out = computed.clone();
    out.maps.finished = None;
    if let Some(f) = finishing {
        out.maps.finished = f.maps(&out.maps).map(Box::new);
    }
    out.finish_s = start.elapsed().as_secs_f64();
    out
}

/// The face size of the finished maps of `computed`.
pub fn finished_size(computed: &Computed) -> Option<usize> {
    computed.maps.finished.as_deref().and_then(Maps::face_size)
}

/// The computations of the diagnostic climate and their results.
#[derive(Default)]
pub struct Diagnostic {
    /// The app computes the diagnostic climate. Off in the tests that do
    /// not need it.
    pub enabled: bool,
    /// The newest results, the newest last.
    results: Vec<Arc<Computed>>,
    /// The computation of the worker thread, with its key.
    job: Option<(u64, Receiver<Computed>)>,
    /// The key of the result that the globe shows.
    pub shown: Option<u64>,
    /// The last key, and the time when it changed.
    changed: Option<(u64, Instant)>,
    /// The key of a computation that stopped with no result.
    pub failed: Option<u64>,
}

impl Diagnostic {
    /// The result for `key`.
    pub fn result(&self, key: u64) -> Option<&Arc<Computed>> {
        self.results.iter().find(|r| r.key == key)
    }

    /// Keeps `computed` as the newest result.
    pub fn keep(&mut self, computed: Computed) -> Arc<Computed> {
        self.results.retain(|r| r.key != computed.key);
        self.results.push(Arc::new(computed));
        if self.results.len() > KEPT {
            self.results.remove(0);
        }
        Arc::clone(self.results.last().expect("a result"))
    }

    /// Forgets the results, for another world.
    pub fn clear(&mut self) {
        let enabled = self.enabled;
        *self = Diagnostic {
            enabled,
            ..Diagnostic::default()
        };
    }

    /// True while a worker computes.
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    /// Notes the key of this frame. True once the key has not changed for
    /// [`SETTLE`].
    pub fn settled(&mut self, key: u64) -> bool {
        match self.changed {
            Some((k, at)) if k == key => at.elapsed() >= SETTLE,
            _ => {
                self.changed = Some((key, Instant::now()));
                false
            }
        }
    }

    /// Starts a worker that gives the result for `key`.
    pub fn spawn(&mut self, key: u64, work: impl FnOnce() -> Computed + Send + 'static) {
        let (send, receive) = std::sync::mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("isotherm-diagnostic".to_owned())
            .spawn(move || {
                let _ = send.send(work());
            });
        self.job = spawned.is_ok().then_some((key, receive));
    }

    /// The result of the worker, once it ends.
    pub fn take(&mut self) -> Option<Computed> {
        let (_, receive) = self.job.as_ref()?;
        match receive.try_recv() {
            Ok(computed) => {
                self.job = None;
                Some(computed)
            }
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                self.failed = self.job.take().map(|(key, _)| key);
                None
            }
        }
    }
}

/// The text of the times of a computation: the time of each stage, the
/// months that did not settle, and the time of the finishing step.
pub fn times_text(computed: &Computed) -> String {
    let mut text: Vec<String> = (computed.times.iter())
        .map(|(name, s)| format!("{name}: {s:.3} s"))
        .collect();
    text.push(format!("diagnostic climate: {:.3} s", computed.climate_s));
    text.push(format!("unsettled months: {:?}", computed.unsettled));
    text.push(format!("finishing: {:.3} s", computed.finish_s));
    text.join("\n")
}
