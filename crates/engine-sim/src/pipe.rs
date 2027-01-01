//! A pipe: the unsteady flow of a compressible gas along one dimension,
//! with a bore that may change, friction and heat lost to the wall.
//!
//! Finite volumes, second order in space and time: the state's slope in
//! each cell is limited (the monotonized central one), carried half a step on (Hancock),
//! and what crosses each face is the HLLC solution of the jump there.
//! Mass, momentum and energy are kept to rounding; a wave steepens into
//! a shock by itself, as it does in a racing engine's exhaust.
//!
//! Each step is `predict` (every face inside the pipe, and the state the
//! gas arrives with at both ends), then the ends' fluxes from whatever
//! they open onto, then `correct`.

use crate::ends::{Face, Flux};
use crate::gas::{Gas, Real, R};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Start,
    Finish,
}

/// How the wall treats the gas.
#[derive(Clone, Copy, Debug)]
pub struct Wall {
    /// Its temperature (K).
    pub t: f64,
    /// Friction and heat against those of a smooth straight pipe.
    pub friction: f64,
    pub heat: f64,
}

pub struct Pipe<T: Real = f64> {
    /// Cells, and the length of each (m).
    pub n: usize,
    pub dx: f64,
    /// The bore's area at each face (n + 1), and each cell's mean.
    pub area: Vec<f64>,
    mid: Vec<f64>,
    face: Vec<T>,
    /// Of each cell: one over its mean area, one over its bore, and the
    /// bore's change across it for each m2.
    per_area: Vec<T>,
    per_bore: Vec<T>,
    flare: Vec<T>,
    pub wall: Wall,
    /// The state, with a cell beyond each end: density, speed, pressure,
    /// burnt share; and the temperature.
    rho: Vec<T>,
    u: Vec<T>,
    p: Vec<T>,
    y: Vec<T>,
    t: Vec<T>,
    /// The same as what is kept, for each m3.
    mass: Vec<T>,
    momentum: Vec<T>,
    energy: Vec<T>,
    burnt: Vec<T>,
    /// At each face: the state from the left and from the right, and
    /// what crosses (for each m2).
    left: [Vec<T>; 4],
    right: [Vec<T>; 4],
    flux: [Vec<T>; 4],
    ends: [Flux; 2],
}

/// The loops go over whole vectors of eight: what lies past the last cell
/// is reckoned too and never looked at.
const WIDE: usize = 8;

fn whole(n: usize) -> usize {
    n.div_ceil(WIDE) * WIDE
}

/// The limiter (van Leer's monotonized central one): the mean of two
/// slopes of one sign, no more than twice the smaller.
#[inline(always)]
fn limited<T: Real>(a: T, b: T) -> T {
    let (two, nought) = (T::of(2.0), T::of(0.0));
    let low = (two * a.min(b)).max(nought);
    let high = (two * a.max(b)).min(nought);
    (T::of(0.5) * (a + b)).min(low).max(high)
}

impl<T: Real> Pipe<T> {
    /// A pipe of `length` whose bore (diameter, m) at a place from 0 to 1
    /// along it is `bore`, in cells no longer than `cell`, full of gas at
    /// rest.
    pub fn new(length: f64, bore: impl Fn(f64) -> f64, cell: f64, wall: Wall, still: crate::ends::Still) -> Self {
        let n = ((length / cell).ceil() as usize).max(4);
        let dx = length / n as f64;
        let round = |d: f64| 0.25 * std::f64::consts::PI * d * d;
        let area: Vec<f64> = (0..=n).map(|k| round(bore(k as f64 / n as f64))).collect();
        let mid: Vec<f64> = area.windows(2).map(|a| (a[0] + a[1] + (a[0] * a[1]).sqrt()) / 3.0).collect();
        let many = |v: f64| vec![T::of(v); n + 2 + WIDE];
        // (The tables are as long as the loops; their last value goes on.)
        let long = |v: Vec<f64>| { let last = v[v.len() - 1]; v.iter().copied().chain(std::iter::repeat_n(last, 2 * WIDE)).map(T::of).collect::<Vec<T>>() };
        let g = Gas::<f64>::mix(still.y);
        let rho = still.p / (R * still.t);
        Self {
            n,
            dx,
            per_area: long(mid.iter().map(|a| 1.0 / a).collect()),
            per_bore: long(mid.iter().map(|a| (0.25 * std::f64::consts::PI / a).sqrt()).collect()),
            flare: long(area.windows(2).zip(&mid).map(|(a, m)| (a[1] - a[0]) / m).collect()),
            face: long(area.clone()),
            area,
            mid,
            wall,
            rho: many(rho),
            u: many(0.0),
            p: many(still.p),
            y: many(still.y),
            t: many(still.t),
            mass: many(rho),
            momentum: many(0.0),
            energy: many(rho * g.energy(still.t)),
            burnt: many(rho * still.y),
            left: std::array::from_fn(|_| many(0.0)),
            right: std::array::from_fn(|_| many(0.0)),
            flux: std::array::from_fn(|_| many(0.0)),
            ends: [Flux::default(); 2],
        }
    }

