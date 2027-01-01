//! Wind: the noise that goes with the car's speed through the air, not
//! with the engine's revs.

use crate::fft;

/// Third octaves from 40 Hz to 16 kHz: their edges.
pub fn edges() -> Vec<f64> {
    (0..=26).map(|k| 40.0 * 2f64.powf(k as f64 / 3.0)).collect()
}

/// A frame of a recording (0.17 s) with the engine's half orders left
/// out: when (s of the lap), the car's speed (km/h), the engine's revs,
/// the pedal (0 to 100), the brake, and what is left between the orders
/// by third octave from 40 Hz (power against the frame's whole).
pub struct Frame {
    pub at: f64,
    pub speed: f64,
    pub rpm: f64,
    pub pedal: f64,
    pub brake: f64,
    pub thirds: Vec<f64>,
}

pub const POINTS: usize = 8192;

/// A recording's frames, a quarter of a frame apart (its cycles: rows
/// of mark, time, rpm; the timing feed: rows of time, rpm, pedal, brake,
/// gear, speed).
pub fn hear(x: &[f32], rate: f64, rows: &[Vec<f64>], feed: &[Vec<f64>]) -> Vec<Frame> {
    let fft = fft::Fft::new(POINTS);
    let window = fft::hann(POINTS);
    let hz = rate / POINTS as f64;
    let edges = edges();
    let top = ((edges[edges.len() - 1] / hz) as usize).min(POINTS / 2 - 1);
    let at = |sample: f64, k: usize| -> f64 {
        let i = rows.partition_point(|r| r[0] <= sample).clamp(1, rows.len() - 1);
        let part = ((sample - rows[i - 1][0]) / (rows[i][0] - rows[i - 1][0])).clamp(0.0, 1.0);
        rows[i - 1][k] + (rows[i][k] - rows[i - 1][k]) * part
    };
    let fed = |lap: f64, k: usize| -> f64 {
        let i = feed.partition_point(|r| r[0] <= lap).clamp(1, feed.len() - 1);
        let part = ((lap - feed[i - 1][0]) / (feed[i][0] - feed[i - 1][0])).clamp(0.0, 1.0);
        feed[i - 1][k] + (feed[i][k] - feed[i - 1][k]) * part
    };
    let mut frames = Vec::new();
    let (mut re, mut im) = (vec![0.0f32; POINTS], vec![0.0f32; POINTS]);
    let mut start = 0;
    while start + POINTS <= x.len() {
        let middle = (start + POINTS / 2) as f64;
        start += POINTS / 4;
        if middle < rows[0][0] || middle > rows[rows.len() - 1][0] {
            continue;
        }
        let (rpm, lap) = (at(middle, 2), at(middle, 1));
        if !rpm.is_finite() || lap < feed[0][0] || lap > feed[feed.len() - 1][0] {
            continue;
        }
        let from = (middle as usize) - POINTS / 2;
        for k in 0..POINTS {
            re[k] = x[from + k] * window[k];
            im[k] = 0.0;
        }
        fft.forward(&mut re, &mut im);
        let mut bins: Vec<f64> = (0..=top).map(|b| (re[b] as f64).powi(2) + (im[b] as f64).powi(2)).collect();
        let whole: f64 = bins[2..].iter().sum::<f64>().max(1e-30);
        let mut k = 1;
        loop {
            let b = (k as f64 * 0.5 * rpm / 60.0 / hz).round() as isize;
            if b - 2 > top as isize {
                break;
            }
            for d in -2..=2 {
                if b + d >= 0 && b + d <= top as isize {
                    bins[(b + d) as usize] = 0.0;
                }
            }
            k += 1;
        }
        let thirds = edges
            .windows(2)
            .map(|e| {
                let (a, b) = ((e[0] / hz).ceil() as usize, ((e[1] / hz).ceil() as usize).min(top + 1));
                let free = bins[a..b].iter().filter(|v| **v > 0.0).count();
                if free * 4 < b - a || free == 0 { f64::NAN } else { bins[a..b].iter().sum::<f64>() * (b - a) as f64 / free as f64 / whole }
            })
            .collect();
        frames.push(Frame { at: lap, speed: fed(lap, 5), rpm, pedal: fed(lap, 2), brake: fed(lap, 3), thirds });
    }
    frames
}

