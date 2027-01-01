//! From the pipes' step rate to the sound's: a low-pass that lets what
//! the ear hears through and nothing that would fold back onto it, then
//! one value in so many.

#[derive(Clone)]
pub struct Thin {
    every: usize,
    taps: Vec<f64>,
    past: Vec<f64>,
    at: usize,
}

impl Thin {
    /// Half a filter's length, in samples of the sound: what it keeps
    /// back.
    pub const LAG: usize = 16;

    pub fn new(every: usize) -> Self {
        let half = Self::LAG * every;
        let n = 2 * half + 1;
        // (A sine's cardinal under Kaiser's window: -6 dB at 0.48 of the sound's rate, 80 dB down by 0.56.)
        let edge = 0.48 / every as f64;
        let bessel = |x: f64| { let (mut sum, mut term) = (1.0, 1.0); for k in 1..30 { term *= (0.5 * x / k as f64).powi(2); sum += term; } sum };
        let mut taps: Vec<f64> = (0..n)
            .map(|k| {
                let x = k as f64 - half as f64;
                let s = if x == 0.0 { 2.0 * edge } else { (2.0 * std::f64::consts::PI * edge * x).sin() / (std::f64::consts::PI * x) };
                s * bessel(8.0 * (1.0 - (x / (half as f64 + 1.0)).powi(2)).sqrt()) / bessel(8.0)
            })
            .collect();
        let sum: f64 = taps.iter().sum();
        taps.iter_mut().for_each(|t| *t /= sum);
        // (The past is kept twice over, so that it always lies in one piece.)
        Self { every, past: vec![0.0; 2 * n], taps, at: 0 }
    }

    #[inline(always)]
    pub fn put(&mut self, v: f64) {
        let n = self.taps.len();
        self.past[self.at] = v;
        self.past[self.at + n] = v;
        self.at = (self.at + 1) % n;
    }

    /// The filtered value now: asked for once in `every` puts.
    #[inline(always)]
    pub fn take(&self) -> f64 {
        debug_assert!(self.every > 0);
        let past = &self.past[self.at..self.at + self.taps.len()];
        self.taps.iter().zip(past).map(|(t, p)| t * p).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_heard_passes_and_what_would_fold_does_not() {
        for every in [2, 8] {
            for (f, low, high) in [(1_000.0, 0.999, 1.001), (18_000.0, 0.98, 1.02), (30_000.0, 0.0, 2e-4)] {
                let mut t = Thin::new(every);
                let mut most: f64 = 0.0;
                for k in 0..400 * every {
                    t.put((2.0 * std::f64::consts::PI * f * k as f64 / (48_000.0 * every as f64)).sin());
                    if k % every == 0 && k > 100 * every {
                        most = most.max(t.take().abs());
                    }
                }
                assert!(most >= 0.97 * low && most <= high, "{every}, {f} Hz: {most}");
            }
        }
    }
}
