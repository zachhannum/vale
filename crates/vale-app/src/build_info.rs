//! The version, the build number, and the commit of the app, and the
//! platform and the device that it runs on.
//!
//! CI sets `VALE_BUILD` and `VALE_COMMIT` at build time. The Android build
//! also sets `VALE_VERSION`. A local build has the build number "dev".

use std::sync::OnceLock;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuildInfo {
    /// For example `0.1.456`.
    pub version: String,
    /// For example `2045`, or `dev` for a local build.
    pub build: String,
    /// The short commit hash, for example `abc1234`, or `unknown`.
    pub commit: String,
}

impl BuildInfo {
    /// The build of this app. On iOS, the version is the version of the
    /// bundle.
    pub fn current() -> &'static BuildInfo {
        static INFO: OnceLock<BuildInfo> = OnceLock::new();
        INFO.get_or_init(|| {
            let version = bundle_version()
                .or_else(|| option_env!("VALE_VERSION").map(str::to_string))
                .filter(|v| !v.is_empty())
                .unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_string());
            BuildInfo::new(
                version,
                option_env!("VALE_BUILD"),
                option_env!("VALE_COMMIT"),
            )
        })
    }

    /// A build with `build` and `commit` from the environment of the build.
    /// An empty value counts as no value.
    pub fn new(version: String, build: Option<&str>, commit: Option<&str>) -> BuildInfo {
        let build = build.map(str::trim).filter(|b| !b.is_empty());
        let commit = commit.map(str::trim).filter(|c| !c.is_empty());
        BuildInfo {
            version,
            build: build.unwrap_or("dev").to_string(),
            commit: commit.map_or("unknown".to_string(), |c| c.chars().take(7).collect()),
        }
    }

    /// One line with all three, for example
    /// `Vale 0.1.456, build 2045, commit abc1234`.
    pub fn line(&self) -> String {
        format!(
            "Vale {}, build {}, commit {}",
            self.version, self.build, self.commit
        )
    }
}

#[cfg(target_os = "ios")]
fn bundle_version() -> Option<String> {
    use objc2_foundation::{NSBundle, NSString, ns_string};
    let value = NSBundle::mainBundle()
        .objectForInfoDictionaryKey(ns_string!("CFBundleShortVersionString"))?;
    Some(value.downcast::<NSString>().ok()?.to_string())
}

#[cfg(not(target_os = "ios"))]
fn bundle_version() -> Option<String> {
    None
}

/// The system and its version, for example `iPadOS 18.2`, `macOS 15.1`, or
/// `Linux 6.8.0`.
pub fn platform() -> String {
    imp::platform()
}

/// The model of the device, for example `iPad14,1` or `MacBookPro18,3`.
/// It holds no name of the user.
pub fn device() -> String {
    imp::device()
        .map(|d| d.trim().to_string())
        .filter(|d| !d.is_empty())
        .unwrap_or_else(|| std::env::consts::ARCH.to_string())
}

#[cfg(unix)]
#[allow(dead_code)]
fn uname() -> Option<(String, String, String)> {
    // SAFETY: `utsname` is plain data, and `uname` fills it.
    let mut name: libc::utsname = unsafe { std::mem::zeroed() };
    if unsafe { libc::uname(&mut name) } != 0 {
        return None;
    }
    let text = |field: &[libc::c_char]| {
        // SAFETY: `uname` ends each field with a zero.
        unsafe { std::ffi::CStr::from_ptr(field.as_ptr()) }
            .to_string_lossy()
            .into_owned()
    };
    Some((
        text(&name.sysname),
        text(&name.release),
        text(&name.machine),
    ))
}

