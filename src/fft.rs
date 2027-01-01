//! A radix 2 FFT, and the magnitude spectrum of a windowed frame.

pub struct Fft {
    n: usize,
    cos: Vec<f32>,
    sin: Vec<f32>,
    rev: Vec<u32>,
}

impl Fft {
    pub fn new(n: usize) -> Self {
        assert!(n.is_power_of_two());
        let bits = n.trailing_zeros();
        Self {
            n,
            cos: (0..n / 2).map(|k| (2.0 * std::f64::consts::PI * k as f64 / n as f64).cos() as f32).collect(),
            sin: (0..n / 2).map(|k| (2.0 * std::f64::consts::PI * k as f64 / n as f64).sin() as f32).collect(),
            rev: (0..n as u32).map(|k| k.reverse_bits() >> (32 - bits)).collect(),
        }
    }

    pub fn forward(&self, re: &mut [f32], im: &mut [f32]) {
        let n = self.n;
        for k in 0..n {
            let r = self.rev[k] as usize;
            if r > k {
                re.swap(k, r);
                im.swap(k, r);
            }
        }
        let mut len = 2;
        while len <= n {
            let (half, step) = (len / 2, n / len);
            for start in (0..n).step_by(len) {
                for k in 0..half {
                    let (c, s) = (self.cos[k * step], -self.sin[k * step]);
                    let (a, b) = (start + k, start + k + half);
                    let (xr, xi) = (re[b] * c - im[b] * s, re[b] * s + im[b] * c);
                    (re[b], im[b]) = (re[a] - xr, im[a] - xi);
                    (re[a], im[a]) = (re[a] + xr, im[a] + xi);
                }
            }
            len *= 2;
        }
    }
}

pub fn hann(n: usize) -> Vec<f32> {
    (0..n).map(|k| (0.5 - 0.5 * (2.0 * std::f64::consts::PI * k as f64 / n as f64).cos()) as f32).collect()
}

/// Magnitude spectra of `x`: frames of `window` samples every `hop`,
/// centred on `k * hop`, zero padded to `n`. Each frame has `n / 2` bins.
pub fn spectra(x: &[f32], window: usize, hop: usize, n: usize) -> Vec<Vec<f32>> {
    let fft = Fft::new(n);
    let w = hann(window);
    let frames = x.len() / hop;
    let (mut re, mut im) = (vec![0.0f32; n], vec![0.0f32; n]);
    let mut out = Vec::with_capacity(frames);
    for f in 0..frames {
        re.fill(0.0);
        im.fill(0.0);
        let from = (f * hop) as isize - (window / 2) as isize;
        for k in 0..window {
            let at = from + k as isize;
            if at >= 0 && (at as usize) < x.len() {
                re[k] = x[at as usize] * w[k];
            }
        }
        fft.forward(&mut re, &mut im);
        out.push((0..n / 2).map(|k| (re[k] * re[k] + im[k] * im[k]).sqrt()).collect());
    }
    out
}
