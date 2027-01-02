//! A run of the engine through changing speeds and loads, in as fine
//! steps as wanted and on every processor at once.
//!
//! An engine's next moment needs its last, so one run cannot be shared
//! out. But a run in coarse steps is quick and right in all that is slow
//! (the turbocharger, the plenum, what each cylinder burns); it goes
//! ahead alone, and leaves every half second what it holds. From each of
//! those a fine run sets out a few cycles early, finds its finer waves and
//! is heard until the next one's are.

use crate::engine::{Engine, Take, Want, RATE};
use crate::listen::{Listener, Mic};
use crate::measure::{each, hands, quick, Loads};
use crate::record::Progress;
use crate::spec::Spec;
use std::sync::atomic::Ordering;
use std::sync::{mpsc, Mutex};

/// What the engine is to do: times (s), speeds (rpm) and pedals (0 to 1),
/// joined by straight lines.
#[derive(Clone, Debug, Default)]
pub struct Course {
    pub points: Vec<(f64, f64, f64)>,
    /// The pedals are the engine's load instead, as the lap had it: what
    /// share of the torque it can give it was asked for (see `laid`).
    pub told: bool,
}

impl Course {
    pub fn steady(rpm: f64, pedal: f64, seconds: f64) -> Self {
        Self { points: vec![(0.0, rpm, pedal), (seconds, rpm, pedal)], told: false }
    }

    /// From one speed to another and back, pedal down, then up.
    pub fn sweep(from: f64, to: f64, seconds: f64) -> Self {
        let (up, turn) = (0.6 * seconds, 0.05);
        Self { points: vec![(0.0, from, 1.0), (up, to, 1.0), (up + turn, to, 0.0), (seconds, from, 0.0)], told: false }
    }

    /// Flat out through the gears and off the pedal at the end. Each gear
    /// takes longer than the last; a shift drops the revs by 90 rpm a
    /// millisecond with the sparks cut, and they swing about the new gear's
    /// some nineteen times a second until the wheels have them.
    pub fn gears(spec: &Spec) -> Self {
        let (top, idle) = (0.9 * spec.running.limit, spec.running.idle);
        let mut points = vec![(0.0, idle, 0.0), (0.8, idle, 0.0), (1.0, 1.2 * idle, 0.6)];
        let mut t = 1.0;
        let (mut low, last) = ((0.55 * top).max(1.2 * idle), 6);
        for gear in 0..last {
            let (rise, from) = (0.9 * 1.45f64.powi(gear), low);
            let begins = t + if gear == 0 { 0.35 } else { 0.0 };
            if gear == 0 {
                points.push((begins, from, 1.0));
                t = begins;
            }
            // (The revs gather more slowly the higher they are.)
            let swing = if gear == 0 { 0.0 } else { 0.012 * top };
            let steps = (rise / 0.005) as usize;
            for k in 1..=steps {
                let s = k as f64 * 0.005;
                let x = s / rise;
                let shake = swing * (-s / 0.06).exp() * (2.0 * std::f64::consts::PI * 19.0 * s).sin();
                points.push((t + s, from + (top - from) * x * (1.25 - 0.25 * x) + shake, 1.0));
            }
            t += steps as f64 * 0.005;
            if gear + 1 < last {
                low = top * (0.78 + 0.025 * gear as f64);
                let falls = ((top - low) / 90_000.0).max(0.008);
                points.push((t + 0.002, top, 0.0));
                points.push((t + 0.002 + falls, low, 0.0));
                points.push((t + 0.004 + falls, low, 1.0));
                t += 0.004 + falls;
            }
        }
        points.push((t + 0.05, top, 0.0));
        points.push((t + 2.5, 0.55 * top, 0.0));
        Self { points, told: false }
    }

