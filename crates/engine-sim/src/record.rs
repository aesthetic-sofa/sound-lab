//! A recording of the simulated engine such as no car ever gave: every
//! speed from under idle to the limiter, at every load, a steady stretch
//! of each, no wind, no other car, and each cycle's start known to the
//! sample. Written as the sound pipeline reads its recordings: a sound
//! file, a table of its cycles, and the line that names both.

use crate::engine::{Engine, Take, Want, RATE};
use crate::listen::{Listener, Mic};
use crate::measure::{each, hands, settled};
use crate::spec::Spec;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// What is recorded.
#[derive(Clone, Debug)]
pub struct Plan {
    /// The speeds (rpm), the pedal (0 to 1) at each, rising.
    pub speeds: Vec<f64>,
    pub pedals: Vec<f64>,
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
        Self { speeds, pedals: vec![0.0, 0.5, 1.0], cycles: 24, seconds: 0.5, every }
    }
}

/// A cycle of a recording: the sample it starts at, its speed, the pedal;
/// not a number where the recording goes from one stretch to the next.
#[derive(Clone, Copy, Debug)]
pub struct Cycle {
    pub mark: f64,
    pub rpm: f64,
    pub pedal: f64,
}

/// The sound at each microphone (Pa) and its cycles.
pub struct Recording {
    pub names: Vec<String>,
    pub sound: Vec<Vec<f32>>,
    pub cycles: Vec<Cycle>,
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
    let wants: Vec<Want> = plan.pedals.iter().flat_map(|p| plan.speeds.iter().map(|r| Want { rpm: *r, pedal: *p, fuel: 1.0 })).collect();
    progress.of.store(wants.len(), Ordering::Relaxed);
    // (The slow speeds take longest: those first, so that no one waits for them at the end.)
    let mut order: Vec<(usize, Want)> = wants.iter().copied().enumerate().collect();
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
    let mut out = Recording { names: mics.iter().map(|m| m.name.clone()).collect(), sound: vec![Vec::new(); mics.len()], cycles: Vec::new() };
    for (k, (sound, marks)) in done.into_iter().flatten() {
        let (at, want) = (out.sound.first().map_or(0, Vec::len) as f64, wants[k]);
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
            out.cycles.push(Cycle { mark: at + m, rpm, pedal: if i < last { want.pedal } else { f64::NAN } });
        }
    }
    Some(out)
}

impl Recording {
    /// Write some of its microphones as one sound file's channels, its
    /// cycles beside it, and give back the line that names both in a list
    /// of recordings.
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
            let pedal = if whole { format!("{:.0}", 100.0 * c.pedal) } else { String::new() };
            text += &format!("{:.3},{:.5},{rpm:.1},{},{level:.5},{rpm:.1},{pedal},0\n", c.mark, c.mark / RATE, if whole { 1 } else { 0 });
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
        let plan = Plan { speeds: vec![4000.0, 6000.0], pedals: vec![0.0, 1.0], cycles: 9, seconds: 0.0, every: 2 };
        let mics = Mic::places(&spec);
        let r = record(&spec, &mics[2..3], &plan, &Progress::default()).expect("not stopped");
        assert_eq!(r.cycles.len(), 4 * 10);
        for (k, part) in r.cycles.chunks(10).enumerate() {
            let rpm = plan.speeds[k % 2];
            assert!(part[..9].iter().all(|c| (c.rpm / rpm - 1.0).abs() < 2e-3 && c.pedal == plan.pedals[k / 2]), "{part:?}");
            assert!(part[9].rpm.is_nan());
        }
        assert!(r.sound[0].len() as f64 > r.cycles.last().expect("cycles").mark);
        assert!(r.sound[0].iter().all(|v| v.is_finite()) && r.sound[0].iter().any(|v| v.abs() > 0.1));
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
