//! The engine's sound as a source and a filter, fitted to recordings.
//!
//! After engine-sim (ange-yaghi/engine-sim), which makes its sound from
//! a pressure pulse per cylinder, summed, jittered, given noise and
//! convolved with an impulse response. There the pulses come from a
//! simulation of the gas and the response from some recording; here
//! both are read off onboard recordings.
//!
//! A cycle of the engine (two turns of the crank) sounds as harmonics
//! of the cycle's frequency. What makes them is locked to the crank:
//! which cylinder fires when, and how unlike the cylinders are. What
//! they pass through (pipes, bodywork, the microphone) resonates at
//! frequencies that do not move with the revs. So harmonic k at rpm n,
//! at frequency f = k n / 120, is heard at the level
//!
//!   source(k) + filter(f)                                    (in dB)
//!
//! and as the revs move every harmonic slides along the filter, which
//! is what lets the two be told apart. The source is a waveform over
//! one cycle; the filter is an impulse response.

use crate::synth::Source;

/// Harmonics of the cycle kept: orders 0.5 to 120.
pub const K: usize = 240;
/// Templates by rpm: steps of 2 % from 3000.
const BASE: f64 = 3000.0;
const STEP: f64 = 0.02;
/// The filter's grid: 24 to the octave from 20 Hz.
const LOW: f64 = 20.0;
const PER_OCTAVE: f64 = 24.0;
const GRID: usize = 236;

/// The cycles of one recording at one rpm step and one throttle (0 full,
/// 1 part, 2 off), as one: the rpm, how many, each harmonic's mean
/// power, and its mean as a turning arrow (what is the same from cycle
/// to cycle; the rest is noise, or moves).
pub struct Template {
    pub recording: usize,
    pub class: usize,
    pub rpm: f64,
    pub n: usize,
    pub power: Vec<f64>,
    pub mean: Vec<(f64, f64)>,
    /// Each harmonic's change from one cycle to the next: half the mean
    /// square of it (what of its power is not the same in the cycle
    /// after).
    pub moves: Vec<f64>,
    /// The pedal its cycles had (0 to 1), their mean.
    pub load: f64,
    /// Made of every usable cycle over four rpm steps, however each
    /// fits (see `templates`): its harmonics' powers are right, its
    /// waveform is not to be trusted.
    pub loose: bool,
    /// Of a recording whose loudness was evened out: its level says
    /// nothing.
    pub pressed: bool,
    /// Of a recording added after the others' sound was judged.
    pub added: bool,
    /// What of it moves was read off the recording's spectrum (see
    /// `between`).
    pub told: bool,
}

/// The rpm steps a loose gathering spans.
const WIDE: usize = 4;

impl Template {
    /// The rpm step it stands at: a loose one at the middle of its four.
    pub fn step(&self) -> usize {
        let bin = ((self.rpm / BASE).ln() / STEP).max(0.0) as usize;
        if self.loose { bin / WIDE * WIDE + WIDE / 2 } else { bin }
    }

    /// Harmonic k's level (dB) and frequency (Hz); k from 1.
    pub fn level(&self, k: usize) -> f64 {
        10.0 * (self.power[k - 1] + 1e-30).log10()
    }

    pub fn frequency(&self, k: usize) -> f64 {
        k as f64 * self.rpm / 120.0
    }

    /// How much of harmonic k is the same from cycle to cycle: 1 all of
    /// it, 0 none.
    pub fn steady(&self, k: usize) -> f64 {
        let m = self.mean[k - 1];
        ((m.0 * m.0 + m.1 * m.1) / (self.power[k - 1] + 1e-30)).sqrt()
    }
}

/// The harmonics 1 to `K` of the cycle between two cuts: each as the
/// arrow whose length is the harmonic's amplitude.
pub fn harmonics(x: &[f32], from: f64, to: f64) -> Vec<(f64, f64)> {
    let mut all = harmonics_to(x, from, to, ((12_000.0 * (to - from) / 48_000.0) as usize).min(K));
    all.resize(K, (0.0, 0.0));
    all
}

/// The first `count` of them.
pub fn harmonics_to(x: &[f32], from: f64, to: f64, count: usize) -> Vec<(f64, f64)> {
    let mut c = vec![(0.0, 0.0); count];
    let (a, b) = (from.ceil().max(0.0) as usize, (to.ceil() as usize).min(x.len()));
    let length = to - from;
    for n in a..b {
        let v = x[n] as f64;
        let angle = -2.0 * std::f64::consts::PI * (n as f64 - from) / length;
        let (wr, wi) = (angle.cos(), angle.sin());
        let (mut pr, mut pi) = (wr, wi);
        for h in c.iter_mut() {
            h.0 += v * pr;
            h.1 += v * pi;
            (pr, pi) = (pr * wr - pi * wi, pr * wi + pi * wr);
        }
    }
    let n = (b.saturating_sub(a)).max(1) as f64;
    c.iter().map(|h| (2.0 * h.0 / n, 2.0 * h.1 / n)).collect()
}

/// How far along the cycle (in cycles) `b` is to be slid to lie
/// nearest `a`, judged on those of the first 36 harmonics `pick`
/// passes.
pub fn slide(a: &[(f64, f64)], b: &[(f64, f64)], pick: &dyn Fn(usize) -> bool) -> f64 {
    let ks: Vec<usize> = (1..=36).filter(|k| pick(*k)).collect();
    (0..576)
        .map(|g| g as f64 / 576.0)
        .fold((f64::MIN, 0.0), |best, s| {
            let v: f64 = ks
                .iter()
                .map(|k| {
                    let w = 2.0 * std::f64::consts::PI * *k as f64 * s;
                    let (x, y) = (a[k - 1], b[k - 1]);
                    (x.0 * y.0 + x.1 * y.1) * w.cos() - (x.0 * y.1 - x.1 * y.0) * w.sin()
                })
                .sum();
            if v > best.0 { (v, s) } else { best }
        })
        .1
}

/// Harmonic k (from 1) of a cycle slid along by `s` cycles.
pub fn slid(h: (f64, f64), k: usize, s: f64) -> (f64, f64) {
    let w = 2.0 * std::f64::consts::PI * k as f64 * s;
    (h.0 * w.cos() - h.1 * w.sin(), h.0 * w.sin() + h.1 * w.cos())
}

pub fn class(load: f32) -> usize {
    if load >= 0.95 {
        0
    } else if load > 0.05 {
        1
    } else {
        2
    }
}

/// Each recording's clean cycles (those that fit its own shape by 0.7
/// or better), gathered by rpm step and throttle; where there are
/// eight or more. Of one channel, or of all as one.
///
/// Under a recording's `loose` rpm, where four steps together (8 % of
/// rpm) hold no ten clean cycles at one step, every usable cycle in the
/// four counts as one gathering, however it fits; where there are
/// twelve or more. (At low revs a lap has few cycles, the revs never
/// rest, and off the pedal the cycles repeat poorly: few pass. Their
/// lengths are still the tracker's, so each harmonic's power is right.
/// Where each is cut along the cycle is not: taken as cut they seem to
/// move from one to the next twice as much as they do, 63 % of the
/// power from 400 to 1200 Hz against 23 % once each is slid to where
/// it best fits the one before. So a loose gathering's cycles are slid
/// to fit: onto the mean so far for the waveform, and onto the cycle
/// before for what moves, where the slide for the even harmonics is
/// found on the odd ones of the first 36 and the other way about, and
/// for those above on all 36: found on the harmonics it is judged by,
/// a slide makes noise look steady.)
pub fn templates(sources: &[Source], rate: f64, channel: Option<usize>) -> Vec<Template> {
    let mut out = Vec::new();
    for (r, s) in sources.iter().enumerate() {
        let mono: Vec<f32> = match channel {
            Some(c) => s.x[c.min(s.x.len() - 1)].clone(),
            None => (0..s.x[0].len()).map(|k| s.x.iter().map(|c| c[k]).sum::<f32>() / s.x.len() as f32).collect(),
        };
        let step = |i: usize| ((s.cycles.rpm(i, rate) / BASE).ln() / STEP).max(0.0) as usize;
        let clean = gather(s, &mono, rate, r, false, &|i| s.cycles.fit[i] >= 0.7 && !(s.every && s.cycles.rpm(i, rate) < s.loose), &step, 8);
        let covered: std::collections::BTreeSet<(usize, usize)> = clean.iter().filter(|t| t.n >= 10).map(|t| (t.class, t.step() / WIDE)).collect();
        let mut clean = clean;
        let mut loose = gather(s, &mono, rate, r, true, &|i| s.cycles.rpm(i, rate) < s.loose && !covered.contains(&(class(s.load[i]), step(i) / WIDE)), &|i| if s.every { 0 } else { step(i) / WIDE }, 12);
        let between = between(s, &mono, rate);
        let mut sum = |t: &mut Template| {
            let bin = ((t.rpm / BASE).ln() / STEP).max(0.0) as usize;
            let (from, to) = match (t.loose, s.every) {
                (false, _) => (bin, bin + 1),
                (true, false) => (bin / WIDE * WIDE, bin / WIDE * WIDE + WIDE),
                (true, true) => (0, ((s.loose / BASE).ln() / STEP).max(0.0) as usize + 1),
            };
            let mut all = Between { line: vec![0.0; K], floor: vec![0.0; K], share: vec![Vec::new(); K], n: 0 };
            for (_, b) in between.range((t.class, from)..(t.class, to)) {
                all.n += b.n;
                for k in 0..K {
                    all.line[k] += b.line[k];
                    all.floor[k] += b.floor[k];
                    all.share[k].extend(&b.share[k]);
                }
            }
            if all.n < 3 {
                return;
            }
            let measured: Vec<usize> = (0..K).filter(|k| all.line[*k] + all.floor[*k] > 0.0 && t.power[*k] > 0.0).collect();
            if t.loose && s.every {
                // (An idle: its harmonics' powers too. Cut cycle by cycle, with marks a few per cent out, each of
                // its few strong lines spills into the harmonics beside it.)
                let (old, new) = measured.iter().fold((0.0, 0.0), |s, k| (s.0 + t.power[*k], s.1 + all.line[*k] + all.floor[*k]));
                for k in &measured {
                    t.power[*k] = (all.line[*k] + all.floor[*k]) / new * old;
                }
            }
            if s.pressed {
                // (A recording made to be heard, not the car's own microphone: a film's, in a garage and beside a
                // pit lane. What lies between its lines is the room's as much as the engine's, 60 to 85 % of it at
                // idle, and was played as the exhaust's own noise at the revs only the film covers: in the pits
                // and off the line. Its lines alone are kept, and the noise's share is the other recordings'.)
                for k in measured {
                    t.power[k] *= all.line[k] / (all.line[k] + all.floor[k]);
                }
                return;
            }
            for k in measured {
                // (The noise's share: the middle one of the stretches'. A kerb, the plank on the road or a stretch
                // the revs were lost in is all noise, and a few of them would carry a sum.)
                let shares = &mut all.share[k];
                shares.sort_by(|a, b| a.total_cmp(b));
                t.moves[k] = t.power[k] * shares[shares.len() / 2] as f64;
            }
            t.told = true;
        };
        clean.iter_mut().for_each(&mut sum);
        loose.iter_mut().for_each(&mut sum);
        out.extend(clean);
        out.extend(loose);
    }
    // Where a gathering has no eight cycles on end: as the others of its throttle have it, by third octave.
    let mut share = [vec![(0.0, 0.0); 30], vec![(0.0, 0.0); 30], vec![(0.0, 0.0); 30]];
    for t in out.iter().filter(|t| t.told) {
        for k in 1..=K {
            let a = &mut share[t.class][third(t.frequency(k))];
            *a = (a.0 + t.moves[k - 1], a.1 + t.power[k - 1]);
        }
    }
    for t in out.iter_mut().filter(|t| !t.told) {
        for k in 1..=K {
            let a = share[t.class][third(t.frequency(k))];
            if a.1 > 0.0 {
                t.moves[k - 1] = t.power[k - 1] * a.0 / a.1;
            }
        }
    }
    out
}

/// The noise's swelling and dying through the cycle: by bands that end at
/// these frequencies (Hz; the last has the rest), as so many harmonics of
/// the cycle.
pub const PULSE_TO: [f64; 3] = [700.0, 2000.0, 4500.0];
const PULSES: usize = 24;

