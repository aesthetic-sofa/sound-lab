//! The plank on the ground: what a car touching the track adds to its
//! sound.
//!
//! Measured in Gasly's pole lap at Monza, whose car touches through
//! Curva Grande (21.3 to 26.7 s of the recording, at 300 to 308 km/h),
//! against the stretch right after it, in the same gear at the same
//! revs (`added`, `floor`, `across` in main.rs):
//! - a hiss: 2 dB over the engine at 6 kHz, 9 dB at 13 kHz, alike
//!   within 1 dB measured in seventh gear and in eighth;
//! - between the engine's harmonics, where the engine hides it from a
//!   plain comparison, 2 to 4 dB more from 250 Hz to 2.5 kHz. So it is
//!   a noise with about as much power in every third octave from 60 Hz
//!   to 6 kHz (25 dB under the engine's whole sound each), less above
//!   (8 dB less by 13 kHz): 12 dB under the engine in all;
//! - it flutters: its level swings by some 3 dB (one standard
//!   deviation) in grains of about 15 ms (alike to itself by 0.56 after
//!   10 ms, 0.19 after 20 ms, not at all after 40 ms);
//! - the flutter is one: the two channels' levels move together (0.76;
//!   0.21 without the plank) and so do the two halves of a band (0.72;
//!   0.08), while the channels' sounds themselves are unrelated
//!   (coherence 0.01);
//! - it comes and goes within 10 to 20 ms: in bursts of 60 to 70 ms
//!   where the car first touches, then several times a second with the
//!   car's bouncing. That part is the car's own motion and is left to
//!   the height given.
//! No thud apart where the plank lands was found: from 60 to 200 Hz the
//! level moves as it does without the plank.

use crate::fft;
use crate::model::Dice;

/// Third octaves from 44.7 Hz to 18.2 kHz.
pub fn edges() -> Vec<f64> {
    (0..=26).map(|k| 44.7 * 2f64.powf(k as f64 / 3.0)).collect()
}

/// What lies between the engine's harmonics in a stretch of a recording
/// (seconds), by third octave: each band's floor and its whole power;
/// then the whole of all and the middle rpm. Windows of 8192 samples; in
/// each, the bins at least 0.3 of the harmonics' spacing from the
/// nearest harmonic are kept (two turns of the crank as one period, the
/// rpm from the recording's cycles: rows of mark, time, rpm), and a
/// band's floor is their mean power times the band's bins (not a number
/// where a band has no such bin).
pub fn floor(x: &[f32], rate: f64, rows: &[Vec<f64>], from: f64, to: f64) -> (Vec<(f64, f64)>, f64, f64) {
    const N: usize = 8192;
    const HOP: usize = 2048;
    let bin = rate / N as f64;
    let edges = edges();
    let (a, z) = (((from * rate) as usize).min(x.len()), ((to * rate) as usize).min(x.len()));
    let spectra = fft::spectra(&x[a..z], N, HOP, N);
    // a band's kept power, how many bins that is, its whole power
    let mut bands = vec![(0.0, 0usize, 0.0); edges.len() - 1];
    let (mut whole, mut revs) = (0.0, Vec::new());
    for (f, row) in spectra.iter().enumerate() {
        let at = (a + f * HOP) as f64;
        let near = rows.partition_point(|r| r[0] < at).min(rows.len() - 1);
        let f0 = rows[near][2] / 120.0;
        revs.push(rows[near][2]);
        whole += row.iter().map(|v| (*v as f64).powi(2)).sum::<f64>();
        for (b, e) in edges.windows(2).enumerate() {
            let (lo, hi) = ((e[0] / bin).round() as usize, ((e[1] / bin).round() as usize).min(N / 2));
            for k in lo..hi {
                let (f, p) = (k as f64 * bin, (row[k] as f64).powi(2));
                bands[b].2 += p;
                if (f / f0 - (f / f0).round()).abs() >= 0.3 {
                    bands[b].0 += p;
                    bands[b].1 += 1;
                }
            }
        }
    }
    let frames = spectra.len().max(1) as f64;
    revs.sort_by(|a, b| a.total_cmp(b));
    let out = edges
        .windows(2)
        .zip(&bands)
        .map(|(e, b)| {
            let wide = ((e[1] / bin).round() as usize).min(N / 2) - (e[0] / bin).round() as usize;
            (if b.1 == 0 { f64::NAN } else { b.0 / b.1 as f64 * wide as f64 }, b.2 / frames)
        })
        .collect();
    (out, whole / frames, revs.get(revs.len() / 2).copied().unwrap_or(f64::NAN))
}

