//! The brush on the GPU against the brush on the CPU.

use std::sync::{Arc, OnceLock, mpsc};

use vale_terrain::math::{V3, add, angle, arc_motion, cross, dot, lonlat_to_dir, normalize, scale};
use vale_terrain::{
    AbyssalHills, AbyssalStroke, BandEdges, BasinLine, BasinSpec, CHANNEL_WIDTHS_KM, ChannelMap,
    ChannelShape, ChannelWindow, CoarseHeights, CoastProfile, CoastSide, Elevation, ErodeBrush,
    ErodeStep, Erosion, FACES, FIELD_WGSL, FLOODPLAINS_KM, FlowMap, GROUP_STAMPS, GpuHeightmap,
    GpuParticles, GpuPyramid, GpuTiles, Heightmap, Hotspot, HotspotLine, HotspotPlan, Inlet,
    InletKind, LINE_SEGMENTS, LINE_SPACING, Land, LandStroke, Limits, LinePlan, Margin,
    MarginStroke, Mode, Momentum, MountainArea, MountainWater, Mountains, OuterFlow,
    ParticleSettings, Particles, PenPlace, Plateau, PlateauStroke, Pyramid, RIDGE_SLOTS, Rain,
    RangeLine, RangeMode, RangePlan, RangeSpec, Readback, Ridge, RidgeLine, RidgePlan, RunWater,
    SEAMOUNT_SLOTS, STAMP_SLOTS, Scarp, ScarpStroke, SeamountStroke, Seamounts, Stamp, StampPlan,
    StrokeLine, TILE_SIZE, TILES_WGSL, TILT_ANGLE, TILT_DIRECTION, TILT_EROSION, TILT_HEIGHT_M,
    TaperCurve, TexelRect, Tilt, TiltArea, Trench, TrenchLine, TrenchMargin, TrenchPlan,
    TrenchSide, WINDOW_CELLS, Window, WindowHeights, basin_until, channel_map, face_dir,
    pyramid_layout, tiles_layout, window_channels,
};

/// The largest difference between a GPU level and a CPU level after raise,
/// lower, and flatten stamps, in 16-bit steps. The shader works with 32-bit
/// numbers, so a result near a half step can round to the other side.
const TOLERANCE: u16 = 1;

/// The same for land plans with a smooth shore, and with bays. The noise of
/// the bays can move the shore by a small part of a texel, and the slopes
/// next to it have up to 4,000 steps for each texel.
const LAND_TOLERANCE: u16 = 1;
const LAND_BAY_TOLERANCE: u16 = 32;

/// The same for smooth stamps. Each smooth stamp reads the results of the
/// stamps before it, so a difference of one step can grow to two.
const SMOOTH_TOLERANCE: u16 = 2;

/// The same for shape stamps. A difference of one step at the lowest texel
/// or at the highest texel near a texel moves its curve by up to 3 steps
/// where the curve is steep, and each stamp reads the results of the stamps
/// before it.
const SHAPE_TOLERANCE: u16 = 4;

/// The same for a stroke of raise or lower stamps. Each stamp rounds its
/// result, and the next stamp adds to it, so the differences of the stamps
/// that touch one texel can add. In the strokes of this file, up to 90
/// stamps touch one texel, and the largest difference is 1.
const ADD_STROKE_TOLERANCE: u16 = 3;

/// The same for weather stamps. Each pair of texels moves a whole number of
/// levels. The 32-bit weight of a pair can give one level more or less, and a
/// texel is in four pairs.
const WEATHER_TOLERANCE: u16 = 2;

struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
}

/// The device for all tests. A software adapter is good enough.
fn gpu() -> &'static Gpu {
    static GPU: OnceLock<Gpu> = OnceLock::new();
    GPU.get_or_init(|| {
        let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
        if let Some(backends) = wgpu::Backends::from_env() {
            descriptor.backends = backends;
        }
        let instance = wgpu::Instance::new(descriptor);
        let request = |force_fallback_adapter| {
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                force_fallback_adapter,
                ..Default::default()
            }))
        };
        let adapter = request(false)
            .or_else(|_| request(true))
            .expect("the GPU tests need a wgpu adapter, and this machine has none");
        let info = adapter.get_info();
        eprintln!(
            "adapter: {} ({:?}, {:?})",
            info.name, info.backend, info.device_type
        );
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
                .expect("the adapter gives a device");
        Gpu { device, queue }
    })
}

fn full(n: usize) -> TexelRect {
    TexelRect {
        x0: 0,
        y0: 0,
        x1: n,
        y1: n,
    }
}

impl Gpu {
    fn encoder(&self) -> wgpu::CommandEncoder {
        self.device.create_command_encoder(&Default::default())
    }

    fn submit(&self, enc: wgpu::CommandEncoder) {
        self.queue.submit([enc.finish()]);
    }

    /// A GPU heightmap with the texels and the channel map of `cpu`.
    fn copy_of(&self, cpu: &Heightmap) -> GpuHeightmap {
        self.copy_with_tiles(cpu, TILE_SIZE)
    }

    /// The same as `copy_of`, with `tile` by `tile` texels in a GPU tile.
    fn copy_with_tiles(&self, cpu: &Heightmap, tile: usize) -> GpuHeightmap {
        let map = GpuHeightmap::with_tile_size(&self.device, cpu.face_size() as u32, tile);
        map.clear(&self.queue, cpu.base());
        for (face, rect) in cpu.allocated_rects() {
            let mut data = Vec::new();
            cpu.read_rect(face, rect, &mut data);
            map.upload(&self.queue, face as u32, rect, &data);
        }
        if let Some(channels) = cpu.channels() {
            map.upload_channels(&self.queue, channels);
        }
        if let Some(window) = cpu.window() {
            map.upload_window(&self.queue, Some(window));
        }
        map
    }

    /// Applies the stamps to the GPU heightmap and to the CPU heightmap, as
    /// one stroke. Returns the number of batches.
    fn stamp(&self, map: &GpuHeightmap, cpu: &mut Heightmap, stamps: &[Stamp]) -> usize {
        map.begin_stroke(&self.queue);
        cpu.begin_stroke();
        let mut batches = 1;
        let mut enc = self.encoder();
        for stamp in stamps {
            let plan = cpu.stamp_plan(stamp);
            if !map.stamp(&self.queue, &mut enc, &plan) {
                self.submit(std::mem::replace(&mut enc, self.encoder()));
                map.begin_batch();
                batches += 1;
                assert!(map.stamp(&self.queue, &mut enc, &plan));
            }
            cpu.stamp(stamp);
        }
        self.submit(enc);
        map.begin_batch();
        batches
    }

    /// The texels of one rectangle on each face.
    fn read(&self, map: &GpuHeightmap, rect: TexelRect) -> Vec<Vec<u16>> {
        self.read_with(|enc, face| map.read_rect(&self.device, enc, face, rect))
    }

    /// The same as `read`, for a map with no brush.
    fn read_tiles(&self, map: &GpuTiles, rect: TexelRect) -> Vec<Vec<u16>> {
        self.read_with(|enc, face| map.read_rect(&self.device, enc, face, rect))
    }

    /// The texels of the readback that `read` makes for each face.
    fn read_with(
        &self,
        mut read: impl FnMut(&mut wgpu::CommandEncoder, u32) -> Readback,
    ) -> Vec<Vec<u16>> {
        let mut enc = self.encoder();
        let readbacks: Vec<_> = (0..FACES as u32).map(|face| read(&mut enc, face)).collect();
        self.submit(enc);
        let faces: Vec<_> = readbacks
            .into_iter()
            .map(|readback| {
                let (sender, receiver) = mpsc::channel();
                readback.map(move |levels| sender.send(levels).expect("the test waits"));
                receiver
            })
            .collect();
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("the device answers");
        // The poll of another test can run the callbacks, so wait for them.
        faces
            .into_iter()
            .map(|receiver| receiver.recv().expect("the readback runs"))
            .collect()
    }

    fn read_all(&self, map: &GpuHeightmap) -> Vec<Vec<u16>> {
        self.read(map, full(map.face_size() as usize))
    }
}

/// The largest difference between the GPU texels and the CPU texels.
fn max_difference(cpu: &Heightmap, faces: &[Vec<u16>]) -> u16 {
    let mut worst = 0;
    for (face, levels) in faces.iter().enumerate() {
        let mut expected = Vec::new();
        cpu.read_rect(face, full(cpu.face_size()), &mut expected);
        assert_eq!(levels.len(), expected.len());
        for (a, b) in levels.iter().zip(&expected) {
            worst = worst.max(a.abs_diff(*b));
        }
    }
    worst
}

/// The result of the same stamps on the GPU and on the CPU.
struct Run {
    /// The GPU texels of each face.
    faces: Vec<Vec<u16>>,
    /// The largest difference between a GPU texel and a CPU texel.
    difference: u16,
    batches: usize,
}

/// Applies the stamps to a copy of `cpu` on the GPU and to `cpu`.
fn run(cpu: &mut Heightmap, stamps: &[Stamp]) -> Run {
    let gpu = gpu();
    let map = gpu.copy_of(cpu);
    let batches = gpu.stamp(&map, cpu, stamps);
    let faces = gpu.read_all(&map);
    Run {
        difference: max_difference(cpu, &faces),
        faces,
        batches,
    }
}

/// Sets all texels of one face to one level.
fn set_face(map: &mut Heightmap, face: usize, level: u16) {
    let n = map.face_size();
    map.store_rect(face, full(n), &vec![level; n * n]);
}

/// A heightmap with hills on each face and a step at each face edge.
fn hills(n: usize) -> Heightmap {
    let mut map = Heightmap::new(n, 0);
    for face in 0..FACES {
        let mut data = Vec::with_capacity(n * n);
        for y in 0..n {
            for x in 0..n {
                let (fx, fy) = (x as f64 * 37.0 / n as f64, y as f64 * 29.0 / n as f64);
                let hill = 9000.0 * fx.sin() * fy.cos() + 2500.0 * (3.0 * fx + fy).sin();
                data.push((30000.0 + 1500.0 * face as f64 + hill) as u16);
            }
        }
        map.store_rect(face, full(n), &data);
    }
    map
}

const MODES: [Mode; 7] = [
    Mode::Raise,
    Mode::Lower,
    Mode::Smooth,
    Mode::Flatten,
    Mode::Terrace,
    Mode::Shape,
    Mode::Paint,
];

fn tolerance(mode: Mode) -> u16 {
    match mode {
        Mode::Smooth => SMOOTH_TOLERANCE,
        Mode::Shape => SHAPE_TOLERANCE,
        _ => TOLERANCE,
    }
}

fn stamp(center: V3, radius: f64, hardness: f64, mode: Mode) -> Stamp {
    Stamp {
        center,
        radius,
        hardness,
        flow: 0.8,
        mode,
        // The flatten target, or the terrace step. The hills cross sea level.
        level: if mode == Mode::Terrace { 1500 } else { 52000 },
        // The shape of the shape mode is toward old land, and the opacity
        // of the paint mode is less than full.
        strength: match mode {
            Mode::Shape => -0.7,
            Mode::Paint => 0.6,
            _ => 3000.0,
        },
        lower: 3000.0,
        talus: 0.0,
        scale: 0.1,
        seed: 1,
        motion: [0.0; 3],
        ridged: false,
        relief: 0.0,
        grain: 0.0,
        channel: vale_terrain::ChannelShape::default(),
        invert: false,
        inlet: vale_terrain::Inlet::default(),
        irregularity: Default::default(),
        profile: None,
        limits: Limits::default(),
    }
}

/// A read of a rectangle that spans tiles and starts at no tile edge, as
/// the read at the end of a stroke does. Each texel of each tile comes back.
#[test]
#[ignore = "gpu"]
fn read_rect_across_tiles_from_any_corner() {
    let gpu = gpu();
    let n = 4 * TILE_SIZE;
    let map = GpuHeightmap::new(&gpu.device, n as u32);
    map.clear(&gpu.queue, 1234);
    let code = |x: usize, y: usize| (y * 257 + x * 3 + 1) as u16;
    let data: Vec<u16> = (0..n)
        .flat_map(|y| (0..n).map(move |x| code(x, y)))
        .collect();
    map.upload(&gpu.queue, 2, full(n), &data);
    let rects = [
        TexelRect {
            x0: 17,
            y0: 40,
            x1: 3 * TILE_SIZE + 9,
            y1: 2 * TILE_SIZE + 77,
        },
        TexelRect {
            x0: TILE_SIZE - 1,
            y0: 1,
            x1: 4 * TILE_SIZE,
            y1: 3 * TILE_SIZE + 1,
        },
        TexelRect {
            x0: 101,
            y0: TILE_SIZE + 33,
            x1: 2 * TILE_SIZE + 1,
            y1: 4 * TILE_SIZE,
        },
    ];
    for rect in rects {
        let read = &gpu.read(&map, rect)[2];
        let width = rect.x1 - rect.x0;
        let wrong: Vec<_> = read
            .iter()
            .enumerate()
            .map(|(i, &level)| (rect.x0 + i % width, rect.y0 + i / width, level))
            .filter(|&(x, y, level)| level != code(x, y))
            .collect();
        assert!(
            wrong.is_empty(),
            "{rect:?}: {} of {} texels are wrong, the first at {:?}",
            wrong.len(),
            read.len(),
            &wrong[..wrong.len().min(4)],
        );
    }
}

#[test]
#[ignore = "gpu"]
fn upload_and_read_rect_round_trip() {
    let gpu = gpu();
    let n = 256;
    let map = GpuHeightmap::new(&gpu.device, n as u32);
    assert_eq!(map.face_size(), 256);
    map.clear(&gpu.queue, 1234);
    // The width is odd, so the rows of the readback have padding.
    let rect = TexelRect {
        x0: 17,
        y0: 40,
        x1: 150,
        y1: 99,
    };
    let code = |x: usize, y: usize| (y * 257 + x * 3) as u16;
    let data: Vec<u16> = (rect.y0..rect.y1)
        .flat_map(|y| (rect.x0..rect.x1).map(move |x| code(x, y)))
        .collect();
    map.upload(&gpu.queue, 3, rect, &data);
    assert_eq!(gpu.read(&map, rect)[3], data);
    for (face, levels) in gpu.read_all(&map).iter().enumerate() {
        for (i, &level) in levels.iter().enumerate() {
            let (x, y) = (i % n, i / n);
            let inside = (rect.x0..rect.x1).contains(&x) && (rect.y0..rect.y1).contains(&y);
            let expected = if face == 3 && inside {
                code(x, y)
            } else {
                1234
            };
            assert_eq!(level, expected, "face {face} x {x} y {y}");
        }
    }
}

#[test]
#[ignore = "gpu"]
fn gpu_matches_cpu_for_one_stamp() {
    let places = [
        ("face center", lonlat_to_dir(1.3, 0.7)),
        ("face edge", lonlat_to_dir(45.0, 0.0)),
        ("cube corner", lonlat_to_dir(45.0, 35.264)),
        ("pole", lonlat_to_dir(0.0, 90.0)),
    ];
    let mut worst = [0; MODES.len()];
    for (m, mode) in MODES.into_iter().enumerate() {
        for (place, center) in places {
            for radius in [0.01, 0.06, 0.3] {
                for hardness in [0.0, 0.5, 0.95] {
                    let mut cpu = hills(256);
                    let stamp = stamp(center, radius, hardness, mode);
                    let difference = run(&mut cpu, &[stamp]).difference;
                    assert!(
                        difference <= tolerance(mode),
                        "{mode:?} at the {place}, radius {radius}, hardness {hardness}: \
                         the difference is {difference}"
                    );
                    worst[m] = worst[m].max(difference);
                }
            }
        }
    }
    eprintln!("one stamp, largest difference for {MODES:?}: {worst:?}");
}

/// A brush near the size of a texel takes many samples in each texel, and a
/// hard brush takes them in the texels at its edge.
#[test]
#[ignore = "gpu"]
fn gpu_matches_cpu_for_stamps_near_the_texel_size() {
    let n = 256;
    let texel = std::f64::consts::FRAC_PI_2 / n as f64;
    let places = [
        ("face center", lonlat_to_dir(1.3, 0.7)),
        ("face edge", lonlat_to_dir(45.0, 0.2)),
        ("cube corner", lonlat_to_dir(44.6, 35.0)),
    ];
    let mut worst = [0; MODES.len()];
    for (m, mode) in MODES.into_iter().enumerate() {
        for (place, center) in places {
            for radius in [0.6, 1.0, 1.9, 2.5, 12.0] {
                for hardness in [0.0, 0.5, 1.0] {
                    let mut cpu = hills(n);
                    let stamp = stamp(center, radius * texel, hardness, mode);
                    let difference = run(&mut cpu, &[stamp]).difference;
                    assert!(
                        difference <= tolerance(mode),
                        "{mode:?} at the {place}, radius {radius} texels, hardness {hardness}: \
                         the difference is {difference}"
                    );
                    worst[m] = worst[m].max(difference);
                }
            }
        }
    }
    eprintln!("stamps near the texel size, largest difference for {MODES:?}: {worst:?}");
}

/// A stroke of stamps that overlap, across a face edge and near a cube
/// corner. The stroke needs more than one batch.
#[test]
#[ignore = "gpu"]
fn gpu_matches_cpu_for_a_stroke() {
    let mut worst = [0; MODES.len()];
    let mut most_batches = 0;
    for (m, mode) in MODES.into_iter().enumerate() {
        for (lat, radius, hardness) in [(4.0, 0.07, 0.5), (35.0, 0.12, 0.0), (20.0, 0.03, 0.95)] {
            let count = STAMP_SLOTS as usize / 2;
            let stamps: Vec<Stamp> = (0..count)
                .map(|i| {
                    let lon = 33.0 + 24.0 * i as f64 / count as f64;
                    stamp(lonlat_to_dir(lon, lat), radius, hardness, mode)
                })
                .collect();
            let mut cpu = hills(256);
            let Run {
                difference,
                batches,
                ..
            } = run(&mut cpu, &stamps);
            most_batches = most_batches.max(batches);
            let limit = match mode {
                Mode::Raise | Mode::Lower => ADD_STROKE_TOLERANCE,
                _ => tolerance(mode),
            };
            assert!(
                difference <= limit,
                "{mode:?} stroke at latitude {lat}: the difference is {difference}"
            );
            worst[m] = worst[m].max(difference);
        }
    }
    assert!(most_batches > 1);
    eprintln!("stroke, largest difference for {MODES:?}: {worst:?}");
}

fn weather(center: V3, radius: f64, hardness: f64) -> Stamp {
    Stamp {
        talus: 40.0,
        ..stamp(center, radius, hardness, Mode::Weather)
    }
}

#[test]
#[ignore = "gpu"]
fn gpu_weather_matches_cpu_for_one_stamp() {
    let places = [
        ("face center", lonlat_to_dir(1.3, 0.7)),
        ("face edge", lonlat_to_dir(45.0, 0.0)),
        ("cube corner", lonlat_to_dir(45.0, 35.264)),
        ("pole", lonlat_to_dir(0.0, 90.0)),
    ];
    let mut worst = 0;
    for (place, center) in places {
        for radius in [0.01, 0.06, 0.3] {
            for hardness in [0.0, 0.5, 0.95] {
                let mut cpu = hills(256);
                let before = levels(&cpu);
                let stamp = weather(center, radius, hardness);
                let difference = run(&mut cpu, &[stamp]).difference;
                assert!(levels(&cpu) != before, "{place}, radius {radius}");
                assert!(
                    difference <= WEATHER_TOLERANCE,
                    "weather at the {place}, radius {radius}, hardness {hardness}: \
                     the difference is {difference}"
                );
                worst = worst.max(difference);
            }
        }
    }
    eprintln!("one weather stamp, largest difference: {worst}");
}

/// A stroke of weather stamps that overlap, across a face edge and near a
/// cube corner.
fn weather_stroke(lat: f64, radius: f64, hardness: f64) -> Vec<Stamp> {
    let count = STAMP_SLOTS as usize / 2;
    (0..count)
        .map(|i| {
            let lon = 33.0 + 24.0 * i as f64 / count as f64;
            weather(lonlat_to_dir(lon, lat), radius, hardness)
        })
        .collect()
}

#[test]
#[ignore = "gpu"]
fn gpu_weather_matches_cpu_for_a_stroke() {
    let mut worst = 0;
    for (lat, radius, hardness) in [(4.0, 0.07, 0.5), (35.0, 0.12, 0.0), (20.0, 0.03, 0.95)] {
        let mut cpu = hills(256);
        let difference = run(&mut cpu, &weather_stroke(lat, radius, hardness)).difference;
        assert!(
            difference <= WEATHER_TOLERANCE,
            "weather stroke at latitude {lat}: the difference is {difference}"
        );
        worst = worst.max(difference);
    }
    eprintln!("weather stroke, largest difference: {worst}");
}

#[test]
#[ignore = "gpu"]
fn gpu_weather_keeps_the_sum_of_the_levels() {
    let sum = |faces: &[Vec<u16>]| -> u64 { faces.iter().flatten().map(|&l| u64::from(l)).sum() };
    let mut cpu = hills(256);
    let before: Vec<Vec<u16>> = (0..FACES)
        .map(|face| {
            let mut old = Vec::new();
            cpu.read_rect(face, full(256), &mut old);
            old
        })
        .collect();
    let faces = run(&mut cpu, &weather_stroke(35.0, 0.12, 0.0)).faces;
    assert!(faces != before);
    assert_eq!(sum(&faces), sum(&before));
}

/// On a large face, a small brush is a few texels wide. The angles are then
/// too small for a 32-bit cosine.
#[test]
#[ignore = "gpu"]
fn gpu_matches_cpu_for_a_small_brush_on_a_large_face() {
    let n = 2048;
    let mut cpu = Heightmap::new(n, 30000);
    set_face(&mut cpu, 2, 31000);
    let mut stamps = Vec::new();
    for mode in [Mode::Raise, Mode::Smooth, Mode::Flatten, Mode::Lower] {
        for (i, radius) in [0.002, 0.0035, 0.011].into_iter().enumerate() {
            for step in 0..8 {
                let lon = 44.9 + 0.03 * step as f64;
                let center = lonlat_to_dir(lon, 0.3 * i as f64 + 0.01 * step as f64);
                stamps.push(stamp(center, radius, 0.5, mode));
            }
        }
    }
    let difference = run(&mut cpu, &stamps).difference;
    eprintln!("small brush on a large face, largest difference: {difference}");
    assert!(difference <= SMOOTH_TOLERANCE, "{difference}");
}

/// A line of texels that crosses the +u edge of an even face at a right
/// angle. `m` is the place of the line along the edge. The line has `k`
/// texels on each face, and each texel touches the next one.
fn line_across_edge(n: usize, face: usize, m: usize, k: usize) -> Vec<(usize, usize, usize)> {
    assert!(face.is_multiple_of(2));
    let next = 2 * ((face / 2 + 1) % 3);
    let near = (n - k..n).map(|x| (face, x, m));
    // `u` of this face is the depth axis of the next face, and `v` of the
    // next face is the depth axis of this face.
    let far = (0..k).map(|i| (next, m, n - 1 - i));
    near.chain(far).collect()
}

/// Checks the levels along a line of `2 * k` texels with the face edge in
/// the middle.
fn assert_no_seam(name: &str, levels: &[i32], monotone: bool) {
    let k = levels.len() / 2;
    let jumps: Vec<i32> = levels.windows(2).map(|w| w[1] - w[0]).collect();
    let at_edge = jumps[k - 1].abs();
    let inside = jumps
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != k - 1)
        .map(|(_, jump)| jump.abs())
        .max()
        .unwrap();
    assert!(
        2 * at_edge <= 3 * inside + 4,
        "{name}: the jump at the edge is {at_edge}, and the largest jump inside is {inside}: \
         {levels:?}"
    );
    if monotone {
        let rising = levels[levels.len() - 1] > levels[0];
        assert!(
            jumps.iter().all(|&jump| jump == 0 || (jump > 0) == rising),
            "{name}: the levels go up and down: {levels:?}"
        );
    }
}

/// Smooths a map with one level on each face, then checks lines across the
/// edges of the even faces in `edges`.
fn smooth_and_check(levels: [u16; 3], center: V3, m: usize, edges: &[usize], monotone: bool) {
    let n = 256;
    let k = 12;
    let mut cpu = Heightmap::new(n, levels[0]);
    set_face(&mut cpu, 2, levels[1]);
    set_face(&mut cpu, 4, levels[2]);
    let stamps = vec![stamp(center, 0.15, 0.5, Mode::Smooth); 20];
    let Run {
        faces, difference, ..
    } = run(&mut cpu, &stamps);
    for &face in edges {
        let line = line_across_edge(n, face, m, k);
        let on_gpu: Vec<i32> = line
            .iter()
            .map(|&(face, x, y)| i32::from(faces[face][y * n + x]))
            .collect();
        let on_cpu: Vec<i32> = line
            .iter()
            .map(|&(face, x, y)| i32::from(cpu.get(face, x as i64, y as i64)))
            .collect();
        // The stamps changed each texel of the line.
        let old = |face: usize| i32::from(levels[face / 2]);
        for (i, &(face, ..)) in line.iter().enumerate() {
            assert_ne!(
                on_cpu[i],
                old(face),
                "texel {i} of the line is not in the brush"
            );
        }
        assert_no_seam(&format!("CPU, edge of face {face}"), &on_cpu, monotone);
        assert_no_seam(&format!("GPU, edge of face {face}"), &on_gpu, monotone);
    }
    assert!(
        difference <= SMOOTH_TOLERANCE,
        "the difference is {difference}"
    );
}

#[test]
#[ignore = "gpu"]
fn smooth_leaves_no_seam_at_a_face_edge() {
    // Face 0 and face 2 meet at longitude 45.
    smooth_and_check(
        [20000, 40000, 20000],
        lonlat_to_dir(45.0, 0.0),
        128,
        &[0],
        true,
    );
}

#[test]
#[ignore = "gpu"]
fn smooth_leaves_no_seam_at_a_cube_corner() {
    // Faces 0, 2, and 4 meet at this corner. Each line is 6 texels from it.
    let corner = lonlat_to_dir(45.0, 35.264);
    smooth_and_check([20000, 40000, 60000], corner, 249, &[0, 2, 4], false);
}

/// A heightmap with one large slope down to a sea, low hills on the slope,
/// and the channel map of its rivers.
fn river_land(n: usize) -> Heightmap {
    static CHANNELS: OnceLock<Arc<ChannelMap>> = OnceLock::new();
    let mut map = river_ground(n);
    assert_eq!(n, 256, "the channel map is for one size");
    let channels = CHANNELS.get_or_init(|| {
        let channels = channel_map(&CoarseHeights::new(&map), 6371.0);
        assert!(channels.has_rivers());
        Arc::new(channels)
    });
    map.set_channels(Some(channels.clone()));
    map
}

/// The ground of `river_land` with no channel map.
fn river_ground(n: usize) -> Heightmap {
    let low = lonlat_to_dir(160.0, -20.0);
    let mut map = Heightmap::new(n, 0);
    for face in 0..FACES {
        let mut data = Vec::with_capacity(n * n);
        for y in 0..n {
            for x in 0..n {
                let d = map.texel_dir(face, x, y);
                let slope = 31000.0 + 7000.0 * (1.0 - dot(d, low));
                let hill = 300.0 * (40.0 * d[0]).sin() * (40.0 * d[1]).cos()
                    + 200.0 * (55.0 * d[2] + 20.0 * d[0]).sin();
                data.push((slope + hill) as u16);
            }
        }
        map.store_rect(face, full(n), &data);
    }
    map
}

/// The ground of `river_land` on faces of 1024 texels, with flow cells of 2
/// texels. The channel lines are those of a world with a radius of
/// `world_km`.
fn coarse_river_land(world_km: f64) -> Heightmap {
    let mut map = river_ground(1024);
    let channels = channel_map(&CoarseHeights::new(&map), world_km);
    assert!(channels.lines().has_curves());
    map.set_channels(Some(Arc::new(channels)));
    map
}

/// The world of the wide channels of the tests, in kilometers.
const SMALL_WORLD_KM: f64 = 1000.0;

/// The largest settings on `SMALL_WORLD_KM`.
fn wide_channels() -> ChannelShape {
    ChannelShape::new(CHANNEL_WIDTHS_KM.1, FLOODPLAINS_KM.1, SMALL_WORLD_KM)
}

fn carve_with(center: V3, radius: f64, channel: ChannelShape) -> Stamp {
    Stamp {
        channel,
        ..stamp(center, radius, 0.5, Mode::Carve)
    }
}

/// The flow cells are 2 texels wide, so the channels are thinner than a
/// cell. Each test runs with the default settings and with wide channels.
#[test]
#[ignore = "gpu"]
fn gpu_carve_on_coarse_cells_matches_cpu() {
    let shapes = [
        ("default", ChannelShape::default(), 6371.0),
        ("wide", wide_channels(), SMALL_WORLD_KM),
    ];
    let places = [
        ("face center", lonlat_to_dir(1.3, 0.7)),
        ("face edge", lonlat_to_dir(45.0, 0.0)),
        ("cube corner", lonlat_to_dir(45.0, 35.264)),
    ];
    let mut worst = (0, 0);
    for (name, shape, world_km) in shapes {
        for (place, center) in places {
            let mut cpu = coarse_river_land(world_km);
            let before = levels(&cpu);
            let difference = run(&mut cpu, &[carve_with(center, 0.1, shape)]).difference;
            let changed = changes(&before, &levels(&cpu));
            assert!(
                changed > 0,
                "{name} at the {place}: no river is in the brush"
            );
            assert!(
                difference <= TOLERANCE,
                "{name} at the {place}: {difference}"
            );
            worst.0 = worst.0.max(difference);
        }
        let mut cpu = coarse_river_land(world_km);
        let stamps: Vec<Stamp> = stroke((31.0, 2.0), (59.0, 5.0), 120, 0.05, Mode::Carve)
            .into_iter()
            .map(|stamp| Stamp {
                channel: shape,
                ..stamp
            })
            .collect();
        let before = levels(&cpu);
        let difference = run_groups(&mut cpu, &stamps).difference;
        let changed = changes(&before, &levels(&cpu));
        assert!(changed > 100, "{name} stroke: {changed} texels changed");
        assert!(
            difference <= ADD_STROKE_TOLERANCE,
            "{name} stroke: {difference}"
        );
        worst.1 = worst.1.max(difference);
    }
    eprintln!("carve on coarse cells, largest difference: {worst:?}");
}

#[test]
#[ignore = "gpu"]
fn gpu_carve_with_a_floodplain_matches_cpu() {
    let land = coarse_river_land(SMALL_WORLD_KM);
    let lines = land.channels().unwrap().lines();
    // The stamps are on rivers with a floodplain.
    let mut plains: Vec<_> = lines
        .curves()
        .iter()
        .filter(|c| c.plains[1] > 0.5)
        .collect();
    assert!(plains.len() > 10, "{}", plains.len());
    plains.sort_by(|a, b| b.areas[1].total_cmp(&a.areas[1]));
    let centers: Vec<V3> = plains
        .iter()
        .step_by(plains.len() / 4)
        .map(|c| c.points[1])
        .collect();
    let before = levels(&land);
    let mut changed = Vec::new();
    for floodplain in [0.0, FLOODPLAINS_KM.1] {
        let shape = ChannelShape::new(CHANNEL_WIDTHS_KM.1, floodplain, SMALL_WORLD_KM);
        let mut cpu = land.snapshot();
        let stamps: Vec<Stamp> = centers
            .iter()
            .map(|&c| carve_with(c, 0.05, shape))
            .collect();
        let difference = run(&mut cpu, &stamps).difference;
        assert!(
            difference <= ADD_STROKE_TOLERANCE,
            "{floodplain}: {difference}"
        );
        changed.push(changes(&before, &levels(&cpu)));
    }
    assert!(changed[1] > 2 * changed[0] && changed[0] > 0, "{changed:?}");
}

/// A valley along the equator that goes down to the west, from face 2 to
/// face 0. The faces meet at longitude 45.
fn equator_valley(d: V3) -> u16 {
    let (lon, lat) = vale_terrain::math::dir_to_lonlat(d);
    let across = (lat - 0.4).abs();
    vale_terrain::Elevation::default().level(if lon > 10.0 && lon < 80.0 && across < 3.0 {
        100.0 + 20.0 * (lon - 10.0) + 300.0 * across
    } else {
        -1000.0
    })
}