    /// Set the state cell by cell: density, speed, pressure, burnt share
    /// at the cell's middle (m from the start).
    pub fn set(&mut self, state: impl Fn(f64) -> (f64, f64, f64, f64)) {
        for i in 1..=self.n {
            let (rho, u, p, y) = state((i as f64 - 0.5) * self.dx);
            let g = Gas::<f64>::mix(y);
            let t = p / (rho * R);
            let of = T::of;
            (self.rho[i], self.u[i], self.p[i], self.y[i], self.t[i]) = (of(rho), of(u), of(p), of(y), of(t));
            (self.mass[i], self.momentum[i], self.energy[i], self.burnt[i]) = (of(rho), of(rho * u), of(rho * (g.energy(t) + 0.5 * u * u)), of(rho * y));
        }
    }

    /// Hold the gas another pipe of the same shape does, its cells' states
    /// joined by straight lines.
    pub fn follow<U: Real>(&mut self, other: &Pipe<U>) {
        let length = other.dx * other.n as f64;
        let share = length / (self.dx * self.n as f64);
        self.set(|x| {
            let at = (x * share / other.dx - 0.5).clamp(0.0, other.n as f64 - 1.0);
            let (k, part) = (at as usize, at.fract());
            let (a, b) = (other.cell(k), other.cell((k + 1).min(other.n - 1)));
            let mix = |a: f64, b: f64| a + (b - a) * part;
            (mix(a.0, b.0), mix(a.1, b.1), mix(a.2, b.2), mix(a.4, b.4))
        });
    }

    /// The state in cell `i` from 0: density, speed, pressure,
    /// temperature, burnt share.
    pub fn cell(&self, i: usize) -> (f64, f64, f64, f64, f64) {
        let i = i.min(self.n - 1) + 1;
        (self.rho[i].f64(), self.u[i].f64(), self.p[i].f64(), self.t[i].f64(), self.y[i].f64())
    }

    pub fn volume(&self) -> f64 {
        self.mid.iter().sum::<f64>() * self.dx
    }

    /// The mass and the energy in the pipe (kg, J).
    pub fn holds(&self) -> (f64, f64) {
        let sum = |v: &[T]| v[1..=self.n].iter().zip(&self.mid).map(|(v, a)| v.f64() * a * self.dx).sum();
        (sum(&self.mass), sum(&self.energy))
    }

    /// The fastest a signal moves in the pipe (m/s).
    pub fn fastest(&self) -> f64 {
        (1..=self.n).map(|i| (self.u[i].abs() + Gas::mix(self.y[i]).sound(self.t[i])).f64()).fold(0.0, f64::max)
    }

    /// Whether every cell holds a state that can be.
    pub fn sound(&self) -> bool {
        (1..=self.n).all(|i| { let (r, t) = (self.rho[i].f64(), self.t[i].f64()); r.is_finite() && r > 0.0 && t.is_finite() && t > 0.0 })
    }

