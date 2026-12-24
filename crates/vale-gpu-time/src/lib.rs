//! GPU time of render passes for the performance trace.
//!
//! The timer uses the timestamp writes of a pass descriptor, which need only
//! `Features::TIMESTAMP_QUERY`. It emits the events `gpu.pass` and `gpu.frame`
//! at the INFO level. When the subscriber does not enable the target
//! `vale_gpu_time`, a call costs one check.
//!
//! On a tiled GPU, a pass can begin before the pass before it ends, and then
//! wait for it. The time of a pass is thus the time that it adds to the
//! frame: from the end of the pass that ended before it, or from its begin
//! if that is later, to its end. The times of a frame add up to the time
//! that the GPU worked on the frame. The whole time from the begin to the
//! end is `whole_ms`.
//!
//! While a trace runs, `split_frame` is true on every other frame. On such
//! a frame, egui splits its main pass at each paint callback, so that each
//! callback has a time. The frames between them keep one main pass, so the
//! trace also shows the cost of the splits.

use std::mem;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// The number of frames that can be in flight at the same time.
const SLOTS: usize = 4;
/// The maximum number of timed passes in one frame.
const PASSES: usize = 256;
/// Each pass writes a begin and an end timestamp.
const QUERIES_PER_SLOT: usize = PASSES * 2;
/// The bytes of the timestamps of one slot. It is a multiple of 256.
const SLOT_BYTES: u64 = QUERIES_PER_SLOT as u64 * wgpu::QUERY_SIZE as u64;

const FREE: u8 = 0;
const RECORDING: u8 = 1;
const RESOLVED: u8 = 2;
const MAPPING: u8 = 3;

static TIMER: Mutex<Option<Timer>> = Mutex::new(None);
/// True when the timer has its query set. Until then, `end_frame` has no work.
static CREATED: AtomicBool = AtomicBool::new(false);
/// The names of the passes. A name stays for the life of the process.
static NAMES: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());

/// The name as a `&'static str`, which a frame can keep without a copy.
fn intern(name: &str) -> &'static str {
    let mut names = NAMES.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(&known) = names.iter().find(|&&known| known == name) {
        return known;
    }
    let leaked: &'static str = Box::leak(name.to_owned().into_boxed_str());
    names.push(leaked);
    leaked
}

struct Timer {
    device: wgpu::Device,
    /// Nanoseconds per tick.
    period: f32,
    gpu: Option<Gpu>,
}

struct Gpu {
    set: wgpu::QuerySet,
    resolve: wgpu::Buffer,
    slots: Vec<Slot>,
    current: usize,
    /// The slot that the last `end_frame` resolved. Its encoder is submitted
    /// before the next `end_frame`.
    pending: Option<usize>,
    frame: u64,
    /// The passes with no time since the last resolved frame.
    dropped: u32,
}

struct Slot {
    readback: wgpu::Buffer,
    names: Vec<&'static str>,
    state: Arc<AtomicU8>,
    frame: u64,
    dropped: u32,
    /// True when egui split its main pass in the frame of the slot.
    split: bool,
}

fn timer() -> MutexGuard<'static, Option<Timer>> {
    TIMER.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Sets the device to time. It does nothing if the device does not have
/// `Features::TIMESTAMP_QUERY`.
pub fn install(device: &wgpu::Device, queue: &wgpu::Queue) {
    if !device.features().contains(wgpu::Features::TIMESTAMP_QUERY) {
        return;
    }
    CREATED.store(false, Ordering::Release);
    *timer() = Some(Timer {
        device: device.clone(),
        period: queue.get_timestamp_period(),
        gpu: None,
    });
}

/// True when a device with timestamp queries is installed.
pub fn supported() -> bool {
    timer().is_some()
}

/// The query indices of one timed pass.
pub struct PassTime {
    set: wgpu::QuerySet,
    begin: u32,
}

