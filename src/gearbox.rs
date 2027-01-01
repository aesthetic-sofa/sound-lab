//! The transmission: the whine of the final drive's teeth.
//!
//! Measured in the right channel (the microphone by the exhaust) of
//! Russell's pole lap at Melbourne (`tones`, `orders`, `whine`, `near`
//! in main.rs):
//! - one line that turns with the wheels, 7.07 to 7.12 Hz for each km/h
//!   (2124 Hz at 300 km/h), whatever the gear: orders 7.24, 8.45, 9.56,
//!   11.00 and 12.33 of the engine in fourth to eighth. That is 56 teeth
//!   a turn of the wheels on a tyre rolling 2.19 m a turn; and 56 teeth
//!   on the vehicle model's own gears give orders 7.26, 8.47, 9.58,
//!   11.01 and 12.34;
//! - pure and steady: at a steady 327 km/h it is as narrow as 0.7 s of
//!   sound can tell (under 3 Hz), nothing stands beside it at the turns
//!   of the wheels, its second harmonic is 32 dB and its third 26 dB
//!   under it, and its level stays within a couple of dB;
//! - under full drive, against all else in that channel: about -11 dB
//!   up to 260 km/h, 0 at 280, +5 at 320 (at its loudest it is most of
//!   what that microphone hears);
//! - as it sweeps it dips by 15 to 20 dB at fixed frequencies (about
//!   1720, 2000 and 2230 Hz, the same in seventh and eighth gear, rising
//!   and falling): more than one way to that microphone;
//! - it goes with the torque the gears pass on, whichever way (against
//!   full drive at the same frequency): no less at part throttle over
//!   half the pedal, 2 dB less under half; 12 dB or more down in a lift
//!   with no brake (the gears passing next to nothing), within a tenth
//!   of a second or two; and back as loud as under full drive under
//!   braking above 240 km/h (the motor charging through the gears), 6 dB
//!   less under braking below that. All else in that channel is as loud
//!   off the throttle as on it;
//! - no line of a gear pair's own stands out in any gear.
//! The left channel (by the driver) has the line 29 dB lower against
//! its own engine sound (-25 dB in eighth gear, the one gear where it
//! stands clear of the engine's own orders there).

use crate::fft;

/// A stretch of a recording in one gear: where (s of the recording), its
/// revs, speed, pedal and brake from the timing feed, how much speed the car
/// gathers in 0.6 s about it (km/h), and the line: its frequency, its
/// power against all else in the stretch (dB), its second and third
/// harmonic against it (dB), and how loud all else is (dB, mean square).
pub struct Frame {
    pub gear: usize,
    pub at: f64,
    pub rpm: f64,
    pub speed: f64,
    pub pedal: f64,
    pub brake: f64,
    pub gathers: f64,
    pub hz: f64,
    pub line: f64,
    pub second: f64,
    pub third: f64,
    pub rest: f64,
}

/// What a recording has of the line: its frames, and gear by gear the
/// speed for each rpm (the feed's), the line's order of the engine and
/// how far it stands over what is about it in the gear's mean spectrum
/// (dB), and how many frames the gear has.
pub struct Heard {
    pub frames: Vec<Frame>,
    pub ratio: Vec<f64>,
    pub order: Vec<f64>,
    pub stands: Vec<f64>,
    pub count: Vec<usize>,
}

fn middle(v: &mut [f64]) -> f64 {
    v.sort_by(|a, b| a.total_cmp(b));
    if v.is_empty() {
        f64::NAN
    } else {
        v[v.len() / 2]
    }
}

