//! The flow along a pipe against what is known of it exactly.

use engine_sim::ends::{opening, wall, Still};
use engine_sim::gas::{FRESH, R};
use engine_sim::pipe::{air, Pipe, Side, Wall};

const BARE: Wall = Wall { t: 300.0, friction: 0.0, heat: 0.0 };

/// Run a pipe for `time` with an end condition at each end.
fn run(pipe: &mut Pipe, time: f64, mut ends: impl FnMut(&mut Pipe, f64, f64)) {
    let mut t = 0.0;
    while t < time {
        let dt = (0.8 * pipe.dx / pipe.fastest()).min(time - t + 1e-15);
        pipe.predict(dt);
        ends(pipe, t, dt);
        pipe.correct(dt);
        t += dt;
    }
    assert!(pipe.sound());
}

fn closed(pipe: &mut Pipe, _: f64, _: f64) {
    for side in [Side::Start, Side::Finish] {
        let f = wall(pipe.face(side), pipe.bore(side));
        pipe.end(side, f);
    }
}

#[test]
fn a_burst_diaphragm_makes_the_shock_it_should() {
    // Air at 4 bar against air at 1, both at 300 K: the pressure between the waves and the shock's speed from the
    // exact solution for a constant gamma of 1.4 (p* = 1.8948 bar for the ratio 4, equal temperatures).
    let gamma: f64 = 1.4;
    let exact = {
        let c = (gamma * R * 300.0f64).sqrt();
        let (mut lo, mut hi) = (1e5, 4e5);
        for _ in 0..80 {
            let p: f64 = 0.5 * (lo + hi);
            let fan = 2.0 * c / (gamma - 1.0) * ((p / 4e5).powf((gamma - 1.0) / (2.0 * gamma)) - 1.0);
            let rho = 1e5 / (R * 300.0);
            let shock = (p - 1e5) * (2.0 / ((gamma + 1.0) * rho) / (p + (gamma - 1.0) / (gamma + 1.0) * 1e5)).sqrt();
            if fan + shock > 0.0 { hi = p } else { lo = p }
        }
        0.5 * (lo + hi)
    };
    let mut pipe = Pipe::<f64>::new(1.0, |_| 0.05, 0.0025, BARE, air(1e5, 300.0));
    pipe.set(|x| if x < 0.5 { (4e5 / (R * 300.0), 0.0, 4e5, 0.0) } else { (1e5 / (R * 300.0), 0.0, 1e5, 0.0) });
    run(&mut pipe, 7e-4, closed);
    let at = |x: f64| pipe.cell((x / pipe.dx) as usize);
    let (p, u) = (at(0.62).2, at(0.62).1);
    assert!((p / exact - 1.0).abs() < 0.01, "{p} against {exact}");
    // The shock stands where its speed has brought it.
    let c = (gamma * R * 300.0f64).sqrt();
    let speed = c * (1.0 + (gamma + 1.0) / (2.0 * gamma) * (exact / 1e5 - 1.0)).sqrt();
    let place = 0.5 + speed * 7e-4;
    let found = (0..pipe.n).rev().find(|i| pipe.cell(*i).2 > 0.5 * (1e5 + exact)).map(|i| (i as f64 + 1.0) * pipe.dx).unwrap_or(0.0);
    assert!((found - place).abs() < 0.008, "the shock at {found}, not {place} (gas behind it at {u} m/s)");
}

#[test]
fn nothing_is_lost_in_a_closed_pipe() {
    // A pipe that widens and narrows, a pressure wave running to and fro in it, half of it burnt gas.
    let mut pipe = Pipe::<f64>::new(0.8, |x| 0.04 + 0.03 * (6.0 * x).sin().powi(2), 0.005, BARE, air(1e5, 300.0));
    pipe.set(|x| if x < 0.3 { (0.9, 20.0, 2.5e5, 1.0) } else { (1.2, 0.0, 1e5, 0.0) });
    let before = pipe.holds();
    run(&mut pipe, 0.02, closed);
    let after = pipe.holds();
    assert!((after.0 / before.0 - 1.0).abs() < 1e-10, "mass {before:?} {after:?}");
    assert!((after.1 / before.1 - 1.0).abs() < 1e-10, "energy {before:?} {after:?}");
}

#[test]
fn gas_at_rest_stays_at_rest_in_a_bore_that_changes() {
    let mut pipe = Pipe::<f64>::new(0.5, |x| 0.03 + 0.05 * x * x, 0.005, BARE, air(1.3e5, 700.0));
    run(&mut pipe, 0.01, closed);
    let most = (0..pipe.n).map(|i| pipe.cell(i).1.abs()).fold(0.0, f64::max);
    assert!(most < 1e-6, "moving at {most} m/s");
}

/// The level of the sine at `f` in a signal sampled at `rate`.
fn line(x: &[f64], rate: f64, f: f64) -> f64 {
    let mean = x.iter().sum::<f64>() / x.len() as f64;
    let (mut re, mut im) = (0.0, 0.0);
    for (k, v) in x.iter().enumerate() {
        let w = 0.5 - 0.5 * (2.0 * std::f64::consts::PI * k as f64 / x.len() as f64).cos();
        let a = 2.0 * std::f64::consts::PI * f * k as f64 / rate;
        re += w * (v - mean) * a.cos();
        im += w * (v - mean) * a.sin();
    }
    (re * re + im * im).sqrt() / x.len() as f64
}

