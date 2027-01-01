//! The engine's sound for a lap that was never recorded: the recorded
//! cycles played one after the other, each chosen for the rpm, the
//! throttle and the way the rpm is moving at that moment, at the speed
//! that brings the recording's rpm to the one asked for.
//!
//! A recorded cycle is followed by the one recorded after it for as long
//! as that still suits (a run: the recording itself, a little faster or
//! slower). When it no longer does, the best cycle anywhere in the
//! recording takes over, faded in over the first part of a cycle. Every
//! cycle was cut at the same place in the waveform, so the two fit.
//!
//! An upshift is not put together from cycles: where the rpm asked for
//! falls as it does in one, a recorded upshift from about the same rpm
//! is played whole, at one speed, from a few cycles before the fall to
//! where the engine has settled.

use crate::cycles::{self, Cycles};

/// A recorded upshift: the cycle the rpm's fall is centred on, and the
/// rpm (logarithm) before it and after.
#[derive(Clone, Copy, Debug)]
pub struct Shift {
    pub cycle: usize,
    pub before: f64,
    pub after: f64,
}

/// Cycles of a recorded upshift played before the fall's centre and
/// after it.
const LEAD: usize = 5;
const TAIL: usize = 12;

/// A recording cut by cycles, with what is known of each.
pub struct Bank {
    /// The recording, channel by channel: all are cut alike.
    pub x: Vec<Vec<f32>>,
    pub rate: f64,
    pub cycles: Cycles,
    /// Per cycle: when it was (s), its rpm (natural logarithm; over a
    /// few cycles, a cut being placed to no better than a few
    /// thousandths of one) and how that was moving (1/s), the throttle
    /// (0 to 1), and whether it may be played.
    pub time: Vec<f64>,
    pub rpm: Vec<f64>,
    pub slope: Vec<f64>,
    pub load: Vec<f32>,
    pub usable: Vec<bool>,
    /// Which recording each cycle is from, and what a cycle of each
    /// recording costs over the others' (a recording kept for what the
    /// better ones lack).
    pub origin: Vec<usize>,
    pub dearer: Vec<f64>,
    /// How well the cycles about each one fit their recording's shape:
    /// the middle of eleven. A kerb or a gust lasts many cycles; one
    /// cycle's fit alone says little.
    pub clean: Vec<f32>,
    /// Each cycle's shape, for how well one follows another.
    pub shape: Vec<cycles::Shape>,
    pub shifts: Vec<Shift>,
}

/// One recording, cut, with what is known of each cycle: when it was
/// (s), the throttle (0 to 1) and whether it may be played.
pub struct Source {
    pub x: Vec<Vec<f32>>,
    pub cycles: Cycles,
    pub time: Vec<f64>,
    pub load: Vec<f32>,
    pub usable: Vec<bool>,
    pub dearer: f64,
    /// Under this rpm every usable cycle counts towards the fitted
    /// engine where the clean ones are too few (0: nowhere).
    pub loose: f64,
    /// Under `loose` no gathering of the clean cycles alone.
    pub every: bool,
    /// Its loudness was evened out when it was made: its cycles say
    /// nothing of how the level goes with the revs.
    pub pressed: bool,
    /// Added after the others' sound was judged: the fitted engine's
    /// tables from the others are not moved by its own.
    pub added: bool,
}

/// Samples of silence between one recording and the next.
const GAP: usize = 48_000;

fn median(v: &[f64]) -> f64 {
    let mut s = v.to_vec();
    s.sort_by(|a, b| a.total_cmp(b));
    s[s.len() / 2]
}

