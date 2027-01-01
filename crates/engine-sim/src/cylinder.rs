//! One cylinder: the gas in it as one mass of one temperature, squeezed
//! by the piston, heated by the fuel's burning, cooled by the walls, and
//! let in and out by the valves.

use crate::ends::{Flux, Still};
use crate::gas::{power, Gas, R};
use crate::noise::Dice;
use crate::spec::Spec;

/// Degrees to radians.
pub const DEG: f64 = std::f64::consts::PI / 180.0;
/// Two turns of the crank: a cycle.
pub const CYCLE: f64 = 4.0 * std::f64::consts::PI;

/// A racing cam's lift against its greatest, along its event from seat to
/// seat: read off Honda's for its 2.4 l V8 (F1 Special, 2009), which opens
/// more gently than it shuts.
const LIFT: [(f64, f64); 13] = [
    (0.0, 0.029), (0.051, 0.051), (0.146, 0.146), (0.241, 0.372), (0.335, 0.657), (0.430, 0.905), (0.525, 1.0),
    (0.620, 0.949), (0.715, 0.730), (0.810, 0.467), (0.905, 0.168), (0.949, 0.066), (1.0, 0.033),
];
/// Where along the event the lift is a millimetre, by which timing is told.
const TOLD: (f64, f64) = (0.073, 0.945);

/// That lift anywhere along, by cubics that never pass their points.
fn lifted(x: f64) -> f64 {
    if x <= 0.0 || x >= 1.0 {
        return 0.0;
    }
    let slope = |k: usize| {
        if k == 0 || k + 1 == LIFT.len() {
            return 0.0;
        }
        let (h0, h1) = (LIFT[k].0 - LIFT[k - 1].0, LIFT[k + 1].0 - LIFT[k].0);
        let (d0, d1) = ((LIFT[k].1 - LIFT[k - 1].1) / h0, (LIFT[k + 1].1 - LIFT[k].1) / h1);
        if d0 * d1 <= 0.0 { 0.0 } else { (3.0 * (h0 + h1)) / ((2.0 * h1 + h0) / d0 + (h1 + 2.0 * h0) / d1) }
    };
    let k = LIFT.iter().rposition(|p| p.0 <= x).unwrap_or(0).min(LIFT.len() - 2);
    let (a, b) = (LIFT[k], LIFT[k + 1]);
    let h = b.0 - a.0;
    let t = (x - a.0) / h;
    let (m0, m1) = (slope(k) * h, slope(k + 1) * h);
    let y = (1.0 + 2.0 * t) * (1.0 - t).powi(2) * a.1 + t * (1.0 - t).powi(2) * m0 + t * t * (3.0 - 2.0 * t) * b.1 + t * t * (t - 1.0) * m1;
    // (The first and last third of a millimetre only take up the play.)
    ((y - 0.034) / 0.966).max(0.0)
}

/// The valves of one kind in a cylinder's head.
#[derive(Clone, Debug)]
pub struct Cam {
    /// Where the valve leaves its seat, and for how long (rad).
    pub opens: f64,
    pub lasts: f64,
    /// The effective area (m2) along that.
    holes: Vec<f64>,
}

impl Cam {
    const STEPS: usize = 720;

    /// From the crank angle (rad from the firing dead centre) it is open a
    /// millimetre at, to the one it is no more. `flow` is the area it has
    /// for the gas at high lift against its head's, `low` its discharge
    /// at low lift.
    fn new(opens: f64, closes: f64, valves: f64, diameter: f64, lift: f64, fullness: f64, flow: f64, low: f64) -> Self {
        let lasts = (closes - opens) / (TOLD.1 - TOLD.0);
        let head = valves * 0.25 * std::f64::consts::PI * diameter * diameter;
        let holes = (0..=Self::STEPS)
            .map(|k| {
                let lift = lift * lifted(k as f64 / Self::STEPS as f64).powf(1.0 / fullness);
                head * flow * (4.0 * low * lift / (diameter * flow)).tanh()
            })
            .collect();
        Self { opens: opens - TOLD.0 * lasts, lasts, holes }
    }

    /// The effective area (m2) at a crank angle from 0 to a cycle.
    #[inline]
    pub fn hole(&self, angle: f64) -> f64 {
        let mut along = angle - self.opens;
        if along < 0.0 {
            along += CYCLE;
        }
        let x = along / self.lasts * Self::STEPS as f64;
        let k = x as usize;
        if k >= Self::STEPS {
            return 0.0;
        }
        self.holes[k] + (x - k as f64) * (self.holes[k + 1] - self.holes[k])
    }
}

