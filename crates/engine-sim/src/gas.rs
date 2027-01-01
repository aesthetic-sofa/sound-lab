//! The gas: fresh charge and burnt gas mixed, each ideal, with a heat
//! capacity that rises with the temperature.
//!
//! The mix is told by one number, `y`, the burnt gas's share of the
//! mass. The heat capacity at constant volume is a parabola in the
//! temperature, fitted from 250 to 3000 K; the energy is its integral,
//! so the same function serves the pipes and the cylinders and nothing
//! is lost where they meet.

/// A number the pipes are reckoned in: double for a render, single for
/// a preview that has to keep up with the ear.
pub trait Real:
    Copy + PartialOrd + Send + Sync + 'static
    + std::ops::Add<Output = Self> + std::ops::Sub<Output = Self> + std::ops::Mul<Output = Self> + std::ops::Div<Output = Self>
    + std::ops::AddAssign + std::ops::SubAssign + std::ops::MulAssign
{
    fn of(v: f64) -> Self;
    fn f64(self) -> f64;
    fn sqrt(self) -> Self;
    fn abs(self) -> Self;
    fn min(self, other: Self) -> Self;
    fn max(self, other: Self) -> Self;
}

macro_rules! real {
    ($t:ty) => {
        impl Real for $t {
            #[inline(always)]
            fn of(v: f64) -> Self { v as $t }
            #[inline(always)]
            fn f64(self) -> f64 { self as f64 }
            #[inline(always)]
            fn sqrt(self) -> Self { self.sqrt() }
            #[inline(always)]
            fn abs(self) -> Self { self.abs() }
            #[inline(always)]
            fn min(self, other: Self) -> Self { if self < other { self } else { other } }
            #[inline(always)]
            fn max(self, other: Self) -> Self { if self > other { self } else { other } }
        }
    };
}
real!(f32);
real!(f64);

/// The gas constant (J/kg/K) of the charge and the burnt gas alike: air's
/// is 287.1, what burns to lean leaves 288 to 289.
pub const R: f64 = 287.6;

/// The heat capacity's parabola (J/kg/K): a + b T + c T^2.
#[derive(Clone, Copy, Debug)]
pub struct Gas<T = f64> {
    pub a: T,
    pub b: T,
    pub c: T,
}

/// Air: 717, 860, 980 J/kg/K at 300, 1000, 2000 K.
pub const FRESH: Gas = Gas { a: 640.0, b: 0.27, c: -5.0e-5 };
/// What a lean flame leaves (about 1.2 times the air it needs): 749,
/// 928, 1087 J/kg/K at 300, 1000, 2000 K.
pub const BURNT: Gas = Gas { a: 655.0, b: 0.33, c: -5.7e-5 };

impl<T: Real> Gas<T> {
    #[inline(always)]
    pub fn mix(y: T) -> Self {
        let between = |fresh: f64, burnt: f64| T::of(fresh) + y * T::of(burnt - fresh);
        Self { a: between(FRESH.a, BURNT.a), b: between(FRESH.b, BURNT.b), c: between(FRESH.c, BURNT.c) }
    }

    #[inline(always)]
    pub fn cv(&self, t: T) -> T {
        self.a + t * (self.b + t * self.c)
    }

    #[inline(always)]
    pub fn cp(&self, t: T) -> T {
        self.cv(t) + T::of(R)
    }

    #[inline(always)]
    pub fn gamma(&self, t: T) -> T {
        T::of(1.0) + T::of(R) / self.cv(t)
    }

    /// Internal energy (J/kg), nought at 0 K.
    #[inline(always)]
    pub fn energy(&self, t: T) -> T {
        t * (self.a + t * (T::of(0.5) * self.b + t * T::of(1.0 / 3.0) * self.c))
    }

    #[inline(always)]
    pub fn enthalpy(&self, t: T) -> T {
        self.energy(t) + T::of(R) * t
    }

    /// The temperature of an energy, by two steps of Newton's from a
    /// temperature near it (the last one known; both by the slope there).
    #[inline(always)]
    pub fn temperature(&self, energy: T, near: T) -> T {
        let slope = T::of(1.0) / self.cv(near);
        let t = near - (self.energy(near) - energy) * slope;
        t - (self.energy(t) - energy) * slope
    }

    #[inline(always)]
    pub fn sound(&self, t: T) -> T {
        (self.gamma(t) * T::of(R) * t).sqrt()
    }
}

/// `x` to the power `y`, for an `x` over nought and no stranger than
/// these gases' ratios make it: the library's own takes eight times as
/// long here, and the valves ask for it every step.
#[inline(always)]
pub fn power(x: f64, y: f64) -> f64 {
    // The logarithm: the mantissa brought to within a root of two of one, then the series of its half angle's.
    let bits = x.to_bits();
    let shift = (bits.wrapping_sub(0x3FE6_A09E_667F_3BCD) as i64) >> 52;
    let m = f64::from_bits(bits.wrapping_sub((shift << 52) as u64));
    let s = (m - 1.0) / (m + 1.0);
    let q = s * s;
    let series = 1.0 + q * (1.0 / 3.0 + q * (0.2 + q * (1.0 / 7.0 + q * (1.0 / 9.0 + q * (1.0 / 11.0 + q / 13.0)))));
    let z = y * (shift as f64 * std::f64::consts::LN_2 + 2.0 * s * series);
    // And back: whole powers of two apart, the rest by its series.
    let k = (z * std::f64::consts::LOG2_E + 0.5).floor();
    let r = z - k * std::f64::consts::LN_2;
    let e = 1.0 + r * (1.0 + r * (0.5 + r * (1.0 / 6.0 + r * (1.0 / 24.0 + r * (1.0 / 120.0 + r * (1.0 / 720.0 + r * (1.0 / 5040.0 + r * (1.0 / 40_320.0 + r / 362_880.0))))))));
    e * f64::from_bits(((k as i64 + 1023) << 52) as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn our_power_is_the_library_s() {
        for x in [0.05, 0.3, 0.52, 0.7071, 0.99, 1.0, 1.3, 1.5, 9.0, 40.0] {
            for y in [0.25, 0.7143, 1.0 / 1.3, 3.5, 4.33, -0.8] {
                let (ours, theirs) = (power(x, y), f64::powf(x, y));
                assert!((ours / theirs - 1.0).abs() < 1e-10, "{x} to the {y}: {ours}, not {theirs}");
            }
        }
    }

    #[test]
    fn energy_and_temperature_are_each_other_s_inverse() {
        for y in [0.0, 0.4, 1.0] {
            let g = Gas::mix(y);
            for t in [250.0, 400.0, 900.0, 1600.0, 2600.0] {
                let back = g.temperature(g.energy(t), t * 1.02);
                assert!((back / t - 1.0).abs() < 1e-5, "{t} came back as {back}");
            }
        }
    }

    #[test]
    fn air_is_air() {
        assert!((FRESH.gamma(300.0) - 1.400).abs() < 0.003);
        assert!((FRESH.sound(293.15) - 343.2).abs() < 1.2);
        assert!((BURNT.gamma(1100.0) - 1.305).abs() < 0.01);
    }
}