/// How the plank's sound follows the car.
pub struct How {
    /// How deep in the ground (m) the plank is heard in full: as loud as
    /// measured. Less deep, its loudness goes by the depth's share of
    /// this, to the power of `shape`. A choice: the recording has the
    /// sound, not the depth.
    pub full: f64,
    pub shape: f64,
    /// The speed it was measured at (km/h); its loudness goes by the
    /// speed over this, to the power of `by_speed` (a choice as well).
    pub speed: f64,
    pub by_speed: f64,
    /// How fast it comes and goes with the contact (s). In the recording
    /// it is there and gone within 10 to 20 ms. A lap logged 50 times a
    /// second shows the plank in the ground one sample and 10 mm off it
    /// the next, the car hammering faster than the log can follow: let
    /// go of over 60 ms, such a stretch is as even as the recording's
    /// (its level's 5th centile 6.5 dB under its middle against 5.3;
    /// 12.4 dB under at 25 ms).
    pub attack: f64,
    pub release: f64,
    /// The flutter: how far the level swings (dB, one standard
    /// deviation) and how long a swing lasts (s: the swings are white
    /// noise smoothed over this long, so the level is unlike itself that
    /// much later, as measured: smoothed the plainer way, twice over a
    /// fixed share, it stays alike too long).
    pub flutter: (f64, f64),
    /// How much further the swings go up than down (nought: alike). In
    /// the recording the level's 95th centile lies as far over its middle
    /// as the 5th under it (5.2 and 5.3 dB); swings drawn alike each way
    /// read 4.2 over and 6.7 under when measured the same way, the
    /// engine's own level moving under them.
    pub peaks: f64,
    /// Louder or quieter than measured (dB).
    pub gain: f64,
}

/// The plank's sound, fitted to a recording.
pub struct Scrape {
    /// By channel and third octave (`edges`): the power the plank adds,
    /// as a share of the whole sound's power in the stretch without it
    /// (the engine at full throttle).
    pub adds: Vec<Vec<f64>>,
}

impl Scrape {
    /// From a recording's channels: a stretch with the plank on the
    /// ground and one without (seconds), in the same gear at the same
    /// revs. What the first has over the second between the engine's
    /// harmonics is the plank's. Under 2.5 kHz, where the engine's
    /// harmonics reach into the measure and can only add to it, both
    /// channels get the lesser of the two, smoothed over the bands;
    /// above, each its own. A band with nothing between the harmonics is
    /// given what its neighbours have.
    pub fn fit(channels: &[Vec<f32>], rate: f64, rows: &[Vec<f64>], touching: (f64, f64), clear: (f64, f64)) -> Self {
        let mut adds: Vec<Vec<f64>> = channels
            .iter()
            .map(|x| {
                let (here, _, _) = floor(x, rate, rows, touching.0, touching.1);
                let (there, whole, _) = floor(x, rate, rows, clear.0, clear.1);
                // (A band with nothing between the harmonics stays not a number until its neighbours fill it.)
                here.iter().zip(&there).map(|(h, t)| if h.0.is_finite() && t.0.is_finite() { ((h.0 - t.0) / whole).max(0.0) } else { f64::NAN }).collect()
            })
            .collect();
        let e = edges();
        for b in 0..e.len() - 1 {
            if (e[b] * e[b + 1]).sqrt() < 2500.0 {
                let least = adds.iter().map(|a| a[b]).fold(f64::INFINITY, f64::min);
                for a in adds.iter_mut() {
                    a[b] = if least.is_finite() { least } else { f64::NAN };
                }
            }
        }
        for a in adds.iter_mut() {
            let known: Vec<usize> = (0..a.len()).filter(|b| a[*b].is_finite()).collect();
            for b in 0..a.len() {
                if !a[b].is_finite() {
                    let (before, after) = (known.iter().rev().find(|k| **k < b), known.iter().find(|k| **k > b));
                    a[b] = match (before, after) {
                        (Some(p), Some(q)) => {
                            let (lo, hi) = (a[*p].max(1e-12).ln(), a[*q].max(1e-12).ln());
                            (lo + (hi - lo) * (b - p) as f64 / (q - p) as f64).exp()
                        }
                        (Some(p), None) | (None, Some(p)) => a[*p],
                        _ => 0.0,
                    };
                }
            }
        }
        // Under 2.5 kHz the measure is good to some 3 dB a band (a stretch without the plank, its first half
        // against its second, reads a floor up to 1.7 dB apart where the plank raises it by 2 to 4): a band
        // there gets the mean of its own and its two neighbours' on either side.
        let low = (0..e.len() - 1).filter(|b| (e[*b] * e[*b + 1]).sqrt() < 2500.0).count();
        for a in adds.iter_mut() {
            let was = a.clone();
            for b in 0..low {
                let (from, to) = (b.saturating_sub(2), (b + 3).min(low));
                a[b] = was[from..to].iter().sum::<f64>() / (to - from) as f64;
            }
        }
        Self { adds }
    }