/// The line that turns with the wheels, along a recording. In a gear the
/// wheels turn with the crank, so the line is an order of the engine:
/// the timing feed (rows of time, rpm, pedal, brake, gear, speed) gives
/// each gear's speed for each rpm and so, with `guess` (Hz for each
/// km/h), the order to look near; the recording, read at equal steps of
/// crank angle `cycles` cycles at a time (its cycles: rows of mark,
/// time, rpm, ..., pedal), gives the order itself: the strongest line
/// within 3 % of it. A stretch counts if its revs are steady and its
/// speed for each rpm is within 4 % of a gear's.
pub fn hear(x: &[f32], rate: f64, rows: &[Vec<f64>], feed: &[Vec<f64>], guess: f64, cycles: usize) -> Heard {
    const PER: usize = 512;
    let n = PER * cycles;
    let mut each: Vec<Vec<f64>> = vec![Vec::new(); 10];
    for i in 1..feed.len().saturating_sub(1) {
        let g = feed[i][4];
        if (1.0..=8.0).contains(&g) && feed[i - 1][4] == g && feed[i + 1][4] == g && feed[i][1] > 4000.0 && feed[i][5] > 40.0 {
            each[g as usize].push(feed[i][5] / feed[i][1]);
        }
    }
    let ratio: Vec<f64> = each.iter_mut().map(|v| if v.len() >= 3 { middle(v) } else { f64::NAN }).collect();
    let speed_at = |lap: f64| -> f64 {
        let i = feed.partition_point(|r| r[0] <= lap).clamp(1, feed.len() - 1);
        let part = ((lap - feed[i - 1][0]) / (feed[i][0] - feed[i - 1][0])).clamp(0.0, 1.0);
        feed[i - 1][5] + (feed[i][5] - feed[i - 1][5]) * part
    };
    let fft = fft::Fft::new(n);
    let window = fft::hann(n);
    // A stretch: its gear, time, rpm, speed, pedal and brake, speed gathered, its spectrum's power by bin.
    let mut found: Vec<(usize, f64, f64, f64, (f64, f64), f64, Vec<f64>)> = Vec::new();
    let (mut re, mut im) = (vec![0.0f32; n], vec![0.0f32; n]);
    let mut j = 1;
    while j + cycles + 1 < rows.len() {
        let steady = (j..j + cycles).all(|k| rows[k][2].is_finite() && (rows[k][2] / rows[k - 1][2]).ln().abs() < 0.03) && rows[j][0] > 2.0 && rows[j + cycles][0] + 2.0 < x.len() as f64;
        let lap = 0.5 * (rows[j][1] + rows[j + cycles][1]);
        let speed = speed_at(lap);
        let rpm = (j..j + cycles).map(|k| rows[k][2]).sum::<f64>() / cycles as f64;
        let off = |g: usize| (speed / rpm / ratio[g]).ln().abs();
        let gear = (1..=8).filter(|g| ratio[*g].is_finite()).min_by(|a, b| off(*a).total_cmp(&off(*b))).filter(|g| off(*g) < 0.04);
        if let (true, Some(gear)) = (steady && lap >= feed[0][0] && lap <= feed[feed.len() - 1][0], gear) {
            for c in 0..cycles {
                let (a, b) = (rows[j + c][0], rows[j + c + 1][0]);
                for q in 0..PER {
                    let at = a + (b - a) * q as f64 / PER as f64;
                    let (i, f) = (at.floor() as usize, (at - at.floor()) as f32);
                    let (y0, y1, y2, y3) = (x[i - 1], x[i], x[i + 1], x[i + 2]);
                    re[c * PER + q] = (y1 + 0.5 * f * (y2 - y0 + f * (2.0 * y0 - 5.0 * y1 + 4.0 * y2 - y3 + f * (3.0 * (y1 - y2) + y3 - y0)))) * window[c * PER + q];
                    im[c * PER + q] = 0.0;
                }
            }
            fft.forward(&mut re, &mut im);
            found.push((gear, rows[j][0] / rate, rpm, speed, (rows[j + cycles / 2][6], rows[j + cycles / 2].get(7).copied().unwrap_or(0.0)), speed_at(lap + 0.3) - speed_at(lap - 0.3), (0..n / 2).map(|b| (re[b] as f64).powi(2) + (im[b] as f64).powi(2)).collect()));
            j += (cycles / 2).max(1);
        } else {
            j += 1;
        }
    }
    // Each gear's order: the strongest line of its stretches' mean spectrum within 3 % of the feed's.
    let per = 2.0 * cycles as f64;
    let (mut order, mut stands, mut count) = (vec![f64::NAN; 10], vec![f64::NAN; 10], vec![0usize; 10]);
    for g in 1..=8 {
        let mine: Vec<&Vec<f64>> = found.iter().filter(|f| f.0 == g).map(|f| &f.6).collect();
        count[g] = mine.len();
        if mine.len() < 6 {
            continue;
        }
        let mean: Vec<f64> = (0..n / 2).map(|b| mine.iter().map(|p| p[b] / p[cycles..].iter().sum::<f64>()).sum::<f64>() / mine.len() as f64).collect();
        let near = guess * 60.0 * ratio[g];
        let (lo, hi) = ((near * 0.97 * per) as usize, (near * 1.03 * per).ceil() as usize);
        let best = (lo..=hi).max_by(|a, b| mean[*a].total_cmp(&mean[*b])).unwrap_or(lo);
        let (a, b, c) = (mean[best - 1], mean[best], mean[best + 1]);
        order[g] = (best as f64 + (c - a) / (a + b + c)) / per;
        let wide = 3 * cycles;
        let mut about: Vec<f64> = (best.saturating_sub(wide)..best + wide).filter(|k| k.abs_diff(best) > 3).map(|k| mean[k]).collect();
        stands[g] = 10.0 * (b / middle(&mut about)).log10();
    }
    let db = |v: f64| 10.0 * v.max(1e-12).log10();
    let frames = found
        .iter()
        .filter(|f| order[f.0].is_finite())
        .map(|f| {
            let band = |o: f64| -> f64 {
                let b = (o * per).round() as usize;
                if b + 2 >= n / 2 {
                    0.0
                } else {
                    f.6[b - 2..=b + 2].iter().sum()
                }
            };
            let o = order[f.0];
            let (one, two, three, whole) = (band(o), band(2.0 * o), band(3.0 * o), f.6[cycles..].iter().sum::<f64>());
            Frame { gear: f.0, at: f.1, rpm: f.2, speed: f.3, pedal: f.4.0, brake: f.4.1, gathers: f.5, hz: o * f.2 / 60.0, line: db(one / (whole - one - two - three).max(1e-30)), second: db(two / one), third: db(three / one), rest: db((whole - one - two - three) / (0.375 * (n as f64).powi(2) / 2.0)) }
        })
        .collect();
    Heard { frames, ratio, order, stands, count }
}

