//! A recording of the simulated engine such as no car ever gave: every
//! speed from under idle to the limiter, at every load, a steady stretch
//! of each, no wind, no other car, and each cycle's start known to the
//! sample. Written as the sound pipeline reads its recordings: a sound
//! file, a table of its cycles, and the line that names both.

use crate::engine::{Engine, Take, Want, RATE};
use crate::listen::{Listener, Mic};
use crate::measure::{each, hands, settled, Loads};
use crate::spec::Spec;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// What is recorded.
#[derive(Clone, Debug)]
pub struct Plan {
    /// The speeds (rpm), and at each the loads, rising: what share of the
    /// torque it can give the engine gives (0 to 1; see `Loads`).
    pub speeds: Vec<f64>,
    pub loads: Vec<f64>,
    /// Whole cycles of each, and as many as so many seconds hold where
    /// that is more (to 60): what is chance from cycle to cycle needs many.
    pub cycles: usize,
    pub seconds: f64,
    /// The engine's steps a sample.
    pub every: usize,
}

impl Plan {
    /// The speeds the pipeline gathers cycles by (steps of 2 % from 3000
    /// rpm, each in its middle), from under the idle to the limiter, or
    /// for an engine that idles lower from there in the same steps.
    pub fn whole(spec: &Spec, every: usize) -> Self {
        let from = 0.9 * spec.running.idle;
        let first = ((from / 3000.0).ln() / 0.02).floor() as i64;
        let speeds = (first..).map(|k| 3000.0 * (0.02 * (k as f64 + 0.5)).exp()).take_while(|v| *v <= 1.01 * spec.running.limit).collect();
        Self { speeds, loads: vec![0.0, 0.5, 1.0], cycles: 24, seconds: 0.5, every }
    }
}

/// A cycle of a recording: the sample it starts at, its speed, the load;
/// not a number where the recording goes from one stretch to the next.
#[derive(Clone, Copy, Debug)]
pub struct Cycle {
    pub mark: f64,
    pub rpm: f64,
    pub load: f64,
}

/// The sound at each microphone (Pa) and its cycles.
pub struct Recording {
    pub names: Vec<String>,
    pub sound: Vec<Vec<f32>>,
    pub cycles: Vec<Cycle>,
    /// The bangs, which the rest is without; none if the engine has none.
    pub bangs: Option<Bangs>,
    /// How a lift dies away at each microphone (the rest is steady).
    pub lifts: Vec<Lift>,
}

/// An engine's bangs in the exhaust, each recorded alone, and what a
/// player must know to have them when the engine would.
pub struct Bangs {
    /// The engine's idling speed and limit (rpm), the load under which not
    /// all its cylinders fire and some fail to, and the one it gives itself
    /// at a downshift (0 to 1).
    pub idle: f64,
    pub limit: f64,
    pub few: f64,
    pub blip: f64,
    /// How fast the exhaust takes on heat and loses it (s).
    pub heats: f64,
    pub cools: f64,
    /// With the pedal up, at a downshift, while an upshift cuts the
    /// sparks: how many a cycle with the exhaust at its hottest.
    pub rates: [f64; 3],
    pub each: Vec<Lone>,
}

/// A bang alone: in which of the three cases, the speed, and its sound at
/// each microphone (Pa), all from the same moment on.
pub struct Lone {
    pub case: usize,
    pub rpm: f64,
    pub sound: Vec<Vec<f32>>,
}

/// A pedal at which an engine with hardly a load has some air and fuel, and
/// not all its cylinders fire.
const SOME: f64 = 0.02;