    /// All the plank adds in a channel, as a share of the engine's whole.
    pub fn whole(&self, c: usize) -> f64 {
        self.adds[c.min(self.adds.len() - 1)].iter().sum()
    }

    /// The share of power in each bin of a spectrum of `n` samples: a
    /// band's power over its bins, the power for each hertz running
    /// smoothly from one band's middle to the next's, each band summing
    /// to what was measured.
    pub(crate) fn bins(&self, c: usize, n: usize, rate: f64) -> Vec<f64> {
        let (e, adds) = (edges(), &self.adds[c.min(self.adds.len() - 1)]);
        let middle: Vec<f64> = e.windows(2).map(|w| (w[0] * w[1]).sqrt().ln()).collect();
        let dense: Vec<f64> = e.windows(2).zip(adds).map(|(w, a)| (a / (w[1] - w[0])).max(1e-18).ln()).collect();
        let bin = rate / n as f64;
        let mut out = vec![0.0; n / 2];
        for (k, o) in out.iter_mut().enumerate().skip(1) {
            let f = k as f64 * bin;
            if f < e[0] || f >= e[e.len() - 1] {
                continue;
            }
            let at = middle.partition_point(|m| *m < f.ln());
            let dense = if at == 0 {
                dense[0]
            } else if at == middle.len() {
                dense[at - 1]
            } else {
                dense[at - 1] + (dense[at] - dense[at - 1]) * (f.ln() - middle[at - 1]) / (middle[at] - middle[at - 1])
            };
            *o = bin * dense.exp();
        }
        for (b, w) in e.windows(2).enumerate() {
            let (lo, hi) = ((w[0] / bin).ceil() as usize, ((w[1] / bin).ceil() as usize).min(n / 2));
            let sum: f64 = out[lo..hi].iter().sum();
            if sum > 0.0 {
                out[lo..hi].iter_mut().for_each(|o| *o *= adds[b] / sum);
            }
        }
        out
    }

