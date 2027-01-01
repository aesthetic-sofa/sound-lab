//! A recording cut by the engine's cycles (two turns of the crank, the
//! period its sound repeats with), every cut at the same place in the
//! cycle's waveform: a cycle from one part of the lap can then follow a
//! cycle from another without a break.
//!
//! The tracked rpm gives the cycle's length well and where it begins not
//! at all. Each cycle's first harmonics are set against the mean of the
//! cycles at about its rpm (a template), the shift along the cycle that
//! fits best is found, and the cuts are moved by it. A few rounds, since
//! the templates sharpen as the cuts settle.

use crate::track::Track;

/// The cycle's harmonics the fit is made on: orders 0.5 to 12.
const H: usize = 24;
/// Templates by rpm: steps of 2 % from `BASE`.
const BASE: f64 = 3000.0;
const BIN: f64 = 0.02;

type Harmonics = [(f64, f64); H];

pub struct Cycles {
    /// Where the cycles begin (samples, with fractions); one more than
    /// there are cycles.
    pub marks: Vec<f64>,
    /// How well each cycle fits the template at its rpm (1: the same
    /// shape; under 0.5: something else, or noise) and its level (rms).
    pub fit: Vec<f32>,
    pub level: Vec<f32>,
}

impl Cycles {
    pub fn len(&self) -> usize {
        self.marks.len() - 1
    }

    pub fn rpm(&self, i: usize, rate: f64) -> f64 {
        120.0 * rate / (self.marks[i + 1] - self.marks[i])
    }
}

