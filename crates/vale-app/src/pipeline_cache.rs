//! The file of the compiled pipelines, so that the next start does not
//! compile them again. Only Vulkan has a pipeline cache in wgpu.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, PoisonError};

use eframe::egui_wgpu::RenderState;
use eframe::egui_wgpu::wgpu;
use vale_shell::compile;

use crate::build_info::BuildInfo;
use crate::gpu_info::GpuInfo;
use crate::log_file;

pub const FILE_NAME: &str = "pipelines.bin";

/// The start of each file, with the version of the layout.
const MAGIC: &[u8; 8] = b"VALEPLC1";

/// A larger file does not load, so the next save starts it again.
const MAX_LEN: usize = 64 << 20;

/// The file: the magic, the length and the text of `identity`, the length
/// and the checksum of `data`, and `data`.
pub fn encode(identity: &str, data: &[u8]) -> Vec<u8> {
    let mut file = Vec::with_capacity(data.len() + identity.len() + 24);
    file.extend_from_slice(MAGIC);
    file.extend_from_slice(&(identity.len() as u32).to_le_bytes());
    file.extend_from_slice(identity.as_bytes());
    file.extend_from_slice(&(data.len() as u64).to_le_bytes());
    file.extend_from_slice(&checksum(data).to_le_bytes());
    file.extend_from_slice(data);
    file
}

/// The data of a file. `None`: the file is damaged, or it is of another
/// identity.
pub fn decode<'a>(identity: &str, file: &'a [u8]) -> Option<&'a [u8]> {
    let rest = file.strip_prefix(MAGIC)?;
    let (len, rest) = rest.split_first_chunk::<4>()?;
    let (found, rest) = rest.split_at_checked(u32::from_le_bytes(*len) as usize)?;
    let (len, rest) = rest.split_first_chunk::<8>()?;
    let (sum, data) = rest.split_first_chunk::<4>()?;
    let whole = found == identity.as_bytes()
        && u64::from_le_bytes(*len) == data.len() as u64
        && u32::from_le_bytes(*sum) == checksum(data);
    whole.then_some(data)
}

fn checksum(data: &[u8]) -> u32 {
    let mut crc = flate2::Crc::new();
    crc.update(data);
    crc.sum()
}

/// The GPU, the driver, and the build. The pipelines of another one do not
/// load.
pub fn identity(info: &wgpu::AdapterInfo) -> String {
    format!(
        "{}, vendor {:x}, device {:x}, {}",
        GpuInfo::new(info).log_line(),
        info.vendor,
        info.device,
        BuildInfo::current().line()
    )
}

struct Saver {
    path: PathBuf,
    identity: String,
    cache: wgpu::PipelineCache,
    /// The length and the checksum of the data in the file.
    saved: Mutex<Option<(usize, u32)>>,
}

static SAVER: OnceLock<Saver> = OnceLock::new();

/// Makes the pipeline cache of a device, with the data of a file. `None`:
/// the device has no pipeline cache.
pub fn load(
    device: &wgpu::Device,
    identity: &str,
    path: &Path,
) -> Option<(wgpu::PipelineCache, usize)> {
    if !device.features().contains(wgpu::Features::PIPELINE_CACHE) {
        return None;
    }
    let file = std::fs::read(path).unwrap_or_default();
    let data = decode(identity, &file).filter(|data| data.len() <= MAX_LEN);
    let descriptor = wgpu::PipelineCacheDescriptor {
        label: Some("pipelines"),
        data,
        fallback: true,
    };
    // SAFETY: the data comes from `PipelineCache::get_data` of the same GPU
    // and driver, and its checksum is right.
    let cache = unsafe { device.create_pipeline_cache(&descriptor) };
    Some((cache, data.map_or(0, <[u8]>::len)))
}

/// Loads the file in the folder `dir`, and makes each compile of the device
/// use it. It comes before the first compile.
pub fn install(render_state: &RenderState, dir: Option<PathBuf>) {
    let Some(path) = dir.map(|dir| dir.join(FILE_NAME)) else {
        return;
    };
    let identity = identity(&render_state.adapter.get_info());
    let Some((cache, len)) = load(&render_state.device, &identity, &path) else {
        log_file::write("pipeline cache: none on this device");
        return;
    };
    log_file::write(&format!("pipeline cache: loaded {len} bytes"));
    compile::set_cache(&render_state.device, cache.clone());
    let _ = SAVER.set(Saver {
        path,
        identity,
        cache,
        saved: Mutex::new(None),
    });
}

/// Writes the pipelines to the file, if they changed after the last save.
/// The compile threads call it.
pub fn save() {
    let Some(saver) = SAVER.get() else {
        return;
    };
    // One thread writes at a time.
    let mut saved = saver.saved.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(data) = saver.cache.get_data() else {
        return;
    };
    let state = Some((data.len(), checksum(&data)));
    if *saved == state {
        return;
    }
    match write(&saver.path, &encode(&saver.identity, &data)) {
        Ok(()) => *saved = state,
        Err(error) => log_file::write(&format!("pipeline cache: not saved: {error}")),
    }
}

/// Writes a new file and then puts it in the place of the old one, so that
/// a stop of the app leaves a whole file.
fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let new = path.with_extension("new");
    std::fs::write(&new, bytes)?;
    std::fs::rename(&new, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_gives_its_data_back() {
        let file = encode("gpu a", b"pipelines");
        assert_eq!(decode("gpu a", &file), Some(&b"pipelines"[..]));
        assert_eq!(decode("gpu a", &encode("gpu a", b"")), Some(&b""[..]));
    }

    #[test]
    fn a_file_of_another_gpu_driver_or_build_gives_nothing() {
        let file = encode("gpu a, driver 1", b"pipelines");
        assert_eq!(decode("gpu a, driver 2", &file), None);
        assert_eq!(decode("gpu a", &file), None);
    }

    #[test]
    fn a_damaged_file_gives_nothing() {
        let file = encode("gpu a", b"pipelines");
        for len in 0..file.len() {
            assert_eq!(decode("gpu a", &file[..len]), None, "{len} bytes");
        }
        for at in 0..file.len() {
            let mut file = file.clone();
            file[at] ^= 1;
            assert_eq!(decode("gpu a", &file), None, "byte {at}");
        }
        let mut longer = file.clone();
        longer.push(0);
        assert_eq!(decode("gpu a", &longer), None);
    }
}