#[cfg(any(target_os = "macos", target_os = "ios"))]
#[allow(dead_code)]
fn sysctl(name: &std::ffi::CStr) -> Option<String> {
    let mut len = 0;
    // SAFETY: the first call gives the length, the second fills the buffer.
    unsafe {
        if libc::sysctlbyname(
            name.as_ptr(),
            std::ptr::null_mut(),
            &mut len,
            std::ptr::null_mut(),
            0,
        ) != 0
        {
            return None;
        }
        let mut buf = vec![0u8; len];
        if libc::sysctlbyname(
            name.as_ptr(),
            buf.as_mut_ptr().cast(),
            &mut len,
            std::ptr::null_mut(),
            0,
        ) != 0
        {
            return None;
        }
        buf.truncate(len);
        let text = std::ffi::CStr::from_bytes_until_nul(&buf).ok()?;
        Some(text.to_string_lossy().into_owned())
    }
}

#[cfg(target_os = "ios")]
mod imp {
    use objc2_ui_kit::UIDevice;

    pub fn platform() -> String {
        if let Some(mtm) = objc2::MainThreadMarker::new() {
            let device = UIDevice::currentDevice(mtm);
            return format!("{} {}", device.systemName(), device.systemVersion());
        }
        let version = super::sysctl(c"kern.osproductversion").unwrap_or_default();
        format!("iOS {version}")
    }

    pub fn device() -> Option<String> {
        if let Ok(model) = std::env::var("SIMULATOR_MODEL_IDENTIFIER") {
            return Some(format!("{model} simulator"));
        }
        super::uname().map(|(_, _, machine)| machine)
    }
}

#[cfg(target_os = "macos")]
mod imp {
    pub fn platform() -> String {
        let version = super::sysctl(c"kern.osproductversion").unwrap_or_default();
        format!("macOS {version}")
    }

    pub fn device() -> Option<String> {
        super::sysctl(c"hw.model")
    }
}

#[cfg(target_os = "android")]
mod imp {
    fn property(name: &std::ffi::CStr) -> Option<String> {
        let mut buf = [0 as libc::c_char; libc::PROP_VALUE_MAX as usize];
        // SAFETY: the buffer has the largest length of a property value.
        let len = unsafe { libc::__system_property_get(name.as_ptr(), buf.as_mut_ptr()) };
        if len <= 0 {
            return None;
        }
        // SAFETY: the function ends the value with a zero.
        let text = unsafe { std::ffi::CStr::from_ptr(buf.as_ptr()) };
        Some(text.to_string_lossy().into_owned())
    }

    pub fn platform() -> String {
        let version = property(c"ro.build.version.release").unwrap_or_default();
        format!("Android {version}")
    }

    pub fn device() -> Option<String> {
        let maker = property(c"ro.product.manufacturer").unwrap_or_default();
        let model = property(c"ro.product.model")?;
        Some(format!("{maker} {model}"))
    }
}

#[cfg(all(
    unix,
    not(any(target_os = "macos", target_os = "ios", target_os = "android"))
))]
mod imp {
    pub fn platform() -> String {
        match super::uname() {
            Some((system, release, _)) => format!("{system} {release}"),
            None => std::env::consts::OS.to_string(),
        }
    }

    pub fn device() -> Option<String> {
        std::fs::read_to_string("/sys/class/dmi/id/product_name")
            .ok()
            .or_else(|| super::uname().map(|(_, _, machine)| machine))
    }
}

#[cfg(windows)]
mod imp {
    pub fn platform() -> String {
        "Windows".to_string()
    }

    pub fn device() -> Option<String> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_local_build_has_the_build_number_dev() {
        let info = BuildInfo::new("0.1.0".into(), None, Some(""));
        assert_eq!(info.build, "dev");
        assert_eq!(info.commit, "unknown");
        assert_eq!(info.line(), "Vale 0.1.0, build dev, commit unknown");
    }

    #[test]
    fn the_commit_is_short() {
        let info = BuildInfo::new("0.1.456".into(), Some("2045"), Some("abc1234def5678"));
        assert_eq!(info.line(), "Vale 0.1.456, build 2045, commit abc1234");
    }

    #[test]
    fn the_platform_and_the_device_have_text() {
        assert!(!platform().trim().is_empty());
        assert!(!device().is_empty());
    }
}
