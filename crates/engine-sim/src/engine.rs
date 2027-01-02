//! The engine whole: its cylinders, pipes, collectors, turbocharger and
//! plenum, stepped together at a fixed multiple of the sound's rate, and
//! what of it can be heard, sample by sample.

use crate::cylinder::{Asked, Cylinder, CYCLE};
use crate::ends::{drawn, opening, passes, wall, Flux, Still};
use crate::gas::{power, Gas, Real, R};
use crate::mouth::Mouth;
use crate::node::{Node, Port};
use crate::noise::{pace, Dice, Eddies};
use crate::pipe::{Pipe, Side, Wall};
use crate::spec::Spec;
use crate::thin::Thin;

/// The sound's samples a second.
pub const RATE: f64 = 48_000.0;
/// The air about the car.
pub const AIR: Still = Still { p: 101_325.0, t: 298.0, y: 0.0 };

/// What the driver and the road ask for at an instant.
#[derive(Clone, Copy, Debug)]
pub struct Want {
    pub rpm: f64,
    /// The pedal, 0 to 1.
    pub pedal: f64,
    /// Share of the fuel let in (1; 0 while a gear shifts or the limiter
    /// holds).
    pub fuel: f64,
}

/// What is told of each tailpipe.
const EACH: usize = 5;

/// What an engine gives out, a value a sample of each.
#[derive(Clone, Debug, Default)]
pub struct Take {
    /// The steps a sample the engine took.
    pub every: usize,
    /// Each tailpipe's: the change of the volume's flow (m3/s2), its
    /// stream's speed (m/s) and temperature (K), and how much of the flow
    /// through the valves and the turbine is turbulence just then (m3/s),
    /// and how often its eddies pass (Hz): for who must make the sound of
    /// it himself, as coarse steps lose it.
    pub tail: Vec<[Vec<f32>; EACH]>,
    /// The air inlet's: the same change, and its stream's speed.
    pub inlet: [Vec<f32>; 2],
    /// What shakes the structure at each cylinder: its pressure's rise
    /// (bar/ms), its valves' seating and its share of the gears' rattle.
    pub block: Vec<Vec<f32>>,
    /// The turbocharger's speed (rad/s) and the work it does (W).
    pub shaft: [Vec<f32>; 2],
    /// The samples at which the cycle begins (the first cylinder fires).
    pub marks: Vec<f64>,
    pub rpm: Vec<f32>,
    pub pedal: Vec<f32>,
}

impl Take {
    pub fn len(&self) -> usize {
        self.rpm.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rpm.is_empty()
    }

    /// Put another after this one.
    pub fn join(&mut self, other: Take) {
        let at = self.len() as f64;
        self.every = other.every;
        if self.tail.is_empty() {
            self.tail = vec![Default::default(); other.tail.len()];
        }
        for (a, b) in self.tail.iter_mut().zip(other.tail) {
            for (a, b) in a.iter_mut().zip(b) {
                a.extend(b);
            }
        }
        for (a, b) in self.inlet.iter_mut().zip(other.inlet).chain(self.shaft.iter_mut().zip(other.shaft)) {
            a.extend(b);
        }
        if self.block.is_empty() {
            self.block = vec![Vec::new(); other.block.len()];
        }
        for (a, b) in self.block.iter_mut().zip(other.block) {
            a.extend(b);
        }
        self.marks.extend(other.marks.iter().map(|m| m + at));
        self.rpm.extend(other.rpm);
        self.pedal.extend(other.pedal);
    }

    /// Put another after this one whose first `over` samples are this
    /// one's last, told again: from one to the other over those.
    pub fn blend(&mut self, mut other: Take, over: usize) {
        if self.is_empty() {
            *self = other;
            return;
        }
        let keep = self.len() - over;
        let mix = |a: &mut Vec<f32>, b: &mut Vec<f32>| {
            for i in 0..over {
                let share = (i as f32 + 0.5) / over as f32;
                b[i] = a[keep + i] * (1.0 - share) + b[i] * share;
            }
            a.truncate(keep);
        };
        self.tail.iter_mut().zip(&mut other.tail).for_each(|(a, b)| a.iter_mut().zip(b).for_each(|(a, b)| mix(a, b)));
        self.inlet.iter_mut().zip(&mut other.inlet).chain(self.shaft.iter_mut().zip(&mut other.shaft)).for_each(|(a, b)| mix(a, b));
        self.block.iter_mut().zip(&mut other.block).for_each(|(a, b)| mix(a, b));
        mix(&mut self.rpm, &mut other.rpm);
        mix(&mut self.pedal, &mut other.pedal);
        self.marks.retain(|m| *m < keep as f64);
        // (A cycle that begins at the seam is told by both, a hair apart.)
        let last = self.marks.last().copied().unwrap_or(f64::MIN);
        other.marks.retain(|m| m + keep as f64 > last + 16.0);
        self.join(other);
    }
}

/// How the engine is doing, over its last whole cycle.
#[derive(Clone, Copy, Debug, Default)]
pub struct Gauges {
    pub rpm: f64,
    /// At the crank: work done less friction (Nm, kW).
    pub torque: f64,
    pub power: f64,
    /// Over the air's (bar): plenum, before the turbine.
    pub boost: f64,
    pub back: f64,
    /// Highest pressure in a cylinder (bar).
    pub peak: f64,
    /// Air against what the fuel needs; fuel (kg/h).
    pub lambda: f64,
    pub fuel: f64,
    /// Gas before the turbine and at the tailpipe's end (K).
    pub before: f64,
    pub after: f64,
    /// The turbocharger's speed (1000 rpm), the wastegate (0 to 1).
    pub shaft: f64,
    pub gate: f64,
}

/// The turbocharger between its pipes.
struct Turbo {
    /// Shaft speed (rad/s).
    speed: f64,
    /// Each entry's pressure a step ago and its eddies; the room between
    /// the nozzles and the wheel.
    entries: Vec<(f64, Eddies)>,
    room: Room,
    /// Through the compressor, and of it back through the pop-off valve
    /// (kg/s).
    charge: f64,
    round: f64,
    /// What the engine takes, over some strokes (kg/s).
    taken: f64,
    gate: f64,
    spill: f64,
    /// The compressor's flow and head at its best, by which its curve is drawn.
    best: f64,
    /// The pressure at the wastegate a step ago, each collector's part.
    near: Vec<f64>,
}

/// Fuel that did not light in its cylinder going off in the exhaust.
struct Bang {
    bank: usize,
    /// Until it begins, and how long it has gone on (s).
    waits: f64,
    gone: f64,
    /// J
    heat: f64,
}

/// What the engine makes of what is wanted.
#[derive(Clone, Copy)]
struct Works {
    /// The pedal it works at: at a downshift more than is asked for.
    want: Want,
    /// How far the driver's pedal is up, as the fuel sees it (0 to 1).
    up: f64,
    /// How many of the firings fail (0 to 1).
    fails: f64,
}

