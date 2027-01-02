//! What share of its torque an engine gives at each pedal and speed.
//!
//!   loads <engine.txt>

use engine_sim::measure::Loads;
use engine_sim::spec::Spec;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args().nth(1).ok_or("loads <engine.txt>")?;
    let spec = Spec::read(&std::fs::read_to_string(path)?)?;
    let began = std::time::Instant::now();
    let loads = Loads::new(&spec);
    println!("in {:.1} s", began.elapsed().as_secs_f64());
    println!("rpm, then the load at a pedal of 0.02, 0.05, 0.1, 0.25, 0.5; then the pedal for a load of 0.1, 0.3, 0.5, 0.8");
    for k in 1..8 {
        let rpm = spec.running.limit * (0.3 + 0.09 * k as f64);
        let (at, needs): (Vec<String>, Vec<String>) = (
            [0.02, 0.05, 0.1, 0.25, 0.5].iter().map(|p| format!("{:.2}", loads.load(rpm, *p))).collect(),
            [0.1, 0.3, 0.5, 0.8].iter().map(|l| format!("{:.2}", loads.pedal(rpm, *l))).collect(),
        );
        println!("{rpm:6.0}  {}   {}", at.join(" "), needs.join(" "));
    }
    Ok(())
}
