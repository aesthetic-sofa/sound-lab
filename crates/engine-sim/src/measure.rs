//! An engine's sound told as recordings' is: how strong each harmonic of
//! the cycle is, and how much noise lies between them.

use crate::engine::{Engine, Gauges, Take, Want, RATE};
use crate::gas::Real;
use crate::listen::{fourier, Turn};
use crate::spec::Spec;

/// Harmonics of the cycle that are told (the crank's half orders).
pub const K: usize = 240;
/// Cycles read as one stretch.
const SPAN: usize = 8;

/// A signal's harmonics at a steady speed: each one's line (a complex
/// amplitude against the cycle's start) and the noise's power over its
/// share of the spectrum.
#[derive(Clone, Debug)]
pub struct Lines {
    pub line: Vec<(f64, f64)>,
    pub floor: Vec<f64>,
}

/// Read a signal from the cycle marks that lie in it: stretches of eight
/// cycles, each half over the last.
pub fn lines(x: &[f32], marks: &[f64]) -> Lines {
    let n = 8192;
    let mut out = Lines { line: vec![(0.0, 0.0); K], floor: vec![0.0; K] };
    let mut count = 0.0;
    let at = |t: f64| -> f64 {
        let i = t.floor().max(1.0) as usize;
        if i + 2 >= x.len() {
            return 0.0;
        }
        let t = t - i as f64;
        let (a, b, c, d) = (x[i - 1] as f64, x[i] as f64, x[i + 1] as f64, x[i + 2] as f64);
        b + 0.5 * t * (c - a + t * (2.0 * a - 5.0 * b + 4.0 * c - d + t * (3.0 * (b - c) + d - a)))
    };
    let mut i = 0;
    while i + SPAN < marks.len() {
        let (from, to) = (marks[i], marks[i + SPAN]);
        let mut s: Vec<Turn> = (0..n)
            .map(|j| {
                let along = j as f64 / n as f64;
                let window = 0.5 - 0.5 * (2.0 * std::f64::consts::PI * along).cos();
                Turn(window * at(from + along * (to - from)), 0.0)
            })
            .collect();
        fourier(&mut s, false);
        let scale = 2.0 / n as f64;
        for k in 1..=K {
            let mid = k * SPAN;
            if mid + 5 >= n / 2 {
                break;
            }
            let power = |j: usize| (s[j].0 * s[j].0 + s[j].1 * s[j].1) * scale * scale;
            let far = [mid - 5, mid - 4, mid - 3, mid + 3, mid + 4, mid + 5].iter().map(|j| power(*j)).sum::<f64>() / 6.0;
            out.line[k - 1].0 += 2.0 * s[mid].0 * scale;
            out.line[k - 1].1 += 2.0 * s[mid].1 * scale;
            // (The window keeps 3/8 of a noise's power; a line is told by its height, 2 against the window's mean.)
            out.floor[k - 1] += SPAN as f64 * far / 0.375;
        }
        count += 1.0;
        i += SPAN / 2;
    }
    out.line.iter_mut().for_each(|l| *l = (l.0 / f64::max(count, 1.0), l.1 / f64::max(count, 1.0)));
    out.floor.iter_mut().for_each(|f| *f /= f64::max(count, 1.0));
    out
}

/// An engine run at a steady point: `settle` seconds unheard, in coarse
/// steps, then `cycles` cycles and a little more.
pub fn steady<T: Real>(spec: &Spec, every: usize, want: Want, settle: f64, cycles: usize, seed: u64) -> (Take, Gauges) {
    let mut coarse = Engine::<f64>::new(spec, 2, seed);
    coarse.set(want);
    coarse.hasten(true);
    coarse.run((settle * RATE) as usize, want, &mut Take::default());
    coarse.hasten(false);
    let cycle = 120.0 / want.rpm;
    let mut take = Take::default();
    let length = ((cycles as f64 + 1.2) * cycle * RATE) as usize;
    if every <= 2 {
        coarse.run(length, want, &mut take);
        return (take, coarse.gauges);
    }
    let mut e = Engine::<T>::new(spec, every, seed);
    e.follow(&coarse);
    e.run((2.5 * cycle * RATE) as usize, want, &mut Take::default());
    e.run(length, want, &mut take);
    (take, e.gauges)
}

/// An engine left to settle at a steady point, for `beside` to go on from.
pub fn settled(spec: &Spec, want: Want, settle: f64, seed: u64) -> Engine<f64> {
    let mut e = Engine::<f64>::new(spec, 2, seed);
    e.set(want);
    e.hasten(true);
    e.run((settle * RATE) as usize, want, &mut Take::default());
    e.hasten(false);
    e
}

/// A steady point of an engine much like one that has settled there: what
/// differs settles in a shorter time.
pub fn beside(base: &Engine<f64>, spec: &Spec, want: Want, settle: f64, cycles: usize, seed: u64) -> (Take, Gauges) {
    let mut e = Engine::<f64>::new(spec, 2, seed);
    e.set(want);
    e.follow(base);
    e.hasten(true);
    e.run((settle * RATE) as usize, want, &mut Take::default());
    e.hasten(false);
    let mut take = Take::default();
    e.run(((cycles as f64 + 1.2) * 120.0 / want.rpm * RATE) as usize, want, &mut take);
    (take, e.gauges)
}