    /// Read a table whose columns are the time (s), the speed (rpm) and the
    /// pedal (0 to 100), under a line that names them. If it has the
    /// engine's `demand` (0 to 1, the car model's own
    /// `powerunit.ice.normalised_demand`), that stands for the pedal; if not
    /// that but its `torque` and the most it could give there
    /// (`max_torque`), its share of that, from the least of the lap (driven,
    /// burning nothing) up, which is nearly the same. Whatever else it has is
    /// left.
    pub fn read(text: &str) -> Result<Self, String> {
        let mut points: Vec<(f64, f64, f64)> = Vec::new();
        let named = |name: &str| text.lines().next().and_then(|l| l.split(',').position(|v| v.trim() == name));
        let (own, demand) = (named("torque").zip(named("max_torque")), named("demand"));
        let mut demands: Vec<f64> = Vec::new();
        let mut torques: Vec<(f64, f64)> = Vec::new();
        for (k, line) in text.lines().enumerate().skip(1).filter(|l| !l.1.trim().is_empty()) {
            let v: Vec<f64> = line.split(',').map(|v| v.trim().parse().unwrap_or(f64::NAN)).collect();
            let [t, rpm, pedal, ..] = v[..] else { return Err(format!("line {}: not a time, a speed and a pedal", k + 1)) };
            if !(t.is_finite() && rpm.is_finite() && pedal.is_finite()) {
                continue;
            }
            if points.last().is_some_and(|p| p.0 >= t) {
                return Err(format!("line {}: the time does not go on", k + 1));
            }
            points.push((t, rpm, (0.01 * pedal).clamp(0.0, 1.0)));
            demands.extend(demand.and_then(|k| v.get(k)).filter(|v| v.is_finite()));
            torques.extend(own.and_then(|(is, most)| Some((*v.get(is)?, *v.get(most)?))));
        }
        let first = points.first().ok_or("no times in it")?.0;
        points.iter_mut().for_each(|p| p.0 -= first);
        let least = torques.iter().map(|t| t.0).fold(0.0, f64::min);
        if demands.len() == points.len() {
            points.iter_mut().zip(&demands).for_each(|(p, d)| p.2 = d.clamp(0.0, 1.0));
            return Ok(Self { points, told: true });
        }
        let told = torques.len() == points.len() && torques.iter().all(|t| t.0.is_finite() && t.1 > least);
        if told {
            points.iter_mut().zip(&torques).for_each(|(p, t)| p.2 = ((t.0 - least) / (t.1 - least)).clamp(0.0, 1.0));
        }
        Ok(Self { points, told })
    }

    pub fn seconds(&self) -> f64 {
        self.points.last().map_or(0.0, |p| p.0)
    }

    pub fn at(&self, t: f64) -> Want {
        let k = self.points.partition_point(|p| p.0 <= t).clamp(1, self.points.len().max(2) - 1);
        let (a, b) = (self.points[k - 1], self.points[k.min(self.points.len() - 1)]);
        let x = ((t - a.0) / (b.0 - a.0).max(1e-9)).clamp(0.0, 1.0);
        Want { rpm: a.1 + (b.1 - a.1) * x, pedal: a.2 + (b.2 - a.2) * x, fuel: 1.0 }
    }

    /// Only a part of it, its time from nought.
    pub fn part(&self, from: f64, to: f64) -> Self {
        let at = |t: f64| { let w = self.at(t); (t - from, w.rpm, w.pedal) };
        let mut points = vec![at(from)];
        points.extend(self.points.iter().filter(|p| p.0 > from && p.0 < to).map(|p| (p.0 - from, p.1, p.2)));
        points.push(at(to));
        Self { points, told: self.told }
    }

    /// With the pedal an engine needs for each load in it, if it has loads.
    pub fn laid(&self, loads: impl FnOnce() -> Loads) -> Self {
        if !self.told {
            return self.clone();
        }
        let loads = loads();
        Self { points: self.points.iter().map(|p| (p.0, p.1, loads.pedal(p.1, p.2))).collect(), told: false }
    }
}

/// Samples between two changes of what is wanted.
const BEAT: usize = 240;
/// Beats in a piece; before it that only settle; over the seam.
const PIECE: usize = 100;
const EARLY: usize = 16;
const SEAM: usize = 1;