/// `equator_valley` on faces 0 and 2, with all other ground deep below the
/// sea.
fn valley_faces(n: usize, level: impl Fn(V3) -> u16) -> Heightmap {
    let mut map = Heightmap::new(n, vale_terrain::Elevation::default().level(-1000.0));
    for face in [0, 2] {
        let data: Vec<u16> = (0..n * n)
            .map(|i| level(map.texel_dir(face, i % n, i / n)))
            .collect();
        map.store_rect(face, full(n), &data);
    }
    map
}

#[test]
#[ignore = "gpu"]
fn gpu_channel_leaves_no_seam_at_a_face_edge() {
    let n = 1024;
    let texel = std::f64::consts::FRAC_PI_2 / n as f64;
    let mut cpu = valley_faces(n, equator_valley);
    let channels = channel_map(&CoarseHeights::new(&cpu), 6371.0);
    let edge = lonlat_to_dir(45.0, 0.4);
    let nearest = channels.lines().curves().iter().map(|c| c.nearest(edge));
    let (_, [_, area, _]) = nearest.min_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
    let shape = ChannelShape {
        width: 6.0 * texel,
        reference: area,
        floodplain: 0.0,
    };
    cpu.set_channels(Some(Arc::new(channels)));
    let stamps: Vec<Stamp> = (0..=20)
        .map(|step| Stamp {
            strength: 2000.0,
            flow: 1.0,
            hardness: 1.0,
            ..carve_with(
                lonlat_to_dir(40.0 + 0.5 * f64::from(step), 0.4),
                0.05,
                shape,
            )
        })
        .collect();
    let Run {
        faces, difference, ..
    } = run(&mut cpu, &stamps);
    assert!(difference <= ADD_STROKE_TOLERANCE, "{difference}");
    let mut map = Heightmap::new(n, cpu.base());
    for (face, levels) in faces.iter().enumerate() {
        map.store_rect(face, full(n), levels);
    }
    // The bed and the middle of the bed at each place along the river. The
    // bed of the river is far below the beds of the streams.
    let profile = |lon: f64| {
        let lats = (0..400).map(|i| -1.6 + 0.01 * f64::from(i));
        let levels: Vec<(f64, u16)> = lats
            .map(|lat| (lat, map.sample(lonlat_to_dir(lon, lat))))
            .collect();
        let bed = levels.iter().map(|&(_, level)| level).min().unwrap();
        let in_bed = levels.iter().filter(|&&(_, level)| level <= bed + 200);
        let (sum, count) = in_bed.fold((0.0, 0.0), |(sum, count), &(lat, _)| {
            (sum + lat, count + 1.0)
        });
        (f64::from(bed), sum / count)
    };
    let mut last = profile(43.0);
    for i in 1..=200 {
        let lon = 43.0 + 0.02 * f64::from(i);
        let next = profile(lon);
        assert!((next.0 - last.0).abs() <= 25.0, "{lon}: {last:?} {next:?}");
        assert!((next.1 - last.1).abs() <= 0.05, "{lon}: {last:?} {next:?}");
        last = next;
    }
}

/// A wide valley along the equator with gentle sides.
fn gentle_valley(d: V3) -> u16 {
    let (lon, lat) = vale_terrain::math::dir_to_lonlat(d);
    let across = (lat - 0.4).abs();
    vale_terrain::Elevation::default().level(if lon > 10.0 && lon < 80.0 && across < 10.0 {
        100.0 + 20.0 * (lon - 10.0) + 40.0 * across
    } else {
        -1000.0
    })
}

/// The flow cells are 4 texels wide, and the channels are 3 texels wide.
#[test]
#[ignore = "gpu"]
fn gpu_erode_channels_match_cpu_on_a_large_face() {
    let n = 2048;
    let mut cpu = valley_faces(n, gentle_valley);
    let coarse = CoarseHeights::new(&cpu);
    assert_eq!(4 * coarse.size(), n);
    let mut erosion = Erosion::global(&coarse, n);
    let texel = std::f64::consts::FRAC_PI_2 / n as f64;
    erosion.set_channel(ChannelShape {
        width: 3.0 * texel,
        reference: 0.01,
        floodplain: 0.0,
    });
    let brushes = [erode_brush(40.0, 0.4, 0.1), erode_brush(47.0, 1.0, 0.1)];
    let mut probe = Erosion::global(&coarse, n);
    let step = probe.step(&brushes, 1.0);
    assert!(step.lines().is_some_and(|lines| lines.has_curves()));
    let (difference, changed) = erode_run(&mut cpu, &mut erosion, &brushes, 3);
    eprintln!("erode channels on a large face, largest difference: {difference}, {changed:?}");
    assert!(changed[0] > 1000 && changed[2] > 1000, "{changed:?}");
    assert!(difference <= TOLERANCE, "{difference}");
}

/// The lines of a global step and the drops of a window step use one buffer.
#[test]
#[ignore = "gpu"]
fn gpu_erode_matches_cpu_for_global_and_window_steps_in_turn() {
    let n = 2048;
    let mut cpu = valley_faces(n, gentle_valley);
    let gpu = gpu();
    let map = gpu.copy_of(&cpu);
    let mut run = |step: &ErodeStep, cpu: &mut Heightmap| {
        let mut enc = gpu.encoder();
        assert!(map.erode(&gpu.queue, &mut enc, step));
        gpu.submit(enc);
        map.begin_batch();
        assert!(cpu.erode(step) > 0);
    };
    for radius in [0.02, 0.06, 0.02] {
        let mut erosion = Erosion::global(&CoarseHeights::new(&cpu), n);
        let step = erosion.step(&[erode_brush(40.0, 0.4, 0.1)], 1.0);
        assert!(step.lines().is_some_and(|lines| lines.has_curves()));
        run(&step, &mut cpu);
        let window = Window::centered(lonlat_to_dir(40.0, 0.4), n, 1, 256);
        let mut erosion = Erosion::window_alone(&WindowHeights::new(&cpu, window));
        let step = erosion.step(&[erode_brush(40.0, 0.4, radius)], 1.0);
        assert!(step.lines().is_none());
        run(&step, &mut cpu);
    }
    let difference = max_difference(&cpu, &gpu.read_all(&map));
    assert!(difference <= TOLERANCE, "{difference}");
}

/// The number of levels that are not the same.
fn changes(before: &[u16], after: &[u16]) -> usize {
    let pairs = before.iter().zip(after);
    pairs.filter(|(old, new)| old != new).count()
}

/// The levels of all faces.
fn levels(map: &Heightmap) -> Vec<u16> {
    let mut all = Vec::new();
    for face in 0..FACES {
        map.read_rect(face, full(map.face_size()), &mut all);
    }
    all
}

#[test]
#[ignore = "gpu"]
fn gpu_carve_matches_cpu_for_one_stamp() {
    let places = [
        ("face center", lonlat_to_dir(1.3, 0.7)),
        ("face edge", lonlat_to_dir(45.0, 0.0)),
        ("cube corner", lonlat_to_dir(45.0, 35.264)),
        ("pole", lonlat_to_dir(0.0, 90.0)),
    ];
    let mut worst = 0;
    for (place, center) in places {
        for radius in [0.06, 0.3] {
            for hardness in [0.0, 0.95] {
                let mut cpu = river_land(256);
                let before = levels(&cpu);
                let stamp = stamp(center, radius, hardness, Mode::Carve);
                let difference = run(&mut cpu, &[stamp]).difference;
                let name = format!("the {place}, radius {radius}, hardness {hardness}");
                let changed = changes(&before, &levels(&cpu));
                assert!(changed > 0, "{name}: no river is in the brush");
                assert!(
                    difference <= TOLERANCE,
                    "{name}: the difference is {difference}"
                );
                worst = worst.max(difference);
            }
        }
    }
    eprintln!("one carve stamp, largest difference: {worst}");
}

/// Strokes across a face edge and past a cube corner. Many stamps touch
/// each texel, so the ground at some rivers goes down to sea level.
#[test]
#[ignore = "gpu"]
fn gpu_carve_matches_cpu_for_a_stroke() {
    let lines = [
        ("face edge", (31.0, 2.0), (59.0, 5.0)),
        ("cube corner", (35.0, 25.264), (55.0, 45.264)),
    ];
    let mut worst = 0;
    for (place, from, to) in lines {
        let stamps = stroke(from, to, 240, 0.05, Mode::Carve);
        let mut cpu = river_land(256);
        let before = levels(&cpu);
        let GroupRun {
            groups, difference, ..
        } = run_groups(&mut cpu, &stamps);
        assert!(
            groups.len() <= stamps.len() / GROUP_STAMPS + 2,
            "stroke at the {place}: the groups are {groups:?}"
        );
        let changed = changes(&before, &levels(&cpu));
        assert!(
            changed > 200,
            "stroke at the {place}: {changed} texels changed"
        );
        assert!(
            difference <= ADD_STROKE_TOLERANCE,
            "stroke at the {place}: the difference is {difference}"
        );
        worst = worst.max(difference);
    }
    eprintln!("carve stroke in groups, largest difference: {worst}");
}

#[test]
#[ignore = "gpu"]
fn upload_channels_reaches_the_shader() {
    let gpu = gpu();
    let n = 256;
    let mut cpu = river_land(n);
    cpu.set_channels(None);
    let before = levels(&cpu);
    // The copy has the channel map of a new `GpuHeightmap`, with no rivers.
    let map = gpu.copy_of(&cpu);
    let plan = cpu.stamp_plan(&stamp(lonlat_to_dir(45.0, 0.0), 0.3, 0.5, Mode::Carve));
    let carve = || {
        let mut enc = gpu.encoder();
        assert!(map.stamp(&gpu.queue, &mut enc, &plan));
        gpu.submit(enc);
        map.begin_batch();
        gpu.read_all(&map).concat()
    };
    assert!(carve() == before);

    let channels = river_land(n)
        .channels()
        .expect("the map has rivers")
        .clone();
    assert_eq!(channels.size(), ChannelMap::size_for(n));
    map.upload_channels(&gpu.queue, &channels);
    cpu.set_channels(Some(channels));
    cpu.stamp(&plan.stamp);
    let carved = carve();
    assert!(carved != before);
    let cpu_levels = levels(&cpu);
    let difference = carved.iter().zip(&cpu_levels).map(|(a, b)| a.abs_diff(*b));
    assert!(difference.max().unwrap() <= TOLERANCE);

    map.upload_channels(
        &gpu.queue,
        &Arc::new(ChannelMap::empty(ChannelMap::size_for(n))),
    );
    assert!(carve() == carved);
}

/// The face size of `window_land`. The window of a `GpuHeightmap` is half of
/// a face wide at this size.
const WINDOW_FACE: usize = 2 * WINDOW_CELLS;

/// A heightmap with a slope and hills on faces 0 and 2, the channel map of
/// its rivers, and a window with cells of one texel. The window is on face 0,
/// and it covers a part of face 2. The faces meet at longitude 45.
fn window_land() -> Heightmap {
    type Land = (Vec<Vec<u16>>, Arc<ChannelMap>, Arc<ChannelWindow>);
    static LAND: OnceLock<Land> = OnceLock::new();
    let n = WINDOW_FACE;
    let mut map = Heightmap::new(n, 0);
    let (faces, channels, window) = LAND.get_or_init(|| {
        let low = lonlat_to_dir(160.0, -20.0);
        let face = |face: usize| -> Vec<u16> {
            let texels = (0..n * n).map(|i| {
                let d = map.texel_dir(face, i % n, i / n);
                let slope = 31000.0 + 7000.0 * (1.0 - dot(d, low));
                let hill = 300.0 * (40.0 * d[0]).sin() * (40.0 * d[1]).cos()
                    + 200.0 * (55.0 * d[2] + 20.0 * d[0]).sin()
                    + 20.0 * (300.0 * d[1]).sin() * (300.0 * d[2]).cos();
                (slope + hill) as u16
            });
            texels.collect()
        };
        let faces = vec![face(0), face(2)];
        let mut land = Heightmap::new(n, 0);
        land.store_rect(0, full(n), &faces[0]);
        land.store_rect(2, full(n), &faces[1]);
        let flow = FlowMap::new(&CoarseHeights::new(&land));
        let window = Window::centered(lonlat_to_dir(40.0, 3.0), n, 1, WINDOW_CELLS);
        assert_eq!(window.face, 0);
        assert!(window.x0 + WINDOW_CELLS as i64 > n as i64 + 150);
        let window = window_channels(&WindowHeights::new(&land, window), &flow, 6371.0);
        assert!(window.has_rivers());
        (faces, Arc::new(flow.channels(6371.0)), Arc::new(window))
    });
    map.store_rect(0, full(n), &faces[0]);
    map.store_rect(2, full(n), &faces[1]);
    map.set_channels(Some(channels.clone()));
    map.set_window(Some(window.clone()));
    map
}

/// Applies one stamp of a mode at each radius and hardness to `window_land`.
/// Each stamp changes more than `least` texels. Returns the largest
/// difference between the GPU and the CPU.
fn stamp_in_window(mode: Mode, lon: f64, lat: f64, face: usize, least: usize) -> u16 {
    let mut worst = 0;
    for radius in [0.05, 0.08] {
        for hardness in [0.0, 0.95] {
            let mut cpu = window_land();
            let mut without = window_land();
            without.set_window(None);
            let before = levels(&cpu);
            let stamp = stamp(lonlat_to_dir(lon, lat), radius, hardness, mode);
            let plan = cpu.stamp_plan(&stamp);
            let touched: Vec<usize> = (0..FACES).filter(|&f| plan.rects[f].is_some()).collect();
            assert_eq!(touched, [face], "the stamp is on one face");
            let difference = run(&mut cpu, &[stamp]).difference;
            let after = levels(&cpu);
            let changed = changes(&before, &after);
            assert!(changed > least, "radius {radius}: {changed} texels changed");
            // The window gives the result, not the channel map.
            without.stamp(&stamp);
            assert!(changes(&after, &levels(&without)) > least);
            worst = worst.max(difference);
        }
    }
    worst
}

#[test]
#[ignore = "gpu"]
fn gpu_carve_in_a_window_matches_cpu_for_one_stamp() {
    let difference = stamp_in_window(Mode::Carve, 30.0, 3.0, 0, 300);
    eprintln!("carve in a window, largest difference: {difference}");
    assert!(difference <= TOLERANCE, "{difference}");
}

#[test]
#[ignore = "gpu"]
fn gpu_carve_in_a_window_matches_cpu_past_a_face_edge() {
    let difference = stamp_in_window(Mode::Carve, 53.0, 3.0, 2, 300);
    eprintln!("carve in a window past a face edge, largest difference: {difference}");
    assert!(difference <= TOLERANCE, "{difference}");
}

/// A stroke from the face of the window to the next face.
///
/// The brush has no hard part, so each stamp has a different effect on a
/// texel. On the next face, the place of a texel in the window has an error
/// of about 0.0003 channel texels on the GPU. If many stamps have one effect
/// on a texel, and that effect is that near to a half step, each of them
/// rounds to the other side, and the differences add without a limit.
#[test]
#[ignore = "gpu"]
fn gpu_carve_in_a_window_matches_cpu_for_a_stroke() {
    let mut stamps = stroke((36.0, 2.0), (54.0, 5.0), 240, 0.05, Mode::Carve);
    for stamp in &mut stamps {
        stamp.hardness = 0.0;
    }
    let mut cpu = window_land();
    let before = levels(&cpu);
    let GroupRun {
        groups, difference, ..
    } = run_groups(&mut cpu, &stamps);
    assert!(
        groups.len() <= stamps.len() / GROUP_STAMPS + 2,
        "{groups:?}"
    );
    let n = WINDOW_FACE * WINDOW_FACE;
    let after = levels(&cpu);
    for face in [0, 2] {
        let changed = changes(&before[face * n..][..n], &after[face * n..][..n]);
        assert!(changed > 500, "face {face}: {changed} texels changed");
    }
    eprintln!("carve stroke in a window, largest difference: {difference}");
    assert!(difference <= ADD_STROKE_TOLERANCE, "{difference}");
}

#[test]
#[ignore = "gpu"]
fn gpu_ridge_matches_cpu_for_one_stamp() {
    let places = [
        ("face center", lonlat_to_dir(1.3, 0.7)),
        ("face edge", lonlat_to_dir(45.0, 0.0)),
        ("cube corner", lonlat_to_dir(45.0, 35.264)),
        ("pole", lonlat_to_dir(0.0, 90.0)),
    ];
    let mut worst = 0;
    for (place, center) in places {
        for radius in [0.06, 0.3] {
            for hardness in [0.0, 0.95] {
                let mut cpu = river_land(256);
                let before = levels(&cpu);
                let stamp = stamp(center, radius, hardness, Mode::Ridge);
                let difference = run(&mut cpu, &[stamp]).difference;
                let name = format!("the {place}, radius {radius}, hardness {hardness}");
                let changed = changes(&before, &levels(&cpu));
                assert!(changed > 0, "{name}: no land is in the brush");
                assert!(
                    difference <= TOLERANCE,
                    "{name}: the difference is {difference}"
                );
                worst = worst.max(difference);
            }
        }
    }
    eprintln!("one ridge stamp, largest difference: {worst}");
}

#[test]
#[ignore = "gpu"]
fn gpu_ridge_matches_cpu_at_sea_level() {
    let sea = Elevation::default().sea_level() as u16;
    let center = lonlat_to_dir(1.3, 0.7);
    for (level, raised) in [(sea, true), (sea - 1, false)] {
        let mut cpu = Heightmap::new(256, level);
        cpu.set_channels(river_land(256).channels().cloned());
        let before = levels(&cpu);
        let difference = run(&mut cpu, &[stamp(center, 0.3, 0.5, Mode::Ridge)]).difference;
        assert_eq!(levels(&cpu) != before, raised, "{level}");
        assert!(difference <= TOLERANCE, "{level}: {difference}");
    }
}

#[test]
#[ignore = "gpu"]
fn gpu_ridge_matches_cpu_for_a_stroke() {
    let lines = [
        ("face edge", (31.0, 2.0), (59.0, 5.0)),
        ("cube corner", (35.0, 25.264), (55.0, 45.264)),
    ];
    let mut worst = 0;
    for (place, from, to) in lines {
        let stamps = stroke(from, to, 240, 0.05, Mode::Ridge);
        let mut cpu = river_land(256);
        let before = levels(&cpu);
        let GroupRun {
            groups, difference, ..
        } = run_groups(&mut cpu, &stamps);
        assert!(
            groups.len() <= stamps.len() / GROUP_STAMPS + 2,
            "stroke at the {place}: the groups are {groups:?}"
        );
        let changed = changes(&before, &levels(&cpu));
        assert!(
            changed > 200,
            "stroke at the {place}: {changed} texels changed"
        );
        assert!(
            difference <= ADD_STROKE_TOLERANCE,
            "stroke at the {place}: the difference is {difference}"
        );
        worst = worst.max(difference);
    }
    eprintln!("ridge stroke in groups, largest difference: {worst}");
}

#[test]
#[ignore = "gpu"]
fn gpu_ridge_in_a_window_matches_cpu_for_one_stamp() {
    let difference = stamp_in_window(Mode::Ridge, 30.0, 3.0, 0, 300);
    eprintln!("ridge in a window, largest difference: {difference}");
    assert!(difference <= TOLERANCE, "{difference}");
}

#[test]
#[ignore = "gpu"]
fn gpu_ridge_in_a_window_matches_cpu_past_a_face_edge() {
    let difference = stamp_in_window(Mode::Ridge, 53.0, 3.0, 2, 300);
    eprintln!("ridge in a window past a face edge, largest difference: {difference}");
    assert!(difference <= TOLERANCE, "{difference}");
}

#[test]
#[ignore = "gpu"]
fn gpu_deposit_matches_cpu_for_one_stamp() {
    let places = [
        ("face center", lonlat_to_dir(1.3, 0.7)),
        ("face edge", lonlat_to_dir(45.0, 0.0)),
        ("cube corner", lonlat_to_dir(45.0, 35.264)),
        ("pole", lonlat_to_dir(0.0, 90.0)),
    ];
    let mut worst = 0;
    for (place, center) in places {
        for radius in [0.06, 0.3] {
            for hardness in [0.0, 0.95] {
                let mut cpu = river_land(256);
                let before = levels(&cpu);
                let stamp = stamp(center, radius, hardness, Mode::Deposit);
                let difference = run(&mut cpu, &[stamp]).difference;
                let name = format!("the {place}, radius {radius}, hardness {hardness}");
                let changed = changes(&before, &levels(&cpu));
                assert!(changed > 0, "{name}: no pit or valley is in the brush");
                assert!(
                    difference <= TOLERANCE,
                    "{name}: the difference is {difference}"
                );
                worst = worst.max(difference);
            }
        }
    }
    eprintln!("one deposit stamp, largest difference: {worst}");
}

#[test]
#[ignore = "gpu"]
fn gpu_deposit_matches_cpu_for_a_stroke() {
    let lines = [
        ("face edge", (31.0, 2.0), (59.0, 5.0)),
        ("cube corner", (35.0, 25.264), (55.0, 45.264)),
    ];
    let mut worst = 0;
    for (place, from, to) in lines {
        let stamps = stroke(from, to, 240, 0.05, Mode::Deposit);
        let mut cpu = river_land(256);
        let before = levels(&cpu);
        let GroupRun {
            groups, difference, ..
        } = run_groups(&mut cpu, &stamps);
        assert!(
            groups.len() <= stamps.len() / GROUP_STAMPS + 2,
            "stroke at the {place}: the groups are {groups:?}"
        );
        let changed = changes(&before, &levels(&cpu));
        assert!(
            changed > 100,
            "stroke at the {place}: {changed} texels changed"
        );
        assert!(
            difference <= ADD_STROKE_TOLERANCE,
            "stroke at the {place}: the difference is {difference}"
        );
        worst = worst.max(difference);
    }
    eprintln!("deposit stroke in groups, largest difference: {worst}");
}

#[test]
#[ignore = "gpu"]
fn gpu_deposit_in_a_window_matches_cpu_for_one_stamp() {
    let difference = stamp_in_window(Mode::Deposit, 30.0, 3.0, 0, 10);
    eprintln!("deposit in a window, largest difference: {difference}");
    assert!(difference <= TOLERANCE, "the difference is {difference}");
}

#[test]
#[ignore = "gpu"]
fn gpu_deposit_in_a_window_matches_cpu_past_a_face_edge() {
    let difference = stamp_in_window(Mode::Deposit, 53.0, 3.0, 2, 10);
    eprintln!("deposit in a window past a face edge, largest difference: {difference}");
    assert!(difference <= TOLERANCE, "the difference is {difference}");
}

/// The result of the same stamps in groups and one at a time.
struct GroupRun {
    /// The GPU texels of each face after the stamps in groups.
    faces: Vec<Vec<u16>>,
    /// The number of stamps in each group.
    groups: Vec<usize>,
    /// The number of times that the batch was full.
    full: usize,
    /// The largest difference between a GPU texel and a CPU texel.
    difference: u16,
}

/// Applies the stamps to `cpu`, to a GPU copy in groups, and to a GPU copy
/// one at a time. The two GPU results must be the same.
fn run_groups(cpu: &mut Heightmap, stamps: &[Stamp]) -> GroupRun {
    let gpu = gpu();
    let grouped = gpu.copy_of(cpu);
    let single = gpu.copy_of(cpu);
    let plans: Vec<StampPlan> = stamps.iter().map(|stamp| cpu.stamp_plan(stamp)).collect();

    let (mut groups, mut full) = (Vec::new(), 0);
    let mut enc = gpu.encoder();
    let mut rest = &plans[..];
    while !rest.is_empty() {
        let mut count = grouped.stamp_group(&gpu.queue, &mut enc, rest);
        if count == 0 {
            gpu.submit(std::mem::replace(&mut enc, gpu.encoder()));
            grouped.begin_batch();
            full += 1;
            count = grouped.stamp_group(&gpu.queue, &mut enc, rest);
            assert!(count > 0, "an empty batch takes a group");
        }
        groups.push(count);
        rest = &rest[count..];
    }
    gpu.submit(enc);
    grouped.begin_batch();

    let mut enc = gpu.encoder();
    for plan in &plans {
        if !single.stamp(&gpu.queue, &mut enc, plan) {
            gpu.submit(std::mem::replace(&mut enc, gpu.encoder()));
            single.begin_batch();
            assert!(single.stamp(&gpu.queue, &mut enc, plan));
        }
    }
    gpu.submit(enc);
    single.begin_batch();

    cpu.begin_stroke();
    for stamp in stamps {
        cpu.stamp(stamp);
    }
    let faces = gpu.read_all(&grouped);
    let one_at_a_time = gpu.read_all(&single);
    for face in 0..FACES {
        assert!(
            faces[face] == one_at_a_time[face],
            "face {face}: the groups and the single stamps give different texels"
        );
    }
    GroupRun {
        difference: max_difference(cpu, &faces),
        faces,
        groups,
        full,
    }
}

/// A stamp with a small effect, so that many of them on one texel stay
/// inside the range of the levels.
fn light(lon: f64, lat: f64, radius: f64, mode: Mode) -> Stamp {
    let base = stamp(lonlat_to_dir(lon, lat), radius, 0.5, mode);
    Stamp {
        flow: 0.1,
        strength: if mode == Mode::Paint {
            base.strength
        } else {
            1500.0
        },
        ..base
    }
}

/// A stroke of `count` stamps along a line of longitude and latitude.
fn stroke(from: (f64, f64), to: (f64, f64), count: usize, radius: f64, mode: Mode) -> Vec<Stamp> {
    (0..count)
        .map(|i| {
            let t = i as f64 / count as f64;
            let lon = from.0 + (to.0 - from.0) * t;
            let lat = from.1 + (to.1 - from.1) * t;
            light(lon, lat, radius, mode)
        })
        .collect()
}

/// Strokes of small stamps at about 0.1 of the radius apart, across a face
/// edge and past a cube corner.
#[test]
#[ignore = "gpu"]
fn groups_match_single_stamps_and_the_cpu_for_a_stroke() {
    let lines = [
        ("face edge", (31.0, 2.0), (59.0, 5.0)),
        ("cube corner", (35.0, 25.264), (55.0, 45.264)),
    ];
    let modes = [Mode::Raise, Mode::Lower, Mode::Flatten, Mode::Paint];
    let mut worst = [0; 4];
    for (m, mode) in modes.into_iter().enumerate() {
        for (place, from, to) in lines {
            let stamps = stroke(from, to, 240, 0.02, mode);
            let mut cpu = hills(256);
            let before: Vec<Vec<u16>> = (0..FACES)
                .map(|face| {
                    let mut old = Vec::new();
                    cpu.read_rect(face, full(256), &mut old);
                    old
                })
                .collect();
            let GroupRun {
                faces,
                groups,
                difference,
                ..
            } = run_groups(&mut cpu, &stamps);
            assert!(
                groups.len() <= stamps.len() / GROUP_STAMPS + 2,
                "{mode:?} stroke at the {place}: the groups are {groups:?}"
            );
            let touched = (0..FACES)
                .filter(|&face| before[face] != faces[face])
                .count();
            let expected = if place == "cube corner" { 3 } else { 2 };
            assert_eq!(touched, expected, "{mode:?} stroke at the {place}");
            let limit = match mode {
                Mode::Flatten | Mode::Paint => TOLERANCE,
                _ => ADD_STROKE_TOLERANCE,
            };
            assert!(
                difference <= limit,
                "{mode:?} stroke at the {place}: the difference is {difference}"
            );
            worst[m] = worst[m].max(difference);
        }
    }
    eprintln!("stroke in groups, largest difference for {modes:?}: {worst:?}");
}

/// Two paint strokes on the same place. The second stroke starts from the
/// levels after the first. Some of the tiles under the strokes have no
/// memory.
#[test]
#[ignore = "gpu"]
fn gpu_matches_cpu_for_two_paint_strokes() {
    let gpu = gpu();
    let mut cpu = hills(256);
    let part = TexelRect {
        x0: 0,
        y0: 0,
        x1: 100,
        y1: 256,
    };
    cpu.store_rect(0, part, &[0; 100 * 256]);
    let map = gpu.copy_with_tiles(&cpu, 32);
    let stamps: Vec<Stamp> = (0..40)
        .map(|i| Stamp {
            flow: 0.5,
            ..stamp(
                lonlat_to_dir(-6.0 + 0.3 * i as f64, 2.0),
                0.08,
                0.5,
                Mode::Paint,
            )
        })
        .collect();
    let mut after = Vec::new();
    for _ in 0..2 {
        gpu.stamp(&map, &mut cpu, &stamps);
        assert!(cpu.end_stroke());
        let faces = gpu.read_all(&map);
        let difference = max_difference(&cpu, &faces);
        assert!(difference <= TOLERANCE, "{difference}");
        after.push(faces);
    }
    assert!(after[0] != after[1], "the second stroke changes the levels");
}

/// A paint stroke on a pool with no room for the levels of each tile from
/// the start of the stroke. The stamps do not overlap, so the tiles with no
/// room give the same levels.
#[test]
#[ignore = "gpu"]
fn a_paint_stroke_on_a_full_pool_matches_the_cpu() {
    let gpu = gpu();
    // 6 faces of 36 by 36 tiles of 16 texels. The pool holds 8192 tiles.
    let (n, tile) = (576, 16);
    let mut cpu = hills(n);
    let map = gpu.copy_with_tiles(&cpu, tile);
    let level_tiles = FACES * 36 * 36;
    assert_eq!(map.allocated_tiles(), level_tiles);
    let centers = [
        (0.0, 0.0),
        (90.0, 0.0),
        (180.0, 0.0),
        (-90.0, 0.0),
        (0.0, 90.0),
        (0.0, -90.0),
    ];
    let stamps: Vec<Stamp> = centers
        .iter()
        .map(|&(lon, lat)| stamp(lonlat_to_dir(lon, lat), 0.3, 0.5, Mode::Paint))
        .collect();
    for _ in 0..2 {
        gpu.stamp(&map, &mut cpu, &stamps);
        cpu.end_stroke();
        assert_eq!(map.allocated_tiles(), 8192);
        let difference = max_difference(&cpu, &gpu.read_all(&map));
        assert!(difference <= TOLERANCE, "{difference}");
    }
    map.begin_stroke(&gpu.queue);
    gpu.submit(gpu.encoder());
    assert_eq!(map.allocated_tiles(), level_tiles);
}

#[test]
#[ignore = "gpu"]
fn a_group_has_one_mode_and_no_smooth_stamp() {
    use Mode::{Flatten, Lower, Raise, Smooth, Weather};
    let modes = [
        Raise, Raise, Smooth, Smooth, Flatten, Lower, Lower, Lower, Raise, Smooth, Flatten,
        Flatten, Weather, Weather,
    ];
    let stamps: Vec<Stamp> = modes
        .into_iter()
        .enumerate()
        .map(|(i, mode)| light(44.0 + 0.1 * i as f64, 34.0, 0.05, mode))
        .collect();
    let mut cpu = hills(256);
    let GroupRun {
        groups, difference, ..
    } = run_groups(&mut cpu, &stamps);
    assert_eq!(groups, [2, 1, 1, 1, 3, 1, 1, 2, 1, 1]);
    assert!(difference <= SMOOTH_TOLERANCE, "{difference}");
}

#[test]
#[ignore = "gpu"]
fn a_group_has_a_largest_size() {
    let stamps = vec![light(10.0, 5.0, 0.03, Mode::Raise); GROUP_STAMPS + 8];
    let mut cpu = hills(256);
    let GroupRun {
        groups, difference, ..
    } = run_groups(&mut cpu, &stamps);
    assert_eq!(groups, [GROUP_STAMPS, 8]);
    assert!(difference <= ADD_STROKE_TOLERANCE, "{difference}");
}

/// Each stamp at the cube corner takes three passes, and a change of mode
/// ends a group. The batch is full before the end of the list.
#[test]
#[ignore = "gpu"]
fn a_full_batch_takes_no_group() {
    let count = STAMP_SLOTS as usize;
    let stamps: Vec<Stamp> = (0..count)
        .map(|i| {
            let mode = [Mode::Raise, Mode::Lower][i / 2 % 2];
            light(45.0, 35.264, 0.04, mode)
        })
        .collect();
    let mut cpu = hills(256);
    let GroupRun {
        groups,
        full,
        difference,
        ..
    } = run_groups(&mut cpu, &stamps);
    assert_eq!(groups, vec![2; count / 2]);
    // Each group takes 3 of the slots.
    assert_eq!(full, (count / 2 * 3 - 1) / STAMP_SLOTS as usize);
    assert!(full > 0);
    assert!(difference <= ADD_STROKE_TOLERANCE, "{difference}");
}