pub struct Engine<T: Real = f64> {
    pub spec: Spec,
    dt: f64,
    every: usize,
    within: f64,
    crank: f64,
    last: Want,
    cylinders: Vec<Cylinder>,
    /// A runner and a primary for each cylinder; a secondary for each
    /// bank; the tailpipes; the air inlet's duct.
    runners: Vec<Pipe<T>>,
    primaries: Vec<Pipe<T>>,
    secondaries: Vec<Pipe<T>>,
    volute: Option<Pipe<T>>,
    /// The wastegate's pipe, and the room behind the turbine where it
    /// joins the tailpipe.
    branch: Option<(Pipe<T>, Node)>,
    tails: Vec<Pipe<T>>,
    duct: Pipe<T>,
    collectors: Vec<Node>,
    /// Which primaries each collector has.
    fed: Vec<Vec<usize>>,
    merge: Option<Node>,
    mouths: Vec<Mouth>,
    inlet: Mouth,
    plenum: Room,
    turbo: Option<Turbo>,
    /// The pressure each valve and trumpet had a step ago.
    near: Vec<[f64; 3]>,
    eddies: Vec<[Eddies; 2]>,
    /// How far the throttles are open to idle: so that the engine just
    /// turns itself.
    /// The most the turbocharger's shaft is taken to weigh (see `hasten`).
    lightest: f64,
    idles: f64,
    /// Whose turn it is to fire when not all do.
    turn: f64,
    /// What bangs in the exhaust there are, and how hot for them it is (1:
    /// as at full load).
    bangs: Vec<Bang>,
    glow: f64,
    /// A bang asked for (see `bang`): in which bank, how large.
    due: Option<(usize, f64)>,
    dice: Dice,
    rattle: Dice,
    was: Was,
    thin: Vec<Thin>,
    /// Sums for the gauges, over the cycle under way.
    sums: [f64; 6],
    pub gauges: Gauges,
    steps: u64,
    samples: u64,
}

/// A volume in which the gas is at rest.
struct Room {
    volume: f64,
    mass: f64,
    energy: f64,
    burnt: f64,
    t: f64,
}

impl Room {
    fn new(volume: f64, still: Still) -> Self {
        let mass = still.p * volume / (R * still.t);
        Self { volume, mass, energy: mass * Gas::<f64>::mix(still.y).energy(still.t), burnt: mass * still.y, t: still.t }
    }

    fn inside(&self) -> Still {
        Still { p: self.mass * R * self.t / self.volume, t: self.t, y: (self.burnt / self.mass).clamp(0.0, 1.0) }
    }

    fn follow(&mut self, other: &Room) {
        let share = self.volume / other.volume;
        (self.mass, self.energy, self.burnt, self.t) = (other.mass * share, other.energy * share, other.burnt * share, other.t);
    }

    /// What comes in a second: mass, heat, burnt gas.
    fn gain(&mut self, by: [f64; 3], dt: f64) {
        self.mass = (self.mass + by[0] * dt).max(1e-9);
        self.energy += by[1] * dt;
        self.burnt = (self.burnt + by[2] * dt).clamp(0.0, self.mass);
        self.t = Gas::<f64>::mix(self.burnt / self.mass).temperature(self.energy / self.mass, self.t).clamp(120.0, 3000.0);
    }
}

/// What the last step had, for the changes the ear gets.
#[derive(Default)]
struct Was {
    tails: Vec<f64>,
    inlet: f64,
    pressure: Vec<f64>,
    lift: Vec<[f64; 2]>,
}

fn round(d: f64) -> f64 {
    0.25 * std::f64::consts::PI * d * d
}