impl Bank {
    /// Several recordings as one, end to end. Each was cut at the same
    /// place in its own cycles; the later ones' cuts are moved to where
    /// the first one's are, so that a cycle of one can follow a cycle
    /// of another.
    pub fn join(mut sources: Vec<Source>, rate: f64) -> Self {
        let mono = |s: &Source| -> Vec<f32> {
            (0..s.x[0].len()).map(|k| s.x.iter().map(|c| c[k]).sum::<f32>() / s.x.len() as f32).collect()
        };
        let first = cycles::shapes(&mono(&sources[0]), rate, &sources[0].cycles, &sources[0].usable);
        for (k, source) in sources.iter_mut().enumerate().skip(1) {
            let x = mono(source);
            let (shift, steps) = cycles::between(&first, &cycles::shapes(&x, rate, &source.cycles, &source.usable));
            let mean = |f: &dyn Fn(&(f64, f64, f64)) -> f64| steps.iter().map(f).sum::<f64>() / steps.len().max(1) as f64;
            eprintln!(
                "  recording {k}: cuts moved by {shift:+.3} of a cycle; its cycles then fit the first's by {:.2} over {} rpm steps from {:.0} to {:.0} rpm ({:.2} with each step's own best shift)",
                mean(&|s| s.1), steps.len(), steps.first().map_or(0.0, |s| s.0), steps.last().map_or(0.0, |s| s.0), mean(&|s| s.2)
            );
            let n = source.cycles.len();
            let lengths: Vec<f64> = (0..=n).map(|i| source.cycles.marks[i.min(n - 1) + 1] - source.cycles.marks[i.min(n - 1)]).collect();
            for (m, l) in source.cycles.marks.iter_mut().zip(&lengths) {
                *m += shift * l;
            }
        }
        let channels = sources[0].x.len();
        let mut x = vec![Vec::new(); channels];
        let mut all = Cycles { marks: Vec::new(), fit: Vec::new(), level: Vec::new() };
        let (mut time, mut load, mut usable, mut origin) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let dearer: Vec<f64> = sources.iter().map(|s| s.dearer).collect();
        for (k, s) in sources.into_iter().enumerate() {
            if k > 0 {
                // From the last cut of one recording to the first of
                // the next is no cycle.
                all.fit.push(0.0);
                all.level.push(0.0);
                time.push(f64::NAN);
                load.push(f32::NAN);
                usable.push(false);
                origin.push(k);
                x.iter_mut().for_each(|c| c.extend(std::iter::repeat(0.0).take(GAP)));
            }
            let offset = x[0].len() as f64;
            let n = s.cycles.len();
            all.marks.extend(s.cycles.marks.iter().map(|m| m + offset));
            all.fit.extend(&s.cycles.fit);
            all.level.extend(&s.cycles.level);
            // (Each recording's time is its own: a day apart, so that
            // none is taken for the lap being played.)
            time.extend(s.time.iter().map(|t| t + 86_400.0 * k as f64));
            load.extend(&s.load);
            // Not the cycles at a recording's ends: the rpm there is
            // read across the join.
            usable.extend((0..n).map(|i| s.usable[i] && i >= 4 && i + 4 < n));
            origin.extend(std::iter::repeat(k).take(n));
            for (c, from) in x.iter_mut().zip(s.x) {
                c.extend(from);
            }
        }
        let mut bank = Self::new(x, rate, all, time, load, usable);
        bank.origin = origin;
        bank.dearer = dearer;
        bank
    }

    pub fn new(x: Vec<Vec<f32>>, rate: f64, cycles: Cycles, time: Vec<f64>, load: Vec<f32>, usable: Vec<bool>) -> Self {
        let n = cycles.len();
        let raw: Vec<f64> = (0..n).map(|i| cycles.rpm(i, rate).ln()).collect();
        // The middle of five, then the mean of three.
        let mid: Vec<f64> = (0..n).map(|i| median(&raw[i.saturating_sub(2)..(i + 3).min(n)])).collect();
        let rpm: Vec<f64> = (0..n)
            .map(|i| {
                let part = &mid[i.saturating_sub(1)..(i + 2).min(n)];
                part.iter().sum::<f64>() / part.len() as f64
            })
            .collect();
        let slope: Vec<f64> = (0..n)
            .map(|i| {
                let (a, b) = (i.saturating_sub(3), (i + 3).min(n - 1));
                (rpm[b] - rpm[a]) / ((cycles.marks[b] - cycles.marks[a]) / rate).max(1e-6)
            })
            .collect();
        // Upshifts: at full throttle the rpm falls by 7 % or more
        // within a tenth of a second, and was steady before and is
        // after.
        let mut shifts: Vec<Shift> = Vec::new();
        let mut i = 14;
        while i + 14 < n {
            let steepest = (i.saturating_sub(4)..i + 5).min_by(|a, b| slope[*a].total_cmp(&slope[*b])).unwrap_or(i);
            let whole = (i - 14..i + 14).all(|k| usable[k] && load[k] >= 0.9);
            if steepest == i && slope[i] < -0.8 && whole {
                let before = median(&rpm[i - 12..i - 5]);
                let after = median(&rpm[i + 6..i + 13]);
                if after - before < -0.07 {
                    shifts.push(Shift { cycle: i, before, after });
                    i += 20;
                    continue;
                }
            }
            i += 1;
        }
        let clean: Vec<f32> = (0..n)
            .map(|i| {
                let mut near: Vec<f32> = (i.saturating_sub(5)..(i + 6).min(n)).filter(|k| usable[*k]).map(|k| cycles.fit[k]).collect();
                near.sort_by(|a, b| a.total_cmp(b));
                near.get(near.len() / 2).copied().unwrap_or(0.0).min(1.0)
            })
            .collect();
        let mono: Vec<f32> = (0..x[0].len()).map(|k| x.iter().map(|c| c[k]).sum::<f32>() / x.len() as f32).collect();
        let shape = (0..n).map(|i| cycles::shape(&mono, cycles.marks[i], cycles.marks[i + 1])).collect();
        drop(mono);
        Self { x, rate, cycles, time, rpm, slope, load, usable, origin: vec![0; n], dearer: vec![0.0], clean, shape, shifts }
    }