#[test]
fn a_pipe_open_at_one_end_sounds_its_odd_quarter_waves() {
    let length = 0.5;
    let c = FRESH.sound(300.0);
    let mut pipe = Pipe::<f64>::new(length, |_| 0.04, 0.005, BARE, air(1e5, 300.0));
    pipe.set(|x| {
        let p = 1e5 + 500.0 * (-((x - 0.1) / 0.03).powi(2)).exp();
        (p / (R * 300.0), 0.0, p, 0.0)
    });
    let rate = 200_000.0;
    let mut heard = Vec::new();
    for _ in 0..12_000 {
        let dt = 1.0 / rate;
        pipe.predict(dt);
        let f = wall(pipe.face(Side::Start), pipe.bore(Side::Start));
        pipe.end(Side::Start, f);
        let f = opening(pipe.face(Side::Finish), pipe.bore(Side::Finish), 1.0, Still { p: 1e5, t: 300.0, y: 0.0 }, 0.0, 1e-6);
        pipe.end(Side::Finish, f);
        pipe.correct(dt);
        heard.push(pipe.cell(0).2);
    }
    for quarter in [1.0, 3.0] {
        let said = quarter * c / (4.0 * length);
        let best = (0..400).map(|k| said * (0.9 + 0.0005 * k as f64)).max_by(|a, b| line(&heard, rate, *a).total_cmp(&line(&heard, rate, *b))).unwrap();
        assert!((best / said - 1.0).abs() < 0.01, "quarter {quarter}: {best:.1} Hz, not {said:.1}");
    }
}

#[test]
fn a_loud_wave_steepens_as_it_should() {
    // A sine of 0.1 bar sent along a pipe: where no shock has formed yet its second harmonic, for a distance x, is
    // (Fubini) J2(2 s) / s of the first's start, s = x / the distance a shock takes to form.
    let (length, f, loud) = (1.5, 400.0, 5_000.0);
    let c = FRESH.sound(300.0);
    let gamma = FRESH.gamma(300.0);
    let rho = 1e5 / (R * 300.0);
    let mut pipe = Pipe::<f64>::new(length, |_| 0.05, 0.005, BARE, air(1e5, 300.0));
    let rate = 200_000.0;
    let at = (1.0 / pipe.dx) as usize;
    let mut heard = Vec::new();
    for k in 0..2_000 {
        let (t, dt) = (k as f64 / rate, 1.0 / rate);
        pipe.predict(dt);
        let f0 = engine_sim::ends::driven(pipe.face(Side::Start), pipe.bore(Side::Start),
            pipe.bore(Side::Start) * loud / c * (2.0 * std::f64::consts::PI * f * t).sin().max(-1.0), 300.0, 0.0);
        pipe.end(Side::Start, f0);
        // (The far end: an opening as wide as the pipe onto what the pipe holds, far enough not to matter yet.)
        let w = wall(pipe.face(Side::Finish), pipe.bore(Side::Finish));
        pipe.end(Side::Finish, w);
        pipe.correct(dt);
        // (The first wave arrives after 1 / c, its echo after 2 / c.)
        if t > 1.0 / c + 2.5e-4 && heard.len() < (rate / f) as usize {
            heard.push(pipe.cell(at).2);
        }
    }
    let n = heard.len() as f64;
    let harmonic = |k: f64| {
        let (mut re, mut im) = (0.0, 0.0);
        for (i, v) in heard.iter().enumerate() {
            let a = 2.0 * std::f64::consts::PI * k * i as f64 / n;
            re += v * a.cos();
            im += v * a.sin();
        }
        2.0 * (re * re + im * im).sqrt() / n
    };
    let shock = 2.0 * rho * c * c * c / ((gamma + 1.0) * 2.0 * std::f64::consts::PI * f * loud);
    let s = (at as f64 + 0.5) * pipe.dx / shock;
    // J2(2s)/s and J1(s)*2/s by their series.
    let j = |n: i32, x: f64| (0..12).map(|m| { let fact = |k: i32| (1..=k).map(f64::from).product::<f64>(); (-1.0f64).powi(m) * (0.5 * x).powi(2 * m + n) / (fact(m) * fact(m + n)) }).sum::<f64>();
    let (first, second) = (2.0 * j(1, s) / s, j(2, 2.0 * s) / s);
    let (h1, h2) = (harmonic(1.0) / loud, harmonic(2.0) / loud);
    assert!((h1 / first - 1.0).abs() < 0.05, "first {h1:.3} against {first:.3}");
    assert!((h2 / second - 1.0).abs() < 0.12, "second {h2:.3} against {second:.3} (s = {s:.2})");
}

#[test]
fn finer_cells_come_nearer_at_second_order() {
    // A smooth wave let run for 1 ms, against the same with four times the cells.
    let go = |cells: f64| {
        let mut pipe = Pipe::<f64>::new(1.0, |_| 0.05, 1.0 / cells, BARE, air(1e5, 300.0));
        pipe.set(|x| {
            let p: f64 = 1e5 * (1.0 + 0.02 * (-((x - 0.4) / 0.08).powi(2)).exp());
            (1e5 / (R * 300.0) * (p / 1e5).powf(1.0 / 1.4), 0.0, p, 0.0)
        });
        run(&mut pipe, 1e-3, closed);
        (0..50).map(|k| { let per = cells as usize / 50; (0..per).map(|i| pipe.cell(k * per + i).2).sum::<f64>() / per as f64 }).collect::<Vec<f64>>()
    };
    let (fine, a, b) = (go(1600.0), go(100.0), go(200.0));
    let off = |v: &[f64]| v.iter().zip(&fine).map(|(x, y)| (x - y).abs()).sum::<f64>();
    let order = (off(&a) / off(&b)).log2();
    assert!(order > 1.6, "order {order:.2}");
}
