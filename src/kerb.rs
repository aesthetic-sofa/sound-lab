//! Kerbs: what the tyres' ride over them puts into the car.
//!
//! Measured in Gasly's pole lap at Monza (`kerbs`, `added`, `near` in
//! main.rs), left channel: at 42.1 to 42.7 s (the exit of the second
//! Lesmo, 218 km/h) and 46.9 to 47.5 s (211 km/h) the band under 300 Hz
//! rises 14 dB and is nearly as loud as all else together. It is a run
//! of thumps, one for each ridge of the kerb: lines at 72 and 146 Hz at
//! 218 km/h, 70 and 141 Hz at 211 km/h, 59 and 117 Hz at 166 km/h (the
//! exit of the second chicane): a ridge every 0.83 m. Nothing of it
//! reaches above 320 Hz that the engine does not cover.
//!
//! The vehicle model's tyres meet the same thing: on a kerb (Imola, a
//! log at 1 kHz) the road under a wheel steps by 10 to 17 mm for a
//! couple of milliseconds every 0.80 m, and the tyre's loaded radius
//! moves at 2 to 5 m/s rms against 0.1 m/s on plain road, alike at all
//! frequencies from 30 to 400 Hz (a run of knocks), 20 to 35 dB over
//! the rest of the lap. So the layer is that motion itself, each wheel
//! where it carries load, heard through the car.
//!
//! Two things stand between the two. The model's tyre meets the road at
//! a point and takes a ridge as a knock of a millisecond or two, all
//! harmonics alike; a recorded strike is one or two lines (at 135 km/h
//! the line of 0.41 m of road alone, its double 18 dB under it), because
//! a tyre rolls over a ridge along its contact patch: so the motion is
//! first averaged over a patch's length of road (0.2 m fits that
//! 18 dB). And the car's own answer, the recordings' spectrum of a
//! strike with that patch taken out, is level from 60 to 300 Hz and
//! falls away under 55 Hz. Over 320 Hz a strike adds noise to what is
//! heard just before and after it: 15 to 20 dB under all of the sound
//! in each third octave to 1 kHz, less above (10 dB under in all;
//! to 320 Hz it adds 3 dB under all: 30 strikes, Gasly's lap and
//! Russell's at the Red Bull Ring, both channels).
//!
//! In the recordings the line of 0.41 m of road is most often the
//! stronger of the two on the kerb's side; the model's kerb at Imola
//! has a ridge every 0.80 m, so there the line an octave lower leads.
//! How hard the recorded strikes were is not known: the size a strike
//! of a given motion sounds at is set by hand (`How::reference`).

use crate::fft;

/// Third octaves from 40 Hz: their edges.
pub fn edges() -> Vec<f64> {
    (0..=17).map(|k| 40.0 * 2f64.powf(k as f64 / 3.0)).collect()
}

/// A stretch of a recording where the band from 40 to 320 Hz stands over
/// its usual level, clear of the engine's own orders: when (s of the
/// recording), how far over the usual (dB: the most, and the mean), how
/// loud it is against all of the sound there (dB), its strongest line
/// clear of the engine's orders (Hz) and how far that stands over what
/// is about it (dB), the car's speed (km/h), pedal and gear from the
/// timing feed, its power by third octave from 40 Hz (against all of
/// the sound; not a number where the engine's orders leave no room),
/// and the same beside it: the middle of the frames within 0.75 s
/// before and after that stand less than half as far over the usual
/// (the lap's usual where there are fewer than three).
pub struct Strike {
    pub from: f64,
    pub to: f64,
    pub most: f64,
    pub mean: f64,
    pub against: f64,
    pub line: f64,
    pub stands: f64,
    pub speed: f64,
    pub pedal: f64,
    pub gear: f64,
    pub thirds: Vec<f64>,
    pub beside: Vec<f64>,
}

/// What a recording has in its low band beyond the engine: the usual
/// level of it against all of the sound (dB, 40 to 320 Hz), the same by
/// third octave (power against all), and the stretches that stand `over`
/// dB above the usual.
pub struct Heard {
    pub usual: f64,
    pub thirds: Vec<f64>,
    pub strikes: Vec<Strike>,
}

pub const POINTS: usize = 8192;
const HOP: usize = 2048;
const TOP: f64 = 320.0;