impl PassTime {
    /// The timestamp writes for a render pass descriptor.
    pub fn render(&self) -> wgpu::RenderPassTimestampWrites<'_> {
        wgpu::RenderPassTimestampWrites {
            query_set: &self.set,
            beginning_of_pass_write_index: Some(self.begin),
            end_of_pass_write_index: Some(self.begin + 1),
        }
    }

    /// The timestamp writes for a compute pass descriptor.
    pub fn compute(&self) -> wgpu::ComputePassTimestampWrites<'_> {
        wgpu::ComputePassTimestampWrites {
            query_set: &self.set,
            beginning_of_pass_write_index: Some(self.begin),
            end_of_pass_write_index: Some(self.begin + 1),
        }
    }

    /// The query set and the index of the begin timestamp. The end timestamp
    /// is at the next index.
    pub fn parts(&self) -> (wgpu::QuerySet, u32) {
        (self.set.clone(), self.begin)
    }
}

/// Gives the query indices for one pass, or `None` when no trace runs, when
/// the installed device is a different device, or when the frame has no free
/// indices.
pub fn pass(device: &wgpu::Device, name: &str) -> Option<PassTime> {
    if !tracing::enabled!(tracing::Level::INFO) {
        return None;
    }
    let mut guard = timer();
    let timer = guard.as_mut()?;
    if timer.device != *device {
        return None;
    }
    let gpu = timer.gpu.get_or_insert_with(|| {
        CREATED.store(true, Ordering::Release);
        Gpu::new(device)
    });
    let current = gpu.current;
    let slot = &mut gpu.slots[current];
    let state = slot.state.load(Ordering::Acquire);
    if !(state == FREE || state == RECORDING) || slot.names.len() >= PASSES {
        gpu.dropped += 1;
        return None;
    }
    slot.state.store(RECORDING, Ordering::Release);
    let begin = (current * QUERIES_PER_SLOT + slot.names.len() * 2) as u32;
    slot.names.push(intern(name));
    Some(PassTime {
        set: gpu.set.clone(),
        begin,
    })
}

/// True when the frame splits the main pass of egui at each paint callback:
/// on every other frame while a trace runs. Call it one time in a frame,
/// before the main pass.
pub fn split_frame() -> bool {
    if !tracing::enabled!(tracing::Level::INFO) {
        return false;
    }
    let mut guard = timer();
    let Some(gpu) = guard.as_mut().and_then(|timer| timer.gpu.as_mut()) else {
        return false;
    };
    let split = splits(gpu.frame);
    gpu.slots[gpu.current].split = split;
    split
}

/// True for the frames that split the main pass.
fn splits(frame: u64) -> bool {
    frame % 2 == 1
}

/// Ends a frame. Call it after the last timed pass of the frame, on the
/// encoder that the frame submits last.
pub fn end_frame(encoder: &mut wgpu::CommandEncoder) {
    if !CREATED.load(Ordering::Acquire) {
        return;
    }
    let mut guard = timer();
    let Some(timer) = guard.as_mut() else {
        return;
    };
    let period = timer.period;
    let Some(gpu) = timer.gpu.as_mut() else {
        return;
    };
    if let Some(index) = gpu.pending.take() {
        gpu.slots[index].read(period);
    }
    let current = gpu.current;
    let slot = &mut gpu.slots[current];
    if slot.state.load(Ordering::Acquire) != RECORDING || slot.names.is_empty() {
        return;
    }
    let first = (current * QUERIES_PER_SLOT) as u32;
    let count = slot.names.len() as u32 * 2;
    let offset = current as u64 * SLOT_BYTES;
    let bytes = u64::from(count) * wgpu::QUERY_SIZE as u64;
    encoder.resolve_query_set(&gpu.set, first..first + count, &gpu.resolve, offset);
    encoder.copy_buffer_to_buffer(&gpu.resolve, offset, &slot.readback, 0, bytes);
    slot.state.store(RESOLVED, Ordering::Release);
    slot.frame = gpu.frame;
    slot.dropped = mem::take(&mut gpu.dropped);
    gpu.frame += 1;
    gpu.pending = Some(current);
    // If the next slot is still in use, `pass` gives `None` until it is free.
    gpu.current = (current + 1) % SLOTS;
}

