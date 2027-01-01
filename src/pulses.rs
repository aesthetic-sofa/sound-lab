//! The engine as six cylinders firing in turn.
//!
//! A 90 degree V6 on a three-throw crank fires at uneven intervals, 90
//! and 150 degrees by turns. Each firing sends a pulse to the
//! microphone along that cylinder's own path: its own length (a delay)
//! and its own loudness. What is heard at harmonic k of the cycle, at
//! frequency f, is then the six pulses added as arrows,
//!
//!   A(k, f) = sum over cylinders of g_c exp(-2 pi i (k a_c + f d_c))
//!
//! (a_c the firing angle as a part of the cycle, d_c the delay), times
//! what all the pulses share: their own spectrum and the resonances
//! they pass through, which depend on the frequency alone. The firing
//! angles fix which harmonics the six reinforce and which they cancel;
//! the delays turn that pattern with the frequency. So this says more
//! than a filter does: how loud harmonic k is at frequency f depends
//! on both, in a way ten numbers set.

use crate::model::{self, Template};

/// The firing angles, as parts of the cycle (720 degrees of crank).
pub const FIRING: [f64; 6] = [0.0, 90.0 / 720.0, 240.0 / 720.0, 330.0 / 720.0, 480.0 / 720.0, 570.0 / 720.0];

/// Each cylinder's loudness and delay (s) to the microphone.
#[derive(Clone, Copy, Debug)]
pub struct Paths {
    pub gain: [f64; 6],
    pub delay: [f64; 6],
}

impl Paths {
    /// The six pulses added, at harmonic k and frequency f.
    pub fn factor(&self, k: usize, f: f64) -> (f64, f64) {
        let mut sum = (0.0, 0.0);
        for c in 0..6 {
            let angle = -2.0 * std::f64::consts::PI * (k as f64 * FIRING[c] + f * self.delay[c]);
            sum = (sum.0 + self.gain[c] * angle.cos(), sum.1 + self.gain[c] * angle.sin());
        }
        sum
    }

    /// Its size in dB, against the six in step; never under -26.
    pub fn level(&self, k: usize, f: f64) -> f64 {
        let a = self.factor(k, f);
        let whole: f64 = self.gain.iter().sum();
        10.0 * ((a.0 * a.0 + a.1 * a.1) / (whole * whole).max(1e-30)).max(0.0025).log10()
    }
}

/// A harmonic of a template that is steady from cycle to cycle: which
/// template, which harmonic, its frequency and its level (dB).
#[derive(Clone, Copy)]
pub struct Point {
    pub template: usize,
    pub k: usize,
    pub f: f64,
    pub y: f64,
}

/// The steady harmonics of each template up to 6 kHz: at least half
/// the same from cycle to cycle, and within 20 dB of the loudest such.
pub fn points(templates: &[Template]) -> Vec<Point> {
    let mut out = Vec::new();
    for (i, t) in templates.iter().enumerate() {
        let level = |k: usize| 10.0 * (t.mean[k - 1].0.powi(2) + t.mean[k - 1].1.powi(2) + 1e-30).log10();
        let ks: Vec<usize> = (1..=model::K).filter(|k| t.frequency(*k) <= 6_000.0 && t.frequency(*k) >= 40.0 && t.steady(*k) >= 0.5).collect();
        let top = ks.iter().map(|k| level(*k)).fold(f64::MIN, f64::max);
        out.extend(ks.iter().filter(|k| level(**k) > top - 20.0).map(|k| Point { template: i, k: *k, f: t.frequency(*k), y: level(*k) }));
    }
    out
}

/// What all pulses share, fitted in dB: a filter by frequency (24 to
/// the octave), what the throttle and each recording do by third
/// octave, and each template's level.
pub struct Smooth {
    pub filter: Vec<f64>,
    pub tilt: [Vec<f64>; 3],
    pub colour: Vec<Vec<f64>>,
    pub level: Vec<f64>,
}

impl Smooth {
    pub fn at(&self, f: f64) -> f64 {
        let m = (24.0 * (f / 20.0).log2()).clamp(0.0, (self.filter.len() - 1) as f64);
        let (lo, part) = (m.floor() as usize, m - m.floor());
        self.filter[lo] + (self.filter[(lo + 1).min(self.filter.len() - 1)] - self.filter[lo]) * part
    }