/// Two places on one face. One pass for both would cover the texels between
/// them.
#[test]
#[ignore = "gpu"]
fn stamps_far_apart_are_not_one_group() {
    let stamps: Vec<Stamp> = (0..12)
        .map(|i| {
            let lon = if i % 2 == 0 { -30.0 } else { 30.0 };
            light(lon, 0.0, 0.03, Mode::Raise)
        })
        .collect();
    let mut cpu = hills(256);
    let GroupRun {
        groups, difference, ..
    } = run_groups(&mut cpu, &stamps);
    assert_eq!(groups, [1; 12]);
    assert!(difference <= ADD_STROKE_TOLERANCE, "{difference}");

    // Stamps on two faces are one group, with one pass for each face.
    let stamps: Vec<Stamp> = (0..12)
        .map(|i| {
            let lon = if i % 2 == 0 { 0.0 } else { 90.0 };
            light(lon, 0.0, 0.03, Mode::Raise)
        })
        .collect();
    let mut cpu = hills(256);
    let GroupRun {
        groups, difference, ..
    } = run_groups(&mut cpu, &stamps);
    assert_eq!(groups, [12]);
    assert!(difference <= ADD_STROKE_TOLERANCE, "{difference}");
}

/// The memory of the table of the tiles and of its start set, in bytes.
fn table_bytes(n: usize) -> usize {
    let per_side = n.div_ceil(TILE_SIZE);
    2 * FACES * per_side * per_side * 4
}

#[test]
#[ignore = "gpu"]
fn an_empty_world_takes_memory_for_the_table_only() {
    let gpu = gpu();
    for n in [4096, 8192] {
        let map = GpuHeightmap::new(&gpu.device, n as u32);
        map.clear(&gpu.queue, 30000);
        assert_eq!(map.allocated_tiles(), 0);
        assert_eq!(map.memory_bytes(), table_bytes(n), "face size {n}");
        // Each texel reads as the base level.
        let rect = TexelRect {
            x0: n - 300,
            y0: 100,
            x1: n,
            y1: 400,
        };
        for levels in gpu.read(&map, rect) {
            assert!(levels.iter().all(|level| *level == 30000));
        }
    }
}

/// The same brush in texels takes the same memory at each face size.
#[test]
#[ignore = "gpu"]
fn memory_grows_with_the_painted_tiles_and_not_with_the_face_size() {
    let gpu = gpu();
    let memory = |n: usize, stamps: usize| {
        let mut cpu = Heightmap::new(n, 30000);
        let map = gpu.copy_of(&cpu);
        // A brush of 300 texels across, at a tile corner near the face center.
        let radius = 150.0 * std::f64::consts::FRAC_PI_2 / n as f64;
        let stamps: Vec<Stamp> = (0..stamps)
            .map(|i| {
                stamp(
                    lonlat_to_dir(i as f64 * 2.0 * radius.to_degrees(), 0.0),
                    radius,
                    0.5,
                    Mode::Raise,
                )
            })
            .collect();
        gpu.stamp(&map, &mut cpu, &stamps);
        assert!(max_difference(&cpu, &gpu.read_all(&map)) <= TOLERANCE);
        (map.allocated_tiles(), map.memory_bytes() - table_bytes(n))
    };
    let (tiles, small) = memory(4096, 1);
    assert_eq!(tiles, 4);
    assert_eq!(memory(8192, 1), (tiles, small));
    // One layer of the pool and the render target of the brush.
    let tile = TILE_SIZE * TILE_SIZE * 2;
    assert_eq!(small, 64 * tile + 4 * tile);
    // More stamps take more tiles, and the same number at each face size.
    let (more_tiles, more) = memory(4096, 40);
    assert!(more_tiles > 64 && more > small);
    assert_eq!(memory(8192, 40), (more_tiles, more));
    // The pool has at most two times the memory of its tiles, plus a layer.
    assert!(more <= (2 * more_tiles + 64 + 4) * tile);
}

#[test]
#[ignore = "gpu"]
fn a_tile_at_the_base_level_gives_its_memory_back() {
    let gpu = gpu();
    let n = 1024;
    let map = GpuHeightmap::new(&gpu.device, n as u32);
    map.clear(&gpu.queue, 500);
    let tile = TexelRect {
        x0: 256,
        y0: 512,
        x1: 512,
        y1: 768,
    };
    let part = TexelRect {
        x0: 300,
        y0: 600,
        x1: 310,
        y1: 610,
    };
    // The base level takes no tile.
    map.upload(&gpu.queue, 2, part, &[500; 100]);
    assert_eq!(map.allocated_tiles(), 0);
    map.upload(&gpu.queue, 2, part, &[900; 100]);
    assert_eq!(map.allocated_tiles(), 1);
    let levels = &gpu.read(&map, tile)[2];
    assert_eq!(levels.iter().filter(|level| **level == 900).count(), 100);
    assert_eq!(
        levels.iter().filter(|level| **level == 500).count(),
        256 * 256 - 100
    );
    // A part of a tile at the base level keeps the tile.
    map.upload(&gpu.queue, 2, part, &[500; 100]);
    assert_eq!(map.allocated_tiles(), 1);
    map.upload(&gpu.queue, 2, tile, &vec![500; 256 * 256]);
    assert_eq!(map.allocated_tiles(), 0);
    assert!(gpu.read(&map, tile)[2].iter().all(|level| *level == 500));
    // The next tile takes the free slot.
    map.upload(&gpu.queue, 4, part, &[700; 100]);
    assert_eq!(map.allocated_tiles(), 1);
    assert_eq!(map.memory_bytes(), table_bytes(n) + 64 * 256 * 256 * 2);
    assert!(gpu.read(&map, part)[4].iter().all(|level| *level == 700));
    map.clear(&gpu.queue, 100);
    assert_eq!(map.memory_bytes(), table_bytes(n));
    assert!(gpu.read(&map, tile)[4].iter().all(|level| *level == 100));
}

/// A code that is different for each texel of a face of 64.
fn code(face: usize, x: usize, y: usize) -> u16 {
    (face * 5000 + y * 67 + x * 3) as u16
}

/// A map with tiles of 16, and codes on a part of four faces.
fn coded() -> Heightmap {
    let mut cpu = Heightmap::with_tile_size(64, 16, 321);
    for face in [0, 2, 3, 5] {
        for y in 5 + face..40 {
            for x in 20..64 - face {
                cpu.set(face, x, y, code(face, x, y));
            }
        }
    }
    cpu
}

/// A display map with the texels of `cpu`, reduced by `factor`.
fn display_of(gpu: &Gpu, cpu: &Heightmap, factor: usize) -> GpuTiles {
    let size = cpu.face_size().div_ceil(factor);
    let map = GpuTiles::with_tile_size(&gpu.device, size as u32, 16, cpu.base());
    for face in 0..FACES {
        let mut data = Vec::new();
        cpu.read_reduced(face, full(size), factor, &mut data);
        map.upload(&gpu.queue, face as u32, full(size), &data);
    }
    map
}

#[test]
#[ignore = "gpu"]
fn a_display_map_reads_the_same_levels_as_the_heightmap() {
    let gpu = gpu();
    let cpu = coded();
    let n = cpu.face_size();
    let heights = gpu.copy_with_tiles(&cpu, 16);
    let display = display_of(gpu, &cpu, 1);
    assert_eq!(display.face_size(), heights.face_size());
    let levels = gpu.read_tiles(&display, full(n));
    assert_eq!(max_difference(&cpu, &levels), 0);
    assert_eq!(levels, gpu.read_all(&heights));
    // A tile with no code takes no memory, as in the heightmap.
    assert_eq!(display.allocated_tiles(), cpu.allocated_tiles());
    assert_eq!(display.allocated_tiles(), heights.allocated_tiles());
    // The display map has no render target of a brush.
    let table = FACES * 4 * 4 * 4;
    assert_eq!(display.memory_bytes(), table + 64 * 16 * 16 * 2);

    // A part of a face goes to the same texels.
    let rect = TexelRect {
        x0: 10,
        y0: 30,
        x1: 37,
        y1: 50,
    };
    let data = vec![4000; 27 * 20];
    heights.upload(&gpu.queue, 1, rect, &data);
    display.upload(&gpu.queue, 1, rect, &data);
    let levels = gpu.read_tiles(&display, full(n));
    assert_eq!(levels, gpu.read_all(&heights));
    assert_eq!(
        levels[1].iter().filter(|level| **level == 4000).count(),
        540
    );
}

#[test]
#[ignore = "gpu"]
fn a_display_map_holds_the_reduced_levels() {
    let gpu = gpu();
    let cpu = coded();
    let display = display_of(gpu, &cpu, 4);
    assert_eq!(display.face_size(), 16);
    for (face, levels) in gpu.read_tiles(&display, full(16)).iter().enumerate() {
        let mut expected = Vec::new();
        cpu.read_reduced(face, full(16), 4, &mut expected);
        assert_eq!(*levels, expected, "face {face}");
    }
    // Faces 1 and 4 have the base level, so their tiles take no memory.
    assert_eq!(display.allocated_tiles(), 4);
}

#[test]
#[ignore = "gpu"]
fn clear_puts_each_tile_of_a_display_map_back_to_the_base() {
    let gpu = gpu();
    let cpu = coded();
    let display = display_of(gpu, &cpu, 1);
    assert!(display.allocated_tiles() > 0);
    display.clear(&gpu.queue, 9000);
    assert_eq!(display.allocated_tiles(), 0);
    assert_eq!(display.memory_bytes(), FACES * 4 * 4 * 4);
    for levels in gpu.read_tiles(&display, full(64)) {
        assert!(levels.iter().all(|level| *level == 9000));
    }
    // A tile that gets the new base level in each texel takes no memory.
    let tile = TexelRect {
        x0: 16,
        y0: 32,
        x1: 32,
        y1: 48,
    };
    display.upload(&gpu.queue, 2, tile, &[9000; 256]);
    assert_eq!(display.allocated_tiles(), 0);
    display.upload(&gpu.queue, 2, tile, &[1; 256]);
    assert_eq!(display.allocated_tiles(), 1);
    display.upload(&gpu.queue, 2, tile, &[9000; 256]);
    assert_eq!(display.allocated_tiles(), 0);
}

/// A shader that draws the levels of one face, texel by texel.
const SHOW_WGSL: &str = "
@group(0) @binding(0) var<uniform> face: u32;

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let at = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4<f32>(at * 2.0 - 1.0, 0.0, 1.0);
}

@fragment
fn fs_main(@builtin(position) at: vec4<f32>) -> @location(0) vec4<u32> {
    return vec4<u32>(tile_level(i32(face), vec2<i32>(at.xy)), 0u, 0u, 0u);
}
";

/// A pipeline that draws from each map with the layout of `tiles_layout`.
struct Show {
    pipeline: wgpu::RenderPipeline,
    faces: Vec<wgpu::BindGroup>,
}

impl Show {
    fn new(gpu: &Gpu) -> Show {
        let device = &gpu.device;
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let faces = (0..FACES as u32).map(|face| {
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: None,
                size: 4,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            gpu.queue.write_buffer(&buffer, 0, &face.to_le_bytes());
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: buffer.as_entire_binding(),
                }],
            })
        });
        let faces = faces.collect();
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: None,
            source: wgpu::ShaderSource::Wgsl(format!("{TILES_WGSL}\n{SHOW_WGSL}").into()),
        });
        let tiles = tiles_layout(device);
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&layout), Some(&tiles)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: None,
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::TextureFormat::R16Uint.into())],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        Show { pipeline, faces }
    }

    /// The levels that the shader reads from the bind group of a map, for
    /// each face of `n` by `n` texels.
    fn draw(&self, gpu: &Gpu, tiles: &wgpu::BindGroup, n: usize) -> Vec<Vec<u16>> {
        let row_bytes = (n * 2).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as usize);
        let size = wgpu::Extent3d {
            width: n as u32,
            height: n as u32,
            depth_or_array_layers: 1,
        };
        let mut enc = gpu.encoder();
        let buffers: Vec<_> = (0..FACES)
            .map(|face| {
                let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
                    label: None,
                    size,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::R16Uint,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                    view_formats: &[],
                });
                let view = target.create_view(&wgpu::TextureViewDescriptor::default());
                let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: None,
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations::default(),
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_pipeline(&self.pipeline);
                pass.set_bind_group(0, &self.faces[face], &[]);
                pass.set_bind_group(1, tiles, &[]);
                pass.draw(0..3, 0..1);
                drop(pass);
                let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
                    label: None,
                    size: (row_bytes * n) as u64,
                    usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                    mapped_at_creation: false,
                });
                enc.copy_texture_to_buffer(
                    target.as_image_copy(),
                    wgpu::TexelCopyBufferInfo {
                        buffer: &buffer,
                        layout: wgpu::TexelCopyBufferLayout {
                            offset: 0,
                            bytes_per_row: Some(row_bytes as u32),
                            rows_per_image: None,
                        },
                    },
                    size,
                );
                buffer
            })
            .collect();
        gpu.submit(enc);
        let mapped: Vec<_> = buffers
            .iter()
            .map(|buffer| {
                let (sender, receiver) = mpsc::channel();
                buffer.map_async(wgpu::MapMode::Read, .., move |result| {
                    sender.send(result).expect("the test waits");
                });
                receiver
            })
            .collect();
        gpu.device
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("the device answers");
        let levels = buffers.iter().zip(mapped).map(|(buffer, receiver)| {
            receiver
                .recv()
                .expect("the readback runs")
                .expect("the buffer maps");
            let bytes = buffer.get_mapped_range(..).expect("the buffer is mapped");
            let rows = bytes.chunks(row_bytes);
            let pairs = rows.flat_map(|row| row[..n * 2].as_chunks::<2>().0);
            pairs.map(|pair| u16::from_le_bytes(*pair)).collect()
        });
        levels.collect()
    }
}

/// The heightmap, a display map of the same size, and a display map of
/// another size and another base level go through one pipeline.
#[test]
#[ignore = "gpu"]
fn one_pipeline_draws_from_the_heightmap_and_from_each_display_map() {
    let gpu = gpu();
    let cpu = coded();
    let n = cpu.face_size();
    let heights = gpu.copy_with_tiles(&cpu, 16);
    let display = display_of(gpu, &cpu, 1);
    let mut other = Heightmap::with_tile_size(128, 16, 40_000);
    other.set(4, 100, 3, 77);
    other.set(1, 0, 127, 78);
    let other_display = display_of(gpu, &other, 1);

    let show = Show::new(gpu);
    assert_eq!(
        max_difference(&cpu, &show.draw(gpu, &heights.tiles(), n)),
        0
    );
    assert_eq!(
        max_difference(&cpu, &show.draw(gpu, &display.tiles(), n)),
        0
    );
    let levels = show.draw(gpu, &other_display.tiles(), 128);
    assert_eq!(max_difference(&other, &levels), 0);
    // A draw after an upload reads the new texels.
    display.upload(&gpu.queue, 1, full(n), &vec![555; n * n]);
    let levels = show.draw(gpu, &display.tiles(), n);
    assert!(levels[1].iter().all(|level| *level == 555));
}

/// The reset of a reader: the base level, then each tile that holds memory.
fn show(gpu: &Gpu, map: &GpuHeightmap, cpu: &mut Heightmap) {
    assert!(cpu.take_reset());
    map.clear(&gpu.queue, cpu.base());
    for (face, rect) in cpu.allocated_rects() {
        let mut data = Vec::new();
        cpu.read_rect(face, rect, &mut data);
        map.upload(&gpu.queue, face as u32, rect, &data);
    }
}

#[test]
#[ignore = "gpu"]
fn a_reset_shows_another_map_with_only_its_tiles() {
    let gpu = gpu();
    let n = 64;
    let mut first = Heightmap::with_tile_size(n, 16, 100);
    first.set(0, 3, 3, 900);
    first.set(2, 40, 20, 800);
    first.set(5, 63, 63, 700);
    let mut second = Heightmap::with_tile_size(n, 16, 300);
    second.set(2, 41, 21, 600);
    second.set(3, 10, 50, 500);
    let map = GpuHeightmap::with_tile_size(&gpu.device, n as u32, 16);

    show(gpu, &map, &mut first);
    assert_eq!(map.allocated_tiles(), 3);
    assert_eq!(max_difference(&first, &gpu.read_all(&map)), 0);

    // The maps were readers of their own state before, so they have no reset.
    second.take_reset();
    for (cpu, tiles) in [(&mut second, 2), (&mut first, 3)] {
        assert!(!cpu.take_reset());
        cpu.mark_reset();
        show(gpu, &map, cpu);
        assert_eq!(map.allocated_tiles(), tiles);
        assert_eq!(max_difference(cpu, &gpu.read_all(&map)), 0);
    }
}

/// The stamps of each mode on small tiles, across tile edges, a face edge,
/// and a cube corner. Some of the tiles under the stamps have no memory. The
/// levels do not depend on the tile size, so a tile edge is no seam.
#[test]
#[ignore = "gpu"]
fn small_tiles_give_the_same_levels_as_one_tile_for_each_face() {
    let gpu = gpu();
    for mode in MODES {
        let stamps = [
            stamp(lonlat_to_dir(3.0, 2.0), 0.2, 0.3, mode),
            stamp(lonlat_to_dir(45.0, 1.0), 0.1, 0.5, mode),
            stamp(lonlat_to_dir(44.0, 35.0), 0.15, 0.0, mode),
            stamp(lonlat_to_dir(40.0, 20.0), 0.02, 0.9, mode),
        ];
        let mut faces = Vec::new();
        let mut tiles = Vec::new();
        for tile in [256, 32, 24] {
            let mut cpu = hills(256);
            // The base level of `hills` on a part of face 0 and on face 2.
            let part = TexelRect {
                x0: 0,
                y0: 0,
                x1: 100,
                y1: 256,
            };
            cpu.store_rect(0, part, &[0; 100 * 256]);
            set_face(&mut cpu, 2, 0);
            let map = gpu.copy_with_tiles(&cpu, tile);
            tiles.push(map.allocated_tiles());
            gpu.stamp(&map, &mut cpu, &stamps);
            let levels = gpu.read_all(&map);
            let difference = max_difference(&cpu, &levels);
            assert!(
                difference <= tolerance(mode),
                "{mode:?}, tile {tile}: {difference}"
            );
            faces.push(levels);
        }
        // 3 columns of 8 tiles on face 0 and all 64 tiles of face 2 start
        // with no memory.
        assert_eq!(tiles, [5, 6 * 64 - 24 - 64, 6 * 121 - 44 - 121]);
        assert!(faces[1] == faces[0], "{mode:?}, tiles of 32 texels");
        assert!(faces[2] == faces[0], "{mode:?}, tiles of 24 texels");
    }
}

/// A smooth stamp on a bowl that crosses tile edges. The step from texel to
/// texel changes by the same amount at a tile edge and inside a tile.
#[test]
#[ignore = "gpu"]
fn smooth_leaves_no_seam_at_a_tile_edge() {
    let gpu = gpu();
    let n = 256;
    let mut cpu = Heightmap::new(n, 20000);
    let bowl: Vec<u16> = (0..n * n)
        .map(|i| 20000 + 2 * (i % n).abs_diff(128).pow(2) as u16)
        .collect();
    cpu.store_rect(0, full(n), &bowl);
    let map = gpu.copy_with_tiles(&cpu, 32);
    let smooth = stamp(lonlat_to_dir(0.0, 0.0), 0.3, 1.0, Mode::Smooth);
    gpu.stamp(&map, &mut cpu, &[smooth; 3]);
    let levels = gpu.read_all(&map);
    assert!(max_difference(&cpu, &levels) <= SMOOTH_TOLERANCE);
    let row: Vec<i32> = (100..157)
        .map(|x| i32::from(levels[0][128 * n + x]))
        .collect();
    assert!(
        row.iter()
            .zip(&bowl[128 * n + 100..])
            .any(|(a, b)| *a != i32::from(*b))
    );
    for (i, three) in row.windows(3).enumerate() {
        let bend = three[2] - 2 * three[1] + three[0];
        assert!(
            (bend - 4).abs() <= 3,
            "x {}: the bend is {bend}: {row:?}",
            101 + i
        );
    }
}

fn erode_brush(lon: f64, lat: f64, radius: f64) -> ErodeBrush {
    ErodeBrush {
        center: lonlat_to_dir(lon, lat),
        radius,
        hardness: 0.3,
        flow: 0.8,
    }
}

/// Applies steps of the erode brush to a copy of `cpu` on the GPU and to
/// `cpu`, with one submit for each step. Returns the largest difference
/// between a GPU texel and a CPU texel, and the number of texels that changed
/// on each face.
fn erode_run(
    cpu: &mut Heightmap,
    erosion: &mut Erosion,
    brushes: &[ErodeBrush],
    steps: usize,
) -> (u16, [usize; FACES]) {
    erode_run_with(cpu, erosion, brushes, steps, |step| step)
}

/// The same as `erode_run`, with `change` applied to each step.
fn erode_run_with(
    cpu: &mut Heightmap,
    erosion: &mut Erosion,
    brushes: &[ErodeBrush],
    steps: usize,
    change: impl Fn(ErodeStep) -> ErodeStep,
) -> (u16, [usize; FACES]) {
    let gpu = gpu();
    let map = gpu.copy_of(cpu);
    let before = levels(cpu);
    for _ in 0..steps {
        let step = change(erosion.step(brushes, 1.0));
        assert!(!step.is_empty());
        let mut enc = gpu.encoder();
        assert!(map.erode(&gpu.queue, &mut enc, &step));
        gpu.submit(enc);
        map.begin_batch();
        assert!(cpu.erode(&step) > 0);
    }
    let difference = max_difference(cpu, &gpu.read_all(&map));
    let (after, n) = (levels(cpu), cpu.face_size());
    let changed = std::array::from_fn(|face| {
        let texels = face * n * n..(face + 1) * n * n;
        changes(&before[texels.clone()], &after[texels])
    });
    (difference, changed)
}

/// An erosion of a window on `window_land` with cells of 2 texels. The window
/// is on face 0, and it covers a part of face 2.
fn window_erosion(cpu: &Heightmap) -> Erosion {
    let window = Window::centered(lonlat_to_dir(40.0, 3.0), WINDOW_FACE, 2, WINDOW_CELLS);
    assert_eq!(window.face, 0);
    let global = FlowMap::new(&CoarseHeights::new(cpu));
    Erosion::window(&WindowHeights::new(cpu, window), &global)
}

/// A cell of the global grid is 2 texels wide, and the brushes are on both
/// sides of a face edge. Thus the test covers the mix of the cells and the
/// cells past the edge.
#[test]
#[ignore = "gpu"]
fn gpu_erode_matches_cpu_for_a_global_step() {
    let mut cpu = window_land();
    let coarse = CoarseHeights::new(&cpu);
    assert_eq!(2 * coarse.size(), cpu.face_size());
    let mut erosion = Erosion::global(&coarse, cpu.face_size());
    let brushes = [erode_brush(41.0, 3.0, 0.1), erode_brush(49.0, 6.0, 0.1)];
    let (difference, changed) = erode_run(&mut cpu, &mut erosion, &brushes, 3);
    eprintln!("erode on the global grid, largest difference: {difference}, {changed:?}");
    assert!(changed[0] > 1000 && changed[2] > 1000, "{changed:?}");
    assert!(difference <= TOLERANCE, "{difference}");

    // A step with no free slot adds nothing.
    let gpu = gpu();
    let map = gpu.copy_of(&cpu);
    let step = erosion.step(&brushes, 1.0);
    let passes = step.rects().iter().flatten().count();
    assert!(passes >= 2);
    let mut enc = gpu.encoder();
    let mut steps = 0;
    while map.erode(&gpu.queue, &mut enc, &step) {
        steps += 1;
        assert!(steps * passes <= STAMP_SLOTS as usize);
    }
    assert_eq!(steps, STAMP_SLOTS as usize / passes);
    map.begin_batch();
    assert!(map.erode(&gpu.queue, &mut gpu.encoder(), &step));
}

/// A GPU can leave out tiles of a pass.
#[test]
#[ignore = "gpu"]
fn an_erode_pass_with_no_drawn_tiles_keeps_the_ground() {
    let cpu = window_land();
    let coarse = CoarseHeights::new(&cpu);
    let mut erosion = Erosion::global(&coarse, cpu.face_size());
    let step = erosion.step(&[erode_brush(41.0, 3.0, 0.1)], 1.0);
    assert!(!step.is_empty());
    let gpu = gpu();
    let map = gpu.copy_of(&cpu);
    map.skip_draws();
    let mut enc = gpu.encoder();
    assert!(map.erode(&gpu.queue, &mut enc, &step));
    gpu.submit(enc);
    assert_eq!(max_difference(&cpu, &gpu.read_all(&map)), 0);
}

/// The cells of the window of the brush are 1 texel wide, and the water of a
/// window with cells of 2 texels comes in.
#[test]
#[ignore = "gpu"]
fn gpu_erode_matches_cpu_for_a_step_on_the_window_of_a_brush() {
    let mut cpu = window_land();
    let view = Window::centered(lonlat_to_dir(40.0, 3.0), WINDOW_FACE, 2, WINDOW_CELLS);
    let global = FlowMap::new(&CoarseHeights::new(&cpu));
    let outer = OuterFlow::window(&WindowHeights::new(&cpu, view), &global);
    let brush = erode_brush(41.0, 3.0, 0.05);
    let window = Window::centered(brush.center, WINDOW_FACE, 1, WINDOW_CELLS);
    let mut erosion = Erosion::window_in(&WindowHeights::new(&cpu, window), &outer);
    let (difference, changed) = erode_run(&mut cpu, &mut erosion, &[brush], 3);
    eprintln!("erode on the window of a brush, largest difference: {difference}, {changed:?}");
    assert!(changed.iter().sum::<usize>() > 100, "{changed:?}");
    assert!(difference <= TOLERANCE, "{difference}");
}

/// The ground under the brush is below sea level, and it goes down as the
/// land does.
#[test]
#[ignore = "gpu"]
fn gpu_erode_matches_cpu_below_sea_level() {
    let mut cpu = window_land();
    let sea = vale_terrain::Elevation::default().level(vale_terrain::SEA_LEVEL);
    let before = levels(&cpu);
    let mut erosion = Erosion::global(&CoarseHeights::new(&cpu), cpu.face_size());
    let brush = erode_brush(125.0, -15.0, 0.1);
    assert!(cpu.sample(brush.center) < sea);
    let (difference, changed) = erode_run(&mut cpu, &mut erosion, &[brush], 3);
    eprintln!("erode below sea level, largest difference: {difference}, {changed:?}");
    let lowered = before.iter().zip(levels(&cpu));
    let lowered = lowered
        .filter(|&(&old, new)| old < sea && new < old)
        .count();
    assert!(lowered > 1000, "{lowered}");
    assert!(difference <= TOLERANCE, "{difference}");
}

#[test]
#[ignore = "gpu"]
fn gpu_erode_in_a_window_matches_cpu() {
    let mut cpu = window_land();
    let mut erosion = window_erosion(&cpu);
    let (difference, changed) =
        erode_run(&mut cpu, &mut erosion, &[erode_brush(30.0, 3.0, 0.05)], 3);
    eprintln!("erode in a window, largest difference: {difference}, {changed:?}");
    assert!(changed[0] > 1000, "{changed:?}");
    assert_eq!(changed.iter().sum::<usize>(), changed[0]);
    assert!(difference <= TOLERANCE, "{difference}");
}

/// A step that raises some cells by twice their drop and lowers the others.
fn with_rises(step: ErodeStep) -> ErodeStep {
    let rises = (step.drops().iter().enumerate())
        .map(|(i, &drop)| {
            if i % 3 == 0 {
                drop.saturating_mul(2)
            } else {
                0
            }
        })
        .collect();
    step.with_rises(rises)
}

#[test]
#[ignore = "gpu"]
fn gpu_erode_with_rises_matches_cpu() {
    let mut cpu = window_land();
    let coarse = CoarseHeights::new(&cpu);
    let mut erosion = Erosion::global(&coarse, cpu.face_size());
    let brushes = [erode_brush(41.0, 3.0, 0.1), erode_brush(49.0, 6.0, 0.1)];
    let before = levels(&cpu);
    let (difference, changed) = erode_run_with(&mut cpu, &mut erosion, &brushes, 3, with_rises);
    eprintln!("erode with rises on the global grid, largest difference: {difference}, {changed:?}");
    let raised = before
        .iter()
        .zip(levels(&cpu))
        .filter(|&(&old, new)| new > old);
    assert!(raised.count() > 100);
    assert!(difference <= TOLERANCE, "{difference}");

    let mut cpu = window_land();
    let mut erosion = window_erosion(&cpu);
    let before = levels(&cpu);
    let brushes = [erode_brush(30.0, 3.0, 0.05)];
    let (difference, changed) = erode_run_with(&mut cpu, &mut erosion, &brushes, 3, with_rises);
    eprintln!("erode with rises in a window, largest difference: {difference}, {changed:?}");
    let raised = before
        .iter()
        .zip(levels(&cpu))
        .filter(|&(&old, new)| new > old);
    assert!(raised.count() > 100);
    assert!(difference <= TOLERANCE, "{difference}");
}

#[test]
#[ignore = "gpu"]
fn gpu_erode_with_deposition_matches_cpu() {
    let mut cpu = window_land();
    let coarse = CoarseHeights::new(&cpu);
    let mut erosion = Erosion::global(&coarse, cpu.face_size());
    erosion.set_deposition(0.5);
    let brushes = [erode_brush(41.0, 3.0, 0.1), erode_brush(49.0, 6.0, 0.1)];
    let before = levels(&cpu);
    let (difference, changed) = erode_run(&mut cpu, &mut erosion, &brushes, 3);
    let raised = before
        .iter()
        .zip(levels(&cpu))
        .filter(|&(&old, new)| new > old);
    let raised = raised.count();
    eprintln!("erode with deposition, largest difference: {difference}, {changed:?}, {raised}");
    assert!(raised > 100, "{raised}");
    assert!(difference <= TOLERANCE, "{difference}");

    let mut cpu = window_land();
    let mut erosion = window_erosion(&cpu);
    erosion.set_deposition(0.5);
    let brushes = [erode_brush(30.0, 3.0, 0.05)];
    let (difference, changed) = erode_run(&mut cpu, &mut erosion, &brushes, 3);
    eprintln!("erode with deposition in a window, largest difference: {difference}, {changed:?}");
    assert!(difference <= TOLERANCE, "{difference}");
}

/// On the next face, the place of a texel in the window has a small error on
/// the GPU. The differences of the steps can add, so the test has one step.
#[test]
#[ignore = "gpu"]
fn gpu_erode_in_a_window_matches_cpu_past_a_face_edge() {
    let mut cpu = window_land();
    let mut erosion = window_erosion(&cpu);
    let (difference, changed) =
        erode_run(&mut cpu, &mut erosion, &[erode_brush(53.0, 3.0, 0.05)], 1);
    eprintln!("erode in a window past a face edge, largest difference: {difference}, {changed:?}");
    assert!(changed[2] > 1000, "{changed:?}");
    assert_eq!(changed.iter().sum::<usize>(), changed[2]);
    assert!(difference <= TOLERANCE, "{difference}");
}

/// The same for one warp stamp. The shader finds the offset place with
/// 32-bit numbers, so a level near a half step can round to the other side.
/// The largest difference in the tests of this file is 1.
const WARP_TOLERANCE: u16 = 1;

/// The same for a stroke of warp stamps. Each stamp reads the results of the
/// stamps before it, so a difference of one step can grow to two. The
/// largest difference in the strokes of this file is 1.
const WARP_STROKE_TOLERANCE: u16 = 2;

fn warp(center: V3, radius: f64, hardness: f64) -> Stamp {
    Stamp {
        strength: 0.5 * radius,
        scale: 0.5 * radius,
        seed: 7,
        ..stamp(center, radius, hardness, Mode::Warp)
    }
}

/// A heightmap with a level for each texel from `level`.
fn ground(n: usize, mut level: impl FnMut(V3) -> u16) -> Heightmap {
    let mut map = Heightmap::new(n, 0);
    for face in 0..FACES {
        let mut data = Vec::with_capacity(n * n);
        for y in 0..n {
            data.extend((0..n).map(|x| level(map.texel_dir(face, x, y))));
        }
        map.store_rect(face, full(n), &data);
    }
    map
}

/// Ground that is a smooth function of the direction, so it has no step at
/// a face edge. The steepest slope is 55000 levels for each radian.
fn smooth_ground(n: usize) -> Heightmap {
    ground(n, |d| {
        let hill = 9000.0 * (3.0 * d[0] + 1.0).sin() * (2.0 * d[1]).cos();
        (30000.0 + hill + 6000.0 * (4.0 * d[2] + d[0]).sin()).round() as u16
    })
}