/// A recording frame by frame (0.17 s, a quarter apart) with the
/// engine's own orders left out: every half order of its revs (its
/// cycles: rows of mark, time, rpm) and 12 Hz either side. What is left
/// is set against the frame's whole power; the middle of that over the
/// lap is the usual level. The timing feed (rows of time, rpm, pedal,
/// brake, gear, speed) gives the speed.
pub fn hear(x: &[f32], rate: f64, rows: &[Vec<f64>], feed: &[Vec<f64>], over: f64) -> Heard {
    let fft = fft::Fft::new(POINTS);
    let window = fft::hann(POINTS);
    let hz = rate / POINTS as f64;
    let edges = edges();
    let (lo, hi) = ((edges[0] / hz).ceil() as usize, ((edges[edges.len() - 1] / hz) as usize).min(POINTS / 2 - 1));
    let low = ((TOP / hz) as usize).min(hi) - lo;
    let at = |sample: f64, k: usize| -> f64 {
        let i = rows.partition_point(|r| r[0] <= sample).clamp(1, rows.len() - 1);
        let part = ((sample - rows[i - 1][0]) / (rows[i][0] - rows[i - 1][0])).clamp(0.0, 1.0);
        rows[i - 1][k] + (rows[i][k] - rows[i - 1][k]) * part
    };
    let fed = |lap: f64, k: usize| -> f64 {
        let i = feed.partition_point(|r| r[0] <= lap).clamp(1, feed.len() - 1);
        if k == 4 {
            return feed[i - 1][4];
        }
        let part = ((lap - feed[i - 1][0]) / (feed[i][0] - feed[i - 1][0])).clamp(0.0, 1.0);
        feed[i - 1][k] + (feed[i][k] - feed[i - 1][k]) * part
    };
    // What is left of a band (bins from `a` to under `b` of the frame's) made up for the bins the engine takes.
    let left = |bins: &[f64], a: usize, b: usize| -> f64 {
        let free = bins[a..b].iter().filter(|v| **v > 0.0).count();
        if free * 4 < b - a || free == 0 {
            f64::NAN
        } else {
            bins[a..b].iter().sum::<f64>() * (b - a) as f64 / free as f64
        }
    };
    // A frame: its time, lap time, the low band against the whole (dB), its power by third octave against the
    // whole, and the power by bin (nought where an engine order sits).
    let mut frames: Vec<(f64, f64, f64, Vec<f64>, Vec<f64>)> = Vec::new();
    let (mut re, mut im) = (vec![0.0f32; POINTS], vec![0.0f32; POINTS]);
    let mut start = 0;
    while start + POINTS <= x.len() {
        let middle = (start + POINTS / 2) as f64;
        let (rpm, lap) = (at(middle, 2), at(middle, 1));
        if rpm.is_finite() && lap >= feed[0][0] && lap <= feed[feed.len() - 1][0] && middle >= rows[0][0] && middle <= rows[rows.len() - 1][0] {
            for k in 0..POINTS {
                re[k] = x[start + k] * window[k];
                im[k] = 0.0;
            }
            fft.forward(&mut re, &mut im);
            let power = |b: usize| (re[b] as f64).powi(2) + (im[b] as f64).powi(2);
            let whole: f64 = (2..POINTS / 2).map(power).sum::<f64>().max(1e-30);
            let mut bins: Vec<f64> = (lo..=hi).map(power).collect();
            let mut k = 1;
            loop {
                let f = k as f64 * 0.5 * rpm / 60.0;
                if f > edges[edges.len() - 1] + 3.0 * hz {
                    break;
                }
                let b = (f / hz).round() as isize;
                for d in -2..=2 {
                    let c = b + d - lo as isize;
                    if c >= 0 && (c as usize) < bins.len() {
                        bins[c as usize] = 0.0;
                    }
                }
                k += 1;
            }
            let band = left(&bins, 0, low);
            if band.is_finite() {
                let thirds = edges.windows(2).map(|e| left(&bins, ((e[0] / hz).ceil() as usize).max(lo) - lo, (((e[1] / hz).ceil() as usize).min(hi + 1)).max(lo) - lo) / whole).collect();
                bins.truncate(low);
                frames.push((middle / rate, lap, 10.0 * (band / whole).log10(), thirds, bins));
            }
        }
        start += HOP;
    }
    let middle_of = |mut v: Vec<f64>| -> f64 {
        v.retain(|a| a.is_finite());
        v.sort_by(|a, b| a.total_cmp(b));
        if v.is_empty() { f64::NAN } else { v[v.len() / 2] }
    };
    let usual = middle_of(frames.iter().map(|f| f.2).collect());
    let thirds: Vec<f64> = (0..edges.len() - 1).map(|k| middle_of(frames.iter().map(|f| f.3[k]).collect())).collect();
    let half = 0.5 * HOP as f64 / rate;
    let mut strikes = Vec::new();
    let mut i = 0;
    while i < frames.len() {
        if frames[i].2 < usual + over {
            i += 1;
            continue;
        }
        // (A single frame under the bar between two over it does not end the stretch.)
        let mut j = i;
        while j + 1 < frames.len() && frames[j + 1].0 - frames[j].0 < 3.0 * half && (frames[j + 1].2 >= usual + over || (j + 2 < frames.len() && frames[j + 2].2 >= usual + over && frames[j + 2].0 - frames[j].0 < 5.0 * half)) {
            j += 1;
        }
        let mine = &frames[i..=j];
        let mean_of = |v: Vec<f64>| -> f64 {
            let with: Vec<f64> = v.into_iter().filter(|a| a.is_finite() && *a > 0.0).collect();
            if with.is_empty() { f64::NAN } else { with.iter().sum::<f64>() / with.len() as f64 }
        };
        let mean: Vec<f64> = (0..low).map(|b| mean_of(mine.iter().map(|f| f.4[b]).collect())).collect();
        let top = (0..low).filter(|b| mean[*b].is_finite()).max_by(|a, b| mean[*a].total_cmp(&mean[*b])).unwrap_or(0);
        let about = middle_of(mean.clone());
        let lap = mine[mine.len() / 2].1;
        let calm = |k: usize| frames[k].2 < usual + 0.5 * over;
        let mut near: Vec<usize> = Vec::new();
        let mut k = i;
        while k > 0 && frames[i].0 - frames[k - 1].0 < 0.75 {
            k -= 1;
            if calm(k) {
                near.push(k);
            }
        }
        let mut k = j;
        while k + 1 < frames.len() && frames[k + 1].0 - frames[j].0 < 0.75 {
            k += 1;
            if calm(k) {
                near.push(k);
            }
        }
        let beside: Vec<f64> = (0..edges.len() - 1).map(|b| if near.len() >= 3 { middle_of(near.iter().map(|k| frames[*k].3[b]).collect()) } else { thirds[b] }).collect();
        let loud = 10.0 * (mine.iter().map(|f| 10f64.powf(f.2 / 10.0)).sum::<f64>() / mine.len() as f64).log10();
        strikes.push(Strike {
            from: mine[0].0 - half,
            to: mine[mine.len() - 1].0 + half,
            most: mine.iter().map(|f| f.2).fold(f64::NEG_INFINITY, f64::max) - usual,
            mean: loud - usual,
            against: loud,
            line: (lo + top) as f64 * hz,
            stands: 10.0 * (mean[top] / about.max(1e-30)).log10(),
            speed: fed(lap, 5),
            pedal: fed(lap, 2),
            gear: fed(lap, 4),
            thirds: (0..edges.len() - 1).map(|k| mean_of(mine.iter().map(|f| f.3[k]).collect())).collect(),
            beside,
        });
        i = j + 1;
    }
    Heard { usual, thirds, strikes }
}