impl<T: Real> Engine<T> {
    /// An engine whose pipes are stepped `every` times a sample: 2 keeps
    /// up with the ear and is right to some 4 kHz, 8 to 11 kHz, 12 to 16.
    pub fn new(spec: &Spec, every: usize, seed: u64) -> Self {
        let every = every.max(1);
        let dt = 1.0 / (RATE * every as f64);
        // A cell for each pipe no shorter than the fastest signal goes in a step.
        let hot = 1350.0 * dt / 0.9;
        let cold = 760.0 * dt / 0.9;
        let n = spec.cylinders();
        let (i, e, tail) = (&spec.intake, &spec.exhaust, &spec.tailpipe);
        let mm = 1e-3;
        let burnt = Still { p: AIR.p * 1.05, t: 900.0, y: 1.0 };
        let fresh = Still { p: AIR.p, t: if spec.turbocharged() { spec.turbo.cooled } else { AIR.t + 5.0 }, y: 0.0 };
        let straight = |length: f64, from: f64, to: f64, cell: f64, wall: Wall, still: Still| {
            // (No cell shorter than the step allows: a short pipe has the fewer.)
            let n = (length / cell).floor().max(4.0);
            Pipe::<T>::new(length.max(4.0 * cell), move |x| from + (to - from) * x, length.max(4.0 * cell) / n * 1.0001, wall, still)
        };
        let metal = |t: f64| Wall { t, friction: 1.3, heat: 1.5 };
        let runners = (0..n)
            .map(|_| {
                let (mouth, bore) = (mm * i.mouth, mm * i.pipe);
                let length = (mm * i.length).max(4.0 * cold);
                let cells = (length / cold).floor().max(4.0);
                // (The trumpet's flare: most of it in the first third.)
                Pipe::<T>::new(length, move |x| bore + (mouth - bore) * (1.0 - x).powi(4), length / cells * 1.0001, Wall { t: fresh.t + 30.0, friction: 1.3, heat: 1.0 }, fresh)
            })
            .collect();
        let primaries: Vec<Pipe<T>> = (0..n).map(|k| straight(mm * (e.primary + spec.layout.longer[k]).max(40.0), mm * e.pipe, mm * e.pipe, hot, metal(e.wall), burnt)).collect();
        let banks = spec.banks();
        let turbo = spec.turbocharged();
        let entries = if turbo { if spec.turbo.entries > 1.5 && banks > 1 { banks } else { 1 } } else { 0 };
        let apart = !turbo && tail.pipes as usize >= banks;
        let throat = (round(1.0) / (1.5e-4 * spec.turbo.nozzle / entries.max(1) as f64)).recip().sqrt();
        let volute = mm * spec.turbo.volute;
        let secondaries: Vec<Pipe<T>> = (0..banks)
            .map(|_| {
                let bore = mm * e.collector;
                if turbo && entries == banks {
                    // The turbine's housing narrows to its nozzle.
                    let length = (mm * e.secondary + volute).max(4.0 * hot);
                    let from = 1.0 - (volute / length).min(0.9);
                    let cells = (length / hot).floor().max(4.0);
                    Pipe::<T>::new(length, move |x| if x < from { bore } else { bore + (throat.min(bore) - bore) * (x - from) / (1.0 - from) }, length / cells * 1.0001, metal(e.wall), burnt)
                } else {
                    straight(mm * e.secondary, bore, bore, hot, metal(e.wall), burnt)
                }
            })
            .collect();
        let joined = mm * e.collector * (banks as f64).sqrt();
        let volute_pipe = (turbo && entries != banks).then(|| straight(volute, joined, throat.min(joined), hot, metal(e.wall), burnt));
        let count = if apart { banks } else { 1 };
        let tails: Vec<Pipe<T>> = (0..count)
            .map(|_| {
                let (from, to) = (mm * tail.bore, mm * tail.mouth);
                let length = (mm * tail.length).max(4.0 * hot);
                let cells = (length / hot).floor().max(4.0);
                let chamber = 1e-3 * tail.silencer / (0.35 * length);
                Pipe::<T>::new(length, move |x| {
                    let plain = from + (to - from) * x;
                    if chamber > 0.0 && (x - 0.5).abs() < 0.175 { (plain * plain + chamber * (4.0 / std::f64::consts::PI)).sqrt() } else { plain }
                }, length / cells * 1.0001, metal(tail.wall), burnt)
            })
            .collect();
        let p = &spec.plenum;
        let duct = {
            let (mouth, bore) = (mm * p.mouth, mm * p.bore);
            let length = (mm * p.duct).max(4.0 * cold);
            let cells = (length / cold).floor().max(4.0);
            // (The airbox: a wide part behind the mouth.)
            let wide = 1e-3 * if turbo { p.airbox } else { 0.0 } / (0.4 * length) * (4.0 / std::f64::consts::PI);
            Pipe::<T>::new(length, move |x| {
                let plain = mouth + (bore - mouth) * x;
                let swell = if x > 0.12 && x < 0.62 { ((x - 0.12) / 0.5 * std::f64::consts::PI).sin().powi(2) * 1.6 } else { 0.0 };
                (plain * plain + wide * swell).sqrt()
            }, length / cells * 1.0001, Wall { t: AIR.t, friction: 1.3, heat: 1.0 }, AIR)
        };
        let fed: Vec<Vec<usize>> = (1..=banks).map(|b| (0..n).filter(|k| spec.layout.bank[*k] == b).collect()).collect();
        let node = |ports: Vec<Port>, length: f64| {
            let areas: f64 = ports.iter().map(|p| p.area).sum();
            Node::new(ports, 0.5 * areas * length.max(3.0 * hot), burnt)
        };
        let collectors = fed
            .iter()
            .enumerate()
            .map(|(b, ks)| {
                let lean = e.merge * crate::cylinder::DEG;
                let mut ports: Vec<Port> = ks
                    .iter()
                    .enumerate()
                    .map(|(j, k)| {
                        let about = 2.0 * std::f64::consts::PI * j as f64 / ks.len() as f64;
                        let lean = if ks.len() > 1 { lean } else { 0.0 };
                        Port { area: primaries[*k].bore(Side::Finish), way: [lean.cos(), lean.sin() * about.cos(), lean.sin() * about.sin()] }
                    })
                    .collect();
                ports.push(Port { area: secondaries[b].bore(Side::Start), way: [-1.0, 0.0, 0.0] });
                node(ports, 0.3 * mm * e.collector)
            })
            .collect();
        // Where the banks meet: before one turbine entry, before one tailpipe, or nowhere but each before its own.
        let after = if let Some(v) = &volute_pipe { Some(v.bore(Side::Start)) } else if !turbo && !apart { Some(tails[0].bore(Side::Start)) } else { None };
        let merge = after.map(|area| {
            let lean: f64 = 15.0 * crate::cylinder::DEG;
            let mut ports: Vec<Port> = (0..banks)
                .map(|b| {
                    let side = if banks == 1 { 0.0 } else { 2.0 * std::f64::consts::PI * b as f64 / banks as f64 };
                    let lean = if banks == 1 { 0.0 } else { lean };
                    Port { area: secondaries[b].bore(Side::Finish), way: [lean.cos(), lean.sin() * side.cos(), lean.sin() * side.sin()] }
                })
                .collect();
            ports.push(Port { area, way: [-1.0, 0.0, 0.0] });
            node(ports, 0.3 * mm * e.collector)
        });
        let branch = turbo.then(|| {
            let bore = mm * spec.turbo.gate;
            let pipe = straight(mm * spec.turbo.branch, bore, bore, hot, metal(tail.wall), burnt);
            let lean: f64 = 30.0 * crate::cylinder::DEG;
            let ports = vec![Port { area: pipe.bore(Side::Finish), way: [lean.cos(), lean.sin(), 0.0] }, Port { area: tails[0].bore(Side::Start), way: [-1.0, 0.0, 0.0] }];
            (pipe, node(ports, 0.1 * mm * tail.bore))
        });
        let plenum = Room::new(1e-3 * p.volume, fresh);
        // The compressor is the right one for the engine: at its best where the engine breathes at full load, at
        // nine tenths of the limit.
        let litres = n as f64 * spec.swept();
        let best = litres * 0.9 * spec.running.limit / 120.0 * (AIR.p + 1e5 * spec.turbo.boost) / (R * spec.turbo.cooled) * 0.95;
        // (And no larger than for the air that the fuel the rules let in can burn with: valves that shut early take far
        // less than the pressure would give.)
        let best = if spec.fuel.flow > 0.0 { best.min(1.05 * spec.fuel.flow / 3600.0 * spec.fuel.lambda * spec.fuel.needs) } else { best };
        let seeds = |k: u64| seed.wrapping_mul(1000).wrapping_add(k);
        let turbo = turbo.then(|| Turbo {
            speed: 0.55 * full_speed(spec),
            entries: (0..entries).map(|k| (0.0, Eddies::new(seeds(500 + k as u64)))).collect(),
            // (Coarse steps would have a smaller room chatter.)
            room: Room::new(1e-3 * spec.turbo.stator.max(0.15 / every.max(1) as f64), burnt),
            charge: 0.3 * best,
            round: 0.0,
            taken: 0.0,
            gate: 0.0,
            spill: 0.0,
            best,
            near: vec![0.0; banks],
        });
        Self {
            dt,
            every,
            within: if every < 4 { 1e-4 } else { 1e-6 },
            crank: 0.0,
            last: Want { rpm: spec.running.idle, pedal: 0.0, fuel: 1.0 },
            cylinders: (0..n).map(|k| Cylinder::new(spec, k, seeds(k as u64))).collect(),
            mouths: tails.iter().map(|t| Mouth::new(t.bore(Side::Finish), 0.8, dt)).collect(),
            inlet: Mouth::new(duct.bore(Side::Start), 0.97, dt),
            was: Was { tails: vec![0.0; tails.len()], inlet: 0.0, pressure: vec![0.0; n], lift: vec![[0.0; 2]; n] },
            thin: (0..EACH * tails.len() + 4 + n).map(|_| Thin::new(every)).collect(),
            runners,
            primaries,
            secondaries,
            volute: volute_pipe,
            branch,
            tails,
            duct,
            collectors,
            fed,
            merge,
            plenum,
            turbo,
            near: vec![[0.0; 3]; n],
            eddies: (0..n as u64).map(|k| [Eddies::new(seeds(100 + k)), Eddies::new(seeds(200 + k))]).collect(),
            lightest: f64::MAX,
            idles: 0.002 * spec.plenum.idle,
            turn: 0.0,
            bangs: Vec::new(),
            due: None,
            glow: 1.0,
            dice: Dice::new(seeds(900)),
            rattle: Dice::new(seed + 211),
            sums: [0.0; 6],
            gauges: Gauges::default(),
            steps: 0,
            samples: 0,
            spec: spec.clone(),
        }
    }

    /// Cells in all its pipes.
    pub fn cells(&self) -> usize {
        self.runners.iter().chain(&self.primaries).chain(&self.secondaries).chain(&self.volute).chain(self.branch.iter().map(|b| &b.0)).chain(&self.tails).map(|p| p.n).sum::<usize>() + self.duct.n
    }

    /// Whether every pipe still holds what can be.
    pub fn sound(&self) -> bool {
        self.runners.iter().chain(&self.primaries).chain(&self.secondaries).chain(&self.volute).chain(self.branch.iter().map(|b| &b.0)).chain(&self.tails).all(Pipe::sound) && self.duct.sound()
    }

    /// Every pipe's two ends and every room, by name (kg/m3, m/s, Pa, K;
    /// Pa, K): for looking into what goes wrong.
    pub fn state(&self) -> Vec<(String, Vec<f64>)> {
        let mut out = Vec::new();
        let mut pipe = |name: String, p: &Pipe<T>| {
            let (a, b) = (p.cell(0), p.cell(p.n - 1));
            out.push((name, vec![a.0, a.1, a.2, a.3, b.0, b.1, b.2, b.3]));
        };
        self.runners.iter().enumerate().for_each(|(k, p)| pipe(format!("runner {k}"), p));
        self.primaries.iter().enumerate().for_each(|(k, p)| pipe(format!("primary {k}"), p));
        self.secondaries.iter().enumerate().for_each(|(k, p)| pipe(format!("secondary {k}"), p));
        self.volute.iter().for_each(|p| pipe("volute".into(), p));
        self.branch.iter().for_each(|b| pipe("branch".into(), &b.0));
        self.tails.iter().enumerate().for_each(|(k, p)| pipe(format!("tail {k}"), p));
        pipe("duct".into(), &self.duct);
        let rooms = self.collectors.iter().chain(&self.merge).chain(self.branch.iter().map(|b| &b.1)).map(|n| ("room", n.inside()));
        for (name, s) in rooms.chain(self.cylinders.iter().map(|c| ("cylinder", c.inside()))).chain([("plenum", self.plenum.inside())]) {
            out.push((name.into(), vec![s.p, s.t]));
        }
        if let Some(t) = &self.turbo {
            out.push(("turbo".into(), vec![t.speed, t.charge, t.gate, t.room.inside().p]));
        }
        out
    }