/// An engine's bangs, each what an engine with it sounds more than the
/// same engine without.
pub fn bangs(spec: &Spec, mics: &[Mic], every: usize, loads: &Loads) -> Option<Bangs> {
    let (all, chance, fails) = (spec.cylinders() as f64, 0.01 * spec.bangs.chance, 0.01 * spec.fuel.misses);
    if chance <= 0.0 || spec.bangs.share <= 0.0 {
        return None;
    }
    let few = if spec.fuel.firing > 0.0 { spec.fuel.firing.min(all) } else { all };
    let rates = [few * fails * chance, all * (3.0 * fails).min(1.0) * chance, all * chance];
    let blip = 0.01 * spec.running.blip;
    let middle = 0.7 * spec.running.limit;
    // (Nothing in it but what the bang changes.)
    let mut still = spec.clone();
    still.fuel.misses = 0.0;
    (still.noise.valves, still.noise.intake, still.noise.turbine, still.structure.gears) = (0.0, 0.0, 0.0, 0.0);
    let mut asked: Vec<(usize, Want, usize)> = Vec::new();
    for (case, pedal) in [SOME, blip, 1.0].into_iter().enumerate().filter(|(case, _)| rates[*case] > 0.0) {
        for part in [0.5, 0.7, 0.9] {
            asked.extend((0..spec.banks()).map(|bank| (case, Want { rpm: part * spec.running.limit, pedal, fuel: 1.0 }, bank)));
        }
    }
    let each = each(&asked, hands(), |(case, want, bank)| {
        // (A downshift's blip begins with the throttles shut and lasts a cycle or two: the charge that bangs in it is far
        // smaller than one of an engine that has long had that pedal.)
        let first = if *case == 1 { Want { pedal: 0.0, ..*want } } else { *want };
        let coarse = settled(&still, first, if spec.turbocharged() { 0.7 } else { 0.25 }, 1);
        let before = (3.0 * 120.0 / want.rpm * RATE).max(2400.0) as usize;
        // (From when it is asked for: a cycle or two to its charge and its valve, then what it lasts.)
        let length = (2.5 * 120.0 / want.rpm * RATE + 0.08 * RATE) as usize;
        let heard = |with: bool| -> Vec<Vec<f32>> {
            let mut e = Engine::<f64>::new(&still, every.max(1), 1);
            e.set(first);
            e.follow(&coarse);
            let mut take = Take::default();
            let opens = before - (0.015 * RATE) as usize;
            e.run(opens, first, &mut take);
            e.run(48, *want, &mut take);
            e.run(before - opens - 48, *want, &mut take);
            if with {
                e.bang(*bank, 1.0);
            }
            e.run(length, *want, &mut take);
            mics.iter().enumerate().map(|(k, m)| Listener::new(&still, m, 64 + k as u64, every.max(1)).hear(&take, 0)[before..].to_vec()).collect()
        };
        let (with, without) = (heard(true), heard(false));
        let mut sound: Vec<Vec<f32>> = with.iter().zip(&without).map(|(a, b)| a.iter().zip(b).map(|(a, b)| a - b).collect()).collect();
        // (From where the first microphone begins to hear it to where a three thousandth of it is left at the last, 60 ms
        // at most; ending softly.)
        let (mut from, mut to) = (usize::MAX, 0);
        for x in &sound {
            let most = x.iter().fold(0.0f32, |m, v| m.max(v.abs()));
            from = from.min(x.iter().position(|v| v.abs() > 0.02 * most).unwrap_or(0).saturating_sub(24));
            let whole = x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>();
            let mut left = 0.0;
            to = to.max(x.iter().rposition(|v| { left += (*v as f64).powi(2); left > whole / 3000.0 }).unwrap_or(0) + 48);
        }
        to = to.min(from + (0.06 * RATE) as usize).min(sound.first().map_or(0, Vec::len));
        for x in &mut sound {
            *x = x[from.min(to)..to].to_vec();
            let n = x.len();
            for k in 0..n.min(96) {
                x[n - 1 - k] *= 0.5 - 0.5 * (std::f32::consts::PI * k as f32 / 96.0).cos();
            }
        }
        Lone { case: *case, rpm: want.rpm, sound }
    });
    Some(Bangs { idle: spec.running.idle, limit: spec.running.limit, few: loads.load(middle, 0.05), blip: loads.load(middle, blip), heats: 0.15, cools: spec.bangs.cools, rates, each })
}

/// How a lift from full load to none dies away: over what the engine sounds
/// like when it has long had no load, for the turbocharger still turns and
/// the exhaust is hot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lift {
    /// How much louder it is right after (dB), and how long until about a
    /// third of that is left (s).
    pub louder: f64,
    pub lasts: f64,
}