/// The length of road from one ridge of a kerb to the next but one (m):
/// the recordings' lines sit at the speed over this, and at twice that.
pub const RIDGE: f64 = 0.82;

/// How many third octaves (from 40 Hz) the knocks themselves are heard
/// in (to 320 Hz); above, a strike is heard as noise in bursts.
pub(crate) const LOW: usize = 9;

/// The sound of a kerb strike, fitted to recordings: what a strike adds
/// by third octave from 40 Hz (power against all of the sound); the
/// same to 320 Hz for each Hz with the tyres' contact patch taken out
/// (the car's own answer to a knock); and how many strikes it was taken
/// from.
pub struct Voice {
    pub thirds: Vec<f64>,
    pub body: Vec<f64>,
    pub strikes: usize,
}

/// What a contact patch of a length (m) leaves of a motion at a
/// frequency (Hz) at a speed (m/s), as power: the motion averaged over
/// the patch's length of road.
pub fn patch(length: f64, f: f64, speed: f64) -> f64 {
    let x = std::f64::consts::PI * length * f / speed.max(1.0);
    if x < 1e-6 { 1.0 } else { (x.sin() / x).powi(2) }
}

/// How the kerbs are heard.
pub struct How {
    /// Against how the recordings have them (dB).
    pub gain: f64,
    /// The rms of a side's tyres' loaded radius rate (m/s) in a strike
    /// as loud as the recordings' strikes; the sound's size goes with it.
    pub reference: f64,
    /// The other side's strikes in a channel, against its own (dB).
    pub far: f64,
    /// How long a knock's burst of noise takes to die away (s).
    pub decay: f64,
    /// The length of the tyres' contact patch (m).
    pub patch: f64,
}