    /// The crank's angle (rad, 0 to a cycle).
    pub fn crank(&self) -> f64 {
        self.crank
    }

    /// The pressure in a cylinder (Pa).
    pub fn pressure(&self, k: usize) -> f64 {
        self.cylinders[k].inside().p
    }

    /// Run `samples` on, what is wanted going evenly from what it was to
    /// `want`; what is heard is put after what `take` has.
    pub fn run(&mut self, samples: usize, want: Want, take: &mut Take) {
        take.every = self.every;
        if take.tail.len() != self.tails.len() {
            take.tail = vec![Default::default(); self.tails.len()];
        }
        if take.block.len() != self.cylinders.len() {
            take.block = vec![Vec::new(); self.cylinders.len()];
        }
        let from = self.last;
        // (A gear shift shows in the revs: no engine gathers or loses them so fast by itself. Up, the sparks are cut
        // until the next gear has it; down, with the pedal up, the engine gives itself some to match the speeds.)
        let gathers = (want.rpm - from.rpm) * RATE / samples.max(1) as f64 / self.spec.running.limit;
        let (cut, blip) = (gathers < -2.2, gathers > 1.1);
        for k in 0..samples {
            let along = (k + 1) as f64 / samples as f64;
            let now = Want {
                rpm: from.rpm + (want.rpm - from.rpm) * along,
                pedal: from.pedal + (want.pedal - from.pedal) * along,
                fuel: if cut { 0.0 } else { want.fuel },
            };
            let helps = if blip { 0.01 * self.spec.running.blip } else { 0.0 };
            let up = (1.0 - now.pedal / 0.05).clamp(0.0, 1.0) * (1.0 - self.slow(now.rpm));
            // (A blip is every cylinder's, and as rough a moment as the exhaust ever has.)
            let fails = 0.01 * self.spec.fuel.misses * up * if blip { 3.0 } else { 1.0 };
            let up = if blip { 0.0 } else { up };
            let worked = Works { want: Want { pedal: now.pedal.max(helps), ..now }, up, fails };
            for j in 0..self.every {
                let before = self.crank;
                self.step(worked);
                if self.crank < before {
                    // (The cycle began between this step and the last; what `thin` keeps back is known.)
                    let over = self.crank / (now.rpm * CYCLE / 120.0 * self.dt);
                    take.marks.push(take.rpm.len() as f64 + (j as f64 + 1.0 - over) / self.every as f64);
                    self.read(worked.want);
                }
            }
            let tails = self.tails.len();
            for (t, out) in take.tail.iter_mut().enumerate() {
                for (c, out) in out.iter_mut().enumerate() {
                    out.push(self.thin[EACH * t + c].take() as f32);
                }
            }
            take.inlet[0].push(self.thin[EACH * tails].take() as f32);
            take.inlet[1].push(self.thin[EACH * tails + 1].take() as f32);
            take.shaft[0].push(self.thin[EACH * tails + 2].take() as f32);
            take.shaft[1].push(self.thin[EACH * tails + 3].take() as f32);
            // (Gears rattle as hard as they turn fast.)
            let rattles = 170.0 * self.spec.structure.gears * (now.rpm / self.spec.running.limit).powf(1.5);
            for (out, thin) in take.block.iter_mut().zip(&self.thin[EACH * tails + 4..]) {
                out.push((thin.take() + rattles * self.rattle.normal()) as f32);
            }
            take.rpm.push(now.rpm as f32);
            take.pedal.push(now.pedal as f32);
            self.samples += 1;
        }
        self.last = want;
    }

    /// Let the turbocharger find its speed sooner than its weight allows,
    /// and the exhaust its heat, while nobody listens; or not any more.
    pub fn hasten(&mut self, on: bool) {
        self.lightest = if on { 4e-5 } else { f64::MAX };
    }

    /// Go on from where another run of the same engine is, a coarser one
    /// that has settled: each pipe's gas, the cylinders, the turbocharger.
    /// A cycle or two then do for the finer waves.
    pub fn follow<U: Real>(&mut self, other: &Engine<U>) {
        let pipes = |a: &mut Vec<Pipe<T>>, b: &Vec<Pipe<U>>| a.iter_mut().zip(b).for_each(|(a, b)| a.follow(b));
        pipes(&mut self.runners, &other.runners);
        pipes(&mut self.primaries, &other.primaries);
        pipes(&mut self.secondaries, &other.secondaries);
        pipes(&mut self.tails, &other.tails);
        self.duct.follow(&other.duct);
        if let (Some(a), Some(b)) = (&mut self.volute, &other.volute) {
            a.follow(b);
        }
        for (a, b) in self.collectors.iter_mut().zip(&other.collectors).chain(self.merge.iter_mut().zip(&other.merge)) {
            a.follow(b);
        }
        if let (Some(a), Some(b)) = (&mut self.branch, &other.branch) {
            a.0.follow(&b.0);
            a.1.follow(&b.1);
        }
        if let (Some(a), Some(b)) = (&mut self.turbo, &other.turbo) {
            (a.speed, a.charge, a.round, a.taken, a.gate, a.spill) = (b.speed, b.charge, b.round, b.taken, b.gate, b.spill);
            a.room.follow(&b.room);
        }
        self.plenum.follow(&other.plenum);
        self.cylinders.iter_mut().zip(&other.cylinders).for_each(|(a, b)| a.follow(b));
        self.crank = other.crank;
        (self.idles, self.turn, self.glow) = (other.idles, other.turn, other.glow);
        self.bangs = other.bangs.iter().map(|b| Bang { ..*b }).collect();
        self.dice = other.dice.clone();
        self.last = other.last;
        self.gauges = other.gauges;
        self.was.pressure = other.was.pressure.clone();
        self.was.lift = other.was.lift.clone();
        self.was.tails = other.was.tails.clone();
        self.was.inlet = other.was.inlet;
        self.mouths.iter_mut().zip(&other.mouths).for_each(|(a, b)| a.follow(b));
        self.inlet.follow(&other.inlet);
    }

    /// How much the engine idles at a speed (0 to 1) when the pedal is up.
    fn slow(&self, rpm: f64) -> f64 {
        (1.6 - (rpm / self.spec.running.idle - 1.0) * 2.0).clamp(0.0, 1.0)
    }

    /// Have the next charge of a bank's (from 0) bang in the exhaust as if
    /// it had not lit, `size` times as large as most, though it burns as
    /// any other: what the bang alone adds can then be told.
    pub fn bang(&mut self, bank: usize, size: f64) {
        self.due = Some((bank, size));
    }

    /// Be at a speed and pedal at once (the next `run` goes on from it).
    pub fn set(&mut self, want: Want) {
        self.last = want;
    }