/// A line through frames: each band's level (dB) as a level at 250 km/h
/// and 10 800 rpm, a rise for each doubling of the speed and one for
/// each doubling of the revs; and how many frames it had.
pub fn lines(frames: &[&Frame]) -> (Vec<[f64; 3]>, usize) {
    let bands = edges().len() - 1;
    let fit = (0..bands)
        .map(|b| {
            let mut m = [[0.0f64; 4]; 3];
            for f in frames.iter().filter(|f| f.thirds[b].is_finite() && f.thirds[b] > 0.0) {
                let x = [1.0, (f.speed / 250.0).log2(), (f.rpm / 10_800.0).log2()];
                let y = 10.0 * f.thirds[b].log10();
                for i in 0..3 {
                    for j in 0..3 {
                        m[i][j] += x[i] * x[j];
                    }
                    m[i][3] += x[i] * y;
                }
            }
            for i in 0..3 {
                let p = (i..3).max_by(|a, b| m[*a][i].abs().total_cmp(&m[*b][i].abs())).unwrap_or(i);
                m.swap(i, p);
                if m[i][i].abs() < 1e-9 {
                    return [f64::NAN; 3];
                }
                for r in 0..3 {
                    if r != i {
                        let f = m[r][i] / m[i][i];
                        for c in i..4 {
                            m[r][c] -= f * m[i][c];
                        }
                    }
                }
            }
            [m[0][3] / m[0][0], m[1][3] / m[1][1], m[2][3] / m[2][2]]
        })
        .collect();
    (fit, frames.len())
}

/// The dynamic pressure (Pa) at a speed (km/h) in standard air, and at
/// 250 km/h: what the wind's level is given at.
pub fn pressure(speed: f64) -> f64 {
    0.5 * 1.225 * (speed / 3.6).powi(2)
}
pub const Q: f64 = 2954.0;

/// The wind as the recordings have it: between the engine's orders a
/// band's power is a part that stays and a part that goes with the
/// dynamic pressure to a power. That power; the wind's part at 250 km/h
/// by third octave from 40 Hz (power against all of the sound); what
/// stays (the same); and the frames it was fitted to.
pub struct Voice {
    pub power: f64,
    pub bands: Vec<f64>,
    pub rest: Vec<f64>,
    pub frames: usize,
}

/// A band of one recording as what stays and what goes with `x`, least
/// squares, neither under nought; frames more than 6 dB over a first
/// line (kerbs) left out of the second. (What stays, what goes, the
/// frames' squared error in dB, how many.)
fn part(x: &[f64], y: &[f64]) -> (f64, f64, f64, usize) {
    let line = |keep: &dyn Fn(usize) -> bool| -> (f64, f64) {
        let (mut n, mut sx, mut sy, mut sxx, mut sxy) = (0.0, 0.0, 0.0, 0.0, 0.0);
        for i in (0..x.len()).filter(|i| keep(*i)) {
            n += 1.0;
            sx += x[i];
            sy += y[i];
            sxx += x[i] * x[i];
            sxy += x[i] * y[i];
        }
        if n < 2.0 {
            return (0.0, 0.0);
        }
        let w = (n * sxy - sx * sy) / (n * sxx - sx * sx).max(1e-30);
        let e = (sy - w * sx) / n;
        if w <= 0.0 {
            (sy / n, 0.0)
        } else if e <= 0.0 {
            (0.0, sxy / sxx.max(1e-30))
        } else {
            (e, w)
        }
    };
    let first = line(&|_| true);
    let (e, w) = line(&|i| y[i] < 4.0 * (first.0 + first.1 * x[i]));
    let (mut error, mut count) = (0.0, 0);
    for i in (0..x.len()).filter(|i| y[*i] < 4.0 * (first.0 + first.1 * x[*i])) {
        error += (10.0 * (y[i] / (e + w * x[i]).max(1e-30)).log10()).powi(2);
        count += 1;
    }
    (e, w, error, count)
}