impl Voice {
    /// From what recordings have (each channel of each on its own): the
    /// strikes whose strongest line takes a ridge's length of road a
    /// cycle, or half of it (within 12 %); what they add over what is
    /// beside them, averaged (nought where that is less than nothing). The car's own answer: that for each Hz, over what a
    /// contact patch of `length` leaves at the strikes' speeds (no more
    /// than 10 dB made up); from 160 Hz, where the patch leaves little
    /// to measure, as from 63 to 160 Hz.
    pub fn fit(heard: &[Heard], length: f64) -> Self {
        let edges = edges();
        let bands = edges.len() - 1;
        let (mut sum, mut count, mut strikes) = (vec![0.0; bands], vec![0usize; bands], 0);
        let mut speeds = Vec::new();
        for h in heard {
            for s in &h.strikes {
                let road = s.speed / 3.6 / s.line;
                if (road / RIDGE).ln().abs() > 0.12 && (2.0 * road / RIDGE).ln().abs() > 0.12 {
                    continue;
                }
                strikes += 1;
                speeds.push(s.speed / 3.6);
                for b in 0..bands {
                    if s.thirds[b].is_finite() && s.beside[b].is_finite() {
                        sum[b] += s.thirds[b] - s.beside[b];
                        count[b] += 1;
                    }
                }
            }
        }
        let thirds: Vec<f64> = (0..bands).map(|b| if count[b] > 0 { (sum[b] / count[b] as f64).max(0.0) } else { 0.0 }).collect();
        let mut body: Vec<f64> = (0..LOW)
            .map(|b| {
                let left = speeds.iter().map(|v| patch(length, (edges[b] * edges[b + 1]).sqrt(), *v)).sum::<f64>() / speeds.len().max(1) as f64;
                thirds[b] / (edges[b + 1] - edges[b]) / left.max(0.1)
            })
            .collect();
        let level = body[2..6].iter().sum::<f64>() / 4.0;
        for b in body.iter_mut().skip(6) {
            *b = level;
        }
        Self { thirds, body, strikes }
    }

