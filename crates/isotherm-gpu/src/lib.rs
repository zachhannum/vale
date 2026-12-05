//! The wgpu compute shaders of the steps of `isotherm-sim`.

mod device;
pub mod engine;
pub mod preview;

pub use device::Gpu;
pub use engine::GpuModel;
pub use preview::GpuPreviewModel;

#[cfg(test)]
mod tests {
    use super::*;

    fn validate(source: &str) {
        let module = naga::front::wgsl::parse_str(source).unwrap();
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::empty(),
        )
        .validate(&module)
        .unwrap();
    }

    #[test]
    fn model_shader_is_valid() {
        validate(preview::model::MODEL_WGSL);
        validate(preview::solve::SOLVE_WGSL);
    }
}