impl Gpu {
    fn new(device: &wgpu::Device) -> Self {
        let set = device.create_query_set(&wgpu::QuerySetDescriptor {
            label: Some("gpu time"),
            ty: wgpu::QueryType::Timestamp,
            count: (SLOTS * QUERIES_PER_SLOT) as u32,
        });
        let resolve = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("gpu time resolve"),
            size: SLOTS as u64 * SLOT_BYTES,
            usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let slots = (0..SLOTS)
            .map(|_| Slot {
                readback: device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("gpu time readback"),
                    size: SLOT_BYTES,
                    usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                    mapped_at_creation: false,
                }),
                names: Vec::with_capacity(PASSES),
                state: Arc::new(AtomicU8::new(FREE)),
                frame: 0,
                dropped: 0,
                split: false,
            })
            .collect();
        Self {
            set,
            resolve,
            slots,
            current: 0,
            pending: None,
            frame: 0,
            dropped: 0,
        }
    }
}

impl Slot {
    /// Maps the readback buffer. The callback can run on any thread, inside
    /// `Queue::submit` or `Device::poll`, so it does not lock the timer.
    fn read(&mut self, period: f32) {
        self.state.store(MAPPING, Ordering::Release);
        let names = mem::replace(&mut self.names, Vec::with_capacity(PASSES));
        let bytes = (names.len() * 2) as u64 * wgpu::QUERY_SIZE as u64;
        let buffer = self.readback.clone();
        let state = self.state.clone();
        let frame = self.frame;
        let dropped = self.dropped;
        let split = mem::take(&mut self.split);
        self.readback
            .map_async(wgpu::MapMode::Read, 0..bytes, move |result| {
                if result.is_ok() {
                    let stamps = buffer.get_mapped_range(0..bytes).map(|view| {
                        view.as_chunks::<8>()
                            .0
                            .iter()
                            .map(|b| u64::from_le_bytes(*b))
                            .collect::<Vec<_>>()
                    });
                    buffer.unmap();
                    if let Ok(stamps) = stamps {
                        emit(&summarize(&names, &stamps, period), frame, dropped, split);
                    }
                }
                state.store(FREE, Ordering::Release);
            });
    }
}

fn emit(summary: &Summary, frame: u64, dropped: u32, split: bool) {
    for pass in &summary.passes {
        tracing::info!(
            pass = pass.name,
            gpu_ms = pass.gpu_ms,
            whole_ms = pass.whole_ms,
            count = pass.count,
            frame,
            "gpu.pass"
        );
    }
    tracing::info!(
        frame,
        gpu_ms = summary.span_ms,
        sum_ms = summary.sum_ms,
        passes = summary.passes_recorded,
        bad = summary.bad,
        dropped,
        split,
        "gpu.frame"
    );
}

#[derive(Debug, PartialEq)]
struct PassSum {
    name: &'static str,
    /// The time that the passes of the name add to the frame.
    gpu_ms: f64,
    /// The time from the begin to the end of the passes of the name.
    whole_ms: f64,
    count: u32,
}

#[derive(Debug, PartialEq)]
struct Summary {
    /// The totals of each name, in the order of the first pass of the name.
    passes: Vec<PassSum>,
    /// From the first begin to the last end.
    span_ms: f64,
    /// The sum of the times that the passes add. Less than `span_ms` when
    /// the GPU waits between the passes.
    sum_ms: f64,
    passes_recorded: u32,
    /// Passes with no begin timestamp or an end before the begin.
    /// A pass that only clears can write no timestamps on Metal.
    bad: u32,
}

