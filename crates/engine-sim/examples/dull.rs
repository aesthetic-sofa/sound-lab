//! What an engine run in coarse steps lacks of one run in full ones, by
//! frequency, at its exhaust and at its inlet: `dull <steps a sample>
//! <engine file>...`. Where `listen::DULL` and `listen::STIFLED` (what the
//! notes lack, dB) and `listen::HISS` (how loud the turbulence is that
//! coarse steps lose, against what the engine tells of it, dB) come from.
use engine_sim::engine::{Take, Want};
use engine_sim::gas::Real;
use engine_sim::listen::Lost;
use engine_sim::measure::{each, lines, steady};
use engine_sim::spec::Spec;

const BANDS: [f64; 13] = [350.0, 500.0, 700.0, 1000.0, 1400.0, 2000.0, 2800.0, 4000.0, 5600.0, 8000.0, 11_200.0, 16_000.0, 20_000.0];

/// Of the exhaust, of the turbulence told of it, heard as it is, and of the
/// inlet: by band, the notes' power and the noise's.
fn bands<T: Real>(spec: &Spec, every: usize, want: Want) -> [Vec<[f64; 2]>; 3] {
    let (take, _): (Take, _) = steady::<T>(spec, every, want, 0.6, 24, 1);
    let told = Lost::new(spec, 9).again(&take.tail[0][3], &take.tail[0][4]);
    [&take.tail[0][0], &told, &take.inlet[0]].map(|flow| of(flow, &take.marks, want.rpm / 120.0))
}

fn of(flow: &[f32], marks: &[f64], each: f64) -> Vec<[f64; 2]> {
    let l = lines(flow, marks);
    BANDS.iter().map(|b| {
        let mut sum = [0.0; 2];
        for (k, (line, floor)) in l.line.iter().zip(&l.floor).enumerate() {
            let f = (k + 1) as f64 * each;
            if f > b / 1.19 && f < b * 1.19 {
                sum[0] += (0.5 * (line.0 * line.0 + line.1 * line.1) - floor / 8.0).max(0.0);
                sum[1] += 0.5 * floor;
            }
        }
        sum
    }).collect()
}

fn main() {
    let mut points = Vec::new();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let steps: usize = args[0].parse().unwrap();
    for file in &args[1..] {
        let spec = Spec::read(&std::fs::read_to_string(file).unwrap()).unwrap();
        for (share, pedal) in [(0.9, 1.0), (0.7, 1.0), (0.7, 0.0)] {
            points.push((spec.clone(), Want { rpm: share * spec.running.limit, pedal, fuel: 1.0 }));
        }
    }
    let db = |v: f64| 10.0 * v.max(1e-30).log10();
    let rows = each(&points, 9, |(spec, want)| {
        let (fine, rough) = (bands::<f64>(spec, 8, *want), if steps == 1 { bands::<f32>(spec, 1, *want) } else { bands::<f64>(spec, steps, *want) });
        [0, 2].map(|end| {
            let (fine, rough, told) = (&fine[end], &rough[end], &fine[1]);
            // (Notes lost in the noise say nothing.)
            let clear = |x: &[f64; 2]| x[0] > 0.1 * x[1];
            let notes = |over: f64, of: f64, both: bool| both.then(|| db(over / of.max(1e-30)));
            [
                fine.iter().zip(rough).map(|(f, r)| notes(f[0], r[0], clear(f) && clear(r))).collect::<Vec<Option<f64>>>(),
                fine.iter().zip(told).map(|(f, t)| Some(db(f[1] / t[1].max(1e-30)))).collect(),
                fine.iter().zip(rough).map(|(f, r)| Some(db(r[1] / f[1].max(1e-30)))).collect(),
                fine.iter().map(|f| notes(f[0], f[1], clear(f))).collect(),
            ]
        })
    });
    for (end, place) in ["AT THE EXHAUST", "AT THE INLET"].into_iter().enumerate() {
        println!("{place:30}{}", BANDS.map(|b| format!("{b:7.0}")).concat());
        for (k, what) in ["notes lacking", "noise against told", "noise it has", "notes over noise"].into_iter().enumerate() {
            if (end, k) == (1, 1) {
                continue;
            }
            println!("{what}");
            for ((spec, want), r) in points.iter().zip(&rows) {
                println!("{:30}{}", format!("{:.0} {} {}", want.rpm, want.pedal, spec.name), r[end][k].iter().map(|v| v.map_or("      .".into(), |v| format!("{v:7.1}"))).collect::<String>());
            }
            println!("{:30}{}", "  mean", (0..BANDS.len()).map(|b| {
                let all: Vec<f64> = rows.iter().filter_map(|r| r[end][k][b]).collect();
                if all.is_empty() { "      .".into() } else { format!("{:7.1}", all.iter().sum::<f64>() / all.len() as f64) }
            }).collect::<String>());
        }
    }
}
