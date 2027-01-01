//! What happens at a pipe's end: a wall, a valve or a mouth onto gas at
//! rest, a flow forced from beyond.
//!
//! The gas arriving at the end is known (`Face`); what leaves along the
//! pipe again is one pressure wave. Whatever lies beyond, the state at
//! the end is the arriving one changed by a wave to some pressure p*,
//! and its speed there is u - f(p*) (Toro's function f: a shock's, which
//! a rarefaction down to a third of the pressure follows within 1 %).
//! Each kind of end is then one equation for p*.

use crate::gas::{power, Gas, R};

/// The gas at a pipe's end: its speed `u` counts outwards, from the pipe
/// into what lies beyond.
#[derive(Clone, Copy, Debug)]
pub struct Face {
    pub rho: f64,
    pub u: f64,
    pub p: f64,
    pub y: f64,
}

/// What goes through an end each second, outwards: mass, momentum (with
/// the pressure's push), energy, burnt mass. And the pressure at the end.
#[derive(Clone, Copy, Debug, Default)]
pub struct Flux {
    pub mass: f64,
    pub momentum: f64,
    pub energy: f64,
    pub burnt: f64,
    pub p: f64,
}

/// Gas at rest beyond an end.
#[derive(Clone, Copy, Debug)]
pub struct Still {
    pub p: f64,
    pub t: f64,
    pub y: f64,
}

/// An arriving state with what the wave's function needs of it.
struct Wave {
    gas: Gas,
    w: Face,
    gamma: f64,
    /// Toro's A and B.
    a: f64,
    b: f64,
}

impl Wave {
    #[inline(always)]
    fn new(w: Face) -> Self {
        let gas = Gas::<f64>::mix(w.y);
        let gamma = gas.gamma(w.p / (w.rho * R));
        Self { gas, w, gamma, a: 2.0 / ((gamma + 1.0) * w.rho), b: (gamma - 1.0) / (gamma + 1.0) * w.p }
    }

    /// The outward speed once a wave has brought the pressure to `p`.
    #[inline(always)]
    fn speed(&self, p: f64) -> f64 {
        self.w.u - (p - self.w.p) * (self.a / (p + self.b)).sqrt()
    }

    /// The pressure at which the gas stands still at the end.
    #[inline(always)]
    fn stop(&self) -> f64 {
        let u = self.w.u;
        let root = (u * u * u * u + 4.0 * self.a * u * u * (self.w.p + self.b)).sqrt();
        (self.w.p + (u * u + if u >= 0.0 { root } else { -root }) / (2.0 * self.a)).max(0.02 * self.w.p)
    }

    #[inline(always)]
    fn density(&self, p: f64) -> f64 {
        let x = p / self.w.p;
        if x > 0.7 {
            let g = (self.gamma - 1.0) / (self.gamma + 1.0);
            self.w.rho * (x + g) / (g * x + 1.0)
        } else {
            self.w.rho * power(x, 1.0 / self.gamma)
        }
    }
}

/// What a nozzle passes for each unit of area and of p0 / sqrt(R T0), at
/// a pressure ratio `x` (beyond over before), and how that changes with
/// `x`; choked under the critical.
#[inline(always)]
pub fn passes(x: f64, gamma: f64) -> (f64, f64) {
    if x >= 1.0 {
        return (0.0, -1.0);
    }
    // (The critical ratio, by a parabola: within 2e-5 of it from 1.2 to 1.45.)
    let critical = 0.887_830 - gamma * (0.345_382 - gamma * 0.063_255);
    let two = 2.0 * gamma / (gamma - 1.0);
    let steep = 0.9995;
    let at = x.clamp(critical, steep);
    let r = power(at, 1.0 / gamma);
    let flow = (two * r * (r - at)).max(1e-12).sqrt();
    if x <= critical {
        return (flow, 0.0);
    }
    // (Close to one the square root's slope has no end: a straight line over the last half thousandth.)
    if x > steep {
        return (flow * (1.0 - x) / (1.0 - steep), -flow / (1.0 - steep));
    }
    (flow, 0.5 * two * r * (2.0 * r / at - (gamma + 1.0)) / (gamma * flow))
}

/// The root of a function that falls from `lo` to `hi`: a step of
/// Newton's from `guess` (the function gives about what its slope is),
/// then by the slope between the last two tries. A step that would go
/// past a bound tries the bound itself, and then halves what is left.
#[inline(always)]
fn root(f: impl Fn(f64) -> (f64, f64), mut lo: f64, mut hi: f64, guess: f64, within: f64) -> f64 {
    let (lowest, highest) = (lo, hi);
    let mut x = guess.clamp(lo, hi);
    let (mut v, mut slope) = f(x);
    for _ in 0..30 {
        if v > 0.0 { lo = x } else { hi = x }
        let mut next = x - v / slope;
        if !(next > lo && next < hi) {
            next = if v > 0.0 && hi == highest && x != hi { hi } else if v <= 0.0 && lo == lowest && x != lo { lo } else { 0.5 * (lo + hi) };
        }
        if (next - x).abs() < within {
            return next;
        }
        let (w, _) = f(next);
        if (next == lowest && w <= 0.0) || (next == highest && w >= 0.0) {
            return next;
        }
        slope = (w - v) / (next - x);
        if slope >= 0.0 {
            slope = f64::MIN_POSITIVE;
        }
        (x, v) = (next, w);
    }
    x
}