/// How the whine follows the car.
pub struct How {
    /// Against how it was heard (dB): the microphone it was measured at
    /// sits by the gearbox, the driver some 2 m further.
    pub gain: f64,
    /// Its size goes by the drive's share of full drive to this power
    /// (0.5: its power with the torque, about what the recording's part
    /// throttle, lifts and braking make of it).
    pub by_load: f64,
    /// How much of it there is when the wheels drive the engine, against
    /// the same torque the other way (1: as much, as measured under
    /// braking above 240 km/h).
    pub coast: f64,
    /// How fast it follows the drive (s).
    pub follows: f64,
    /// How much of the dips along its sweep is kept (1 as measured at
    /// that microphone, 0 none: the level then runs smoothly with the
    /// frequency).
    pub dips: f64,
}

/// The whine, fitted to a recording.
pub struct Whine {
    /// Its frequency for each km/h of the timing feed's speed.
    pub turns: f64,
    /// Under full drive, by its frequency (Hz, rising): its power against
    /// all else in the channel it was heard in (dB), and the same run
    /// smoothly (no dips).
    pub response: Vec<(f64, f64, f64)>,
    /// Its second and third harmonic against it (dB).
    pub second: f64,
    pub third: f64,
}

impl Whine {
    /// From what a recording has of the line: the stretches at full
    /// throttle where the car gathers speed, in the gears where the line
    /// stands 10 dB or more over what is about it. Its level by its
    /// frequency in steps of 20 Hz (the middle of each step's stretches;
    /// a step with fewer than three is left to its neighbours), and the
    /// same run smoothly (the mean power within 140 Hz); its frequency
    /// for each km/h from those gears' orders; its harmonics where it is
    /// loudest (over 0 dB against the rest).
    pub fn fit(heard: &Heard) -> Self {
        const STEP: f64 = 20.0;
        const SMOOTH: f64 = 140.0;
        let clear: Vec<usize> = (1..=8).filter(|g| heard.stands[*g] >= 10.0).collect();
        let mut turns: Vec<f64> = clear.iter().map(|g| heard.order[*g] / (60.0 * heard.ratio[*g])).collect();
        let full: Vec<&Frame> = heard.frames.iter().filter(|f| clear.contains(&f.gear) && f.pedal >= 95.0 && f.gathers >= 1.0).collect();
        let (lo, hi) = (full.iter().map(|f| f.hz).fold(f64::INFINITY, f64::min), full.iter().map(|f| f.hz).fold(0.0, f64::max));
        let steps = if full.is_empty() { 0 } else { ((hi - lo) / STEP).ceil().max(1.0) as usize };
        let mut each: Vec<Vec<f64>> = vec![Vec::new(); steps];
        for f in &full {
            each[(((f.hz - lo) / STEP) as usize).min(steps - 1)].push(f.line);
        }
        let known: Vec<(f64, f64)> = each.iter_mut().enumerate().filter(|(_, v)| v.len() >= 3).map(|(k, v)| (lo + (k as f64 + 0.5) * STEP, middle(v))).collect();
        let response = known
            .iter()
            .map(|k| {
                let near: Vec<f64> = known.iter().filter(|o| (o.0 - k.0).abs() <= SMOOTH).map(|o| 10f64.powf(o.1 / 10.0)).collect();
                (k.0, k.1, 10.0 * (near.iter().sum::<f64>() / near.len() as f64).log10())
            })
            .collect();
        let loud: Vec<&Frame> = full.iter().copied().filter(|f| f.line >= 0.0).collect();
        Self {
            turns: middle(&mut turns),
            response,
            second: middle(&mut loud.iter().map(|f| f.second).collect::<Vec<_>>()),
            third: middle(&mut loud.iter().map(|f| f.third).collect::<Vec<_>>()),
        }
    }