    /// A channel of the recording at `p` samples, on the cubic through
    /// its four neighbours.
    fn read(&self, channel: usize, p: f64) -> f32 {
        let k = p.floor();
        let f = (p - k) as f32;
        let k = k as isize;
        let x = &self.x[channel];
        let at = |d: isize| x.get((k + d).max(0) as usize).copied().unwrap_or(0.0);
        let (a, b, c, d) = (at(-1), at(0), at(1), at(2));
        b + 0.5 * f * (c - a + f * (2.0 * a - 5.0 * b + 4.0 * c - d + f * (3.0 * (b - c) + d - a)))
    }

    fn length(&self, j: usize) -> f64 {
        self.cycles.marks[j + 1] - self.cycles.marks[j]
    }

    /// The rpm (logarithm) `f` of the way through cycle `j`, on the line
    /// between the cycles' middles.
    fn rpm_in(&self, j: usize, f: f64) -> f64 {
        let last = self.rpm.len() - 1;
        if f < 0.5 {
            let a = self.rpm[j.saturating_sub(1)];
            a + (self.rpm[j] - a) * (f + 0.5)
        } else {
            let b = self.rpm[(j + 1).min(last)];
            self.rpm[j] + (b - self.rpm[j]) * (f - 0.5)
        }
    }
}

/// What is asked for in time: rpm and load (0 to 1).
pub struct Target {
    pub t: Vec<f64>,
    pub rpm: Vec<f64>,
    pub load: Vec<f64>,
}

impl Target {
    fn at(&self, t: f64) -> (f64, f64) {
        let last = self.t.len() - 1;
        let hi = self.t.partition_point(|v| *v <= t).clamp(1, last);
        let f = ((t - self.t[hi - 1]) / (self.t[hi] - self.t[hi - 1]).max(1e-9)).clamp(0.0, 1.0);
        (self.rpm[hi - 1] + (self.rpm[hi] - self.rpm[hi - 1]) * f, self.load[hi - 1] + (self.load[hi] - self.load[hi - 1]) * f)
    }

    /// Upshifts: under load the rpm falls by 5 % or more within 50 ms.
    /// When each fall is half done (s), and the rpm (logarithm) before
    /// it and after.
    fn shifts(&self) -> Vec<(f64, f64, f64)> {
        let mut out = Vec::new();
        let mut i = 0;
        while i + 1 < self.t.len() {
            let mut j = i + 1;
            let mut found = None;
            while j < self.t.len() && self.t[j] - self.t[i] <= 0.05 {
                if (self.rpm[j] / self.rpm[i]).ln() < -0.05 && self.load[i] > 0.5 {
                    found = Some(j);
                }
                j += 1;
            }
            match found {
                // (From the last sample before the fall.)
                Some(j) if (self.rpm[i + 1] / self.rpm[i]).ln() < -0.01 => {
                    out.push((0.5 * (self.t[i] + self.t[j]), self.rpm[i].ln(), self.rpm[j].ln()));
                    i = j + (0.15 / (self.t[j] - self.t[j - 1]).max(1e-3)) as usize;
                }
                _ => i += 1,
            }
        }
        out
    }
}

