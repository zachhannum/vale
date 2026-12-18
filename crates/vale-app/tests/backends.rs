//! The backends of the window. `WGPU_BACKEND` is global, so one test sets
//! and clears it.

use eframe::egui_wgpu::wgpu::Backends;
use vale_app::trace::window_backends;

#[test]
fn windows_uses_dx12_unless_wgpu_backend_is_set() {
    let default = Backends::PRIMARY | Backends::GL;
    // SAFETY: this binary has one test, so no other thread reads the variable.
    unsafe { std::env::remove_var("WGPU_BACKEND") };
    assert_eq!(
        window_backends(true, default),
        Backends::DX12 | Backends::GL
    );
    assert_eq!(window_backends(false, default), default);

    unsafe { std::env::set_var("WGPU_BACKEND", "vulkan") };
    assert_eq!(window_backends(true, Backends::VULKAN), Backends::VULKAN);
    unsafe { std::env::remove_var("WGPU_BACKEND") };
}