/// How what does not repeat swells and dies through the cycle, for each of
/// an engine's tables from a recording with nothing but the engine in it:
/// for each band what the noise's amplitude is to be multiplied by along
/// the cycle, its mean square 1, as harmonics 0 to `PULSES` of it (the
/// real parts and the imaginary in turn; those under 0 are their mirrors).
/// Laid along the cycle as the table is.
pub fn pulses(s: &Source, rate: f64, channel: usize, engine: &Engine) -> [Vec<Vec<Vec<f64>>>; 3] {
    let x = &s.x[channel.min(s.x.len() - 1)];
    let step = |rpm: f64| ((rpm / BASE).ln() / STEP).max(0.0) as usize;
    let mut cells: std::collections::BTreeMap<(usize, usize), Vec<Vec<(f64, f64)>>> = std::collections::BTreeMap::new();
    for i in (0..s.cycles.len()).filter(|i| s.usable[*i]) {
        cells.entry((class(s.load[i]), step(s.cycles.rpm(i, rate)))).or_default().push(harmonics(x, s.cycles.marks[i], s.cycles.marks[i + 1]));
    }
    [0, 1, 2].map(|c| {
        engine.tables[c].iter().zip(&engine.turns[c]).map(|(t, turned)| {
            let of = cells.get(&(c, step(t.rpm))).map_or(&[][..], Vec::as_slice);
            let count = of.len() as f64;
            let mean: Vec<(f64, f64)> = (0..K).map(|k| of.iter().fold((0.0, 0.0), |m, h| (m.0 + h[k].0 / count, m.1 + h[k].1 / count))).collect();
            let end = |f: f64| ((f * 120.0 / t.rpm) as usize).min(K);
            let mut from = 0;
            PULSE_TO.iter().copied().chain([11_500.0]).map(|f| {
                let (a, b) = (from, end(f).max(from));
                from = b;
                let mut flat = vec![0.0; 2 * (PULSES + 1)];
                flat[0] = 1.0;
                // The power's harmonics through the cycle: each pair of the noise's, so far apart.
                let mut power = vec![(0.0f64, 0.0f64); PULSES + 1];
                for (m, p) in power.iter_mut().enumerate().filter(|(m, _)| a + m < b) {
                    for h in of {
                        for k in a + m..b {
                            let (u, v) = ((h[k].0 - mean[k].0, h[k].1 - mean[k].1), (h[k - m].0 - mean[k - m].0, h[k - m].1 - mean[k - m].1));
                            *p = (p.0 + u.0 * v.0 + u.1 * v.1, p.1 + u.1 * v.0 - u.0 * v.1);
                        }
                    }
                    let pairs = count * (b - a - m) as f64;
                    *p = (p.0 / pairs, p.1 / pairs);
                }
                let whole = power[0].0;
                if count < 8.0 || whole <= 0.0 {
                    return flat;
                }
                // (As much of each as is not the chance of so few cycles.)
                for (m, p) in power.iter_mut().enumerate().skip(1).filter(|(m, _)| a + m < b) {
                    let chance = 1.0 / (count * (b - a - m) as f64);
                    let keeps = (1.0 - chance * whole * whole / (p.0 * p.0 + p.1 * p.1).max(1e-300)).max(0.0);
                    *p = (p.0 * keeps, p.1 * keeps);
                }
                const AROUND: usize = 256;
                let angle = |m: usize, n: usize| 2.0 * std::f64::consts::PI * (m * n % AROUND) as f64 / AROUND as f64;
                let size: Vec<f64> = (0..AROUND)
                    .map(|n| {
                        let p = 1.0 + 2.0 * (1..=PULSES).map(|m| (power[m].0 * angle(m, n).cos() - power[m].1 * angle(m, n).sin()) / whole).sum::<f64>();
                        p.max(0.01).sqrt()
                    })
                    .collect();
                let mut g: Vec<(f64, f64)> = (0..=PULSES)
                    .map(|m| {
                        let sum = size.iter().enumerate().fold((0.0, 0.0), |s, (n, v)| (s.0 + v * angle(m, n).cos(), s.1 - v * angle(m, n).sin()));
                        let (sin, cos) = (2.0 * std::f64::consts::PI * m as f64 * turned).sin_cos();
                        let (re, im) = (sum.0 / AROUND as f64, sum.1 / AROUND as f64);
                        (re * cos - im * sin, re * sin + im * cos)
                    })
                    .collect();
                let square = g[0].0 * g[0].0 + 2.0 * g[1..].iter().map(|v| v.0 * v.0 + v.1 * v.1).sum::<f64>();
                g.iter_mut().for_each(|v| *v = (v.0 / square.sqrt(), v.1 / square.sqrt()));
                g.iter().flat_map(|v| [v.0, v.1]).collect()
            }).collect()
        }).collect()
    })
}

/// How long what moves of a harmonic keeps (cycles; and up to which
/// frequency, Hz): what moves is what lies between the lines (see
/// `between`), so it keeps for less than a sixth of a cycle, which
/// spreads it evenly from a harmonic to the next. (It was a cycle up to
/// 400 Hz, when what moved was what changed from a cycle to the next:
/// that gathers it about the harmonic, a flutter of some 10 Hz.)
pub const BETWEEN: (f64, f64) = (0.15, 1.0e9);

/// Cycles on end that are read as one stretch (see `between`).
const SPAN: usize = 8;

/// A stretch's harmonics, summed over stretches: what of each is a line,
/// and what lies between the lines, as much of it as one harmonic's
/// share of the spectrum holds.
struct Between {
    line: Vec<f64>,
    floor: Vec<f64>,
    /// Each stretch's own: the floor's share of each harmonic.
    share: Vec<Vec<f32>>,
    n: usize,
}

/// What of a recording's harmonics is noise, by rpm step and throttle,
/// read off its spectrum.
///
/// (Taken from one cycle to the next, as it was, a harmonic that is cut
/// a little early or late looks as if it had moved: by 2 pi k times the
/// error, so with marks 1 % out every harmonic from the thirtieth up
/// reads as noise, and was played as noise. Gasly's pole at Monza has
/// lines 20 dB and more over what lies between them up to 2.5 kHz; ours
/// had a haze 10 to 15 dB over the recording's between its lines, and
/// an idle that was a blur of every harmonic where the car's is a few
/// thin lines.)
///
/// Eight cycles on end, of one throttle, are laid along the cycle: the
/// marks' own parabola gives where each part of a cycle is in time
/// (which takes the rising and falling of the revs out, and most of the
/// marks' error), the stretch is read at even steps of the cycle, and
/// its spectrum has each harmonic at every eighth point. Where the
/// cycles lie is then tried about that: their length 4 % either way,
/// how fast it changes and how that changes in turn (the revs swing for
/// a tenth of a second after a shift, and a car in a low gear gathers
/// revs unevenly), each in turn for the sharpest lines among the first
/// 24 and then finer among the first 48. (With the length alone tried,
/// a stretch the revs changed in read as noisier than it was, and those
/// are most of the stretches off the pedal and in the low gears.) A
/// line is what stands within two points of a harmonic over the level
/// of the three points either side further out; the floor is that
/// level over a harmonic's eight points.
fn between(s: &Source, mono: &[f32], rate: f64) -> std::collections::BTreeMap<(usize, usize), Between> {
    use crate::fft::{hann, Fft};
    let sizes = [SPAN * 64, SPAN * 512, SPAN * 1024, SPAN * 128];
    let fft: Vec<Fft> = sizes.iter().map(|n| Fft::new(*n)).collect();
    let window: Vec<Vec<f32>> = sizes.iter().map(|n| hann(*n)).collect();
    let at = |x: f64| -> f32 {
        let i = x.floor();
        let (i, t) = (i as isize, (x - i) as f32);
        if i < 1 || i as usize + 2 >= mono.len() {
            return 0.0;
        }
        let i = i as usize;
        let (a, b, c, d) = (mono[i - 1], mono[i], mono[i + 1], mono[i + 2]);
        b + 0.5 * t * (c - a + t * (2.0 * a - 5.0 * b + 4.0 * c - d + t * (3.0 * (b - c) + d - a)))
    };
    let mut out = std::collections::BTreeMap::new();
    let half = (SPAN / 2) as f64;
    let mut i = 0;
    while i + SPAN < s.cycles.len() {
        let c = class(s.load[i + SPAN / 2]);
        if !(i..i + SPAN).all(|j| s.usable[j] && class(s.load[j]) == c) {
            i += 1;
            continue;
        }
        // The marks' parabola about the stretch's middle.
        let (mut s0, mut s1, mut s2, mut m0, mut m1, mut m2) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
        for j in 0..=SPAN {
            let (x, m) = (j as f64 - half, s.cycles.marks[i + j]);
            s0 += 1.0;
            s1 += x * x;
            s2 += x.powi(4);
            m0 += m;
            m1 += x * m;
            m2 += x * x * m;
        }
        let (a, b, c2) = ((m0 * s2 - m2 * s1) / (s0 * s2 - s1 * s1), m1 / s1, (m2 * s0 - m0 * s1) / (s0 * s2 - s1 * s1));
        // (Tried: the length's stretch, and how far the stretch's ends are moved, in cycles, by a square and by
        // a cube.)
        let read = |size: usize, by: [f64; 3]| -> Vec<f64> {
            let n = sizes[size];
            let mut re: Vec<f32> = (0..n)
                .map(|j| {
                    let x = j as f64 * SPAN as f64 / n as f64 - half;
                    let u = x / half;
                    at(a + by[0] * b * x + c2 * x * x + b * (by[1] * u * u + by[2] * u * u * u)) * window[size][j]
                })
                .collect();
            let mut im = vec![0.0f32; n];
            fft[size].forward(&mut re, &mut im);
            (0..n / 2).map(|k| ((re[k] as f64).powi(2) + (im[k] as f64).powi(2)) / (n as f64).powi(2)).collect()
        };
        let sharp = |size: usize, to: usize, by: [f64; 3]| -> f64 {
            let p = read(size, by);
            (2..=to).map(|k| p[k * SPAN].sqrt()).sum::<f64>() / p[SPAN..(to + 1) * SPAN].iter().sum::<f64>().max(1e-30).sqrt()
        };
        let mut by = [1.0, 0.0, 0.0];
        for (size, to, steps) in [(0, 24, [(16, 0.0025), (8, 0.02), (4, 0.02)]), (3, 48, [(4, 0.000625), (4, 0.005), (4, 0.005)])] {
            for (which, (count, step)) in steps.iter().enumerate() {
                let from = by[which];
                let mut best = f64::MIN;
                for e in -*count..=*count {
                    let mut tried = by;
                    tried[which] = from + *step * e as f64;
                    let v = sharp(size, to, tried);
                    if v > best {
                        (best, by) = (v, tried);
                    }
                }
            }
        }
        let length = b * by[0];
        let p = read(if length > 700.0 { 2 } else { 1 }, by);
        let step = ((s.cycles.rpm(i + SPAN / 2, rate) / BASE).ln() / STEP).max(0.0) as usize;
        let e = out.entry((c, step)).or_insert_with(|| Between { line: vec![0.0; K], floor: vec![0.0; K], share: vec![Vec::new(); K], n: 0 });
        for k in 1..=K {
            let mid = k * SPAN;
            if mid + 5 >= p.len() || k as f64 * rate / length > 12_000.0 {
                break;
            }
            let near: f64 = p[mid - 2..=mid + 2].iter().sum();
            let far = (p[mid - 5] + p[mid - 4] + p[mid - 3] + p[mid + 3] + p[mid + 4] + p[mid + 5]) / 6.0;
            let (line, floor) = ((near - 5.0 * far).max(0.0), SPAN as f64 * far);
            e.line[k - 1] += line;
            e.floor[k - 1] += floor;
            e.share[k - 1].push((floor / (line + floor).max(1e-30)) as f32);
        }
        e.n += 1;
        i += SPAN / 2;
    }
    out
}

/// A recording's usable cycles that `take` passes, as one template for
/// each throttle and `cell` holding `least` or more.
#[allow(clippy::too_many_arguments)]
fn gather(s: &Source, mono: &[f32], rate: f64, recording: usize, loose: bool, take: &dyn Fn(usize) -> bool, cell: &dyn Fn(usize) -> usize, least: usize) -> Vec<Template> {
    let mut cells: std::collections::BTreeMap<(usize, usize), (Template, usize)> = std::collections::BTreeMap::new();
    let mut last: Option<(usize, Vec<(f64, f64)>)> = None;
    for i in 0..s.cycles.len() {
        if !s.usable[i] || !take(i) {
            continue;
        }
        let rpm = s.cycles.rpm(i, rate);
        let (t, pairs) = cells.entry((class(s.load[i]), cell(i))).or_insert_with(|| {
            (Template { recording, class: class(s.load[i]), rpm: 0.0, n: 0, power: vec![0.0; K], mean: vec![(0.0, 0.0); K], moves: vec![0.0; K], load: 0.0, loose, pressed: s.pressed, added: s.added, told: false }, 0)
        });
        let mut h = harmonics(mono, s.cycles.marks[i], s.cycles.marks[i + 1]);
        if loose && t.n > 0 {
            let by = slide(&t.mean, &h, &|_| true);
            h = h.iter().enumerate().map(|(k, v)| slid(*v, k + 1, by)).collect();
        }
        if let Some((_, before)) = last.as_ref().filter(|l| l.0 + 1 == i) {
            let by = if loose { [slide(before, &h, &|k| k % 2 == 0), slide(before, &h, &|k| k % 2 == 1), slide(before, &h, &|_| true)] } else { [0.0; 3] };
            for k in 0..K {
                let now = slid(h[k], k + 1, by[if k + 1 > 36 { 2 } else { (k + 1) % 2 }]);
                t.moves[k] += 0.5 * ((now.0 - before[k].0).powi(2) + (now.1 - before[k].1).powi(2));
            }
            *pairs += 1;
        }
        for k in 0..K {
            t.power[k] += h[k].0 * h[k].0 + h[k].1 * h[k].1;
            t.mean[k] = (t.mean[k].0 + h[k].0, t.mean[k].1 + h[k].1);
        }
        t.rpm += rpm.ln();
        t.load += s.load[i] as f64;
        t.n += 1;
        last = Some((i, h));
    }
    let mut out = Vec::new();
    for (_, (mut t, pairs)) in cells {
        if t.n < least {
            continue;
        }
        let n = t.n as f64;
        t.rpm = (t.rpm / n).exp();
        t.load /= n;
        t.power.iter_mut().for_each(|p| *p /= n);
        t.mean.iter_mut().for_each(|m| *m = (m.0 / n, m.1 / n));
        for k in 0..K {
            // (Too few pairs: all that is not the mean.)
            t.moves[k] = if pairs >= 4 { t.moves[k] / pairs as f64 } else { (t.power[k] - t.mean[k].0.powi(2) - t.mean[k].1.powi(2)).max(0.0) };
        }
        out.push(t);
    }
    out
}