pub struct Options {
    /// Cycles recorded within this long of the target's own time are
    /// not played (s; 0: any): for playing a recording's own lap back
    /// from the rest of it.
    pub exclude: f64,
    /// The level off the throttle against full throttle (1: as recorded).
    pub off_gain: f32,
    /// Part of a cycle a new run is faded in over.
    pub fade: f64,
    /// The cost up to which a run goes on, and past it how much better
    /// another cycle must be to end it.
    pub stay: f64,
    pub margin: f64,
    /// Recorded upshifts are played whole (else cycle by cycle, as the
    /// rest).
    pub shifts: bool,
    /// What a cycle costs for being from another recording than the
    /// one playing.
    pub switch: f64,
    /// What a cycle costs for being unlike the one that would have
    /// followed (per unit of `cycles::unlike`), and the part of a cycle
    /// a splice to a wholly unlike one is faded over (a like one:
    /// `fade`).
    pub join: f64,
    pub across: f64,
    /// What a cycle costs for not being the engine alone (wind, kerbs,
    /// tyres: how far it is from the shape of its recording's cycles at
    /// its rpm), under load.
    pub clean: f64,
    /// Cycles at full throttle are not played where the cycles about
    /// them fit worse than this (0: all are played): the stretches over
    /// kerbs and at the top of the straights.
    pub rough: f32,
}

#[derive(Default)]
pub struct Report {
    pub cycles: usize,
    pub splices: usize,
    /// How far from its own speed each cycle was played: |ln ratio|,
    /// sorted.
    pub stretch: Vec<f64>,
    /// The lengths of the runs (cycles), sorted.
    pub runs: Vec<usize>,
    /// When each run began (s into the output) and at what load.
    pub begun: Vec<(f64, f64)>,
    /// Upshifts asked for, and recorded ones played for them.
    pub shifts: (usize, usize),
    /// Cycles played from each recording, and splices from one
    /// recording to another.
    pub origins: Vec<usize>,
    pub crossings: usize,
    /// The fit of each cycle played under more than 0.9 of the load,
    /// sorted.
    pub fits: Vec<f32>,
    /// Cycles played from each recording at full throttle, part and off.
    pub shares: Vec<[usize; 3]>,
    /// As `stretch`, of the cycles played where under 9000 rpm is asked.
    pub low: Vec<f64>,
    /// Every 240 samples: the speed the cycle playing is played at
    /// (logarithm of the ratio to its own), its recording, and which
    /// cycle of the bank it is.
    pub turned: Vec<(f64, usize, usize)>,
    /// How unlike the cycle spliced to was to the one that would have
    /// followed, splice by splice, sorted.
    pub joins: Vec<f32>,
    /// Every cycle played: when (s into the output), the recording it
    /// is from and when in that (s, the recording's own clock), and
    /// whether a splice brought it.
    pub log: Vec<(f64, usize, f64, bool)>,
    /// The rpm played, every 5 ms: the recording's own, times the speed
    /// it was played at.
    pub played: Vec<f64>,
}

/// A small generator: the same lap sounds the same each time it is made.
struct Random(u64);