/// Ground with the shape of `smooth_ground` below the sea level, from
/// -5,200 m to -2,400 m.
fn sea_ground(n: usize) -> Heightmap {
    ground(n, |d| {
        let hill = 4500.0 * (3.0 * d[0] + 1.0).sin() * (2.0 * d[1]).cos();
        (12000.0 + hill + 3000.0 * (4.0 * d[2] + d[0]).sin()).round() as u16
    })
}

/// Ground with a level for each texel that has no relation to the levels of
/// the texels around it.
fn rough_ground(n: usize) -> Heightmap {
    let mut state = 12345u32;
    ground(n, |_| {
        state = state.wrapping_mul(1664525).wrapping_add(1013904223);
        (state >> 16) as u16
    })
}

/// A face center, a face edge, a cube corner, and a pole.
const WARP_PLACES: [(&str, f64, f64); 4] = [
    ("face center", 1.3, 0.7),
    ("face edge", 45.0, 0.0),
    ("cube corner", 45.0, 35.264),
    ("pole", 0.0, 90.0),
];

#[test]
#[ignore = "gpu"]
fn gpu_warp_matches_cpu_for_one_stamp() {
    let mut worst = 0;
    for (place, lon, lat) in WARP_PLACES {
        // A brush of 3 texel steps has no offset, so the small brush gets a
        // large face.
        for (n, radius) in [(1024, 0.01), (256, 0.06), (256, 0.3)] {
            for hardness in [0.0, 0.5, 0.95] {
                let mut cpu = smooth_ground(n);
                let before = levels(&cpu);
                let stamp = warp(lonlat_to_dir(lon, lat), radius, hardness);
                let difference = run(&mut cpu, &[stamp]).difference;
                assert!(levels(&cpu) != before, "{place}, radius {radius}");
                assert!(
                    difference <= WARP_TOLERANCE,
                    "warp at the {place}, radius {radius}, hardness {hardness}: \
                     the difference is {difference}"
                );
                worst = worst.max(difference);
            }
        }
    }
    eprintln!("one warp stamp, largest difference: {worst}");
}

/// A stroke of warp stamps that overlap, across a face edge and near a cube
/// corner. Each stamp has its own seed.
fn warp_stroke(lat: f64, radius: f64, hardness: f64) -> Vec<Stamp> {
    let count = 64;
    (0..count)
        .map(|i| {
            let lon = 33.0 + 24.0 * f64::from(i) / f64::from(count);
            Stamp {
                seed: i,
                ..warp(lonlat_to_dir(lon, lat), radius, hardness)
            }
        })
        .collect()
}

#[test]
#[ignore = "gpu"]
fn gpu_warp_matches_cpu_for_a_stroke() {
    let mut worst = 0;
    for (lat, radius, hardness) in [(4.0, 0.07, 0.5), (35.0, 0.12, 0.0), (20.0, 0.05, 0.95)] {
        let mut cpu = smooth_ground(256);
        let before = levels(&cpu);
        let difference = run(&mut cpu, &warp_stroke(lat, radius, hardness)).difference;
        assert!(changes(&before, &levels(&cpu)) > 300, "latitude {lat}");
        assert!(
            difference <= WARP_STROKE_TOLERANCE,
            "warp stroke at latitude {lat}: the difference is {difference}"
        );
        worst = worst.max(difference);
    }
    eprintln!("warp stroke, largest difference: {worst}");
}

/// A push stamp with a motion of a quarter of the radius. The motion goes
/// east, or along +Y at a pole.
fn push(center: V3, radius: f64, hardness: f64) -> Stamp {
    let axis = if center[2].abs() < 0.9 {
        [0.0, 0.0, 1.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    Stamp {
        motion: scale(normalize(cross(axis, center)), 0.25 * radius),
        ..stamp(center, radius, hardness, Mode::Push)
    }
}

/// A stroke of push stamps a quarter of the radius apart, along a parallel
/// across a face edge.
fn push_stroke(lat: f64, radius: f64, hardness: f64) -> Vec<Stamp> {
    let step = (0.25 * radius).to_degrees() / lat.to_radians().cos();
    let at = |i: u32| lonlat_to_dir(33.0 + step * f64::from(i), lat);
    let count = (24.0 / step).ceil() as u32;
    (0..count)
        .map(|i| Stamp {
            motion: if i == 0 {
                [0.0; 3]
            } else {
                arc_motion(at(i - 1), at(i))
            },
            ..push(at(i), radius, hardness)
        })
        .collect()
}

#[test]
#[ignore = "gpu"]
fn gpu_push_matches_cpu_for_one_stamp() {
    let mut worst = 0;
    for (place, lon, lat) in WARP_PLACES {
        for (n, radius) in [(1024, 0.01), (256, 0.06), (256, 0.3)] {
            for hardness in [0.0, 0.5, 0.95] {
                let mut cpu = smooth_ground(n);
                let before = levels(&cpu);
                let stamp = push(lonlat_to_dir(lon, lat), radius, hardness);
                let difference = run(&mut cpu, &[stamp]).difference;
                assert!(levels(&cpu) != before, "{place}, radius {radius}");
                assert!(
                    difference <= WARP_TOLERANCE,
                    "push at the {place}, radius {radius}, hardness {hardness}: \
                     the difference is {difference}"
                );
                worst = worst.max(difference);
            }
        }
    }
    eprintln!("one push stamp, largest difference: {worst}");
}

#[test]
#[ignore = "gpu"]
fn gpu_push_matches_cpu_for_a_stroke() {
    let mut worst = 0;
    for (lat, radius, hardness) in [(4.0, 0.07, 0.5), (35.0, 0.12, 0.0), (20.0, 0.05, 0.95)] {
        let mut cpu = smooth_ground(256);
        let before = levels(&cpu);
        let difference = run(&mut cpu, &push_stroke(lat, radius, hardness)).difference;
        assert!(changes(&before, &levels(&cpu)) > 300, "latitude {lat}");
        assert!(
            difference <= WARP_STROKE_TOLERANCE,
            "push stroke at latitude {lat}: the difference is {difference}"
        );
        worst = worst.max(difference);
    }
    eprintln!("push stroke, largest difference: {worst}");
}

#[test]
#[ignore = "gpu"]
fn gpu_push_leaves_flat_ground_flat() {
    let mut cpu = Heightmap::new(256, 30000);
    let mut stamps = push_stroke(35.0, 0.12, 0.5);
    for (_, lon, lat) in WARP_PLACES {
        stamps.push(push(lonlat_to_dir(lon, lat), 0.3, 0.5));
    }
    let result = run(&mut cpu, &stamps);
    assert_eq!(result.difference, 0);
    assert!(levels(&cpu).iter().all(|&l| l == 30000));
}

/// Ground that rises and falls by 1000 levels around sea level, with a shore
/// near each place.
fn coastline_ground(n: usize) -> Heightmap {
    let sea = f64::from(Elevation::default().sea_level());
    ground(n, |d| {
        let hill = 700.0 * (70.0 * d[0] + 1.0).sin() * (60.0 * d[1]).cos();
        (sea + hill + 300.0 * (80.0 * d[2] + d[0]).sin()).round() as u16
    })
}

/// A coastline stamp that moves the shore by a part of its radius.
fn coastline(center: V3, radius: f64, hardness: f64) -> Stamp {
    Stamp {
        strength: 0.3 * radius,
        lower: 0.2 * radius,
        scale: 0.5 * radius,
        seed: 11,
        ..stamp(center, radius, hardness, Mode::Coastline)
    }
}

#[test]
#[ignore = "gpu"]
fn gpu_coastline_matches_cpu_for_one_stamp() {
    for (place, lon, lat) in WARP_PLACES {
        for (n, radius) in [(1024, 0.01), (256, 0.06), (256, 0.3)] {
            for (hardness, grain) in [(0.0, 0.0), (0.5, 0.0), (0.95, 4.0)] {
                let mut cpu = coastline_ground(n);
                let before = levels(&cpu);
                let center = lonlat_to_dir(lon, lat);
                let stamp = Stamp {
                    grain,
                    motion: arc_motion(center, lonlat_to_dir(lon + 0.3, lat + 0.2)),
                    ..coastline(center, radius, hardness)
                };
                let difference = run(&mut cpu, &[stamp]).difference;
                assert!(levels(&cpu) != before, "{place}, radius {radius}");
                assert!(
                    difference <= TOLERANCE,
                    "coastline at the {place}, radius {radius}, grain {grain}: \
                     the difference is {difference}"
                );
            }
        }
    }
}

/// The stamp with a cliff on the land and a shelf in the sea.
fn with_profile(stamp: Stamp) -> Stamp {
    let side = |width: f64, height: f64, points: &[[f64; 2]]| CoastSide {
        width: width * stamp.radius,
        height,
        curve: TaperCurve::new(points),
    };
    Stamp {
        profile: Some(CoastProfile {
            land: Some(side(0.5, 1200.0, &[[0.0, 0.6], [0.3, 0.85]])),
            sea: Some(side(0.8, 6000.0, &[[0.0, 0.0], [0.6, 0.1]])),
        }),
        ..stamp
    }
}

#[test]
#[ignore = "gpu"]
fn gpu_coastline_profile_matches_cpu() {
    for (place, lon, lat) in WARP_PLACES {
        let center = lonlat_to_dir(lon, lat);
        for moves in [0.0, 1.0] {
            let stamp = with_profile(coastline(center, 0.12, 0.5));
            let stamp = Stamp {
                flow: 0.4,
                strength: moves * stamp.strength,
                lower: moves * stamp.lower,
                ..stamp
            };
            let mut plain = coastline_ground(256);
            run(
                &mut plain,
                &[Stamp {
                    irregularity: Default::default(),
                    profile: None,
                    ..stamp
                }; 6],
            );
            let mut cpu = coastline_ground(256);
            let difference = run(&mut cpu, &[stamp; 6]).difference;
            assert!(
                changes(&levels(&plain), &levels(&cpu)) > 100,
                "{place}: no profile"
            );
            assert!(
                difference <= NOISE_STROKE_TOLERANCE,
                "profile at the {place}, moves {moves}: the difference is {difference}"
            );
        }
    }
}

#[test]
#[ignore = "gpu"]
fn gpu_coastline_matches_cpu_for_a_stroke() {
    for (lat, radius) in [(4.0f64, 0.07f64), (35.0, 0.12)] {
        let step = (0.12 * radius).to_degrees() / f64::to_radians(lat).cos();
        let count = (24.0 / step).ceil() as u32;
        let center = |i: u32| lonlat_to_dir(33.0 + step * f64::from(i), lat);
        let stamps: Vec<_> = (0..count)
            .map(|i| Stamp {
                flow: 0.4,
                ..coastline(center(i), radius, 0.5)
            })
            .collect();
        let mut cpu = coastline_ground(256);
        let before = levels(&cpu);
        let difference = run(&mut cpu, &stamps).difference;
        assert!(changes(&before, &levels(&cpu)) > 300, "latitude {lat}");
        assert!(
            difference <= NOISE_STROKE_TOLERANCE,
            "coastline stroke at latitude {lat}: the difference is {difference}"
        );
    }
}

/// The largest difference between the GPU and the CPU after a land stroke of
/// `count` places toward the northeast with a rising pressure, and the number
/// of changed texels.
fn land_run(start: &Heightmap, land: Land, (lon, lat): (f64, f64), count: u32) -> (u16, usize) {
    let gpu = gpu();
    let mut cpu = start.snapshot();
    let map = gpu.copy_of(start);
    let mut stroke = LandStroke::new(land, start.face_size(), start.elevation());
    map.begin_stroke(&gpu.queue);
    cpu.begin_stroke();
    let step = 0.2 * land.radius.to_degrees();
    let places: Vec<PenPlace> = (0..count)
        .map(f64::from)
        .map(|k| PenPlace {
            center: lonlat_to_dir(lon + step * k, lat + 0.4 * step * k),
            radius: land.radius,
            hardness: 1.0,
            flow: 0.6 + 0.4 * k / f64::from(count),
            joined: k > 0.0,
        })
        .collect();
    let mut enc = gpu.encoder();
    for places in places.chunks(3) {
        for plan in stroke.step(start, places) {
            cpu.land(&plan);
            if !map.land(&gpu.queue, &mut enc, &plan) {
                gpu.submit(std::mem::replace(&mut enc, gpu.encoder()));
                map.begin_batch();
                assert!(map.land(&gpu.queue, &mut enc, &plan));
            }
        }
    }
    gpu.submit(enc);
    map.begin_batch();
    cpu.end_stroke();
    (
        max_difference(&cpu, &gpu.read_all(&map)),
        changes(&levels(start), &levels(&cpu)),
    )
}

#[test]
#[ignore = "gpu"]
fn gpu_land_matches_cpu_for_a_stroke() {
    for (place, lon, lat) in WARP_PLACES {
        for (n, radius, count) in [(1024, 0.01f64, 9), (256, 0.06, 40), (256, 0.3, 4)] {
            // Land and sea that change place in each brush circle.
            let e = Elevation::default();
            let start = ground(n, |d| {
                let at = |k: usize| (1.7 * d[k] / radius.min(0.06) + 1.0).sin();
                e.level(100.0 + 1600.0 * (at(0) + at(1) + at(2)))
            });
            for (roughness, shelf_noise) in [(0.0, 0.0), (0.0, 1.0), (1.0, 0.4)] {
                for subtract in [false, true] {
                    let land = Land {
                        subtract,
                        radius,
                        roughness,
                        shelf_noise,
                        seed: 11,
                        world_km: 6371.0,
                        limits: Limits::default(),
                    };
                    let (difference, changed) = land_run(&start, land, (lon, lat), count);
                    let name = format!(
                        "land at the {place}, radius {radius}, roughness {roughness}, \
                         subtract {subtract}"
                    );
                    eprintln!("{name}: {difference}, {changed}");
                    assert!(changed > 10, "{name}");
                    let most = if roughness > 0.0 {
                        LAND_BAY_TOLERANCE
                    } else {
                        LAND_TOLERANCE
                    };
                    assert!(difference <= most, "{name}: the difference is {difference}");
                }
            }
        }
    }
}

/// A coastline stamp with inlets that reach far up the rivers of
/// `river_land`.
fn inlet_coastline(center: V3, radius: f64, hardness: f64, kind: InletKind) -> Stamp {
    Stamp {
        inlet: Inlet {
            kind,
            width: 0.01,
            depth: 1000.0,
            reach: 60000.0,
        },
        ..coastline(center, radius, hardness)
    }
}

/// The levels after a stamp on `map`, with no inlets.
fn without_inlets(map: &Heightmap, stamp: &Stamp) -> Vec<u16> {
    let mut map = map.snapshot();
    map.stamp(&Stamp {
        inlet: Inlet::default(),
        irregularity: Default::default(),
        profile: None,
        ..*stamp
    });
    levels(&map)
}

#[test]
#[ignore = "gpu"]
fn gpu_coastline_inlets_match_cpu_for_one_stamp() {
    let places = [
        ("coast", lonlat_to_dir(-150.0, -20.0)),
        ("face center", lonlat_to_dir(1.3, 0.7)),
        ("face edge", lonlat_to_dir(45.0, 0.0)),
        ("cube corner", lonlat_to_dir(45.0, 35.264)),
    ];
    let mut worst = 0;
    for kind in [InletKind::Ria, InletKind::Fjord] {
        for (place, center) in places {
            for (radius, hardness) in [(0.06, 0.0), (0.3, 0.95)] {
                let mut cpu = river_land(256);
                let stamp = inlet_coastline(center, radius, hardness, kind);
                let plain = without_inlets(&cpu, &stamp);
                let difference = run(&mut cpu, &[stamp]).difference;
                let name = format!("{kind:?} at the {place}, radius {radius}");
                assert!(changes(&plain, &levels(&cpu)) > 0, "{name}: no inlet");
                assert!(
                    difference <= TOLERANCE,
                    "{name}: the difference is {difference}"
                );
                worst = worst.max(difference);
            }
        }
    }
    eprintln!("one coastline stamp with inlets, largest difference: {worst}");
}

#[test]
#[ignore = "gpu"]
fn gpu_coastline_inlets_match_cpu_for_a_stroke() {
    let lines = [
        ("coast", (-160.0, -25.0), (-140.0, -15.0)),
        ("face edge", (31.0, 2.0), (59.0, 5.0)),
    ];
    let mut worst = 0;
    for kind in [InletKind::Ria, InletKind::Fjord] {
        for (place, from, to) in lines {
            let stamps: Vec<Stamp> = stroke(from, to, 240, 0.05, Mode::Coastline)
                .iter()
                .map(|s| Stamp {
                    flow: 0.4,
                    ..inlet_coastline(s.center, s.radius, 0.5, kind)
                })
                .collect();
            let mut cpu = river_land(256);
            let before = levels(&cpu);
            let difference = run(&mut cpu, &stamps).difference;
            let name = format!("{kind:?} stroke at the {place}");
            assert!(changes(&before, &levels(&cpu)) > 200, "{name}");
            assert!(
                difference <= ADD_STROKE_TOLERANCE,
                "{name}: the difference is {difference}"
            );
            worst = worst.max(difference);
        }
    }
    eprintln!("coastline stroke with inlets, largest difference: {worst}");
}

#[test]
#[ignore = "gpu"]
fn gpu_coastline_inlets_in_a_window_match_cpu() {
    let mut worst = 0;
    for kind in [InletKind::Ria, InletKind::Fjord] {
        for (lon, face) in [(30.0, 0), (53.0, 2)] {
            for (radius, hardness) in [(0.05, 0.0), (0.08, 0.95)] {
                let mut cpu = window_land();
                let mut without = window_land();
                without.set_window(None);
                let stamp = inlet_coastline(lonlat_to_dir(lon, 3.0), radius, hardness, kind);
                let plan = cpu.stamp_plan(&stamp);
                let touched: Vec<usize> = (0..FACES).filter(|&f| plan.rects[f].is_some()).collect();
                assert_eq!(touched, [face], "the stamp is on one face");
                let difference = run(&mut cpu, &[stamp]).difference;
                // The window gives the result, not the channel map.
                without.stamp(&stamp);
                let name = format!("{kind:?} at longitude {lon}, radius {radius}");
                assert!(changes(&levels(&cpu), &levels(&without)) > 50, "{name}");
                assert!(
                    difference <= TOLERANCE,
                    "{name}: the difference is {difference}"
                );
                worst = worst.max(difference);
            }
        }
    }
    eprintln!("coastline with inlets in a window, largest difference: {worst}");
}

/// The largest difference for a stroke of noise stamps. In the part of the
/// brush with full effect, the stamps of a stroke give a texel the same
/// change. If that change is near a half level, the GPU can round it the
/// other way at each of those stamps.
const NOISE_STROKE_TOLERANCE: u16 = 8;

/// A noise stamp with features up to the brush radius in size.
fn noise(center: V3, radius: f64, hardness: f64, ridged: bool, relief: f64) -> Stamp {
    Stamp {
        strength: 4000.0,
        lower: 4000.0,
        scale: radius,
        seed: 11,
        ridged,
        relief,
        ..stamp(center, radius, hardness, Mode::Noise)
    }
}

#[test]
#[ignore = "gpu"]
fn gpu_noise_matches_cpu_for_one_stamp() {
    let mut worst = 0;
    for (place, lon, lat) in WARP_PLACES {
        for (n, radius) in [(1024, 0.01), (256, 0.06), (256, 0.3)] {
            // The fifth value is the largest drop. The largest rise is 4000.
            for (hardness, ridged, invert, relief, lower, grain) in [
                (0.0, false, false, 0.0, 4000.0, 0.0),
                (0.5, true, false, 0.5, 4000.0, 0.0),
                (0.5, true, true, 0.0, 4000.0, 0.0),
                (0.95, false, false, 0.8, 4000.0, 0.0),
                (0.5, false, false, 0.0, 1000.0, 0.0),
                (0.5, true, true, 0.5, 1000.0, 0.0),
                (0.5, false, false, 0.0, 4000.0, 3.0),
                (0.5, true, false, 0.5, 4000.0, 9.0),
            ] {
                let mut cpu = smooth_ground(n);
                let before = levels(&cpu);
                let center = lonlat_to_dir(lon, lat);
                let stamp = Stamp {
                    invert,
                    lower,
                    grain,
                    motion: arc_motion(center, lonlat_to_dir(lon + 0.3, lat + 0.2)),
                    ..noise(center, radius, hardness, ridged, relief)
                };
                let difference = run(&mut cpu, &[stamp]).difference;
                assert!(levels(&cpu) != before, "{place}, radius {radius}");
                assert!(
                    difference <= TOLERANCE,
                    "noise at the {place}, radius {radius}, ridged {ridged}, invert {invert}, \
                     lower {lower}, grain {grain}: the difference is {difference}"
                );
                worst = worst.max(difference);
            }
        }
    }
    eprintln!("one noise stamp, largest difference: {worst}");
}

#[test]
#[ignore = "gpu"]
fn gpu_uplift_matches_cpu() {
    for (place, lon, lat) in WARP_PLACES {
        for (n, radius) in [(1024, 0.01), (256, 0.06), (256, 0.3)] {
            for (relief, irregularity) in [
                (0.0, 0.0),
                (0.5, 0.0),
                (1.0, 0.0),
                (0.0, 0.5),
                (1.0, 0.5),
                (1.0, 1.0),
            ] {
                let mut cpu = smooth_ground(n);
                let before = levels(&cpu);
                let stamp = Stamp {
                    mode: Mode::Uplift,
                    irregularity: vale_terrain::Irregularity {
                        amount: irregularity,
                        seed: 11,
                    },
                    ..noise(lonlat_to_dir(lon, lat), radius, 0.3, false, relief)
                };
                let difference = run(&mut cpu, &[stamp]).difference;
                assert!(levels(&cpu) != before, "{place}, radius {radius}");
                assert!(
                    difference <= TOLERANCE,
                    "uplift at the {place}, radius {radius}, relief {relief}, \
                     irregularity {irregularity}: {difference}"
                );
            }
        }
    }
}

/// An irregular stamp of each mode that has an outline but no other noise.
fn irregular(mode: Mode, center: V3, radius: f64, hardness: f64, amount: f64) -> Stamp {
    let (level, strength, flow) = match mode {
        Mode::Terrace => (1500, 0.0, 0.3),
        Mode::Paint => (50_000, 0.8, 0.5),
        Mode::Flatten => (30_000, 0.0, 0.3),
        _ => (0, 2000.0, 0.5),
    };
    Stamp {
        mode,
        level,
        strength,
        flow,
        irregularity: vale_terrain::Irregularity { amount, seed: 11 },
        ..noise(center, radius, hardness, false, 1.0)
    }
}

/// The edge of a hard irregular stamp is 2 texels wide, so a small difference
/// of the place on a 32-bit device can move a level by 2.
const IRREGULAR_TOLERANCE: u16 = 2;

const OUTLINE_MODES: [Mode; 5] = [
    Mode::Raise,
    Mode::Lower,
    Mode::Flatten,
    Mode::Terrace,
    Mode::Paint,
];

#[test]
#[ignore = "gpu"]
fn gpu_irregular_stamp_matches_cpu() {
    for mode in OUTLINE_MODES {
        for (place, lon, lat) in WARP_PLACES {
            for (n, radius) in [(1024, 0.01), (256, 0.06), (256, 0.3)] {
                for (hardness, amount) in [(0.3, 0.1), (0.3, 1.0), (0.8, 0.5), (1.0, 1.0)] {
                    let mut cpu = smooth_ground(n);
                    let before = levels(&cpu);
                    let stamp = irregular(mode, lonlat_to_dir(lon, lat), radius, hardness, amount);
                    let difference = run(&mut cpu, &[stamp]).difference;
                    assert!(levels(&cpu) != before, "{mode:?} at the {place}");
                    assert!(
                        difference <= IRREGULAR_TOLERANCE,
                        "{mode:?} at the {place}, radius {radius}, hardness {hardness}, \
                         irregularity {amount}: {difference}"
                    );
                }
            }
        }
    }
}

#[test]
#[ignore = "gpu"]
fn gpu_irregular_stroke_matches_cpu() {
    for mode in OUTLINE_MODES {
        for hardness in [0.3, 1.0] {
            let stamps: Vec<_> = (0..40)
                .map(|i| lonlat_to_dir(35.0 + 0.5 * f64::from(i), 12.0))
                .map(|center| irregular(mode, center, 0.07, hardness, 1.0))
                .collect();
            let mut cpu = smooth_ground(256);
            let before = levels(&cpu);
            let difference = run(&mut cpu, &stamps).difference;
            assert!(changes(&before, &levels(&cpu)) > 300, "{mode:?}");
            assert!(
                difference <= NOISE_STROKE_TOLERANCE,
                "{mode:?}, hardness {hardness}: {difference}"
            );
        }
    }
}

#[test]
#[ignore = "gpu"]
fn gpu_noise_matches_cpu_on_a_range_with_no_sea() {
    let center = lonlat_to_dir(1.3, 0.7);
    for (min, max) in [(2000.0, 5000.0), (0.0, 3000.0), (-6000.0, -200.0)] {
        let mut cpu = smooth_ground(256);
        // The levels do not change, so the ground fills the new range.
        let range = Elevation::new(min, max).unwrap();
        assert!(cpu.set_range(range, RangeMode::Stretch).is_some());
        let before = levels(&cpu);
        let stamp = Stamp {
            strength: 300.0,
            lower: 300.0,
            ..noise(center, 0.3, 0.5, false, 0.5)
        };
        let difference = run(&mut cpu, &[stamp]).difference;
        assert!(levels(&cpu) != before, "{min}..{max}");
        assert!(difference <= TOLERANCE, "{min}..{max}: {difference}");
    }
}

#[test]
#[ignore = "gpu"]
fn gpu_noise_matches_cpu_for_a_stroke() {
    let mut worst = 0;
    // A stroke along a latitude line other than the equator curves, so the
    // stroke with grain at latitude 35 has a grain that turns.
    for (lat, radius, ridged, grain) in [
        (4.0f64, 0.07f64, false, 0.0),
        (35.0, 0.12, true, 0.0),
        (20.0, 0.05, false, 0.0),
        (35.0, 0.12, true, 4.0),
        (4.0, 0.07, false, 9.0),
    ] {
        let step = (0.12 * radius).to_degrees() / f64::to_radians(lat).cos();
        let count = (24.0 / step).ceil() as u32;
        let center = |i: u32| lonlat_to_dir(33.0 + step * f64::from(i), lat);
        let stamps: Vec<_> = (0..count)
            .map(|i| Stamp {
                grain,
                motion: arc_motion(center(i.saturating_sub(1)), center(i)),
                ..noise(center(i), radius, 0.5, ridged, 0.5)
            })
            .collect();
        let mut cpu = smooth_ground(256);
        let before = levels(&cpu);
        let difference = run(&mut cpu, &stamps).difference;
        assert!(changes(&before, &levels(&cpu)) > 300, "latitude {lat}");
        assert!(
            difference <= NOISE_STROKE_TOLERANCE,
            "noise stroke at latitude {lat}, grain {grain}: the difference is {difference}"
        );
        worst = worst.max(difference);
    }
    eprintln!("noise stroke, largest difference: {worst}");
}

/// On a large face, the place of a texel needs most of the digits of a
/// 32-bit number.
#[test]
#[ignore = "gpu"]
fn gpu_warp_matches_cpu_on_a_large_face() {
    let mut cpu = smooth_ground(2048);
    let mut stamps = Vec::new();
    for (i, radius) in [0.004, 0.011, 0.05].into_iter().enumerate() {
        for step in 0..6 {
            let lon = 44.9 + 0.03 * f64::from(step);
            let center = lonlat_to_dir(lon, 0.3 * i as f64 + 0.01 * f64::from(step));
            stamps.push(warp(center, radius, 0.5));
        }
    }
    // A large brush at a cube corner.
    stamps.push(warp(lonlat_to_dir(44.0, 34.0), 0.3, 0.5));
    let before = levels(&cpu);
    let difference = run(&mut cpu, &stamps).difference;
    assert!(changes(&before, &levels(&cpu)) > 100_000);
    eprintln!("warp on a large face, largest difference: {difference}");
    assert!(difference <= WARP_STROKE_TOLERANCE, "{difference}");
}

#[test]
#[ignore = "gpu"]
fn gpu_warp_leaves_flat_ground_flat() {
    let n = 256;
    let mut cpu = Heightmap::new(n, 30000);
    let mut stamps = warp_stroke(35.0, 0.12, 0.5);
    for (_, lon, lat) in WARP_PLACES {
        stamps.push(Stamp {
            strength: 0.3,
            ..warp(lonlat_to_dir(lon, lat), 0.3, 0.5)
        });
    }
    let faces = run(&mut cpu, &stamps).faces;
    assert_eq!(faces.len(), FACES);
    for levels in faces {
        assert!(levels == vec![30000; n * n]);
    }
}

#[test]
#[ignore = "gpu"]
fn gpu_warped_level_is_between_the_levels_under_the_brush() {
    let n = 256;
    for (place, lon, lat) in WARP_PLACES {
        for radius in [0.06, 0.3] {
            for hardness in [0.0, 0.5, 0.95] {
                let name = format!("{place}, radius {radius}, hardness {hardness}");
                let mut cpu = rough_ground(n);
                let before = levels(&cpu);
                let center = lonlat_to_dir(lon, lat);
                let stamp = Stamp {
                    strength: radius,
                    ..warp(center, radius, hardness)
                };
                // The texels under the brush.
                let mut under = Vec::with_capacity(before.len());
                for face in 0..FACES {
                    for i in 0..n * n {
                        let dir = cpu.texel_dir(face, i % n, i / n);
                        under.push(dot(center, dir) > radius.cos());
                    }
                }
                let old = || before.iter().zip(&under).filter(|(_, under)| **under);
                let lo = old().map(|(level, _)| *level).min().unwrap();
                let hi = old().map(|(level, _)| *level).max().unwrap();
                let after = run(&mut cpu, &[stamp]).faces.concat();
                assert!(changes(&before, &after) > 100, "{name}");
                for (i, &level) in after.iter().enumerate() {
                    if under[i] {
                        assert!(lo <= level && level <= hi, "{name}");
                    } else {
                        assert_eq!(level, before[i], "{name}");
                    }
                }
            }
        }
    }
}

/// Warps smooth ground, then checks lines across the edges of the even faces
/// in `edges`, `m` texels along each edge.
fn warp_and_check(stamps: &[Stamp], edges: &[usize], lines: &[usize]) {
    let n = 256;
    let mut cpu = smooth_ground(n);
    let before = levels(&cpu);
    let Run {
        faces, difference, ..
    } = run(&mut cpu, stamps);
    for &face in edges {
        for &m in lines {
            let line = line_across_edge(n, face, m, 12);
            let on_gpu: Vec<i32> = line
                .iter()
                .map(|&(face, x, y)| i32::from(faces[face][y * n + x]))
                .collect();
            let on_cpu: Vec<i32> = line
                .iter()
                .map(|&(face, x, y)| i32::from(cpu.get(face, x as i64, y as i64)))
                .collect();
            let old = line
                .iter()
                .map(|&(face, x, y)| i32::from(before[(face * n + y) * n + x]));
            // The stamps changed most texels of the line.
            let changed = old.zip(&on_cpu).filter(|(old, new)| old != *new).count();
            assert!(changed > 12, "edge of face {face}, line {m}: {changed}");
            assert_no_seam(&format!("CPU, edge of face {face}"), &on_cpu, false);
            assert_no_seam(&format!("GPU, edge of face {face}"), &on_gpu, false);
        }
    }
    assert!(
        difference <= WARP_STROKE_TOLERANCE,
        "the difference is {difference}"
    );
}

#[test]
#[ignore = "gpu"]
fn warp_leaves_no_seam_at_a_face_edge() {
    // Face 0 and face 2 meet at longitude 45.
    let stamps: Vec<Stamp> = (0..16)
        .map(|i| Stamp {
            seed: i,
            ..warp(lonlat_to_dir(41.0 + 0.5 * f64::from(i), 2.0), 0.15, 0.5)
        })
        .collect();
    warp_and_check(&stamps, &[0], &[118, 126, 134, 142]);
}

#[test]
#[ignore = "gpu"]
fn warp_leaves_no_seam_at_a_cube_corner() {
    // Faces 0, 2, and 4 meet at this corner.
    let corner = lonlat_to_dir(45.0, 35.264);
    let stamps: Vec<Stamp> = (0..4)
        .map(|seed| Stamp {
            seed,
            ..warp(corner, 0.2, 0.5)
        })
        .collect();
    warp_and_check(&stamps, &[0, 2, 4], &[236, 243, 249]);
}

/// At a cube corner, each of three faces takes levels from the other two.
/// The CPU reads the levels from before the stamp on each face.
#[test]
#[ignore = "gpu"]
fn gpu_warp_reads_no_level_that_it_wrote() {
    let n = 256;
    let mut cpu = smooth_ground(n);
    let before = levels(&cpu);
    let stamp = Stamp {
        strength: 0.3,
        ..warp(lonlat_to_dir(45.0, 35.264), 0.3, 0.5)
    };
    let difference = run(&mut cpu, &[stamp]).difference;
    let after = levels(&cpu);
    for face in [0, 2, 4] {
        let texels = face * n * n..(face + 1) * n * n;
        let changed = changes(&before[texels.clone()], &after[texels]);
        assert!(changed > 1000, "face {face}: {changed}");
    }
    assert!(
        difference <= WARP_TOLERANCE,
        "the difference is {difference}"
    );
}

/// Asserts that each level outside the limits stayed, and that each other
/// level is still inside them. Some levels must be outside the limits.
fn assert_inside(limits: Limits, before: &[u16], after: &[u16], name: &str) {
    let mut outside = 0;
    for (new, old) in after.iter().zip(before) {
        if (limits.floor..=limits.ceiling).contains(old) {
            assert!(*new >= limits.floor, "{name}: {old} {new}");
            assert!(*new <= limits.ceiling, "{name}: {old} {new}");
        } else {
            assert_eq!(new, old, "{name}");
            outside += 1;
        }
    }
    assert!(outside > 0, "{name}: no level is outside the limits");
}

/// Applies the stamps with the limits to the ground of `ground`, on the GPU
/// and on the CPU. The limits must hold on both, and they must change the
/// result of the CPU.
fn run_with_limits(
    ground: impl Fn() -> Heightmap,
    stamps: &[Stamp],
    limits: Limits,
    name: &str,
) -> Run {
    let mut free = ground();
    for stamp in stamps {
        free.stamp(stamp);
    }
    let limited: Vec<Stamp> = stamps
        .iter()
        .map(|&stamp| Stamp { limits, ..stamp })
        .collect();
    let mut cpu = ground();
    let before = levels(&cpu);
    let run = run(&mut cpu, &limited);
    let after = levels(&cpu);
    assert!(after != levels(&free), "{name}: the limits change nothing");
    assert_inside(limits, &before, &after, name);
    assert_inside(limits, &before, &run.faces.concat(), name);
    run
}

/// Limits inside the range of the levels of `hills`.
const HILL_LIMITS: Limits = Limits {
    floor: 28_000,
    ceiling: 36_000,
};

#[test]
#[ignore = "gpu"]
fn gpu_matches_cpu_with_limits_for_a_stroke() {
    let mut worst = [0; MODES.len()];
    for (m, mode) in MODES.into_iter().enumerate() {
        for (lat, radius, hardness) in [(4.0, 0.07, 0.5), (35.0, 0.12, 0.0)] {
            let count = STAMP_SLOTS as usize / 2;
            let stamps: Vec<Stamp> = (0..count)
                .map(|i| {
                    let lon = 33.0 + 24.0 * i as f64 / count as f64;
                    stamp(lonlat_to_dir(lon, lat), radius, hardness, mode)
                })
                .collect();
            let name = format!("{mode:?} stroke at latitude {lat}");
            let difference = run_with_limits(|| hills(256), &stamps, HILL_LIMITS, &name).difference;
            assert!(
                difference <= tolerance(mode),
                "{name}: the difference is {difference}"
            );
            worst[m] = worst[m].max(difference);
        }
    }
    eprintln!("stroke with limits, largest difference for {MODES:?}: {worst:?}");
}

#[test]
#[ignore = "gpu"]
fn gpu_weather_with_limits_matches_cpu_and_keeps_the_sum() {
    let sum = |levels: &[u16]| -> u64 { levels.iter().map(|&l| u64::from(l)).sum() };
    let before = levels(&hills(256));
    let mut worst = 0;
    for (lat, radius, hardness) in [(4.0, 0.07, 0.5), (35.0, 0.12, 0.0)] {
        let stamps = weather_stroke(lat, radius, hardness);
        let name = format!("weather stroke at latitude {lat}");
        let Run {
            faces, difference, ..
        } = run_with_limits(|| hills(256), &stamps, HILL_LIMITS, &name);
        assert!(
            difference <= WEATHER_TOLERANCE,
            "{name}: the difference is {difference}"
        );
        assert_eq!(sum(&faces.concat()), sum(&before), "{name}");
        worst = worst.max(difference);
    }
    eprintln!("weather stroke with limits, largest difference: {worst}");
}

/// The floor is in the middle of the largest drop of the stamps with no
/// limits, so it stops the texel with that drop.
fn floor_in_the_largest_drop(before: &[u16], after: &[u16]) -> Limits {
    let drops = before.iter().zip(after);
    let (old, new) = drops
        .max_by_key(|&(old, new)| old.saturating_sub(*new))
        .expect("the map has texels");
    assert!(old - new >= 2, "the largest drop is {}", old - new);
    Limits {
        floor: old - (old - new) / 2,
        ..Limits::default()
    }
}

#[test]
#[ignore = "gpu"]
fn gpu_ridge_with_a_ceiling_matches_cpu() {
    let before = levels(&river_land(256));
    let stamps = stroke((31.0, 2.0), (59.0, 5.0), 240, 0.05, Mode::Ridge);
    let mut free = river_land(256);
    for stamp in &stamps {
        free.stamp(stamp);
    }
    // The ceiling is in the middle of the largest rise of the stamps with no
    // limits, so it stops the texel with that rise.
    let rises = before.iter().zip(levels(&free));
    let (old, new) = rises
        .max_by_key(|&(old, new)| new - old)
        .expect("the map has texels");
    assert!(new - old >= 2, "the largest rise is {}", new - old);
    let limits = Limits {
        ceiling: old + (new - old) / 2,
        ..Limits::default()
    };
    let stroke = run_with_limits(|| river_land(256), &stamps, limits, "stroke");
    assert!(
        stroke.difference <= ADD_STROKE_TOLERANCE,
        "{}",
        stroke.difference
    );
    let after = stroke.faces.concat();
    let at_ceiling = after.iter().zip(&before);
    let at_ceiling =
        at_ceiling.filter(|&(new, old)| *old < limits.ceiling && *new == limits.ceiling);
    assert!(at_ceiling.count() > 0);
}

#[test]
#[ignore = "gpu"]
fn gpu_carve_with_limits_matches_cpu() {
    let before = levels(&river_land(256));
    let carved = |stamps: &[Stamp]| {
        let mut free = river_land(256);
        for stamp in stamps {
            free.stamp(stamp);
        }
        floor_in_the_largest_drop(&before, &levels(&free))
    };

    let stamps = [stamp(lonlat_to_dir(45.0, 35.264), 0.3, 0.0, Mode::Carve)];
    let one = run_with_limits(|| river_land(256), &stamps, carved(&stamps), "one stamp");
    assert!(one.difference <= TOLERANCE, "{}", one.difference);

    // Many stamps touch each texel, so the ground at some rivers goes down
    // to the floor.
    let stamps = stroke((31.0, 2.0), (59.0, 5.0), 240, 0.05, Mode::Carve);
    let limits = carved(&stamps);
    let stroke = run_with_limits(|| river_land(256), &stamps, limits, "stroke");
    assert!(
        stroke.difference <= ADD_STROKE_TOLERANCE,
        "{}",
        stroke.difference
    );
    let after = stroke.faces.concat();
    let at_floor = after.iter().zip(&before);
    let at_floor = at_floor.filter(|&(new, old)| *old > limits.floor && *new == limits.floor);
    assert!(at_floor.count() > 20);
    eprintln!(
        "carve with a floor, largest differences: {} {}",
        one.difference, stroke.difference
    );
}

#[test]
#[ignore = "gpu"]
fn gpu_warp_with_limits_matches_cpu() {
    // The limits are on each side of the level at the brush center.
    let around = |lon: f64, lat: f64| {
        let middle = smooth_ground(256).sample(lonlat_to_dir(lon, lat));
        Limits {
            floor: middle - 800,
            ceiling: middle + 800,
        }
    };
    let mut worst = 0;
    for (place, lon, lat) in WARP_PLACES {
        let stamps = [warp(lonlat_to_dir(lon, lat), 0.3, 0.5)];
        let name = format!("warp at the {place}");
        let run = run_with_limits(|| smooth_ground(256), &stamps, around(lon, lat), &name);
        assert!(
            run.difference <= WARP_TOLERANCE,
            "{name}: the difference is {}",
            run.difference
        );
        worst = worst.max(run.difference);
    }
    let stamps = warp_stroke(35.0, 0.12, 0.0);
    let limits = around(45.0, 35.0);
    let stroke = run_with_limits(|| smooth_ground(256), &stamps, limits, "warp stroke");
    assert!(
        stroke.difference <= WARP_STROKE_TOLERANCE,
        "warp stroke: the difference is {}",
        stroke.difference
    );
    eprintln!(
        "warp with limits, largest differences: {worst} {}",
        stroke.difference
    );
}

#[test]
#[ignore = "gpu"]
fn gpu_erode_with_a_floor_matches_cpu() {
    let brushes = [erode_brush(41.0, 3.0, 0.1), erode_brush(49.0, 6.0, 0.1)];
    let erosion = |cpu: &Heightmap| Erosion::global(&CoarseHeights::new(cpu), cpu.face_size());
    let before = levels(&window_land());
    let mut free = window_land();
    let mut free_erosion = erosion(&free);
    for _ in 0..3 {
        free.erode(&free_erosion.step(&brushes, 1.0));
    }
    let free = levels(&free);
    let limits = floor_in_the_largest_drop(&before, &free);

    let mut cpu = window_land();
    let mut erosion = erosion(&cpu);
    erosion.set_limits(limits);
    let (difference, changed) = erode_run(&mut cpu, &mut erosion, &brushes, 3);
    eprintln!("erode with a floor, largest difference: {difference}, {changed:?}");
    assert!(changed[0] > 1000 && changed[2] > 1000, "{changed:?}");
    assert!(difference <= TOLERANCE, "{difference}");
    let after = levels(&cpu);
    assert_inside(limits, &before, &after, "erode");
    let stopped = before.iter().zip(&after).zip(&free);
    let stopped = stopped.filter(|&((old, new), free)| {
        *old > limits.floor && *new == limits.floor && *free < limits.floor
    });
    assert!(stopped.count() > 20);
}

/// A change of the limits ends a group. With one pair of limits for all
/// stamps, the GPU result is far from the CPU result.
#[test]
#[ignore = "gpu"]
fn a_group_has_one_pair_of_limits() {
    let center = lonlat_to_dir(44.0, 34.0);
    let low = Limits {
        ceiling: hills(256).sample(center) + 1000,
        ..Limits::default()
    };
    let free = Limits::default();
    let stamps_of = |limits: [Limits; 6]| -> Vec<Stamp> {
        let stamps = limits.into_iter().enumerate().map(|(i, limits)| Stamp {
            limits,
            ..stamp(
                lonlat_to_dir(44.0 + 0.1 * i as f64, 34.0),
                0.05,
                0.5,
                Mode::Raise,
            )
        });
        stamps.collect()
    };
    let stamped = |limits: [Limits; 6]| {
        let mut cpu = hills(256);
        for stamp in stamps_of(limits) {
            cpu.stamp(&stamp);
        }
        levels(&cpu)
    };
    let mut cpu = hills(256);
    let GroupRun {
        groups, difference, ..
    } = run_groups(&mut cpu, &stamps_of([low, low, free, free, free, low]));
    assert_eq!(groups, [2, 3, 1]);
    assert!(difference <= ADD_STROKE_TOLERANCE, "{difference}");
    let after = levels(&cpu);
    assert!(after != stamped([low; 6]) && after != stamped([free; 6]));
}

/// The levels from 1 up of a pyramid on the GPU, face by face.
fn read_levels(gpu: &Gpu, pyramid: &GpuPyramid) -> Vec<Vec<Vec<u16>>> {
    (1..=pyramid.max_level())
        .map(|k| gpu.read_with(|enc, face| pyramid.read_level(&gpu.device, enc, k, face)))
        .collect()
}

/// The same levels on the CPU.
fn cpu_levels(cpu: &Heightmap) -> Vec<Vec<Vec<u16>>> {
    let pyramid = Pyramid::new(cpu);
    (1..=pyramid.max_level())
        .map(|k| (0..FACES).map(|f| pyramid.face(k, f).to_vec()).collect())
        .collect()
}

/// A map in tiles with the texels of `cpu`, and its pyramid after a full
/// update.
fn tiles_and_pyramid(gpu: &Gpu, cpu: &Heightmap, tile: usize) -> (GpuTiles, GpuPyramid) {
    let n = cpu.face_size();
    let tiles = GpuTiles::with_tile_size(&gpu.device, n as u32, tile, cpu.base());
    for face in 0..FACES {
        let mut data = Vec::new();
        cpu.read_rect(face, full(n), &mut data);
        tiles.upload(&gpu.queue, face as u32, full(n), &data);
    }
    let pyramid = GpuPyramid::new(&gpu.device, n as u32);
    let mut enc = gpu.encoder();
    pyramid.update(&mut enc, &tiles.tiles());
    gpu.submit(enc);
    (tiles, pyramid)
}

#[test]
#[ignore = "gpu"]
fn gpu_levels_match_the_cpu_levels() {
    let gpu = gpu();
    for (n, tile) in [(64, 16), (44, 16), (8, 256)] {
        let cpu = hills(n);
        let (_tiles, pyramid) = tiles_and_pyramid(gpu, &cpu, tile);
        let levels = read_levels(gpu, &pyramid);
        assert!(!levels.is_empty());
        assert!(levels == cpu_levels(&cpu), "face size {n}");
    }
}

#[test]
#[ignore = "gpu"]
fn a_cleared_pyramid_holds_the_base_level() {
    let gpu = gpu();
    let pyramid = GpuPyramid::new(&gpu.device, 32);
    let mut enc = gpu.encoder();
    pyramid.clear(&mut enc, 4321);
    gpu.submit(enc);
    let levels = read_levels(gpu, &pyramid);
    assert_eq!(levels.len(), 3);
    for (k, faces) in levels.iter().enumerate() {
        let m = 32 >> (k + 1);
        assert!(faces.iter().all(|f| *f == vec![4321; m * m]));
    }
}

#[test]
#[ignore = "gpu"]
fn an_update_after_stamps_matches_a_full_build() {
    let gpu = gpu();
    let mut cpu = hills(64);
    let map = gpu.copy_of(&cpu);
    let pyramid = GpuPyramid::new(&gpu.device, 64);
    let mut enc = gpu.encoder();
    pyramid.update(&mut enc, &map.tiles());
    gpu.submit(enc);
    let before = read_levels(gpu, &pyramid);

    // A stroke across the edge of faces 0 and 2, and over the corner of
    // faces 0, 2, and 4, and one stamp inside face 1.
    let stamps: Vec<_> = [(45.0, 5.0), (44.0, 20.0), (45.0, 35.26), (-163.0, -12.0)]
        .iter()
        .map(|&(lon, lat)| stamp(lonlat_to_dir(lon, lat), 0.08, 1.0, Mode::Flatten))
        .collect();
    let old = gpu.read_all(&map);
    gpu.stamp(&map, &mut cpu, &stamps);
    // Mark the smallest rectangle of the changed texels of each face, so a
    // level that misses a texel of it shows.
    let mut marked = 0;
    for (face, (old, new)) in old.iter().zip(&gpu.read_all(&map)).enumerate() {
        let changed: Vec<_> = (0..64 * 64).filter(|&i| old[i] != new[i]).collect();
        if changed.is_empty() {
            continue;
        }
        let xs = changed.iter().map(|i| i % 64);
        let ys = changed.iter().map(|i| i / 64);
        let rect = TexelRect {
            x0: xs.clone().min().unwrap(),
            y0: ys.clone().min().unwrap(),
            x1: xs.max().unwrap() + 1,
            y1: ys.max().unwrap() + 1,
        };
        pyramid.mark(face as u32, rect);
        marked += 1;
    }
    assert!(marked >= 4);
    let mut enc = gpu.encoder();
    pyramid.update(&mut enc, &map.tiles());
    gpu.submit(enc);
    let after = read_levels(gpu, &pyramid);
    assert!(after != before);

    let mut read = Heightmap::new(64, 0);
    for (face, levels) in gpu.read_all(&map).iter().enumerate() {
        read.store_rect(face, full(64), levels);
    }
    assert!(after == cpu_levels(&read));
}

/// A shader that writes `field` and its slope at a list of points, one pixel
/// each.
const FIELD_TEST_WGSL: &str = "
fn band_stop_count() -> i32 { return 0; }
fn band_stop(i: i32) -> f32 { return 0.0; }
fn band_texel_points() -> f32 { return 0.0; }

struct Params {
    n: u32,
    max_level: u32,
}

@group(0) @binding(0) var<uniform> params: Params;
// The direction and the lod of each pixel.
@group(0) @binding(1) var<storage, read> points: array<vec4<f32>>;

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let at = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4<f32>(at * 2.0 - 1.0, 0.0, 1.0);
}

@fragment
fn fs_main(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let p = points[u32(at.x)];
    return vec4<f32>(field(p.xyz, params.n, p.w, params.max_level, true), 1.0);
}
";

fn buffer(gpu: &Gpu, usage: wgpu::BufferUsages, bytes: &[u8]) -> wgpu::Buffer {
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: bytes.len() as u64,
        usage: usage | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    gpu.queue.write_buffer(&buffer, 0, bytes);
    buffer
}

fn fragment_buffer(binding: u32, ty: wgpu::BufferBindingType) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Buffer {
            ty,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

/// The values of `field` in the shader at each point: a direction and a lod.
/// Each value has the slope after it, as `field` gives it.
fn shader_field(
    gpu: &Gpu,
    tiles: &GpuTiles,
    pyramid: &GpuPyramid,
    points: &[[f32; 4]],
) -> Vec<[f32; 3]> {
    let params: Vec<u8> = [pyramid.face_size(), pyramid.max_level()]
        .iter()
        .flat_map(|v| v.to_le_bytes())
        .collect();
    shader_values(gpu, tiles, pyramid, points, FIELD_TEST_WGSL, &params)
}

/// The values that the fragment shader `test` gives at each point, with
/// `params` in its uniform buffer.
fn shader_values(
    gpu: &Gpu,
    tiles: &GpuTiles,
    pyramid: &GpuPyramid,
    points: &[[f32; 4]],
    test: &str,
    params: &[u8],
) -> Vec<[f32; 3]> {
    let device = &gpu.device;
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: None,
        entries: &[
            fragment_buffer(0, wgpu::BufferBindingType::Uniform),
            fragment_buffer(1, wgpu::BufferBindingType::Storage { read_only: true }),
        ],
    });
    let params = buffer(gpu, wgpu::BufferUsages::UNIFORM, params);
    let bytes: Vec<u8> = points
        .iter()
        .flatten()
        .flat_map(|v| v.to_le_bytes())
        .collect();
    let points_buffer = buffer(gpu, wgpu::BufferUsages::STORAGE, &bytes);
    let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: params.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: points_buffer.as_entire_binding(),
            },
        ],
    });
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: None,
        source: wgpu::ShaderSource::Wgsl(format!("{TILES_WGSL}\n{FIELD_WGSL}\n{test}").into()),
    });
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: None,
        bind_group_layouts: &[
            Some(&layout),
            Some(&tiles_layout(device)),
            Some(&pyramid_layout(device)),
        ],
        immediate_size: 0,
    });
    let format = wgpu::TextureFormat::Rgba32Float;
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: None,
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_main"),
            targets: &[Some(format.into())],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    });
    let size = wgpu::Extent3d {
        width: points.len() as u32,
        height: 1,
        depth_or_array_layers: 1,
    };
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let row_bytes =
        (points.len() * 16).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as usize);
    let out = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: row_bytes as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut enc = gpu.encoder();
    let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: None,
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: &view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations::default(),
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    pass.set_pipeline(&pipeline);
    pass.set_bind_group(0, &group, &[]);
    pass.set_bind_group(1, &tiles.tiles(), &[]);
    pass.set_bind_group(2, pyramid.bind_group(), &[]);
    pass.draw(0..3, 0..1);
    drop(pass);
    enc.copy_texture_to_buffer(
        target.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &out,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row_bytes as u32),
                rows_per_image: None,
            },
        },
        size,
    );
    gpu.submit(enc);
    let (sender, receiver) = mpsc::channel();
    out.map_async(wgpu::MapMode::Read, .., move |result| {
        sender.send(result).expect("the test waits");
    });
    gpu.device
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("the device answers");
    receiver
        .recv()
        .expect("the readback runs")
        .expect("the buffer maps");
    let bytes = out.get_mapped_range(..).expect("the buffer is mapped");
    let values = bytes[..points.len() * 16].as_chunks::<16>().0;
    values
        .iter()
        .map(|b| {
            std::array::from_fn(|i| f32::from_le_bytes(b[4 * i..4 * i + 4].try_into().unwrap()))
        })
        .collect()
}

