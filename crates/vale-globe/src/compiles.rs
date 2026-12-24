//! The states of the shader compiles that the app shows.

use std::sync::{Arc, Mutex};
use std::time::Instant;

use vale_terrain::Mode;

use crate::brushes::Queue;
use crate::compile::{self, Progress, counted};

/// The state of a group of shaders that the app waits for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CompileState {
    /// There is no renderer.
    Off,
    /// `share` is the part of the pipelines that are finished, from 0 to 1.
    /// `since` is the start of the wait.
    Compiling {
        share: f32,
        since: Instant,
    },
    Ready,
    /// A shader did not compile.
    Failed,
}

/// The compile of one set of pipelines of a view.
#[derive(Default)]
struct SetState {
    progress: Arc<Progress>,
    /// `Some(false)`: the compile failed.
    end: Option<bool>,
}

/// A set of pipelines that a view needs.
#[derive(Clone, Copy)]
pub(crate) enum ViewSet {
    /// The pipelines that both views need.
    Core,
    /// The layer pipeline of the flat view (`true`) or of the globe.
    Layer(bool),
}

impl ViewSet {
    fn index(self) -> usize {
        match self {
            ViewSet::Core => 0,
            ViewSet::Layer(flat) => 1 + usize::from(flat),
        }
    }
}

struct Shown {
    flat: bool,
    since: Instant,
    sets: [SetState; 3],
}

impl Shown {
    /// The sets that the view on the screen needs.
    fn needed(&self) -> [&SetState; 2] {
        [ViewSet::Core, ViewSet::Layer(self.flat)].map(|set| &self.sets[set.index()])
    }

    /// The count of the finished pipelines that the view needs.
    fn done(&self) -> usize {
        self.needed().iter().map(|set| set.progress.done()).sum()
    }

    fn ended(&self) -> bool {
        self.needed().iter().all(|set| set.end.is_some())
    }
}

/// The compiles of the globe view and of the flat view.
pub(crate) struct Views {
    /// The count of the pipelines that one view needs.
    total: usize,
    shown: Mutex<Shown>,
}

impl Views {
    pub fn new(total: usize, flat: bool) -> Arc<Views> {
        let shown = Shown {
            flat,
            since: Instant::now(),
            sets: Default::default(),
        };
        Arc::new(Views {
            total,
            shown: Mutex::new(shown),
        })
    }

    /// Runs the compile `f` of a set, and keeps its progress and its end.
    pub fn compile<T>(&self, set: ViewSet, f: impl FnOnce() -> T) -> T {
        struct End<'a>(&'a Views, ViewSet);
        impl Drop for End<'_> {
            fn drop(&mut self) {
                let mut shown = self.0.shown.lock().expect("no panic holds the lock");
                shown.sets[self.1.index()].end = Some(!std::thread::panicking());
            }
        }
        let _end = End(self, set);
        let progress = {
            let shown = self.shown.lock().expect("no panic holds the lock");
            shown.sets[set.index()].progress.clone()
        };
        counted(&progress, f)
    }

    /// Tells that a frame shows the flat view or the globe. A new view that
    /// is not ready starts a new wait.
    pub fn show(&self, flat: bool) {
        let mut shown = self.shown.lock().expect("no panic holds the lock");
        if shown.flat != flat {
            shown.flat = flat;
            if !shown.ended() {
                shown.since = Instant::now();
            }
        }
    }

    /// True when the compiles that the view needs ended, also with a
    /// failure.
    pub fn ended(&self) -> bool {
        let shown = self.shown.lock().expect("no panic holds the lock");
        shown.ended()
    }

    pub fn state(&self) -> CompileState {
        let shown = self.shown.lock().expect("no panic holds the lock");
        if shown.needed().iter().any(|set| set.end == Some(false)) {
            return CompileState::Failed;
        }
        if shown.ended() {
            return CompileState::Ready;
        }
        CompileState::Compiling {
            share: shown.done() as f32 / self.total as f32,
            since: shown.since,
        }
    }
}

/// The compiles of the renderer of a `Link`.
#[derive(Default)]
struct Current {
    /// `None`: there is no renderer.
    views: Option<Arc<Views>>,
    /// `None`: a stamp compiles its pipeline when it needs it.
    brushes: Option<Arc<Queue>>,
    wake: Option<Arc<dyn Fn() + Send + Sync>>,
    test_view: Option<CompileState>,
    test_brush: Option<CompileState>,
}

#[derive(Clone, Default)]
pub(crate) struct Compiles(Arc<Mutex<Current>>);

impl Compiles {
    fn with<T>(&self, f: impl FnOnce(&mut Current) -> T) -> T {
        f(&mut self.0.lock().expect("no panic holds the lock"))
    }

    /// Sets the compiles of a new renderer.
    pub fn attach(&self, views: Arc<Views>, brushes: Option<Arc<Queue>>) {
        self.with(|c| (c.views, c.brushes) = (Some(views), brushes));
    }