/// How a cycle burns: its fuel (kg), when (rad after the dead centre) and
/// over what (rad), and Wiebe's exponent.
#[derive(Clone, Copy, Debug, Default)]
struct Burn {
    fuel: f64,
    heat: f64,
    starts: f64,
    scale: f64,
    power: f64,
    charge: f64,
    done: f64,
}

pub struct Cylinder {
    /// The engine's crank angle when this one fires.
    pub fires: f64,
    pub intake: Cam,
    pub exhaust: Cam,
    area: f64,
    throw: f64,
    rod: f64,
    clearance: f64,
    swept: f64,
    wall: f64,
    /// The bore to the power -0.2 (Woschni's); what of his heat this engine loses.
    small: f64,
    loses: f64,
    /// Mass (kg), energy (J), burnt mass (kg), temperature (K).
    mass: f64,
    energy: f64,
    burnt: f64,
    t: f64,
    volume: f64,
    angle: f64,
    burn: Burn,
    /// This cycle's own, as what was left of the last one's and new.
    own: [f64; 3],
    richer: f64,
    dice: Dice,
    closes: f64,
    /// The pressure when the intake closed, for the walls' heat.
    shut: (f64, f64, f64),
    /// Work on the piston since it was last read (J), and the highest
    /// pressure.
    pub work: f64,
    pub peak: f64,
    /// Fuel burnt and air trapped since last read (kg).
    pub used: (f64, f64),
}

/// What the engine asks of a cylinder when its charge is shut in.
#[derive(Clone, Copy, Debug)]
pub struct Asked {
    /// Share of the fuel its air could take at the mixture asked for, and
    /// the most fuel (kg) a cycle may have.
    pub fuel: f64,
    pub most: f64,
    /// How much more than at full load the cycles differ.
    pub uneven: f64,
    /// How much later than at full load it is to burn (degrees).
    pub late: f64,
}

impl Cylinder {
    pub fn new(spec: &Spec, k: usize, seed: u64) -> Self {
        let (b, i, e) = (&spec.block, &spec.intake, &spec.exhaust);
        let area = 0.25 * std::f64::consts::PI * (1e-3 * b.bore).powi(2);
        let swept = spec.swept();
        let pi = std::f64::consts::PI;
        let intake = Cam::new(2.0 * pi - i.opens * DEG, 3.0 * pi + i.closes * DEG, i.valves, 1e-3 * i.diameter, 1e-3 * i.lift, i.fullness, i.flow, 0.70);
        let exhaust = Cam::new(pi - e.opens * DEG, 2.0 * pi + e.closes * DEG, e.valves, 1e-3 * e.diameter, 1e-3 * e.lift, e.fullness, e.flow, 0.85);
        let closes = intake.opens + intake.lasts;
        let mut c = Self {
            fires: spec.layout.fires[k] * DEG,
            intake,
            exhaust,
            area,
            throw: 0.5e-3 * b.stroke,
            rod: 1e-3 * b.rod,
            clearance: swept / (b.compression - 1.0),
            swept,
            wall: b.wall,
            small: (1e-3 * b.bore).powf(-0.2),
            loses: b.heat,
            mass: 0.0,
            energy: 0.0,
            burnt: 0.0,
            t: 400.0,
            volume: 0.0,
            angle: 0.0,
            burn: Burn::default(),
            own: [0.0; 3],
            richer: 1.0 + 0.01 * spec.layout.richer[k],
            dice: Dice::new(seed),
            closes,
            shut: (1e5, 400.0, swept),
            work: 0.0,
            peak: 0.0,
            used: (0.0, 0.0),
        };
        c.angle = c.at(0.0);
        c.volume = c.space(c.angle);
        c.mass = 1.2e5 * c.volume / (R * c.t);
        c.energy = c.mass * Gas::<f64>::mix(0.0).energy(c.t);
        c
    }

    /// The volume over the piston at a crank angle from its firing dead
    /// centre.
    pub fn space(&self, angle: f64) -> f64 {
        let (r, l) = (self.throw, self.rod);
        let s = r * angle.sin();
        self.clearance + self.area * (r + l - r * angle.cos() - (l * l - s * s).sqrt())
    }