    /// The gauges, from the cycle just done.
    fn read(&mut self, now: Want) {
        let s = std::mem::take(&mut self.sums);
        let time = s[0].max(1e-9);
        let (mut work, mut peak, mut fuel, mut air) = (0.0, 0.0f64, 0.0, 0.0);
        for c in &mut self.cylinders {
            work += std::mem::take(&mut c.work);
            peak = peak.max(std::mem::take(&mut c.peak));
            let used = std::mem::take(&mut c.used);
            fuel += used.0;
            air += used.1;
        }
        let revs = now.rpm * 1e-3;
        let swept = self.cylinders.len() as f64 * self.spec.swept();
        // (Friction as a pressure on the pistons: Yagi's rule from some 300 racing engines less its pumping, which
        // is reckoned here, and a little for the peak pressure's load.)
        let b = &self.spec.block;
        let rubs = (1.1e-2 * revs * revs + 2.0) * (42.0 * b.stroke).sqrt() / b.bore + 4e-8 * peak;
        let friction = 1e5 * b.friction * rubs * swept;
        let torque = (work - friction) / CYCLE;
        if now.pedal < 0.02 {
            let pull = torque / (0.05 * 1e6 * swept);
            self.idles = (self.idles * (1.0 - 0.12 * pull.clamp(-1.0, 1.0))).clamp(5e-4, 0.3);
        }
        self.gauges = Gauges {
            rpm: now.rpm,
            torque,
            power: 1e-3 * torque * now.rpm * std::f64::consts::PI / 30.0,
            boost: 1e-5 * (s[1] / time - AIR.p),
            back: 1e-5 * (s[2] / time - AIR.p),
            peak: 1e-5 * peak,
            lambda: if fuel > 0.0 { air / (fuel * self.spec.fuel.needs) } else { f64::INFINITY },
            fuel: 3600.0 * fuel / time,
            before: s[3] / time,
            after: s[4] / time,
            shaft: self.turbo.as_ref().map_or(0.0, |t| t.speed * 30.0 / std::f64::consts::PI * 1e-3),
            gate: self.turbo.as_ref().map_or(0.0, |t| t.gate),
        };
    }