fn grid(f: f64) -> Option<usize> {
    let m = (PER_OCTAVE * (f / LOW).log2()).round();
    (m >= 0.0 && (m as usize) < GRID).then_some(m as usize)
}

/// The fit, all in dB: the source by throttle and harmonic, the filter
/// on its grid, each recording's own colour by third octave (kept
/// small: what the recordings share is the filter's), and each
/// template's level.
pub struct Fit {
    /// What part throttle and none do to the filter, by third octave
    /// (full throttle: nought).
    pub tilt: [Vec<f64>; 3],
    pub source: [Vec<f64>; 3],
    pub filter: Vec<f64>,
    pub colour: Vec<Vec<f64>>,
    pub level: Vec<f64>,
}

/// The harmonics of a template that count: up to 10 kHz, and within 30
/// dB of its loudest (the rest is mostly not the engine's).
fn counted(t: &Template) -> Vec<usize> {
    let top = (1..=K).map(|k| t.level(k)).fold(f64::MIN, f64::max);
    (1..=K).filter(|k| t.frequency(*k) <= 10_000.0 && t.level(*k) > top - 30.0 && grid(t.frequency(*k)).is_some()).collect()
}

pub(crate) fn third(f: f64) -> usize {
    ((3.0 * (f / LOW).log2()).round().max(0.0) as usize).min(29)
}

impl Fit {
    /// What the fit says of harmonic k of a template (dB), its level
    /// apart.
    pub fn shape(&self, t: &Template, k: usize) -> f64 {
        let f = t.frequency(k);
        self.source[t.class][k - 1] + self.at(f) + self.colour[t.recording][third(f)] + self.tilt[t.class][third(f)]
    }

    /// The filter at a frequency (dB), on the line between its grid's
    /// points.
    pub fn at(&self, f: f64) -> f64 {
        let m = (PER_OCTAVE * (f / LOW).log2()).clamp(0.0, (GRID - 1) as f64);
        let (lo, part) = (m.floor() as usize, m - m.floor());
        self.filter[lo] + (self.filter[(lo + 1).min(GRID - 1)] - self.filter[lo]) * part
    }
}

/// Fit the templates `use_it` passes: each part in turn the weighted
/// mean of what the others leave, sixty rounds.
///
/// The source is fitted for the harmonics up to `source_to` only (none:
/// the filter alone; the higher ones are left to the filter, which
/// foretells unheard revs better without them).
pub fn fit(templates: &[Template], recordings: usize, use_it: &dyn Fn(&Template) -> bool, source_to: usize) -> Fit {
    let mut fit = Fit {
        tilt: [vec![0.0; 30], vec![0.0; 30], vec![0.0; 30]],
        source: [vec![0.0; K], vec![0.0; K], vec![0.0; K]],
        filter: vec![0.0; GRID],
        colour: vec![vec![0.0; 30]; recordings],
        level: vec![0.0; templates.len()],
    };
    // (An added recording's templates take no part: the fit is the one the others had without it, and they are
    // set against it afterwards, with no colour of their own. A colour by third octave has each of an idle's
    // low harmonics to itself, and took the idle's strongest lines for the recording's: played 5 dB short.)
    let used: Vec<(usize, &Template, Vec<usize>)> =
        templates.iter().enumerate().filter(|(_, t)| use_it(t) && !t.added).map(|(i, t)| (i, t, counted(t))).collect();
    for _ in 0..60 {
        // Levels.
        for (i, t, ks) in &used {
            let sum: f64 = ks.iter().map(|k| t.level(*k) - fit.shape(t, *k)).sum();
            fit.level[*i] = sum / ks.len().max(1) as f64;
        }
        // The source.
        let mut acc = [vec![(0.0, 0.0); K], vec![(0.0, 0.0); K], vec![(0.0, 0.0); K]];
        for (i, t, ks) in &used {
            let w = t.n as f64;
            for k in ks {
                let rest = t.level(*k) - fit.level[*i] - fit.shape(t, *k) + fit.source[t.class][k - 1];
                let a = &mut acc[t.class][k - 1];
                *a = (a.0 + w * rest, a.1 + w);
            }
        }
        for c in 0..3 {
            for k in 0..K {
                if acc[c][k].1 > 0.0 && k < source_to {
                    fit.source[c][k] = acc[c][k].0 / acc[c][k].1;
                }
            }
            // (The source's mean is the level's to carry.)
            let mean = fit.source[c][..source_to].iter().sum::<f64>() / source_to.max(1) as f64;
            fit.source[c][..source_to].iter_mut().for_each(|v| *v -= mean);
        }
        // The filter.
        let mut acc = vec![(0.0, 0.0); GRID];
        for (i, t, ks) in &used {
            let w = t.n as f64;
            for k in ks {
                let f = t.frequency(*k);
                if let Some(m) = grid(f) {
                    let rest = t.level(*k) - fit.level[*i] - fit.shape(t, *k) + fit.at(f);
                    acc[m] = (acc[m].0 + w * rest, acc[m].1 + w);
                }
            }
        }
        let raw: Vec<Option<f64>> = acc.iter().map(|a| (a.1 > 0.0).then(|| a.0 / a.1)).collect();
        // (Points no harmonic fell on take their neighbours'; then a
        // light smoothing.)
        let known: Vec<usize> = (0..GRID).filter(|m| raw[*m].is_some()).collect();
        if known.is_empty() {
            break;
        }
        let filled: Vec<f64> = (0..GRID)
            .map(|m| {
                let near = known.iter().min_by_key(|k| (**k as i64 - m as i64).abs()).copied().unwrap_or(0);
                raw[m].or(raw[near]).unwrap_or(0.0)
            })
            .collect();
        for m in 0..GRID {
            let (a, b) = (m.saturating_sub(1), (m + 1).min(GRID - 1));
            fit.filter[m] = 0.25 * filled[a] + 0.5 * filled[m] + 0.25 * filled[b];
        }
        // (The filter's mean is the levels' to carry: passed on at
        // once, or the colours, fitted next, would take it.)
        let mean = known.iter().map(|m| fit.filter[*m]).sum::<f64>() / known.len() as f64;
        fit.filter.iter_mut().for_each(|v| *v -= mean);
        for (i, _, _) in &used {
            fit.level[*i] += mean;
        }
        // Each recording's colour, held towards nought.
        let mut acc = vec![vec![(0.0, 0.0); 30]; recordings];
        for (i, t, ks) in &used {
            let w = t.n as f64;
            for k in ks {
                let b = third(t.frequency(*k));
                let rest = t.level(*k) - fit.level[*i] - fit.shape(t, *k) + fit.colour[t.recording][b];
                let a = &mut acc[t.recording][b];
                *a = (a.0 + w * rest, a.1 + w);
            }
        }
        for r in 0..recordings {
            for b in 0..30 {
                fit.colour[r][b] = acc[r][b].0 / (acc[r][b].1 + 200.0);
            }
        }
        // What the throttle does.
        let mut acc = [vec![(0.0, 0.0); 30], vec![(0.0, 0.0); 30], vec![(0.0, 0.0); 30]];
        for (i, t, ks) in &used {
            let w = t.n as f64;
            for k in ks {
                let b = third(t.frequency(*k));
                let rest = t.level(*k) - fit.level[*i] - fit.shape(t, *k) + fit.tilt[t.class][b];
                let a = &mut acc[t.class][b];
                *a = (a.0 + w * rest, a.1 + w);
            }
        }
        for c in 1..3 {
            for b in 0..30 {
                fit.tilt[c][b] = acc[c][b].0 / (acc[c][b].1 + 50.0);
            }
            let mean = fit.tilt[c].iter().sum::<f64>() / 30.0;
            fit.tilt[c].iter_mut().for_each(|v| *v -= mean);
            for (i, t, _) in &used {
                if t.class == c {
                    fit.level[*i] += mean;
                }
            }
        }
    }
    for (i, t) in templates.iter().enumerate().filter(|(_, t)| use_it(t) && t.added) {
        let ks = counted(t);
        fit.level[i] = ks.iter().map(|k| t.level(*k) - fit.shape(t, *k)).sum::<f64>() / ks.len().max(1) as f64;
    }
    fit
}

/// How far the fit is from a template's harmonics (dB, root mean
/// square over those within `within` dB of its loudest), the best
/// level given; and the same for another template's harmonics taken as
/// they are, harmonic for harmonic (what playing its cycles faster or
/// slower gives).
pub fn apart(fit: &Fit, t: &Template, other: Option<&Template>, within: f64) -> (f64, f64) {
    let top = (1..=K).map(|k| t.level(k)).fold(f64::MIN, f64::max);
    let ks: Vec<usize> = counted(t).into_iter().filter(|k| t.level(*k) > top - within).collect();
    let rms = |said: &dyn Fn(usize) -> f64| {
        let d: Vec<f64> = ks.iter().map(|k| t.level(*k) - said(*k)).collect();
        let mean = d.iter().sum::<f64>() / d.len().max(1) as f64;
        (d.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / d.len().max(1) as f64).sqrt()
    };
    (rms(&|k| fit.shape(t, k)), other.map_or(f64::NAN, |o| rms(&|k| o.level(k))))
}

/// The filter as a response: at every frequency its gain and, taken as
/// minimum phase (what a system of resonances that rings only after it
/// is struck has), its phase; and the impulse response that is.
pub struct Response {
    /// Bins of `rate / N` from 0 to half the rate: gain and phase (rad).
    pub gain: Vec<f64>,
    pub phase: Vec<f64>,
    pub step: f64,
}

const N: usize = 16_384;

impl Response {
    pub fn new(fit: &Fit, rate: f64) -> Self {
        let step = rate / N as f64;
        // The filter is known from about 40 Hz to 10 kHz: below, it
        // falls by 12 dB an octave; above, by 24.
        let ln = |f: f64| -> f64 {
            let db = if f < 40.0 {
                fit.at(40.0) - 12.0 * (40.0 / f.max(1.0)).log2()
            } else if f > 10_000.0 {
                fit.at(10_000.0) - 24.0 * (f / 10_000.0).log2()
            } else {
                fit.at(f)
            };
            db * std::f64::consts::LN_10 / 20.0
        };
        let log: Vec<f64> = (0..=N / 2).map(|b| ln(b as f64 * step)).collect();
        // The cepstrum, folded onto its causal half, back to a
        // spectrum: its imaginary part is the phase.
        let fft = crate::fft::Fft::new(N);
        let mut re: Vec<f32> = (0..N).map(|b| log[b.min(N - b)] as f32).collect();
        let mut im = vec![0.0f32; N];
        fft.forward(&mut re, &mut im);
        for (n, (r, i)) in re.iter_mut().zip(im.iter_mut()).enumerate() {
            let w = if n == 0 || n == N / 2 { 1.0 } else if n < N / 2 { 2.0 } else { 0.0 };
            *r *= w / N as f32;
            // (The inverse by the forward: the conjugate in and out.)
            *i *= -w / N as f32;
        }
        fft.forward(&mut re, &mut im);
        let phase: Vec<f64> = (0..=N / 2).map(|b| -im[b] as f64).collect();
        Self { gain: log.iter().map(|l| l.exp()).collect(), phase, step }
    }

    /// The gain and phase at a frequency.
    pub fn at(&self, f: f64) -> (f64, f64) {
        let b = (f / self.step).clamp(0.0, (N / 2 - 1) as f64);
        let (lo, part) = (b.floor() as usize, b - b.floor());
        (self.gain[lo] + (self.gain[lo + 1] - self.gain[lo]) * part, self.phase[lo] + (self.phase[lo + 1] - self.phase[lo]) * part)
    }
}