/// The first harmonics of the cycle between two cuts, and its rms.
fn harmonics(x: &[f32], from: f64, to: f64) -> (Harmonics, f32) {
    let mut c = [(0.0, 0.0); H];
    let (a, b) = (from.ceil() as usize, (to.ceil() as usize).min(x.len()));
    let length = to - from;
    let mut square = 0.0f64;
    for n in a..b {
        let v = x[n] as f64;
        square += v * v;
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
    for h in c.iter_mut() {
        *h = (h.0 / n, h.1 / n);
    }
    (c, (square / n).sqrt() as f32)
}

fn norm(c: &Harmonics) -> f64 {
    c.iter().map(|h| h.0 * h.0 + h.1 * h.1).sum::<f64>().sqrt()
}

/// `c` as it would be had its cycle begun `s` of a cycle later.
fn shifted(c: &Harmonics, s: f64) -> Harmonics {
    let mut out = *c;
    for (k, h) in out.iter_mut().enumerate() {
        let a = 2.0 * std::f64::consts::PI * (k + 1) as f64 * s;
        *h = (h.0 * a.cos() - h.1 * a.sin(), h.0 * a.sin() + h.1 * a.cos());
    }
    out
}

/// The shift of `c` (of a cycle, -0.5 to 0.5) that best fits `template`,
/// and how well it then fits (-1 to 1).
fn best_shift(c: &Harmonics, template: &Harmonics) -> (f64, f64) {
    // conj(T) c, harmonic by harmonic: its sum turned by the shift is
    // the fit.
    let cross: Vec<(f64, f64)> = c
        .iter()
        .zip(template)
        .map(|(c, t)| (t.0 * c.0 + t.1 * c.1, t.0 * c.1 - t.1 * c.0))
        .collect();
    let at = |s: f64| {
        cross
            .iter()
            .enumerate()
            .map(|(k, x)| {
                let a = 2.0 * std::f64::consts::PI * (k + 1) as f64 * s;
                x.0 * a.cos() - x.1 * a.sin()
            })
            .sum::<f64>()
    };
    const GRID: usize = 512;
    let values: Vec<f64> = (0..GRID).map(|k| at(k as f64 / GRID as f64 - 0.5)).collect();
    let top = (0..GRID).max_by(|a, b| values[*a].total_cmp(&values[*b])).unwrap_or(0);
    let (l, m, r) = (values[(top + GRID - 1) % GRID], values[top], values[(top + 1) % GRID]);
    let bend = l - 2.0 * m + r;
    let fine = if bend < 0.0 { 0.5 * (l - r) / bend } else { 0.0 };
    let s = (top as f64 + fine) / GRID as f64 - 0.5;
    (s, at(s) / (norm(c) * norm(template) + 1e-30))
}

fn bin_of(rpm: f64) -> usize {
    ((rpm / BASE).ln() / BIN).max(0.0) as usize
}

/// A cycle's shape, for setting against another's: its first harmonics
/// over their norm. (Nought for a silent one.)
pub type Shape = [(f32, f32); H];

pub fn shape(x: &[f32], from: f64, to: f64) -> Shape {
    let (c, _) = harmonics(x, from, to);
    let n = norm(&c);
    let mut out = [(0.0, 0.0); H];
    if n > 0.0 {
        for (o, h) in out.iter_mut().zip(&c) {
            *o = ((h.0 / n) as f32, (h.1 / n) as f32);
        }
    }
    out
}

/// How unlike two cycles' shapes are: 0 the same waveform, 1 nothing in
/// common, 2 one the other upside down.
pub fn unlike(a: &Shape, b: &Shape) -> f32 {
    1.0 - a.iter().zip(b).map(|(p, q)| p.0 * q.0 + p.1 * q.1).sum::<f32>()
}

/// The mean shape of a recording's cycles at each rpm step: of the
/// cycles kept that fit their own recording's, where there are twenty.
pub struct Shapes(Vec<Option<Harmonics>>);

pub fn shapes(x: &[f32], rate: f64, cycles: &Cycles, keep: &[bool]) -> Shapes {
    let mut sums: Vec<(Harmonics, usize)> = Vec::new();
    for i in 0..cycles.len() {
        if !keep[i] || cycles.fit[i] < 0.6 {
            continue;
        }
        let (c, _) = harmonics(x, cycles.marks[i], cycles.marks[i + 1]);
        let n = norm(&c);
        let b = bin_of(cycles.rpm(i, rate));
        if n <= 0.0 {
            continue;
        }
        if sums.len() <= b {
            sums.resize(b + 1, ([(0.0, 0.0); H], 0));
        }
        for (s, h) in sums[b].0.iter_mut().zip(&c) {
            *s = (s.0 + h.0 / n, s.1 + h.1 / n);
        }
        sums[b].1 += 1;
    }
    Shapes(sums.into_iter().map(|(s, n)| (n >= 20).then_some(s)).collect())
}

/// How one recording's cycles lie against another's: the one shift of
/// `b`'s (of a cycle) that fits `a`'s best over all the rpm steps both
/// have, and at each such step the rpm, the fit at that shift and the
/// best fit at any.
pub fn between(a: &Shapes, b: &Shapes) -> (f64, Vec<(f64, f64, f64)>) {
    const GRID: usize = 720;
    let pairs: Vec<(usize, &Harmonics, &Harmonics)> =
        a.0.iter().zip(&b.0).enumerate().filter_map(|(k, (p, q))| Some((k, p.as_ref()?, q.as_ref()?))).collect();
    let fit = |p: &Harmonics, q: &Harmonics, s: f64| {
        let turned = shifted(q, s);
        turned.iter().zip(p).map(|(c, t)| t.0 * c.0 + t.1 * c.1).sum::<f64>() / (norm(p) * norm(q) + 1e-30)
    };
    let at = |k: usize| k as f64 / GRID as f64 - 0.5;
    let total = |s: f64| pairs.iter().map(|(_, p, q)| fit(p, q, s)).sum::<f64>();
    let best = (0..GRID).map(|k| (total(at(k)), k)).fold((f64::MIN, 0), |m, v| if v.0 > m.0 { v } else { m }).1;
    let shift = at(best);
    let steps = pairs.iter().map(|(k, p, q)| (BASE * ((*k as f64 + 0.5) * BIN).exp(), fit(p, q, shift), best_shift(q, p).1)).collect();
    (shift, steps)
}

pub fn cut(x: &[f32], rate: f64, track: &Track) -> Cycles {
    // The cycle count at every sample, by the tracked rpm.
    let n = x.len();
    let mut count = vec![0.0f64; n];
    for k in 1..n {
        count[k] = count[k - 1] + track.rpm_at(k) / 120.0 / rate;
    }
    let mut out = Cycles { marks: Vec::new(), fit: Vec::new(), level: Vec::new() };
    let rounds = 5;
    for round in 0..rounds {
        // The cuts: where the count passes each whole number.
        let mut marks = Vec::new();
        let mut next = count[0].ceil();
        for k in 1..n {
            while count[k] >= next {
                let f = (next - count[k - 1]) / (count[k] - count[k - 1]).max(1e-12);
                marks.push((k - 1) as f64 + f);
                next += 1.0;
            }
        }
        let cycles = marks.len() - 1;
        let parts: Vec<(Harmonics, f32)> = (0..cycles).map(|i| harmonics(x, marks[i], marks[i + 1])).collect();
        let bins: Vec<usize> = (0..cycles).map(|i| bin_of(120.0 * rate / (marks[i + 1] - marks[i]))).collect();
        let mut loud: Vec<f32> = parts.iter().map(|p| p.1).collect();
        loud.sort_by(|a, b| a.total_cmp(b));
        let quiet = 0.1 * loud[loud.len() / 2];
        let most = bins.iter().max().copied().unwrap_or(0) + 2;
        let mut templates = vec![([(0.0, 0.0); H], 0usize); most];
        let add = |t: &mut ([(f64, f64); H], usize), c: &Harmonics| {
            for (a, b) in t.0.iter_mut().zip(c) {
                *a = (a.0 + b.0, a.1 + b.1);
            }
            t.1 += 1;
        };
        // The template for a bin: its own cycles and its neighbours'.
        let around = |templates: &[(Harmonics, usize)], b: usize| {
            let mut sum = ([(0.0, 0.0); H], 0);
            for k in b.saturating_sub(1)..=(b + 1).min(templates.len() - 1) {
                for (a, t) in sum.0.iter_mut().zip(&templates[k].0) {
                    *a = (a.0 + t.0, a.1 + t.1);
                }
                sum.1 += templates[k].1;
            }
            sum
        };
        let mut shifts: Vec<Option<f64>> = vec![None; cycles];
        let mut measured = vec![0.0f64; cycles];
        let mut fits = vec![0.0f32; cycles];
        if round == 0 {
            // The first round, in the order of time: a cycle is set
            // against the template of its rpm so far, or else against
            // the cycle before it, and joins the template as it then
            // lies.
            let mut before: Option<Harmonics> = None;
            for i in 0..cycles {
                if parts[i].1 < quiet {
                    continue;
                }
                let near = around(&templates, bins[i]);
                let template = if near.1 >= 4 { Some(near.0) } else { before };
                let (s, fit) = template.map_or((0.0, 1.0), |t| best_shift(&parts[i].0, &t));
                fits[i] = fit as f32;
                measured[i] = s;
                if fit > 0.5 {
                    let lies = shifted(&parts[i].0, s);
                    add(&mut templates[bins[i]], &lies);
                    before = Some(lies);
                    shifts[i] = Some(s);
                }
            }
        } else {
            // After it: the templates are the cycles as the last round
            // left them, and every cycle is set against its own.
            for i in 0..cycles {
                if out.fit.get(i).is_some_and(|f| *f > 0.5) && parts[i].1 >= quiet {
                    add(&mut templates[bins[i]], &parts[i].0);
                }
            }
            for i in 0..cycles {
                let near = around(&templates, bins[i]);
                if parts[i].1 < quiet || near.1 < 4 {
                    continue;
                }
                let (s, fit) = best_shift(&parts[i].0, &near.0);
                fits[i] = fit as f32;
                measured[i] = s;
                if fit > 0.5 {
                    shifts[i] = Some(s);
                }
            }
        }
        let fitted: Vec<f64> = shifts.iter().flatten().map(|s| s.abs()).collect();
        let mut sorted = fitted.clone();
        sorted.sort_by(|a, b| a.total_cmp(b));
        let mut good: Vec<f32> = fits.iter().cloned().filter(|f| *f > 0.5).collect();
        good.sort_by(|a, b| a.total_cmp(b));
        eprintln!(
            "  round {round}: {cycles} cycles, {} fit a template (median fit {:.2}); shifts: median {:.4} of a cycle, 90th centile {:.4}",
            fitted.len(),
            good.get(good.len() / 2).copied().unwrap_or(0.0),
            sorted.get(sorted.len() / 2).copied().unwrap_or(0.0),
            sorted.get(sorted.len() * 9 / 10).copied().unwrap_or(0.0),
        );
        out = Cycles { marks: marks.clone(), fit: fits.clone(), level: parts.iter().map(|p| p.1).collect() };
        if round + 1 == rounds {
            break;
        }
        // Move the count by the shifts, followed as a slow thing (the
        // crank does not jitter): each cycle pulls the correction
        // towards its own shift by how well it fits, and by no more
        // than a twentieth of a cycle; once forwards and once back, the
        // two halved. A poor fit pulls not at all, so under braking the
        // cuts keep to the tracked rpm.
        let points: Vec<(f64, f64, f64)> = (0..cycles)
            .filter(|i| fits[*i] > 0.0)
            .map(|i| (0.5 * (marks[i] + marks[i + 1]), -measured[i], (0.5 * ((fits[i] as f64 - 0.5) / 0.3)).clamp(0.0, 0.5)))
            .collect();
        let follow = |est: &mut f64, p: &(f64, f64, f64)| {
            let mut innovation = p.1 - *est;
            innovation -= innovation.round();
            *est += p.2 * innovation.clamp(-0.05, 0.05);
            *est
        };
        let mut est = points.iter().find(|p| p.2 > 0.3).map_or(0.0, |p| p.1);
        let forward: Vec<f64> = points.iter().map(|p| follow(&mut est, p)).collect();
        let mut backward = vec![0.0; points.len()];
        for k in (0..points.len()).rev() {
            backward[k] = follow(&mut est, &points[k]);
        }
        let smooth: Vec<f64> = (0..points.len())
            .map(|k| if (forward[k] - backward[k]).abs() < 0.3 { 0.5 * (forward[k] + backward[k]) } else { forward[k] })
            .collect();
        let mut at = 0;
        for (k, c) in count.iter_mut().enumerate() {
            let t = k as f64;
            while at + 1 < points.len() && points[at + 1].0 < t {
                at += 1;
            }
            let d = if points.is_empty() {
                0.0
            } else if t <= points[at].0 || at + 1 >= points.len() {
                smooth[at]
            } else {
                let f = (t - points[at].0) / (points[at + 1].0 - points[at].0);
                smooth[at] + (smooth[at + 1] - smooth[at]) * f
            };
            *c += d;
        }
        // (The count must still rise.)
        for k in 1..n {
            if count[k] <= count[k - 1] {
                count[k] = count[k - 1] + 1e-9;
            }
        }
    }
    out
}