    pub fn bore(&self, side: Side) -> f64 {
        match side {
            Side::Start => self.area[0],
            Side::Finish => self.area[self.n],
        }
    }

    /// The state the gas reaches an end with, after `predict`.
    pub fn face(&self, side: Side) -> Face {
        match side {
            Side::Start => Face { rho: self.right[0][0].f64(), u: -self.right[1][0].f64(), p: self.right[2][0].f64(), y: self.right[3][0].f64() },
            Side::Finish => Face { rho: self.left[0][self.n].f64(), u: self.left[1][self.n].f64(), p: self.left[2][self.n].f64(), y: self.left[3][self.n].f64() },
        }
    }

    /// Heat (J) set free in the gas, as much in every litre of it, but for
    /// what is as hot already as a flame gets: comes in with the next
    /// `correct`.
    pub fn warm(&mut self, heat: f64) {
        let each = T::of(heat / self.volume());
        for i in 1..=self.n {
            let gas = Gas::mix(self.y[i]);
            let most = self.rho[i] * (gas.energy(T::of(2500.0)) - gas.energy(self.t[i]));
            self.energy[i] = self.energy[i] + each.min(most).max(T::of(0.0));
        }
    }

    /// What goes out through an end in this step.
    pub fn end(&mut self, side: Side, flux: Flux) {
        self.ends[side as usize] = flux;
    }

    /// What went out through an end in the step last taken.
    pub fn went(&self, side: Side) -> Flux {
        self.ends[side as usize]
    }

    pub fn predict(&mut self, dt: f64) {
        #[cfg(target_arch = "x86_64")]
        if std::arch::is_x86_feature_detected!("avx2") && std::arch::is_x86_feature_detected!("fma") {
            // SAFETY: the processor has just been asked.
            unsafe { self.predict_wide(dt) };
            return;
        }
        self.predict_with(dt);
    }

    pub fn correct(&mut self, dt: f64) {
        #[cfg(target_arch = "x86_64")]
        if std::arch::is_x86_feature_detected!("avx2") && std::arch::is_x86_feature_detected!("fma") {
            // SAFETY: the processor has just been asked.
            unsafe { self.correct_wide(dt) };
            return;
        }
        self.correct_with(dt);
    }

    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2,fma")]
    unsafe fn predict_wide(&mut self, dt: f64) {
        self.predict_with(dt);
    }

    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2,fma")]
    unsafe fn correct_wide(&mut self, dt: f64) {
        self.correct_with(dt);
    }

    #[inline(always)]
    fn predict_with(&mut self, dt: f64) {
        let n = self.n;
        // The cells beyond the ends go on as the last two do; not past what can be.
        for v in [&mut self.rho, &mut self.u, &mut self.p, &mut self.y, &mut self.t] {
            v[0] = v[1] + (v[1] - v[2]);
            v[n + 1] = v[n] + (v[n] - v[n - 1]);
        }
        let half = T::of(0.5);
        for (at, by) in [(0, 1), (n + 1, n)] {
            if self.rho[at] < half * self.rho[by] || self.p[at] < half * self.p[by] || !(T::of(0.0)..=T::of(1.0)).contains(&self.y[at]) {
                (self.rho[at], self.u[at], self.p[at], self.y[at], self.t[at]) = (self.rho[by], self.u[by], self.p[by], self.y[by], self.t[by]);
            }
        }
        let (part, fifth) = (T::of(0.5 * dt / self.dx), T::of(0.2));
        if size_of::<T>() == 4 {
            self.reach::<8>(part, fifth);
            self.cross::<8>();
        } else {
            self.reach::<4>(part, fifth);
            self.cross::<4>();
        }
    }

