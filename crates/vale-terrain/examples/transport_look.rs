//! Runs the stochastic geomorphological transport on the GPU on a window of
//! ground with a range above a plain, and writes pictures of each seed after
//! a fixed number of steps. It prints the time of a step.
//!
//! ```sh
//! cargo run --release -p vale-terrain --features gpu --example transport_look -- 1 2 3
//! ```
//!
//! The pictures go to `target/transport-look`. `seed-S.png` is the whole
//! window, a hillshade with the water in blue and the deposits in sand
//! color. `seed-S-near.png` is the middle of the plain at 2 times the size.
//! `start.png` is the window before the first step. These variables change the
//! run:
//!
//! - `TRANSPORT_STEPS`, the count of steps, 1000 if not set.
//! - `TRANSPORT_SIZE`, the cells on a side, 512 if not set.
//! - `TRANSPORT_EVERY`, a picture each this many steps as well.
//! - `TRANSPORT_OUT`, the folder of the pictures.
//! - `TRANSPORT_SHADE`, the exaggeration of the hillshade, 3 if not set.
//! - `TRANSPORT_REAL`, the latitude and the longitude of a real place, for
//!   example `TRANSPORT_REAL=-43.44,172.4`. The tool then writes only
//!   `real-LAT,LON.png` and its near view, from the Copernicus GLO-30 DEM at
//!   the same cell size, with no water. `curl` fetches the tile to
//!   `target/copernicus`.
//! - `TRANSPORT_<FIELD>`, a field of `TransportParams` in capitals, for
//!   example `TRANSPORT_DEPOSITION=2e-4`.

use image::{Rgb, RgbImage};
use std::path::{Path, PathBuf};
use std::time::Instant;
use vale_terrain::{GpuTransport, TransportParams, TransportState, range_window};

fn env<T: std::str::FromStr>(name: &str) -> Option<T> {
    std::env::var(name).ok().and_then(|v| v.parse().ok())
}

fn params() -> TransportParams {
    let mut p = TransportParams::default();
    let fields: [(&str, &mut f32); 16] = [
        ("CELL_M", &mut p.cell_m),
        ("DT_YEARS", &mut p.dt_years),
        ("FRICTION", &mut p.friction),
        ("VISCOSITY", &mut p.viscosity),
        ("RAIN_M_PER_YEAR", &mut p.rain_m_per_year),
        ("EVAPORATION", &mut p.evaporation),
        ("EROSION", &mut p.erosion),
        ("DEPOSITION", &mut p.deposition),
        ("UPLIFT_M_PER_YEAR", &mut p.uplift_m_per_year),
        ("FILTER", &mut p.filter),
        ("SAMPLES_PER_CELL", &mut p.samples_per_cell),
        ("MAX_CHANGE_M", &mut p.max_change_m),
        ("START_DEPTH_M", &mut p.start_depth_m),
        ("MIN_DEPTH_M", &mut p.min_depth_m),
        ("MAX_SPEED", &mut p.max_speed),
        ("CREEP_M2_PER_YEAR", &mut p.creep_m2_per_year),
    ];
    for (name, value) in fields {
        if let Some(v) = env(&format!("TRANSPORT_{name}")) {
            *value = v;
        }
    }
    p
}

fn main() {
    let seeds: Vec<u32> = std::env::args()
        .skip(1)
        .filter_map(|a| a.parse().ok())
        .collect();
    let seeds = if seeds.is_empty() { vec![1] } else { seeds };
    let steps: u32 = env("TRANSPORT_STEPS").unwrap_or(1000);
    let n: usize = env("TRANSPORT_SIZE").unwrap_or(512);
    let every: Option<u32> = env("TRANSPORT_EVERY");
    let p = params();
    let out = PathBuf::from(
        std::env::var("TRANSPORT_OUT").unwrap_or_else(|_| "target/transport-look".into()),
    );
    std::fs::create_dir_all(&out).expect("the folder of the pictures");

    if let Ok(place) = std::env::var("TRANSPORT_REAL") {
        let z = real(&place, n, p.cell_m);
        let s = TransportState {
            n,
            z: z.clone(),
            velocity: vec![[0.0; 2]; n * n],
            mass: vec![[0.0; 2]; n * n],
        };
        save(&out.join(format!("real-{place}.png")), &s, &s, &p);
        return;
    }

    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        ..Default::default()
    }))
    .expect("a GPU adapter");
    let info = adapter.get_info();
    println!("adapter: {} ({:?})", info.name, info.backend);
    let (device, queue) =
        pollster::block_on(adapter.request_device(&Default::default())).expect("a GPU device");

    let start = TransportState::new(n, range_window(n, p.cell_m), &p);
    save(&out.join("start.png"), &start, &start, &p);
    println!("{p:?}");
    println!(
        "{n} cells on a side of {} m, {steps} steps of {} years",
        p.cell_m, p.dt_years
    );
    for &seed in &seeds {
        let mut t = GpuTransport::new(&device, &start, &p);
        let wait = || {
            device
                .poll(wgpu::PollType::wait_indefinitely())
                .expect("the GPU finishes");
        };
        let mut times = Vec::new();
        for k in 0..steps {
            let begin = Instant::now();
            let mut encoder = device.create_command_encoder(&Default::default());
            t.step(&queue, &mut encoder, seed, k);
            queue.submit([encoder.finish()]);
            wait();
            times.push(begin.elapsed().as_secs_f64() * 1000.0);
            if every.is_some_and(|e| (k + 1) % e == 0 && k + 1 < steps) {
                let s = t.read(&device, &queue);
                stats(k + 1, &s, &start, &p);
                save(
                    &out.join(format!("seed-{seed}-step-{}.png", k + 1)),
                    &s,
                    &start,
                    &p,
                );
            }
        }
        let end = t.read(&device, &queue);
        save(&out.join(format!("seed-{seed}.png")), &end, &start, &p);
        times.sort_by(f64::total_cmp);
        println!(
            "seed {seed}: a step takes {:.2} ms (median), {:.2} ms (10th percentile), {:.2} ms (90th percentile)",
            times[times.len() / 2],
            times[times.len() / 10],
            times[times.len() * 9 / 10]
        );
    }
}