    /// A point's level by the fit, its template's level apart.
    pub fn shape(&self, t: &Template, f: f64) -> f64 {
        let band = model::third(f);
        self.at(f) + self.tilt[t.class][band] + self.colour[t.recording][band]
    }
}

/// Fit what the pulses share to the points `used`, each less what the
/// paths say of it (`array`, dB): each part in turn the weighted mean
/// of what the others leave.
pub fn smooth(templates: &[Template], recordings: usize, points: &[Point], used: &[bool], array: &[f64]) -> Smooth {
    const GRID: usize = 236;
    let mut s = Smooth { filter: vec![0.0; GRID], tilt: [vec![0.0; 30], vec![0.0; 30], vec![0.0; 30]], colour: vec![vec![0.0; 30]; recordings], level: vec![0.0; templates.len()] };
    let weight = |t: &Template| (t.n as f64).min(300.0);
    let grid = |f: f64| ((24.0 * (f / 20.0).log2()).round().max(0.0) as usize).min(GRID - 1);
    for _ in 0..40 {
        let mut acc = vec![(0.0, 0.0); templates.len()];
        for (p, a) in points.iter().zip(array).filter(|(p, _)| used[p.template]) {
            let t = &templates[p.template];
            acc[p.template] = (acc[p.template].0 + p.y - a - s.shape(t, p.f), acc[p.template].1 + 1.0);
        }
        for (l, a) in s.level.iter_mut().zip(&acc) {
            if a.1 > 0.0 {
                *l = a.0 / a.1;
            }
        }
        let mut acc = vec![(0.0, 0.0); GRID];
        for (p, a) in points.iter().zip(array).filter(|(p, _)| used[p.template]) {
            let t = &templates[p.template];
            let rest = p.y - a - s.level[p.template] - s.shape(t, p.f) + s.at(p.f);
            let m = grid(p.f);
            acc[m] = (acc[m].0 + weight(t) * rest, acc[m].1 + weight(t));
        }
        let known: Vec<usize> = (0..GRID).filter(|m| acc[*m].1 > 0.0).collect();
        if known.is_empty() {
            break;
        }
        let filled: Vec<f64> = (0..GRID)
            .map(|m| {
                let near = known.iter().min_by_key(|k| (**k as i64 - m as i64).abs()).copied().unwrap_or(0);
                acc[near].0 / acc[near].1
            })
            .collect();
        for m in 0..GRID {
            let (a, b) = (m.saturating_sub(1), (m + 1).min(GRID - 1));
            s.filter[m] = 0.25 * filled[a] + 0.5 * filled[m] + 0.25 * filled[b];
        }
        let mean = known.iter().map(|m| s.filter[*m]).sum::<f64>() / known.len() as f64;
        s.filter.iter_mut().for_each(|v| *v -= mean);
        s.level.iter_mut().for_each(|v| *v += mean);
        let mut colour = vec![vec![(0.0, 0.0); 30]; recordings];
        for (p, a) in points.iter().zip(array).filter(|(p, _)| used[p.template]) {
            let t = &templates[p.template];
            let band = model::third(p.f);
            let rest = p.y - a - s.level[p.template] - s.shape(t, p.f) + s.colour[t.recording][band];
            let c = &mut colour[t.recording][band];
            *c = (c.0 + weight(t) * rest, c.1 + weight(t));
        }
        for r in 0..recordings {
            for b in 0..30 {
                s.colour[r][b] = colour[r][b].0 / (colour[r][b].1 + 300.0);
            }
        }
        let mut tilt = [vec![(0.0, 0.0); 30], vec![(0.0, 0.0); 30], vec![(0.0, 0.0); 30]];
        for (p, a) in points.iter().zip(array).filter(|(p, _)| used[p.template]) {
            let t = &templates[p.template];
            let band = model::third(p.f);
            let rest = p.y - a - s.level[p.template] - s.shape(t, p.f) + s.tilt[t.class][band];
            let c = &mut tilt[t.class][band];
            *c = (c.0 + weight(t) * rest, c.1 + weight(t));
        }
        for c in 1..3 {
            for b in 0..30 {
                s.tilt[c][b] = tilt[c][b].0 / (tilt[c][b].1 + 100.0);
            }
        }
    }
    s
}