    /// Hold what another cylinder does, at the same point of the same
    /// cycle; the metal (cams, volumes, how rich it runs) stays this one's.
    pub fn follow(&mut self, other: &Cylinder) {
        self.angle = other.angle;
        self.volume = self.space(self.angle);
        let share = self.volume / other.volume;
        (self.mass, self.energy, self.burnt, self.t) = (other.mass * share, other.energy * share, other.burnt * share, other.t);
        (self.burn, self.own, self.shut) = (other.burn, other.own, other.shut);
        self.dice = other.dice.clone();
    }

    pub fn inside(&self) -> Still {
        Still { p: self.mass * R * self.t / self.volume, t: self.t, y: (self.burnt / self.mass).clamp(0.0, 1.0) }
    }

    /// The cylinder's own angle when the engine's crank is at `crank`.
    pub fn at(&self, crank: f64) -> f64 {
        (crank - self.fires).rem_euclid(CYCLE)
    }

    /// A step `dt` on, to the engine's crank angle `crank`: `intake` and
    /// `exhaust` are what left those pipes into this cylinder (under
    /// nought: what went the other way).
    pub fn step(&mut self, crank: f64, dt: f64, speed: f64, intake: Flux, exhaust: Flux, spec: &Spec, asked: &dyn Fn() -> Asked) {
        let before = self.angle;
        let angle = self.at(crank);
        self.angle = angle;
        // The intake shut in this step: what the cycle will burn, and how.
        if before < self.closes && angle >= self.closes {
            self.close(spec, asked());
        }
        let here = self.inside();
        self.peak = self.peak.max(here.p);
        let gas = Gas::<f64>::mix(here.y);
        // The piston's work, with the pressure at the step's middle.
        let space = self.space(angle);
        let grown = space - self.volume;
        let p = here.p * (1.0 - 0.5 * gas.gamma(here.t) * grown / self.volume);
        self.volume = space;
        let work = p * grown;
        self.work += work;
        let mut heat = 0.0;
        // The fuel's.
        let b = self.burn;
        if b.fuel > 0.0 && b.done < 1.0 {
            // (The angle from the dead centre, the strokes before it under nought.)
            let from = (if angle > 0.5 * CYCLE { angle - CYCLE } else { angle }) - b.starts;
            if from > 0.0 && from < 0.45 * CYCLE {
                let done = 1.0 - (-power(from / b.scale, b.power + 1.0)).exp();
                let now = (done - b.done).max(0.0);
                self.burn.done = b.done + now;
                heat += now * b.heat;
                self.mass += now * b.fuel;
                self.burnt += now * (b.charge + b.fuel);
                self.used.0 += now * b.fuel;
                if done > 0.9999 {
                    self.burn.done = 1.0;
                }
            }
        }
        // The walls' (Woschni's).
        let (shut_p, shut_t, shut_v) = self.shut;
        let closed = angle < self.exhaust.opens || angle > self.closes;
        let piston = 4.0 * self.throw * speed / (2.0 * std::f64::consts::PI);
        let stirred = if closed {
            let squeezed = shut_p * power(shut_v / space, 1.33);
            2.28 * piston + 3.24e-3 * self.swept * shut_t / (shut_p * shut_v) * (here.p - squeezed).max(0.0)
        } else {
            6.18 * piston
        };
        let bore = (self.area * (4.0 / std::f64::consts::PI)).sqrt();
        let h = self.loses * 3.26 * self.small * power(1e-3 * here.p * stirred, 0.8) * power(here.t, -0.55);
        let skin = 2.2 * self.area + 4.0 * (space - self.clearance) / bore;
        heat -= h * skin * (here.t - self.wall) * dt;
        self.mass += (intake.mass + exhaust.mass) * dt;
        self.energy += heat - work + (intake.energy + exhaust.energy) * dt;
        self.burnt = (self.burnt + (intake.burnt + exhaust.burnt) * dt).clamp(0.0, self.mass);
        let gas = Gas::<f64>::mix(self.burnt / self.mass);
        self.t = gas.temperature(self.energy / self.mass, self.t).clamp(150.0, 4500.0);
    }