/// A closed end.
#[inline(always)]
pub fn wall(w: Face, area: f64) -> Flux {
    let p = Wave::new(w).stop();
    Flux { mass: 0.0, momentum: p * area, energy: 0.0, burnt: 0.0, p }
}

/// An end that opens through `hole` (an effective area, no more than the
/// pipe's own) onto gas at rest: a valve onto a cylinder, a trumpet's
/// mouth in the plenum, a tailpipe's in the air.
///
/// Outwards the pipe's gas goes through the hole as through a nozzle and
/// its jet is lost beyond; inwards the still gas does, and its jet fills
/// the pipe at the pipe's own pressure (Benson's constant pressure).
/// `near`: the pressure the end had a step ago, where the search starts
/// (none: the pipe's); `within`: how near is near enough, as a share of
/// the pressure.
pub fn opening(w: Face, area: f64, hole: f64, beyond: Still, near: f64, within: f64) -> Flux {
    let near = if near > 0.0 { near } else { w.p };
    let hole = hole.min(0.999 * area);
    if hole < 1e-4 * area {
        return wall(w, area);
    }
    let wave = Wave::new(w);
    let stopped = wave.stop();
    if stopped > beyond.p {
        // Outwards.
        let gamma = wave.gamma;
        let share = gamma / (gamma - 1.0);
        let along = |p: f64| {
            let (u, rho) = (wave.speed(p).max(0.0), wave.density(p));
            (rho * u * area, u, rho)
        };
        let over = |p: f64| {
            let (mass, u, rho) = along(p);
            let c2 = gamma * p / rho;
            let c = c2.sqrt();
            let lift = 1.0 + 0.5 * (gamma - 1.0) * u * u / c2;
            let up = power(lift, share);
            let (p0, drive) = (p * up, hole * (rho * lift / p).sqrt());
            let x = beyond.p / p0;
            let (flow, slope) = passes(x, gamma);
            // (The pressure at rest rises with the pressure there, less what the slowing takes.)
            let rises = up * (1.0 - (u / c).min(0.95));
            (mass - drive * p0 * flow, area * (u / c - 1.0) / c - drive * (flow - x * slope) * rises)
        };
        // (More pressure left at the end: less speed up to it, and more driven through the hole.)
        let low = beyond.p.min(stopped).max(0.3 * w.p).min(stopped);
        let p = root(over, low, stopped, near, within * stopped);
        let (mass, u, rho) = along(p);
        let t = p / (rho * R);
        let energy = mass * (wave.gas.enthalpy(t) + 0.5 * u * u);
        Flux { mass, momentum: mass * u + p * area, energy, burnt: mass * w.y, p }
    } else {
        // Inwards.
        let gas = Gas::<f64>::mix(beyond.y);
        let (gamma, cp) = (gas.gamma(beyond.t), gas.cp(beyond.t));
        let drive = hole * beyond.p / (R * beyond.t).sqrt();
        let fastest = (gamma * R * beyond.t * 2.0 / (gamma + 1.0)).sqrt();
        let along = |p: f64| {
            // (No faster than sound in the pipe.)
            let v = (-wave.speed(p)).min(fastest);
            (p / (R * (beyond.t - 0.5 * v * v / cp)) * v * area, v)
        };
        let z = (wave.gamma * w.p * w.rho).sqrt();
        let over = |p: f64| {
            let (mass, v) = along(p);
            let (flow, slope) = passes(p / beyond.p, gamma);
            (drive * flow - mass, drive * slope / beyond.p - mass / p - area * p / (R * beyond.t) / z * if v < fastest { 1.0 } else { 0.0 })
        };
        let p = root(over, stopped, beyond.p, near, within * beyond.p);
        let (mass, v) = along(p);
        let mass = mass.max(0.0);
        Flux { mass: -mass, momentum: mass * v + p * area, energy: -mass * gas.enthalpy(beyond.t), burnt: -mass * beyond.y, p }
    }
}

/// An end through which `mass` (kg/s, outwards) is drawn off: a
/// compressor's or a turbine's entry. Less passes if the pipe chokes.
pub fn drawn(w: Face, area: f64, mass: f64) -> Flux {
    let wave = Wave::new(w);
    let c = (wave.gamma * w.p / w.rho).sqrt();
    let mut p = (w.p + w.rho * c * (w.u - mass / (w.rho * area))).clamp(0.3 * w.p, 4.0 * w.p);
    for _ in 0..4 {
        let (u, rho) = (wave.speed(p), wave.density(p));
        // (How the flow falls with the pressure: by the wave, less what the density gives back.)
        let slope = area * (-1.0 / c + u / (c * c));
        if slope > -0.1 * area / c {
            break;
        }
        p = (p + (mass - rho * u * area) / slope).clamp(0.3 * w.p, 4.0 * w.p);
    }
    let (u, rho) = (wave.speed(p), wave.density(p));
    let mass = rho * u * area;
    let t = p / (rho * R);
    Flux { mass, momentum: mass * u + p * area, energy: mass * (wave.gas.enthalpy(t) + 0.5 * u * u), burnt: mass * w.y, p }
}