/// How alike two cycles' harmonics (1 to `to`) are as waveforms, the
/// best shift along the cycle given: 1 the same, 0 nothing in common.
pub fn alike(a: &[(f64, f64)], b: &[(f64, f64)], to: usize) -> f64 {
    let norm = |c: &[(f64, f64)]| c[..to].iter().map(|h| h.0 * h.0 + h.1 * h.1).sum::<f64>().sqrt();
    let cross: Vec<(f64, f64)> = a[..to].iter().zip(&b[..to]).map(|(p, q)| (p.0 * q.0 + p.1 * q.1, p.0 * q.1 - p.1 * q.0)).collect();
    let at = |s: f64| {
        cross.iter().enumerate().map(|(k, x)| {
            let w = 2.0 * std::f64::consts::PI * (k + 1) as f64 * s;
            x.0 * w.cos() - x.1 * w.sin()
        }).sum::<f64>()
    };
    let grid = 8 * to;
    (0..grid).map(|k| at(k as f64 / grid as f64)).fold(f64::MIN, f64::max) / (norm(a) * norm(b) + 1e-30)
}

/// A template's steady harmonics in three guises: as heard; with the
/// filter's gain taken off; with its gain and phase taken off (what
/// struck the filter, if the filter is right).
pub fn guises(t: &Template, response: &Response) -> [Vec<(f64, f64)>; 3] {
    let mut out = [Vec::new(), Vec::new(), Vec::new()];
    for k in 1..=K {
        let m = t.mean[k - 1];
        let (gain, phase) = response.at(t.frequency(k));
        let (c, s) = ((-phase).cos(), (-phase).sin());
        out[0].push(m);
        out[1].push((m.0 / gain, m.1 / gain));
        out[2].push(((m.0 * c - m.1 * s) / gain, (m.0 * s + m.1 * c) / gain));
    }
    out
}

/// The phases of the harmonics as one recording has them at one rpm
/// and throttle, and how much of each harmonic's power moves from one
/// cycle to the next (0 none, 1 all of it).
pub struct Table {
    pub rpm: f64,
    pub recording: usize,
    /// The pedal its cycles had (0 to 1).
    pub load: f64,
    pub phase: Vec<f64>,
    pub moves: Vec<f64>,
    /// What the recordings' cycles at this rpm and throttle have over
    /// the fit, harmonic by harmonic (dB; the mean of the recordings
    /// that have cycles here): the fit is smooth, the engine is not.
    pub detail: Vec<f64>,
}

/// How the harmonics' phases are set: as recorded (the waveform of the
/// recordings, with the fitted levels), or as one pulse a cycle
/// striking the filter (engine-sim's way, with the fitted response).
#[derive(Clone, Copy, PartialEq)]
pub enum Phases {
    Recorded,
    Struck,
}

/// The rpm from which each throttle's level lies on a line (see
/// `Engine::level`, and `low` for under it).
pub const LINE: f64 = 5_000.0;

/// The fitted engine: plays any rpm and throttle.
pub struct Engine {
    pub response: Response,
    pub tilt: [Vec<f64>; 3],
    /// Each throttle's level (dB) at 10 000 rpm, and how it rises with
    /// the logarithm of the rpm.
    pub level: [(f64, f64); 3],
    /// Each throttle's level (dB) at an rpm under 5000, where cycles
    /// recorded there say it: the level goes to it from the line's at
    /// 5000 rpm with the rpm's logarithm, and stays there below. (One
    /// line from idle to the limiter bent to the idle's cycles what the
    /// engine plays at 6000 to 9000 rpm, by up to a decibel.)
    pub low: [Option<(f64, f64)>; 3],
    pub tables: [Vec<Table>; 3],
    /// How far along the cycle each table was shifted.
    pub turns: [Vec<f64>; 3],
    /// What the harmonics are made of beyond the revs the tables cover.
    pub beyond: Beyond,
    /// By throttle and end of the revs (low, high): what the tables
    /// within 15 % of rpm of that end have over the fit in common,
    /// harmonic for harmonic.
    pub(crate) usual: [[Vec<f64>; 2]; 3],
}

/// Beyond the revs an engine has tables at, what its harmonics have
/// over the smooth fit (the filter, the throttle's tilt and the level).
///
/// A table says which of the cycle's harmonics stand out and by how
/// much; the fit knows only frequencies. `Smooth` drops the table over
/// 15 % of rpm and leaves every harmonic of the cycle at the filter's
/// level: a row of near equal harmonics a cycle's rate apart.
///
/// None of these foretells unheard revs well (`beyond` in main.rs: the
/// tables under an rpm left out, the engine fitted to the rest). On
/// the pole laps `Smooth` is nearest (2.5 dB over all the harmonics,
/// the others 2.7 to 3.0) and has the six loudest low harmonics 2 dB
/// under, which choosing the loudest of anything gives. On the exhaust
/// microphone every one of them has the six loudest 5 to 8 dB under on
/// part throttle and 3 to 5 off the pedal: under 8000 rpm that sound
/// is not the higher revs' slowed down, and played from the fit alone
/// it is a buzz at the cycle's rate with 8 dB too much from 6 to 10
/// kHz. Only cycles from those revs mend it (the `loose` gatherings).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Beyond {
    /// Nothing: the fit alone.
    Smooth,
    /// What the tables near that end have in common, harmonic for
    /// harmonic.
    Usual,
    /// The same for the cycle's low harmonics only (all of it to the
    /// 24th, none from the 48th): the fit alone above.
    Low,
    /// What the last table has.
    Held,
    /// What the tables of another throttle have there, if one has
    /// tables nearer those revs (part throttle's from off the pedal
    /// before full, off the pedal's and full throttle's from part
    /// before the other).
    Lent,
}

fn turn(phase: &mut [f64], s: f64) {
    for (k, p) in phase.iter_mut().enumerate() {
        *p += 2.0 * std::f64::consts::PI * (k + 1) as f64 * s;
    }
}

/// The shift along the cycle that brings `b`'s phases nearest `a`'s,
/// over harmonics 2 to 32, each weighed.
fn nearest(a: &[f64], b: &[f64], weight: &[f64]) -> f64 {
    let grid = 512;
    let score = |s: f64| {
        (1..32).map(|k| weight[k] * (b[k] + 2.0 * std::f64::consts::PI * (k + 1) as f64 * s - a[k]).cos()).sum::<f64>()
    };
    let best = (0..grid).map(|g| g as f64 / grid as f64).fold((f64::MIN, 0.0), |m, s| {
        let v = score(s);
        if v > m.0 { (v, s) } else { m }
    });
    best.1
}

/// What each end's tables of each throttle have in common. (A harmonic
/// none of them has, above 11.5 kHz, as the highest two dozen they have.)
fn usual(tables: &[Vec<Table>; 3]) -> [[Vec<f64>; 2]; 3] {
    [0, 1, 2].map(|c| {
        [0, 1].map(|end| {
            let t = &tables[c];
            let Some(edge) = (if end == 0 { t.first() } else { t.last() }).map(|x| x.rpm) else {
                return vec![0.0; K];
            };
            let near: Vec<&Table> = t.iter().filter(|x| (x.rpm / edge).ln().abs() <= 0.15).collect();
            let mut all: Vec<f64> = (0..K).map(|k| near.iter().map(|x| x.detail[k]).sum::<f64>() / near.len() as f64).collect();
            if let Some(top) = (0..K).rev().find(|k| near.iter().any(|x| x.detail[*k] != 0.0)) {
                let from = top.saturating_sub(23);
                let mean = all[from..=top].iter().sum::<f64>() / (top - from + 1) as f64;
                all[top + 1..].iter_mut().for_each(|v| *v = mean);
            }
            all
        })
    })
}

impl Engine {
    /// `like`: another channel's engine, whose tables' shifts along
    /// the cycle are taken (the channels then keep their timing to
    /// each other).
    pub fn new(templates: &[Template], fit: &Fit, rate: f64, like: Option<&Engine>) -> Self {
        let response = Response::new(fit, rate);
        let mut level = [(0.0, 0.0); 3];
        let mut low = [None; 3];
        for (c, l) in level.iter_mut().enumerate() {
            let (mut sw, mut sx, mut sy, mut sxx, mut sxy) = (0.0, 0.0, 0.0, 0.0, 0.0);
            let (mut under, mut at, mut is) = (0.0, 0.0, 0.0);
            for (i, t) in templates.iter().enumerate().filter(|(_, t)| t.class == c && !t.pressed && t.rpm < LINE) {
                under += t.n as f64;
                at += t.n as f64 * t.rpm.ln();
                is += t.n as f64 * fit.level[i];
            }
            if under >= 30.0 {
                low[c] = Some(((at / under).exp(), is / under));
            }
            for (i, t) in templates.iter().enumerate().filter(|(_, t)| t.class == c && !t.pressed && !t.added && t.rpm >= LINE) {
                let (w, x, y) = (t.n as f64, (t.rpm / 10_000.0).ln(), fit.level[i]);
                sw += w;
                sx += w * x;
                sy += w * y;
                sxx += w * x * x;
                sxy += w * x * y;
            }
            let slope = (sw * sxy - sx * sy) / (sw * sxx - sx * sx).max(1e-9);
            *l = ((sy - slope * sx) / sw.max(1e-9), slope);
        }
        // A table for each throttle and rpm step some recording has ten
        // clean cycles at: from the recording with the most.
        let mut tables: [Vec<Table>; 3] = [Vec::new(), Vec::new(), Vec::new()];
        let mut weights: [Vec<Vec<f64>>; 3] = [Vec::new(), Vec::new(), Vec::new()];
        // (Which tables are an added recording's: the others are smoothed and shifted as if those were not there.)
        let mut late: [Vec<bool>; 3] = [Vec::new(), Vec::new(), Vec::new()];
        for c in 0..3 {
            let mut best: std::collections::BTreeMap<usize, &Template> = std::collections::BTreeMap::new();
            // (A loose gathering only where no recording has a clean one within its four steps.)
            let clean: std::collections::BTreeSet<usize> = templates.iter().filter(|t| t.class == c && t.n >= 10 && !t.loose).map(|t| t.step() / WIDE).collect();
            for t in templates.iter().filter(|t| t.class == c && t.n >= 10 && !(t.loose && clean.contains(&(t.step() / WIDE)))) {
                let bin = t.step();
                if best.get(&bin).map_or(true, |b| b.n < t.n) {
                    best.insert(bin, t);
                }
            }
            for (bin, t) in &best {
                let (mut sum, mut weight) = (vec![0.0; K], vec![0.0; K]);
                let mut pedal = (0.0, 0.0);
                for (i, o) in templates.iter().enumerate().filter(|(_, o)| o.class == c && o.loose == t.loose && o.step() == *bin) {
                    pedal = (pedal.0 + o.n as f64 * o.load, pedal.1 + o.n as f64);
                    for k in (1..=K).filter(|k| o.frequency(*k) <= 11_500.0 && o.power[k - 1] > 0.0) {
                        sum[k - 1] += o.n as f64 * (o.level(k) - fit.level[i] - fit.shape(o, k));
                        weight[k - 1] += o.n as f64;
                    }
                }
                // What the recording has nothing of, over 12 kHz at these revs, is heard when the table is played
                // under its revs (held there, as full throttle's lowest is from 9900 rpm down): as noise, as much
                // as the two dozen highest harmonics it has, and with no phase in common. (Left at nought it
                // was steady and in step: a click each cycle, from the 147th harmonic up at full throttle.)
                let share = |k: usize| (t.moves[k] / (t.power[k] + 1e-30)).min(1.0);
                let has = (0..K).rev().find(|k| t.power[*k] > 0.0).map_or(0, |k| k + 1);
                let top = (has.saturating_sub(24)..has).map(share).sum::<f64>() / has.min(24).max(1) as f64;
                let mut dice = Dice::new((1000 * c + *bin) as u64);
                tables[c].push(Table {
                    rpm: t.rpm,
                    recording: t.recording,
                    load: pedal.0 / pedal.1.max(1.0),
                    phase: (0..K).map(|k| if k < has { t.mean[k].1.atan2(t.mean[k].0) } else { std::f64::consts::PI * (2.0 * dice.uniform() - 1.0) }).collect(),
                    moves: (0..K).map(|k| if k < has { share(k) } else { top }).collect(),
                    // (Held towards nought where the cycles are few: by third octave first, which
                    // many harmonics make sure of, then each harmonic's own over its third octave's.
                    // Held harmonic by harmonic, a table of 34 cycles kept only three quarters of
                    // what all its high harmonics had under the fit, and played 2 dB too bright.)
                    detail: {
                        let mut band = vec![(0.0f64, 0.0f64); 30];
                        for k in 0..K {
                            let b = &mut band[third((k + 1) as f64 * t.rpm / 120.0)];
                            *b = (b.0 + sum[k], b.1 + weight[k]);
                        }
                        (0..K)
                            .map(|k| {
                                if weight[k] <= 0.0 {
                                    return 0.0;
                                }
                                let b = band[third((k + 1) as f64 * t.rpm / 120.0)];
                                (b.0 / (b.1 + 10.0) + (sum[k] / weight[k] - b.0 / b.1) * weight[k] / (weight[k] + 10.0)).clamp(-15.0, 15.0)
                            })
                            .collect()
                    },
                });
                weights[c].push((1..=K).map(|k| t.steady(k) * (t.power[k - 1]).sqrt()).collect());
                late[c].push(t.added);
            }
            // (The detail a little smoothed along the revs; and the pedal.)
            let raw: Vec<Vec<f64>> = tables[c].iter().map(|t| t.detail.clone()).collect();
            let pedals: Vec<f64> = tables[c].iter().map(|t| t.load).collect();
            for i in 0..raw.len() {
                // (An added recording's own: with those beside it only within 15 % of its revs. An idle's one
                // table is not to be blurred with the lowest of the driving ones, 2000 rpm over it.)
                let close = |j: usize| if (tables[c][j].rpm / tables[c][i].rpm).ln().abs() <= 0.15 { j } else { i };
                let (a, b) = if late[c][i] {
                    (close(i.saturating_sub(1)), close((i + 1).min(raw.len() - 1)))
                } else {
                    ((0..i).rev().find(|j| !late[c][*j]).unwrap_or(i), (i + 1..raw.len()).find(|j| !late[c][*j]).unwrap_or(i))
                };
                tables[c][i].load = 0.25 * pedals[a] + 0.5 * pedals[i] + 0.25 * pedals[b];
                for k in 0..K {
                    tables[c][i].detail[k] = 0.25 * raw[a][k] + 0.5 * raw[i][k] + 0.25 * raw[b][k];
                }
            }
        }
        // Along the revs each table is shifted to lie nearest the one
        // before it (outwards from the middle of the full throttle
        // ones), and across the throttle nearest the full throttle
        // table at its rpm: going from one table to the next then
        // changes the waveform as little as may be.
        let mut turns: [Vec<f64>; 3] = [vec![0.0; tables[0].len()], vec![0.0; tables[1].len()], vec![0.0; tables[2].len()]];
        let like = like.filter(|o| (0..3).all(|c| o.turns[c].len() == tables[c].len()));
        if let Some(other) = like {
            for c in 0..3 {
                for i in 0..tables[c].len() {
                    turn(&mut tables[c][i].phase, other.turns[c][i]);
                }
            }
            turns = other.turns.clone();
        } else if !tables[0].is_empty() {
            let mid = tables[0].len() / 2;
            for i in mid + 1..tables[0].len() {
                let s = nearest(&tables[0][i - 1].phase, &tables[0][i].phase, &weights[0][i]);
                turn(&mut tables[0][i].phase, s);
                turns[0][i] = s;
            }
            for i in (0..mid).rev() {
                let s = nearest(&tables[0][i + 1].phase, &tables[0][i].phase, &weights[0][i]);
                turn(&mut tables[0][i].phase, s);
                turns[0][i] = s;
            }
        }
        for c in if like.is_some() { 3..3 } else { 1..3 } {
            // (An added recording's tables after the others, the nearest to one already laid first, against it.)
            let apart = |a: f64, b: f64| (a / b).ln().abs();
            let mut laid: Vec<usize> = Vec::new();
            let mut order: Vec<usize> = (0..tables[c].len()).filter(|i| !late[c][*i]).collect();
            let first = order.len();
            let mut rest: Vec<usize> = (0..tables[c].len()).filter(|i| late[c][*i]).collect();
            while !rest.is_empty() {
                let known: Vec<f64> = order.iter().map(|j| tables[c][*j].rpm).collect();
                let far = |i: &usize| known.iter().map(|r| apart(*r, tables[c][*i].rpm)).fold(f64::MAX, f64::min);
                let next = (0..rest.len()).min_by(|a, b| far(&rest[*a]).total_cmp(&far(&rest[*b]))).unwrap_or(0);
                order.push(rest.remove(next));
            }
            for (n, i) in order.iter().copied().enumerate() {
                let rpm = tables[c][i].rpm;
                let near = tables[0].iter().min_by(|a, b| apart(a.rpm, rpm).total_cmp(&apart(b.rpm, rpm)));
                let to: Option<Vec<f64>> = match near {
                    Some(t) if apart(t.rpm, rpm) < 0.05 => Some(t.phase.clone()),
                    _ if n < first => laid.last().map(|j| tables[c][*j].phase.clone()),
                    _ => laid.iter().min_by(|a, b| apart(tables[c][**a].rpm, rpm).total_cmp(&apart(tables[c][**b].rpm, rpm))).map(|j| tables[c][*j].phase.clone()),
                };
                if let Some(to) = to {
                    let s = nearest(&to, &tables[c][i].phase, &weights[c][i]);
                    turn(&mut tables[c][i].phase, s);
                    turns[c][i] = s;
                }
                laid.push(i);
            }
        }
        let usual = usual(&tables);
        let mut engine = Self { response, tilt: fit.tilt.clone(), level, low, tables, turns, beyond: Beyond::Lent, usual };
        // The levels were fitted in dB, where the few loud harmonics
        // count as the many faint: set right by the power. (The line
        // first, then the level under it, which hangs from the line.)
        for c in 0..3 {
            for under in [false, true] {
                let (mut sum, mut w) = (0.0, 0.0);
                for t in templates.iter().filter(|t| t.class == c && !t.pressed && (t.rpm < LINE) == under && (under || !t.added)) {
                    let own: f64 = (1..=((11_000.0 * 120.0 / t.rpm) as usize).min(K)).map(|k| 0.5 * t.power[k - 1]).sum();
                    sum += t.n as f64 * 10.0 * (own.max(1e-30) / engine.power_at(t.rpm, c).max(1e-30)).log10();
                    w += t.n as f64;
                }
                match (under, engine.low[c].as_mut()) {
                    (false, _) => engine.level[c].0 += sum / w.max(1.0),
                    (true, Some(l)) => l.1 += sum / w.max(1.0),
                    (true, None) => {}
                }
            }
        }
        engine
    }

