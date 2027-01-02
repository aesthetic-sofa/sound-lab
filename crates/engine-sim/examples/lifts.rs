//! How a lift dies away at some microphones.
//!
//!   lifts <engine.txt> <microphone.txt>...

use engine_sim::listen::Mic;
use engine_sim::record::lifts;
use engine_sim::spec::Spec;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (engine, files) = args.split_first().ok_or("lifts <engine.txt> <microphone.txt>...")?;
    let spec = Spec::read(&std::fs::read_to_string(engine)?)?;
    let mics = files.iter().map(|f| Ok(Mic::read(&std::fs::read_to_string(f)?)?)).collect::<Result<Vec<Mic>, Box<dyn std::error::Error>>>()?;
    for (m, l) in mics.iter().zip(lifts(&spec, &mics, 4)) {
        println!("{:24} {:.1} dB louder, for {:.2} s", m.name, l.louder, l.lasts);
    }
    Ok(())
}