impl Voice {
    /// From recordings' frames at full throttle (pedal 95 or more, 9000
    /// rpm or more, 80 km/h or more): the power of the pressure that
    /// leaves the least error from 40 to 320 Hz, then each band's parts,
    /// the mean over the recordings by their frames.
    pub fn fit(recordings: &[Vec<Frame>]) -> Self {
        let bands = edges().len() - 1;
        let mine: Vec<Vec<&Frame>> = recordings.iter().map(|r| r.iter().filter(|f| f.pedal >= 95.0 && f.rpm >= 9000.0 && f.speed >= 80.0).collect()).collect();
        let with = |power: f64| -> (Vec<f64>, Vec<f64>, f64, usize) {
            let (mut rest, mut wind, mut weight) = (vec![0.0; bands], vec![0.0; bands], vec![0.0; bands]);
            let (mut error, mut count) = (0.0, 0);
            for frames in mine.iter().filter(|f| f.len() >= 40) {
                for b in 0..bands {
                    let known: Vec<&&Frame> = frames.iter().filter(|f| f.thirds[b].is_finite()).collect();
                    let x: Vec<f64> = known.iter().map(|f| (pressure(f.speed) / Q).powf(power)).collect();
                    let y: Vec<f64> = known.iter().map(|f| f.thirds[b]).collect();
                    let (e, w, err, n) = part(&x, &y);
                    rest[b] += n as f64 * e;
                    wind[b] += n as f64 * w;
                    weight[b] += n as f64;
                    if b < 9 {
                        error += err;
                        count += n;
                    }
                }
            }
            for b in 0..bands {
                rest[b] /= weight[b].max(1.0);
                wind[b] /= weight[b].max(1.0);
            }
            (rest, wind, error, count)
        };
        let best = (4..=16).map(|k| k as f64 / 4.0).min_by(|a, b| with(*a).2.total_cmp(&with(*b).2)).unwrap_or(2.0);
        // (From 640 Hz up what goes with the speed is not wind: the transmission's line is there.)
        let (rest, mut bands, _, _) = with(best);
        bands.iter_mut().skip(12).for_each(|b| *b = 0.0);
        Self { power: best, bands, rest, frames: mine.iter().map(Vec::len).sum() }
    }

    /// The share of power in each bin of a spectrum of `n` samples: each
    /// band's power spread evenly over its bins.
    pub fn bins(&self, n: usize, rate: f64) -> Vec<f64> {
        let e = edges();
        let bin = rate / n as f64;
        let mut out = vec![0.0; n / 2];
        for (b, w) in e.windows(2).enumerate() {
            let (lo, hi) = ((w[0] / bin).ceil() as usize, ((w[1] / bin).ceil() as usize).min(n / 2));
            for o in out[lo..hi].iter_mut() {
                *o = self.bands[b] / (hi - lo).max(1) as f64;
            }
        }
        out
    }

    /// The wind along a lap: the dynamic pressure (Pa) at the times `t`,
    /// each running straight to the next. `level` is the power of all
    /// else at full throttle: the wind is set against it as it was
    /// against all of its recordings' sound, `gain` dB apart. Steady
    /// noise, its size following the pressure within 50 ms.
    pub fn play(&self, t: &[f64], q: &[f64], rate: f64, level: f64, gain: f64, seed: u64) -> Vec<f32> {
        const N: usize = 4096;
        let samples = ((t[t.len() - 1] - t[0]) * rate) as usize;
        let power = self.bins(N, rate);
        let fft = fft::Fft::new(N);
        let window: Vec<f32> = (0..N).map(|k| (std::f64::consts::PI * (k as f64 + 0.5) / N as f64).sin() as f32).collect();
        let mut dice = crate::model::Dice::new(seed);
        let mut noise = vec![0.0f32; samples + 2 * N];
        let (mut re, mut im) = (vec![0.0f32; N], vec![0.0f32; N]);
        for start in (0..samples + N).step_by(N / 2) {
            re.fill(0.0);
            im.fill(0.0);
            for k in 1..N / 2 {
                let (size, phase) = ((0.5 * power[k]).sqrt(), 2.0 * std::f64::consts::PI * dice.uniform());
                (re[k], im[k]) = ((size * phase.cos()) as f32, -(size * phase.sin()) as f32);
                (re[N - k], im[N - k]) = (re[k], -im[k]);
            }
            fft.forward(&mut re, &mut im);
            for k in 0..N {
                noise[start + k] += re[k] * window[k];
            }
        }
        let size = (level * 10f64.powf(gain / 10.0)).sqrt();
        let follow = 1.0 - (-1.0 / (0.05 * rate)).exp();
        let (mut at, mut now_is) = (0usize, 0.0f64);
        (0..samples)
            .map(|n| {
                let now = t[0] + n as f64 / rate;
                while at + 2 < t.len() && t[at + 1] <= now {
                    at += 1;
                }
                let part = ((now - t[at]) / (t[at + 1] - t[at])).clamp(0.0, 1.0);
                let want = ((q[at] + (q[at + 1] - q[at]) * part).max(0.0) / Q).powf(0.5 * self.power);
                now_is += (want - now_is) * follow;
                (size * now_is) as f32 * noise[N / 2 + n]
            })
            .collect()
    }
}
