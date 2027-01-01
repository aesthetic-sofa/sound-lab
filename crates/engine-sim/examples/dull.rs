//! What an engine run a step a sample lacks of one run in full steps, by
//! frequency, at the exhaust and at the inlet: `dull <engine file>...`.
//! Where `listen::DULL` comes from.
use engine_sim::engine::{Engine, Take, Want, RATE};
use engine_sim::gas::Real;
use engine_sim::listen::{fourier, Turn};
use engine_sim::measure::{each, quick, settled};
use engine_sim::spec::Spec;

const BANDS: [f64; 12] = [350.0, 500.0, 700.0, 1000.0, 1400.0, 2000.0, 2800.0, 4000.0, 5600.0, 8000.0, 11_200.0, 16_000.0];

/// The power by band of what leaves the exhaust and what the inlet takes.
fn bands<T: Real>(spec: &Spec, every: usize, want: Want) -> [Vec<f64>; 2] {
    let mut e = Engine::<T>::new(spec, every, 1);
    e.set(want);
    e.follow(&settled(spec, want, 0.6, 1));
    e.run((0.08 * RATE) as usize, want, &mut Take::default());
    let mut take = Take::default();
    e.run(16_384, want, &mut take);
    [&take.tail[0][0], &take.inlet[0]].map(|x| {
        let n = x.len().min(16_384);
        let mut s: Vec<Turn> = (0..16_384).map(|i| Turn(if i < n { x[i] as f64 * (0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / n as f64).cos()) } else { 0.0 }, 0.0)).collect();
        fourier(&mut s, false);
        BANDS.iter().map(|b| {
            let at = |f: f64| (f * 16_384.0 / RATE) as usize;
            s[at(b / 1.19)..at(b * 1.19).min(8192)].iter().map(|v| v.0 * v.0 + v.1 * v.1).sum::<f64>()
        }).collect()
    })
}

fn main() {
    let mut points = Vec::new();
    for file in std::env::args().skip(1) {
        let spec = Spec::read(&std::fs::read_to_string(&file).unwrap()).unwrap();
        for (share, pedal) in [(0.9, 1.0), (0.7, 0.6)] {
            points.push((spec.clone(), Want { rpm: share * spec.running.limit, pedal, fuel: 1.0 }));
        }
    }
    println!("{:34}{}", "", BANDS.map(|b| format!("{b:7.0}")).concat());
    let rows = each(&points, 2, |(spec, want)| {
        quick();
        let (fine, rough) = (bands::<f64>(spec, 8, *want), bands::<f32>(spec, 1, *want));
        [0, 1].map(|k| fine[k].iter().zip(&rough[k]).map(|(f, r)| 10.0 * (r / f.max(1e-30)).max(1e-9).log10()).collect::<Vec<f64>>())
    });
    for k in 0..2 {
        for ((spec, want), r) in points.iter().zip(&rows) {
            println!("{:34}{}", format!("{} {:.0} {}", ["exhaust", "inlet"][k], want.rpm, spec.name).chars().take(33).collect::<String>(), r[k].iter().map(|v| format!("{v:7.1}")).collect::<String>());
        }
        println!("{:34}{}", "  mean", (0..BANDS.len()).map(|b| format!("{:7.1}", rows.iter().map(|r| r[k][b]).sum::<f64>() / rows.len() as f64)).collect::<String>());
    }
}