/// Do many things at once: `work` for each of `items`, as many at a time
/// as `hands`, in order when they are done.
pub fn each<I: Sync, O: Send>(items: &[I], hands: usize, work: impl Fn(&I) -> O + Sync) -> Vec<O> {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let done: std::sync::Mutex<Vec<(usize, O)>> = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..hands.clamp(1, items.len().max(1)) {
            s.spawn(|| {
                quick();
                loop {
                let k = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some(item) = items.get(k) else { break };
                let out = work(item);
                done.lock().expect("no one died with it").push((k, out));
                }
            });
        }
    });
    let mut done = done.into_inner().expect("no one died with it");
    done.sort_by_key(|d| d.0);
    done.into_iter().map(|d| d.1).collect()
}

/// Numbers too small to matter are taken for nought on this thread: the
/// processor takes a hundred times longer over them, and pipes at rest are
/// full of them.
pub fn quick() {
    #[cfg(target_arch = "x86_64")]
    #[allow(deprecated)]
    // SAFETY: changes only what becomes of such numbers, on this thread.
    unsafe {
        std::arch::x86_64::_mm_setcsr(std::arch::x86_64::_mm_getcsr() | 0x8040);
    }
}

/// As many at a time as leave the computer a little room.
pub fn hands() -> usize {
    std::thread::available_parallelism().map_or(4, |n| n.get()).saturating_sub(2).max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_and_noise_are_told_apart() {
        let cycle = 521.37;
        let mut dice = crate::noise::Dice::new(3);
        let x: Vec<f32> = (0..40_000).map(|k| (3.0 * (2.0 * std::f64::consts::PI * 7.0 * k as f64 / cycle).cos() + 0.5 * dice.normal()) as f32).collect();
        let marks: Vec<f64> = (0..74).map(|k| 10.0 + k as f64 * cycle).collect();
        let l = lines(&x, &marks);
        assert!((f64::hypot(l.line[6].0, l.line[6].1) - 3.0).abs() < 0.05);
        // The noise's power is spread over half the cycle's samples of harmonics.
        let each = 2.0 * 0.25 * 2.0 / cycle;
        let mean = l.floor[40..200].iter().sum::<f64>() / 160.0;
        assert!((mean / each - 1.0).abs() < 0.25, "{mean} against {each}");
    }

    #[test]
    fn a_variant_keeps_its_own_metal() {
        // (A variant that took over the settled engine's cylinders whole had that one's cams.)
        let text = "name = a\n[layout]\nfires = 0 180 360 540\nbank = 1 1 1 1\n[block]\nbore = 86\nstroke = 86\n[running]\nlimit = 7500\n[exhaust]\nopens = ";
        let spec = |opens: &str| Spec::read(&format!("{text}{opens}\n")).expect("an engine");
        let want = Want { rpm: 6000.0, pedal: 1.0, fuel: 1.0 };
        let base = settled(&spec("50"), want, 0.3, 1);
        let strongest = |take: &Take| lines(&take.tail[0][0], &take.marks).line[3];
        let (same, _) = beside(&base, &spec("50"), want, 0.1, 9, 1);
        let (other, _) = beside(&base, &spec("75"), want, 0.1, 9, 1);
        let (alone, _) = steady::<f64>(&spec("75"), 2, want, 0.5, 9, 1);
        let (same, other, alone) = (strongest(&same), strongest(&other), strongest(&alone));
        let apart = |a: (f64, f64), b: (f64, f64)| f64::hypot(a.0 - b.0, a.1 - b.1) / f64::hypot(b.0, b.1);
        assert!(apart(other, same) > 0.05, "{other:?} {same:?}");
        assert!(apart(other, alone) < 0.3 * apart(same, alone), "{other:?} {alone:?} {same:?}");
    }
    #[test]
    fn an_engine_that_charges_works_on_with_the_pedal_up() {
        let text = "name = a\n[layout]\nfires = 0 360\n[block]\nbore = 80\nstroke = 60\n[running]\nidle = 2000\nlimit = 9000\ncharge = ";
        let torque = |charge: &str, rpm: f64, pedal: f64| {
            let spec = Spec::read(&format!("{text}{charge}\n")).expect("an engine");
            steady::<f64>(&spec, 1, Want { rpm, pedal, fuel: 1.0 }, 0.4, 9, 1).1.torque
        };
        let (none, some) = (torque("0", 7000.0, 0.0), torque("40", 7000.0, 0.0));
        assert!(none < 0.0 && some > 0.0, "{none} {some}");
        // (As with that pedal; and at idle it idles.)
        assert!((some / torque("0", 7000.0, 0.4) - 1.0).abs() < 0.05);
        assert!((torque("40", 2000.0, 0.0) - torque("0", 2000.0, 0.0)).abs() < 1e-9);
    }
}