/// Prints percentiles of the speed, the water, the sediment share, and the
/// change of the elevation since the start.
fn stats(step: u32, s: &TransportState, start: &TransportState, p: &TransportParams) {
    let pct = |mut v: Vec<f32>| {
        v.sort_by(f32::total_cmp);
        let at = |q: f32| v[((v.len() - 1) as f32 * q) as usize];
        format!(
            "{:.3e} {:.3e} {:.3e} {:.3e}",
            at(0.01),
            at(0.5),
            at(0.99),
            at(1.0)
        )
    };
    let speed: Vec<f32> = s
        .velocity
        .iter()
        .map(|v| (v[0] * v[0] + v[1] * v[1]).sqrt())
        .collect();
    let tau: Vec<f32> = speed
        .iter()
        .map(|v| p.friction * 1000.0 / 8.0 * v * v)
        .collect();
    let erosion: Vec<f32> = tau
        .iter()
        .map(|t| p.erosion * t * t * p.dt_years * 31_557_600.0)
        .collect();
    let share: Vec<f32> = s
        .mass
        .iter()
        .map(|m| m[1] / m[0].max(p.min_depth_m))
        .collect();
    let deposit: Vec<f32> = share
        .iter()
        .map(|r| p.deposition * r * p.dt_years * 31_557_600.0)
        .collect();
    let change: Vec<f32> = s.z.iter().zip(&start.z).map(|(a, b)| a - b).collect();
    let total_e: f64 = erosion.iter().map(|&e| e as f64).sum();
    let total_d: f64 = deposit.iter().map(|&e| e as f64).sum();
    let mean_change: f64 = change.iter().map(|&e| e as f64).sum::<f64>() / change.len() as f64;
    println!(
        "step {step}: erosion {total_e:.3e} m, deposition {total_d:.3e} m per step summed over cells, mean change {mean_change:.3e} m"
    );
    println!("  speed m/s (1%, 50%, 99%, max)  {}", pct(speed));
    println!(
        "  water m                        {}",
        pct(s.mass.iter().map(|m| m[0]).collect())
    );
    println!("  erosion m/step                 {}", pct(erosion));
    println!("  deposition m/step              {}", pct(deposit));
    println!("  change since start m           {}", pct(change));
}