    /// Each cell's state at its two faces, half a step on.
    #[inline(always)]
    fn reach<const W: usize>(&mut self, part: T, fifth: T) {
        let half = T::of(0.5);
        let m = whole(self.n);
        for from in (0..m).step_by(W) {
            let (r0, r1, r2): ([T; W], [T; W], [T; W]) = (some(&self.rho, from), some(&self.rho, from + 1), some(&self.rho, from + 2));
            let (u0, u1, u2): ([T; W], [T; W], [T; W]) = (some(&self.u, from), some(&self.u, from + 1), some(&self.u, from + 2));
            let (p0, p1, p2): ([T; W], [T; W], [T; W]) = (some(&self.p, from), some(&self.p, from + 1), some(&self.p, from + 2));
            let (y0, y1, y2): ([T; W], [T; W], [T; W]) = (some(&self.y, from), some(&self.y, from + 1), some(&self.y, from + 2));
            let (t, flare): ([T; W], [T; W]) = (some(&self.t, from + 1), some(&self.flare, from));
            let (mut left, mut right) = ([[T::of(0.0); W]; 4], [[T::of(0.0); W]; 4]);
            for i in 0..W {
                let (rc, uc, pc, yc) = (r1[i], u1[i], p1[i], y1[i]);
                let dr = limited(rc - r0[i], r2[i] - rc);
                let du = limited(uc - u0[i], u2[i] - uc);
                let dp = limited(pc - p0[i], p2[i] - pc);
                let dy = limited(yc - y0[i], y2[i] - yc);
                let gamma = Gas::mix(yc).gamma(t[i]);
                // Half a step on, by the equations in these four (Euler's, the bore's change with them).
                let spread = du + uc * flare[i];
                let hr = rc - part * (uc * dr + rc * spread);
                let hu = uc - part * (uc * du + dp / rc);
                let hp = pc - part * (uc * dp + gamma * pc * spread);
                let hy = yc - part * uc * dy;
                // (A face may not be left emptier than a fifth of its cell.)
                left[0][i] = (hr + half * dr).max(fifth * rc);
                right[0][i] = (hr - half * dr).max(fifth * rc);
                left[1][i] = hu + half * du;
                right[1][i] = hu - half * du;
                left[2][i] = (hp + half * dp).max(fifth * pc);
                right[2][i] = (hp - half * dp).max(fifth * pc);
                left[3][i] = hy + half * dy;
                right[3][i] = hy - half * dy;
            }
            for k in 0..4 {
                self.left[k][from + 1..from + 1 + W].copy_from_slice(&left[k]);
                self.right[k][from..from + W].copy_from_slice(&right[k]);
            }
        }
    }

    /// What crosses the faces between the cells.
    #[inline(always)]
    fn cross<const W: usize>(&mut self) {
        for from in (1..1 + whole(self.n - 1)).step_by(W) {
            let l: [[T; W]; 4] = [some(&self.left[0], from), some(&self.left[1], from), some(&self.left[2], from), some(&self.left[3], from)];
            let r: [[T; W]; 4] = [some(&self.right[0], from), some(&self.right[1], from), some(&self.right[2], from), some(&self.right[3], from)];
            let mut flux = [[T::of(0.0); W]; 4];
            for i in 0..W {
                let f = hllc([l[0][i], l[1][i], l[2][i], l[3][i]], [r[0][i], r[1][i], r[2][i], r[3][i]]);
                flux[0][i] = f[0];
                flux[1][i] = f[1];
                flux[2][i] = f[2];
                flux[3][i] = f[3];
            }
            for k in 0..4 {
                self.flux[k][from..from + W].copy_from_slice(&flux[k]);
            }
        }
    }

