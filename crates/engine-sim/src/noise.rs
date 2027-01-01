//! Chance: the numbers drawn for what differs from cycle to cycle and
//! for the turbulence of a flow.

/// A generator of its own for each thing that needs one: two that shared
/// one would sound alike.
#[derive(Clone, Debug)]
pub struct Dice(u64);

impl Dice {
    pub fn new(seed: u64) -> Self {
        // (Seeds that lie close together are thrown far apart.)
        let mut z = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        Self((z ^ (z >> 31)) | 1)
    }

    /// Evenly from 0 to 1.
    #[inline(always)]
    pub fn even(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }

    /// Of mean nought and variance one, near enough to the bell (the sum
    /// of four even ones).
    #[inline(always)]
    pub fn normal(&mut self) -> f64 {
        (self.even() + self.even() + self.even() + self.even() - 2.0) * 3.0f64.sqrt()
    }
}

/// A flow's turbulence: noise of variance one under a frequency that goes
/// with the flow's speed over its width.
#[derive(Clone, Debug)]
pub struct Eddies {
    dice: Dice,
    slow: f64,
}

impl Eddies {
    pub fn new(seed: u64) -> Self {
        Self { dice: Dice::new(seed), slow: 0.0 }
    }

    /// The next, `dt` on, of a stream at `speed` (m/s), `width` (m) across.
    #[inline(always)]
    pub fn next(&mut self, speed: f64, width: f64, dt: f64) -> f64 {
        self.under(pace(speed, width), dt, 0.5)
    }

    /// The next, `dt` on, of noise under a `frequency` (Hz): white from
    /// `most` of what a step can tell.
    #[inline(always)]
    pub fn under(&mut self, frequency: f64, dt: f64, most: f64) -> f64 {
        let h = (std::f64::consts::PI * frequency * dt).clamp(1e-5, most);
        let keeps = (1.0 - h) / (1.0 + h);
        self.slow = keeps * self.slow + (1.0 - keeps * keeps).sqrt() * self.dice.normal();
        self.slow
    }
}

/// How often (Hz) the eddies pass of a stream at `speed` (m/s), `width`
/// (m) across.
#[inline(always)]
pub fn pace(speed: f64, width: f64) -> f64 {
    0.25 * speed.abs() / width
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eddies_are_as_strong_at_any_speed_and_step() {
        for (speed, dt) in [(50.0, 1e-6), (400.0, 1e-6), (400.0, 5e-6)] {
            let mut e = Eddies::new(3);
            let n = 400_000;
            let power = (0..n).map(|_| e.next(speed, 0.03, dt).powi(2)).sum::<f64>() / n as f64;
            assert!((power - 1.0).abs() < 0.25, "{speed} {dt}: {power}");
        }
    }
}
