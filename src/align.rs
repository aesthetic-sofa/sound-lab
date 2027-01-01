//! Where in a recording the timing feed's time begins: the time at which
//! the feed's rpm, as the comb of the engine cycle's harmonics, best
//! follows the ridges of the recording's spectrum.

use crate::{fft, tele};

/// Each frame's magnitudes over its own mean, compressed: a loud frame
/// counts no more than a quiet one.
pub fn whiten(frames: &mut [Vec<f32>]) {
    for f in frames {
        let mean = f.iter().sum::<f32>() / f.len() as f32 + 1e-9;
        for v in f.iter_mut() {
            *v = (*v / mean).ln_1p();
        }
    }
}

const WINDOW: usize = 8192;
const HOP: usize = 2400;

/// A recording's spectra, for scoring offsets against.
pub struct Heard {
    frames: Vec<Vec<f32>>,
    rate: f64,
    pub length: f64,
}

/// What an offset was found to be.
pub struct Found {
    /// The recording's time (s) at the feed's t = 0.
    pub offset: f64,
    /// The score there over the scores' median, and over the best score
    /// more than a second away.
    pub over: f64,
    pub clear: f64,
}

impl Heard {
    pub fn new(x: &[f32], rate: f64) -> Self {
        let mut frames = fft::spectra(x, WINDOW, HOP, WINDOW);
        whiten(&mut frames);
        Self { frames, rate, length: x.len() as f64 / rate }
    }

    /// How the feed's rpm lies on the spectrum's ridges with the feed's
    /// t = 0 at `tau` of the recording, over the recording from `from`
    /// to `to` (s): the cycle's harmonics 3 to 14 against what lies
    /// between them. Nothing where the feed lies on less than 0.8 of
    /// the stretch, or of its own length if that is the shorter.
    fn score(&self, feed: &tele::Tele, tau: f64, from: f64, to: f64) -> f64 {
        let bin = self.rate / WINDOW as f64;
        let (mut sum, mut n, mut all) = (0.0f64, 0usize, 0usize);
        for (k, frame) in self.frames.iter().enumerate() {
            let t = (k * HOP) as f64 / self.rate;
            if t < from || t >= to {
                continue;
            }
            all += 1;
            let Some(rpm) = tele::at(&feed.t, &feed.rpm, t - tau) else {
                continue;
            };
            let f = rpm / 120.0 / bin;
            for h in 3..=14 {
                let (on, off) = ((h as f64 * f).round() as usize, ((h as f64 + 0.5) * f).round() as usize);
                if off < frame.len() {
                    sum += (frame[on] - frame[off]) as f64;
                }
            }
            n += 1;
        }
        let whole = match (feed.t.first(), feed.t.last()) {
            (Some(a), Some(b)) => (b - a) * self.rate / HOP as f64,
            _ => 0.0,
        };
        if n as f64 > 0.8 * (all as f64).min(whole) && n > 0 { sum / n as f64 } else { f64::MIN }
    }

    /// The best offset for the recording between `from` and `to`.
    pub fn offset(&self, feed: &tele::Tele, from: f64, to: f64) -> Option<Found> {
        let (first, last) = (*feed.t.first()?, *feed.t.last()?);
        let taus: Vec<f64> = (0..).map(|k| from - last + 0.05 * k as f64).take_while(|t| *t < to - first).collect();
        let scores: Vec<f64> = taus.iter().map(|t| self.score(feed, *t, from, to)).collect();
        let best = (0..scores.len()).max_by(|a, b| scores[*a].total_cmp(&scores[*b]))?;
        // Finer about the best.
        let fine: Vec<f64> = (-50..=50).map(|k| taus[best] + 0.002 * k as f64).collect();
        let fine_scores: Vec<f64> = fine.iter().map(|t| self.score(feed, *t, from, to)).collect();
        let top = (0..fine.len()).max_by(|a, b| fine_scores[*a].total_cmp(&fine_scores[*b]))?;
        let mut sorted: Vec<f64> = scores.iter().cloned().filter(|s| *s > f64::MIN).collect();
        sorted.sort_by(|a, b| a.total_cmp(b));
        let median = *sorted.get(sorted.len() / 2)?;
        let next = (0..scores.len()).filter(|k| (taus[*k] - taus[best]).abs() > 1.0).map(|k| scores[k]).fold(f64::MIN, f64::max);
        // (Scores lie about nought; how far the best stands out is told
        // in the spread of the rest.)
        let spread = (sorted[sorted.len() * 9 / 10] - median).max(1e-9);
        Some(Found { offset: fine[top], over: (fine_scores[top] - median) / spread, clear: (fine_scores[top] - next) / spread })
    }
}
