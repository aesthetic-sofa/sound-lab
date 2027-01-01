//! How loud each source is at each microphone, at a few working points:
//! `hear <engine> <every> <seconds> <folder or -> <rpm:pedal>...`.
use engine_sim::engine::{Engine, Take, Want, RATE};
use engine_sim::listen::{Listener, Mic, SOURCES};
use engine_sim::spec::Spec;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let spec = Spec::read(&std::fs::read_to_string(&a[0]).unwrap()).unwrap();
    let (every, seconds): (usize, f64) = (a[1].parse().unwrap(), a[2].parse().unwrap());
    let reports: Vec<String> = std::thread::scope(|s| {
        let hands: Vec<_> = a[4..].iter().map(|job| { let (spec, folder) = (&spec, &a[3]); s.spawn(move || {
            let (r, p) = job.split_once(':').unwrap();
            let want = Want { rpm: r.parse().unwrap(), pedal: p.parse().unwrap(), fuel: 1.0 };
            let mut coarse = Engine::<f64>::new(spec, 2, 1);
            coarse.set(want);
            coarse.run((0.9 * RATE) as usize, want, &mut Take::default());
            let mut e = Engine::<f64>::new(spec, every, 1);
            e.follow(&coarse);
            let mut take = Take::default();
            e.run((0.12 * RATE) as usize, want, &mut take);
            let from = take.len();
            e.run((seconds * RATE) as usize, want, &mut take);
            let g = e.gauges;
            let mut out = format!("{job}: {:.0} kW, boost {:.2} bar, fuel {:.1} kg/h, {:.0} K before the turbine\n", g.power, g.boost, g.fuel, g.before);
            for mic in Mic::places(spec) {
                let mut l = Listener::new(spec, &mic, 5, every);
                let parts = l.apart(&take, 0);
                let level = |v: &[f32]| 20.0 * ((v[from..].iter().map(|x| (*x as f64).powi(2)).sum::<f64>() / (v.len() - from) as f64).sqrt() / 2e-5).max(1e-9).log10();
                let sum: Vec<f32> = (0..take.len()).map(|i| parts.iter().map(|p| p[i]).sum()).collect();
                out += &format!("  {:28}", mic.name);
                for (name, p) in SOURCES.iter().zip(&parts) { out += &format!(" {name} {:5.1}", level(p)); }
                out += &format!("  all {:5.1} dB\n", level(&sum));
                if folder != "-" {
                    let most = sum[from..].iter().fold(0.0f32, |m, v| m.max(v.abs()));
                    engine_sim::wav::write(&format!("{folder}/{}_{}.wav", job.replace(':', "_"), mic.name.replace([' ', '\''], "_")), &[sum[from..].to_vec()], most / 0.9).unwrap();
                }
            }
            let rms: f64 = (take.block.iter().map(|b| b[from..].iter().map(|v| (*v as f64).powi(2)).sum::<f64>()).sum::<f64>() / (take.len() - from) as f64).sqrt();
            out += &format!("  blows {rms:.1} bar/ms\n");
            out
        }) }).collect();
        hands.into_iter().map(|h| h.join().unwrap()).collect()
    });
    reports.iter().for_each(|r| print!("{r}"));
}