/// Run the engine along a course, `every` steps a sample. Nothing, if it
/// was stopped.
pub fn run(spec: &Spec, course: &Course, every: usize, progress: &Progress) -> Option<Take> {
    let course = &course.laid(|| Loads::new(spec));
    let beats = ((course.seconds() * RATE) as usize / BEAT).max(1);
    let pieces = beats.div_ceil(PIECE);
    progress.of.store(pieces, Ordering::Relaxed);
    let wanted = |beat: usize| course.at(beat as f64 * BEAT as f64 / RATE);
    let go = |e: &mut Engine<f64>, from: usize, to: usize, take: &mut Take| (from..to).for_each(|b| e.run(BEAT, wanted(b + 1), take));
    let (give, get) = mpsc::sync_channel::<(usize, Engine<f32>)>(2 * hands());
    let get = Mutex::new(get);
    let done: Mutex<Vec<(usize, Take)>> = Mutex::new(Vec::new());
    let stopped = || progress.stop.load(Ordering::Relaxed);
    std::thread::scope(|s| {
        s.spawn(move || {
            quick();
            let first = wanted(0);
            let mut ahead = Engine::<f32>::new(spec, 1, 1);
            ahead.set(first);
            ahead.hasten(true);
            ahead.run((0.8 * RATE) as usize, first, &mut Take::default());
            ahead.hasten(false);
            for piece in 0..pieces {
                // (Each sets out early, the first before the course begins.)
                let from = (piece * PIECE).saturating_sub(EARLY);
                let mut left = Engine::<f32>::new(spec, 1, 1);
                left.follow(&ahead);
                if stopped() || give.send((piece, left)).is_err() {
                    break;
                }
                if piece == 0 {
                    ahead.run(EARLY * BEAT, first, &mut Take::default());
                }
                if piece + 1 < pieces {
                    for b in from..(piece + 1) * PIECE - EARLY {
                        ahead.run(BEAT, wanted(b + 1), &mut Take::default());
                    }
                }
            }
        });
        for _ in 0..hands().min(pieces) {
            s.spawn(|| {
                quick();
                loop {
                    let next = get.lock().expect("no one died with it").recv();
                    let Ok((piece, left)) = next else { break };
                    if stopped() {
                        continue;
                    }
                    // (Turbulence of its own: the same again every half second would be heard.)
                    let mut e = Engine::<f64>::new(spec, every, 1 + piece as u64);
                    e.follow(&left);
                    let (from, to) = (piece * PIECE, ((piece + 1) * PIECE + SEAM).min(beats));
                    if piece == 0 {
                        e.run(EARLY * BEAT, wanted(0), &mut Take::default());
                    }
                    go(&mut e, from.saturating_sub(EARLY), from, &mut Take::default());
                    let mut take = Take::default();
                    go(&mut e, from, to, &mut take);
                    done.lock().expect("no one died with it").push((piece, take));
                    progress.done.fetch_add(1, Ordering::Relaxed);
                }
            });
        }
    });
    if stopped() {
        return None;
    }
    let mut done = done.into_inner().expect("no one died with it");
    done.sort_by_key(|d| d.0);
    let mut out = Take::default();
    for (_, take) in done {
        out.blend(take, SEAM * BEAT);
    }
    Some(out)
}