    /// Its level under full drive at a frequency (dB against the rest of
    /// the channel it was heard in): as measured, with `dips` of its
    /// dips kept. Beyond the frequencies it was heard at, as at the
    /// nearest of them.
    pub fn level(&self, hz: f64, dips: f64) -> f64 {
        let r = &self.response;
        if r.is_empty() {
            return -200.0;
        }
        let at = r.partition_point(|p| p.0 < hz);
        let (as_heard, smooth) = if at == 0 {
            (r[0].1, r[0].2)
        } else if at == r.len() {
            (r[at - 1].1, r[at - 1].2)
        } else {
            let part = (hz - r[at - 1].0) / (r[at].0 - r[at - 1].0);
            (r[at - 1].1 + (r[at].1 - r[at - 1].1) * part, r[at - 1].2 + (r[at].2 - r[at - 1].2) * part)
        };
        smooth + dips * (as_heard - smooth)
    }

    /// The whine along a lap: the line's frequency (Hz: the final drive's
    /// turns times its teeth) and the drive's share of full drive (under
    /// nought when the wheels drive the engine) at the times `t`, each
    /// running straight to the next. `level` is the power of all else
    /// at full throttle (its mean square): the whine is set against it
    /// as it was against all else in its recording, `gain` apart.
    pub fn play(&self, t: &[f64], hz: &[f64], drive: &[f64], rate: f64, level: f64, how: &How) -> Vec<f32> {
        let samples = ((t[t.len() - 1] - t[0]) * rate) as usize;
        let follow = 1.0 - (-1.0 / (how.follows * rate)).exp();
        let gain = level.sqrt() * 10f64.powf(how.gain / 20.0);
        let harmonic = |db: f64| if db.is_finite() { 10f64.powf(db / 20.0) } else { 0.0 };
        let (second, third) = (harmonic(self.second), harmonic(self.third));
        let (mut at, mut angle, mut load) = (0usize, 0.0f64, 0.0f64);
        (0..samples)
            .map(|n| {
                let now = t[0] + n as f64 / rate;
                while at + 2 < t.len() && t[at + 1] <= now {
                    at += 1;
                }
                let part = ((now - t[at]) / (t[at + 1] - t[at])).clamp(0.0, 1.0);
                let f = (hz[at] + (hz[at + 1] - hz[at]) * part).max(0.0);
                let share = drive[at] + (drive[at + 1] - drive[at]) * part;
                let want = if share >= 0.0 { share.powf(how.by_load) } else { how.coast * (-share).powf(how.by_load) };
                load += (want - load) * follow;
                angle += f / rate;
                angle -= angle.floor();
                let turn = 2.0 * std::f64::consts::PI * angle;
                // (A sine's mean square is half its size squared. Harmonics over 0.45 of the rate are left out.)
                let size = gain * load * 10f64.powf(self.level(f, how.dips) / 20.0) * std::f64::consts::SQRT_2;
                let mut v = turn.sin();
                if 2.0 * f < 0.45 * rate {
                    v += second * (2.0 * turn).sin();
                }
                if 3.0 * f < 0.45 * rate {
                    v += third * (3.0 * turn).sin();
                }
                (size * v) as f32
            })
            .collect()
    }
}