    #[inline(always)]
    fn correct_with(&mut self, dt: f64) {
        let n = self.n;
        // (The ends' fluxes count outwards and for the whole end.)
        let (a, b) = (self.ends[0], self.ends[1]);
        for (k, (s, f)) in [(-a.mass, b.mass), (a.momentum, b.momentum), (-a.energy, b.energy), (-a.burnt, b.burnt)].into_iter().enumerate() {
            self.flux[k][0] = T::of(s / self.area[0]);
            self.flux[k][n] = T::of(f / self.area[n]);
        }
        let m = whole(n);
        let (along, wall) = (T::of(dt / self.dx), self.wall);
        let take = Advance { m, along, rubs: T::of(dt * wall.friction * 2.0), warms: T::of(dt * wall.heat * 2.52), hot: T::of(wall.t) };
        let [f0, f1, f2, f3] = &self.flux;
        let single = size_of::<T>() == 4;
        if single {
            take.cells::<8>(
                [&self.face, &self.per_area, &self.per_bore],
                [f0, f1, f2, f3],
                [&self.right[2], &self.left[2][1..]],
                &mut self.mass[1..],
                &mut self.momentum[1..],
                &mut self.energy[1..],
                &mut self.burnt[1..],
                &mut self.rho[1..],
                &mut self.u[1..],
                &mut self.p[1..],
                &mut self.y[1..],
                &mut self.t[1..],
            );
        } else {
            take.cells::<4>(
                [&self.face, &self.per_area, &self.per_bore],
                [f0, f1, f2, f3],
                [&self.right[2], &self.left[2][1..]],
                &mut self.mass[1..],
                &mut self.momentum[1..],
                &mut self.energy[1..],
                &mut self.burnt[1..],
                &mut self.rho[1..],
                &mut self.u[1..],
                &mut self.p[1..],
                &mut self.y[1..],
                &mut self.t[1..],
            );
        }
    }
}

/// The numbers a step of all cells shares.
struct Advance<T> {
    m: usize,
    along: T,
    rubs: T,
    warms: T,
    hot: T,
}

impl<T: Real> Advance<T> {
    /// Each cell a step on by what crossed its faces.
    #[inline(always)]
    #[allow(clippy::too_many_arguments)]
    fn cells<const W: usize>(
        &self, [area, per_area, per_bore]: [&[T]; 3], [f0, f1, f2, f3]: [&[T]; 4], [pl, pr]: [&[T]; 2], mass: &mut [T], momentum: &mut [T], energy: &mut [T],
        burnt: &mut [T], rho: &mut [T], u: &mut [T], p: &mut [T], y: &mut [T], t: &mut [T],
    ) {
        let Self { m, along, rubs, warms, hot } = *self;
        for from in (0..m).step_by(W) {
            // (A vector of cells at a time, in lists of their own: only so does the compiler see that none lies over
            // another.)
            let (al8, ar8, per_area, per_bore) = (some::<T, W>(area, from), some::<T, W>(area, from + 1), some::<T, W>(per_area, from), some::<T, W>(per_bore, from));
            let (a0, a1, a2, a3) = (some::<T, W>(f0, from), some::<T, W>(f1, from), some::<T, W>(f2, from), some::<T, W>(f3, from));
            let (b0, b1, b2, b3) = (some::<T, W>(f0, from + 1), some::<T, W>(f1, from + 1), some::<T, W>(f2, from + 1), some::<T, W>(f3, from + 1));
            let (pl, pr) = (some::<T, W>(pl, from), some::<T, W>(pr, from));
            let (mut mass8, mut momentum8, mut energy8, mut burnt8) = (some::<T, W>(mass, from), some::<T, W>(momentum, from), some::<T, W>(energy, from), some::<T, W>(burnt, from));
            let (mut rho8, mut u8, mut p8, mut y8, mut t8) = (some::<T, W>(rho, from), some::<T, W>(u, from), some::<T, W>(p, from), some::<T, W>(y, from), some::<T, W>(t, from));
            for i in 0..W {
                let (al, ar) = (al8[i], ar8[i]);
                let k = along * per_area[i];
                // (The bore's change pushes with the pressure at the step's middle; gas at rest stays at rest.)
                let push = T::of(0.5) * (pl[i] + pr[i]) * (ar - al);
                // Friction and heat, from a turbulent flow's in a smooth pipe (Blasius, and Reynolds' analogy).
                // (Viscosity on a straight line: 1.8e-5 Pa s at 300 K, 4.3e-5 at 1000.)
                let speed = u8[i].abs();
                let mu = T::of(0.72e-5) + T::of(3.58e-8) * t8[i];
                let fanning = T::of(0.0791) * (mu * per_bore[i] / (rho8[i] * speed.max(T::of(1.0)))).sqrt().sqrt();
                let rub = rubs * fanning * per_bore[i] * speed;
                let warm = warms * fanning * per_bore[i] * speed.max(T::of(5.0)) * rho8[i] * Gas::mix(y8[i]).cp(t8[i]) * (hot - t8[i]);
                mass8[i] -= k * (b0[i] * ar - a0[i] * al);
                momentum8[i] -= k * (b1[i] * ar - a1[i] * al - push);
                energy8[i] -= k * (b2[i] * ar - a2[i] * al) - warm;
                burnt8[i] -= k * (b3[i] * ar - a3[i] * al);
                momentum8[i] *= T::of(1.0) / (T::of(1.0) + rub);
                // And back to speed, temperature and pressure.
                let r = mass8[i].max(T::of(1e-6));
                let each = T::of(1.0) / r;
                let v = momentum8[i] * each;
                let share = (burnt8[i] * each).max(T::of(0.0)).min(T::of(1.0));
                let temperature = Gas::mix(share).temperature(energy8[i] * each - T::of(0.5) * v * v, t8[i]).max(T::of(50.0));
                rho8[i] = r;
                u8[i] = v;
                y8[i] = share;
                t8[i] = temperature;
                p8[i] = r * T::of(R) * temperature;
            }
            for (to, of) in [(&mut *mass, mass8), (&mut *momentum, momentum8), (&mut *energy, energy8), (&mut *burnt, burnt8)] {
                to[from..from + W].copy_from_slice(&of);
            }
            for (to, of) in [(&mut *rho, rho8), (&mut *u, u8), (&mut *p, p8), (&mut *y, y8), (&mut *t, t8)] {
                to[from..from + W].copy_from_slice(&of);
            }
        }
    }
}