    /// Have the tables say what their recordings have to the letter, each
    /// harmonic as strong as in the gathering the table is from: where
    /// nothing in the recordings is chance, another car's or the
    /// broadcast's, as a simulated engine's are, all a fit takes away is
    /// the engine's own.
    pub fn exactly(&mut self, templates: &[Template]) {
        for c in 0..3 {
            let mut mix = [0.0; 3];
            mix[c] = 1.0;
            let over: Vec<Vec<f64>> = self.tables[c]
                .iter()
                .map(|table| {
                    let Some(t) = templates.iter().filter(|t| t.class == c && t.rpm == table.rpm).max_by_key(|t| t.n) else { return Vec::new() };
                    let has = (0..K).rev().find(|k| t.power[*k] > 0.0).map_or(0, |k| k + 1);
                    (1..=has)
                        .map(|k| match (t.power[k - 1], self.harmonic(k, t.rpm, mix, Phases::Recorded).0) {
                            (is, was) if is > 0.0 && was > 0.0 => 10.0 * is.log10() - 20.0 * was.log10(),
                            _ => 0.0,
                        })
                        .collect()
                })
                .collect();
            for (table, over) in self.tables[c].iter_mut().zip(over) {
                table.detail.iter_mut().zip(&over).for_each(|(d, o)| *d += o);
                // (Above all it has, as the highest two dozen.)
                let (has, above) = table.detail.split_at_mut(over.len());
                let top = &has[has.len().saturating_sub(24)..];
                if !top.is_empty() {
                    above.fill(top.iter().sum::<f64>() / top.len() as f64);
                }
            }
        }
        self.usual = usual(&self.tables);
    }

    /// A throttle's level (dB) at an rpm.
    pub fn level_at(&self, c: usize, rpm: f64) -> f64 {
        let line = |rpm: f64| self.level[c].0 + self.level[c].1 * (rpm / 10_000.0).ln();
        match self.low[c] {
            Some((low, level)) if rpm < LINE && low < LINE => {
                let x = ((LINE / rpm.max(low)).ln() / (LINE / low).ln()).clamp(0.0, 1.0);
                line(LINE) + (level - line(LINE)) * x
            }
            _ => line(rpm.clamp(LINE, 13_500.0)),
        }
    }

    /// The tables either side of an rpm at a throttle, and how far from
    /// the first towards the second.
    fn about(&self, c: usize, rpm: f64) -> Option<(&Table, &Table, f64)> {
        let t = &self.tables[c];
        let hi = t.partition_point(|x| x.rpm <= rpm).clamp(1, t.len().max(2) - 1);
        let (a, b) = (t.get(hi - 1)?, t.get(hi).or(t.get(hi - 1))?);
        let part = ((rpm / a.rpm).ln() / (b.rpm / a.rpm).ln().max(1e-9)).clamp(0.0, 1.0);
        Some((a, b, part))
    }

    /// How much of each throttle's sound (full, part, off) a pedal (0 to
    /// 1) is at an rpm: all full throttle's from 0.95 up, all off the
    /// pedal's to 0.05, all part throttle's at the pedal its cycles had
    /// at those revs, and on the line between. (Not at half pedal: in
    /// the exhaust microphone's clips the part throttle cycles under
    /// 7500 rpm were at 14 to 17 % of pedal, nine in ten under 30 %,
    /// those over 9500 rpm at 52 to 59 %. Taken for half pedal, a light
    /// pedal in a slow corner played four fifths off the pedal's sound,
    /// 4 to 6 dB brighter above 3 kHz than what was recorded there.)
    ///
    /// `own` false: part throttle's taken for half pedal's all the same
    /// (as it was; the user's ear passed the exhaust so, file 12).
    pub fn mix(&self, rpm: f64, pedal: f64, off: f64, own: bool) -> [f64; 3] {
        let m = if own { self.about(1, rpm).map_or(0.5, |(a, b, part)| a.load + part * (b.load - a.load)).clamp(0.1, 0.9) } else { 0.5 };
        let full = ((pedal - m) / (0.95 - m)).clamp(0.0, 1.0);
        let none = ((m - pedal) / (m - 0.05)).clamp(0.0, 1.0);
        [full, 1.0 - full - none, none * off]
    }

    /// What a throttle's tables say harmonic k (from 1) has over the
    /// fit at an rpm; how near its tables that rpm is (1 within them,
    /// falling to 0 at 15 % of rpm beyond); and which end of them it is
    /// nearer (0 the low, 1 the high).
    fn own(&self, c: usize, k: usize, rpm: f64) -> Option<(f64, f64, usize)> {
        let (a, b, part) = self.about(c, rpm)?;
        let t = &self.tables[c];
        let beyond = (rpm / rpm.clamp(t[0].rpm, t[t.len() - 1].rpm)).ln();
        Some((a.detail[k - 1] + part * (b.detail[k - 1] - a.detail[k - 1]), (1.0 - beyond.abs() / 0.15).max(0.0), if beyond < 0.0 { 0 } else { 1 }))
    }

    /// Harmonic k (from 1) at an rpm and a load: its amplitude, its
    /// phase, and how much of its power moves.
    fn harmonic(&self, k: usize, rpm: f64, mix: [f64; 3], phases: Phases) -> (f64, f64, f64) {
        let f = k as f64 * rpm / 120.0;
        let (gain, struck) = self.response.at(f);
        let band = third(f);
        let amplitude: f64 = (0..3)
            .filter(|c| mix[*c] > 0.0)
            .map(|c| {
                // (Beyond where there are cycles the tables' detail
                // gives way, over 15 % of rpm, to what `beyond` says.)
                let (here, near, end) = self.own(c, k, rpm).unwrap_or((0.0, 0.0, 0));
                let detail = match self.beyond {
                    Beyond::Smooth => near * here,
                    Beyond::Usual => near * here + (1.0 - near) * self.usual[c][end][k - 1],
                    Beyond::Low => near * here + (1.0 - near) * ((48.0 - k as f64) / 24.0).clamp(0.0, 1.0) * self.usual[c][end][k - 1],
                    Beyond::Held => here,
                    Beyond::Lent => {
                        // (Of two as near, the later of these: the one named first above.)
                        let lent = [[2, 1], [0, 2], [0, 1]][c].iter().filter_map(|o| self.own(*o, k, rpm)).max_by(|a, b| a.1.total_cmp(&b.1)).map_or(0.0, |o| o.1 * o.0);
                        near * here + (1.0 - near) * lent
                    }
                };
                mix[c] * gain * 10f64.powf((self.level_at(c, rpm) + self.tilt[c][band] + detail) / 20.0)
            })
            .sum();
        let lead = (0..3).max_by(|a, b| mix[*a].total_cmp(&mix[*b])).unwrap_or(0);
        let (phase, moves) = match self.about(lead, rpm) {
            Some((a, b, part)) => {
                let mut d = b.phase[k - 1] - a.phase[k - 1];
                d -= 2.0 * std::f64::consts::PI * (d / (2.0 * std::f64::consts::PI)).round();
                (a.phase[k - 1] + part * d, a.moves[k - 1] + part * (b.moves[k - 1] - a.moves[k - 1]))
            }
            None => (struck, 0.3),
        };
        (amplitude, if phases == Phases::Struck { struck } else { phase }, moves)
    }