/// At each microphone, the middle of some speeds.
pub fn lifts(spec: &Spec, mics: &[Mic], every: usize) -> Vec<Lift> {
    let mut still = spec.clone();
    still.bangs.chance = 0.0;
    let speeds: Vec<f64> = [0.6, 0.7, 0.8, 0.9].map(|part| part * spec.running.limit).to_vec();
    let found = each(&speeds, hands(), |rpm| {
        let full = Want { rpm: *rpm, pedal: 1.0, fuel: 1.0 };
        let none = Want { pedal: 0.0, ..full };
        let mut e = Engine::<f64>::new(&still, every.max(1), 1);
        e.set(full);
        e.follow(&settled(&still, full, if spec.turbocharged() { 0.7 } else { 0.25 }, 1));
        e.run((0.03 * RATE) as usize, full, &mut Take::default());
        let mut take = Take::default();
        e.run(240, none, &mut take);
        e.run((2.2 * RATE) as usize, none, &mut take);
        mics.iter().enumerate().map(|(k, m)| {
            let x = Listener::new(&still, m, 96 + k as u64, every.max(1)).hear(&take, 0);
            let over = |from: f64, to: f64| {
                let part = &x[(from * RATE) as usize..((to * RATE) as usize).min(x.len())];
                10.0 * (part.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / part.len().max(1) as f64).max(1e-30).log10()
            };
            let last = over(1.7, 2.2);
            // (From 60 ms on: the last full charges have left by then.)
            let (soon, later) = (over(0.06, 0.16) - last, over(0.06, 1.0) - last);
            // (With `louder` exp(-t / lasts) dB, the time follows from how soon the level's mean falls: found by trial.)
            let mean = |lasts: f64, from: f64, to: f64, louder: f64| {
                let n = 40;
                10.0 * ((0..n).map(|i| 10f64.powf(0.1 * louder * (-(from + (to - from) * (i as f64 + 0.5) / n as f64) / lasts).exp())).sum::<f64>() / n as f64).log10()
            };
            let fit = (1..=40).map(|i| 0.04 * i as f64).map(|lasts| {
                let louder = soon.max(0.0) * (0.11 / lasts).exp();
                ((mean(lasts, 0.06, 1.0, louder) - later).abs(), Lift { louder, lasts })
            });
            fit.min_by(|a, b| a.0.total_cmp(&b.0)).map_or(Lift { louder: 0.0, lasts: 0.3 }, |f| f.1)
        }).collect::<Vec<Lift>>()
    });
    let middle = |mut v: Vec<f64>| { v.sort_by(f64::total_cmp); 0.5 * (v[(v.len() - 1) / 2] + v[v.len() / 2]) };
    (0..mics.len())
        .map(|k| Lift { louder: middle(found.iter().map(|f| f[k].louder).collect()).min(12.0), lasts: middle(found.iter().map(|f| f[k].lasts).collect()) })
        .collect()
}

/// How far it is, for whoever waits, and whether it is to stop.
#[derive(Default)]
pub struct Progress {
    pub done: AtomicUsize,
    pub of: AtomicUsize,
    pub stop: AtomicBool,
}

/// One steady stretch: the sound at each microphone, and its cycles' marks.
pub fn stretch(spec: &Spec, mics: &[Mic], want: Want, cycles: usize, every: usize, seed: u64) -> (Vec<Vec<f32>>, Vec<f64>) {
    let cycle = 120.0 / want.rpm;
    // (A turbocharger needs its time; pipes at low revs so many cycles.)
    let settle = if spec.turbocharged() { 0.7f64.max(12.0 * cycle) } else { 0.25f64.max(10.0 * cycle) };
    let coarse = settled(spec, want, settle, seed);
    let mut e = Engine::<f64>::new(spec, every.max(1), seed);
    e.set(want);
    e.follow(&coarse);
    let before = (3.0 * cycle * RATE).max(2400.0) as usize;
    let mut take = Take::default();
    e.run(before + ((cycles as f64 + 1.1) * cycle * RATE) as usize, want, &mut take);
    let sound = mics.iter().enumerate().map(|(k, m)| Listener::new(spec, m, seed * 64 + k as u64, every.max(1)).hear(&take, 0)[before..].to_vec()).collect();
    (sound, take.marks.iter().map(|m| m - before as f64).filter(|m| *m >= 0.0).take(cycles + 1).collect())
}

