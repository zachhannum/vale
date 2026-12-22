//! The GPU adapter in use, for the Settings page and for a bug report.

use eframe::egui_wgpu::wgpu::{AdapterInfo, Backend};

/// The text of a value that the GPU does not give.
const UNKNOWN: &str = "Unknown";

/// The names of the adapter in use.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GpuInfo {
    pub name: String,
    pub driver: String,
    pub backend: &'static str,
}

impl GpuInfo {
    pub fn new(info: &AdapterInfo) -> GpuInfo {
        // Some backends give the version of the driver in only one of the
        // two texts, and the text of an Android driver has line breaks.
        let driver = format!("{} {}", info.driver, info.driver_info);
        let driver: Vec<&str> = driver.split_whitespace().collect();
        GpuInfo {
            name: or_unknown(info.name.trim()),
            driver: or_unknown(&driver.join(" ")),
            backend: backend_name(info.backend),
        }
    }

    /// The text for a bug report, with one value on each line.
    pub fn report(&self) -> String {
        format!(
            "GPU: {}\nDriver: {}\nBackend: {}",
            self.name, self.driver, self.backend
        )
    }
}

impl Default for GpuInfo {
    fn default() -> GpuInfo {
        GpuInfo {
            name: UNKNOWN.to_owned(),
            driver: UNKNOWN.to_owned(),
            backend: UNKNOWN,
        }
    }
}

fn or_unknown(text: &str) -> String {
    let text = if text.is_empty() { UNKNOWN } else { text };
    text.to_owned()
}

fn backend_name(backend: Backend) -> &'static str {
    match backend {
        Backend::Vulkan => "Vulkan",
        Backend::Metal => "Metal",
        Backend::Dx12 => "DirectX 12",
        Backend::Gl => "OpenGL",
        Backend::Noop | Backend::BrowserWebGpu => UNKNOWN,
    }
}

#[cfg(test)]
mod tests {
    use eframe::egui_wgpu::wgpu::DeviceType;

    use super::*;

    #[test]
    fn the_report_has_the_gpu_the_driver_and_the_backend() {
        let mut info = AdapterInfo::new(DeviceType::DiscreteGpu, Backend::Dx12);
        info.name = "GeForce GTX 1080".to_owned();
        info.driver_info = "32.0.15".to_owned();
        assert_eq!(
            GpuInfo::new(&info).report(),
            "GPU: GeForce GTX 1080\nDriver: 32.0.15\nBackend: DirectX 12"
        );
        info.driver = "NVIDIA".to_owned();
        assert_eq!(GpuInfo::new(&info).driver, "NVIDIA 32.0.15");
        info.driver.clear();
        info.driver_info.clear();
        assert_eq!(GpuInfo::new(&info).driver, UNKNOWN);
    }
}
