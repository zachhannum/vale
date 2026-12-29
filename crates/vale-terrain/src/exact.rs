//! Math that gives the same bits on each CPU and on the GPU.
//!
//! The functions of the platform and of a GPU round in their own ways. These
//! functions use only sums, products, and quotients, which round in one way.
//! `particles.wgsl` has the same functions.

/// The factors of the series of `log2`, for the powers 9, 7, 5, 3, and 1.
const LOG2: [f32; 5] = [0.320_598_9, 0.412_198_58, 0.577_078, 0.961_796_7, 2.885_39];

/// The factors of the series of `exp2`, from the power 7 down.
const EXP2: [f32; 8] = [
    1.525_273_4e-5,
    1.540_353e-4,
    1.333_355_8e-3,
    9.618_129e-3,
    5.550_411e-2,
    0.240_226_5,
    std::f32::consts::LN_2,
    1.0,
];

/// The logarithm to the base 2. `x` is above 0.
pub(crate) fn log2(x: f32) -> f32 {
    let bits = x.to_bits();
    // The mantissa goes from about 0.707 to 1.414, so the series is short.
    let up = (bits.wrapping_sub(0x3f35_04f3)) as i32 >> 23;
    let m = f32::from_bits(bits.wrapping_sub((up as u32) << 23));
    let t = (m - 1.0) / (m + 1.0);
    let square = t * t;
    let series = LOG2.iter().fold(0.0, |sum, k| sum * square + k);
    up as f32 + series * t
}

/// 2 to the power `x`. The result is 0 below the smallest normal number.
pub(crate) fn exp2(x: f32) -> f32 {
    if x < -126.0 {
        return 0.0;
    }
    let whole = (x + 0.5).floor();
    let f = x - whole;
    let series = EXP2.iter().fold(0.0, |sum, k| sum * f + k);
    series * f32::from_bits(((whole as i32 + 127) as u32) << 23)
}

/// 0 for a number that is too small to count. A GPU can round the smallest
/// numbers to 0, and a CPU does not.
pub(crate) fn flush(x: f32) -> f32 {
    if x.abs() < 1e-18 { 0.0 } else { x }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_powers_and_the_logarithms_are_near_the_functions_of_the_platform() {
        for k in 1..40_000 {
            let x = (k as f32 * 0.0007 - 14.0).exp();
            assert!((log2(x) - x.log2()).abs() < 4e-7 * (1.0 + x.log2().abs()));
            let x = k as f32 * 0.005 - 120.0;
            assert!((exp2(x) / x.exp2() - 1.0).abs() < 1e-6, "{x}");
        }
        assert_eq!((log2(1.0), log2(8.0), exp2(0.0)), (0.0, 3.0, 1.0));
        assert_eq!(exp2(-200.0), 0.0);
    }
}
