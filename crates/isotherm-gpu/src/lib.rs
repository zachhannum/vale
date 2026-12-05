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

    #[test]
    fn each_kernel_fits_the_storage_buffers_that_the_device_asks_for() {
        for source in [preview::model::MODEL_WGSL, preview::solve::SOLVE_WGSL] {
            let module = naga::front::wgsl::parse_str(source).unwrap();
            let info = naga::valid::Validator::new(
                naga::valid::ValidationFlags::all(),
                naga::valid::Capabilities::empty(),
            )
            .validate(&module)
            .unwrap();
            for (i, entry) in module.entry_points.iter().enumerate() {
                let used = info.get_entry_point(i);
                let count = (module.global_variables.iter())
                    .filter(|(h, g)| {
                        matches!(g.space, naga::AddressSpace::Storage { .. })
                            && !used[*h].is_empty()
                    })
                    .count();
                assert!(
                    count <= device::MAX_STORAGE_BUFFERS as usize,
                    "{}: {count}",
                    entry.name
                );
            }
        }
    }
}