/// An end through which `mass` (kg/s, inwards) is driven in, of burnt
/// share `y`, at the temperature `t` it would have at rest.
pub fn driven(w: Face, area: f64, mass: f64, t: f64, y: f64) -> Flux {
    let wave = Wave::new(w);
    let gas = Gas::<f64>::mix(y);
    let (cp, z) = (gas.cp(t), (wave.gamma * w.p * w.rho).sqrt());
    let fastest = (2.0 * 0.2 * cp * t).sqrt();
    let at = |p: f64| {
        let v = (-wave.speed(p)).min(fastest);
        (p / (R * (t - 0.5 * v * v / cp)), v)
    };
    let mut p = w.p + z * (w.u + mass / (area * w.p / (R * t)));
    p = p.clamp(0.3 * w.p, 4.0 * w.p);
    for _ in 0..5 {
        let (rho, v) = at(p);
        let slope = area * (rho / z + v.max(0.0) * rho / p);
        p = (p + (mass - rho * v * area) / slope).clamp(0.3 * w.p, 4.0 * w.p);
    }
    let (rho, v) = at(p);
    let mass = rho * v * area;
    Flux { mass: -mass, momentum: mass * v + p * area, energy: -mass * gas.enthalpy(t), burnt: -mass * y, p }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn air(p: f64, t: f64, u: f64) -> Face {
        Face { rho: p / (R * t), u, p, y: 0.0 }
    }

    #[test]
    fn a_nozzle_chokes_where_it_should_and_its_slope_is_its_own() {
        for gamma in [1.22, 1.3, 1.4] {
            let critical = (2.0f64 / (gamma + 1.0)).powf(gamma / (gamma - 1.0));
            let most = (gamma * (2.0f64 / (gamma + 1.0)).powf((gamma + 1.0) / (gamma - 1.0))).sqrt();
            assert!((passes(0.9 * critical, gamma).0 / most - 1.0).abs() < 1e-6);
            for x in [critical + 0.02, 0.8, 0.95, 0.99] {
                let slope = (passes(x + 1e-6, gamma).0 - passes(x - 1e-6, gamma).0) / 2e-6;
                assert!((passes(x, gamma).1 / slope - 1.0).abs() < 1e-3, "{gamma} {x}");
            }
        }
    }

    #[test]
    fn at_rest_nothing_moves() {
        let f = opening(air(1e5, 300.0, 0.0), 1e-3, 8e-4, Still { p: 1e5, t: 300.0, y: 0.0 }, 0.0, 1e-6);
        assert!(f.mass.abs() < 1e-6 && (f.p - 1e5).abs() < 1.0, "{f:?}");
    }

    #[test]
    fn a_choked_valve_passes_what_the_formula_says() {
        // 20 bar and 1200 K behind a small hole: choked whatever the pipe does.
        let hole = 2e-5;
        let f = opening(air(1.5e5, 900.0, 0.0), 1e-3, hole, Still { p: 20e5, t: 1200.0, y: 0.0 }, 0.0, 1e-6);
        let g: f64 = crate::gas::FRESH.gamma(1200.0);
        let said = hole * 20e5 * (g / (R * 1200.0)).sqrt() * (2.0 / (g + 1.0)).powf((g + 1.0) / (2.0 * (g - 1.0)));
        assert!((-f.mass / said - 1.0).abs() < 1e-3, "{} against {said}", -f.mass);
    }

    #[test]
    fn what_is_asked_for_passes() {
        let f = drawn(air(3e5, 1100.0, 50.0), 2e-3, 0.2);
        assert!((f.mass - 0.2).abs() < 1e-4, "{f:?}");
        let f = driven(air(1.1e5, 900.0, -100.0), 5e-3, 0.3, 950.0, 0.0);
        assert!((f.mass + 0.3).abs() < 1e-3, "{f:?}");
    }

    #[test]
    fn both_ways_through_an_opening_meet_at_nought() {
        // The flow goes smoothly through nought as the pressure beyond crosses the pipe's.
        let mut last = f64::MAX;
        for k in -20..=20 {
            let f = opening(air(1e5, 300.0, 0.0), 1e-3, 5e-4, Still { p: 1e5 + 50.0 * k as f64, t: 300.0, y: 0.0 }, 0.0, 1e-6);
            assert!(f.mass < last && f.mass.abs() < 0.02, "{k}: {f:?}");
            last = f.mass;
        }
    }
}
