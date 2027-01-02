//! What a turbocharger does along a lap: does its boost come back in time?
//!
//!   boosts <engine.txt> <lap.csv> [from s] [to s]

use engine_sim::engine::{Engine, RATE, Take};
use engine_sim::measure::{Loads, quick};
use engine_sim::render::Course;
use engine_sim::spec::Spec;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [engine, lap, ..] = &args[..] else { return Err("boosts <engine.txt> <lap.csv> [from s] [to s]".into()) };
    let at = |k: usize, or: f64| args.get(k).and_then(|v| v.parse().ok()).unwrap_or(or);
    let spec = Spec::read(&std::fs::read_to_string(engine)?)?;
    let asked = Course::read(&std::fs::read_to_string(lap)?)?.part(at(2, 0.0), at(3, 30.0));
    let course = asked.laid(|| Loads::new(&spec));
    quick();
    let mut e = Engine::<f32>::new(&spec, 1, 1);
    let first = course.at(0.0);
    e.set(first);
    e.hasten(true);
    e.run((1.2 * RATE) as usize, first, &mut Take::default());
    e.hasten(false);
    println!("t,rpm,asked,pedal,boost,back,shaft,torque,power,lambda");
    for k in 0..(course.seconds() / 0.005) as usize {
        let t = (k + 1) as f64 * 0.005;
        e.run((0.005 * RATE) as usize, course.at(t), &mut Take::default());
        if k % 10 == 0 {
            let (w, g) = (course.at(t), &e.gauges);
            println!("{t:.2},{:.0},{:.2},{:.2},{:.2},{:.2},{:.1},{:.0},{:.0},{:.2}", w.rpm, asked.at(t).pedal, w.pedal, g.boost, g.back, g.shaft, g.torque, g.power, g.lambda);
        }
    }
    Ok(())
}