impl Random {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// A place in the recording being played: a cycle, how far through it,
/// and the speed it is played at (logarithm of the ratio).
#[derive(Clone, Copy)]
struct Voice {
    j: usize,
    f: f64,
    speed: f64,
}

pub fn play(bank: &Bank, target: &Target, options: &Options) -> (Vec<Vec<f32>>, Report) {
    let rate = bank.rate;
    let n = bank.cycles.len();
    let length = ((target.t[target.t.len() - 1] - target.t[0]) * rate) as usize;
    let mut out = vec![Vec::with_capacity(length); bank.x.len()];
    let mut random = Random(0x9E37_79B9_7F4A_7C15);
    let mut used = vec![i64::MIN / 2; n];
    let allowed = |j: usize, now: f64| {
        j + 2 < n && bank.usable[j] && !(options.exclude > 0.0 && (bank.time[j] - now).abs() < options.exclude)
    };
    // (A recorded upshift is played whole, rough or not: through one no
    // cycle is like the last.)
    let rough = |j: usize| bank.load[j] > 0.9 && bank.clean[j] < options.rough;
    // (`playing`: the cycle that would follow of itself.)
    let cost = |j: usize, rpm: f64, slope: f64, load: f64, now: f64, playing: Option<usize>| -> f64 {
        let join = match playing {
            Some(p) if p != j && options.join > 0.0 => options.join * cycles::unlike(&bank.shape[p], &bank.shape[j]) as f64,
            _ => 0.0,
        };
        if !allowed(j, now) || rough(j) {
            return f64::MAX;
        }
        let fit = (bank.cycles.fit[j].min(bank.clean[j])).clamp(0.0, 1.0) as f64;
        bank.dearer[bank.origin[j]]
            + (bank.rpm[j] - rpm).abs() / 0.01
            + ((bank.slope[j] - slope).abs() / 0.5).min(4.0)
            + (bank.load[j] as f64 - load).abs() / 0.25
            + options.clean * (1.0 - fit) * load
            + join
            + if playing.is_some_and(|p| bank.origin[p] != bank.origin[j]) { options.switch } else { 0.0 }
    };
    let asked = if options.shifts { target.shifts() } else { Vec::new() };
    let mut coming = 0;
    let mut report = Report { shifts: (asked.len(), 0), ..Report::default() };
    let mut voice: Option<Voice> = None;
    let mut fading: Option<Voice> = None;
    // Cycles of a recorded upshift still to play, at one speed.
    let mut held = 0usize;
    let mut run = 0usize;
    let mut gain = 1.0f32;
    let mut fade = options.fade;
    // The speed follows what is asked with a lag of about 15 ms.
    let ease = 1.0 / (0.015 * rate);
    for k in 0..length {
        let now = target.t[0] + k as f64 / rate;
        let (rpm, load) = target.at(now);
        let goal = rpm.ln();
        if voice.map_or(true, |v| v.f >= 1.0) {
            // A new cycle.
            let slope = (target.at(now + 0.025).0 / target.at(now - 0.025).0).ln() / 0.05;
            let period = 120.0 / rpm;
            while coming < asked.len() && asked[coming].0 < now - 0.5 * period {
                coming += 1;
            }
            // An upshift within the next cycles: the recorded one
            // nearest in the rpm it is from and in how far it falls,
            // begun so that its fall comes when the fall asked for does.
            let ahead = asked.get(coming).filter(|a| held == 0 && a.0 - now < (LEAD as f64 + 0.5) * period);
            let shift = ahead.and_then(|a| {
                let from = |s: &Shift| s.cycle - ((a.0 - now) / period).round().clamp(0.0, LEAD as f64) as usize;
                bank.shifts
                    .iter()
                    .filter(|s| (from(s)..s.cycle + TAIL).all(|j| allowed(j, now)))
                    .min_by(|p, q| {
                        let far = |s: &Shift| (s.before - a.1).abs() + ((s.after - s.before) - (a.2 - a.1)).abs();
                        far(p).total_cmp(&far(q))
                    })
                    .map(|s| (from(s), s.cycle + TAIL - from(s), a.1 - s.before))
            });
            let follow = voice.map(|v| v.j + 1);
            let playing = follow.filter(|j| *j < n);
            let overshoot = voice.map_or(0.0, |v| v.f - 1.0);
            let next = if let Some((j, cycles, speed)) = shift {
                coming += 1;
                held = cycles;
                report.shifts.1 += 1;
                Some((j, Some(speed)))
            } else if held > 0 {
                held -= 1;
                None
            } else {
                // The run goes on while it suits, and while nothing
                // else would suit much better.
                let on = follow.map(|j| (j, cost(j, goal, slope, load, now, playing))).filter(|f| f.1 < f64::MAX).filter(|f| {
                    f.1 < options.stay || {
                        let best = (0..n).map(|j| cost(j, goal, slope, load, now, playing)).fold(f64::MAX, f64::min);
                        f.1 <= best + options.margin
                    }
                });
                if on.is_some() {
                    None
                } else {
                    let mut best = (f64::MAX, 0usize);
                    for j in 0..n {
                        let mut c = cost(j, goal, slope, load, now, playing);
                        if c == f64::MAX {
                            continue;
                        }
                        // Not what was just played, and not always the same.
                        if report.cycles as i64 - used[j] < 60 {
                            c += 2.0;
                        }
                        c += 0.5 * random.next();
                        if c < best.0 {
                            best = (c, j);
                        }
                    }
                    Some((best.1, None))
                }
            };
            match (next, voice) {
                (None, Some(v)) => {
                    // On with the run.
                    fading = None;
                    run += 1;
                    voice = Some(Voice { j: v.j + 1, f: overshoot * bank.length(v.j) / bank.length(v.j + 1), speed: v.speed });
                }
                (next, old) => {
                    let (j, speed) = next.unwrap_or((0, None));
                    if let Some(v) = old {
                        report.splices += 1;
                        let unlike = follow.filter(|f| *f < n).map_or(1.0, |f| cycles::unlike(&bank.shape[f], &bank.shape[j]));
                        report.joins.push(unlike);
                        fade = options.fade + (options.across - options.fade) * (unlike as f64 / 0.6).clamp(0.0, 1.0);
                        if bank.origin[v.j] != bank.origin[j] {
                            report.crossings += 1;
                        }
                        report.begun.push((k as f64 / rate, load));
                        report.runs.push(run);
                        // What was playing goes on under the new, fading.
                        fading = (v.j + 2 < n).then(|| Voice { j: v.j + 1, f: overshoot * bank.length(v.j) / bank.length(v.j + 1), speed: v.speed });
                    }
                    run = 1;
                    voice = Some(Voice { j, f: 0.0, speed: speed.unwrap_or(goal - bank.rpm_in(j, 0.0)) });
                }
            }
            if let Some(v) = voice {
                let from = bank.origin[v.j];
                if load > 0.9 {
                    report.fits.push(bank.cycles.fit[v.j]);
                }
                if report.shares.len() <= from {
                    report.shares.resize(from + 1, [0; 3]);
                }
                report.shares[from][if load >= 0.95 { 0 } else if load > 0.05 { 1 } else { 2 }] += 1;
                if report.origins.len() <= from {
                    report.origins.resize(from + 1, 0);
                }
                report.origins[from] += 1;
                used[v.j] = report.cycles as i64;
                report.stretch.push(v.speed.abs());
                report.log.push((k as f64 / rate, from, bank.time[v.j] - 86_400.0 * from as f64, run == 1));
                if rpm < 9000.0 {
                    report.low.push(v.speed.abs());
                }
            }
            report.cycles += 1;
        }
        let Some(v) = voice.as_mut() else {
            out.iter_mut().for_each(|c| c.push(0.0));
            continue;
        };
        // What was playing before the last splice, fading under the new.
        let under = fading.filter(|old| v.f < fade && old.f < 1.0).map(|old| {
            let w = (0.5 - 0.5 * (std::f64::consts::PI * v.f / fade).cos()) as f32;
            (w, bank.cycles.marks[old.j] + old.f * bank.length(old.j))
        });
        match fading.as_mut().filter(|_| under.is_some()) {
            Some(old) => old.f += old.speed.exp() / bank.length(old.j),
            None => fading = None,
        }
        // The level by the load, eased over about 20 ms.
        let wanted = options.off_gain + (1.0 - options.off_gain) * load.clamp(0.0, 1.0) as f32;
        gain += (wanted - gain) * (1.0 / (0.02 * rate)) as f32;
        let at = bank.cycles.marks[v.j] + v.f * bank.length(v.j);
        for (c, o) in out.iter_mut().enumerate() {
            let mut value = bank.read(c, at);
            if let Some((w, old)) = under {
                value = w * value + (1.0 - w) * bank.read(c, old);
            }
            o.push(value * gain);
        }
        // The speed: what brings the recording's rpm here to the rpm
        // asked for; through a recorded upshift, as it began.
        let own = bank.rpm_in(v.j, v.f.min(1.0));
        if held == 0 {
            v.speed += (goal - own - v.speed) * ease;
        }
        if k % 240 == 0 {
            report.played.push((own + v.speed).exp());
            report.turned.push((v.speed, bank.origin[v.j], v.j));
        }
        v.f += v.speed.exp() / bank.length(v.j);
    }
    report.runs.push(run);
    report.runs.sort();
    report.fits.sort_by(|a, b| a.total_cmp(b));
    report.stretch.sort_by(|a, b| a.total_cmp(b));
    report.low.sort_by(|a, b| a.total_cmp(b));
    report.joins.sort_by(|a, b| a.total_cmp(b));
    (out, report)
}