/// Directions at the face middles, on and next to the face edges, at and
/// next to the cube corners, and at other places.
fn test_directions() -> Vec<V3> {
    let unit = |d: V3| {
        let l = dot(d, d).sqrt();
        [d[0] / l, d[1] / l, d[2] / l]
    };
    let mut dirs = Vec::new();
    for axis in 0..3 {
        for sign in [1.0, -1.0] {
            let mut d = [0.0; 3];
            d[axis] = sign;
            dirs.push(d);
        }
        for (a, b) in [(1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)] {
            for t in [0.0, 0.37, -0.81] {
                let mut d = [0.0; 3];
                d[axis] = t;
                d[(axis + 1) % 3] = a;
                d[(axis + 2) % 3] = b;
                dirs.push(unit(d));
                d[(axis + 1) % 3] = a * 1.004;
                dirs.push(unit(d));
            }
        }
    }
    for i in 0..8 {
        let s = |bit: usize| if i & bit == 0 { 1.0 } else { -1.0 };
        dirs.push(unit([s(1), s(2), s(4)]));
        dirs.push(unit([s(1) * 1.01, s(2), s(4) * 0.995]));
    }
    for i in 0..20 {
        let (lon, lat) = (i as f64 * 37.0 - 180.0, (i as f64 * 1.7).sin() * 80.0);
        dirs.push(lonlat_to_dir(lon, lat));
    }
    dirs
}

#[test]
#[ignore = "gpu"]
fn the_shader_field_matches_the_cpu_field() {
    let gpu = gpu();
    let cpu = hills(64);
    let (tiles, pyramid) = tiles_and_pyramid(gpu, &cpu, 16);
    let lods = [-1.0, 0.0, 0.3, 1.0, 1.5, 2.75, 4.0, 7.0];
    let mut points = Vec::new();
    for d in test_directions() {
        for lod in lods {
            points.push([d[0] as f32, d[1] as f32, d[2] as f32, lod]);
        }
    }
    let values = shader_field(gpu, &tiles, &pyramid, &points);
    assert_fields_match(&points, &values, &Pyramid::new(&cpu));
}

#[test]
#[ignore = "gpu"]
fn the_shader_field_matches_the_cpu_field_across_the_tile_edges() {
    // With tiles of 4 texels, most blocks of 4 by 4 texels are in 2 or 4
    // tiles.
    let gpu = gpu();
    let cpu = hills(64);
    let (tiles, pyramid) = tiles_and_pyramid(gpu, &cpu, 4);
    let mut points = Vec::new();
    for d in test_directions() {
        for lod in [0.0, 1.0, 2.0] {
            points.push([d[0] as f32, d[1] as f32, d[2] as f32, lod]);
        }
    }
    let values = shader_field(gpu, &tiles, &pyramid, &points);
    assert_fields_match(&points, &values, &Pyramid::new(&cpu));
}

/// Checks that the shader field and its slope at each point are within 1e-3
/// of the range of the map from the CPU field.
fn assert_fields_match(points: &[[f32; 4]], values: &[[f32; 3]], field: &Pyramid) {
    assert_values_match(points, values, field, |d, lod| {
        field.field_slope(d, lod, BandEdges::NONE)
    });
}

/// Checks that each value and slope from the shader is within 1e-3 of the
/// range of the map from `expected` at the direction and the lod of the
/// point.
fn assert_values_match(
    points: &[[f32; 4]],
    values: &[[f32; 3]],
    field: &Pyramid,
    expected: impl Fn(V3, f64) -> [f64; 3],
) {
    let all: Vec<u16> = (0..FACES).flat_map(|f| field.face(0, f).to_vec()).collect();
    let (low, high) = (all.iter().min().unwrap(), all.iter().max().unwrap());
    let range = f64::from(high - low) / 65535.0;
    for (point, value) in points.iter().zip(values) {
        let d = [point[0], point[1], point[2]].map(f64::from);
        let expected = expected(d, f64::from(point[3]));
        for (value, expected) in value.iter().zip(expected) {
            let difference = (f64::from(*value) - expected).abs();
            assert!(
                difference <= 1e-3 * range,
                "{point:?}: the shader gives {value}, the CPU gives {expected}"
            );
        }
    }
}

/// A fragment shader that gives `shown_field` at each point: a direction and
/// a land lod.
const SHOWN_TEST_WGSL: &str = "
fn band_stop_count() -> i32 { return 0; }
fn band_stop(i: i32) -> f32 { return 0.0; }
fn band_texel_points() -> f32 { return 0.0; }

struct Params {
    n: u32,
    max_level: u32,
    sea_lod: f32,
    sea: f32,
    depth: f32,
    pad0: f32,
    pad1: f32,
    pad2: f32,
}

@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var<storage, read> points: array<vec4<f32>>;

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let at = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4<f32>(at * 2.0 - 1.0, 0.0, 1.0);
}

@fragment
fn fs_main(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let p = points[u32(at.x)];
    let shown = shown_field(
        p.xyz, params.n, p.w, params.sea_lod, params.max_level, params.sea, params.depth, true,
    );
    return vec4<f32>(shown, 1.0);
}
";

#[test]
#[ignore = "gpu"]
fn the_shader_shown_field_matches_the_cpu() {
    let gpu = gpu();
    let cpu = hills(64);
    let (tiles, pyramid) = tiles_and_pyramid(gpu, &cpu, 16);
    let field = Pyramid::new(&cpu);
    // Sea levels at the low, the middle, and the high part of the map.
    let all: Vec<u16> = (0..FACES).flat_map(|f| field.face(0, f).to_vec()).collect();
    let (low, high) = (*all.iter().min().unwrap(), *all.iter().max().unwrap());
    let level = |t: f64| (f64::from(low) + t * f64::from(high - low)) / 65535.0;
    let mut points = Vec::new();
    for d in test_directions() {
        for lod in [0.0, 0.3, 1.0, 2.75] {
            points.push([d[0] as f32, d[1] as f32, d[2] as f32, lod]);
        }
    }
    // The slope in the blend changes by about 6 / depth for each change of
    // the land value, so a blend depth of a part of the range keeps the
    // 32-bit error of the land field small.
    let range = level(1.0) - level(0.0);
    for (sea_lod, depth) in [(3.5, 0.15), (2.0, 0.0), (0.5, 0.3), (4.0, -1.0)] {
        for t in [0.3, 0.5, 0.7] {
            let sea = level(t) as f32;
            let depth = if depth > 0.0 { depth * range } else { depth };
            let params: Vec<u8> = [pyramid.face_size(), pyramid.max_level()]
                .iter()
                .flat_map(|v| v.to_le_bytes())
                .chain(
                    [sea_lod as f32, sea, depth as f32, 0.0, 0.0, 0.0]
                        .iter()
                        .flat_map(|v| v.to_le_bytes()),
                )
                .collect();
            let values = shader_values(gpu, &tiles, &pyramid, &points, SHOWN_TEST_WGSL, &params);
            assert_values_match(&points, &values, &field, |d, lod| {
                field.shown_slope(
                    d,
                    [lod, f64::from(sea_lod as f32)],
                    [f64::from(sea), f64::from(depth as f32)],
                    BandEdges::NONE,
                )
            });
        }
    }
}

/// The stops of the test of the band edges, from 0 to 1.
const EDGE_STOPS: [f64; 4] = [0.2, 0.4, 0.45, 0.7];

#[test]
#[ignore = "gpu"]
fn the_band_edges_of_the_shader_match_the_cpu() {
    let gpu = gpu();
    let n = 64;
    // Steps of flat ground, with cliffs, thin features, and noise.
    let mut cpu = Heightmap::new(n, 0);
    for face in 0..FACES {
        for y in 0..n {
            for x in 0..n {
                let d = cpu.texel_dir(face, x, y);
                let wave = (9.0 * d[0]).sin() + (11.0 * d[1]).sin() + (13.0 * d[2]).sin();
                let step = ((wave + 3.0) / 6.0 * 5.0).floor() / 5.0;
                let spot = if (x * 7 + y * 13 + face) % 53 == 0 {
                    0.35
                } else {
                    0.0
                };
                let level = (step + spot).clamp(0.0, 1.0);
                cpu.set(face, x, y, (level * 65535.0) as u16);
            }
        }
    }
    let (tiles, pyramid) = tiles_and_pyramid(gpu, &cpu, 16);
    let field = Pyramid::new(&cpu);
    let list = EDGE_STOPS.map(|s| format!("{s:?}")).join(", ");
    let shader = FIELD_TEST_WGSL
        .replace("return 0;", "return 4;")
        .replace(
            "return 0.0; }\nfn band_texel_points() -> f32 { return 0.0; }",
            &format!(
                "var s = array<f32, 4>({list}); return s[i]; }}\nfn band_texel_points() -> f32 {{ return 9.0; }}"
            ),
        );
    let stops = EDGE_STOPS.map(|s| f64::from(s as f32));
    let edges = BandEdges {
        stops: &stops,
        texel_points: 9.0,
    };
    let mut dirs = test_directions();
    for i in 0..2000 {
        let t = f64::from(i);
        dirs.push(lonlat_to_dir(
            (t * 137.508) % 360.0 - 180.0,
            (t * 0.731).sin() * 85.0,
        ));
    }
    let params: Vec<u8> = [pyramid.face_size(), pyramid.max_level()]
        .iter()
        .flat_map(|v| v.to_le_bytes())
        .collect();
    let mut changed = 0;
    for lod in [0.0, 0.5, 2.0] {
        let points: Vec<[f32; 4]> = dirs
            .iter()
            .map(|d| [d[0] as f32, d[1] as f32, d[2] as f32, lod])
            .collect();
        let values: Vec<[f32; 3]> = points
            .chunks(1024)
            .flat_map(|part| shader_values(gpu, &tiles, &pyramid, part, &shader, &params))
            .collect();
        for (point, value) in points.iter().zip(&values) {
            let d = [point[0], point[1], point[2]].map(f64::from);
            let want = field.field_slope(d, f64::from(lod), edges)[0];
            let plain = field.field_slope(d, f64::from(lod), BandEdges::NONE)[0];
            changed += usize::from((want - plain).abs() > 1e-3);
            let off = (f64::from(value[0]) - want).abs();
            assert!(off < 2e-3, "{point:?}: {} and {want}, {plain}", value[0]);
        }
    }
    assert!(changed > 300, "{changed}");
}

#[test]
#[ignore = "gpu"]
fn the_shader_field_reads_level_1_from_two_level_tiles() {
    let gpu = gpu();
    let n = 64;
    let cpu = hills(n);
    let field = Pyramid::new(&cpu);
    let tiles = GpuTiles::with_levels(&gpu.device, n as u32, 16, cpu.base(), 2);
    assert_eq!(tiles.levels(), 2);
    for level in 0..2 {
        let m = n >> level;
        for face in 0..FACES {
            let data = field.face(level, face);
            tiles.upload_level(&gpu.queue, level, face as u32, full(m), data);
        }
    }
    // A pyramid of zeros, so a read of level 1 from the pyramid shows.
    let pyramid = GpuPyramid::new(&gpu.device, n as u32);
    let mut enc = gpu.encoder();
    pyramid.clear(&mut enc, 0);
    gpu.submit(enc);
    let mut points = Vec::new();
    for d in test_directions() {
        for lod in [0.0, 0.3, 0.5, 1.0] {
            points.push([d[0] as f32, d[1] as f32, d[2] as f32, lod]);
        }
    }
    let values = shader_field(gpu, &tiles, &pyramid, &points);
    assert_fields_match(&points, &values, &field);

    // A release of a tile of level 1 keeps the same tile of level 0.
    let before = tiles.allocated_tiles();
    tiles.release_tile(&gpu.queue, 1, 0, 0, 0);
    assert_eq!(tiles.allocated_tiles(), before - 1);
    let read = gpu.read_with(|enc, face| tiles.read_rect(&gpu.device, enc, face, full(n)));
    assert_eq!(read[0], field.face(0, 0));
    let last = TexelRect {
        x0: 16,
        y0: 16,
        x1: 32,
        y1: 32,
    };
    assert_eq!(tiles.tile_rect(1, 1, 1), last);
}