#[inline(always)]
fn some<T: Real, const W: usize>(v: &[T], from: usize) -> [T; W] {
    v[from..from + W].try_into().expect("as long")
}

/// What crosses a face between two states (density, speed, pressure,
/// burnt share), for each m2: mass, momentum, energy, burnt mass (Toro's
/// HLLC, with Davis's speeds).
#[inline(always)]
pub fn hllc<T: Real>(l: [T; 4], r: [T; 4]) -> [T; 4] {
    let (nought, half) = (T::of(0.0), T::of(0.5));
    let (gl, gr) = (Gas::mix(l[3]), Gas::mix(r[3]));
    let (wl, wr) = (l[2] / l[0], r[2] / r[0]);
    let (tl, tr) = (wl * T::of(1.0 / R), wr * T::of(1.0 / R));
    let cl = (gl.gamma(tl) * wl).sqrt();
    let cr = (gr.gamma(tr) * wr).sqrt();
    let sl = (l[1] - cl).min(r[1] - cr);
    let sr = (l[1] + cl).max(r[1] + cr);
    let (ml, mr) = (l[0] * (sl - l[1]), r[0] * (sr - r[1]));
    let s = (r[2] - l[2] + ml * l[1] - mr * r[1]) / (ml - mr);
    let (el, er) = (gl.energy(tl) + half * l[1] * l[1], gr.energy(tr) + half * r[1] * r[1]);
    // The side the contact leaves the face on, and its outer wave's speed towards the face (nought once past it).
    let of_left = s >= nought;
    let pick = |a: T, b: T| if of_left { a } else { b };
    let (rho, u, p, y, e, m) = (pick(l[0], r[0]), pick(l[1], r[1]), pick(l[2], r[2]), pick(l[3], r[3]), pick(el, er), pick(ml, mr));
    let outer = pick(sl, sr);
    let towards = pick(sl.min(nought), sr.max(nought));
    let star = m / (outer - s);
    let energy = e + (s - u) * (s + p / m);
    let flow = rho * u;
    [
        flow + towards * (star - rho),
        flow * u + p + towards * (star * s - flow),
        u * (rho * e + p) + towards * (star * energy - rho * e),
        flow * y + towards * (star * y - rho * y),
    ]
}

/// Air at rest.
pub fn air(p: f64, t: f64) -> crate::ends::Still {
    crate::ends::Still { p, t, y: 0.0 }
}