    /// How far the engine is from a gathering of cycles at its revs and
    /// throttle (dB, root mean square over the harmonics that count,
    /// the level apart).
    ///
    /// And the same over the cycle's first 36 harmonics alone; over the
    /// rest; and how far the engine has the six loudest of the first 36
    /// under the recording's (dB, mean): what gives the cycle its
    /// shape, and all but lost in the root mean square over some 150.
    pub fn apart(&self, t: &Template) -> (f64, f64, f64, f64) {
        let mut mix = [0.0; 3];
        mix[t.class] = 1.0;
        let d: Vec<(usize, f64)> = counted(t).iter().map(|k| (*k, 20.0 * self.harmonic(*k, t.rpm, mix, Phases::Recorded).0.max(1e-30).log10() - t.level(*k))).collect();
        let mean = d.iter().map(|v| v.1).sum::<f64>() / d.len().max(1) as f64;
        let rms = |pick: &dyn Fn(usize) -> bool| {
            let v: Vec<f64> = d.iter().filter(|v| pick(v.0)).map(|v| (v.1 - mean).powi(2)).collect();
            (v.iter().sum::<f64>() / v.len().max(1) as f64).sqrt()
        };
        let mut low: Vec<&(usize, f64)> = d.iter().filter(|v| v.0 <= 36).collect();
        low.sort_by(|a, b| t.level(b.0).total_cmp(&t.level(a.0)));
        let six = low.iter().take(6).map(|v| mean - v.1).sum::<f64>() / low.len().clamp(1, 6) as f64;
        (rms(&|_| true), rms(&|k| k <= 36), rms(&|k| k > 36), six)
    }

    /// The level (dB) of harmonic k at an rpm and a throttle, and how
    /// much of it moves.
    pub fn said(&self, k: usize, rpm: f64, class: usize) -> (f64, f64) {
        let mut mix = [0.0; 3];
        mix[class] = 1.0;
        let h = self.harmonic(k, rpm, mix, Phases::Recorded);
        (20.0 * h.0.max(1e-30).log10(), h.2)
    }

    /// The lowest and highest rpm a throttle has tables at.
    pub fn covers(&self, c: usize) -> Option<(f64, f64)> {
        Some((self.tables[c].first()?.rpm, self.tables[c].last()?.rpm))
    }

    /// The power of the engine's harmonics up to 11 kHz at an rpm and a
    /// throttle (0 full, 1 part, 2 off).
    pub fn power_at(&self, rpm: f64, class: usize) -> f64 {
        let mut mix = [0.0; 3];
        mix[class] = 1.0;
        (1..=((11_000.0 * 120.0 / rpm) as usize).min(K)).map(|k| 0.5 * self.harmonic(k, rpm, mix, Phases::Recorded).0.powi(2)).sum()
    }

    /// Play a lap: rpm and load (0 to 1) in time. Of each harmonic the
    /// part that is the same from cycle to cycle is played as it is;
    /// `grit` is how much of the part that moves is made up for with a
    /// wandering of the same power (0: none, for where the recordings
    /// supply it; 1: all). `off`: the level off the throttle against
    /// what the recordings have.
    ///
    /// The wandering of a harmonic keeps for `lasting.0` cycles up to
    /// the frequency `lasting.1` (Hz), and above it for less as the
    /// frequency rises (the low harmonics drift; the high ones are
    /// noise).
    ///
    /// `follow`: where recorded cycles with their repeating part taken
    /// out play alongside, the share of its power taken out of the
    /// cycle playing, every 240 samples: the engine then plays that
    /// much (a pop or an upshift had little to take out, and the
    /// engine falls back under it).
    #[allow(clippy::too_many_arguments)]
    pub fn play(&self, t: &[f64], rpm: &[f64], load: &[f64], rate: f64, grit: f64, phases: Phases, off: f64, lasting: (f64, f64), follow: Option<&[f64]>, seed: u64) -> Vec<f32> {
        const BLOCK: usize = 64;
        let length = ((t[t.len() - 1] - t[0]) * rate) as usize;
        let at = |now: f64, v: &[f64]| {
            let hi = t.partition_point(|x| *x <= now).clamp(1, t.len() - 1);
            let f = ((now - t[hi - 1]) / (t[hi] - t[hi - 1]).max(1e-9)).clamp(0.0, 1.0);
            v[hi - 1] + (v[hi] - v[hi - 1]) * f
        };
        // Upshifts (under load the rpm falls 5 % within 50 ms): the
        // drive is cut for an instant about each.
        let mut shifts = Vec::new();
        let mut i = 0;
        while i + 1 < t.len() {
            let j = t.partition_point(|x| *x <= t[i] + 0.05).min(t.len() - 1);
            if load[i] > 0.5 && (rpm[j] / rpm[i]).ln() < -0.05 && (rpm[i + 1] / rpm[i]).ln() < -0.01 {
                shifts.push(0.5 * (t[i] + t[i + 1]));
                i = j + 5;
            } else {
                i += 1;
            }
        }
        let mut out = Vec::with_capacity(length);
        let mut seed = 0x2545_F491_4F6C_DD1Du64 ^ seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let mut gauss = move || {
            let mut next = || {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                ((seed >> 11) as f64 + 0.5) / (1u64 << 53) as f64
            };
            let (a, b) = (next(), next());
            let r = (-2.0 * a.ln()).sqrt();
            (r * (2.0 * std::f64::consts::PI * b).cos(), r * (2.0 * std::f64::consts::PI * b).sin())
        };
        let mut wander = vec![(0.0f64, 0.0f64); K];
        let mut was = vec![(0.0f64, 0.0f64); K];
        let mut now_is = vec![(0.0f64, 0.0f64); K];
        let (mut angle, mut eased) = (0.0f64, rpm[0].ln());
        let ease = 1.0 / (0.012 * rate);
        let mut count = K;
        // (The engine's level against its own, and the steady share of
        // its power at the last block.)
        let (mut scale, mut share) = (1.0f64, 0.5f64);
        for n in 0..length {
            let now = t[0] + n as f64 / rate;
            eased += (at(now, rpm).ln() - eased) * ease;
            let revs = eased.exp();
            if n % BLOCK == 0 {
                let l = at(now, load).clamp(0.0, 1.0);
                let full = ((l - 0.5) / 0.45).clamp(0.0, 1.0);
                let none = ((0.5 - l) / 0.45).clamp(0.0, 1.0);
                let mix = [full, 1.0 - full - none, none * off];
                let mut cut = shifts.iter().map(|s| 0.7 * (-((now - s) / 0.015).powi(2)).exp()).fold(0.0, f64::max);
                if let Some(taken) = follow.filter(|f| !f.is_empty()) {
                    let wanted = (taken[(n / 240).min(taken.len() - 1)] / share.max(0.05)).sqrt().clamp(0.2, 1.4);
                    scale += (wanted - scale) * (BLOCK as f64 / rate / 0.015).min(1.0);
                    cut = 1.0 - scale;
                }
                let (mut steady_power, mut whole_power) = (0.0, 0.0);

                count = ((11_000.0 * 120.0 / revs) as usize).min(K);
                std::mem::swap(&mut was, &mut now_is);
                for k in 0..K {
                    if k >= count {
                        now_is[k] = (0.0, 0.0);
                        continue;
                    }
                    let (amplitude, phase, moves) = self.harmonic(k + 1, revs, mix, phases);
                    let g = gauss();
                    let f = (k + 1) as f64 * revs / 120.0;
                    let cycles = (lasting.0 * (lasting.1 / f).min(1.0)).max(0.02);
                    let keep = (-(BLOCK as f64 / rate) / (cycles * 120.0 / revs)).exp();
                    let fresh = (1.0 - keep * keep).sqrt() * std::f64::consts::FRAC_1_SQRT_2;
                    wander[k] = (keep * wander[k].0 + fresh * g.0, keep * wander[k].1 + fresh * g.1);
                    // (Between one block's value and the next's the
                    // wandering is on the line, and weaker for it: made
                    // up.)
                    let made_up = 1.0 / (1.0 - (1.0 - keep) / 3.0).sqrt();
                    let (steady, moving) = ((1.0 - moves).max(0.0).sqrt(), grit * moves.sqrt() * made_up);
                    steady_power += amplitude * amplitude * (1.0 - moves).max(0.0);
                    whole_power += amplitude * amplitude;
                    let (wr, wi) = (steady + moving * wander[k].0, moving * wander[k].1);
                    let a = amplitude * (1.0 - cut);
                    let (c, s) = (a * phase.cos(), a * phase.sin());
                    now_is[k] = (c * wr - s * wi, c * wi + s * wr);
                }
                share = steady_power / whole_power.max(1e-30);
                if n == 0 {
                    was.clone_from(&now_is);
                }
            }
            let part = (n % BLOCK) as f64 / BLOCK as f64;
            let turn = 2.0 * std::f64::consts::PI * angle;
            let (wr, wi) = (turn.cos(), turn.sin());
            let (mut pr, mut pi) = (wr, wi);
            let mut v = 0.0;
            for k in 0..count {
                let c = (was[k].0 + (now_is[k].0 - was[k].0) * part, was[k].1 + (now_is[k].1 - was[k].1) * part);
                v += c.0 * pr - c.1 * pi;
                (pr, pi) = (pr * wr - pi * wi, pr * wi + pi * wr);
            }
            out.push(v as f32);
            angle += revs / 120.0 / rate;
            angle -= angle.floor();
        }
        out
    }
}

/// The bank's recordings with what repeats from cycle to cycle taken
/// out: each cycle less the mean of the cycles about it (four either
/// side, itself left out, those within 5 % of its length), harmonic by
/// harmonic up to 12 kHz, on the line from one cycle's middle to the
/// next's. With it, the part of the power taken out.
///
/// And for each cycle the share of its own power taken out.
pub fn residual(bank: &crate::synth::Bank) -> (Vec<Vec<f32>>, f64, Vec<f64>) {
    let n = bank.cycles.len();
    let marks = &bank.cycles.marks;
    let length = |i: usize| marks[i + 1] - marks[i];
    let real = |i: usize| bank.time[i].is_finite() && (150.0..3000.0).contains(&length(i));
    let count = |i: usize| ((12_000.0 * length(i) / bank.rate) as usize).min(K);
    let beside = |i: usize, j: usize| j < n && real(j) && bank.origin[j] == bank.origin[i];
    let mut out: Vec<Vec<f32>> = Vec::new();
    let (mut taken, mut whole) = (0.0f64, 0.0f64);
    let mut shares = vec![0.0f64; n];
    for (c, x) in bank.x.iter().enumerate() {
        if c > 0 && *x == bank.x[0] {
            out.push(out[0].clone());
            continue;
        }
        let h: Vec<Vec<(f32, f32)>> = (0..n)
            .map(|i| if real(i) { harmonics_to(x, marks[i], marks[i + 1], count(i)).iter().map(|v| (v.0 as f32, v.1 as f32)).collect() } else { Vec::new() })
            .collect();
        let about: Vec<Vec<(f32, f32)>> = (0..n)
            .map(|i| {
                if !real(i) {
                    return Vec::new();
                }
                let mut sum = vec![(0.0f32, 0.0f32); count(i)];
                let mut weight = 0.0f32;
                for d in 1..=4usize {
                    for j in [i.checked_sub(d), Some(i + d)].into_iter().flatten() {
                        if beside(i, j) && (length(j) / length(i)).ln().abs() < 0.05 {
                            let w = (5 - d) as f32;
                            for (s, v) in sum.iter_mut().zip(&h[j]) {
                                *s = (s.0 + w * v.0, s.1 + w * v.1);
                            }
                            weight += w;
                        }
                    }
                }
                // (Too few like it about: nothing is known to repeat.)
                if weight < 8.0 {
                    return vec![(0.0, 0.0); count(i)];
                }
                sum.iter().map(|s| (s.0 / weight, s.1 / weight)).collect()
            })
            .collect();
        drop(h);
        let mut y = x.clone();
        for i in 0..n {
            if !real(i) {
                continue;
            }
            let (a, b) = (marks[i].ceil().max(0.0) as usize, (marks[i + 1].ceil() as usize).min(x.len()));
            let before = if i > 0 && beside(i, i - 1) { &about[i - 1] } else { &about[i] };
            let after = if beside(i, i + 1) { &about[i + 1] } else { &about[i] };
            let (mut out_of, mut all) = (0.0f64, 0.0f64);
            for s in a..b {
                let f = (s as f64 - marks[i]) / length(i);
                let (other, part) = if f < 0.5 { (before, (0.5 - f) as f32) } else { (after, (f - 0.5) as f32) };
                let angle = 2.0 * std::f64::consts::PI * f;
                let (wr, wi) = (angle.cos(), angle.sin());
                let (mut pr, mut pi) = (wr, wi);
                let mut d = 0.0f64;
                for (k, m) in about[i].iter().enumerate() {
                    let o = other.get(k).copied().unwrap_or((0.0, 0.0));
                    let (hr, hi) = (m.0 + (o.0 - m.0) * part, m.1 + (o.1 - m.1) * part);
                    d += hr as f64 * pr - hi as f64 * pi;
                    (pr, pi) = (pr * wr - pi * wi, pr * wi + pi * wr);
                }
                out_of += d * d;
                all += (x[s] as f64).powi(2);
                y[s] -= d as f32;
            }
            taken += out_of;
            whole += all;
            if c == 0 {
                shares[i] = (out_of / all.max(1e-30)).min(1.0);
            }
        }
        out.push(y);
    }
    (out, taken / whole.max(1e-30), shares)
}