/// Sums the time of each name. `stamps` has a begin and an end for each name.
fn summarize(names: &[&'static str], stamps: &[u64], period: f32) -> Summary {
    let ms = |ticks: u64| ticks as f64 * f64::from(period) / 1e6;
    let mut good: Vec<(&'static str, u64, u64)> = Vec::new();
    let mut bad = 0;
    for (&name, pair) in names.iter().zip(stamps.as_chunks::<2>().0) {
        let [begin, end] = *pair;
        if begin == 0 || end < begin {
            bad += 1;
        } else {
            good.push((name, begin, end));
        }
    }
    // In the order of the ends, each pass adds the time after the end of
    // the pass before it.
    good.sort_by_key(|&(_, begin, end)| (end, begin));
    let mut passes: Vec<PassSum> = Vec::new();
    let mut sum_ms = 0.0;
    let mut previous = 0;
    for &(name, begin, end) in &good {
        let added = ms(end - begin.max(previous).min(end));
        previous = end;
        sum_ms += added;
        match passes.iter_mut().find(|p| p.name == name) {
            Some(p) => {
                p.gpu_ms += added;
                p.whole_ms += ms(end - begin);
                p.count += 1;
            }
            None => passes.push(PassSum {
                name,
                gpu_ms: added,
                whole_ms: ms(end - begin),
                count: 1,
            }),
        }
    }
    let first = good.iter().map(|g| g.1).min();
    let last = good.iter().map(|g| g.2).max();
    Summary {
        passes,
        span_ms: match (first, last) {
            (Some(first), Some(last)) => ms(last - first),
            _ => 0.0,
        },
        sum_ms,
        passes_recorded: names.len() as u32,
        bad,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summarize_sums_each_name_and_skips_bad_pairs() {
        let names = ["globe", "labels", "globe", "clear", "late"];
        let stamps = [
            1000, 3000, // globe: 2000 ticks
            3000, 4000, // labels: 1000 ticks
            5000, 9000, // globe: 4000 ticks, after a gap of 1000
            0, 0, // clear: no timestamps
            9500, 9400, // late: end is before begin
        ];
        let summary = summarize(&names, &stamps, 2.0);
        let near = |a: f64, b: f64| (a - b).abs() < 1e-12;
        let got: Vec<_> = summary.passes.iter().map(|p| (p.name, p.count)).collect();
        assert_eq!(got, [("globe", 2), ("labels", 1)]);
        assert!(near(summary.passes[0].gpu_ms, 0.012));
        assert!(near(summary.passes[1].gpu_ms, 0.002));
        assert!(near(summary.span_ms, 0.016));
        assert!(near(summary.sum_ms, 0.014));
        assert_eq!(summary.passes_recorded, 5);
        assert_eq!(summary.bad, 2);
    }

    #[test]
    fn every_other_frame_splits() {
        let split: Vec<_> = (0..4).map(splits).collect();
        assert_eq!(split, [false, true, false, true]);
    }

    #[test]
    fn a_name_is_kept_once() {
        let first = intern(&format!("globe layer {}", 3));
        let second = intern("globe layer 3");
        assert!(std::ptr::eq(first, second));
        assert_ne!(intern("globe layer 4"), first);
    }

    #[test]
    fn a_pass_that_waits_adds_only_the_time_after_the_pass_before_it() {
        // The copy begins at once but waits for the frame until 8000.
        let names = ["frame", "copy", "blur"];
        let stamps = [1000, 8000, 1500, 9000, 8500, 9500];
        let summary = summarize(&names, &stamps, 1.0);
        let near = |a: f64, b: f64| (a - b).abs() < 1e-12;
        let added: Vec<_> = summary.passes.iter().map(|p| p.gpu_ms).collect();
        assert!(near(added[0], 0.007), "{added:?}");
        assert!(near(added[1], 0.001), "{added:?}");
        assert!(near(added[2], 0.0005), "{added:?}");
        assert!(near(summary.passes[1].whole_ms, 0.0075));
        assert!(near(summary.sum_ms, summary.span_ms));
    }

    #[test]
    fn summarize_of_only_bad_pairs_has_no_span() {
        let summary = summarize(&["clear"], &[0, 0], 1.0);
        assert_eq!(summary.span_ms, 0.0);
        assert_eq!(summary.bad, 1);
        assert!(summary.passes.is_empty());
    }
}
