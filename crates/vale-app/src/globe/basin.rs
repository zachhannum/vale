//! The basin brush of the globe. A worker thread makes the basin of a
//! stroke, so the brush does not wait for it.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;

use vale_terrain::{BasinCut, BasinLine, Heightmap, RunWater, basin_until};

/// The device that runs the water. `None`: the CPU.
type Device = Option<Arc<dyn RunWater>>;

/// A request to the worker: its number, the ground, the line, and the device.
type Job = (u64, Heightmap, BasinLine, Device);

pub struct Basiner {
    /// A request computes its result on the thread that asks, so the result
    /// is ready at the next poll.
    sync: bool,
    /// The jobs of the worker. The worker starts at the first request.
    jobs: Option<mpsc::Sender<Job>>,
    done: mpsc::Sender<(u64, BasinCut)>,
    results: mpsc::Receiver<(u64, BasinCut)>,
    /// The number of the last request. The worker stops a basin of an older
    /// request.
    newest: Arc<AtomicU64>,
    /// The number of the last request.
    request: u64,
    /// The last request did not arrive yet.
    waiting: bool,
    /// The number of basins that the worker made to the end.
    #[cfg(test)]
    finished: Arc<AtomicU64>,
}

impl Basiner {
    pub fn new(sync: bool) -> Basiner {
        let (done, results) = mpsc::channel();
        Basiner {
            sync,
            jobs: None,
            done,
            results,
            newest: Arc::new(AtomicU64::new(0)),
            request: 0,
            waiting: false,
            #[cfg(test)]
            finished: Arc::new(AtomicU64::new(0)),
        }
    }

    pub fn set_sync(&mut self, sync: bool) {
        self.sync = sync;
    }

    /// Asks for the basin of `line` on `map`. `device` runs the water of the
    /// particles. The result of a request before this one does not arrive, and
    /// the worker stops its basin.
    pub fn request(&mut self, map: Heightmap, line: BasinLine, device: Device) {
        self.request += 1;
        self.newest.store(self.request, Ordering::Relaxed);
        self.waiting = true;
        if self.sync {
            let cut = basin_until(&map, &line, device, &|| false);
            let _ = self.done.send((self.request, cut.unwrap_or_default()));
            return;
        }
        let jobs = self.jobs.get_or_insert_with(|| {
            let (jobs, queue) = mpsc::channel();
            let (done, newest) = (self.done.clone(), self.newest.clone());
            #[cfg(test)]
            let finished = self.finished.clone();
            let work = move || {
                // A job waits behind the basin of the worker. The worker
                // takes the last job, and drops the jobs before it.
                while let Ok(mut job) = queue.recv() {
                    while let Ok(next) = queue.try_recv() {
                        job = next;
                    }
                    let (id, map, line, device): Job = job;
                    let stale = || newest.load(Ordering::Relaxed) != id;
                    if stale() {
                        continue;
                    }
                    let cut =
                        tracing::info_span!("basin.compute", stopped = false).in_scope(|| {
                            let cut = basin_until(&map, &line, device, &stale);
                            tracing::Span::current().record("stopped", cut.is_none());
                            cut
                        });
                    let Some(cut) = cut else {
                        continue;
                    };
                    #[cfg(test)]
                    finished.fetch_add(1, Ordering::Relaxed);
                    let _ = done.send((id, cut));
                }
            };
            std::thread::Builder::new()
                .name("vale-basin".to_string())
                .spawn(work)
                .expect("the system can start a thread");
            jobs
        });
        let _ = jobs.send((self.request, map, line, device));
    }

    /// The basin of the last request, if it arrived after the last poll.
    pub fn poll(&mut self) -> Option<BasinCut> {
        while let Ok((id, cut)) = self.results.try_recv() {
            if id == self.request && self.waiting {
                self.waiting = false;
                return Some(cut);
            }
        }
        None
    }

    /// True until the basin of the last request arrives.
    pub fn pending(&self) -> bool {
        self.waiting
    }