/// How far the points are from what is said of them (`said`, dB, each
/// template's level apart): the weighted sum of squares, each
/// template's own best level given.
fn loss(templates: &[Template], points: &[Point], used: &[bool], rest: &[f64], said: &[f64]) -> f64 {
    let mut acc = vec![(0.0, 0.0, 0.0); templates.len()];
    for (i, p) in points.iter().enumerate().filter(|(_, p)| used[p.template]) {
        let d = rest[i] - said[i];
        let a = &mut acc[p.template];
        *a = (a.0 + d, a.1 + d * d, a.2 + 1.0);
    }
    acc.iter().zip(templates).filter(|(a, _)| a.2 > 0.0).map(|(a, t)| (t.n as f64).min(300.0) * (a.1 - a.0 * a.0 / a.2)).sum()
}

/// The paths that best explain what the smooth part leaves (`rest`, dB
/// per point): from several random starts, each cylinder's delay and
/// loudness in turn, over a grid and then finer.
pub fn paths(templates: &[Template], points: &[Point], used: &[bool], rest: &[f64], starts: usize, first: Option<Paths>) -> (Paths, f64) {
    let mut seed = 0x1234_5678_9ABC_DEFu64;
    let mut random = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 11) as f64 / (1u64 << 53) as f64
    };
    let said = |p: &Paths| -> Vec<f64> { points.iter().map(|q| p.level(q.k, q.f)).collect() };
    let mut best: Option<(Paths, f64)> = None;
    for start in 0..starts.max(1) {
        let mut p = match first {
            Some(f) if start == 0 => f,
            _ => {
                let mut p = Paths { gain: [1.0; 6], delay: [0.0; 6] };
                for c in 0..6 {
                    p.gain[c] = 0.3 + 0.7 * random();
                    p.delay[c] = if c == 0 { 0.0 } else { (random() - 0.5) * 3e-3 };
                }
                p
            }
        };
        let mut now = loss(templates, points, used, rest, &said(&p));
        for _ in 0..8 {
            let before = now;
            for c in 0..6 {
                // The delay: every 30 microseconds over 3 ms either
                // way, then every 3 about the best. (All six moved
                // together change nothing: the first stays.)
                for (span, step) in [(3e-3, 30e-6), (30e-6, 3e-6)] {
                    if c == 0 {
                        break;
                    }
                    let centre = if span > 1e-3 { 0.0 } else { p.delay[c] };
                    let mut d = centre - span;
                    while d <= centre + span {
                        let mut q = p;
                        q.delay[c] = d;
                        let l = loss(templates, points, used, rest, &said(&q));
                        if l < now {
                            (now, p) = (l, q);
                        }
                        d += step;
                    }
                }
                for g in 0..=40 {
                    let mut q = p;
                    q.gain[c] = 0.05 * g as f64;
                    if q.gain.iter().sum::<f64>() > 0.2 {
                        let l = loss(templates, points, used, rest, &said(&q));
                        if l < now {
                            (now, p) = (l, q);
                        }
                    }
                }
            }
            if before - now < 1e-4 * before {
                break;
            }
        }
        if best.map_or(true, |b| now < b.1) {
            best = Some((p, now));
        }
    }
    let (mut p, l) = best.unwrap_or((Paths { gain: [1.0; 6], delay: [0.0; 6] }, f64::MAX));
    let loudest = p.gain.iter().cloned().fold(0.0, f64::max).max(1e-9);
    p.gain.iter_mut().for_each(|g| *g /= loudest);
    (p, l)
}

/// The root mean square (dB) by which the points of the templates
/// `which` passes lie from what is said of them, each template's own
/// level given; and how many points.
pub fn apart(templates: &[Template], points: &[Point], said: &[f64], which: &dyn Fn(&Template) -> bool) -> (f64, usize) {
    let mut acc = vec![(0.0, 0.0, 0.0); templates.len()];
    for (i, p) in points.iter().enumerate().filter(|(_, p)| which(&templates[p.template])) {
        let d = p.y - said[i];
        let a = &mut acc[p.template];
        *a = (a.0 + d, a.1 + d * d, a.2 + 1.0);
    }
    let (mut sum, mut n) = (0.0, 0.0);
    for a in acc.iter().filter(|a| a.2 > 1.0) {
        sum += a.1 - a.0 * a.0 / a.2;
        n += a.2;
    }
    ((sum / n.max(1.0)).sqrt(), n as usize)
}
