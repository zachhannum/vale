//! The backends of the window. `WGPU_BACKEND` is global, so one test sets
//! and clears it.

use eframe::egui_wgpu::wgpu::Backends;
use vale_app::settings::GraphicsBackend;
use vale_app::trace::window_backends;

#[test]
fn windows_uses_the_chosen_backend_unless_wgpu_backend_is_set() {
    let default = Backends::PRIMARY | Backends::GL;
    // SAFETY: this binary has one test, so no other thread reads the variable.
    unsafe { std::env::remove_var("WGPU_BACKEND") };
    for (chosen, backends) in [
        (GraphicsBackend::Automatic, Backends::DX12 | Backends::GL),
        (GraphicsBackend::Dx12, Backends::DX12),
        (GraphicsBackend::Vulkan, Backends::VULKAN),
        (GraphicsBackend::OpenGl, Backends::GL),
    ] {
        assert_eq!(window_backends(true, chosen, default), backends);
        assert_eq!(window_backends(false, chosen, default), default);
    }

    unsafe { std::env::set_var("WGPU_BACKEND", "vulkan") };
    for chosen in GraphicsBackend::ALL {
        assert_eq!(
            window_backends(true, chosen, Backends::VULKAN),
            Backends::VULKAN
        );
    }
    unsafe { std::env::remove_var("WGPU_BACKEND") };
}