impl Fit {
    /// A recording's colour (dB) at a frequency, on the line between
    /// the third octaves.
    pub fn colour_at(&self, recording: usize, f: f64) -> f64 {
        let m = (3.0 * (f / LOW).log2()).clamp(0.0, 29.0);
        let (lo, part) = (m.floor() as usize, m - m.floor());
        let c = &self.colour[recording];
        c[lo] + (c[(lo + 1).min(29)] - c[lo]) * part
    }
}

/// What the cycle player's sound lacks (dB at frequency `f` as played)
/// when a recording's cycles are played `speed` (logarithm of the
/// ratio) faster than recorded: the filter's resonances, which do not
/// move with the revs, were carried along; and the recording has its
/// own colour.
fn lacking(fit: &Fit, f: f64, speed: f64, origin: usize, parts: (bool, bool)) -> f64 {
    let was = f * (-speed).exp();
    let inside = |f: f64| ((f / 40.0).log2() / 0.5).clamp(0.0, 1.0) * ((11_000.0 / f).log2() / 0.3).clamp(0.0, 1.0);
    let mut d = 0.0;
    if parts.0 {
        d += fit.at(f) - fit.at(was);
    }
    if parts.1 {
        d -= fit.colour_at(origin, was);
    }
    (inside(f.max(1.0)) * inside(was.max(1.0)) * d).clamp(-12.0, 12.0)
}

/// Put right what the cycle player's sound lacks (see `lacking`):
/// `turned` is, every `every` samples, the speed the cycles were played
/// at and the recording they were from; `parts`: the resonances, the
/// colour.
pub fn correct(x: &mut [Vec<f32>], rate: f64, fit: &Fit, turned: &[(f64, usize, usize)], every: usize, parts: (bool, bool)) {
    const N: usize = 2048;
    const HOP: usize = 512;
    if turned.is_empty() {
        return;
    }
    let fft = crate::fft::Fft::new(N);
    let window: Vec<f32> = (0..N).map(|k| (0.5 - 0.5 * (2.0 * std::f64::consts::PI * k as f64 / N as f64).cos()) as f32).collect();
    let length = x[0].len();
    let frames = (length + N) / HOP + 1;
    let mut gains: Vec<Vec<f32>> = Vec::with_capacity(frames);
    for m in 0..frames {
        let centre = (m * HOP).saturating_sub(N / 2);
        let (speed, origin, _) = turned[(centre / every).min(turned.len() - 1)];
        let mut d: Vec<f64> = (0..=N / 2).map(|b| lacking(fit, b as f64 * rate / N as f64, speed, origin, parts)).collect();
        for _ in 0..2 {
            let was = d.clone();
            for b in 1..N / 2 {
                d[b] = 0.25 * was[b - 1] + 0.5 * was[b] + 0.25 * was[b + 1];
            }
        }
        gains.push(d.iter().map(|v| 10f64.powf(v / 20.0) as f32).collect());
    }
    for channel in x.iter_mut() {
        let mut y = vec![0.0f32; length];
        for (m, gain) in gains.iter().enumerate() {
            // (Frame m begins N samples before m hops.)
            let begin = (m * HOP) as isize - N as isize;
            let mut re: Vec<f32> = (0..N)
                .map(|k| {
                    let s = begin + k as isize;
                    if s >= 0 && (s as usize) < length { channel[s as usize] * window[k] } else { 0.0 }
                })
                .collect();
            let mut im = vec![0.0f32; N];
            fft.forward(&mut re, &mut im);
            for b in 0..N {
                let g = gain[b.min(N - b)];
                re[b] *= g;
                // (The inverse by the forward: the conjugate in.)
                im[b] *= -g;
            }
            fft.forward(&mut re, &mut im);
            for k in 0..N {
                let s = begin + k as isize;
                if s >= 0 && (s as usize) < length {
                    y[s as usize] += re[k] * window[k] / (N as f32 * 1.5);
                }
            }
        }
        *channel = y;
    }
}

/// Numbers drawn for the engine's own irregularity.
pub(crate) struct Dice(u64);

impl Dice {
    pub(crate) fn new(seed: u64) -> Self {
        Self(0x2545_F491_4F6C_DD1Du64 ^ seed.wrapping_mul(0x9E37_79B9_7F4A_7C15))
    }

    pub(crate) fn uniform(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 11) as f64 + 0.5) / (1u64 << 53) as f64
    }

    /// Two at once, each of variance 1.
    pub(crate) fn gauss(&mut self) -> (f64, f64) {
        let (a, b) = (self.uniform(), self.uniform());
        let r = (-2.0 * a.ln()).sqrt();
        (r * (2.0 * std::f64::consts::PI * b).cos(), r * (2.0 * std::f64::consts::PI * b).sin())
    }
}

/// A gear shift of the lap asked for: the step in its rpm (between
/// which times, how large as a logarithm), and what this shift does of
/// its own within what the recorded ones do.
struct Change {
    from: f64,
    to: f64,
    at: f64,
    size: f64,
    /// An upshift under load: the others are ramps.
    up: bool,
    sag: f64,
    under: f64,
    stretch: f64,
    /// The level's dip (dB), when against the middle of the fall (s)
    /// and how long (s, at half its depth).
    dip: f64,
    dip_at: f64,
    dip_wide: f64,
    /// A downshift's rise, end to end (s).
    wide: f64,
    /// A downshift's burst: how high over the quiet level (dB; none
    /// if 0), when against the middle of the rise (s) and how long (s).
    brap: f64,
    brap_at: f64,
    brap_wide: f64,
}

impl Change {
    /// How much of the step is done at `tau` seconds from its middle.
    /// An upshift as the recorded ones go (155 of them, each against
    /// the lines its rpm follows before and after): the rpm sags from
    /// 65 ms before, to over a quarter of the fall; falls within some
    /// 23 ms; is then under where it will settle by 8 % of the fall
    /// (1 % of the rpm), and back by 130 ms. A downshift rises over 45 ms from
    /// a tenth to nine tenths (22 to 74 ms; 168 of them).
    fn done(&self, tau: f64) -> f64 {
        if !self.up {
            let x = (tau / self.wide + 0.5).clamp(0.0, 1.0);
            return x * x * (3.0 - 2.0 * x);
        }
        let x = 1000.0 * tau / self.stretch;
        let sag = self.sag * 0.28 * if x < -65.0 { 0.0 } else if x < -8.0 { ((x + 65.0) / 57.0).powf(1.3) } else if x < 16.0 { (16.0 - x) / 24.0 } else { 0.0 };
        let d = ((x + 7.0) / 23.0).clamp(0.0, 1.0);
        let under = self.under * 0.08 * if x < 5.0 { 0.0 } else if x < 25.0 { (x - 5.0) / 20.0 } else if x < 45.0 { 1.0 } else if x < 130.0 { (130.0 - x) / 85.0 } else { 0.0 };
        sag + d * d * (3.0 - 2.0 * d) + under
    }
}

/// What `live` plays beyond `play`, each thing measured in the
/// recordings (the figures are the measurements' own, the options
/// scale them).
pub struct Life {
    /// The harmonics' wandering from cycle to cycle, as in `play`.
    pub grit: f64,
    pub lasting: (f64, f64),
    pub off: f64,
    /// How far each harmonic's level drifts (dB), quickly (over 0.12 s)
    /// and slowly (0.6 s): harmonics 1 to 8, 9 to 24, and above.
    pub drift: [(f64, f64); 3],
    /// How unevenly the wandering comes: the spread (natural logarithm)
    /// of the share of a strong harmonic's power that wanders, from one
    /// spell of 40 ms to another. The power itself stays: a rough
    /// spell is the steady part giving way, not noise added.
    pub spells: f64,
    /// How much of the steady part goes rough at the middle of an
    /// upshift, and how far the level dips through it (dB, at most).
    pub rough: f64,
    pub dip: f64,
    /// The gear shifts as recorded ones go (else the lap's own steps).
    pub shifts: bool,
    /// The final drive's whine: its level against the engine's (dB),
    /// and its pitch (Hz per km/h: 7.15 in gears 3, 4 and 8 alike).
    pub whine: f64,
    pub wheel: f64,
    /// What the engine becomes as its load falls to none.
    pub unloaded: Unloaded,
    /// The bursts at downshifts and off the pedal.
    pub brap: Brap,
    /// The whole held at one level whatever the revs and the pedal, as
    /// the broadcast's sound is (every recording within 2 dB from 6000
    /// rpm up, on the pedal and off it), before what `unloaded` and
    /// `brap` do to it. For an engine fitted to little: where it has
    /// no table its level is a guess.
    pub levelled: bool,
    /// Part throttle's sound at the pedal its cycles had, not at half
    /// pedal (see `Engine::mix`).
    pub own_pedal: bool,
}

/// Bursts of some tens of milliseconds, as the exhaust microphone has
/// them (the right channel of Colapinto's Suzuka and Montreal race
/// onboards; the left channel and the pole laps have none). Off the
/// pedal 0.75 to 1.3 a second, 10 of 13 at a downshift at Suzuka, 20
/// to 35 ms long, 7 to 10 dB over the quiet level about them, most of
/// it from 750 to 1500 Hz (4.9, 9.4, 4.5, 2.4 and 1.4 dB by band from
/// 300 Hz up, an octave each), their middle 37 ms before the middle of
/// the revs' rise. At full throttle there are none.
pub struct Brap {
    /// How many of the downshifts have one (0 to 1).
    pub chance: f64,
    /// How high, from 750 to 1500 Hz (dB over the quiet level).
    pub high: (f64, f64),
    /// How long (s).
    pub lasts: (f64, f64),
    /// Its middle before the middle of the revs' rise (s).
    pub lead: f64,
    /// Others, away from downshifts, a second while unloaded.
    pub stray: f64,
}

/// The engine with no load against the engine at full load (dB), and
/// in between by the load. The recordings are levelled, on the pedal
/// and off it alike within a dB, so `quiet` cannot be measured and is
/// a choice. The rest is measured, off the pedal against on it at the
/// same revs: 5 dB more between the harmonics against on them
/// (Colapinto's Suzuka onboard, either channel, through whole braking
/// zones; the pole laps 0 to 4.6, and 5.5 in the half second after a
/// lift), 6 dB less under one turn of the crank in the pole laps (3 in
/// the Suzuka onboard), 0.5 to 2.3 dB less above 1.2 kHz. In the pole
/// laps and the onboards' left channel it does not come in bursts:
/// millisecond by millisecond the sound off the pedal is as even as on
/// it. The exhaust's microphone (the onboards' right channel) does have
/// bursts, at downshifts: see `Brap`.
pub struct Unloaded {
    /// The whole, quieter by this.
    pub quiet: f64,
    /// What does not repeat from cycle to cycle, up by this against
    /// what does; each harmonic's power kept.
    pub rasp: f64,
    /// The cycle's first harmonic (half a turn's worth), down by this.
    pub rumble: f64,
    /// Above 2.4 kHz down by this, from nothing at 1.2 kHz.
    pub dull: f64,
    /// The level wandering by this much more (dB, root mean square,
    /// over some 40 ms): off the pedal the exhaust microphone's level
    /// spans -3.6 to +2.8 dB about its middle (5th to 95th centile, 10
    /// ms at a time) against -2.1 to +1.6 at full throttle.
    pub swing: f64,
}