/// Record an engine, as many stretches at a time as leave the computer
/// some room. Nothing, if it was stopped.
pub fn record(spec: &Spec, mics: &[Mic], plan: &Plan, progress: &Progress) -> Option<Recording> {
    let loads = Loads::new(spec);
    let wants: Vec<(Want, f64)> = plan.loads.iter().flat_map(|l| plan.speeds.iter().map(|r| (Want { rpm: *r, pedal: loads.pedal(*r, *l), fuel: 1.0 }, *l))).collect();
    progress.of.store(wants.len(), Ordering::Relaxed);
    // (Its bangs are recorded apart: among steady cycles they would pass for noise of every cycle.)
    let apart = bangs(spec, mics, plan.every, &loads);
    let mut steady = spec.clone();
    steady.bangs.chance = 0.0;
    let spec = &steady;
    // (The slow speeds take longest: those first, so that no one waits for them at the end.)
    let mut order: Vec<(usize, Want)> = wants.iter().map(|w| w.0).enumerate().collect();
    order.sort_by(|a, b| a.1.rpm.total_cmp(&b.1.rpm));
    let mut done = each(&order, hands(), |(k, want)| {
        if progress.stop.load(Ordering::Relaxed) {
            return None;
        }
        let out = stretch(spec, mics, *want, plan.cycles.max(((plan.seconds * want.rpm / 120.0) as usize).min(60)), plan.every, 1 + *k as u64);
        progress.done.fetch_add(1, Ordering::Relaxed);
        Some((*k, out))
    });
    if done.iter().any(Option::is_none) {
        return None;
    }
    done.sort_by_key(|d| d.as_ref().map(|d| d.0));
    let mut out = Recording { names: mics.iter().map(|m| m.name.clone()).collect(), sound: vec![Vec::new(); mics.len()], cycles: Vec::new(), bangs: apart, lifts: lifts(spec, mics, plan.every) };
    for (k, (sound, marks)) in done.into_iter().flatten() {
        let (at, want) = (out.sound.first().map_or(0, Vec::len) as f64, wants[k].1);
        for (onto, mut x) in out.sound.iter_mut().zip(sound) {
            // (A stretch begins and ends softly: over a millisecond and a half.)
            let (n, soft) = (x.len(), 72);
            for i in 0..soft.min(n / 2) {
                let g = 0.5 - 0.5 * (std::f32::consts::PI * i as f32 / soft as f32).cos();
                x[i] *= g;
                x[n - 1 - i] *= g;
            }
            onto.extend(x);
        }
        let last = marks.len().saturating_sub(1);
        for (i, m) in marks.iter().enumerate() {
            let rpm = if i < last { 120.0 * RATE / (marks[i + 1] - m) } else { f64::NAN };
            out.cycles.push(Cycle { mark: at + m, rpm, load: if i < last { want } else { f64::NAN } });
        }
    }
    Some(out)
}

