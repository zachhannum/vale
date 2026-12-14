//! The timer with a device that has no timestamp queries.

use tracing_subscriber::layer::SubscriberExt;

/// A layer that enables all events, so that `pass` passes its first check.
struct All;
impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for All {}

#[test]
fn pass_is_none_without_install() {
    let _trace = tracing::subscriber::set_default(tracing_subscriber::registry().with(All));
    let (device, queue) = wgpu::Device::noop(&wgpu::DeviceDescriptor::default());
    assert!(vale_gpu_time::pass(&device, "globe").is_none());
    // The device has no timestamp queries, so `install` does nothing.
    vale_gpu_time::install(&device, &queue);
    assert!(!vale_gpu_time::supported());
    assert!(vale_gpu_time::pass(&device, "globe").is_none());
}
