//! A complex fast Fourier transform of a power of two, in one and two
//! dimensions.

use std::ops::{Add, Mul, Sub};

/// A complex number.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Complex {
    pub re: f32,
    pub im: f32,
}

impl Complex {
    pub const ZERO: Complex = Complex { re: 0.0, im: 0.0 };

    pub fn new(re: f32, im: f32) -> Complex {
        Complex { re, im }
    }

    pub fn conj(self) -> Complex {
        Complex::new(self.re, -self.im)
    }

    pub fn scale(self, s: f32) -> Complex {
        Complex::new(self.re * s, self.im * s)
    }

    /// The quotient of `self` over `d`.
    pub fn over(self, d: Complex) -> Complex {
        let n = d.re * d.re + d.im * d.im;
        (self * d.conj()).scale(1.0 / n)
    }
}

impl Add for Complex {
    type Output = Complex;
    fn add(self, o: Complex) -> Complex {
        Complex::new(self.re + o.re, self.im + o.im)
    }
}

impl Sub for Complex {
    type Output = Complex;
    fn sub(self, o: Complex) -> Complex {
        Complex::new(self.re - o.re, self.im - o.im)
    }
}

impl Mul for Complex {
    type Output = Complex;
    fn mul(self, o: Complex) -> Complex {
        Complex::new(
            self.re * o.re - self.im * o.im,
            self.re * o.im + self.im * o.re,
        )
    }
}

/// The tables of a transform of `n` points, `n` a power of two.
#[derive(Clone, Debug)]
pub struct Fft {
    n: usize,
    /// `exp(-2πik/n)` for `k < n/2`.
    twiddles: Vec<Complex>,
    /// The bit-reversed index of each point.
    reversed: Vec<u32>,
}

impl Fft {
    pub fn new(n: usize) -> Fft {
        assert!(
            n.is_power_of_two(),
            "the size of a transform is a power of two"
        );
        let bits = n.trailing_zeros();
        let twiddles = (0..n / 2)
            .map(|k| {
                let a = -2.0 * std::f64::consts::PI * k as f64 / n as f64;
                Complex::new(a.cos() as f32, a.sin() as f32)
            })
            .collect();
        let reversed = (0..n as u32)
            .map(|i| {
                if bits == 0 {
                    0
                } else {
                    i.reverse_bits() >> (32 - bits)
                }
            })
            .collect();
        Fft {
            n,
            twiddles,
            reversed,
        }
    }

    pub fn len(&self) -> usize {
        self.n
    }

    pub fn is_empty(&self) -> bool {
        self.n == 0
    }

    pub fn heap_bytes(&self) -> u64 {
        (self.twiddles.capacity() * 8 + self.reversed.capacity() * 4) as u64
    }

    /// The transform of `data` in place: forward with the sign −1 in the
    /// exponent, and inverse with +1 and no scale.
    pub fn transform(&self, data: &mut [Complex], inverse: bool) {
        let n = self.n;
        debug_assert_eq!(data.len(), n);
        for i in 0..n {
            let j = self.reversed[i] as usize;
            if j > i {
                data.swap(i, j);
            }
        }
        let mut len = 2;
        while len <= n {
            let half = len / 2;
            let step = n / len;
            for start in (0..n).step_by(len) {
                for k in 0..half {
                    let w = self.twiddles[k * step];
                    let w = if inverse { w.conj() } else { w };
                    let a = data[start + k];
                    let b = data[start + k + half] * w;
                    data[start + k] = a + b;
                    data[start + k + half] = a - b;
                }
            }
            len *= 2;
        }
    }

    /// The transform of an `n` by `n` grid in place, row by row and then
    /// column by column. `column` is scratch of `n` points.
    pub fn transform_2d(&self, data: &mut [Complex], column: &mut Vec<Complex>, inverse: bool) {
        let n = self.n;
        debug_assert_eq!(data.len(), n * n);
        for row in data.chunks_exact_mut(n) {
            self.transform(row, inverse);
        }
        column.resize(n, Complex::ZERO);
        for x in 0..n {
            for y in 0..n {
                column[y] = data[y * n + x];
            }
            self.transform(column, inverse);
            for y in 0..n {
                data[y * n + x] = column[y];
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dft(data: &[Complex]) -> Vec<Complex> {
        let n = data.len();
        (0..n)
            .map(|k| {
                let mut s = (0.0f64, 0.0f64);
                for (j, d) in data.iter().enumerate() {
                    let a = -2.0 * std::f64::consts::PI * (k * j) as f64 / n as f64;
                    s.0 += d.re as f64 * a.cos() - d.im as f64 * a.sin();
                    s.1 += d.re as f64 * a.sin() + d.im as f64 * a.cos();
                }
                Complex::new(s.0 as f32, s.1 as f32)
            })
            .collect()
    }

    #[test]
    fn matches_the_direct_transform_and_inverts() {
        let n = 16;
        let fft = Fft::new(n);
        let data: Vec<Complex> = (0..n)
            .map(|i| Complex::new((i as f32 * 0.7).sin(), (i as f32 * 1.3).cos()))
            .collect();
        let mut fast = data.clone();
        fft.transform(&mut fast, false);
        for (a, b) in fast.iter().zip(dft(&data)) {
            assert!((a.re - b.re).abs() < 1e-4 && (a.im - b.im).abs() < 1e-4);
        }
        fft.transform(&mut fast, true);
        for (a, b) in fast.iter().zip(&data) {
            let a = a.scale(1.0 / n as f32);
            assert!((a.re - b.re).abs() < 1e-5 && (a.im - b.im).abs() < 1e-5);
        }
    }

    #[test]
    fn inverts_in_two_dimensions() {
        let n = 8;
        let fft = Fft::new(n);
        let data: Vec<Complex> = (0..n * n)
            .map(|i| Complex::new((i as f32 * 0.37).sin(), 0.0))
            .collect();
        let mut grid = data.clone();
        let mut column = Vec::new();
        fft.transform_2d(&mut grid, &mut column, false);
        fft.transform_2d(&mut grid, &mut column, true);
        for (a, b) in grid.iter().zip(&data) {
            assert!((a.re / (n * n) as f32 - b.re).abs() < 1e-5);
        }
    }
}