impl Recording {
    /// Write some of its microphones as one sound file's channels, its
    /// cycles, its bangs and its lifts (a channel a line: dB, s) beside it, and give back the line that names
    /// the first two in a list of recordings. The bangs' table: the idling
    /// speed, the limit, the load under which some fail and a downshift's, the
    /// times the exhaust heats and cools in; then a row for each bang and
    /// channel: the channel, the case, how many a cycle, the speed, and its
    /// samples as the sound file has them.
    pub fn write(&self, path: &str, which: &[usize]) -> std::io::Result<String> {
        let channels: Vec<Vec<f32>> = which.iter().map(|k| self.sound[*k].clone()).collect();
        let most = channels.iter().flatten().fold(1e-9f32, |m, v| m.max(v.abs()));
        crate::wav::write(path, &channels, most / 0.95)?;
        let mut text = String::from("mark,t,rpm,fit,level,feed_rpm,throttle,brake\n");
        for (i, c) in self.cycles.iter().enumerate() {
            let Some(next) = self.cycles.get(i + 1) else {
                text += &format!("{:.3},,,,,,,\n", c.mark);
                break;
            };
            let (from, to) = (c.mark as usize, next.mark as usize);
            let level = (channels.iter().flat_map(|x| &x[from..to]).map(|v| ((v / most) as f64).powi(2)).sum::<f64>() / ((to - from).max(1) * channels.len()) as f64).sqrt();
            let rpm = 120.0 * RATE / (next.mark - c.mark);
            let whole = c.rpm.is_finite();
            let pedal = if whole { format!("{:.0}", 100.0 * c.load) } else { String::new() };
            text += &format!("{:.3},{:.5},{rpm:.1},{},{level:.5},{rpm:.1},{pedal},0\n", c.mark, c.mark / RATE, if whole { 1 } else { 0 });
        }
        let lifts: String = which.iter().map(|k| self.lifts[*k]).map(|l| format!("{:.2},{:.3}\n", l.louder, l.lasts)).collect();
        std::fs::write(format!("{path}.lifts.csv"), lifts)?;
        let beside = format!("{path}.bangs.csv");
        match &self.bangs {
            Some(b) => {
                let mut text = format!("{},{},{},{},{},{}\n", b.idle, b.limit, b.few, b.blip, b.heats, b.cools);
                for one in &b.each {
                    for (c, k) in which.iter().enumerate() {
                        text += &format!("{c},{},{},{}", one.case, b.rates[one.case], one.rpm);
                        one.sound[*k].iter().for_each(|v| text += &format!(",{:.4e}", v * 0.95 / most));
                        text.push('\n');
                    }
                }
                std::fs::write(&beside, text)?;
            }
            // (One of an engine recorded here before is not this one's.)
            None if std::path::Path::new(&beside).exists() => std::fs::remove_file(&beside)?,
            None => {}
        }
        let table = format!("{path}.cycles.csv");
        std::fs::write(&table, text)?;
        Ok(format!("{path} {table} -1 {:.0} 1 0 unmasked", channels[0].len() as f64 / RATE + 1.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recording_has_its_cycles_where_it_says() {
        let spec = Spec::read("name = a\n[layout]\nfires = 0 360\n[block]\nbore = 80\nstroke = 60\n[running]\nlimit = 9000").expect("an engine");
        let plan = Plan { speeds: vec![4000.0, 6000.0], loads: vec![0.0, 1.0], cycles: 9, seconds: 0.0, every: 2 };
        let mics = Mic::places(&spec);
        let r = record(&spec, &mics[2..3], &plan, &Progress::default()).expect("not stopped");
        assert_eq!(r.cycles.len(), 4 * 10);
        for (k, part) in r.cycles.chunks(10).enumerate() {
            let rpm = plan.speeds[k % 2];
            assert!(part[..9].iter().all(|c| (c.rpm / rpm - 1.0).abs() < 2e-3 && c.load == plan.loads[k / 2]), "{part:?}");
            assert!(part[9].rpm.is_nan());
        }
        assert!(r.sound[0].len() as f64 > r.cycles.last().expect("cycles").mark);
        assert!(r.lifts.len() == 1 && (0.0..=12.0).contains(&r.lifts[0].louder) && r.lifts[0].lasts > 0.0, "{:?}", r.lifts);
        assert!(r.sound[0].iter().all(|v| v.is_finite()) && r.sound[0].iter().any(|v| v.abs() > 0.1));
    }

    #[test]
    fn a_bang_is_recorded_alone() {
        let text = "name = a\n[layout]\nfires = 0 360\n[block]\nbore = 80\nstroke = 60\n[running]\nlimit = 9000\nblip = 50\n[fuel]\nmisses = 5\n[bangs]\nchance = ";
        let of = |chance: &str| Spec::read(&format!("{text}{chance}")).expect("an engine");
        let mics = Mic::places(&of("50"));
        let loads = Loads::new(&of("50"));
        assert!(bangs(&of("0"), &mics[2..3], 2, &loads).is_none());
        let b = bangs(&of("50"), &mics[2..3], 2, &loads).expect("bangs");
        assert!((b.rates[0] - 2.0 * 0.05 * 0.5).abs() < 1e-9 && (b.rates[2] - 1.0).abs() < 1e-9);
        assert_eq!(b.each.len(), 9);
        for one in &b.each {
            // It is short, loud and all but over when it ends.
            let x = &one.sound[0];
            let most = x.iter().fold(0.0f32, |m, v| m.max(v.abs()));
            let last = x[x.len() - 48..].iter().fold(0.0f32, |m, v| m.max(v.abs()));
            assert!(most > 0.1 && last < 0.2 * most && x.len() > 96 && x.len() <= 2880, "{most} {last} {}", x.len());
        }
    }

    #[test]
    fn the_speeds_are_the_pipelines() {
        let mut spec = Spec::read("name = a\n[layout]\nfires = 0 360\n[block]\nbore = 80\nstroke = 60\n[running]\nlimit = 9000").expect("an engine");
        spec.running.idle = 3500.0;
        let p = Plan::whole(&spec, 2);
        assert!((p.speeds[0] - 3000.0 * (0.02f64 * 2.5).exp()).abs() < 1.0 && p.speeds[0] < 3500.0);
        assert!(p.speeds.last().is_some_and(|v| *v > 8800.0 && *v < 9100.0));
    }
}
