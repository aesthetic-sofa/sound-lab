//! How the engine does in the coarse steps a live run can afford, in
//! single precision: `live <engine file>...`.
use engine_sim::engine::{Engine, Take, Want, RATE};
use engine_sim::gas::Real;
use engine_sim::listen::{Listener, Mic};
use engine_sim::measure::{lines, settled};
use engine_sim::spec::Spec;
use std::time::Instant;

fn told<T: Real>(spec: &Spec, every: usize, want: Want) -> (Vec<f64>, f64, f64) {
    let coarse = settled(spec, want, 0.6, 1);
    let mut e = Engine::<T>::new(spec, every, 1);
    e.set(want);
    e.follow(&coarse);
    e.run((0.25 * RATE) as usize, want, &mut Take::default());
    let mut take = Take::default();
    let t = Instant::now();
    e.run((0.3 * RATE) as usize, want, &mut take);
    let took = t.elapsed().as_secs_f64() / 0.3;
    let t = Instant::now();
    let _ = Listener::new(spec, &Mic::places(spec)[2], 1, take.every).hear(&take, 0);
    let heard = t.elapsed().as_secs_f64() / 0.3;
    let l = lines(&take.tail[0][0], &take.marks);
    (l.line.iter().map(|a| 20.0 * f64::hypot(a.0, a.1).max(1e-9).log10()).collect(), took, heard)
}

fn main() {
    // SAFETY: only what becomes of numbers too small to matter.
    #[cfg(target_arch = "x86_64")]
    #[allow(deprecated)]
    unsafe {
        std::arch::x86_64::_mm_setcsr(std::arch::x86_64::_mm_getcsr() | 0x8040);
    }
    for file in std::env::args().skip(1) {
        let spec = Spec::read(&std::fs::read_to_string(&file).unwrap()).unwrap();
        for (share, pedal) in [(0.88, 1.0), (0.6, 0.5), (0.8, 0.0)] {
            let want = Want { rpm: share * spec.running.limit, pedal, fuel: 1.0 };
            let (fine, t2, _) = told::<f64>(&spec, 4, want);
            let (rough, t1, heard) = told::<f32>(&spec, 1, want);
            let most = fine[..60].iter().fold(f64::MIN, |m, v| m.max(*v));
            let off = |from: usize, to: usize| {
                let k: Vec<usize> = (from..to).filter(|k| fine[*k] > most - 35.0).collect();
                (k.iter().map(|k| (rough[*k] - fine[*k]).powi(2)).sum::<f64>() / k.len().max(1) as f64).sqrt()
            };
            println!("{} {:.0}/{pedal}: computing {t1:.2} s a second (four times finer {t2:.1}), listening {heard:.3}; off by {:.1} dB in harmonics 1-12, {:.1} in 13-24, {:.1} in 25-60", spec.name, want.rpm, off(0, 12), off(12, 24), off(24, 60));
        }
    }
}
