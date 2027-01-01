//! Writes what an engine's rooms and turbocharger do, a row a sample:
//! `trace <engine> <every> <rpm> <pedal> <skip s> <rows> <out.csv>`.
use engine_sim::engine::{Engine, Take, Want};
use engine_sim::spec::Spec;
use std::io::Write;
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let spec = Spec::read(&std::fs::read_to_string(&a[0]).unwrap()).unwrap();
    let mut e = Engine::<f64>::new(&spec, a[1].parse().unwrap(), 1);
    let want = Want { rpm: a[2].parse().unwrap(), pedal: a[3].parse().unwrap(), fuel: 1.0 };
    e.set(want);
    let mut take = Take::default();
    e.run((a[4].parse::<f64>().unwrap() * 48_000.0) as usize, want, &mut take);
    let mut out = std::io::BufWriter::new(std::fs::File::create(&a[6]).unwrap());
    let names: Vec<String> = e.state().iter().enumerate().flat_map(|(k, (n, v))| (0..v.len()).map(move |j| format!("{n}#{k}.{j}"))).collect();
    writeln!(out, "crank,{}", names.join(",").replace(' ', "")).unwrap();
    for _ in 0..a[5].parse::<usize>().unwrap() {
        e.run(1, want, &mut take);
        let row: Vec<String> = e.state().iter().flat_map(|(_, v)| v.iter().map(|x| format!("{x:.5}"))).collect();
        writeln!(out, "{:.3},{}", e.crank().to_degrees(), row.join(",")).unwrap();
    }
}