/// The largest difference between a GPU level and a CPU level after an ocean
/// ridge stroke. The shader finds the place of a texel on the line with
/// 32-bit numbers, to about 1e-7 radians. On a face of 2048 texels, the
/// hills and the wall faults change the level by up to about 2.5 over that
/// distance, so a level can differ by 3. The hills of an ocean ridge are
/// steeper, so a level of a ridge can differ by 4. The largest difference in
/// the tests of this file is 4, on the large faces.
const RIDGE_TOLERANCE: u16 = 4;

fn ridge_spec(radius: f64) -> Ridge {
    Ridge {
        radius,
        crest: 52000,
        segment: 0.8 * radius,
        offset: 0.4 * radius,
        spread: 12.5 / 6371.0,
        magma: 0.0,
        world_km: 6371.0,
        seed: 7,
        limits: Limits::default(),
        hills: 1.0,
        fit: false,
        scale: 1.0,
        length: 1.0,
        warp: 0.0,
    }
}

/// The settings of a brush of the stroke line: an ocean ridge or a range.
trait LineSpec: Copy {
    type Line;
    type Plan: std::ops::Deref<Target = LinePlan>;
    fn line(self, n: usize) -> Self::Line;
    /// A line on a heightmap with the range `elevation`.
    fn line_in(self, n: usize, _elevation: vale_terrain::Elevation) -> Self::Line {
        self.line(n)
    }
    /// The brush radius of a line, inside its limits.
    fn radius(line: &Self::Line) -> f64;
    fn push(line: &mut Self::Line, dir: V3, flow: f64);
    fn len(line: &Self::Line) -> usize;
    fn plan(line: &Self::Line, from: usize) -> Self::Plan;
    fn margin(line: &Self::Line, p: V3) -> f64;
    fn lay(map: &mut Heightmap, plan: &Self::Plan);
    fn line_of(plan: &mut Self::Plan) -> &mut LinePlan;
    /// Ends the line after its last point, on the ground from before the
    /// stroke.
    fn finish(_line: &mut Self::Line, _map: &Heightmap) {}
    fn pass(
        map: &GpuHeightmap,
        queue: &wgpu::Queue,
        enc: &mut wgpu::CommandEncoder,
        plan: &Self::Plan,
    ) -> bool;
}

impl LineSpec for Ridge {
    type Line = RidgeLine;
    type Plan = RidgePlan;
    fn line(self, n: usize) -> RidgeLine {
        RidgeLine::new(self, n, vale_terrain::Elevation::default())
    }
    fn radius(line: &RidgeLine) -> f64 {
        line.spec().radius
    }
    fn push(line: &mut RidgeLine, dir: V3, flow: f64) {
        line.push(dir, flow);
    }
    fn len(line: &RidgeLine) -> usize {
        line.len()
    }
    fn plan(line: &RidgeLine, from: usize) -> RidgePlan {
        line.plan(from)
    }
    fn margin(line: &RidgeLine, p: V3) -> f64 {
        line.margin(p)
    }
    fn lay(map: &mut Heightmap, plan: &RidgePlan) {
        map.ridge(plan);
    }
    fn line_of(plan: &mut RidgePlan) -> &mut LinePlan {
        &mut plan.line
    }
    fn pass(
        map: &GpuHeightmap,
        queue: &wgpu::Queue,
        enc: &mut wgpu::CommandEncoder,
        plan: &RidgePlan,
    ) -> bool {
        map.ridge(queue, enc, plan)
    }
}

impl LineSpec for RangeSpec {
    type Line = RangeLine;
    type Plan = RangePlan;
    fn line(self, n: usize) -> RangeLine {
        RangeLine::new(self, n)
    }
    fn radius(line: &RangeLine) -> f64 {
        line.spec().radius
    }
    fn push(line: &mut RangeLine, dir: V3, flow: f64) {
        line.push(dir, flow);
    }
    fn len(line: &RangeLine) -> usize {
        line.len()
    }
    fn plan(line: &RangeLine, from: usize) -> RangePlan {
        line.plan(from)
    }
    fn margin(line: &RangeLine, p: V3) -> f64 {
        line.margin(p)
    }
    fn lay(map: &mut Heightmap, plan: &RangePlan) {
        map.range(plan);
    }
    fn line_of(plan: &mut RangePlan) -> &mut LinePlan {
        &mut plan.line
    }
    fn pass(
        map: &GpuHeightmap,
        queue: &wgpu::Queue,
        enc: &mut wgpu::CommandEncoder,
        plan: &RangePlan,
    ) -> bool {
        map.range(queue, enc, plan)
    }
}

impl LineSpec for Hotspot {
    type Line = HotspotLine;
    type Plan = HotspotPlan;
    fn line(self, n: usize) -> HotspotLine {
        HotspotLine::new(self, n)
    }
    fn radius(line: &HotspotLine) -> f64 {
        line.spec().radius
    }
    fn push(line: &mut HotspotLine, dir: V3, flow: f64) {
        line.push(dir, flow);
    }
    fn len(line: &HotspotLine) -> usize {
        line.len()
    }
    fn plan(line: &HotspotLine, from: usize) -> HotspotPlan {
        line.plan(from)
    }
    fn margin(line: &HotspotLine, p: V3) -> f64 {
        line.margin(p)
    }
    fn lay(map: &mut Heightmap, plan: &HotspotPlan) {
        map.hotspot(plan);
    }
    fn line_of(plan: &mut HotspotPlan) -> &mut LinePlan {
        &mut plan.line
    }
    fn finish(line: &mut HotspotLine, map: &Heightmap) {
        line.finish(map);
    }
    fn pass(
        map: &GpuHeightmap,
        queue: &wgpu::Queue,
        enc: &mut wgpu::CommandEncoder,
        plan: &HotspotPlan,
    ) -> bool {
        map.hotspot(queue, enc, plan)
    }
}

impl LineSpec for Trench {
    type Line = TrenchLine;
    type Plan = TrenchPlan;
    fn line(self, n: usize) -> TrenchLine {
        TrenchLine::new(self, n, vale_terrain::Elevation::default())
    }
    fn line_in(self, n: usize, elevation: vale_terrain::Elevation) -> TrenchLine {
        TrenchLine::new(self, n, elevation)
    }
    fn radius(line: &TrenchLine) -> f64 {
        line.spec().radius
    }
    fn push(line: &mut TrenchLine, dir: V3, flow: f64) {
        line.push(dir, flow);
    }
    fn len(line: &TrenchLine) -> usize {
        line.len()
    }
    fn plan(line: &TrenchLine, from: usize) -> TrenchPlan {
        line.plan(from)
    }
    fn margin(line: &TrenchLine, p: V3) -> f64 {
        line.margin(p)
    }
    fn lay(map: &mut Heightmap, plan: &TrenchPlan) {
        map.trench(plan);
    }
    fn line_of(plan: &mut TrenchPlan) -> &mut LinePlan {
        &mut plan.line
    }
    fn pass(
        map: &GpuHeightmap,
        queue: &wgpu::Queue,
        enc: &mut wgpu::CommandEncoder,
        plan: &TrenchPlan,
    ) -> bool {
        map.trench(queue, enc, plan)
    }
}

/// The points of a stroke through places, each in degrees of longitude and
/// latitude, with a flow for each one. The points are as far apart as the
/// points of the app.
fn ridge_points<S: LineSpec>(spec: S, n: usize, places: &[(f64, f64)]) -> Vec<(V3, f64)> {
    let spacing = LINE_SPACING * S::radius(&spec.line(n));
    let mut dirs = vec![lonlat_to_dir(places[0].0, places[0].1)];
    for w in places.windows(2) {
        let (a, b) = (lonlat_to_dir(w[0].0, w[0].1), lonlat_to_dir(w[1].0, w[1].1));
        let steps = (angle(a, b) / spacing).ceil() as usize;
        let tangent = cross(normalize(cross(a, b)), a);
        dirs.extend((1..=steps).map(|i| {
            let (sin, cos) = (angle(a, b) * i as f64 / steps as f64).sin_cos();
            add(scale(a, cos), scale(tangent, sin))
        }));
    }
    let flow = |i: usize| 0.7 + 0.3 * (i as f64 * 0.3).sin();
    dirs.into_iter()
        .enumerate()
        .map(|(i, dir)| (dir, flow(i)))
        .collect()
}

fn ridge_line<S: LineSpec>(spec: S, n: usize, places: &[(f64, f64)]) -> S::Line {
    ridge_line_in(spec, n, places, vale_terrain::Elevation::default())
}

/// The line of `ridge_line` on a heightmap with the range `elevation`.
fn ridge_line_in<S: LineSpec>(
    spec: S,
    n: usize,
    places: &[(f64, f64)],
    elevation: vale_terrain::Elevation,
) -> S::Line {
    let mut line = spec.line_in(n, elevation);
    for (dir, flow) in ridge_points(spec, n, places) {
        S::push(&mut line, dir, flow);
    }
    line
}

impl Gpu {
    /// Adds the ridge or the range of a plan to the GPU heightmap, as the
    /// app does: the ground from before the stroke goes to each rectangle
    /// of the plan, then the pass runs. `start` holds that ground.
    fn ridge<S: LineSpec>(&self, map: &GpuHeightmap, start: &Heightmap, plan: &S::Plan) {
        for (face, rect) in plan.rects.iter().enumerate() {
            let Some(rect) = *rect else { continue };
            let mut data = Vec::new();
            start.read_rect(face, rect, &mut data);
            map.upload(&self.queue, face as u32, rect, &data);
        }
        let mut enc = self.encoder();
        assert!(S::pass(map, &self.queue, &mut enc, plan));
        self.submit(enc);
        map.begin_batch();
    }
}

/// The result of one ridge stroke on the GPU and on the CPU.
struct RidgeRun {
    /// The largest difference between a GPU texel and a CPU texel.
    difference: u16,
    /// The number of texels that the stroke changed on the CPU, for each
    /// face.
    changed: [usize; FACES],
    /// The number of texels that are not in the difference.
    skipped: usize,
    /// The number of plans of the full line.
    plans: usize,
    /// The CPU texels of each face.
    levels: Vec<Vec<u16>>,
}

/// Lays a stroke on `start` on the CPU and on the GPU, with the plans of the
/// full line. With `in_steps`, the GPU gets one plan for each point of the
/// line in place of them. With `skip_ties`, a texel with two parts of the
/// line at the same distance, to within 0.05 of a texel step, is not in the
/// difference. The CPU and the GPU can give such a texel to different parts.
fn ridge_run<S: LineSpec>(
    start: &Heightmap,
    spec: S,
    places: &[(f64, f64)],
    in_steps: bool,
    skip_ties: bool,
) -> RidgeRun {
    let gpu = gpu();
    let n = start.face_size();
    let mut line = ridge_line_in(spec, n, places, start.elevation());
    S::finish(&mut line, start);
    let mut plans = vec![S::plan(&line, 0)];
    while plans[plans.len() - 1].end < S::len(&line) {
        plans.push(S::plan(&line, plans[plans.len() - 1].end));
    }
    assert!(
        plans
            .iter()
            .all(|plan| plan.segments.len() <= LINE_SEGMENTS)
    );
    let mut cpu = Heightmap::new(n, start.base());
    cpu.bands = start.bands.clone();
    for (face, rect) in start.allocated_rects() {
        let mut data = Vec::new();
        start.read_rect(face, rect, &mut data);
        cpu.store_rect(face, rect, &data);
    }
    cpu.begin_stroke();
    for plan in &plans {
        S::lay(&mut cpu, plan);
    }
    cpu.end_stroke();

    let map = gpu.copy_of(start);
    map.begin_stroke(&gpu.queue);
    if in_steps {
        let mut grown = spec.line_in(n, start.elevation());
        for (dir, flow) in ridge_points(spec, n, places) {
            let from = S::len(&grown);
            S::push(&mut grown, dir, flow);
            gpu.ridge::<S>(&map, start, &S::plan(&grown, from));
        }
        assert_eq!(S::len(&grown), S::len(&line));
    } else {
        for plan in &plans {
            gpu.ridge::<S>(&map, start, plan);
        }
    }
    let faces = gpu.read_all(&map);

    let step = std::f64::consts::FRAC_PI_2 / n as f64;
    let mut run = RidgeRun {
        difference: 0,
        changed: [0; FACES],
        skipped: 0,
        plans: plans.len(),
        levels: Vec::new(),
    };
    for (face, levels) in faces.iter().enumerate() {
        let (mut expected, mut before) = (Vec::new(), Vec::new());
        cpu.read_rect(face, full(n), &mut expected);
        start.read_rect(face, full(n), &mut before);
        for (i, (a, b)) in levels.iter().zip(&expected).enumerate() {
            run.changed[face] += usize::from(*b != before[i]);
            if a == b {
                continue;
            }
            if skip_ties && S::margin(&line, cpu.texel_dir(face, i % n, i / n)) < 0.05 * step {
                run.skipped += 1;
                continue;
            }
            run.difference = run.difference.max(a.abs_diff(*b));
        }
        run.levels.push(expected);
    }
    run
}

/// The plans of the full line of a stroke through `places` on `start`.
fn line_plans<S: LineSpec>(start: &Heightmap, spec: S, places: &[(f64, f64)]) -> Vec<S::Plan> {
    let mut line = ridge_line_in(spec, start.face_size(), places, start.elevation());
    S::finish(&mut line, start);
    let mut plans = vec![S::plan(&line, 0)];
    while plans[plans.len() - 1].end < S::len(&line) {
        plans.push(S::plan(&line, plans[plans.len() - 1].end));
    }
    plans
}

/// Each plan whole, or in the parts of `LinePlan::pieces` with `texels`
/// texels at most, as the app sends them.
fn line_parts<S: LineSpec>(plans: &[S::Plan], texels: Option<usize>) -> Vec<S::Plan>
where
    S::Plan: Clone,
{
    let Some(texels) = texels else {
        return plans.to_vec();
    };
    let parts = plans.iter().flat_map(|plan| {
        plan.pieces(texels, true).into_iter().map(move |piece| {
            let mut part = plan.clone();
            *S::line_of(&mut part) = piece;
            part
        })
    });
    parts.collect()
}

/// The number of texels in the rectangles of the plans.
fn plan_texels<S: LineSpec>(plans: &[S::Plan]) -> usize {
    let rects = plans.iter().flat_map(|plan| plan.rects.iter().flatten());
    rects.map(|r| (r.x1 - r.x0) * (r.y1 - r.y0)).sum()
}

/// The parts of the plans of a stroke give the same levels as the whole
/// plans, on the GPU and on the CPU. Returns the GPU texels.
fn assert_pieces_match<S: LineSpec>(
    name: &str,
    start: &Heightmap,
    spec: S,
    places: &[(f64, f64)],
) -> Vec<Vec<u16>>
where
    S::Plan: Clone,
{
    let gpu = gpu();
    let plans = line_plans(start, spec, places);
    let mut results = Vec::new();
    for texels in [None, Some(1 << 14)] {
        let parts = line_parts::<S>(&plans, texels);
        let map = gpu.copy_of(start);
        map.begin_stroke(&gpu.queue);
        for part in &parts {
            gpu.ridge::<S>(&map, start, part);
        }
        let mut cpu = gpu.read_all(&map);
        let mut map = Heightmap::new(start.face_size(), start.base());
        map.bands = start.bands.clone();
        for (face, rect) in start.allocated_rects() {
            let mut data = Vec::new();
            start.read_rect(face, rect, &mut data);
            map.store_rect(face, rect, &data);
        }
        map.begin_stroke();
        for part in &parts {
            S::lay(&mut map, part);
        }
        map.end_stroke();
        for (face, levels) in cpu.iter_mut().enumerate() {
            let mut expected = Vec::new();
            map.read_rect(face, full(start.face_size()), &mut expected);
            levels.extend(expected);
        }
        eprintln!(
            "{name}: {} parts, {} texels",
            parts.len(),
            plan_texels::<S>(&parts)
        );
        results.push((cpu, plan_texels::<S>(&parts)));
    }
    let (whole, parts) = (&results[0], &results[1]);
    assert!(parts.1 < whole.1, "{name}: {} texels", parts.1);
    let mut before = Vec::new();
    start.read_rect(0, full(start.face_size()), &mut before);
    let changed = whole.0[0].iter().zip(&before).filter(|(a, b)| a != b);
    assert!(changed.count() > 200, "{name}");
    for (face, (a, b)) in whole.0.iter().zip(&parts.0).enumerate() {
        let differ = a.iter().zip(b).filter(|(a, b)| a != b).count();
        assert_eq!(differ, 0, "{name}: face {face}");
    }
    let n = start.face_size() * start.face_size();
    whole.0.iter().map(|levels| levels[..n].to_vec()).collect()
}

/// The GPU gets the parts of each plan of a line brush, and they give the
/// levels of the whole plans.
#[test]
#[ignore = "gpu"]
fn gpu_line_pieces_match_whole_plans() {
    let start = smooth_ground(512);
    let cross = [(-10.0, -5.0), (8.0, 5.0), (8.0, -5.0), (-10.0, 5.0)];
    assert_pieces_match("ridge, S-bend", &start, ridge_spec(0.05), &RIDGE_BEND);
    assert_pieces_match("ridge, crossing", &start, ridge_spec(0.1), &cross);
    assert_pieces_match("range", &start, range_spec(0.05), &RIDGE_BEND);
    let trench = Trench {
        arc: true,
        back_arc: true,
        ..trench_spec(0.06, TrenchSide::Left, TrenchMargin::Eroding)
    };
    assert_pieces_match("trench", &sea_ground(512), trench, &RIDGE_BEND);
    let places = [(20.0, -10.0), (40.0, 2.0), (56.0, 8.0)];
    assert_pieces_match("hotspot", &deep_floor(512), hotspot_spec(), &places);
}

/// Times the GPU passes of a long ocean ridge on a face of 8,192 texels:
/// the whole plans, then the parts that the app sends. Each plan or part
/// goes in one submit. The first time has a wait for the GPU after each
/// submit, and the second time has one wait at the end.
#[test]
#[ignore = "gpu"]
fn manual_ridge_time_on_a_large_face() {
    let gpu = gpu();
    let n = 8192;
    let start = Heightmap::new(n, 12000);
    let places = [(-50.0, -10.0), (-10.0, 15.0), (30.0, -5.0), (60.0, 10.0)];
    for radius in [0.05, 0.1] {
        let plans = line_plans(&start, ridge_spec(radius), &places);
        for texels in [None, Some(1 << 20)] {
            let parts = line_parts::<Ridge>(&plans, texels);
            let wait = || {
                gpu.device
                    .poll(wgpu::PollType::wait_indefinitely())
                    .expect("the device answers");
            };
            let mut times = Vec::new();
            let mut slowest = std::time::Duration::ZERO;
            for each in [true, false] {
                let map = gpu.copy_of(&start);
                map.begin_stroke(&gpu.queue);
                wait();
                let time = std::time::Instant::now();
                for part in &parts {
                    let one = std::time::Instant::now();
                    gpu.ridge::<Ridge>(&map, &start, part);
                    if each {
                        wait();
                        slowest = slowest.max(one.elapsed());
                    }
                }
                wait();
                times.push(time.elapsed().as_secs_f64());
            }
            eprintln!(
                "radius {radius}, {}: {} submits, {} texels, {:.2} s, {:.2} s with one wait, \
                 slowest submit {:.0} ms",
                if texels.is_some() { "parts" } else { "whole" },
                parts.len(),
                plan_texels::<Ridge>(&parts),
                times[0],
                times[1],
                slowest.as_secs_f64() * 1000.0
            );
        }
    }
}

/// The GPU time of the ridge shader on the parts of one stroke: the best
/// of five runs, with one wait at the end of each. A hash of the heights
/// shows whether a change of the shader changes them.
#[test]
#[ignore = "gpu"]
fn manual_ridge_shader_time() {
    let gpu = gpu();
    let n = 8192;
    let start = Heightmap::new(n, 12000);
    let places = [(-50.0, -10.0), (-10.0, 15.0), (30.0, -5.0), (60.0, 10.0)];
    let wait = || {
        gpu.device
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("the device answers");
    };
    for radius in [0.05, 0.1] {
        let plans = line_plans(&start, ridge_spec(radius), &places);
        let parts = line_parts::<Ridge>(&plans, Some(1 << 20));
        let mut best = f64::INFINITY;
        let mut hash = 0u64;
        for _ in 0..5 {
            let map = gpu.copy_of(&start);
            map.begin_stroke(&gpu.queue);
            wait();
            let time = std::time::Instant::now();
            for part in &parts {
                gpu.ridge::<Ridge>(&map, &start, part);
            }
            wait();
            best = best.min(time.elapsed().as_secs_f64());
            hash = gpu
                .read_all(&map)
                .iter()
                .flatten()
                .fold(0xcbf2_9ce4_8422_2325, |h, &v| {
                    (h ^ u64::from(v)).wrapping_mul(0x100_0000_01b3)
                });
        }
        eprintln!(
            "radius {radius}: {} texels, best {best:.3} s, heights {hash:016x}",
            plan_texels::<Ridge>(&parts)
        );
    }
}

fn assert_ridge(name: &str, run: &RidgeRun, faces: &[usize]) -> u16 {
    assert_ridge_within(name, run, faces, RIDGE_TOLERANCE)
}

/// `assert_ridge` with a tolerance in levels.
fn assert_ridge_within(name: &str, run: &RidgeRun, faces: &[usize], tolerance: u16) -> u16 {
    eprintln!(
        "ridge, {name}: largest difference {}, changed {:?}, skipped {}",
        run.difference, run.changed, run.skipped
    );
    for &face in faces {
        assert!(run.changed[face] > 200, "{name}: {:?}", run.changed);
    }
    assert!(
        run.difference <= tolerance,
        "{name}: the difference is {}",
        run.difference
    );
    run.difference
}

#[test]
#[ignore = "gpu"]
fn gpu_ridge_matches_cpu_for_a_straight_stroke() {
    let start = smooth_ground(256);
    for radius in [0.03, 0.1, 0.2] {
        for magma in [-0.1, 0.0, 0.1] {
            let spec = Ridge {
                magma,
                ..ridge_spec(radius)
            };
            let run = ridge_run(
                &start,
                spec,
                &[(-12.0, 5.0), (-12.0 + 250.0 * radius, -3.0)],
                false,
                false,
            );
            let name = format!("straight, radius {radius}, magma {magma}");
            assert_ridge(&name, &run, &[0]);
            assert_eq!(run.skipped, 0);
        }
    }
}

/// A stroke through places in degrees of longitude and latitude, with
/// points `spacing` radians apart.
fn guide_points(places: &[(f64, f64)], spacing: f64) -> Vec<V3> {
    let mut dirs = vec![lonlat_to_dir(places[0].0, places[0].1)];
    for w in places.windows(2) {
        let (a, b) = (lonlat_to_dir(w[0].0, w[0].1), lonlat_to_dir(w[1].0, w[1].1));
        let steps = (angle(a, b) / spacing).ceil() as usize;
        let tangent = cross(normalize(cross(a, b)), a);
        dirs.extend((1..=steps).map(|i| {
            let (sin, cos) = (angle(a, b) * i as f64 / steps as f64).sin_cos();
            add(scale(a, cos), scale(tangent, sin))
        }));
    }
    dirs
}

#[test]
#[ignore = "gpu"]
fn gpu_ridge_with_drawn_fracture_zones_matches_cpu() {
    let gpu = gpu();
    let start = smooth_ground(256);
    let n = start.face_size();
    let spec = ridge_spec(0.1);
    let mut line = ridge_line(spec, n, &[(-14.0, 1.0), (14.0, -1.0)]);
    let spacing = 0.005;
    for places in [
        [(-9.0, -7.0), (-5.0, 7.0)],
        [(1.0, -7.0), (-1.0, 7.0)],
        [(4.0, -0.3), (8.0, 7.0)],
    ] {
        assert!(line.add_guide(&guide_points(&places, spacing)));
    }
    let mut plans = vec![line.plan(0)];
    while plans[plans.len() - 1].end < line.len() {
        plans.push(line.plan(plans[plans.len() - 1].end));
    }
    let mut cpu = Heightmap::new(n, start.base());
    cpu.bands = start.bands.clone();
    for (face, rect) in start.allocated_rects() {
        let mut data = Vec::new();
        start.read_rect(face, rect, &mut data);
        cpu.store_rect(face, rect, &data);
    }
    cpu.begin_stroke();
    for plan in &plans {
        cpu.ridge(plan);
    }
    cpu.end_stroke();
    let map = gpu.copy_of(&start);
    for plan in &plans {
        gpu.ridge::<Ridge>(&map, &start, plan);
    }
    let faces = gpu.read_all(&map);
    let (mut worst, mut changed) = (0, 0);
    let (mut expected, mut before) = (Vec::new(), Vec::new());
    cpu.read_rect(0, full(n), &mut expected);
    start.read_rect(0, full(n), &mut before);
    for (i, (a, b)) in faces[0].iter().zip(&expected).enumerate() {
        changed += usize::from(*b != before[i]);
        worst = worst.max(a.abs_diff(*b));
    }
    eprintln!("ridge with drawn fracture zones: largest difference {worst}, changed {changed}");
    assert!(changed > 2000, "{changed}");
    assert!(worst <= 2, "{worst}");
}

/// The places of an S-bend from face 0 to face 2. The faces meet at
/// longitude 45.
const RIDGE_BEND: [(f64, f64); 5] = [
    (33.0, -6.0),
    (39.0, 3.0),
    (45.0, 1.0),
    (51.0, -1.0),
    (57.0, 8.0),
];

#[test]
#[ignore = "gpu"]
fn gpu_ridge_matches_cpu_across_a_face_edge() {
    let start = smooth_ground(256);
    let run = ridge_run(&start, ridge_spec(0.1), &RIDGE_BEND, false, false);
    assert_ridge("S-bend across a face edge", &run, &[0, 2]);
}

#[test]
#[ignore = "gpu"]
fn gpu_ridge_matches_cpu_at_a_cube_corner() {
    let start = smooth_ground(256);
    // Faces 0, 2, and 4 meet at longitude 45 and latitude 35.264.
    let places = [(36.0, 28.0), (45.0, 35.264), (50.0, 44.0)];
    let run = ridge_run(&start, ridge_spec(0.1), &places, false, false);
    assert_ridge("cube corner", &run, &[0, 2, 4]);
}

/// On a large face, the place of a texel needs most of the digits of a
/// 32-bit number. The line is long, so the distance along it is large, and
/// it goes in more than one plan.
/// The hills at 4 times their real size.
#[test]
#[ignore = "gpu"]
fn gpu_ridge_with_a_scale_matches_cpu() {
    let start = smooth_ground(1024);
    let spec = Ridge {
        scale: 4.0,
        spread: 55.0 / 6371.0,
        ..ridge_spec(0.05)
    };
    let run = ridge_run(&start, spec, &[(-8.0, -4.0), (8.0, 4.0)], false, false);
    assert_ridge("scale 4", &run, &[0]);
}

/// Short hills with a warp, at twice their real size.
#[test]
#[ignore = "gpu"]
fn gpu_ridge_with_a_length_and_a_warp_matches_cpu() {
    let start = smooth_ground(1024);
    let spec = Ridge {
        scale: 2.0,
        length: 0.6,
        warp: 1.5,
        spread: 20.0 / 6371.0,
        ..ridge_spec(0.05)
    };
    let run = ridge_run(&start, spec, &[(-8.0, -4.0), (8.0, 4.0)], false, false);
    assert_ridge("length 0.6, warp 1.5", &run, &[0]);
}

/// The hills grow to the texel size of a map of 2048 texels on an Earth.
#[test]
#[ignore = "gpu"]
fn gpu_ridge_with_fit_matches_cpu_on_a_large_face() {
    let start = smooth_ground(2048);
    let places = [(-10.0, -6.0), (10.0, 6.0)];
    let spec = Ridge {
        fit: true,
        scale: 1.0,
        spread: 55.0 / 6371.0,
        ..ridge_spec(0.03)
    };
    let run = ridge_run(&start, spec, &places, false, false);
    assert_ridge("large face with fit", &run, &[0]);
}

#[test]
#[ignore = "gpu"]
fn gpu_ridge_matches_cpu_on_a_large_face() {
    let start = smooth_ground(2048);
    let places = [
        (-40.0, -20.0),
        (-10.0, 12.0),
        (20.0, -10.0),
        (44.0, 24.0),
        (60.0, 20.0),
    ];
    let run = ridge_run(&start, ridge_spec(0.02), &places, false, false);
    assert_ridge("large face", &run, &[0, 2]);
    assert!(run.plans > 3, "{}", run.plans);
    assert!(
        run.changed.iter().sum::<usize>() > 100000,
        "{:?}",
        run.changed
    );
}

#[test]
#[ignore = "gpu"]
fn gpu_ridge_with_limits_matches_cpu() {
    let start = Heightmap::new(256, 30000);
    // With this seed, the line has a deep trough.
    let strong = Ridge {
        seed: 6,
        ..ridge_spec(0.1)
    };
    let free = ridge_run(&start, strong, &RIDGE_BEND, false, false);
    let lowest = free.levels.iter().flatten().min().copied().unwrap();
    assert!(lowest < 29700, "a trough lowers the ground: {lowest}");
    let limits = Limits {
        floor: 29800,
        ceiling: 40000,
    };
    let spec = Ridge { limits, ..strong };
    let run = ridge_run(&start, spec, &RIDGE_BEND, false, false);
    assert_ridge("floor and ceiling", &run, &[0, 2]);
    let levels = run.levels.iter().flatten();
    let (low, high) = levels.fold((u16::MAX, 0), |(low, high), l| (low.min(*l), high.max(*l)));
    assert_eq!((low, high), (29800, 40000));
}

/// A radius of 260 texels gives the fabric its three octaves, and the line
/// has more than 10 cracks.
#[test]
#[ignore = "gpu"]
fn gpu_ridge_matches_cpu_for_a_wide_ridge_on_a_large_face() {
    let start = smooth_ground(2048);
    let spec = Ridge {
        segment: 0.08,
        offset: 0.05,
        ..ridge_spec(0.2)
    };
    let places = [(-20.0, -14.0), (20.0, 6.0), (62.0, -8.0)];
    let run = ridge_run(&start, spec, &places, false, false);
    assert_ridge("wide ridge on a large face", &run, &[0, 2]);
    assert!(
        run.changed.iter().sum::<usize>() > 400000,
        "{:?}",
        run.changed
    );
}

#[test]
#[ignore = "gpu"]
fn gpu_ridge_matches_cpu_for_a_stroke_that_crosses_its_line() {
    let start = smooth_ground(256);
    let places = [(-10.0, -5.0), (8.0, 5.0), (8.0, -5.0), (-10.0, 5.0)];
    let run = ridge_run(&start, ridge_spec(0.1), &places, false, true);
    assert_ridge("stroke that crosses its line", &run, &[0]);
    assert!(run.skipped < run.changed[0] / 20, "{}", run.skipped);
}

#[test]
#[ignore = "gpu"]
fn gpu_ridge_in_steps_matches_one_plan_on_the_cpu() {
    let start = smooth_ground(256);
    let run = ridge_run(&start, ridge_spec(0.1), &RIDGE_BEND, true, false);
    assert_ridge("S-bend in steps", &run, &[0, 2]);
}

const MARGIN_TOLERANCE: u16 = 2;

fn margin_spec() -> Margin {
    Margin {
        shelf_m: -130.0,
        world_km: 6371.0,
        seed: 7,
        limits: Limits::default(),
    }
}

/// Land in the west and a deep floor in the east, with a coast along the
/// meridian at longitude `lon` that bends, and hills on both.
fn coast_ground(n: usize, lon: f64) -> Heightmap {
    ground(n, |d| {
        let (east, lat) = (d[1].atan2(d[0]).to_degrees(), d[2].asin().to_degrees());
        let bend = 3.0 * (lat / 9.0).sin();
        let hills = 150.0 * (9.0 * d[0] + 1.0).sin() * (7.0 * d[2]).cos();
        let land = if east < lon + bend { 200.0 } else { -4500.0 };
        vale_terrain::Elevation::default().level(land + hills)
    })
}