    fn step(&mut self, works: Works) {
        let (now, up, fails) = (works.want, works.up, works.fails);
        let (dt, within) = (self.dt, self.within);
        let omega = now.rpm * std::f64::consts::PI / 30.0;
        self.crank += omega * dt;
        if self.crank >= CYCLE {
            self.crank -= CYCLE;
        }
        for p in self.runners.iter_mut().chain(&mut self.primaries).chain(&mut self.secondaries).chain(&mut self.volute).chain(self.branch.iter_mut().map(|b| &mut b.0)).chain(&mut self.tails) {
            p.predict(dt);
        }
        self.duct.predict(dt);

        let spec = &self.spec;
        // The pedal: the throttles and, off it, the fuel.
        let p = &spec.plenum;
        let slow = self.slow(now.rpm);
        let shut = 0.01 * p.idle * (1.0 - slow) + self.idles * slow;
        let open = if p.throttles > 0.5 { shut + (1.0 - shut) * now.pedal * now.pedal } else { 1.0 };
        let least = 0.01 * spec.fuel.idle + (1.0 - 0.01 * spec.fuel.idle) * slow;
        let share = (least + (1.0 - least) * (now.pedal / 0.1).min(1.0)) * now.fuel;
        // (Off the pedal some cylinders may share the fuel and the rest go without, in turn evenly round the cycle.)
        let all = self.cylinders.len() as f64;
        // (Between the one and the other the rest come in one by one.)
        let firing = if spec.fuel.firing > 0.0 { let few = (spec.fuel.firing / all).min(1.0); few + (1.0 - few) * (1.0 - up) } else { 1.0 };
        let most = if spec.fuel.flow > 0.0 {
            spec.fuel.flow / 3600.0 * (now.rpm / spec.fuel.flow_from).min(1.0) * 120.0 / now.rpm / self.cylinders.len() as f64
        } else {
            f64::MAX
        };
        let uneven = 1.0 + (spec.uneven.idle - 1.0) * (1.0 - now.pedal).powi(2);
        let turn = std::cell::Cell::new(self.turn);
        // (Full load heats the exhaust at once, near enough; off it the heat goes slowly. It goes with what burns, of
        // which a little pedal already makes much.)
        let heats = now.pedal.clamp(0.0, 1.0).sqrt();
        self.glow += (heats - self.glow) * dt / if self.lightest < 1.0 { 0.02 } else if heats > self.glow { 0.15 } else { spec.bangs.cools };
        // Fuel let in that will not light: the sparks are cut, or with the pedal up a firing fails.
        // (The dice are thrown once a charge, whatever the steps: runs in coarse and in fine ones lose the same.)
        let lost = std::cell::Cell::new(None);
        let held = std::cell::Cell::new(None);
        let dice = std::cell::RefCell::new(&mut self.dice);
        let asked = || {
            turn.set(turn.get() + firing);
            let fires = turn.get() >= 1.0 - 1e-9;
            turn.set(turn.get() - if fires { 1.0 } else { 0.0 });
            let mut dice = dice.borrow_mut();
            let lights = dice.even() >= fails;
            // (How much of a full charge's fuel each that fires has; cut sparks leave it as much.)
            let has = ((least + (1.0 - least) * (now.pedal / 0.1).min(1.0)) / firing).min(1.0);
            let bangs = [dice.even(), (0.7 * dice.normal()).exp().min(2.5), dice.even()];
            lost.set((fires && (now.fuel <= 0.0 || !lights)).then_some((has, bangs)));
            held.set(fires.then_some(has));
            let fires = fires && lights;
            Asked { fuel: if fires { (share / firing).min(1.0) } else { 0.0 }, most, uneven, late: spec.fuel.late * up }
        };

        // The cylinders, each between its two pipes; and the trumpets in the plenum.
        let plenum = self.plenum.inside();
        let mut gained = [0.0; 3];
        let mut rough = [(0.0, 0.0); 4];
        for k in 0..self.cylinders.len() {
            let c = &mut self.cylinders[k];
            let angle = c.at(self.crank);
            let inside = c.inside();
            let (runner, primary) = (&mut self.runners[k], &mut self.primaries[k]);
            let near = &mut self.near[k];
            let gate = |hole: f64, pipe: &Pipe<T>, side: Side, near: &mut f64, rough: f64, eddies: &mut Eddies, width: f64| {
                let w = pipe.face(side);
                if hole <= 0.0 {
                    return wall(w, pipe.bore(side));
                }
                // (The stream through the valve is rough: its area breathes with the eddies.)
                // (Let in the wrong way round, it flows less well.)
                let wrong = if side == Side::Start { inside.p < w.p } else { inside.p > w.p };
                let hole = if wrong { 0.82 * hole } else { hole };
                let speed = (2.0 * (inside.p - w.p).abs() / w.rho.max(inside.p / (R * inside.t))).sqrt().min(700.0);
                let hole = if rough > 0.0 { hole * (1.0 + rough * eddies.next(speed, width, dt)).clamp(0.3, 1.7) } else { hole };
                let f = opening(w, pipe.bore(side), hole, inside, *near, within);
                *near = f.p;
                f
            };
            let eddies = &mut self.eddies[k];
            let (by_intake, by_exhaust) = (c.intake.hole(angle), c.exhaust.hole(angle));
            let fi = gate(by_intake, runner, Side::Finish, &mut near[0], spec.noise.intake, &mut eddies[0], 1e-3 * spec.intake.lift);
            let fe = gate(by_exhaust, primary, Side::Start, &mut near[1], spec.noise.valves, &mut eddies[1], 1e-3 * spec.exhaust.lift);
            runner.end(Side::Finish, fi);
            primary.end(Side::Start, fe);
            let way = if self.tails.len() > 1 { spec.layout.bank[k] - 1 } else { 0 };
            let strong = (spec.noise.valves * fe.mass).powi(2);
            let there = c.inside();
            let speed = (2.0 * (there.p - fe.p).abs() * R * there.t / there.p).sqrt().min(700.0);
            rough[way] = (rough[way].0 + strong, rough[way].1 + strong * pace(speed, 1e-3 * spec.exhaust.lift));
            let w = runner.face(Side::Start);
            let area = runner.bore(Side::Start);
            let ft = opening(w, area, 0.97 * area * open, plenum, near[2], within);
            near[2] = ft.p;
            runner.end(Side::Start, ft);
            gained = [gained[0] + ft.mass, gained[1] + ft.energy, gained[2] + ft.burnt];
            c.step(self.crank, dt, omega, fi, fe, spec, &asked);
            let asked_for = self.due.filter(|d| d.0 + 1 == spec.layout.bank[k]).and_then(|d| held.take().map(|has| (has, [0.0, d.1, 0.0])));
            if asked_for.is_some() {
                self.due = None;
            }
            held.set(None);
            if let Some((has, [_, size, later])) = asked_for.or(lost.take().filter(|l| l.1[0] < 0.01 * spec.bangs.chance * self.glow)) {
                // (As much fuel as a charge at this load has; it goes off as it comes out, or a little later. No two are
                // alike: some are twice as strong as most, some half.)
                let air = c.inside().p * c.space(angle) / (R * c.inside().t);
                let fuel = (air / (spec.fuel.lambda * spec.fuel.needs)).min(most) * has;
                let heat = 1e6 * spec.fuel.heat * fuel * 0.01 * spec.bangs.share * size;
                let waits = (c.exhaust.opens + CYCLE - angle).rem_euclid(CYCLE) / omega + 2e-3 * later;
                self.bangs.push(Bang { bank: spec.layout.bank[k] - 1, waits, gone: 0.0, heat });
            }
            // What the structure feels: how fast the pressure rises (bar/ms), and each valve as it seats.
            let after = c.inside().p;
            let mut knock = 1e-8 * (after - self.was.pressure[k]) / dt;
            self.was.pressure[k] = after;
            for (j, hole) in [by_intake, by_exhaust].into_iter().enumerate() {
                if hole <= 0.0 && self.was.lift[k][j] > 0.0 {
                    // (A blow as strong as the speed: spread over this step.)
                    knock += spec.structure.valves * omega * 2e-7 / dt;
                }
                self.was.lift[k][j] = hole;
            }
            self.thin[EACH * self.tails.len() + 4 + k].put(knock);
        }

        self.turn = turn.get();
        for b in &mut self.bangs {
            b.waits -= dt;
            if b.waits <= 0.0 {
                // (It swells and dies as a sine's square.)
                let lasts = 1e-3 * spec.bangs.lasts;
                let part = (std::f64::consts::PI * (b.gone / lasts).min(1.0)).sin().powi(2) * 2.0 * dt / lasts;
                self.secondaries[b.bank].warm(b.heat * part);
                b.gone += dt;
            }
        }
        self.bangs.retain(|b| b.gone < 1e-3 * spec.bangs.lasts);

        // The collectors.
        for (b, node) in self.collectors.iter_mut().enumerate() {
            for (j, k) in self.fed[b].iter().enumerate() {
                let f = node.meet(j, self.primaries[*k].face(Side::Finish));
                self.primaries[*k].end(Side::Finish, f);
            }
            let f = node.meet(self.fed[b].len(), self.secondaries[b].face(Side::Start));
            self.secondaries[b].end(Side::Start, f);
        }
        if let Some(node) = &mut self.merge {
            let banks = self.secondaries.len();
            for (b, s) in self.secondaries.iter_mut().enumerate() {
                let f = node.meet(b, s.face(Side::Finish));
                s.end(Side::Finish, f);
            }
            let next = match &mut self.volute { Some(v) => v, None => &mut self.tails[0] };
            let f = node.meet(banks, next.face(Side::Start));
            next.end(Side::Start, f);
        }

        // The turbocharger.
        let mut drawn_in = Flux::default();
        let mut shaft = (0.0, 0.0);
        if let Some(t) = &mut self.turbo {
            let full = full_speed(spec);
            let (branch, behind) = self.branch.as_mut().expect("a turbocharger has a wastegate");
            let after = behind.inside().p;
            let wheel = 0.5e-3 * spec.turbo.turbine * t.speed;
            // Two rows of nozzles, the housing's and the wheel's, as wide together as one of the area told; between
            // them a room, which smooths the quickest of the pulses.
            let row = 1.27e-4 * spec.turbo.nozzle;
            let room = t.room.inside();
            let each = row / t.entries.len() as f64;
            let (mut into, mut before, mut total) = ([0.0; 3], 0.0, 0.0);
            for (e, (near, eddies)) in t.entries.iter_mut().enumerate() {
                let pipe = match &mut self.volute { Some(v) => v, None => &mut self.secondaries[e] };
                let (rho, u, p, temperature, y) = pipe.cell(pipe.n - 1);
                let gamma = Gas::<f64>::mix(y).gamma(temperature);
                before += p * power_of(1.0 + 0.5 * (gamma - 1.0) * u * u * rho / (gamma * p), gamma);
                total += 1.0;
                let rough = 1.0 + spec.noise.turbine * eddies.next(0.6 * wheel, 0.1e-3 * spec.turbo.turbine, dt);
                let area = pipe.bore(Side::Finish);
                let f = opening(pipe.face(Side::Finish), area, (each * rough).min(area), room, *near, within);
                *near = f.p;
                pipe.end(Side::Finish, f);
                into = [into[0] + f.mass, into[1] + f.energy, into[2] + f.burnt];
            }
            let gas = Gas::<f64>::mix(room.y);
            let gamma = gas.gamma(room.t);
            let mass = row * room.p / (R * room.t).sqrt() * passes((after / room.p).min(1.0).sqrt(), gamma).0;
            let ratio = (after / (before / total)).clamp(0.05, 1.0);
            let ideal = gas.cp(room.t) * room.t * (1.0 - power(ratio, (gamma - 1.0) / gamma));
            // (A wheel works best at seven tenths of the speed the gas would have.)
            let swift = wheel / (2.0 * ideal).sqrt().max(1.0);
            let work = mass * ideal * spec.turbo.efficiency * (1.0 - ((swift - 0.7) / 0.7).powi(2)).max(0.0);
            let heat = mass * gas.enthalpy(room.t);
            let strong = (spec.noise.turbine * mass).powi(2);
            rough[0] = (rough[0].0 + strong, rough[0].1 + strong * pace(0.6 * wheel, 0.1e-3 * spec.turbo.turbine));
            t.room.gain([into[0] - mass, into[1] - heat, into[2] - mass * room.y], dt);
            let (energy, burnt) = (heat - work, mass * room.y);
            behind.feed(mass, energy, burnt);
            // The wastegate, from the collectors to the tailpipe: opens as the plenum nears the boost asked for.
            // (Where the rules hold the fuel, the air goes no further than the mixture wants it.)
            let held = if spec.fuel.flow > 0.0 { (spec.fuel.flow_from / now.rpm).min(1.0) } else { 1.0 };
            let most = ((AIR.p + 1e5 * spec.turbo.boost) * held - AIR.p).max(0.0);
            let want = most * (now.rpm / spec.turbo.below).min(1.0) * (0.15 + 0.85 * now.pedal);
            let over = (plenum.p - AIR.p - want) / 1e5;
            t.spill = (t.spill + over * dt / 0.03).clamp(0.0, 1.0);
            let asks = (t.spill + 2.0 * over).clamp(0.0, 1.0);
            t.gate += (asks - t.gate) * dt / 0.01;
            // (Each collector feeds its part of the wastegate's pipe.)
            let share = 1.0 / self.collectors.len() as f64;
            let (w, area) = (branch.face(Side::Start), branch.bore(Side::Start) * share);
            let mut into = Flux::default();
            for (node, near) in self.collectors.iter_mut().zip(&mut t.near) {
                let f = if t.gate > 1e-3 { opening(w, area, 0.8 * area * t.gate, node.inside(), *near, within) } else { wall(w, area) };
                *near = if t.gate > 1e-3 { f.p } else { 0.0 };
                node.feed(f.mass, f.energy, f.burnt);
                into = Flux { mass: into.mass + f.mass, momentum: into.momentum + f.momentum, energy: into.energy + f.energy, burnt: into.burnt + f.burnt, p: into.p + share * f.p };
            }
            branch.end(Side::Start, into);
            let f = behind.meet(0, branch.face(Side::Finish));
            branch.end(Side::Finish, f);
            let tail = &mut self.tails[0];
            let f = behind.meet(1, tail.face(Side::Start));
            tail.end(Side::Start, f);
            // The compressor: its head falls from its best with the flow, and under two thirds of it too (it surges).
            let tip = 0.5e-3 * spec.turbo.compressor * t.speed;
            let (rho, _, p1, t1, _) = self.duct.cell(self.duct.n - 1);
            let x = t.charge / (t.best * t.speed / full * rho / 1.18).max(1e-6);
            let head = if x >= 0.7 { 1.08 * (1.0 - ((x - 0.7) / 1.25).powi(2)) } else if x >= 0.0 { 0.65 + 0.43 * (x / 0.7).powi(2) * (3.0 - 2.0 * x / 0.7) } else { 0.65 + x * x };
            let lift = spec.turbo.head * head.max(-0.3) * tip * tip;
            let cp = Gas::<f64>::mix(0.0).cp(t1);
            let ratio = power((1.0 + lift / (cp * t1)).max(0.3), 3.5);
            // (The cooler's core is fine enough to hold the air back by friction alone, some 5 kPa of it at full load:
            // without it the charge pipe and the plenum would go on swinging at idle.)
            let cooler = 5e3 * t.charge / t.best;
            t.charge += dt * 0.45 * round(1e-3 * p.bore) / (1e-3 * spec.turbo.charge) * (p1 * ratio - plenum.p - cooler);
            t.charge = t.charge.clamp(-0.3 * t.best, 2.0 * t.best);
            // The pop-off valve lets so much back round to the compressor's inlet that it never surges: what the engine
            // takes too little. (It goes by that, and not by the compressor's own flow, which swings when the valve
            // moves: the two would keep each other at it.)
            // (Over some strokes: each by itself draws in gulps, and between two the valve would think it took nothing.)
            t.taken += (-gained[0] - t.taken) * dt / 0.02;
            let takes_in = t.taken;
            let needs = if spec.turbo.popoff > 0.5 { (0.95 * t.best * t.speed / full * rho / 1.18 - takes_in).max(0.0) } else { 0.0 };
            t.round += (needs - t.round) * dt / if needs > t.round { 0.01 } else { 0.05 };
            drawn_in = drawn(self.duct.face(Side::Finish), self.duct.bore(Side::Finish), t.charge - t.round);
            self.duct.end(Side::Finish, drawn_in);
            let takes = t.charge.abs() * lift.max(0.0) / spec.turbo.efficiency;
            t.speed = (t.speed + dt * (work - takes - 0.02 * work) / (spec.turbo.inertia.min(self.lightest) * t.speed)).clamp(0.05 * full, 1.3 * full);
            shaft = (t.speed, work);
        } else {
            let f = opening(self.duct.face(Side::Finish), self.duct.bore(Side::Finish), self.duct.bore(Side::Finish), plenum, 0.0, within);
            self.duct.end(Side::Finish, f);
            gained = [gained[0] + f.mass, gained[1] + f.energy, gained[2] + f.burnt];
        }
        // (With its own pipes each bank's secondary goes straight on into its tailpipe.)
        if self.merge.is_none() && self.turbo.is_none() {
            for (s, t) in self.secondaries.iter_mut().zip(&mut self.tails) {
                let f = straight_on(s, t);
                s.end(Side::Finish, f);
                t.end(Side::Start, Flux { mass: -f.mass, energy: -f.energy, burnt: -f.burnt, momentum: f.momentum, p: f.p });
            }
        }

        // The mouths.
        let tails = self.tails.len();
        for (k, (tail, mouth)) in self.tails.iter_mut().zip(&mut self.mouths).enumerate() {
            let w = tail.face(Side::Finish);
            let f = mouth.meet(w, AIR, within);
            tail.end(Side::Finish, f);
            let change = (mouth.flow - self.was.tails[k]) / dt;
            self.was.tails[k] = mouth.flow;
            self.thin[EACH * k].put(change);
            self.thin[EACH * k + 1].put(mouth.flow / tail.bore(Side::Finish));
            let t = tail.cell(tail.n - 1).3;
            self.thin[EACH * k + 2].put(t);
            self.thin[EACH * k + 3].put(rough[k].0.sqrt() * R * t / AIR.p);
            self.thin[EACH * k + 4].put(rough[k].1 / rough[k].0.max(1e-30));
        }
        let w = self.duct.face(Side::Start);
        let f = self.inlet.meet(w, AIR, within);
        self.duct.end(Side::Start, f);
        let change = (self.inlet.flow - self.was.inlet) / dt;
        self.was.inlet = self.inlet.flow;
        self.thin[EACH * tails].put(change);
        self.thin[EACH * tails + 1].put(self.inlet.flow / self.duct.bore(Side::Start));
        self.thin[EACH * tails + 2].put(shaft.0);
        self.thin[EACH * tails + 3].put(shaft.1);

        // And everything a step on.
        for p in self.runners.iter_mut().chain(&mut self.primaries).chain(&mut self.secondaries).chain(&mut self.volute).chain(self.branch.iter_mut().map(|b| &mut b.0)).chain(&mut self.tails) {
            p.correct(dt);
        }
        self.duct.correct(dt);
        for n in self.collectors.iter_mut().chain(&mut self.merge).chain(self.branch.iter_mut().map(|b| &mut b.1)) {
            n.step(dt);
        }
        if self.turbo.is_some() {
            // (The charge comes from the cooler at one temperature.)
            let t = if drawn_in.mass > 0.0 { spec.turbo.cooled } else { plenum.t };
            gained = [gained[0] + drawn_in.mass, gained[1] + drawn_in.mass * Gas::<f64>::mix(0.0).enthalpy(t), gained[2]];
        }
        self.plenum.gain(gained, dt);

        let hot = match &self.volute { Some(v) => v, None => &self.secondaries[0] };
        let (_, _, p, t, _) = hot.cell(hot.n / 2);
        let end = &self.tails[0];
        for (sum, v) in self.sums.iter_mut().zip([1.0, plenum.p, p, t, end.cell(end.n - 1).3]) {
            *sum += v * dt;
        }
        self.steps += 1;
    }
}