    /// The plank's sound along a lap: the lowest point's height off the
    /// ground (m; in the ground under nought) and the speed (km/h) at the
    /// times `t`, each held until the next. `level` is the engine's whole
    /// power for each channel to be made (its mean square at full
    /// throttle): the plank is as loud against it as it was against the
    /// recording's engine. Each channel its own noise, the flutter and
    /// the contact common to all.
    pub fn play(&self, t: &[f64], height: &[f64], speed: &[f64], rate: f64, level: &[f64], how: &How, seed: u64) -> Vec<Vec<f32>> {
        let samples = ((t[t.len() - 1] - t[0]) * rate) as usize;
        let mut dice = Dice::new(seed);
        let (up, down) = (1.0 - (-1.0 / (how.attack * rate)).exp(), 1.0 - (-1.0 / (how.release * rate)).exp());
        // The flutter, a thousand times a second: white noise smoothed, the level's logarithm.
        const PACE: f64 = 1000.0;
        let bell: Vec<f64> = fft::hann(((how.flutter.1 * PACE) as usize).max(2)).iter().map(|v| *v as f64).collect();
        let unit = bell.iter().map(|v| v * v).sum::<f64>().sqrt();
        let white: Vec<f64> = (0..(samples as f64 / rate * PACE) as usize + bell.len() + 2).map(|_| dice.gauss().0).collect();
        let swings: Vec<f64> = (0..white.len() - bell.len()).map(|i| bell.iter().zip(&white[i..]).map(|(b, w)| b * w).sum::<f64>() / unit).collect();
        let swing = how.flutter.0 * std::f64::consts::LN_10 / 20.0;
        // A swing's size as a logarithm: further up than down, and no further than two and a half standard
        // deviations up (the rare grain beyond would stand 15 dB over the rest; the recording, limited for
        // broadcast, cannot say whether such a one exists).
        let swung = |x: f64| {
            let x = x.clamp(-3.0, 2.5);
            swing * (x + how.peaks * (x * x - 1.0))
        };
        // (The swings leave the mean power as it is: this is what they would make of it.)
        let mean = (-800..800).map(|k| (k as f64 + 0.5) / 100.0).map(|x| (2.0 * swung(x) - 0.5 * x * x).exp()).sum::<f64>() / 100.0 / (2.0 * std::f64::consts::PI).sqrt();
        let gain = 10f64.powf(how.gain / 20.0) / mean.sqrt();
        let (mut at, mut touch) = (0usize, 0.0f64);
        let mut heard = vec![0.0f32; samples];
        for (n, h) in heard.iter_mut().enumerate() {
            let now = t[0] + n as f64 / rate;
            while at + 1 < t.len() && t[at + 1] <= now {
                at += 1;
            }
            let depth = (-height[at]).max(0.0);
            let want = if depth > 0.0 { (depth / how.full).min(1.0).powf(how.shape) * (speed[at] / how.speed).max(0.0).powf(how.by_speed) } else { 0.0 };
            touch += (want - touch) * if want > touch { up } else { down };
            let (i, part) = ((n as f64 / rate * PACE) as usize, (n as f64 / rate * PACE).fract());
            let now = swings[i] + (swings[i + 1] - swings[i]) * part;
            *h = (gain * touch * swung(now).exp()) as f32;
        }
        const N: usize = 4096;
        let fft = fft::Fft::new(N);
        let window: Vec<f32> = (0..N).map(|k| (std::f64::consts::PI * (k as f64 + 0.5) / N as f64).sin() as f32).collect();
        level
            .iter()
            .enumerate()
            .map(|(c, whole)| {
                let power = self.bins(c, N, rate);
                let mut dice = Dice::new(seed ^ (c as u64 + 1).wrapping_mul(0xD6E8_FEB8_6659_FD93));
                // Frames of noise half over each other, each bin at its power with a phase of its own.
                let mut noise = vec![0.0f32; samples + 2 * N];
                let (mut re, mut im) = (vec![0.0f32; N], vec![0.0f32; N]);
                for start in (0..samples + N).step_by(N / 2) {
                    re.fill(0.0);
                    im.fill(0.0);
                    for k in 1..N / 2 {
                        let (size, phase) = ((0.5 * power[k] * whole).sqrt(), 2.0 * std::f64::consts::PI * dice.uniform());
                        (re[k], im[k]) = ((size * phase.cos()) as f32, -(size * phase.sin()) as f32);
                        (re[N - k], im[N - k]) = (re[k], -im[k]);
                    }
                    fft.forward(&mut re, &mut im);
                    for k in 0..N {
                        noise[start + k] += re[k] * window[k];
                    }
                }
                heard.iter().enumerate().map(|(n, h)| noise[N / 2 + n] * h).collect()
            })
            .collect()
    }
}
