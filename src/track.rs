//! The engine's speed from a recording: the rpm whose comb of half
//! orders the spectrum best shows, held near the timing feed's few
//! samples a second. (An onboard recording of these engines is a comb
//! at the cycle's frequency, a line every half order of the crank, the
//! firing frequency no stronger than its neighbours.)

use crate::{fft, tele};

/// The rpm tracked, 200 times a second.
pub const HOP: usize = 240;
const WINDOW: usize = 4096;

/// Candidate speeds: from `LOW` rpm in steps of `STEP` (a ratio's log).
const LOW: f64 = 2500.0;
const HIGH: f64 = 14500.0;
const STEP: f64 = 0.001;

/// What 5 % away from the feed's rpm costs, in salience (a clear comb
/// stands 1.5 to 2.5 over what lies between its teeth).
const PRIOR: f32 = 0.3;

/// The cycle's harmonics listened for: orders 1 to 8 of the crank.
const HARMONICS: std::ops::RangeInclusive<usize> = 2..=16;

pub struct Track {
    /// Per frame (`HOP` samples): the rpm, how far its comb stands over
    /// what lies between the teeth (0: not at all), and the feed's rpm,
    /// throttle and brake (none outside the feed).
    pub rpm: Vec<f64>,
    pub salience: Vec<f32>,
    pub feed: Vec<Option<(f64, f64, f64)>>,
}

/// A frame with its spectrum's slow shape divided out.
fn flatten(frame: &mut [f32], bins: usize) {
    let n = frame.len();
    let mut sum = vec![0.0f32; n + 1];
    for k in 0..n {
        sum[k + 1] = sum[k] + frame[k];
    }
    for k in 0..n {
        let (a, b) = (k.saturating_sub(bins), (k + bins + 1).min(n));
        let mean = (sum[b] - sum[a]) / (b - a) as f32 + 1e-9;
        frame[k] = (frame[k] / mean).min(8.0);
    }
}

pub fn track(x: &[f32], rate: f64, feed: &tele::Tele, offset: f64) -> Track {
    follow(x, rate, Some(feed), offset, WINDOW, HOP, (LOW, HIGH))
}

/// The same with a window of `window` samples every `hop` (at low revs
/// the comb's teeth are 30 Hz apart and less: the usual window, 85 ms,
/// does not part them), and with no feed at all: the comb alone says
/// the speed, between the revs of `within` (a comb at a speed is also
/// one, fainter, at that speed's simple fractions and multiples: what
/// else is known of the recording has to say which).
/// (`Track::rpm_at` is for a hop of `HOP`.)
pub fn follow(x: &[f32], rate: f64, feed: Option<&tele::Tele>, offset: f64, window: usize, hop: usize, within: (f64, f64)) -> Track {
    let none = tele::Tele { t: Vec::new(), rpm: Vec::new(), throttle: Vec::new(), brake: Vec::new() };
    let (feed, alone) = (feed.unwrap_or(&none), feed.is_none());
    let n = 2 * window;
    let mut frames = fft::spectra(x, window, hop, n);
    let bin = rate / n as f64;
    for f in frames.iter_mut() {
        flatten(f, (400.0 / bin) as usize);
    }
    let count = ((HIGH / LOW).ln() / STEP) as usize;
    let rpm_of = |i: usize| LOW * (STEP * i as f64).exp();
    // The salience of each candidate in each frame; far under where the
    // feed says the engine is not.
    let mut scores = vec![vec![0.0f32; count]; frames.len()];
    let mut feeds = Vec::with_capacity(frames.len());
    for (k, frame) in frames.iter().enumerate() {
        let t = (k * hop) as f64 / rate - offset;
        let near = if alone { None } else { feed.range(t, 0.35) };
        let told = tele::at(&feed.t, &feed.rpm, t);
        feeds.push(tele::at(&feed.t, &feed.rpm, t).map(|r| {
            (r, tele::at(&feed.t, &feed.throttle, t).unwrap_or(0.0), tele::at(&feed.t, &feed.brake, t).unwrap_or(0.0))
        }));
        let read = |at: f64| {
            let b = at as usize;
            if b + 1 < frame.len() {
                let f = (at - b as f64) as f32;
                frame[b] * (1.0 - f) + frame[b + 1] * f
            } else {
                0.0
            }
        };
        for (i, s) in scores[k].iter_mut().enumerate() {
            let cycle = rpm_of(i) / 120.0 / bin;
            let mut sum = 0.0f32;
            for h in HARMONICS {
                sum += read(h as f64 * cycle) - read((h as f64 + 0.5) * cycle);
            }
            *s = sum / HARMONICS.count() as f32;
            if rpm_of(i) < within.0 || rpm_of(i) > within.1 {
                *s -= 100.0;
            }
            if let Some((lo, hi)) = near {
                if rpm_of(i) < 0.93 * lo || rpm_of(i) > 1.07 * hi {
                    *s -= 100.0;
                }
            }
            // Where the comb is faint (off the throttle) the feed
            // decides: a little against straying from it.
            if let Some(told) = told {
                *s -= PRIOR * ((rpm_of(i) / told).ln().abs() / 0.05) as f32;
            }
        }
    }
    // The best path: a change of speed costs by its size, a leap no more
    // than `LEAP`.
    const SLOPE: f32 = 0.02;
    const LEAP: f32 = 1.0;
    let mut back = vec![vec![0u16; count]; frames.len()];
    let mut best = scores[0].clone();
    for k in 1..frames.len() {
        // The best of the frame before, for each candidate here, by the
        // two sweeps of a distance transform.
        let mut from: Vec<(f32, u16)> = best.iter().enumerate().map(|(i, v)| (*v, i as u16)).collect();
        for i in 1..count {
            if from[i - 1].0 - SLOPE > from[i].0 {
                from[i] = (from[i - 1].0 - SLOPE, from[i - 1].1);
            }
        }
        for i in (0..count - 1).rev() {
            if from[i + 1].0 - SLOPE > from[i].0 {
                from[i] = (from[i + 1].0 - SLOPE, from[i + 1].1);
            }
        }
        let top = (0..count).max_by(|a, b| best[*a].total_cmp(&best[*b])).unwrap_or(0);
        for i in 0..count {
            let (v, j) = if best[top] - LEAP > from[i].0 { (best[top] - LEAP, top as u16) } else { from[i] };
            back[k][i] = j;
            best[i] = v + scores[k][i];
        }
    }
    let mut at = (0..count).max_by(|a, b| best[*a].total_cmp(&best[*b])).unwrap_or(0);
    let mut path = vec![0usize; frames.len()];
    for k in (0..frames.len()).rev() {
        path[k] = at;
        at = back[k][at] as usize;
    }
    Track {
        rpm: path.iter().map(|i| rpm_of(*i)).collect(),
        salience: path.iter().enumerate().map(|(k, i)| scores[k][*i].max(-1.0)).collect(),
        feed: feeds,
    }
}

impl Track {
    /// The rpm at a sample, on the line (of its logarithm: a speed is a
    /// ratio) through the frames either side.
    pub fn rpm_at(&self, sample: usize) -> f64 {
        let f = sample as f64 / HOP as f64;
        let last = self.rpm.len() - 1;
        let (a, b) = ((f as usize).min(last), (f as usize + 1).min(last));
        (self.rpm[a].ln() * (1.0 - f.fract()) + self.rpm[b].ln() * f.fract()).exp()
    }
}