    /// What the car makes of a knock: a filter at the log's pace (taps a
    /// second) with the car's own answer from 40 to 320 Hz, power for
    /// each Hz running smoothly from one third octave to the next
    /// (12 dB an octave off under 45 Hz, 24 over 320 Hz). `gain` is the power a band takes for each
    /// unit of the motion's mean square. It acts at once, with nothing
    /// before the knock (minimum phase).
    pub(crate) fn knock(&self, pace: f64, gain: f64) -> Vec<f64> {
        const N: usize = 2048;
        const TAPS: usize = 512;
        let edges = edges();
        let middle: Vec<f64> = (0..LOW).map(|b| (edges[b] * edges[b + 1]).sqrt().ln()).collect();
        let most = self.body.iter().copied().fold(0.0, f64::max).max(1e-30);
        let dense: Vec<f64> = self.body.iter().map(|d| d.max(1e-5 * most).ln()).collect();
        let density = |f: f64| -> f64 {
            let x = f.max(1e-3).ln();
            if x <= middle[0] {
                (dense[0] + 4.0 * (x - middle[0])).exp()
            } else if x >= middle[LOW - 1] {
                dense[LOW - 1].exp() * (edges[LOW] / f).min(1.0).powi(8)
            } else {
                let b = middle.partition_point(|m| *m <= x).clamp(1, LOW - 1);
                (dense[b - 1] + (dense[b] - dense[b - 1]) * (x - middle[b - 1]) / (middle[b] - middle[b - 1])).exp()
            }
        };
        let size: Vec<f64> = (0..=N / 2).map(|k| (density(k as f64 * pace / N as f64) * gain * 0.5 * pace).sqrt()).collect();
        let floor = 1e-4 * size.iter().copied().fold(0.0, f64::max).max(1e-30);
        let fft = fft::Fft::new(N);
        // The logarithm of the size, its cepstrum folded onto the time after the knock, and back.
        let (mut re, mut im) = (vec![0.0f32; N], vec![0.0f32; N]);
        for k in 0..=N / 2 {
            re[k] = size[k].max(floor).ln() as f32;
            re[(N - k) % N] = re[k];
        }
        fft.forward(&mut re, &mut im);
        for n in 0..N {
            re[n] = if n == 0 || n == N / 2 { re[n] } else if n < N / 2 { 2.0 * re[n] } else { 0.0 } / N as f32;
            im[n] = 0.0;
        }
        fft.forward(&mut re, &mut im);
        for k in 0..N {
            let (size, turn) = ((re[k] as f64).exp(), im[k] as f64);
            (re[k], im[k]) = ((size * turn.cos()) as f32, -(size * turn.sin()) as f32);
        }
        fft.forward(&mut re, &mut im);
        (0..TAPS).map(|n| re[n] as f64 / N as f64 * if n < 3 * TAPS / 4 { 1.0 } else { 0.5 + 0.5 * (std::f64::consts::PI * (n - 3 * TAPS / 4) as f64 / (TAPS / 4) as f64).cos() }).collect()
    }