    /// Stops the last request. Its result does not arrive.
    pub fn cancel(&mut self) {
        self.request += 1;
        self.newest.store(self.request, Ordering::Relaxed);
        self.waiting = false;
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use vale_terrain::{BasinSpec, ChannelShape, Elevation, Limits, Rain, basin};

    use super::*;
    use crate::globe::math::lonlat_to_dir;

    const N: usize = 128;

    fn line() -> BasinLine {
        let spec = BasinSpec {
            height: f64::from(Elevation::default().level(1500.0) - Elevation::default().level(0.0)),
            density: 0.02,
            seed: 7,
            erosion: 0.5,
            age: 0.5,
            lakes: 0.0,
            river_cut: 0.3,
            deposition: 0.0,
            branching: 0.0,
            uplift: true,
            particles: None,
            rain: Rain::default(),
            channel: ChannelShape::default(),
            world_km: 6371.0,
            limits: Limits::default(),
        };
        let outline = [(-25.0, -9.0), (25.0, -9.0), (25.0, 9.0), (-25.0, 9.0)];
        let outline = outline.map(|(lon, lat)| lonlat_to_dir(lon, lat)).to_vec();
        let mut line = BasinLine::new(spec, &[outline], N);
        for k in 0..=20 {
            line.push(lonlat_to_dir(-20.0 + 2.0 * f64::from(k), 0.0));
        }
        line
    }

    fn ground() -> Heightmap {
        Heightmap::new(N, Elevation::default().level(300.0))
    }

    fn wait(basiner: &mut Basiner) -> BasinCut {
        for _ in 0..2000 {
            if let Some(cut) = basiner.poll() {
                return cut;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("the basin did not arrive");
    }

    #[test]
    fn a_sync_request_is_ready_at_the_next_poll() {
        let mut basiner = Basiner::new(true);
        assert!(!basiner.pending());
        assert!(basiner.poll().is_none());
        basiner.request(ground(), line(), None);
        assert!(basiner.pending());
        let cut = basiner.poll().unwrap();
        assert!(!cut.rects.is_empty());
        assert!(!basiner.pending());
        assert!(basiner.poll().is_none());
    }

    #[test]
    fn the_worker_gives_the_basin_of_the_cpu() {
        let mut basiner = Basiner::new(false);
        basiner.request(ground(), line(), None);
        let cut = wait(&mut basiner);
        assert!(!basiner.pending());
        let cpu = basin(&ground(), &line());
        assert!(cut.rects == cpu.rects);
    }

    #[test]
    fn the_result_of_an_old_request_does_not_arrive() {
        for sync in [true, false] {
            let mut basiner = Basiner::new(sync);
            basiner.request(ground(), line(), None);
            basiner.cancel();
            assert!(!basiner.pending());
            std::thread::sleep(Duration::from_millis(50));
            assert!(basiner.poll().is_none());

            // A new request gives its own result, not the one before it.
            basiner.request(ground(), line(), None);
            let short = BasinLine::new(line().spec(), &[line().rings()[0][..2].to_vec()], N);
            basiner.request(ground(), short, None);
            assert!(wait(&mut basiner).rects.is_empty());
            assert!(!basiner.pending());
        }
    }

    #[test]
    fn the_worker_stops_the_basin_of_a_canceled_request() {
        let mut basiner = Basiner::new(false);
        basiner.request(ground(), line(), None);
        basiner.cancel();
        // The next request arrives, and the canceled basin stops before
        // its end.
        let short = BasinLine::new(line().spec(), &[line().rings()[0][..2].to_vec()], N);
        basiner.request(ground(), short, None);
        assert!(wait(&mut basiner).rects.is_empty());
        assert_eq!(basiner.finished.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn the_worker_makes_only_the_newest_basin() {
        let mut basiner = Basiner::new(false);
        for _ in 0..5 {
            basiner.request(ground(), line(), None);
        }
        // The worker is one thread, so the older jobs are done when the
        // newest basin arrives.
        let cut = wait(&mut basiner);
        assert!(cut.rects == basin(&ground(), &line()).rects);
        assert!(basiner.poll().is_none());
        assert_eq!(basiner.finished.load(Ordering::Relaxed), 1);
    }
}

#[cfg(test)]
mod timing {
    use std::time::{Duration, Instant};

    use vale_terrain::{BasinSpec, ChannelShape, Elevation, Limits, Rain};

    use super::*;
    use crate::globe::math::lonlat_to_dir;

    /// The CPU time of the process, in seconds. Linux only.
    fn cpu_seconds() -> f64 {
        let stat = std::fs::read_to_string("/proc/self/stat").unwrap_or_default();
        let fields: Vec<&str> = stat
            .rsplit(')')
            .next()
            .unwrap_or("")
            .split_whitespace()
            .collect();
        let ticks = |k: usize| {
            fields
                .get(k)
                .and_then(|f| f.parse::<f64>().ok())
                .unwrap_or(0.0)
        };
        (ticks(11) + ticks(12)) / 100.0
    }

    /// Prints the times of a held basin on a face of `N` texels (8192 by
    /// default), with a river added each `GAP` seconds (2 by default), as on
    /// an iPad: the time from the last request to its basin, and the CPU
    /// time of all requests. Run it in release.
    #[test]
    #[ignore = "manual"]
    fn manual_basin_requests() {
        let var = |k: &str, d: f64| {
            std::env::var(k)
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(d)
        };
        let n = var("N", 8192.0) as usize;
        let gap = Duration::from_secs_f64(var("GAP", 2.0));
        let elevation = Elevation::default();
        let mut map = Heightmap::new(n, elevation.level(300.0));
        for y in 0..n {
            for x in 0..n {
                let p = map.texel_dir(0, x, y);
                let hills = 200.0 * (40.0 * p[0]).sin() * (37.0 * p[1]).cos()
                    + 80.0 * (130.0 * p[1] + 3.0 * p[2]).sin();
                map.set(0, x, y, elevation.level(400.0 + hills));
            }
        }
        let spec = BasinSpec {
            height: f64::from(elevation.level(1500.0) - elevation.level(0.0)),
            density: 30.0 / 6371.0,
            seed: 7,
            erosion: 0.5,
            age: 0.5,
            lakes: 0.0,
            river_cut: 0.3,
            deposition: 0.0,
            branching: 0.0,
            uplift: true,
            particles: None,
            rain: Rain::default(),
            channel: ChannelShape::default(),
            world_km: 6371.0,
            limits: Limits::default(),
        };
        let outline = [(-6.0, -3.0), (6.0, -3.0), (6.0, 3.0), (-6.0, 3.0)];
        let outline = outline.map(|(lon, lat)| lonlat_to_dir(lon, lat)).to_vec();
        let rivers: [&[(f64, f64)]; 4] = [
            &[(-5.0, 0.0), (5.5, 0.2)],
            &[(-3.0, 2.5), (-1.0, 0.0)],
            &[(0.0, -2.5), (1.5, 0.1)],
            &[(2.0, 2.5), (3.5, 0.1)],
        ];
        let mut line = BasinLine::new(spec, &[outline], n);
        let mut lines = Vec::new();
        for (k, river) in rivers.iter().enumerate() {
            if k > 0 {
                line.begin_river();
            }
            let (a, b) = (river[0], river[1]);
            for s in 0..=100 {
                let t = f64::from(s) / 100.0;
                line.push(lonlat_to_dir(a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t));
            }
            lines.push(line.clone());
        }
        for (k, line) in lines.iter().enumerate() {
            let (start, cpu) = (Instant::now(), cpu_seconds());
            let _ = vale_terrain::basin(&map, line);
            println!(
                "one basin of {} rivers: {:.2} s, CPU {:.2} s",
                k + 1,
                start.elapsed().as_secs_f64(),
                cpu_seconds() - cpu,
            );
        }
        let mut basiner = Basiner::new(false);
        let (start, cpu) = (Instant::now(), cpu_seconds());
        let mut last = start;
        for (k, line) in lines.iter().enumerate() {
            let at = start + gap * k as u32;
            while Instant::now() < at {
                basiner.poll();
                std::thread::sleep(Duration::from_millis(5));
            }
            last = Instant::now();
            basiner.request(map.snapshot(), line.clone(), None);
        }
        while basiner.poll().is_none() {
            std::thread::sleep(Duration::from_millis(5));
        }
        let wall = last.elapsed().as_secs_f64();
        // The threads of old requests can still run.
        std::thread::sleep(Duration::from_secs(2));
        println!(
            "4 requests {:.1} s apart: last basin {wall:.2} s after the last request, CPU {:.2} s",
            gap.as_secs_f64(),
            cpu_seconds() - cpu,
        );
    }
}