/// The elevations of a window of `n` cells of `cell_m` around a place of the
/// Copernicus GLO-30 DEM, from the nearest posts. The relief is shifted so
/// that the lowest cell is at 0 m.
fn real(place: &str, n: usize, cell_m: f32) -> Vec<f32> {
    let mut parts = place
        .split(',')
        .map(|v| v.trim().parse::<f64>().expect("a number"));
    let (lat, lon) = (parts.next().unwrap(), parts.next().unwrap());
    let (tlat, tlon) = (lat.floor() as i32, lon.floor() as i32);
    let name = format!(
        "Copernicus_DSM_COG_10_{}{:02}_00_{}{:03}_00_DEM",
        if tlat < 0 { 'S' } else { 'N' },
        tlat.unsigned_abs(),
        if tlon < 0 { 'W' } else { 'E' },
        tlon.unsigned_abs()
    );
    let dir = Path::new("target/copernicus");
    std::fs::create_dir_all(dir).expect("the folder of the tiles");
    let path = dir.join(format!("{name}.tif"));
    if !path.exists() {
        let url = format!("https://copernicus-dem-30m.s3.amazonaws.com/{name}/{name}.tif");
        let ok = std::process::Command::new("curl")
            .args(["-sfL", "-o"])
            .arg(&path)
            .arg(&url)
            .status()
            .is_ok_and(|s| s.success());
        assert!(ok, "curl fetches {url}");
    }
    let file = std::fs::File::open(&path).expect("the tile opens");
    let mut decoder = tiff::decoder::Decoder::new(std::io::BufReader::new(file)).expect("a TIFF");
    let (w, h) = decoder.dimensions().expect("the size of the tile");
    let tiff::decoder::DecodingResult::F32(posts) = decoder.read_image().expect("the posts") else {
        panic!("the tile has f32 posts");
    };
    let (w, h) = (w as usize, h as usize);
    // The posts are on a grid of 1/w degree of longitude and 1/h degree of
    // latitude, from the north-west corner.
    let m_per_deg = 111_320.0;
    let at = |dy: f64, dx: f64| {
        let la = lat - dy / m_per_deg;
        let lo = lon + dx / (m_per_deg * lat.to_radians().cos());
        let row = ((tlat as f64 + 1.0 - la) * h as f64)
            .round()
            .clamp(0.0, h as f64 - 1.0);
        let col = ((lo - tlon as f64) * w as f64)
            .round()
            .clamp(0.0, w as f64 - 1.0);
        posts[row as usize * w + col as usize]
    };
    let half = n as f64 / 2.0;
    let mut z: Vec<f32> = (0..n * n)
        .map(|i| {
            let (x, y) = ((i % n) as f64 - half, (i / n) as f64 - half);
            at(y * cell_m as f64, x * cell_m as f64)
        })
        .collect();
    let low = z.iter().copied().fold(f32::INFINITY, f32::min);
    z.iter_mut().for_each(|v| *v -= low);
    z
}

/// Writes the whole window and a near view of the middle of the plain.
fn save(path: &Path, s: &TransportState, start: &TransportState, p: &TransportParams) {
    let picture = render(s, start, p);
    picture.save(path).expect("the picture saves");
    let n = s.n as u32;
    let (x0, y0, side) = (n / 4, n / 2, n / 2);
    let near = image::imageops::crop_imm(&picture, x0, y0, side, side).to_image();
    let near = image::imageops::resize(&near, side * 2, side * 2, image::imageops::Nearest);
    let near_path = path.with_file_name(format!(
        "{}-near.png",
        path.file_stem().unwrap().to_string_lossy()
    ));
    near.save(near_path).expect("the near view saves");
}

/// A hillshade from the northwest, tinted by elevation. Water is blue by
/// its thickness, and a deposit of more than 0.5 m is sand.
fn render(s: &TransportState, start: &TransportState, p: &TransportParams) -> RgbImage {
    let n = s.n;
    let at = |x: usize, y: usize| s.z[y.min(n - 1) * n + x.min(n - 1)];
    let exaggeration = env("TRANSPORT_SHADE").unwrap_or(3.0) / p.cell_m;
    RgbImage::from_fn(n as u32, n as u32, |x, y| {
        let (x, y) = (x as usize, y as usize);
        let i = y * n + x;
        let dx = (at(x + 1, y) - at(x.saturating_sub(1), y)) * exaggeration / 2.0;
        let dy = (at(x, y + 1) - at(x, y.saturating_sub(1))) * exaggeration / 2.0;
        let norm = (dx * dx + dy * dy + 1.0).sqrt();
        let light = (((dx - dy) * -0.5 + std::f32::consts::FRAC_1_SQRT_2) / norm).clamp(0.0, 1.0);
        let h = (s.z[i] / 1500.0).clamp(0.0, 1.0);
        let mut c = [0.55 + 0.35 * h, 0.62 + 0.18 * h, 0.45 + 0.30 * h];
        let deposit = s.z[i] - start.z[i];
        if deposit > 0.5 {
            let a = (deposit / 5.0).clamp(0.0, 1.0) * 0.7;
            for (k, sand) in [0.93, 0.85, 0.62].into_iter().enumerate() {
                c[k] += (sand - c[k]) * a;
            }
        }
        let shade = 0.35 + 0.75 * light;
        let mut rgb = c.map(|v| v * shade);
        let water = s.mass[i][0];
        let w = ((water / 0.05).log10() / 2.0).clamp(0.0, 1.0) * 0.85;
        for (k, blue) in [0.12, 0.35, 0.75].into_iter().enumerate() {
            rgb[k] += (blue - rgb[k]) * w;
        }
        Rgb(rgb.map(|v| (v.clamp(0.0, 1.0) * 255.0) as u8))
    })
}