/// What each microphone hears of a take (Pa).
pub fn heard(spec: &Spec, mics: &[Mic], take: &Take) -> Vec<Vec<f32>> {
    let mics: Vec<(u64, &Mic)> = (1..).zip(mics).collect();
    each(&mics, hands(), |(k, m)| Listener::new(spec, m, *k, take.every).hear(take, 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pieces_make_the_same_run_as_one_thread() {
        let spec = Spec::read("name = a\n[layout]\nfires = 0 240 480\n[block]\nbore = 80\nstroke = 60\n[uneven]\nstrength = 0\ntiming = 0\nlength = 0\n[noise]\nvalves = 0\nintake = 0\n[running]\nlimit = 9000").expect("an engine");
        let course = Course { points: vec![(0.0, 4000.0, 1.0), (1.25, 7000.0, 1.0)], told: false };
        let take = run(&spec, &course, 2, &Progress::default()).expect("not stopped");
        assert!((take.len() as f64 - 1.25 * RATE).abs() <= BEAT as f64, "{}", take.len());
        // One engine all the way.
        let mut e = Engine::<f64>::new(&spec, 2, 1);
        e.set(course.at(0.0));
        e.run((0.8 * RATE) as usize + EARLY * BEAT, course.at(0.0), &mut Take::default());
        let mut one = Take::default();
        for b in 0..take.len() / BEAT {
            e.run(BEAT, course.at((b + 1) as f64 * BEAT as f64 / RATE), &mut one);
        }
        assert_eq!(take.marks.len(), one.marks.len());
        // (The coarse run's start is its own to a hundredth of a cycle; the sound is laid on the other's cycle by cycle.)
        assert!(take.marks.iter().zip(&one.marks).all(|(a, b)| (a - b).abs() < 3.0), "{:?} {:?}", &take.marks[..4], &one.marks[..4]);
        let (a, b) = (&take.tail[0][0], &one.tail[0][0]);
        let (off, all) = (2000..a.len()).fold((0.0, 0.0), |s, k| (s.0 + f64::from(a[k] - b[k]).powi(2), s.1 + f64::from(b[k]).powi(2)));
        assert!(off < 0.01 * all, "{:.1} dB apart", 10.0 * (off / all).log10());
    }

    #[test]
    fn a_pull_through_the_gears_goes_on_in_time() {
        let spec = Spec::read("name = a\n[layout]\nfires = 0 240 480\n[block]\nbore = 80\nstroke = 60\n[running]\nlimit = 9000").expect("an engine");
        let c = Course::gears(&spec);
        assert!(c.points.windows(2).all(|w| w[1].0 > w[0].0));
        assert!(c.points.iter().all(|p| p.1 >= spec.running.idle && p.1 <= 0.95 * spec.running.limit), "within the revs");
        assert!(c.seconds() > 8.0 && c.seconds() < 40.0, "{}", c.seconds());
    }

    #[test]
    fn a_lap_is_read_and_cut() {
        let c = Course::read("t,rpm,throttle,more\n10,5000,0,x\n11,6000,100,y\n13,8000,50\n").expect("a course");
        assert_eq!(c.seconds(), 3.0);
        let w = c.at(0.5);
        assert!((w.rpm - 5500.0).abs() < 1e-9 && (w.pedal - 0.5).abs() < 1e-9);
        let p = c.part(0.5, 2.0);
        assert!((p.seconds() - 1.5).abs() < 1e-12 && (p.at(0.0).rpm - 5500.0).abs() < 1e-9 && (p.at(1.5).rpm - 7000.0).abs() < 1e-9);
        assert!(Course::read("t,rpm,throttle\n").is_err());
    }

    #[test]
    fn a_lap_with_the_engine_s_own_torque_is_followed_by_it() {
        let lap = "t,rpm,throttle,brake,gear,torque,max_torque\n0,9000,100,0,5,300,300\n1,9000,0,0,5,100,300\n2,9000,0,1,5,-100,300\n";
        let c = Course::read(lap).expect("a lap");
        assert!(c.told);
        assert_eq!(c.points.iter().map(|p| p.2).collect::<Vec<_>>(), [1.0, 0.5, 0.0]);
        assert!(c.part(0.5, 1.5).told);
        // (The car model's own word for it comes first.)
        let c = Course::read("t,rpm,throttle,torque,max_torque,demand\n0,9000,0,300,300,0.25\n1,9000,0,300,300,0\n").expect("a lap");
        assert!(c.told && c.points[0].2 == 0.25 && c.points[1].2 == 0.0);
        // A quarter of the torque takes less than a quarter of the pedal.
        let spec = Spec::read("name = a\n[layout]\nfires = 0 360\n[block]\nbore = 80\nstroke = 60\n[running]\nidle = 2000\nlimit = 12000").expect("an engine");
        let laid = c.laid(|| Loads::new(&spec));
        assert!(!laid.told && laid.points[0].2 > 0.02 && laid.points[0].2 < 0.25 && laid.points[1].2 == 0.0, "{:?}", laid.points);
        let c = Course::read("t,rpm,throttle\n0,9000,100\n1,9000,20\n").expect("a lap");
        assert!(!c.told && c.points[1].2 == 0.2 && c.laid(|| unreachable!()).points == c.points);
    }
}