/// The largest difference between the GPU and the CPU after a margin stroke
/// with stamps at `centers`, the number of changed texels on each face, and
/// the number of batches.
fn margin_run(start: &Heightmap, spec: Margin, centers: &[V3], radius: f64) -> SeamountRun {
    let gpu = gpu();
    let n = start.face_size();
    let mut cpu = Heightmap::new(n, start.base());
    cpu.bands = start.bands.clone();
    for (face, rect) in start.allocated_rects() {
        let mut data = Vec::new();
        start.read_rect(face, rect, &mut data);
        cpu.store_rect(face, rect, &data);
    }
    let map = gpu.copy_of(start);
    let mut stroke = MarginStroke::new(spec, n);
    map.begin_stroke(&gpu.queue);
    cpu.begin_stroke();
    let mut enc = gpu.encoder();
    let mut batches = 1;
    for &center in centers {
        let plan = stroke.stamp(&cpu, center, radius, 0.5, 0.8);
        cpu.margin(&plan);
        if !map.margin(&gpu.queue, &mut enc, &plan) {
            gpu.submit(std::mem::replace(&mut enc, gpu.encoder()));
            map.begin_batch();
            batches += 1;
            assert!(map.margin(&gpu.queue, &mut enc, &plan));
        }
    }
    gpu.submit(enc);
    map.begin_batch();
    cpu.end_stroke();
    let faces = gpu.read_all(&map);
    let mut changed = [0; FACES];
    for (face, count) in changed.iter_mut().enumerate() {
        let (mut after, mut before) = (Vec::new(), Vec::new());
        cpu.read_rect(face, full(n), &mut after);
        start.read_rect(face, full(n), &mut before);
        *count = after.iter().zip(&before).filter(|(a, b)| a != b).count();
    }
    SeamountRun {
        difference: max_difference(&cpu, &faces),
        changed,
        batches,
    }
}

fn assert_margin(name: &str, run: &SeamountRun, faces: &[usize]) {
    eprintln!(
        "margin, {name}: largest difference {}, changed {:?}, batches {}",
        run.difference, run.changed, run.batches
    );
    for &face in faces {
        assert!(run.changed[face] > 200, "{name}: {:?}", run.changed);
    }
    assert!(
        run.difference <= MARGIN_TOLERANCE,
        "{name}: the difference is {}",
        run.difference
    );
}

#[test]
#[ignore = "gpu"]
fn gpu_margin_matches_cpu_for_a_stroke() {
    for n in [256, 2048] {
        let start = coast_ground(n, -10.0);
        let centers = seamount_line((-7.0, -20.0), (-7.0, 20.0), 40);
        let run = margin_run(&start, margin_spec(), &centers, 0.05);
        assert_margin(&format!("stroke on faces of {n}"), &run, &[0]);
    }
}

#[test]
#[ignore = "gpu"]
fn gpu_margin_matches_cpu_across_a_face_edge() {
    let start = coast_ground(512, 40.0);
    let centers = seamount_line((43.0, -10.0), (49.0, 10.0), 30);
    let run = margin_run(&start, margin_spec(), &centers, 0.05);
    assert_margin("across a face edge", &run, &[0, 2]);
}

/// Ground at 0 m is sea, so the margin changes it on the GPU as on the CPU.
#[test]
#[ignore = "gpu"]
fn gpu_margin_matches_cpu_at_0_m() {
    let e = vale_terrain::Elevation::default();
    let start = ground(256, |d| {
        let (east, lat) = (d[1].atan2(d[0]).to_degrees(), d[2].asin().to_degrees());
        let bend = 3.0 * (lat / 9.0).sin();
        let m = match east - (-10.0 + bend) {
            x if x < 0.0 => 200.0,
            x if x < 4.0 => 0.0,
            _ => -4500.0,
        };
        e.level(m)
    });
    let centers = seamount_line((-7.0, -20.0), (-7.0, 20.0), 40);
    let run = margin_run(&start, margin_spec(), &centers, 0.05);
    assert_margin("ground at 0 m", &run, &[0]);
}

/// A long stroke reads more than one distance field, and a batch holds the
/// passes of one field.
#[test]
#[ignore = "gpu"]
fn gpu_margin_matches_cpu_with_more_than_one_field() {
    let start = coast_ground(512, -10.0);
    let centers = seamount_line((-7.0, -40.0), (-7.0, 40.0), 60);
    let run = margin_run(&start, margin_spec(), &centers, 0.03);
    assert_margin("more than one field", &run, &[0]);
    assert!(run.batches > 1, "{}", run.batches);
}

fn range_spec(radius: f64) -> RangeSpec {
    RangeSpec {
        radius,
        height: 20000.0,
        spacing: 0.3 * radius,
        uniformity: 0.0,
        seed: 7,
        limits: Limits::default(),
    }
}

#[test]
#[ignore = "gpu"]
fn gpu_range_matches_cpu_for_a_straight_stroke() {
    let start = smooth_ground(256);
    for radius in [0.05, 0.1, 0.2] {
        let places = [(-12.0, 5.0), (-12.0 + 250.0 * radius, -3.0)];
        let run = ridge_run(&start, range_spec(radius), &places, false, false);
        assert_ridge(&format!("range, straight, radius {radius}"), &run, &[0]);
        assert_eq!(run.skipped, 0);
    }
}

#[test]
#[ignore = "gpu"]
fn gpu_range_matches_cpu_across_a_face_edge() {
    let start = smooth_ground(256);
    let run = ridge_run(&start, range_spec(0.1), &RIDGE_BEND, false, false);
    assert_ridge("range, S-bend across a face edge", &run, &[0, 2]);
}

#[test]
#[ignore = "gpu"]
fn gpu_range_matches_cpu_at_a_cube_corner() {
    let start = smooth_ground(256);
    // Faces 0, 2, and 4 meet at longitude 45 and latitude 35.264.
    let places = [(36.0, 28.0), (45.0, 35.264), (50.0, 44.0)];
    let run = ridge_run(&start, range_spec(0.1), &places, false, false);
    assert_ridge("range, cube corner", &run, &[0, 2, 4]);
}

/// The distance along a long line is large, so the place of a texel needs
/// most of the digits of a 32-bit number.
#[test]
#[ignore = "gpu"]
fn gpu_range_matches_cpu_on_a_large_face() {
    let start = smooth_ground(2048);
    let places = [
        (-40.0, -20.0),
        (-10.0, 12.0),
        (20.0, -10.0),
        (44.0, 24.0),
        (60.0, 20.0),
    ];
    let run = ridge_run(&start, range_spec(0.03), &places, false, false);
    assert_ridge("range, large face", &run, &[0, 2]);
    assert!(run.plans > 3, "{}", run.plans);
}

#[test]
#[ignore = "gpu"]
fn gpu_range_matches_cpu_for_each_uniformity() {
    let start = Heightmap::new(256, 30000);
    for uniformity in [0.5, 1.0] {
        let spec = RangeSpec {
            uniformity,
            ..range_spec(0.1)
        };
        let run = ridge_run(&start, spec, &RIDGE_BEND, false, false);
        assert_ridge(&format!("range, uniformity {uniformity}"), &run, &[0, 2]);
    }
}

#[test]
#[ignore = "gpu"]
fn gpu_range_with_limits_matches_cpu() {
    let start = Heightmap::new(256, 30000);
    let limits = Limits {
        floor: 29800,
        ceiling: 40000,
    };
    let spec = RangeSpec {
        limits,
        ..range_spec(0.1)
    };
    let run = ridge_run(&start, spec, &RIDGE_BEND, false, false);
    assert_ridge("range, floor and ceiling", &run, &[0, 2]);
    let levels = run.levels.iter().flatten();
    let (low, high) = levels.fold((u16::MAX, 0), |(low, high), l| (low.min(*l), high.max(*l)));
    assert_eq!((low, high), (30000, 40000));
}

#[test]
#[ignore = "gpu"]
fn gpu_range_in_steps_matches_one_plan_on_the_cpu() {
    let start = smooth_ground(256);
    let run = ridge_run(&start, range_spec(0.1), &RIDGE_BEND, true, false);
    assert_ridge("range, S-bend in steps", &run, &[0, 2]);
}

fn trench_spec(radius: f64, side: TrenchSide, margin: TrenchMargin) -> Trench {
    Trench {
        radius,
        depth_m: 2500.0,
        age_myr: 80.0,
        side,
        margin,
        arc: false,
        dip_deg: 30.0,
        back_arc: false,
        far_side: vale_terrain::FarSide::RemnantArc,
        bend: 1.0,
        gap_km: 60.0,
        world_km: 6371.0,
        seed: 7,
        limits: Limits::default(),
    }
}

#[test]
#[ignore = "gpu"]
fn gpu_trench_matches_cpu_for_a_straight_stroke() {
    let start = smooth_ground(256);
    for radius in [0.04, 0.08] {
        for (side, margin) in [
            (TrenchSide::Left, TrenchMargin::Accretionary),
            (TrenchSide::Right, TrenchMargin::Eroding),
        ] {
            let places = [(-12.0, 5.0), (-12.0 + 250.0 * radius, -3.0)];
            let run = ridge_run(
                &start,
                trench_spec(radius, side, margin),
                &places,
                false,
                false,
            );
            let name = format!("trench, straight, radius {radius}, {side:?}, {margin:?}");
            assert_ridge(&name, &run, &[0]);
            assert_eq!(run.skipped, 0);
        }
    }
}

#[test]
#[ignore = "gpu"]
fn gpu_trench_matches_cpu_across_a_face_edge() {
    // The ground has land and sea, and the land does not change.
    let start = smooth_ground(256);
    let spec = trench_spec(0.06, TrenchSide::Left, TrenchMargin::Eroding);
    let run = ridge_run(&start, spec, &RIDGE_BEND, false, true);
    assert_ridge("trench, S-bend across a face edge", &run, &[0, 2]);
}

/// The faults, the prism, and the scars are a few texels wide on a large
/// face, and the distance along a long line needs most of the digits of a
/// 32-bit number.
#[test]
#[ignore = "gpu"]
fn gpu_trench_matches_cpu_on_a_large_face() {
    let start = sea_ground(2048);
    let places = [
        (-40.0, -20.0),
        (-10.0, 12.0),
        (20.0, -10.0),
        (44.0, 24.0),
        (60.0, 20.0),
    ];
    for margin in [TrenchMargin::Accretionary, TrenchMargin::Eroding] {
        let spec = trench_spec(0.03, TrenchSide::Right, margin);
        let run = ridge_run(&start, spec, &places, false, true);
        // A texel is 4.9 km wide, and the steepest texels of the eroding
        // wall change by 5 levels for a move of a few meters.
        let name = format!("trench, large face, {margin:?}");
        assert_ridge_within(&name, &run, &[0, 2], RIDGE_TOLERANCE + 1);
        assert!(run.plans > 3, "{}", run.plans);
    }
}

/// The ground of `sea_ground` with seamounts 3,000 m high along a line
/// north of the equator, on the incoming plate of a trench of the side
/// `Right` east along the equator.
fn seamount_ground(n: usize) -> Heightmap {
    let tops: Vec<V3> = (0..9)
        .map(|i| lonlat_to_dir(-12.0 + 2.5 * f64::from(i), 0.1 + 0.15 * f64::from(i % 3)))
        .collect();
    let per_m = 65535.0 / 12000.0;
    ground(n, |d| {
        let hill = 4500.0 * (3.0 * d[0] + 1.0).sin() * (2.0 * d[1]).cos();
        let base = 12000.0 + hill + 3000.0 * (4.0 * d[2] + d[0]).sin();
        let seamounts: f64 = tops
            .iter()
            .map(|&t| (-(angle(d, t) / 0.006).powi(2)).exp())
            .sum();
        (base + 3000.0 * per_m * seamounts).round() as u16
    })
}

/// Seamounts on the incoming plate dent the inner wall, and the dent reads
/// the ground from before the stroke.
#[test]
#[ignore = "gpu"]
fn gpu_trench_over_seamounts_matches_cpu() {
    let start = seamount_ground(512);
    for in_steps in [false, true] {
        let spec = trench_spec(0.05, TrenchSide::Right, TrenchMargin::Accretionary);
        let run = ridge_run(&start, spec, &[(-12.0, 0.0), (8.0, 0.0)], in_steps, true);
        assert_ridge(
            &format!("trench over seamounts, in steps {in_steps}"),
            &run,
            &[0],
        );
    }
}

/// The parts of a trench are smaller than the reach of its dent, so the dent
/// reads the ground of tiles that no part changed.
#[test]
#[ignore = "gpu"]
fn gpu_trench_dents_read_tiles_that_the_stroke_did_not_change() {
    let gpu = gpu();
    let (n, tile) = (512, 16);
    let ground = seamount_ground(n);
    let mut start = Heightmap::with_tile_size(n, tile, 65535);
    for (face, rect) in ground.allocated_rects() {
        let mut data = Vec::new();
        ground.read_rect(face, rect, &mut data);
        start.store_rect(face, rect, &data);
    }
    let spec = trench_spec(0.05, TrenchSide::Right, TrenchMargin::Accretionary);
    let plans = line_plans(&start, spec, &[(-12.0, 0.0), (8.0, 0.0)]);
    let map = gpu.copy_with_tiles(&start, tile);
    let mut cpu = start.snapshot();
    cpu.begin_stroke();
    map.begin_stroke(&gpu.queue);
    for part in line_parts::<Trench>(&plans, Some(tile * tile)) {
        cpu.trench(&part);
        gpu.ridge::<Trench>(&map, &start, &part);
    }
    cpu.end_stroke();
    let worst = max_difference(&cpu, &gpu.read_all(&map));
    assert!(worst <= RIDGE_TOLERANCE, "{worst}");
}

#[test]
#[ignore = "gpu"]
fn gpu_trench_in_steps_matches_one_plan_on_the_cpu() {
    let start = sea_ground(256);
    let spec = trench_spec(0.06, TrenchSide::Right, TrenchMargin::Accretionary);
    let run = ridge_run(&start, spec, &RIDGE_BEND, true, true);
    assert_ridge("trench, S-bend in steps", &run, &[0, 2]);
}

/// A straight trench stroke of `spec` on the GPU and on the CPU, from ground
/// at `meters`.
fn arc_run_with(meters: f64, spec: Trench) -> RidgeRun {
    let start = Heightmap::new(512, vale_terrain::Elevation::default().level(meters));
    ridge_run(&start, spec, &[(-12.0, 5.0), (3.0, -3.0)], false, true)
}

/// A straight trench stroke with an arc and a back-arc basin on the GPU and
/// on the CPU, from ground at `meters`.
fn arc_run(meters: f64, arc: bool) -> RidgeRun {
    arc_run_with(
        meters,
        Trench {
            arc,
            back_arc: arc,
            // The brush reaches past the far side of the back-arc basin.
            ..trench_spec(0.07, TrenchSide::Left, TrenchMargin::Eroding)
        },
    )
}

/// The spec of a trench with an arc, a back-arc basin with `far_side`,
/// and a radius that holds the far side.
fn far_spec(far_side: vale_terrain::FarSide) -> Trench {
    Trench {
        arc: true,
        back_arc: true,
        far_side,
        ..trench_spec(
            vale_terrain::TRENCH_LINE_RADIUS,
            TrenchSide::Left,
            TrenchMargin::Eroding,
        )
    }
}

#[test]
#[ignore = "gpu"]
fn gpu_trench_wider_than_its_line_radius_matches_cpu() {
    let mut spec = Trench {
        dip_deg: 15.0,
        gap_km: 150.0,
        ..far_spec(vale_terrain::FarSide::RemnantArc)
    };
    spec.radius = spec.fit_radius();
    assert!(spec.radius > vale_terrain::TRENCH_LINE_RADIUS);
    for ground in [-3500.0, -2000.0] {
        let run = arc_run_with(ground, spec);
        assert_ridge("trench at the reach of a wide back-arc basin", &run, &[0]);
    }
}

/// The number of texels that a run raised by more than `meters` over the
/// ground at `ground`.
fn raised(run: &RidgeRun, ground: f64, meters: f64) -> usize {
    let elevation = vale_terrain::Elevation::default();
    let start = elevation.level(ground);
    (run.levels.iter().flatten())
        .filter(|&&l| elevation.meters(l) - elevation.meters(start) > meters)
        .count()
}

#[test]
#[ignore = "gpu"]
fn gpu_trench_with_an_arc_matches_cpu() {
    let run = arc_run(-1500.0, true);
    assert_ridge("trench with an arc and a back-arc basin", &run, &[0]);
    // The arc and the basin change the ground behind the trench.
    let plain = arc_run(-1500.0, false);
    let changed = (run.levels.iter().flatten())
        .zip(plain.levels.iter().flatten())
        .filter(|(a, b)| a != b)
        .count();
    assert!(changed > 200, "the arc changed {changed} texels");
    let sea = vale_terrain::Elevation::default().level(vale_terrain::SEA_LEVEL);
    let highest = *run.levels.iter().flatten().max().unwrap();
    assert!(highest > sea, "no volcano rises above the sea");
}

#[test]
#[ignore = "gpu"]
fn gpu_trench_arc_on_land_matches_cpu() {
    let land = vale_terrain::Elevation::default().level(200.0);
    let spec = Trench {
        arc: true,
        ..trench_spec(0.07, TrenchSide::Left, TrenchMargin::Eroding)
    };
    let run = arc_run_with(200.0, spec);
    // Only the arc changes land.
    assert_ridge("trench arc on land", &run, &[0]);
    assert!(run.levels.iter().flatten().all(|&l| l >= land));
}

#[test]
#[ignore = "gpu"]
fn gpu_trench_with_a_remnant_arc_matches_cpu() {
    let ground = -3500.0;
    let run = arc_run_with(ground, far_spec(vale_terrain::FarSide::RemnantArc));
    assert_ridge("trench with a remnant arc", &run, &[0]);
    // The remnant ridge rises on the far side of the basin, past the arc.
    let arc_only = arc_run_with(
        ground,
        Trench {
            back_arc: false,
            ..far_spec(vale_terrain::FarSide::RemnantArc)
        },
    );
    let (far, near) = (
        raised(&run, ground, 700.0),
        raised(&arc_only, ground, 700.0),
    );
    assert!(
        far > near + 200,
        "{far} raised texels, {near} with no basin"
    );
}

#[test]
#[ignore = "gpu"]
fn gpu_trench_with_a_back_arc_against_a_continent_matches_cpu() {
    let ground = 300.0;
    let run = arc_run_with(ground, far_spec(vale_terrain::FarSide::Continent));
    assert_ridge(
        "trench with a back-arc basin against a continent",
        &run,
        &[0],
    );
    // The basin opens the land.
    let elevation = vale_terrain::Elevation::default();
    let deep = (run.levels.iter().flatten())
        .filter(|&&l| elevation.meters(l) < -1000.0)
        .count();
    assert!(deep > 200, "{deep} texels below -1,000 m");
}

#[test]
#[ignore = "gpu"]
fn a_batch_takes_a_limited_number_of_ridge_plans() {
    let gpu = gpu();
    let cpu = Heightmap::new(64, 1000);
    let map = gpu.copy_of(&cpu);
    let plan = ridge_line(ridge_spec(0.1), 64, &[(0.0, 0.0), (5.0, 0.0)]).plan(0);
    let mut enc = gpu.encoder();
    for _ in 0..RIDGE_SLOTS {
        assert!(map.ridge(&gpu.queue, &mut enc, &plan));
    }
    assert!(!map.ridge(&gpu.queue, &mut enc, &plan));
    gpu.submit(enc);
    map.begin_batch();
    let mut enc = gpu.encoder();
    assert!(map.ridge(&gpu.queue, &mut enc, &plan));
    gpu.submit(enc);
    map.begin_batch();
}

/// The first leg of the line is 16 degrees to the side of the long last
/// leg. The rectangle of a plan of the last leg holds a part of the first
/// leg at its corner, and the pass keeps the ridge there.
#[test]
#[ignore = "gpu"]
fn gpu_ridge_keeps_an_older_part_of_the_line_in_the_corner_of_a_plan() {
    let start = smooth_ground(512);
    let places = [
        (-14.0, 2.0),
        (-2.0, 14.0),
        (-24.0, 6.0),
        (-10.0, -10.0),
        (10.0, 10.0),
    ];
    // The line turns back at two places, and two parts of it are at the
    // same distance from a texel there.
    let run = ridge_run(&start, ridge_spec(0.03), &places, false, true);
    assert_ridge("older part in the corner of a plan", &run, &[0]);
    assert!(run.skipped < run.changed[0] / 20, "{}", run.skipped);
    assert!(run.plans > 3, "{}", run.plans);
}

/// The largest difference between a GPU level and a CPU level after a
/// seamounts stroke. Each texel takes its level from before the stroke and
/// the sum of the volcanoes once, so the differences do not add.
const SEAMOUNT_TOLERANCE: u16 = 2;

/// A sea floor at 4,000 m with a slope and low hills, within 0.3 radians of
/// a place in degrees of longitude and latitude. The rest is at 4,000 m.
fn sea_slope(n: usize, lon: f64, lat: f64) -> Heightmap {
    let mut map = Heightmap::new(n, vale_terrain::Elevation::default().level(-4000.0));
    let center = lonlat_to_dir(lon, lat);
    for face in 0..FACES {
        for y in 0..n {
            for x in 0..n {
                let p = map.texel_dir(face, x, y);
                if angle(p, center) < 0.3 {
                    let m = -4000.0 + 2000.0 * (p[2] - center[2]) + 40.0 * (p[0] * 300.0).sin();
                    map.set(face, x, y, vale_terrain::Elevation::default().level(m));
                }
            }
        }
    }
    map
}

/// The result of one seamounts stroke on the GPU and on the CPU.
struct SeamountRun {
    /// The largest difference between a GPU texel and a CPU texel.
    difference: u16,
    /// The number of texels that the stroke changed on the CPU, for each
    /// face.
    changed: [usize; FACES],
    batches: usize,
}

/// Grows seamounts at pen places on `start`, on the CPU and on the GPU,
/// as one stroke with a step for each `per_step` places. One
/// `SeamountStroke` makes the plans for both.
fn seamount_run(
    start: &Heightmap,
    spec: Seamounts,
    centers: &[V3],
    radius: f64,
    per_step: usize,
) -> SeamountRun {
    let gpu = gpu();
    let n = start.face_size();
    let mut cpu = Heightmap::new(n, start.base());
    cpu.bands = start.bands.clone();
    for (face, rect) in start.allocated_rects() {
        let mut data = Vec::new();
        start.read_rect(face, rect, &mut data);
        cpu.store_rect(face, rect, &data);
    }
    let map = gpu.copy_of(start);
    let mut stroke = SeamountStroke::new(spec, n);
    map.begin_stroke(&gpu.queue);
    cpu.begin_stroke();
    let mut enc = gpu.encoder();
    let mut batches = 1;
    for group in centers.chunks(per_step) {
        let places: Vec<_> = group
            .iter()
            .map(|&center| PenPlace {
                center,
                radius,
                hardness: 0.5,
                flow: 0.6,
                joined: false,
            })
            .collect();
        for plan in stroke.step(&cpu, &places, 0.3 * places.len() as f64) {
            cpu.seamounts(&plan);
            if !map.seamounts(&gpu.queue, &mut enc, &plan) {
                gpu.submit(std::mem::replace(&mut enc, gpu.encoder()));
                map.begin_batch();
                batches += 1;
                assert!(map.seamounts(&gpu.queue, &mut enc, &plan));
            }
        }
    }
    gpu.submit(enc);
    map.begin_batch();
    cpu.end_stroke();
    let faces = gpu.read_all(&map);
    let mut changed = [0; FACES];
    for (face, count) in changed.iter_mut().enumerate() {
        let (mut after, mut before) = (Vec::new(), Vec::new());
        cpu.read_rect(face, full(n), &mut after);
        start.read_rect(face, full(n), &mut before);
        *count = after.iter().zip(&before).filter(|(a, b)| a != b).count();
    }
    SeamountRun {
        difference: max_difference(&cpu, &faces),
        changed,
        batches,
    }
}

fn seamount_spec(height_m: f64) -> Seamounts {
    Seamounts {
        density: 50.0,
        height_m,
        age_myr: 60.0,
        world_km: 1000.0,
        seed: 11,
        limits: Limits::default(),
    }
}

/// Pen places on a line between two places in degrees of longitude and
/// latitude.
fn seamount_line(from: (f64, f64), to: (f64, f64), count: usize) -> Vec<V3> {
    (0..count)
        .map(|i| {
            let t = i as f64 / (count - 1) as f64;
            lonlat_to_dir(from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t)
        })
        .collect()
}

#[test]
#[ignore = "gpu"]
fn gpu_seamounts_match_cpu_for_one_step() {
    let start = sea_slope(1024, 10.0, 5.0);
    let center = lonlat_to_dir(10.0, 5.0);
    let run = seamount_run(&start, seamount_spec(1000.0), &[center], 0.05, 4);
    let changed: usize = run.changed.iter().sum();
    eprintln!(
        "one seamounts step: {changed} texels, difference {}",
        run.difference
    );
    assert!(changed > 2000, "{changed} texels changed");
    assert!(run.difference <= SEAMOUNT_TOLERANCE, "{}", run.difference);
}

/// A stroke of more steps than one batch holds.
#[test]
#[ignore = "gpu"]
fn gpu_seamounts_match_cpu_for_a_stroke() {
    let start = sea_slope(1024, 10.0, 5.0);
    let centers = seamount_line((8.0, 4.0), (12.0, 6.0), 40);
    assert!(centers.len() > SEAMOUNT_SLOTS as usize);
    let run = seamount_run(&start, seamount_spec(1500.0), &centers, 0.04, 1);
    let changed: usize = run.changed.iter().sum();
    eprintln!(
        "seamounts stroke: {changed} texels, difference {}",
        run.difference
    );
    assert!(run.batches > 1, "{} batches", run.batches);
    assert!(changed > 8000, "{changed} texels changed");
    assert!(run.difference <= SEAMOUNT_TOLERANCE, "{}", run.difference);
}

/// A stroke with many volcanoes in each plan.
#[test]
#[ignore = "gpu"]
fn gpu_seamounts_match_cpu_for_a_dense_stroke() {
    let start = sea_slope(1024, 10.0, 5.0);
    let centers = seamount_line((8.0, 4.0), (11.0, 6.0), 8);
    let spec = Seamounts {
        density: 500.0,
        ..seamount_spec(1500.0)
    };
    let run = seamount_run(&start, spec, &centers, 0.08, 4);
    let changed: usize = run.changed.iter().sum();
    eprintln!(
        "dense seamounts stroke: {changed} texels, {} batches, difference {}",
        run.batches, run.difference
    );
    assert!(run.difference <= SEAMOUNT_TOLERANCE, "{}", run.difference);
}

/// A stroke on a world of the size of the Earth with a face of 8,192
/// texels, as in the app. Its small cones are a small angle on the sphere.
#[test]
#[ignore = "gpu"]
fn gpu_seamounts_match_cpu_at_the_scale_of_the_app() {
    let km = 6371.0;
    let start = Heightmap::new(8192, Elevation::default().level(-4000.0));
    let centers = seamount_line((0.0, 0.0), (0.6, 0.2), 12);
    let spec = Seamounts {
        world_km: km,
        ..seamount_spec(400.0)
    };
    let run = seamount_run(&start, spec, &centers, 40.0 / km, 4);
    let changed: usize = run.changed.iter().sum();
    eprintln!(
        "seamounts at the scale of the app: {changed} texels, difference {}",
        run.difference
    );
    assert!(changed > 2000, "{changed} texels changed");
    assert!(run.difference <= SEAMOUNT_TOLERANCE, "{}", run.difference);
}

/// A stroke from face 0 to face 2. The edge between them is at 45 degrees
/// of longitude.
#[test]
#[ignore = "gpu"]
fn gpu_seamounts_match_cpu_across_a_face_edge() {
    let start = sea_slope(512, 45.0, 5.0);
    let centers = seamount_line((42.0, 4.0), (48.0, 6.0), 30);
    let run = seamount_run(&start, seamount_spec(1200.0), &centers, 0.04, 4);
    eprintln!(
        "seamounts across a face edge: {:?}, difference {}",
        run.changed, run.difference
    );
    assert!(
        run.changed[0] > 1000 && run.changed[2] > 1000,
        "{:?}",
        run.changed
    );
    assert!(run.difference <= SEAMOUNT_TOLERANCE, "{}", run.difference);
}

/// The largest difference between a GPU level and a CPU level after a
/// plateau stroke. Each texel takes its level from before the stroke and
/// the plateau once, so the differences do not add.
const PLATEAU_TOLERANCE: u16 = 2;

/// Grows a plateau at pen places on `start`, on the CPU and on the GPU, as
/// one stroke with a step for each place. One `PlateauStroke` makes the plans
/// for both.
fn plateau_run(start: &Heightmap, spec: Plateau, centers: &[V3], radius: f64) -> SeamountRun {
    let gpu = gpu();
    let n = start.face_size();
    let mut cpu = Heightmap::new(n, start.base());
    cpu.bands = start.bands.clone();
    for (face, rect) in start.allocated_rects() {
        let mut data = Vec::new();
        start.read_rect(face, rect, &mut data);
        cpu.store_rect(face, rect, &data);
    }
    let map = gpu.copy_of(start);
    let mut stroke = PlateauStroke::new(spec, n);
    map.begin_stroke(&gpu.queue);
    cpu.begin_stroke();
    let mut enc = gpu.encoder();
    let mut batches = 1;
    for &center in centers {
        let place = PenPlace {
            center,
            radius,
            hardness: 0.5,
            flow: 0.7,
            joined: false,
        };
        for plan in stroke.step(start, &[place], 0.4) {
            cpu.plateau(&plan);
            if !map.plateau(&gpu.queue, &mut enc, &plan) {
                gpu.submit(std::mem::replace(&mut enc, gpu.encoder()));
                map.begin_batch();
                batches += 1;
                assert!(map.plateau(&gpu.queue, &mut enc, &plan));
            }
        }
    }
    gpu.submit(enc);
    map.begin_batch();
    cpu.end_stroke();
    let faces = gpu.read_all(&map);
    let mut changed = [0; FACES];
    for (face, count) in changed.iter_mut().enumerate() {
        let (mut after, mut before) = (Vec::new(), Vec::new());
        cpu.read_rect(face, full(n), &mut after);
        start.read_rect(face, full(n), &mut before);
        *count = after.iter().zip(&before).filter(|(a, b)| a != b).count();
    }
    SeamountRun {
        difference: max_difference(&cpu, &faces),
        changed,
        batches,
    }
}

fn plateau_spec() -> Plateau {
    Plateau {
        height_m: 3000.0,
        age_myr: 60.0,
        world_km: 1000.0,
        seed: 11,
        limits: Limits::default(),
    }
}

#[test]
#[ignore = "gpu"]
fn gpu_plateau_matches_cpu_for_one_step() {
    let start = sea_slope(1024, 10.0, 5.0);
    let center = lonlat_to_dir(10.0, 5.0);
    let run = plateau_run(&start, plateau_spec(), &[center], 0.1);
    let changed: usize = run.changed.iter().sum();
    eprintln!(
        "one plateau step: {changed} texels, difference {}",
        run.difference
    );
    assert!(changed > 1000, "{changed} texels changed");
    assert!(run.difference <= PLATEAU_TOLERANCE, "{}", run.difference);
}

/// A stroke of more steps than one batch holds.
#[test]
#[ignore = "gpu"]
fn gpu_plateau_matches_cpu_for_a_stroke() {
    let start = sea_slope(1024, 10.0, 5.0);
    let centers = seamount_line((6.0, 3.0), (14.0, 7.0), 30);
    assert!(centers.len() > SEAMOUNT_SLOTS as usize);
    let run = plateau_run(&start, plateau_spec(), &centers, 0.06);
    let changed: usize = run.changed.iter().sum();
    eprintln!(
        "plateau stroke: {changed} texels, difference {}",
        run.difference
    );
    assert!(run.batches > 1, "{} batches", run.batches);
    assert!(changed > 6000, "{changed} texels changed");
    assert!(run.difference <= PLATEAU_TOLERANCE, "{}", run.difference);
}