/// A pressure's rise when a flow of this `lift` (T0 over T) is stopped.
#[inline(always)]
fn power_of(lift: f64, gamma: f64) -> f64 {
    power(lift, gamma / (gamma - 1.0))
}

/// What goes from one pipe's end straight into another's start.
fn straight_on<T: Real>(a: &Pipe<T>, b: &Pipe<T>) -> Flux {
    let (l, r) = (a.face(Side::Finish), b.face(Side::Start));
    let area = a.bore(Side::Finish).min(b.bore(Side::Start));
    let f = crate::pipe::hllc([l.rho, l.u, l.p, l.y], [r.rho, -r.u, r.p, r.y]);
    Flux { mass: f[0] * area, momentum: f[1] * area, energy: f[2] * area, burnt: f[3] * area, p: l.p }
}

/// The turbocharger's speed (rad/s) at the boost asked for: the tip's that
/// gives the head.
pub fn full_speed(spec: &Spec) -> f64 {
    let ratio = 1.0 + spec.turbo.boost * 1e5 / AIR.p;
    let head = 1010.0 * AIR.t * (ratio.powf(0.2857) - 1.0);
    (head / spec.turbo.head).sqrt().max(50.0) / (0.5e-3 * spec.turbo.compressor)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn engine(more: &str) -> Engine {
        let text = format!("name = a\n[layout]\nfires = 0 180 360 540\n[block]\nbore = 86\nstroke = 60\n[running]\nidle = 2000\nlimit = 12000\n{more}");
        let spec = Spec::read(&text).expect("an engine");
        Engine::new(&spec, 1, 1)
    }

    fn held(e: &mut Engine, rpm: f64, pedal: f64, seconds: f64) -> Take {
        let want = Want { rpm, pedal, fuel: 1.0 };
        e.set(want);
        let mut take = Take::default();
        for _ in 0..(seconds * RATE / 480.0) as usize {
            e.run(480, want, &mut take);
        }
        take
    }

    /// The swiftest change of the flow out of the tailpipe.
    fn sharpest(take: &Take) -> f32 {
        take.tail[0][0].iter().fold(0.0, |m, v| m.max(v.abs()))
    }

    #[test]
    fn charges_that_do_not_light_bang_while_the_exhaust_is_hot() {
        let off = "[fuel]\nfiring = 2\nmisses = 40\n[bangs]\nshare = 20\nchance = ";
        let [quiet, loud] = ["0", "100"].map(|chance| {
            let mut e = engine(&format!("{off}{chance}\n"));
            held(&mut e, 8000.0, 1.0, 0.2);
            assert!(e.glow > 0.5, "{}", e.glow);
            held(&mut e, 8000.0, 0.02, 0.05);
            let soon = held(&mut e, 8000.0, 0.02, 0.3);
            held(&mut e, 8000.0, 0.02, 3.0);
            assert!(e.glow < 0.4, "{}", e.glow);
            assert!(e.sound());
            sharpest(&soon)
        });
        assert!(loud > 1.3 * quiet, "{loud} against {quiet}");
    }

    #[test]
    fn a_shift_up_cuts_the_sparks_and_one_down_gives_the_engine_some() {
        let fuel = |blip: &str, from: f64, to: f64, pedal: f64| {
            let mut e = engine(&format!("blip = {blip}\n[bangs]\nchance = 0\n"));
            held(&mut e, from, pedal, 0.3);
            // (A shift of 60 ms; the gauges are read once a cycle.)
            for k in 1..=6 {
                e.run(480, Want { rpm: from + (to - from) * k as f64 / 6.0, pedal, fuel: 1.0 }, &mut Take::default());
            }
            e.gauges.fuel
        };
        let (on, up) = (fuel("0", 11_000.0, 10_900.0, 1.0), fuel("0", 11_000.0, 8500.0, 1.0));
        assert!(up < 0.1 * on, "{up} against {on}");
        let (off, down) = (fuel("0", 8500.0, 11_000.0, 0.0), fuel("60", 8500.0, 11_000.0, 0.0));
        assert!(down > 0.2 * on && down > 2.0 * off, "{down} against {off} and {on}");
    }

    #[test]
    fn it_tells_how_rough_its_flow_is() {
        let told = |valves: &str| {
            let take = held(&mut engine(&format!("[noise]\nvalves = {valves}\n")), 8000.0, 1.0, 0.2);
            let part = &take.tail[0][3][4800..];
            (part.iter().map(|v| (v * v) as f64).sum::<f64>() / part.len() as f64).sqrt()
        };
        let (none, some, more) = (told("0"), told("0.1"), told("0.2"));
        assert_eq!(none, 0.0);
        // (It breathes some 0.15 m3/s of hot gas.)
        assert!(some > 0.003 && some < 0.1, "{some}");
        assert!((more / some - 2.0).abs() < 0.2, "{more} against {some}");
    }

    #[test]
    fn however_much_bangs_the_gas_holds() {
        let mut e = engine("[bangs]\nchance = 100\nshare = 100\n[exhaust]\nsecondary = 60\n");
        held(&mut e, 11_000.0, 1.0, 0.1);
        let mut take = Take::default();
        // (The sparks cut at full load, time and again.)
        for k in 0..120 {
            e.run(240, Want { rpm: 11_000.0, pedal: 1.0, fuel: if k % 24 < 12 { 0.0 } else { 1.0 } }, &mut take);
        }
        assert!(e.sound() && take.tail[0][0].iter().all(|v| v.is_finite()));
        // (No hotter than a flame gets, or hardly.)
        assert!(take.tail[0][2].iter().all(|t| *t < 2700.0), "{}", take.tail[0][2].iter().fold(0.0f32, |m, v| m.max(*v)));
    }

    #[test]
    fn a_run_that_goes_on_from_another_does_not_click() {
        let mut a = engine("");
        held(&mut a, 8000.0, 1.0, 0.3);
        for every in [1, 3] {
            let mut b = Engine::<f64>::new(&a.spec, every, 2);
            b.follow(&a);
            let mut take = Take::default();
            b.run(4800, Want { rpm: 8000.0, pedal: 1.0, fuel: 1.0 }, &mut take);
            for x in [&take.tail[0][0], &take.inlet[0]] {
                let peak = |x: &[f32]| x.iter().fold(0.0f32, |m, v| m.max(v.abs()));
                assert!(peak(&x[..240]) < 1.4 * peak(&x[960..]), "{every}: {} and {}", peak(&x[..240]), peak(&x[960..]));
            }
        }
    }

    #[test]
    fn a_turbocharger_reaches_its_boost() {
        // What the real ones of 2026 are known for: 3.5 bar or more over the air's, some 120 000 rpm, and the rules'
        // 4.8 bar in all not passed.
        let spec = Spec::read(include_str!("../../../engines/f1-2026-v6-turbo.txt")).expect("an engine");
        let g = crate::measure::settled(&spec, Want { rpm: 10500.0, pedal: 1.0, fuel: 1.0 }, 1.0, 1).gauges;
        assert!(g.boost > 3.4 && g.boost < 3.8, "{} bar", g.boost);
        assert!(g.shaft > 112.0 && g.shaft < 128.0, "{} 000 rpm", g.shaft);
        assert!(g.power > 370.0 && g.power < 430.0, "{} kW", g.power);
    }

    #[test]
    fn a_turbocharged_engine_idles_without_a_swing() {
        let spec = Spec::read(include_str!("../../../engines/f1-2026-v6-turbo.txt")).expect("an engine");
        let want = Want { rpm: spec.running.idle, pedal: 0.0, fuel: 1.0 };
        let mut e = Engine::<f32>::new(&spec, 1, 1);
        e.set(want);
        e.run((2.0 * RATE) as usize, want, &mut Take::default());
        let mut take = Take::default();
        e.run(RATE as usize, want, &mut take);
        // (The inlet's stream, hundredths of a second together: what the ear would have as a boom.)
        let slow: Vec<f32> = take.inlet[1].chunks(480).map(|c| c.iter().sum::<f32>() / c.len() as f32).collect();
        let (low, high) = slow.iter().fold((f32::MAX, f32::MIN), |m, v| (m.0.min(*v), m.1.max(*v)));
        assert!(high - low < 0.1, "{low} to {high} m/s");
    }
}