    pub fn show(&self, flat: bool) {
        self.with(|c| c.views.clone())
            .inspect(|views| views.show(flat));
    }

    pub fn ended(&self) -> bool {
        self.with(|c| c.views.as_ref().is_some_and(|views| views.ended()))
    }

    pub fn view_state(&self) -> CompileState {
        self.with(|c| {
            let views = || c.views.as_ref().map(|views| views.state());
            c.test_view.or_else(views).unwrap_or(CompileState::Off)
        })
    }

    pub fn brush_state(&self, mode: Mode) -> CompileState {
        self.with(|c| match (c.test_brush, &c.views, &c.brushes) {
            (Some(state), ..) => state,
            (None, None, _) => CompileState::Off,
            (None, Some(_), Some(queue)) if !compile::waits() => queue.state(mode),
            (None, Some(_), _) => CompileState::Ready,
        })
    }

    pub fn request(&self, mode: Mode) {
        if let Some(queue) = self.with(|c| c.brushes.clone()) {
            queue.request(mode);
        }
    }

    pub fn set_wake(&self, wake: Box<dyn Fn() + Send + Sync>) {
        self.with(|c| c.wake = Some(wake.into()));
    }

    pub fn wake(&self) {
        if let Some(wake) = self.with(|c| c.wake.clone()) {
            wake();
        }
    }

    #[cfg(test)]
    pub fn finished(&self) -> usize {
        self.with(|c| {
            c.views
                .as_ref()
                .map_or(0, |v| v.shown.lock().unwrap().done())
        })
    }

    pub fn set_view_for_test(&self, state: Option<CompileState>) {
        self.with(|c| c.test_view = state);
    }

    /// True if a test keeps the view from its shaders.
    pub fn held_by_test(&self) -> bool {
        self.with(|c| {
            c.test_view
                .is_some_and(|state| state != CompileState::Ready)
        })
    }

    pub fn set_brush_for_test(&self, state: Option<CompileState>) {
        self.with(|c| c.test_brush = state);
    }
}

#[cfg(test)]
mod tests {
    use std::panic::{AssertUnwindSafe, catch_unwind};

    use super::*;

    fn since(state: CompileState) -> Instant {
        match state {
            CompileState::Compiling { since, .. } => since,
            state => panic!("{state:?}"),
        }
    }

    #[test]
    fn a_view_is_ready_when_the_core_and_its_layer_pipeline_are() {
        let views = Views::new(10, false);
        views.compile(ViewSet::Layer(true), || {});
        views.compile(ViewSet::Core, || {});
        since(views.state());
        assert!(!views.ended());
        views.compile(ViewSet::Layer(false), || {});
        assert_eq!(views.state(), CompileState::Ready);
        assert!(views.ended());
    }

    #[test]
    fn a_change_to_a_view_that_is_not_ready_starts_a_new_wait() {
        let views = Views::new(10, false);
        let first = since(views.state());
        views.show(false);
        assert_eq!(since(views.state()), first);
        views.compile(ViewSet::Core, || {});
        views.compile(ViewSet::Layer(false), || {});
        std::thread::sleep(std::time::Duration::from_millis(2));
        views.show(true);
        let second = since(views.state());
        assert!(second > first);
        assert!(!views.ended());
        views.show(true);
        assert_eq!(since(views.state()), second);
        views.show(false);
        assert_eq!(views.state(), CompileState::Ready);
    }

    #[test]
    fn a_failed_set_fails_only_the_views_that_need_it() {
        let views = Views::new(10, true);
        let fail = || views.compile(ViewSet::Layer(true), || panic!("bad shader"));
        assert!(catch_unwind(AssertUnwindSafe(fail)).is_err());
        assert_eq!(views.state(), CompileState::Failed);
        assert!(!views.ended());
        views.compile(ViewSet::Core, || {});
        assert!(views.ended());
        assert_eq!(views.state(), CompileState::Failed);
        views.compile(ViewSet::Layer(false), || {});
        views.show(false);
        assert_eq!(views.state(), CompileState::Ready);
    }

    #[test]
    fn with_no_renderer_all_is_off_and_a_test_can_set_a_state() {
        let compiles = Compiles::default();
        let states = || (compiles.view_state(), compiles.brush_state(Mode::Raise));
        let off = (CompileState::Off, CompileState::Off);
        assert_eq!(states(), off);
        assert!(!compiles.ended());
        compiles.request(Mode::Raise);
        assert_eq!(states(), off);
        compiles.set_view_for_test(Some(CompileState::Failed));
        compiles.set_brush_for_test(Some(CompileState::Ready));
        assert_eq!(states(), (CompileState::Failed, CompileState::Ready));
        compiles.set_view_for_test(None);
        compiles.set_brush_for_test(None);
        assert_eq!(states(), off);
    }
}