/// A stroke at the largest radius on a world of the size of the Earth with a
/// face of 8,192 texels, as in the app.
#[test]
#[ignore = "gpu"]
fn gpu_plateau_matches_cpu_at_the_scale_of_the_app() {
    let km = 6371.0;
    let start = Heightmap::new(8192, Elevation::default().level(-5000.0));
    let centers = seamount_line((0.0, 0.0), (1.6, 0.6), 3);
    let spec = Plateau {
        world_km: km,
        ..plateau_spec()
    };
    let run = plateau_run(&start, spec, &centers, 750.0 / km);
    let changed: usize = run.changed.iter().sum();
    eprintln!(
        "plateau at the scale of the app: {changed} texels, difference {}",
        run.difference
    );
    assert!(changed > 100_000, "{changed} texels changed");
    assert!(run.difference <= PLATEAU_TOLERANCE, "{}", run.difference);
}

/// A plateau at the largest height, which rounds into the ceiling below
/// sea level.
#[test]
#[ignore = "gpu"]
fn gpu_plateau_matches_cpu_at_the_ceiling() {
    let start = sea_slope(1024, 10.0, 5.0);
    let spec = Plateau {
        height_m: 8000.0,
        ..plateau_spec()
    };
    let centers = seamount_line((8.0, 4.0), (12.0, 6.0), 12);
    let run = plateau_run(&start, spec, &centers, 0.06);
    eprintln!("plateau at the ceiling: difference {}", run.difference);
    assert!(run.difference <= PLATEAU_TOLERANCE, "{}", run.difference);
}

/// A stroke from face 0 to face 2. The edge between them is at 45 degrees
/// of longitude.
#[test]
#[ignore = "gpu"]
fn gpu_plateau_matches_cpu_across_a_face_edge() {
    let start = sea_slope(512, 45.0, 5.0);
    let centers = seamount_line((40.0, 4.0), (50.0, 6.0), 20);
    let run = plateau_run(&start, plateau_spec(), &centers, 0.06);
    eprintln!(
        "plateau across a face edge: {:?}, difference {}",
        run.changed, run.difference
    );
    assert!(
        run.changed[0] > 1000 && run.changed[2] > 1000,
        "{:?}",
        run.changed
    );
    assert!(run.difference <= PLATEAU_TOLERANCE, "{}", run.difference);
}

/// The largest difference between a GPU level and a CPU level after an
/// abyssal hills stroke. The shader reads the hills with 32-bit numbers, as
/// for the hills of an ocean ridge.
const ABYSSAL_TOLERANCE: u16 = 2;

/// The result of one abyssal hills stroke on the GPU and on the CPU.
struct AbyssalRun {
    difference: u16,
    /// The number of texels that differ by more than the tolerance and that
    /// are as near to one segment as to another. The 32-bit numbers can pick
    /// the other segment there. `untied` is the difference without them.
    ties: usize,
    untied: u16,
    changed: [usize; FACES],
    batches: usize,
}

/// Paints abyssal hills at stamp centers on `start`, on the CPU and on the
/// GPU, as one stroke. One `AbyssalStroke` makes the plans for both.
fn abyssal_run(start: &Heightmap, centers: &[V3], radius: f64) -> AbyssalRun {
    abyssal_run_with(start, centers, radius, [1.0, 0.0])
}

/// `abyssal_run` with the Length and Warp settings `[length, warp]`.
fn abyssal_run_with(
    start: &Heightmap,
    centers: &[V3],
    radius: f64,
    [length, warp]: [f64; 2],
) -> AbyssalRun {
    let gpu = gpu();
    let n = start.face_size();
    let mut cpu = start.snapshot();
    let map = gpu.copy_of(start);
    let spec = AbyssalHills {
        rate: 110.0,
        hills: 1.5,
        fit: true,
        scale: 1.0,
        length,
        warp,
        world_km: 1000.0,
        seed: 4,
        limits: Limits::default(),
    };
    let mut stroke = AbyssalStroke::new(spec, n, vale_terrain::Elevation::default());
    map.begin_stroke(&gpu.queue);
    cpu.begin_stroke();
    let mut enc = gpu.encoder();
    let mut batches = 1;
    for &center in centers {
        stroke.push(PenPlace {
            center,
            radius,
            hardness: 0.4,
            flow: 0.7,
            joined: false,
        });
        for plan in stroke.plans() {
            cpu.abyssal(&plan);
            if !map.abyssal(&gpu.queue, &mut enc, &plan) {
                gpu.submit(std::mem::replace(&mut enc, gpu.encoder()));
                map.begin_batch();
                batches += 1;
                assert!(map.abyssal(&gpu.queue, &mut enc, &plan));
            }
        }
    }
    gpu.submit(enc);
    map.begin_batch();
    cpu.end_stroke();
    let faces = gpu.read_all(&map);
    let mut changed = [0; FACES];
    for (face, count) in changed.iter_mut().enumerate() {
        let (mut after, mut before) = (Vec::new(), Vec::new());
        cpu.read_rect(face, full(n), &mut after);
        start.read_rect(face, full(n), &mut before);
        *count = after.iter().zip(&before).filter(|(a, b)| a != b).count();
    }
    let mut line = StrokeLine::new(radius, n);
    for &center in centers {
        line.push(center, 0.7);
    }
    let step = std::f64::consts::FRAC_PI_2 / n as f64;
    let (mut ties, mut untied) = (0, 0);
    for (face, levels) in faces.iter().enumerate() {
        for (i, &level) in levels.iter().enumerate() {
            let (x, y) = (i % n, i / n);
            let difference = level.abs_diff(cpu.get(face, x as i64, y as i64));
            if difference > ABYSSAL_TOLERANCE
                && line.margin(cpu.texel_dir(face, x, y)) < 0.05 * step
            {
                ties += 1;
            } else {
                untied = untied.max(difference);
            }
        }
    }
    AbyssalRun {
        difference: max_difference(&cpu, &faces),
        ties,
        untied,
        changed,
        batches,
    }
}

/// One step: a line of two points on a slope.
#[test]
#[ignore = "gpu"]
fn gpu_abyssal_hills_match_cpu_for_one_plan() {
    let start = sea_slope(1024, 10.0, 5.0);
    let centers = [lonlat_to_dir(8.0, 5.0), lonlat_to_dir(12.0, 5.0)];
    let run = abyssal_run(&start, &centers, 0.05);
    let changed: usize = run.changed.iter().sum();
    eprintln!(
        "one abyssal hills plan: {changed} texels, difference {}",
        run.difference
    );
    assert!(changed > 800, "{changed} texels changed");
    assert!(run.difference <= ABYSSAL_TOLERANCE, "{}", run.difference);
}

/// Short hills with a warp.
#[test]
#[ignore = "gpu"]
fn gpu_abyssal_hills_with_a_length_and_a_warp_match_cpu() {
    let start = sea_slope(1024, 10.0, 5.0);
    let centers = [lonlat_to_dir(8.0, 5.0), lonlat_to_dir(12.0, 5.0)];
    let run = abyssal_run_with(&start, &centers, 0.05, [0.6, 1.5]);
    let changed: usize = run.changed.iter().sum();
    assert!(changed > 800, "{changed} texels changed");
    assert!(run.difference <= ABYSSAL_TOLERANCE, "{}", run.difference);
}

/// A curved stroke of more plans than one batch holds, on flat floor.
#[test]
#[ignore = "gpu"]
fn gpu_abyssal_hills_match_cpu_for_a_curved_stroke() {
    let start = Heightmap::new(1024, vale_terrain::Elevation::default().level(-4000.0));
    let centers: Vec<V3> = (0..=60)
        .map(|i| {
            let t = f64::from(i) * 3.0_f64.to_radians();
            lonlat_to_dir(10.0 + 6.0 * t.cos(), 5.0 + 6.0 * t.sin())
        })
        .collect();
    let run = abyssal_run(&start, &centers, 0.04);
    let changed: usize = run.changed.iter().sum();
    eprintln!(
        "abyssal hills curved stroke: {changed} texels, {} batches, difference {}",
        run.batches, run.difference
    );
    assert!(run.batches > 1, "{} batches", run.batches);
    assert!(changed > 6000, "{changed} texels changed");
    assert!(run.difference <= ABYSSAL_TOLERANCE, "{}", run.difference);
}

/// A scribble whose rows lie over one another, so the parts of a step hold
/// old and new segments.
#[test]
#[ignore = "gpu"]
fn gpu_abyssal_hills_match_cpu_for_a_scribble() {
    let start = sea_slope(1024, 10.0, 5.0);
    let centers: Vec<V3> = (0..=150)
        .map(|i| {
            let (row, part) = (f64::from(i / 25), f64::from(i % 25) / 24.0 - 0.5);
            let part = if (i / 25) % 2 == 0 { part } else { -part };
            lonlat_to_dir(10.0 + 7.0 * part, 3.0 + 0.8 * row + 0.37 * part * row)
        })
        .collect();
    let run = abyssal_run(&start, &centers, 0.04);
    let changed: usize = run.changed.iter().sum();
    assert!(changed > 6000, "{changed} texels changed");
    assert!(run.untied <= ABYSSAL_TOLERANCE, "{}", run.untied);
    // Past a sharp turn, a wedge of texels is as near to both segments.
    assert!(run.ties < changed / 20, "{} ties of {changed}", run.ties);
}

/// A stroke from face 0 to face 2. The edge between them is at 45 degrees
/// of longitude.
#[test]
#[ignore = "gpu"]
fn gpu_abyssal_hills_match_cpu_across_a_face_edge() {
    let start = sea_slope(512, 45.0, 5.0);
    let centers = seamount_line((42.0, 4.0), (48.0, 6.0), 30);
    let run = abyssal_run(&start, &centers, 0.04);
    eprintln!(
        "abyssal hills across a face edge: {:?}, difference {}",
        run.changed, run.difference
    );
    assert!(
        run.changed[0] > 300 && run.changed[2] > 300,
        "{:?}",
        run.changed
    );
    assert!(run.difference <= ABYSSAL_TOLERANCE, "{}", run.difference);
}

/// The largest difference between a GPU level and a CPU level after a
/// scarp stroke. The face of the scarp is steep, so a small 32-bit error of
/// the place across the line moves a level by more than a step.
const SCARP_TOLERANCE: u16 = 2;

/// The settings of the scarp of the GPU tests.
fn scarp_spec(steps: u32, scars: bool) -> Scarp {
    Scarp {
        drop_m: 1500.0,
        width_km: 30.0,
        steps,
        scars,
        world_km: 1000.0,
        seed: 6,
        limits: Limits::default(),
    }
}

/// Paints a scarp at stamp centers on `start`, on the CPU and on the GPU,
/// as one stroke. One `ScarpStroke` makes the plans for both.
fn scarp_run(start: &Heightmap, spec: Scarp, centers: &[V3], radius: f64) -> AbyssalRun {
    let gpu = gpu();
    let n = start.face_size();
    let mut cpu = start.snapshot();
    let map = gpu.copy_of(start);
    let mut stroke = ScarpStroke::new(spec, n, vale_terrain::Elevation::default());
    map.begin_stroke(&gpu.queue);
    cpu.begin_stroke();
    let mut enc = gpu.encoder();
    let mut batches = 1;
    for &center in centers {
        let plan = stroke.stamp(start, center, radius, 0.4, 0.8);
        cpu.scarp(&plan);
        if !map.scarp(&gpu.queue, &mut enc, &plan) {
            gpu.submit(std::mem::replace(&mut enc, gpu.encoder()));
            map.begin_batch();
            batches += 1;
            assert!(map.scarp(&gpu.queue, &mut enc, &plan));
        }
    }
    gpu.submit(enc);
    map.begin_batch();
    cpu.end_stroke();
    let faces = gpu.read_all(&map);
    let mut changed = [0; FACES];
    for (face, count) in changed.iter_mut().enumerate() {
        let (mut after, mut before) = (Vec::new(), Vec::new());
        cpu.read_rect(face, full(n), &mut after);
        start.read_rect(face, full(n), &mut before);
        *count = after.iter().zip(&before).filter(|(a, b)| a != b).count();
    }
    AbyssalRun {
        difference: max_difference(&cpu, &faces),
        ties: 0,
        untied: 0,
        changed,
        batches,
    }
}

/// One plan: a line of two points on a slope.
#[test]
#[ignore = "gpu"]
fn gpu_scarp_matches_cpu_for_one_plan() {
    let start = sea_slope(1024, 10.0, 5.0);
    let centers = [lonlat_to_dir(8.0, 5.0), lonlat_to_dir(12.0, 5.0)];
    let run = scarp_run(&start, scarp_spec(1, false), &centers, 0.05);
    let changed: usize = run.changed.iter().sum();
    eprintln!(
        "one scarp plan: {changed} texels, difference {}",
        run.difference
    );
    assert!(changed > 800, "{changed} texels changed");
    assert!(run.difference <= SCARP_TOLERANCE, "{}", run.difference);
}

/// A curved stroke of more plans than one batch holds, with steps and slide
/// scars, on flat floor.
#[test]
#[ignore = "gpu"]
fn gpu_scarp_matches_cpu_for_a_curved_stroke_with_steps_and_scars() {
    let start = Heightmap::new(1024, vale_terrain::Elevation::default().level(-2000.0));
    let centers: Vec<V3> = (0..=60)
        .map(|i| {
            let t = f64::from(i) * 3.0_f64.to_radians();
            lonlat_to_dir(10.0 + 6.0 * t.cos(), 5.0 + 6.0 * t.sin())
        })
        .collect();
    let run = scarp_run(&start, scarp_spec(3, true), &centers, 0.04);
    let changed: usize = run.changed.iter().sum();
    eprintln!(
        "scarp curved stroke: {changed} texels, {} batches, difference {}",
        run.batches, run.difference
    );
    assert!(run.batches > 1, "{} batches", run.batches);
    assert!(changed > 6000, "{changed} texels changed");
    assert!(run.difference <= SCARP_TOLERANCE, "{}", run.difference);
}

/// A stroke from face 0 to face 2. The edge between them is at 45 degrees
/// of longitude.
#[test]
#[ignore = "gpu"]
fn gpu_scarp_matches_cpu_across_a_face_edge() {
    let start = sea_slope(512, 45.0, 5.0);
    let centers = seamount_line((42.0, 4.0), (48.0, 6.0), 30);
    let run = scarp_run(&start, scarp_spec(2, true), &centers, 0.04);
    eprintln!(
        "scarp across a face edge: {:?}, difference {}",
        run.changed, run.difference
    );
    assert!(
        run.changed[0] > 300 && run.changed[2] > 300,
        "{:?}",
        run.changed
    );
    assert!(run.difference <= SCARP_TOLERANCE, "{}", run.difference);
}

/// The largest difference between a GPU level and a CPU level of a hotspot
/// track.
const HOTSPOT_TOLERANCE: u16 = 2;

/// The settings of a hotspot track on a world of the size of the Earth,
/// with a slow plate, so the chain has islands, guyots, and atolls.
fn hotspot_spec() -> Hotspot {
    Hotspot {
        radius: 200.0 / 6371.0,
        height_m: 4000.0,
        speed_mm: 40.0,
        reefs: true,
        spacing: 1.0,
        age_progression: true,
        chain_age_myr: 3.0,
        world_km: 6371.0,
        seed: 7,
        limits: Limits::default(),
    }
}

/// Deep sea floor near 5,000 m with low hills.
fn deep_floor(n: usize) -> Heightmap {
    ground(n, |d| {
        let hill = 300.0 * (3.0 * d[0] + 1.0).sin() * (2.0 * d[1]).cos();
        (5500.0 + hill + 200.0 * (4.0 * d[2] + d[0]).sin()).round() as u16
    })
}

fn assert_hotspot(name: &str, run: &RidgeRun, faces: &[usize]) {
    eprintln!(
        "hotspot, {name}: largest difference {}, changed {:?}, skipped {}, plans {}",
        run.difference, run.changed, run.skipped, run.plans
    );
    for &face in faces {
        assert!(run.changed[face] > 200, "{name}: {:?}", run.changed);
    }
    assert!(
        run.difference <= HOTSPOT_TOLERANCE,
        "{name}: the difference is {}",
        run.difference
    );
}

#[test]
#[ignore = "gpu"]
fn gpu_hotspot_matches_cpu_for_a_stroke() {
    let start = deep_floor(1024);
    let places = [(-25.0, 10.0), (-5.0, -2.0), (10.0, 4.0)];
    let run = ridge_run(&start, hotspot_spec(), &places, false, true);
    assert_hotspot("stroke", &run, &[0]);
    assert!(run.plans > 1, "{}", run.plans);
}

#[test]
#[ignore = "gpu"]
fn gpu_hotspot_matches_cpu_without_age_progression() {
    let start = deep_floor(1024);
    let places = [(-25.0, 10.0), (-5.0, -2.0), (10.0, 4.0)];
    for chain_age_myr in [3.0, 20.0] {
        let spec = Hotspot {
            age_progression: false,
            chain_age_myr,
            ..hotspot_spec()
        };
        let run = ridge_run(&start, spec, &places, false, true);
        assert_hotspot(
            &format!("no age progression at {chain_age_myr}"),
            &run,
            &[0],
        );
    }
}

#[test]
#[ignore = "gpu"]
fn gpu_hotspot_matches_cpu_past_a_face_edge() {
    let start = deep_floor(512);
    let places = [(20.0, -10.0), (40.0, 2.0), (56.0, 8.0)];
    let run = ridge_run(&start, hotspot_spec(), &places, false, true);
    assert_hotspot("past a face edge", &run, &[0, 2]);
}

/// A map in the range -7,000 m to 2,000 m with the elevations of `map`.
fn in_narrow_range(mut map: Heightmap) -> Heightmap {
    let range = vale_terrain::Elevation::new(-7000.0, 2000.0).unwrap();
    assert_eq!(
        map.set_range(range, vale_terrain::RangeMode::Keep),
        Some(true)
    );
    map
}

/// The trench pass reads the range of the heightmap, as the CPU does. The
/// ground has land and sea, so the sea level of the range shows.
#[test]
#[ignore = "gpu"]
fn gpu_trench_matches_cpu_in_another_range() {
    let start = in_narrow_range(smooth_ground(256));
    let spec = trench_spec(0.06, TrenchSide::Left, TrenchMargin::Eroding);
    let run = ridge_run(&start, spec, &RIDGE_BEND, false, true);
    assert_ridge("trench in another range", &run, &[0, 2]);
}

/// The margin, the plateau, and the hotspot passes read the range of the
/// heightmap, as the CPU does.
#[test]
#[ignore = "gpu"]
fn gpu_sea_floor_modes_match_cpu_in_another_range() {
    let start = in_narrow_range(coast_ground(256, -10.0));
    let centers = seamount_line((-7.0, -20.0), (-7.0, 20.0), 40);
    let run = margin_run(&start, margin_spec(), &centers, 0.05);
    assert_margin("margin in another range", &run, &[0]);

    let start = in_narrow_range(sea_slope(1024, 10.0, 5.0));
    let center = lonlat_to_dir(10.0, 5.0);
    let run = plateau_run(&start, plateau_spec(), &[center], 0.1);
    let changed: usize = run.changed.iter().sum();
    assert!(changed > 1000, "{changed} texels changed");
    assert!(run.difference <= PLATEAU_TOLERANCE, "{}", run.difference);

    let start = in_narrow_range(deep_floor(1024));
    let places = [(-25.0, 10.0), (-5.0, -2.0), (10.0, 4.0)];
    let run = ridge_run(&start, hotspot_spec(), &places, false, true);
    assert_hotspot("hotspot in another range", &run, &[0]);
}

/// Land with a range, a pit, and a sea, with rivers that come in.
fn particle_ground(side: usize, seed: u32) -> Particles {
    let level = (0..side * side)
        .map(|i| {
            let (x, y) = ((i % side) as f32, (i / side) as f32);
            let part = x / side as f32;
            let bump = ((i as u32 ^ seed).wrapping_mul(0x9e37_79b1) >> 24) as f32 * 0.4;
            let hills = 150.0 * (0.11 * y + seed as f32).sin() * (0.07 * x).cos();
            let middle = side as f32 / 2.0;
            let pit = (0.1 * side as f32 - (x - middle).hypot(y - middle)).max(0.0);
            1800.0 - 2100.0 * part + hills + bump - 30.0 * pit
        })
        .collect();
    let mut water = Particles::new(level, side, 1.2, seed);
    let edge = |y: usize, area: f32| ((y * side) as u32, area);
    water.set_inflow(vec![
        edge(side / 4, 10.0),
        edge(side / 2, 2e5),
        edge(side - 9, 4e6),
    ]);
    water.set_noise((0..side * side).map(|i| (i % 37) as f32).collect());
    water
}

fn gpu_particles() -> Arc<GpuParticles> {
    static PARTICLES: OnceLock<Arc<GpuParticles>> = OnceLock::new();
    let new = || {
        let gpu = gpu();
        Arc::new(GpuParticles::new(&gpu.device, &gpu.queue).expect("the shader compiles"))
    };
    PARTICLES.get_or_init(new).clone()
}

#[test]
#[ignore = "gpu"]
fn the_particles_on_the_gpu_give_the_bits_of_the_cpu() {
    let gpu = gpu_particles();
    for (side, seed) in [(48, 1), (128, 2), (128, 3), (256, 4)] {
        for momentum in [Momentum::Shared, Momentum::Local, Momentum::None] {
            let run = |device: Option<Arc<dyn RunWater>>| {
                let mut water = particle_ground(side, seed);
                water.set_settings(ParticleSettings {
                    momentum,
                    ..ParticleSettings::default()
                });
                water.set_device(device);
                water.settle(3);
                let area = water.area().to_vec();
                for _ in 0..5 {
                    water.step();
                }
                (area, water.area().to_vec(), water.level().to_vec())
            };
            let (cpu, on_gpu) = (run(None), run(Some(gpu.clone())));
            assert!(!gpu.failed());
            let different = |a: &[f32], b: &[f32]| a.iter().zip(b).filter(|(a, b)| a != b).count();
            let counts = [
                different(&cpu.0, &on_gpu.0),
                different(&cpu.1, &on_gpu.1),
                different(&cpu.2, &on_gpu.2),
            ];
            assert_eq!(counts, [0; 3], "{side} {seed} {momentum:?}");
        }
    }
}

#[test]
#[ignore = "gpu"]
fn a_tilt_with_particles_on_the_gpu_is_equal_to_one_on_the_cpu() {
    const SIDE: usize = 512;
    let mut map = Heightmap::new(SIDE, 0);
    let level = map.elevation().level(200.0);
    for k in 0..SIDE * SIDE {
        map.set(0, k % SIDE, k / SIDE, level);
    }
    let ring = (0..24).map(|k| {
        let a = std::f64::consts::TAU * f64::from(k) / 24.0;
        face_dir(0, 0.08 * a.cos(), 0.08 * a.sin())
    });
    let area = TiltArea {
        rings: vec![ring.collect()],
        anchor: face_dir(0, 0.0, 0.0),
        angle: TILT_ANGLE,
        direction: TILT_DIRECTION,
        height_m: TILT_HEIGHT_M,
        erosion: TILT_EROSION,
        particles: Some(ParticleSettings::default()),
        world_km: 6371.0,
        seed: 4,
        limits: Limits::default(),
        draft: true,
    };
    let gpu = gpu_particles();
    let [cpu, on_gpu] = [None, Some(gpu.clone() as Arc<dyn RunWater>)].map(|water| {
        let tilt = Tilt::new_until(area.clone(), &map, water, &|| false).unwrap();
        let mut after = map.snapshot();
        after.tilt(&tilt);
        let levels = (0..SIDE * SIDE).map(|k| after.get(0, (k % SIDE) as i64, (k / SIDE) as i64));
        levels.collect::<Vec<u16>>()
    });
    assert!(!gpu.failed());
    assert!(cpu.iter().any(|&l| l != level));
    assert!(cpu == on_gpu);
}

#[test]
#[ignore = "gpu"]
fn the_cpu_runs_the_particles_while_the_gpu_has_a_pause() {
    let gpu = gpu_particles();
    let run = |device: Option<Arc<dyn RunWater>>, pause: bool| {
        let mut water = particle_ground(64, 5);
        water.set_device(device);
        water.settle(3);
        for k in 0..4 {
            GpuParticles::pause(pause && k == 1);
            water.step();
        }
        water.level().to_vec()
    };
    assert!(run(Some(gpu.clone()), true) == run(None, false));
    assert!(!gpu.failed());
}

/// The times of a step, for the PR.
#[test]
#[ignore = "gpu"]
fn manual_times_of_a_step_with_particles() {
    let gpu = gpu_particles();
    for side in [128, 256, 512, 768] {
        for device in [None, Some(gpu.clone())] {
            let name = if device.is_some() { "GPU" } else { "CPU" };
            let mut water = particle_ground(side, 1);
            water.set_device(device.map(|device| device as Arc<dyn RunWater>));
            water.settle(5);
            let mut times: Vec<f64> = (0..30)
                .map(|_| {
                    let start = std::time::Instant::now();
                    water.step();
                    start.elapsed().as_secs_f64() * 1e3
                })
                .collect();
            times.sort_by(f64::total_cmp);
            eprintln!(
                "{name} {side}: median {:.1} ms, best {:.1} ms",
                times[15], times[0]
            );
        }
    }
    assert!(!gpu.failed());
}

/// The seconds in each span, by its name.
#[derive(Clone, Default)]
struct SpanTimes(Arc<std::sync::Mutex<std::collections::BTreeMap<&'static str, Vec<f64>>>>);

impl<S> tracing_subscriber::Layer<S> for SpanTimes
where
    S: tracing::Subscriber + for<'a> tracing_subscriber::registry::LookupSpan<'a>,
{
    fn on_enter(&self, id: &tracing::Id, ctx: tracing_subscriber::layer::Context<'_, S>) {
        if let Some(span) = ctx.span(id) {
            span.extensions_mut().replace(std::time::Instant::now());
        }
    }

    fn on_exit(&self, id: &tracing::Id, ctx: tracing_subscriber::layer::Context<'_, S>) {
        let Some(span) = ctx.span(id) else { return };
        let start = span.extensions().get::<std::time::Instant>().copied();
        if let Some(start) = start {
            let mut times = self.0.lock().expect("no panic in a span");
            let of = times.entry(span.name()).or_default();
            of.push(start.elapsed().as_secs_f64());
        }
    }
}

/// The times of the parts of a step during a long stroke of a large brush.
#[test]
#[ignore = "gpu"]
fn manual_times_of_a_long_stroke_with_particles() {
    use tracing_subscriber::layer::SubscriberExt;
    let gpu = gpu_particles();
    let times = SpanTimes::default();
    let subscriber = tracing_subscriber::registry().with(times.clone());
    tracing::subscriber::with_default(subscriber, || {
        let mut water = particle_ground(632, 1);
        // A stroke starts on smooth ground, and the valleys make it rough.
        let smooth = |i: usize| {
            let (x, y) = ((i % 632) as f32, (i / 632) as f32);
            let hills = 300.0 * (0.031 * y + 0.01 * x).sin() * (0.023 * x).cos();
            let small = 8.0 * (0.31 * x + 0.17 * y).sin() * (0.27 * y - 0.11 * x).cos();
            1800.0 - 2.2 * x + hills + small
        };
        water.set_level((0..632 * 632).map(smooth).collect());
        water.set_device(Some(gpu.clone()));
        water.settle(5);
        for part in 0..6 {
            times.0.lock().expect("no panic in a span").clear();
            for _ in 0..40 {
                water.step();
            }
            let mut times = times.0.lock().expect("no panic in a span");
            let line = times.iter_mut().map(|(name, times)| {
                times.sort_by(f64::total_cmp);
                format!("{name} {:.1} ms", times[times.len() / 2] * 1e3)
            });
            eprintln!("{}: {}", part * 40, line.collect::<Vec<_>>().join(", "));
        }
    });
    assert!(!gpu.failed());
}

#[test]
#[ignore = "gpu"]
fn a_basin_with_the_water_on_the_gpu_has_the_bits_of_the_cpu() {
    let n = 512;
    let mut map = Heightmap::new(n, Elevation::default().level(300.0));
    for (y, x) in (0..n).flat_map(|y| (0..n).map(move |x| (y, x))) {
        let p = map.texel_dir(0, x, y);
        let hills = 150.0 * (40.0 * p[1]).sin() * (37.0 * p[2]).cos();
        map.set(0, x, y, Elevation::default().level(300.0 + hills));
    }
    let outline = [(-9.0, -7.0), (9.0, -7.0), (9.0, 7.0), (-9.0, 7.0)];
    let outline = outline.map(|(lon, lat)| lonlat_to_dir(lon, lat)).to_vec();
    for seed in [1, 2] {
        let spec = BasinSpec {
            height: 1500.0 / Elevation::default().meters_per_level(),
            density: 0.02,
            seed,
            erosion: 0.5,
            age: 0.5,
            lakes: 0.0,
            river_cut: 0.8,
            deposition: 0.0,
            branching: 0.0,
            uplift: true,
            particles: Some(ParticleSettings::default()),
            rain: Rain::default(),
            channel: ChannelShape::default(),
            world_km: 6371.0,
            limits: Limits::default(),
        };
        let mut line = BasinLine::new(spec, std::slice::from_ref(&outline), n);
        for k in 0..=20 {
            line.push(lonlat_to_dir(-7.0 + 0.8 * f64::from(k), 0.0));
        }
        let run = |device: Option<Arc<dyn RunWater>>| {
            basin_until(&map, &line, device, &|| false).unwrap()
        };
        let (cpu, gpu) = (run(None), run(Some(gpu_particles())));
        assert!(!cpu.rects.is_empty());
        assert!(cpu.rects == gpu.rects, "seed {seed}");
    }
}

#[test]
#[ignore = "gpu"]
fn mountains_with_the_water_on_the_gpu_have_the_bits_of_the_cpu() {
    const SIDE: usize = 1024;
    let map = Heightmap::new(SIDE, Elevation::default().level(200.0));
    let gpu = gpu_particles();
    let ring = [(-8.0, -4.0), (16.0, -4.0), (16.0, 6.0), (-8.0, 6.0)];
    // The inner basins end some rivers inside the area.
    for (seed, basins, plateau) in [(1, 0.0, 0.0), (2, 1.0, 0.0), (3, 0.0, 1.0)] {
        let area = MountainArea {
            rings: vec![ring.map(|(lon, lat)| lonlat_to_dir(lon, lat)).to_vec()],
            anchor: lonlat_to_dir(0.0, 0.0),
            height_m: 3000.0,
            world_km: 6371.0,
            seed,
            limits: Limits::default(),
            plateau,
            basins,
            valleys: 0.3,
            variance: 0.5,
            divide: 0.5,
            rock: None,
            water: Some(MountainWater {
                settings: ParticleSettings::default(),
                draft: false,
            }),
        };
        let [cpu, on_gpu] = [None, Some(gpu.clone() as Arc<dyn RunWater>)].map(|water| {
            let mountains =
                Mountains::grow_until(area.clone(), &map, None, water, &|| false).unwrap();
            let mut after = map.snapshot();
            after.mountains(&mountains);
            let levels =
                (0..SIDE * SIDE).map(|k| after.get(0, (k % SIDE) as i64, (k / SIDE) as i64));
            levels.collect::<Vec<u16>>()
        });
        assert!(!gpu.failed());
        assert!(cpu == on_gpu, "seed {seed}");
    }
}

/// The times of a draft and of a last build of a range of 830 km.
#[test]
#[ignore = "manual"]
fn manual_times_of_mountains_with_particles() {
    let map = Heightmap::new(8192, Elevation::default().level(200.0));
    let gpu = gpu_particles();
    let ring = [(-1.0, -1.0), (6.5, -1.0), (6.5, 1.0), (-1.0, 1.0)];
    for draft in [true, false] {
        let area = MountainArea {
            rings: vec![ring.map(|(lon, lat)| lonlat_to_dir(lon, lat)).to_vec()],
            anchor: lonlat_to_dir(0.0, 0.0),
            height_m: 3000.0,
            world_km: 6371.0,
            seed: 1,
            limits: Limits::default(),
            plateau: 0.0,
            basins: 0.0,
            valleys: 0.3,
            variance: 0.5,
            divide: 0.5,
            rock: None,
            water: Some(MountainWater {
                settings: ParticleSettings::default(),
                draft,
            }),
        };
        for (name, water) in [
            ("cpu", None),
            ("gpu", Some(gpu.clone() as Arc<dyn RunWater>)),
        ] {
            for _ in 0..2 {
                let begin = std::time::Instant::now();
                Mountains::grow_until(area.clone(), &map, None, water.clone(), &|| false).unwrap();
                println!("draft {draft}, {name}: {:?}", begin.elapsed());
            }
        }
    }
}