    /// The kerbs along a lap: each wheel's loaded radius rate (m/s, nought
    /// where the tyre carries no load; front left, front right, rear
    /// left, rear right) and the car's speed (m/s), a sample every
    /// `step` s. Each wheel's motion is averaged over the time its
    /// contact patch takes to pass; each side's tyres
    /// together are then heard through the car (`knock`) in their own channel
    /// and, `far` under, in the other; above 320 Hz as noise in bursts
    /// that follow the motion's power (what is quicker than 40 ms of it).
    /// `level` is the power of all else at full throttle: a strike with
    /// the motion at `reference` is as loud against it as the recordings'
    /// strikes are against all of their sound.
    pub fn play(&self, step: f64, wheels: &[Vec<f64>; 4], speed: &[f64], rate: f64, level: f64, how: &How, seed: u64) -> Vec<Vec<f32>> {
        let pace = 1.0 / step;
        let count = wheels[0].len();
        // Each wheel over its patch: the mean of its motion (held from one sample to the next) over the time the
        // patch takes to pass, no shorter than a sample.
        let rolled: Vec<Vec<f64>> = wheels
            .iter()
            .map(|x| {
                let mut sums = vec![0.0; count + 1];
                for k in 0..count {
                    sums[k + 1] = sums[k] + x[k];
                }
                let upto = |u: f64| -> f64 {
                    let u = u.clamp(0.0, count as f64);
                    let i = (u as usize).min(count - 1);
                    sums[i] + (u - i as f64) * x[i]
                };
                (0..count)
                    .map(|k| {
                        let half = (0.5 * how.patch / speed[k].max(1.0) * pace).max(0.5);
                        (upto(k as f64 + 0.5 + half) - upto(k as f64 + 0.5 - half)) / (2.0 * half)
                    })
                    .collect()
            })
            .collect();
        let wheels = &rolled;
        let samples = (count as f64 * step * rate) as usize;
        let gain = level * 10f64.powf(how.gain / 10.0) / how.reference.powi(2);
        let far = 10f64.powf(how.far / 20.0);
        let taps = self.knock(pace, gain);
        let sides: Vec<Vec<f64>> = (0..2).map(|s| (0..count).map(|k| wheels[s][k] + wheels[s + 2][k]).collect()).collect();
        // The knocks, at the log's pace.
        let knocks: Vec<Vec<f64>> = sides.iter().map(|x| (0..count).map(|k| taps.iter().take(k + 1).enumerate().map(|(j, h)| h * x[k - j]).sum()).collect()).collect();
        // The motion's power for the bursts: what is quicker than 40 ms, squared, rising within a millisecond and
        // dying away as asked.
        let span = ((0.02 * pace) as usize).max(1);
        let (up, down) = (1.0 - (-1.0 / (0.001 * pace)).exp(), 1.0 - (-1.0 / (how.decay * pace)).exp());
        let powers: Vec<Vec<f64>> = sides
            .iter()
            .map(|x| {
                let mut run = 0.0;
                let mut sum: f64 = x[..span.min(count)].iter().sum();
                (0..count)
                    .map(|k| {
                        if k + span < count {
                            sum += x[k + span];
                        }
                        if k > span {
                            sum -= x[k - span - 1];
                        }
                        let here = (k + span).min(count - 1) - k.saturating_sub(span) + 1;
                        let quick = (x[k] - sum / here as f64).powi(2);
                        run += (quick - run) * if quick > run { up } else { down };
                        run
                    })
                    .collect()
            })
            .collect();
        let edges = edges();
        let bursts: f64 = self.thirds[LOW..].iter().sum();
        const N: usize = 4096;
        let fft = fft::Fft::new(N);
        let window: Vec<f32> = (0..N).map(|k| (std::f64::consts::PI * (k as f64 + 0.5) / N as f64).sin() as f32).collect();
        (0..2)
            .map(|c| {
                // Noise with the strike's spectrum over 320 Hz: frames half over each other, each bin with a phase
                // of its own; its mean square made one.
                let mut dice = crate::model::Dice::new(seed ^ (c as u64 + 1).wrapping_mul(0xD6E8_FEB8_6659_FD93));
                let mut noise = vec![0.0f32; samples + 2 * N];
                let (mut re, mut im) = (vec![0.0f32; N], vec![0.0f32; N]);
                let sizes: Vec<f64> = (0..N / 2)
                    .map(|k| {
                        let f = k as f64 * rate / N as f64;
                        let b = edges.partition_point(|e| *e <= f);
                        if b <= LOW || b >= edges.len() { 0.0 } else { (self.thirds[b - 1] / (edges[b] - edges[b - 1])).sqrt() }
                    })
                    .collect();
                for start in (0..samples + N).step_by(N / 2) {
                    re.fill(0.0);
                    im.fill(0.0);
                    for k in 1..N / 2 {
                        let phase = 2.0 * std::f64::consts::PI * dice.uniform();
                        (re[k], im[k]) = ((sizes[k] * phase.cos()) as f32, -(sizes[k] * phase.sin()) as f32);
                        (re[N - k], im[N - k]) = (re[k], -im[k]);
                    }
                    fft.forward(&mut re, &mut im);
                    for k in 0..N {
                        noise[start + k] += re[k] * window[k];
                    }
                }
                let unit = (noise[N / 2..N / 2 + samples].iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / samples.max(1) as f64).sqrt().max(1e-30);
                (0..samples)
                    .map(|n| {
                        let u = n as f64 / rate * pace;
                        let (i, part) = (u as usize, u.fract());
                        // The knocks between the log's samples: a windowed sinc over eight samples either side.
                        let mut knock = 0.0;
                        for j in i.saturating_sub(7)..(i + 9).min(count) {
                            let d = u - j as f64;
                            let sinc = if d.abs() < 1e-9 { 1.0 } else { (std::f64::consts::PI * d).sin() / (std::f64::consts::PI * d) };
                            knock += (knocks[c][j] + far * knocks[1 - c][j]) * sinc * (0.5 + 0.5 * (std::f64::consts::PI * d / 8.0).cos());
                        }
                        let at = |s: usize| { let a = powers[s][i.min(count - 1)]; a + (powers[s][(i + 1).min(count - 1)] - a) * part };
                        let burst = ((at(c) + far * far * at(1 - c)) * gain * bursts).sqrt() * noise[N / 2 + n] as f64 / unit;
                        (knock + burst) as f32
                    })
                    .collect()
            })
            .collect()
    }
}