impl Engine {
    /// The lap asked for, as `play` does it, with what the recordings
    /// have and `play` has not: gear shifts that take their time,
    /// harmonics that drift, wandering that comes in spells, and the
    /// final drive's whine (`speed`, km/h; none without). `load` is
    /// the pedal, which picks among the recordings' throttle classes
    /// (all three of them a loaded engine); `drive` is how hard the
    /// engine itself is working (0 burning nothing, 1 all it can; the
    /// pedal where there is none), which sets how much of it is heard.
    /// `common` seeds what all channels share (the shifts, half of the
    /// spells), `seed` this channel's own.
    #[allow(clippy::too_many_arguments)]
    pub fn live(&self, t: &[f64], rpm: &[f64], load: &[f64], drive: Option<&[f64]>, speed: Option<&[f64]>, rate: f64, life: &Life, common: u64, seed: u64) -> Vec<f32> {
        const BLOCK: usize = 64;
        let length = ((t[t.len() - 1] - t[0]) * rate) as usize;
        let lr: Vec<f64> = rpm.iter().map(|r| r.max(1.0).ln()).collect();
        let at = |now: f64, v: &[f64]| {
            let hi = t.partition_point(|x| *x <= now).clamp(1, t.len() - 1);
            let f = ((now - t[hi - 1]) / (t[hi] - t[hi - 1]).max(1e-9)).clamp(0.0, 1.0);
            v[hi - 1] + (v[hi] - v[hi - 1]) * f
        };
        // The lap's gear shifts: its rpm stepping by 3 % or more, faster
        // than an engine turns of itself (150 % a second).
        let mut shared = Dice::new(common);
        let mut changes: Vec<Change> = Vec::new();
        let fast = |i: usize| (lr[i + 1] - lr[i]) / (t[i + 1] - t[i]).max(1e-6);
        let mut i = 0;
        while life.shifts && i + 1 < t.len() {
            if (lr[i + 1] - lr[i]).abs() > 0.03 && fast(i).abs() > 1.5 {
                let mut j = i + 1;
                while j + 1 < t.len() && fast(j) * fast(i) > 0.0 && fast(j).abs() > 1.5 {
                    j += 1;
                }
                let mut u = |a: f64, b: f64| a + (b - a) * shared.uniform();
                changes.push(Change {
                    from: t[i],
                    to: t[j],
                    at: 0.5 * (t[i] + t[j]),
                    size: lr[j] - lr[i],
                    up: lr[j] < lr[i] && load[i] > 0.5,
                    sag: u(0.3, 1.7),
                    under: u(0.4, 1.6),
                    stretch: u(0.8, 1.25),
                    dip: life.dip * u(0.0, 1.0),
                    dip_at: u(-0.03, 0.03),
                    dip_wide: u(0.08, 0.2),
                    wide: u(0.03, 0.075),
                    // (Drawn whether or not there is to be one, so that two layers played with different
                    // settings still shift alike.)
                    brap: {
                        let (lot, high) = (u(0.0, 1.0), u(life.brap.high.0, life.brap.high.1));
                        if lr[j] > lr[i] && lot < life.brap.chance { high } else { 0.0 }
                    },
                    brap_at: u(-0.02, 0.02) - life.brap.lead,
                    brap_wide: u(life.brap.lasts.0, life.brap.lasts.1),
                });
                i = j;
            } else {
                i += 1;
            }
        }
        let mut dice = Dice::new(seed.wrapping_add(1));
        let mut out = Vec::with_capacity(length);
        let mut wander = vec![(0.0f64, 0.0f64); K];
        let mut slow: Vec<(f64, f64)> = (0..K).map(|_| dice.gauss()).collect();
        let mut was = vec![(0.0f64, 0.0f64); K];
        let mut now_is = vec![(0.0f64, 0.0f64); K];
        let (mut angle, mut eased) = (0.0f64, lr[0]);
        let ease = 1.0 / (0.004 * rate);
        let mut count = K;
        let dt = BLOCK as f64 / rate;
        let stays = |time: f64| -> (f64, f64) {
            let keep = (-dt / time).exp();
            (keep, (1.0 - keep * keep).sqrt())
        };
        let (quick, long, spell, hum) = (stays(0.12), stays(0.6), stays(0.04), stays(0.3));
        let (mut first, mut last) = (0usize, 0usize);
        let reference: f64 = (0..((11_000.0 * 120.0 / 10_500.0) as usize).min(K)).map(|k| self.harmonic(k + 1, 10_500.0, [1.0, 0.0, 0.0], Phases::Recorded).0.powi(2)).sum();
        let mut working = drive.unwrap_or(load)[0].clamp(0.0, 1.0);
        // (A stray burst: what is left of it, how long it is, how high. And the unloaded level's wander.)
        let (mut stray, mut sway) = ((0.0f64, 1.0f64, 0.0f64), 0.0f64);
        // A burst's shape (0 to 1) at x from -0.5 to 0.5 of its length, and its share by frequency.
        let shape = |x: f64| ((0.5 - x.abs()) / 0.2).clamp(0.0, 1.0);
        let share = |f: f64| -> f64 {
            let points = [(200f64, 0.3f64), (500.0, 0.52), (1000.0, 1.0), (2100.0, 0.48), (4200.0, 0.12), (8500.0, 0.05)];
            let hi = points.partition_point(|p| p.0 <= f).clamp(1, points.len() - 1);
            let x = ((f / points[hi - 1].0).ln() / (points[hi].0 / points[hi - 1].0).ln()).clamp(0.0, 1.0);
            points[hi - 1].1 + (points[hi].1 - points[hi - 1].1) * x
        };
        let (mut spell_own, mut spell_all) = (dice.gauss().0, shared.gauss().0);
        let (mut whine_was, mut whine_now, mut whine_angle, mut whine_slow, mut whine_wander) = ((0.0f64, 0.0f64), (0.0f64, 0.0f64), 0.0f64, dice.gauss().0, (0.0f64, 0.0f64));
        for n in 0..length {
            let now = t[0] + n as f64 / rate;
            while last < changes.len() && changes[last].at - 0.12 <= now {
                last += 1;
            }
            while first < last && changes[first].at + 0.3 < now {
                first += 1;
            }
            // The lap's rpm, each step near taken out and the shift as
            // it goes put in.
            let mut wanted = at(now, &lr);
            for c in &changes[first..last] {
                wanted += c.size * (c.done(now - c.at) - ((now - c.from) / (c.to - c.from).max(1e-6)).clamp(0.0, 1.0));
            }
            eased += (wanted - eased) * ease;
            let revs = eased.exp();
            if n % BLOCK == 0 {
                let l = at(now, load).clamp(0.0, 1.0);
                let mix = self.mix(revs, l, life.off, life.own_pedal);
                // (The engine's own load, 60 ms behind what is asked.)
                working += (drive.map_or(l, |d| at(now, d)).clamp(0.0, 1.0) - working) * (dt / 0.06).min(1.0);
                let slack = 1.0 - working;
                sway = spell.0 * sway + spell.1 * shared.gauss().0;
                let quiet = 10f64.powf((life.unloaded.swing * sway - life.unloaded.quiet) * slack / 20.0);
                // The bursts: a downshift's, and stray ones while unloaded.
                let mut burst = 0.0f64;
                for c in changes[first..last].iter().filter(|c| c.brap > 0.0) {
                    burst = burst.max(c.brap * shape((now - c.at - c.brap_at) / c.brap_wide));
                }
                if stray.0 > 0.0 {
                    burst = burst.max(stray.2 * shape(0.5 - stray.0 / stray.1));
                    stray.0 -= dt;
                } else if shared.uniform() < life.brap.stray * dt * slack {
                    let wide = life.brap.lasts.0 + (life.brap.lasts.1 - life.brap.lasts.0) * shared.uniform();
                    stray = (wide, wide, life.brap.high.0 + 0.5 * (life.brap.high.1 - life.brap.high.0) * shared.uniform());
                }
                let rasp = 10f64.powf((life.unloaded.rasp * slack + 0.5 * burst) / 10.0);
                // Through an upshift the cycles are less like the steady
                // ones (0.53 against 0.85 at its middle, back by 150 ms
                // after). The level hardly dips: half a dB at most,
                // beyond the dB it loses with the rpm.
                let (mut dip, mut held) = (0.0f64, 1.0f64);
                for c in changes[first..last].iter().filter(|c| c.up) {
                    let tau = now - c.at;
                    dip = dip.max(c.dip * (-0.5 * ((tau - c.dip_at) / (c.dip_wide / 2.355)).powi(2)).exp());
                    held = held.min(1.0 - life.rough * (-(tau / if tau < 0.0 { 0.045 } else { 0.07 }).powi(2)).exp());
                }
                spell_own = spell.0 * spell_own + spell.1 * dice.gauss().0;
                spell_all = spell.0 * spell_all + spell.1 * shared.gauss().0;
                let uneven = (0.5 * life.spells * (spell_own + spell_all) * std::f64::consts::FRAC_1_SQRT_2 - 0.25 * life.spells * life.spells).exp();
                let mut whole = 0.0;
                count = ((11_000.0 * 120.0 / revs) as usize).min(K);
                std::mem::swap(&mut was, &mut now_is);
                for k in 0..K {
                    if k >= count {
                        now_is[k] = (0.0, 0.0);
                        continue;
                    }
                    let (amplitude, phase, moves) = self.harmonic(k + 1, revs, mix, Phases::Recorded);
                    let f = (k + 1) as f64 * revs / 120.0;
                    let g = dice.gauss();
                    let cycles = (life.lasting.0 * (life.lasting.1 / f).min(1.0)).max(0.02);
                    let keep = (-dt / (cycles * 120.0 / revs)).exp();
                    let fresh = (1.0 - keep * keep).sqrt() * std::f64::consts::FRAC_1_SQRT_2;
                    wander[k] = (keep * wander[k].0 + fresh * g.0, keep * wander[k].1 + fresh * g.1);
                    let made_up = 1.0 / (1.0 - (1.0 - keep) / 3.0).sqrt();
                    let g = dice.gauss();
                    slow[k] = (quick.0 * slow[k].0 + quick.1 * g.0, long.0 * slow[k].1 + long.1 * g.1);
                    let far = life.drift[if k < 8 { 0 } else if k < 24 { 1 } else { 2 }];
                    // (Its mean power kept: a level spread by s dB has
                    // exp((s ln 10 / 10)^2 / 2) times the power.)
                    let drift = 10f64.powf((far.0 * slow[k].0 + far.1 * slow[k].1) / 20.0) * (-(std::f64::consts::LN_10 / 10.0).powi(2) * (far.0 * far.0 + far.1 * far.1) / 4.0).exp();
                    // (The spells are the strong harmonics': above
                    // them the noise is as even as the recordings'.)
                    let spelled = (1.0 - (f / 1000.0).ln() / 3f64.ln()).clamp(0.0, 1.0);
                    let steady = (1.0 - moves * (1.0 + spelled * (uneven * uneven - 1.0))).clamp(0.0, 1.0) * held;
                    // (Unloaded: what does not repeat up against what does.)
                    let steady = steady / (steady + (1.0 - steady) * rasp).max(1e-12);
                    let moving = life.grit * (1.0 - steady).max(0.0).sqrt() * made_up;
                    let tone = quiet * 10f64.powf((burst * share(f) - slack * (if k == 0 { life.unloaded.rumble } else { 0.0 } + life.unloaded.dull * ((f / 1200.0).ln() / 2f64.ln()).clamp(0.0, 1.0))) / 20.0);
                    let weight = (1.0 - 0.7 * (f / 1500.0).ln() / 4f64.ln()).clamp(0.3, 1.0);
                    let a = amplitude * drift * tone * 10f64.powf(-dip * weight / 20.0);
                    whole += amplitude * amplitude;
                    let (wr, wi) = (steady.sqrt() + moving * wander[k].0, moving * wander[k].1);
                    let (c, s) = (a * phase.cos(), a * phase.sin());
                    now_is[k] = (c * wr - s * wi, c * wi + s * wr);
                }
                if life.levelled {
                    // (As loud at all revs but for its low points, which a levelled layer follows under 5000 rpm.)
                    let under = (0..3).filter(|c| revs < LINE && self.low[*c].is_some()).map(|c| mix[c] * (self.level_at(c, revs) - self.level_at(c, LINE))).sum::<f64>()
                        / mix.iter().sum::<f64>().max(1e-9);
                    let g = (reference / whole.max(1e-30)).sqrt() * 10f64.powf(under / 20.0);
                    for v in now_is[..count].iter_mut() {
                        *v = (v.0 * g, v.1 * g);
                    }
                    whole = reference;
                }
                if speed.is_some() {
                    whine_slow = hum.0 * whine_slow + hum.1 * dice.gauss().0;
                    let (keep, fresh) = stays(0.02);
                    let g = dice.gauss();
                    whine_wander = (keep * whine_wander.0 + fresh * std::f64::consts::FRAC_1_SQRT_2 * g.0, keep * whine_wander.1 + fresh * std::f64::consts::FRAC_1_SQRT_2 * g.1);
                    let a = (whole * 10f64.powf(life.whine / 10.0)).sqrt() * 10f64.powf(1.5 * whine_slow / 20.0);
                    whine_was = whine_now;
                    whine_now = (a * (0.92 + 0.4 * whine_wander.0), a * 0.4 * whine_wander.1);
                }
                if n == 0 {
                    was.clone_from(&now_is);
                    whine_was = whine_now;
                }
            }
            let part = (n % BLOCK) as f64 / BLOCK as f64;
            let turn = 2.0 * std::f64::consts::PI * angle;
            let (wr, wi) = (turn.cos(), turn.sin());
            let (mut pr, mut pi) = (wr, wi);
            let mut v = 0.0;
            for k in 0..count {
                let c = (was[k].0 + (now_is[k].0 - was[k].0) * part, was[k].1 + (now_is[k].1 - was[k].1) * part);
                v += c.0 * pr - c.1 * pi;
                (pr, pi) = (pr * wr - pi * wi, pr * wi + pi * wr);
            }
            if let Some(speed) = speed {
                let turn = 2.0 * std::f64::consts::PI * whine_angle;
                let c = (whine_was.0 + (whine_now.0 - whine_was.0) * part, whine_was.1 + (whine_now.1 - whine_was.1) * part);
                v += c.0 * turn.cos() - c.1 * turn.sin();
                whine_angle += life.wheel * at(now, speed).max(0.0) / rate;
                whine_angle -= whine_angle.floor();
            }
            out.push(v as f32);
            angle += revs / 120.0 / rate;
            angle -= angle.floor();
        }
        out
    }
}
