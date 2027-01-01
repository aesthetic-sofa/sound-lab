//! An open end: what the air outside does to a wave that reaches it.
//!
//! The wave comes back turned over, less what it gives away as sound, by
//! the reflection an unflanged pipe has. The ratio of polynomials here
//! follows Levine and Schwinger's exact one within 0.009 to ka = 3.5; hot
//! gas gives away more, as if the pipe were wider by (T/T0)^0.65, which
//! is within 0.03 of what Munt's theory and Rammal's measurements have.
//! It acts as a pressure at the mouth, over the air's, made of the wave
//! that arrives; nought for a steady flow.

use crate::ends::{opening, Face, Flux, Still};
use crate::gas::{Gas, R};

/// The reflection's polynomials in s = j ka: 1 + A s + A s2 over
/// 1 + B s + B s2 + B s3, turned over.
pub const A: [f64; 2] = [0.155840, 0.076187];
pub const B: [f64; 3] = [1.381242, 0.517960, 0.108197];

pub struct Mouth {
    area: f64,
    radius: f64,
    /// How freely the end takes flow in: its edge's discharge.
    edge: f64,
    dt: f64,
    t: f64,
    a: [f64; 3],
    b: [f64; 4],
    x: [f64; 3],
    y: [f64; 3],
    near: f64,
    /// The volume's flow outwards (m3/s), at the air's pressure.
    pub flow: f64,
}

impl Mouth {
    pub fn new(area: f64, edge: f64, dt: f64) -> Self {
        let mut m = Self { area, radius: (area / std::f64::consts::PI).sqrt(), edge, dt, t: 0.0, a: [0.0; 3], b: [0.0; 4], x: [0.0; 3], y: [0.0; 3], near: 0.0, flow: 0.0 };
        m.tune(298.0, 346.0, 298.0);
        m
    }

    /// The filter for a gas's temperature and speed of sound.
    fn tune(&mut self, t: f64, c: f64, air: f64) {
        let k = 2.0 * self.radius * (t / air).max(1.0).powf(0.65) / (c * self.dt);
        // (Each power of s becomes k (1 - z) / (1 + z), all over (1 + z) cubed.)
        let p = [[1.0, 3.0, 3.0, 1.0], [1.0, 1.0, -1.0, -1.0], [1.0, -1.0, -1.0, 1.0], [1.0, -3.0, 3.0, -1.0]];
        let of = |c: [f64; 4]| -> [f64; 4] { std::array::from_fn(|i| c[0] * p[0][i] + c[1] * k * p[1][i] + c[2] * k * k * p[2][i] + c[3] * k * k * k * p[3][i]) };
        // The pressure at the end against the wave that comes: one and the reflection together.
        let up = of([0.0, B[0] - A[0], B[1] - A[1], B[2]]);
        let down = of([1.0, B[0], B[1], B[2]]);
        self.t = t;
        self.b = up.map(|v| v / down[0]);
        self.a = std::array::from_fn(|i| down[i + 1] / down[0]);
    }

    /// Go on from where another end is, whose steps may be others: what its
    /// filter holds is read between its steps.
    pub fn follow(&mut self, other: &Mouth) {
        let step = self.dt / other.dt;
        let between = |held: &[f64; 3]| -> [f64; 3] {
            std::array::from_fn(|k| {
                let back = (k as f64 * step).min(2.0);
                let i = (back as usize).min(1);
                held[i] + (held[i + 1] - held[i]) * (back - i as f64)
            })
        };
        (self.x, self.y, self.near, self.flow) = (between(&other.x), between(&other.y), other.near, other.flow);
        // (The gas there is tuned to at the next step.)
        self.t = 1.0;
    }

    pub fn meet(&mut self, w: Face, air: Still, within: f64) -> Flux {
        let t = w.p / (w.rho * R);
        let gas = Gas::<f64>::mix(w.y);
        let gamma = gas.gamma(t);
        let c = (gamma * R * t).sqrt();
        if (t / self.t - 1.0).abs() > 0.03 {
            self.tune(t, c, air.t);
        }
        let wave = 0.5 * (w.p - air.p + w.rho * c * w.u);
        let past = self.b[1] * self.x[0] + self.b[2] * self.x[1] + self.b[3] * self.x[2] - self.a[0] * self.y[0] - self.a[1] * self.y[1] - self.a[2] * self.y[2];
        let over = self.b[0] * wave + past;
        self.x = [wave, self.x[0], self.x[1]];
        self.y = [over + 1e-20, self.y[0], self.y[1]];
        let outside = Still { p: (air.p + over).clamp(0.3 * air.p, 4.0 * air.p), ..air };
        let hole = if w.u > 0.0 { self.area } else { self.edge * self.area };
        let flux = opening(w, self.area, hole, outside, self.near, within);
        self.near = flux.p;
        // (What leaves, at rest and at the air's pressure: so much room it takes, however fast it came.)
        let still = if flux.mass >= 0.0 { t * (1.0 + 0.5 * (gamma - 1.0) * (w.u / c).powi(2)) } else { air.t };
        self.flow = flux.mass * R * still / air.p;
        flux
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cold_end_reflects_as_levine_and_schwinger_have_it() {
        // A weak tone sent at the end; what comes back is the end's pressure less what came.
        let (radius, rate) = (0.055f64, 192_000.0);
        let area = std::f64::consts::PI * radius * radius;
        let air = Still { p: 101_325.0, t: 293.15, y: 0.0 };
        let gas = Gas::<f64>::mix(0.0);
        let c = gas.sound(air.t);
        let rho = air.p / (R * air.t);
        for (ka, exact) in [(0.5, 0.89644), (1.0, 0.69510), (1.5, 0.50079), (2.0, 0.34618)] {
            let mut m = Mouth::new(area, 1.0, 1.0 / rate);
            m.tune(air.t, c, air.t);
            let omega = ka * c / radius;
            let (mut re, mut im, mut n) = (0.0, 0.0, 0.0);
            for k in 0..40_000 {
                let phase = omega * k as f64 / rate;
                let wave = 2.0 * phase.sin();
                // (The gas by the end, before it knows of the end: the wave alone.)
                let w = Face { rho: rho * (1.0 + wave / (gas.gamma(air.t) * air.p)), u: wave / (rho * c), p: air.p + wave, y: 0.0 };
                m.meet(w, air, 1e-9);
                if k > 20_000 {
                    let back = m.y[0] - wave;
                    (re, im, n) = (re + back * phase.sin(), im + back * phase.cos(), n + 1.0);
                }
            }
            let got = 2.0 * f64::hypot(re, im) / n / 2.0;
            assert!((got - exact).abs() < 0.02, "ka {ka}: {got} against {exact}");
        }
    }
}
