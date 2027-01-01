//! How long a step takes: a cell of pipe, and each kind of end.
use engine_sim::ends::{drawn, opening, wall, Still};
use engine_sim::pipe::{air, Pipe, Side, Wall};
use std::time::Instant;

fn cells<T: engine_sim::gas::Real>(name: &str) {
    for cells in [20usize, 50, 200] {
        let mut pipe = Pipe::<T>::new(1.0, |_| 0.05, 1.0 / cells as f64, Wall { t: 900.0, friction: 1.0, heat: 1.0 }, air(1e5, 900.0));
        pipe.set(|x| (0.5, 30.0 * (20.0 * x).sin(), 1.5e5, 0.5));
        let dt = 0.5 * pipe.dx / pipe.fastest();
        let steps = 4_000_000 / cells;
        let start = Instant::now();
        for _ in 0..steps {
            pipe.predict(dt);
            for side in [Side::Start, Side::Finish] {
                let f = wall(pipe.face(side), pipe.bore(side));
                pipe.end(side, f);
            }
            pipe.correct(dt);
        }
        println!("{name}, {cells} cells: {:.1} ns a cell", start.elapsed().as_secs_f64() * 1e9 / (steps * cells) as f64);
    }
}

fn main() {
    cells::<f64>("double");
    cells::<f32>("single");
    let mut w = engine_sim::ends::Face { rho: 0.5, u: 60.0, p: 1.6e5, y: 1.0 };
    let n = 400_000;
    let mut sum = 0.0;
    let mut time = |name: &str, f: &mut dyn FnMut(engine_sim::ends::Face) -> f64| {
        let start = Instant::now();
        for k in 0..n {
            w.p = 1.6e5 + (k % 100) as f64 * 300.0;
            sum += f(w);
        }
        println!("{name}: {:.0} ns", start.elapsed().as_secs_f64() * 1e9 / n as f64);
    };
    time("wall", &mut |w| wall(w, 1e-3).p);
    time("out of the pipe", &mut |w| opening(w, 1e-3, 6e-4, Still { p: 1e5, t: 300.0, y: 0.0 }, 0.0, 1e-6).mass);
    time("into the pipe", &mut |w| opening(w, 1e-3, 6e-4, Still { p: 9e5, t: 1500.0, y: 1.0 }, 0.0, 1e-6).mass);
    time("drawn", &mut |w| drawn(w, 1e-3, 0.05).mass);
    println!("{sum:.1}");
}