    fn close(&mut self, spec: &Spec, asked: Asked) {
        let (f, u) = (&spec.fuel, &spec.uneven);
        let here = self.inside();
        self.shut = (here.p, here.t, self.volume);
        let keeps = u.keeps;
        for own in &mut self.own {
            *own = keeps * *own + (1.0 - keeps * keeps).sqrt() * self.dice.normal();
        }
        let wild = asked.uneven;
        let air = self.mass - self.burnt;
        let fuel = (air / (f.lambda * f.needs) * asked.fuel).min(asked.most);
        self.used.1 += air;
        // A tenth, a half and nine tenths burnt fall at fixed shares of Wiebe's scale.
        let power = f.peaked;
        let share = |x: f64| x.powf(1.0 / (power + 1.0));
        // (A late one burns while the gas already spreads and cools: slower. And nothing burns much faster than at its
        // best, so what differs goes mostly one way.)
        let length = f.lasts * DEG * (1.0 + 0.02 * asked.late) * (1.0 + 0.01 * u.length * wild * self.own[1]).clamp(0.75, 2.5);
        let scale = length / (share(2.302_585) - share(0.105_361));
        let middle = (f.middle + asked.late + (u.timing * wild * self.own[2]).max(-8.0)) * DEG;
        let heat = fuel * (1e6 * f.heat * f.burnt * self.richer * (1.0 + 0.01 * u.strength * wild * self.own[0]).clamp(0.0, 2.0) + 2.5e5);
        self.burn = Burn { fuel, heat, starts: middle - scale * share(std::f64::consts::LN_2), scale, power, charge: air, done: 0.0 };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec() -> Spec {
        Spec::sized("one", vec![0.0], vec![1], 80.0, 53.0, 13_000.0)
    }

    #[test]
    fn the_piston_sweeps_what_it_should() {
        let s = spec();
        let c = Cylinder::new(&s, 0, 1);
        let (top, bottom) = (c.space(0.0), c.space(std::f64::consts::PI));
        assert!(((bottom - top) / s.swept() - 1.0).abs() < 1e-9);
        assert!((bottom / top - s.block.compression).abs() < 1e-9);
    }

    #[test]
    fn valves_open_and_close_where_told() {
        let s = spec();
        let c = Cylinder::new(&s, 0, 1);
        let (opens, closes) = (c.exhaust.opens, c.exhaust.opens + c.exhaust.lasts);
        assert_eq!(c.exhaust.hole(opens - 0.01), 0.0);
        assert_eq!(c.exhaust.hole(closes + 0.01), 0.0);
        // At the angles told it is a millimetre open, or near it.
        for told in [(180.0 - s.exhaust.opens) * DEG, (360.0 + s.exhaust.closes) * DEG] {
            let millimetre = s.exhaust.valves * std::f64::consts::PI * 1e-3 * s.exhaust.diameter * 1e-3 * 0.85;
            let hole = c.exhaust.hole(told);
            assert!(hole > 0.1 * millimetre && hole < 1.2 * millimetre, "{hole} against {millimetre}");
        }
        let head = 0.25 * std::f64::consts::PI * (1e-3 * s.exhaust.diameter).powi(2) * s.exhaust.valves;
        let most = (0..1000).map(|k| c.exhaust.hole(k as f64 * CYCLE / 1000.0)).fold(0.0, f64::max);
        assert!(most < s.exhaust.flow * head && most > 0.85 * s.exhaust.flow * head);
    }

    #[test]
    fn a_shut_cylinder_without_heat_keeps_its_entropy() {
        // No fuel and no heat to the walls (they follow the gas): squeezed and let go, the gas comes back as it was.
        let mut s = spec();
        s.intake.closes = -20.0;
        s.block.heat = 1.0;
        let mut c = Cylinder::new(&s, 0, 1);
        let turn = std::f64::consts::PI;
        c.angle = CYCLE - turn;
        c.volume = c.space(c.angle);
        c.t = 400.0;
        c.mass = 1e5 * c.volume / (R * c.t);
        c.energy = c.mass * Gas::<f64>::mix(0.0).energy(c.t);
        let n = 20_000;
        let mut top: f64 = 0.0;
        for k in 1..=n {
            c.wall = c.t;
            c.step(CYCLE - turn + 2.0 * turn * k as f64 / n as f64, 1e-7, 1000.0, Flux::default(), Flux::default(), &s, &|| Asked { fuel: 0.0, most: 0.0, uneven: 1.0, late: 0.0 });
            top = top.max(c.inside().p);
        }
        assert!((c.t / 400.0 - 1.0).abs() < 2e-3, "{}", c.t);
        let ideal = 1e5 * s.block.compression.powf(1.37);
        assert!((top / ideal - 1.0).abs() < 0.06, "{top} against about {ideal}");
    }
}
