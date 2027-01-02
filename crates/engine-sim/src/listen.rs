//! What a microphone hears: each of the engine's sources from where it
//! is to where the microphone stands.
//!
//! An open end is a source as strong as its volume flow's change, and a
//! push as its thrust's; how it throws the sound about is Levine and
//! Schwinger's. Between source and microphone come the distance, the
//! car's body (Kurze and Anderson's rule for an edge), the air (ISO
//! 9613) and the ground's mirror image. All of that is one filter for
//! each source, of the least delay its loudness allows.
//!
//! What the pipes' equations do not hold is made here from what they
//! say: the jet's roar behind the tailpipe (Goldstein's rule, by the
//! stream's speed at the instant), the compressor's tones and rush (by
//! the shaft's speed) and the structure's ringing (from each cylinder's
//! pressure).

use crate::engine::{Take, RATE};
use crate::mouth::{A, B};
use crate::noise::{Dice, Eddies};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use crate::spec::Spec;

/// Speed of sound (m/s) and density (kg/m3) of the air about the car.
const C: f64 = 346.0;
const RHO: f64 = 1.184;

/// What the notes of an engine run a step a sample lack of one run in fine
/// steps, as they leave its exhaust (Hz, dB): the mean of some engines
/// behind a turbine, and of some without one (see `examples/dull.rs`).
const DULL: [&[(f64, f64)]; 2] = [
    &[(700.0, 0.0), (1000.0, 1.5), (1400.0, 4.5), (2000.0, 7.5), (2800.0, 9.0), (4000.0, 9.0), (16_000.0, 0.0)],
    &[(1000.0, 0.5), (1400.0, 1.5), (2000.0, 2.5), (2800.0, 6.0), (4000.0, 6.0), (8000.0, 4.0), (16_000.0, 0.0)],
];
/// And as they leave its inlet, without a compressor (behind one little
/// else than its own noise is heard up there).
const STIFLED: &[(f64, f64)] = &[(1000.0, 0.0), (1400.0, 1.5), (2000.0, 6.0), (2800.0, 10.0), (4000.0, 13.0), (5600.0, 12.0), (8000.0, 10.0), (11_200.0, 5.0), (16_000.0, 0.0)];

/// The turbulence an engine loses on the way through its coarse pipes:
/// noise as strong as the engine tells its own to be, and of eddies as quick
/// (`Lost`), this much louder (dB) as it leaves the exhaust. Of one run a
/// step a sample and of one run four; for each behind a turbine, and without
/// one.
const HISS: [[&[(f64, f64)]; 2]; 2] = [
    [
        &[(1000.0, 45.0), (1400.0, 60.5), (2000.0, 65.4), (2800.0, 69.3), (4000.0, 72.1), (5600.0, 74.0), (8000.0, 73.6), (11_200.0, 70.2), (16_000.0, 62.5), (20_000.0, 57.0)],
        &[(2000.0, 50.0), (2800.0, 70.0), (4000.0, 80.3), (5600.0, 84.3), (8000.0, 85.0), (11_200.0, 86.5), (16_000.0, 86.0), (20_000.0, 84.5)],
    ],
    [
        &[(2000.0, 50.0), (2800.0, 62.8), (4000.0, 67.0), (5600.0, 71.4), (8000.0, 73.0), (11_200.0, 70.2), (16_000.0, 62.5), (20_000.0, 57.0)],
        &[(4000.0, 50.0), (5600.0, 77.3), (8000.0, 80.0), (11_200.0, 84.3), (16_000.0, 85.5), (20_000.0, 84.5)],
    ],
];
/// A silencer's lets that much less of it out (dB).
const SILENCED: f64 = 10.0;

pub const SOURCES: [&str; 5] = ["exhaust", "jet", "inlet", "turbo", "structure"];

/// A microphone: where it is from the rear axle's middle on the ground (m:
/// forwards, left, up), how much of the sound the ground sends back, and
/// how loud each source is taken (dB; nought as it is).
#[derive(Clone, Debug, PartialEq)]
pub struct Mic {
    pub name: String,
    pub at: [f64; 3],
    pub ground: f64,
    pub gains: [f64; SOURCES.len()],
    /// Its own response: points of frequency (Hz) and gain (dB).
    pub response: Vec<(f64, f64)>,
    /// A recording's channel instead of a place.
    pub fitted: Option<Fitted>,
    /// No place either: a metre from every source at once, half way
    /// between ahead of it and beside it, with nothing about that sends
    /// sound back, shades it or takes any of it.
    pub ideal: bool,
}

/// What a recording's channel makes of the engine, where nobody knows its
/// microphones' places, or how they were mixed: a response to each source
/// (points of Hz and dB), and how much of each cylinder it has. Found by
/// laying the simulated engine against the recording.
///
/// In the jet's place stands all that lies between the recording's lines,
/// whatever makes it (`noise` in the file): noise of each cylinder's own, as
/// strong as its blows are just then. In the 2026 recordings its share on the
/// pedal and off it is within 2 dB, as a jet's would not be.
///
/// A response says how loud, not when. In the recordings the harmonics'
/// phases are as if thrown by dice: the sound reaches such a microphone by
/// many ways round the car. So each source's is spread over `spread` (ms).
/// Which ways those are goes by the microphone's name, or by another's whose
/// ways it has (`ways`): a changed copy then differs in nothing else.
#[derive(Clone, Debug, PartialEq)]
pub struct Fitted {
    pub responses: [Vec<(f64, f64)>; SOURCES.len()],
    pub nearer: Vec<f64>,
    pub spread: f64,
    pub ways: String,
}

impl Default for Fitted {
    fn default() -> Self {
        Self { responses: Default::default(), nearer: Vec::new(), spread: 7.0, ways: String::new() }
    }
}

impl Mic {
    fn new(name: &str, at: [f64; 3], ground: f64) -> Self {
        Self { name: name.into(), at, ground, gains: [0.0; SOURCES.len()], response: Vec::new(), fitted: None, ideal: false }
    }

    /// How far it is from a source (m).
    fn from(&self, source: Place) -> f64 {
        if self.ideal { 1.0 } else { apart(source.at, self.at) }
    }

    /// The angle (rad) at which it lies from where a source faces.
    fn angle(&self, source: Place) -> f64 {
        if self.ideal { std::f64::consts::FRAC_PI_4 } else { source.angle(self.at) }
    }

    /// The places worth listening from, for an engine laid out so.
    pub fn places(spec: &Spec) -> Vec<Mic> {
        let p = &spec.place;
        vec![
            Mic::new("In front of the air inlet", [p.inlet_x + 1.5, 0.0, p.inlet_z + 0.1], 0.0),
            Mic::new("At the airbox", [p.inlet_x - 0.15, 0.15, p.inlet_z - 0.07], 0.0),
            Mic::new("Behind the exhaust", [p.tail_x - 0.9, p.tail_y + 0.6, p.tail_z + 0.35], 0.6),
            Mic::new("Beside the tailpipe's end", [p.tail_x + 0.1, p.tail_y + 0.14, p.tail_z + 0.05], 0.0),
            Mic::new("Trackside", [p.tail_x + 1.0, 8.0, 1.5], 0.9),
            Mic { ideal: true, ..Mic::new("Ideal", [0.0; 3], 0.0) },
        ]
    }

    /// Read a recording's channel from its file's text: `name = ...`, then
    /// for each source `exhaust = 100:-3 200:-1.5 ...` (Hz:dB; a source
    /// left out is not heard), and `nearer = 1 0.8 ...`, one a cylinder.
    /// A file with `at = forwards left up` (m) is a place instead, with
    /// `ground` and one `response` to all it hears; one with `ideal = 1`
    /// is the ideal one, with such a response.
    pub fn read(text: &str) -> Result<Mic, String> {
        let mut mic = Mic::new("", [0.0; 3], 0.0);
        let mut fitted = Fitted::default();
        let mut place = false;
        for (k, line) in text.lines().enumerate() {
            let line = line.split('#').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            let (key, value) = line.split_once('=').ok_or(format!("line {}: not a key = value: {line}", k + 1))?;
            let (key, value) = (key.trim(), value.trim());
            let number = |v: &str| v.parse::<f64>().ok().filter(|v| v.is_finite()).ok_or(format!("line {}: not a number: {v}", k + 1));
            if key == "name" {
                mic.name = value.to_string();
            } else if key == "spread" {
                fitted.spread = number(value)?.clamp(0.0, 20.0);
            } else if key == "ways" {
                fitted.ways = value.to_string();
            } else if key == "at" {
                let at = value.split_whitespace().map(number).collect::<Result<Vec<f64>, _>>()?;
                mic.at = at.try_into().map_err(|_| format!("line {}: a place needs three numbers", k + 1))?;
                place = true;
            } else if key == "ideal" {
                mic.ideal = number(value)? != 0.0;
                place |= mic.ideal;
            } else if key == "ground" {
                mic.ground = number(value)?.clamp(0.0, 1.0);
            } else if key == "nearer" {
                fitted.nearer = value.split_whitespace().map(number).collect::<Result<_, _>>()?;
            } else if let Some(source) = SOURCES.iter().position(|s| *s == if key == "noise" { "jet" } else { key }).or((key == "response").then_some(SOURCES.len())) {
                let points = value.split_whitespace().map(|p| {
                    let (f, db) = p.split_once(':').ok_or(format!("line {}: not Hz:dB: {p}", k + 1))?;
                    Ok((number(f)?, number(db)?))
                });
                let points: Vec<(f64, f64)> = points.collect::<Result<_, String>>()?;
                if points.iter().any(|p| p.0 <= 0.0) || points.windows(2).any(|w| w[0].0 >= w[1].0) {
                    return Err(format!("line {}: the frequencies must rise from over 0", k + 1));
                }
                *fitted.responses.get_mut(source).unwrap_or(&mut mic.response) = points;
            } else {
                return Err(format!("line {}: no such source: {key}", k + 1));
            }
        }
        mic.fitted = (!place).then_some(fitted);
        Ok(mic)
    }

    /// Its file's text, as `read` takes it.
    pub fn write(&self) -> String {
        let points = |p: &[(f64, f64)]| p.iter().map(|(f, db)| format!("{}:{}", (f * 10.0).round() / 10.0, (db * 100.0).round() / 100.0)).collect::<Vec<_>>().join(" ");
        let mut out = format!("name = {}\n", self.name);
        let Some(f) = &self.fitted else {
            out += &if self.ideal { "ideal = 1\n".to_string() } else { format!("at = {} {} {}\nground = {}\n", self.at[0], self.at[1], self.at[2], self.ground) };
            if !self.response.is_empty() {
                out += &format!("response = {}\n", points(&self.response));
            }
            return out;
        };
        for (source, response) in SOURCES.iter().zip(&f.responses).filter(|r| !r.1.is_empty()) {
            out += &format!("{} = {}\n", if *source == "jet" { "noise" } else { source }, points(response));
        }
        if !f.nearer.is_empty() {
            out += &format!("nearer = {}\n", f.nearer.iter().map(f64::to_string).collect::<Vec<_>>().join(" "));
        }
        out += &format!("spread = {}\n", f.spread);
        if !f.ways.is_empty() {
            out += &format!("ways = {}\n", f.ways);
        }
        out
    }
}

/// A complex number, for the few sums that need one.
#[derive(Clone, Copy, Debug)]
pub struct Turn(pub f64, pub f64);

impl Turn {
    fn times(self, o: Turn) -> Turn {
        Turn(self.0 * o.0 - self.1 * o.1, self.0 * o.1 + self.1 * o.0)
    }
    fn size(self) -> f64 {
        self.0.hypot(self.1)
    }
}

/// Fourier's transform in place, a power of two long.
pub fn fourier(x: &mut [Turn], back: bool) {
    let n = x.len();
    let bits = n.trailing_zeros();
    for i in 0..n {
        let j = i.reverse_bits() >> (usize::BITS - bits);
        if i < j {
            x.swap(i, j);
        }
    }
    let mut size = 2;
    while size <= n {
        let step = if back { 2.0 } else { -2.0 } * std::f64::consts::PI / size as f64;
        let turns: Vec<Turn> = (0..size / 2).map(|k| Turn((step * k as f64).cos(), (step * k as f64).sin())).collect();
        for block in x.chunks_mut(size) {
            let (a, b) = block.split_at_mut(size / 2);
            for k in 0..size / 2 {
                let v = b[k].times(turns[k]);
                (a[k], b[k]) = (Turn(a[k].0 + v.0, a[k].1 + v.1), Turn(a[k].0 - v.0, a[k].1 - v.1));
            }
        }
        size *= 2;
    }
    if back {
        x.iter_mut().for_each(|v| *v = Turn(v.0 / n as f64, v.1 / n as f64));
    }
}

/// The shortest filter (`taps` long) that is as loud as `gain` says at
/// each frequency (Hz): its spectrum's logarithm folded onto the past.
pub fn least(gain: impl Fn(f64) -> f64, taps: usize) -> Vec<f32> {
    let n = 8 * taps.next_power_of_two();
    let mut x: Vec<Turn> = (0..n).map(|k| Turn(gain(k.min(n - k) as f64 * RATE / n as f64).max(1e-6).ln(), 0.0)).collect();
    fourier(&mut x, true);
    for k in 1..n {
        let keep = if k < n / 2 { 2.0 } else if k == n / 2 { 1.0 } else { 0.0 };
        x[k] = Turn(x[k].0 * keep, 0.0);
    }
    x[0].1 = 0.0;
    fourier(&mut x, false);
    x.iter_mut().for_each(|v| *v = Turn(v.0.exp() * v.1.cos(), v.0.exp() * v.1.sin()));
    fourier(&mut x, true);
    // (The last eighth fades, so that what is cut off makes no step.)
    (0..taps).map(|k| { let left = (taps - k) as f64 / (taps as f64 / 8.0); (x[k].0 * left.min(1.0)) as f32 }).collect()
}

/// The scattered filters made so far: each takes a twentieth of a second,
/// and the live window makes its listeners anew while a slider moves.
static WAYS: Mutex<Option<HashMap<(u64, u64), Arc<Vec<f32>>>>> = Mutex::new(None);

/// Some of them, by their seeds, all at once.
fn scatter(lasts: f64, seeds: &[u64]) -> Vec<Arc<Vec<f32>>> {
    let held = |seed: &u64| WAYS.lock().ok()?.as_ref()?.get(&(lasts.to_bits(), *seed)).cloned();
    std::thread::scope(|s| {
        let made: Vec<_> = seeds.iter().map(|seed| match held(seed) { Some(way) => Ok(way), None => Err(s.spawn(move || Arc::new(scattered(lasts, *seed)))) }).collect();
        seeds.iter().zip(made).map(|(seed, way)| {
            let way = way.unwrap_or_else(|made| made.join().expect("only sums"));
            if let Ok(mut ways) = WAYS.lock() {
                ways.get_or_insert_with(HashMap::new).insert((lasts.to_bits(), *seed), way.clone());
            }
            way
        }).collect()
    })
}

/// A filter as loud at every frequency whose phases are thrown by dice:
/// what many ways of many lengths do to a sound. It dies by a third part of
/// itself every `lasts` ms or so.
fn scattered(lasts: f64, seed: u64) -> Vec<f32> {
    let tau = 1e-3 * lasts * RATE;
    let taps = ((3.5 * tau) as usize / 64 * 64).max(1);
    if taps < 64 {
        return vec![1.0];
    }
    let n = 4 * taps.next_power_of_two();
    let mut dice = Dice::new(seed);
    let mut x: Vec<Turn> = (0..n).map(|k| Turn(if k < taps { dice.normal() * (-(k as f64) / tau).exp() } else { 0.0 }, 0.0)).collect();
    // (To be both as loud everywhere and so short at once it is made the one and the other in turn, until it is both.)
    for _ in 0..40 {
        fourier(&mut x, false);
        x.iter_mut().for_each(|v| { let s = v.size().max(1e-12); *v = Turn(v.0 / s, v.1 / s) });
        fourier(&mut x, true);
        x.iter_mut().enumerate().for_each(|(k, v)| *v = Turn(if k < taps { v.0 } else { 0.0 }, 0.0));
    }
    x[..taps].iter().map(|v| v.0 as f32).collect()
}

/// A filter run over a signal that comes piece by piece.
struct Run {
    taps: Vec<f32>,
    past: Vec<f32>,
}

impl Run {
    fn new(mut taps: Vec<f32>) -> Self {
        taps.reverse();
        Self { past: vec![0.0; taps.len() - 1], taps }
    }

    /// Hold the sound that another filter of the same source has still to
    /// give.
    fn follow(&mut self, other: &Run) {
        let n = self.past.len().min(other.past.len());
        let (to, from) = (self.past.len() - n, other.past.len() - n);
        self.past[to..].copy_from_slice(&other.past[from..]);
    }

    fn add(&mut self, x: &[f32], onto: &mut [f32]) {
        let keep = self.past.len();
        self.past.extend_from_slice(x);
        for (k, o) in onto.iter_mut().enumerate() {
            *o += dot(&self.taps, &self.past[k..k + self.taps.len()]);
        }
        self.past.drain(..self.past.len() - keep);
    }
}

fn dot(a: &[f32], b: &[f32]) -> f32 {
    #[inline(always)]
    fn sum(a: &[f32], b: &[f32]) -> f32 {
        let mut s = [0.0f32; 16];
        let (ac, bc) = (a.chunks_exact(16), b.chunks_exact(16));
        let rest: f32 = ac.remainder().iter().zip(bc.remainder()).map(|(a, b)| a * b).sum();
        for (a, b) in ac.zip(bc) {
            for i in 0..16 {
                s[i] += a[i] * b[i];
            }
        }
        s.iter().sum::<f32>() + rest
    }
    #[cfg(target_arch = "x86_64")]
    {
        #[target_feature(enable = "avx2,fma")]
        unsafe fn wide(a: &[f32], b: &[f32]) -> f32 {
            sum(a, b)
        }
        if std::arch::is_x86_feature_detected!("avx2") && std::arch::is_x86_feature_detected!("fma") {
            // SAFETY: the processor has just been asked.
            return unsafe { wide(a, b) };
        }
    }
    sum(a, b)
}

/// An open end's reflection at s = j ka.
fn reflection(ka: f64) -> Turn {
    let up = Turn(1.0 - A[1] * ka * ka, A[0] * ka);
    let down = Turn(1.0 - B[1] * ka * ka, B[0] * ka - B[2] * ka * ka * ka);
    let d = down.0 * down.0 + down.1 * down.1;
    Turn(-(up.0 * down.0 + up.1 * down.1) / d, -(up.1 * down.0 - up.0 * down.1) / d)
}

/// How much louder than all about an open end of this `ka` is at an angle
/// (rad) from straight ahead of it, for one volume flow: twice as loud
/// ahead when the pipe is wide against the wave, and little behind.
pub fn thrown(ka: f64, angle: f64) -> f64 {
    /// Against straight ahead, every thirty degrees: a zero and three
    /// poles fitted to the exact pattern.
    const TABLE: [[f64; 4]; 7] = [
        [0.0, 0.0, 0.0, 0.0], [1.2022, 1.6576, 0.5307, 0.0506], [0.0, 1.2604, 0.4674, 0.1082], [0.0, 1.9089, 0.9658, 0.3578],
        [0.0, 2.1292, 1.2424, 0.4502], [0.0, 1.9857, 1.1831, 0.3644], [0.0, 1.6347, 0.8373, 0.1998],
    ];
    let ka = ka.min(6.0);
    let size = |c: [f64; 4]| Turn(1.0, c[0] * ka).size() / Turn(1.0 - c[2] * ka * ka, c[1] * ka - c[3] * ka * ka * ka).size();
    let x = angle.to_degrees().abs().min(179.99) / 30.0;
    let k = x as usize;
    let (a, b) = (size(TABLE[k]), size(TABLE[k + 1]));
    let r = reflection(ka);
    2.0 / Turn(1.0 - r.0, -r.1).size() * (a.ln() + (b.ln() - a.ln()) * (x - k as f64)).exp()
}

/// What the air takes (dB a metre) at 20 C and half its fill of water
/// (ISO 9613-1).
fn air(f: f64) -> f64 {
    let (oxygen, nitrogen) = (35_400.0, 332.0);
    let t: f64 = 293.15;
    8.686 * f * f * (1.84e-11 + 0.01275 * (-2239.1 / t).exp() / (oxygen + f * f / oxygen) + 0.1068 * (-3352.0 / t).exp() / (nitrogen + f * f / nitrogen))
}

/// What is left behind an edge that the way round is `longer` by (m; under
/// nought when the edge does not reach into the way): a body about 0.6 m
/// wide, which the long waves do not see.
fn shade(f: f64, longer: f64) -> f64 {
    let n = 2.0 * longer * f / C;
    let loss = if n > 0.0 {
        let x = (2.0 * std::f64::consts::PI * n).sqrt();
        5.0 + 20.0 * (x / x.tanh()).log10()
    } else {
        5.0 * (1.0 + n / 0.15).max(0.0)
    };
    let seen = (std::f64::consts::PI * f / C * 0.6).powi(2);
    10f64.powf(-(loss.min(24.0) * seen / (1.0 + seen)) / 20.0)
}

/// A source's place and the way it faces (forwards 1, backwards -1,
/// neither 0), and its opening's radius.
#[derive(Clone, Copy)]
struct Place {
    at: [f64; 3],
    faces: f64,
    radius: f64,
}

fn apart(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f64>().sqrt()
}

impl Place {
    /// The angle (rad) at which a microphone lies from where it faces.
    fn angle(&self, mic: [f64; 3]) -> f64 {
        let r = apart(self.at, mic).max(1e-6);
        ((mic[0] - self.at[0]) * self.faces / r).clamp(-1.0, 1.0).acos()
    }
}

/// The way from a source to a microphone as a filter, and how many
/// samples it takes.
fn way(spec: &Spec, from: Place, mic: &Mic, throws: bool, taps: usize, dull: &[(f64, f64)]) -> (Vec<f32>, f64) {
    let p = &spec.place;
    let edge = [p.cover_x, 0.0, p.cover_z];
    let ray = |from: Place, back: f64| {
        let r = mic.from(from);
        // (As close as it stands, it is no closer than the opening is wide.)
        let near = (r * r + 0.5 * from.radius * from.radius).sqrt();
        let angle = mic.angle(from);
        // The body's highest point between them: how far over or under the straight way it lies.
        let (lo, hi) = (from.at[0].min(mic.at[0]), from.at[0].max(mic.at[0]));
        let longer = if !mic.ideal && p.cover_z > 0.0 && edge[0] > lo + 0.05 && edge[0] < hi - 0.05 && mic.at[1].abs() < 1.5 {
            let along = (edge[0] - from.at[0]) / (mic.at[0] - from.at[0]);
            let height = from.at[2] + along * (mic.at[2] - from.at[2]);
            let over = edge[2] - height;
            let side = from.at[1] + along * (mic.at[1] - from.at[1]);
            let top = [edge[0], side, edge[2]];
            let round = apart(from.at, top) + apart(top, mic.at) - r;
            if over > 0.0 { Some(round) } else { Some(-round) }
        } else {
            None
        };
        let gain = move |f: f64| {
            let ka = 2.0 * std::f64::consts::PI * f / C * from.radius;
            let thrown = if throws { thrown(ka, angle) } else { 1.0 };
            let shade = longer.map_or(1.0, |l| shade(f, l));
            let ground = if back < 1.0 { back / (1.0 + (f / 4000.0).powi(2)).sqrt() } else { 1.0 };
            let edge = 1.0 / (1.0 + (f / 22_000.0).powi(16)).sqrt();
            thrown * shade * ground * edge * if mic.ideal { 1.0 } else { 10f64.powf(-air(f) * r / 20.0) } / (4.0 * std::f64::consts::PI * near)
        };
        (gain, r)
    };
    let own = |f: f64| respond(&mic.response, f) * respond(dull, f);
    let (straight, r) = ray(from, 1.0);
    let mut out = least(|f| straight(f) * own(f), taps);
    if mic.ground > 0.0 && !mic.ideal {
        let image = Place { at: [from.at[0], from.at[1], -from.at[2]], ..from };
        let (mirrored, far) = ray(image, mic.ground.min(0.999));
        let second = least(|f| mirrored(f) * own(f), taps);
        let late = (far - r) / C * RATE;
        let (whole, part) = (late.floor() as usize, late.fract() as f32);
        out.resize(taps + whole + 1, 0.0);
        for (k, v) in second.iter().enumerate() {
            out[k + whole] += v * (1.0 - part);
            out[k + whole + 1] += v * part;
        }
    }
    (out, r / C * RATE)
}

/// A response's gain at a frequency: its points joined on a logarithmic
/// scale, the last going on.
fn respond(points: &[(f64, f64)], f: f64) -> f64 {
    let Some(first) = points.first() else { return 1.0 };
    let db = if f <= first.0 {
        first.1
    } else {
        points.windows(2).find(|w| f <= w[1].0).map_or(points[points.len() - 1].1, |w| w[0].1 + (w[1].1 - w[0].1) * (f / w[0].0).ln() / (w[1].0 / w[0].0).ln())
    };
    10f64.powf(db / 20.0)
}

/// What is late by so many samples.
fn late(mut taps: Vec<f32>, samples: f64) -> Vec<f32> {
    let whole = samples.max(0.0).round() as usize;
    taps.splice(0..0, std::iter::repeat_n(0.0, whole));
    taps
}

/// How the structure rings at each cylinder's blows: the same modes for
/// all, each cylinder having its own share in each.
fn modes(spec: &Spec, cylinders: usize) -> Vec<Vec<f32>> {
    let s = &spec.structure;
    let (from, to) = (s.from.min(0.8 * s.to), s.to);
    let mut dice = Dice::new(77);
    let count = 28;
    let taps = 1536;
    let mut out = vec![vec![0.0f64; taps]; cylinders];
    for m in 0..count {
        let x = (m as f64 + 0.35 * dice.normal()) / (count - 1) as f64;
        let f = (0.6 * from * (2.2 * to / (0.6 * from)).powf(x)).clamp(40.0, 0.42 * RATE);
        let passes = 1.0 / ((1.0 + (from / f).powi(4)) * (1.0 + (f / to).powi(4))).sqrt();
        let damp = std::f64::consts::PI * f / s.ring;
        let common = 0.6 * dice.normal();
        for (k, out) in out.iter_mut().enumerate() {
            let share = (common + 0.8 * dice.normal()) * spec.layout.nearer[k] * passes * damp.sqrt();
            for (i, v) in out.iter_mut().enumerate() {
                let t = i as f64 / RATE;
                *v += share * (-damp * t).exp() * (2.0 * std::f64::consts::PI * f * t).sin();
            }
        }
    }
    let power: f64 = out.iter().flatten().map(|v| v * v).sum::<f64>() / cylinders as f64;
    let scale = 1.0 / power.sqrt().max(1e-12);
    out.into_iter().map(|v| v.into_iter().map(|v| (v * scale) as f32).collect()).collect()
}

/// Two filters one after the other.
fn both(a: &[f32], b: &[f32]) -> Vec<f32> {
    let mut out = vec![0.0; a.len() + b.len() - 1];
    for (i, a) in a.iter().enumerate() {
        if *a != 0.0 {
            out[i..i + b.len()].iter_mut().zip(b).for_each(|(o, b)| *o += a * b);
        }
    }
    out
}

/// White noise shaped as a jet's: a high-pass and two low-passes that
/// follow the peak (Tam's spectrum for the sides, within 1 dB).
struct Roar {
    dice: Dice,
    low: f64,
    a: f64,
    b: f64,
    speed: f64,
}

impl Roar {
    fn new(seed: u64) -> Self {
        Self { dice: Dice::new(seed), low: 0.0, a: 0.0, b: 0.0, speed: 0.0 }
    }

    /// A sample of unit strength, its peak at `f`.
    fn next(&mut self, f: f64) -> f64 {
        let coefficient = |f: f64| 1.0 - (-2.0 * std::f64::consts::PI * f.min(0.45 * RATE) / RATE).exp();
        let x = self.dice.normal();
        self.low += coefficient(0.150 * f) * (x - self.low);
        self.a += coefficient(3.46 * f) * (x - self.low - self.a);
        self.b += coefficient(12.95 * f) * (self.a - self.b);
        // (White noise has its power spread to half the rate; the spectrum's whole is 4.38 times its peak's.)
        self.b * (0.5 * RATE / (4.38 * f.min(0.25 * RATE))).sqrt()
    }
}

/// What a turbulent stream's own flow does at an open end: a share of it
/// that comes and goes with the eddies, which the end gives out as it does
/// the notes. Of eddies much smaller than the end as many push as pull.
struct Swirl {
    eddies: Eddies,
    low: f64,
    last: f64,
}

impl Swirl {
    fn new(seed: u64) -> Self {
        Self { eddies: Eddies::new(seed), low: 0.0, last: 0.0 }
    }

    /// The change (m3/s2) of that part of the flow of a stream at `u` (m/s)
    /// out of an end `d` (m) wide.
    fn next(&mut self, share: f64, u: f64, d: f64) -> f64 {
        let flow = share * u * 0.25 * std::f64::consts::PI * d * d * self.eddies.next(u, d, 1.0 / RATE);
        self.low += (1.0 - (-2.0 * std::f64::consts::PI * (3.0 * u.abs() / d).clamp(20.0, 0.3 * RATE) / RATE).exp()) * (flow - self.low);
        let change = (self.low - self.last) * RATE;
        self.last = self.low;
        change
    }
}

/// A band of noise about a frequency.
struct Band {
    dice: Dice,
    s: [f64; 2],
}

impl Band {
    fn new(seed: u64) -> Self {
        Self { dice: Dice::new(seed), s: [0.0; 2] }
    }

    fn next(&mut self, f: f64, sharp: f64) -> f64 {
        let g = (std::f64::consts::PI * (f / RATE).min(0.45)).tan();
        let k = 1.0 / sharp;
        let x = self.dice.normal();
        let band = (g * (x - self.s[1]) + self.s[0]) / (1.0 + g * (g + k));
        let low = self.s[1] + g * band;
        self.s = [2.0 * band - self.s[0], 2.0 * low - self.s[1]];
        // (As loud whatever its place and width.)
        band * k * (2.0 * sharp / (std::f64::consts::PI * g)).sqrt() * 0.8
    }
}

/// The turbulence an engine told of, made anew.
pub struct Lost {
    eddies: Eddies,
    /// Without a turbine on its way little of it is left over what its
    /// eddies are made of: what that holds back (found with
    /// `examples/dull.rs`, pedal down and up).
    bare: bool,
    slow: f64,
}

impl Lost {
    pub fn new(spec: &Spec, seed: u64) -> Self {
        Self { eddies: Eddies::new(seed), bare: !spec.turbocharged(), slow: 0.0 }
    }

    /// As `rough` (m3/s) as it was, its eddies passing as often (`pace`, Hz).
    pub fn again(&mut self, rough: &[f32], pace: &[f32]) -> Vec<f32> {
        rough.iter().zip(pace).map(|(rough, pace)| {
            let v = *rough as f64 * self.eddies.under(*pace as f64, 1.0 / RATE, 1.0);
            self.slow += (v - self.slow) * (1.0 - (-2.0 * std::f64::consts::PI * *pace as f64 / RATE).exp()).clamp(0.0, 1.0);
            if self.bare { self.slow as f32 } else { v as f32 }
        }).collect()
    }
}

/// What a microphone hears of an engine, piece by piece.
pub struct Listener {
    spec: Spec,
    gains: [f32; SOURCES.len()],
    /// For each tailpipe: the way of its sound, of its thrust's, of its
    /// jet's, its turbine's, its flow's swirls' and of what coarse steps
    /// have lost.
    tails: Vec<[Run; 6]>,
    hiss: Vec<Lost>,
    roars: Vec<Roar>,
    thrust: Vec<f64>,
    areas: Vec<f64>,
    inlet: Run,
    /// The way of the air's noise at the inlet's edge and of the whistle
    /// (each filter holds the past of one sound alone).
    edge: Run,
    mouth: Run,
    swirls: Vec<Swirl>,
    gulps: Swirl,
    /// A recording's channel: the turbine's tones go the whistle's way.
    one: bool,
    /// Each cylinder has noise of its own that goes with its blows, whose
    /// mean square this is; how near each is.
    blown: Vec<f64>,
    near: Vec<f32>,
    grain: Vec<Dice>,
    breath: Roar,
    block: Vec<Run>,
    rush: [Band; 2],
    /// Each of the compressor's tones, and the turbine's: its strength.
    tones: [Vec<f64>; 2],
    sways: [Vec<f64>; 2],
    turn: f64,
    dice: Dice,
}

impl Listener {
    /// A listener to an engine run `every` steps a sample. Coarse pipes dull
    /// what comes out of them and lose some of its turbulence, and both are
    /// given back (`DULL`, `HISS`): eight steps lose nothing that matters.
    pub fn new(spec: &Spec, mic: &Mic, seed: u64, every: usize) -> Self {
        let bare = if spec.turbocharged() { 0 } else { 1 };
        let dull = if every == 1 { DULL[bare] } else { &[] };
        let stifled = if every == 1 && bare == 1 { STIFLED } else { &[] };
        let coarse = every < 8;
        let quiet = if spec.tailpipe.silencer > 0.0 { SILENCED } else { 0.0 };
        let lost: Vec<(f64, f64)> = HISS[if every == 1 { 0 } else { 1 }][bare].iter().map(|p| (p.0, p.1 - quiet)).collect();
        // (What is lost comes from the valves: as late as it takes to go through the pipes.)
        let e = &spec.exhaust;
        let behind = 1e-3 * (e.primary + e.secondary + spec.tailpipe.length + if spec.turbocharged() { spec.turbo.volute } else { 0.0 }) / 700.0 * RATE;
        let p = &spec.place;
        let count = if spec.turbocharged() { 1 } else if (spec.tailpipe.pipes as usize) >= spec.banks() { spec.banks() } else { 1 };
        let places: Vec<Place> = (0..count)
            .map(|k| {
                // (Two pipes leave one on each side; four, two and two.)
                let side = if count == 1 { 0.0 } else { (1.0 - 2.0 * (k % 2) as f64) * 0.35 };
                Place { at: [p.tail_x, p.tail_y + side, p.tail_z], faces: -1.0, radius: 0.5e-3 * spec.tailpipe.mouth }
            })
            .collect();
        let inlet = Place { at: [p.inlet_x, 0.0, p.inlet_z], faces: 1.0, radius: 0.5e-3 * spec.plenum.mouth };
        let block = Place { at: [p.block_x, 0.0, p.block_z], faces: 0.0, radius: 0.5 };
        let taps = 768;
        let all: Vec<Place> = places.iter().copied().chain([inlet, block]).collect();
        let first = all.iter().map(|s| mic.from(*s) / C * RATE).fold(f64::MAX, f64::min);
        let fitted = mic.fitted.as_ref();
        // (Each source of each channel comes by ways of its own; the same ones every time.)
        let named = fitted.map(|f| &f.ways).filter(|w| !w.is_empty()).unwrap_or(&mic.name);
        let ways = named.bytes().fold(7u64, |h, b| h.wrapping_mul(131).wrapping_add(b as u64));
        let ways = fitted.map_or(Vec::new(), |f| scatter(f.spread, &(0..SOURCES.len() as u64).map(|k| ways.wrapping_add(k)).collect::<Vec<u64>>()));
        let heard = |f: &Fitted, source: usize, scale: f64, more: &[(f64, f64)]| -> Vec<f32> {
            let points = &f.responses[source];
            if points.is_empty() {
                return vec![0.0];
            }
            let loud = least(|f| scale * respond(points, f) * respond(more, f) / (1.0 + (f / 22_000.0).powi(16)).sqrt(), taps);
            both(&loud, &ways[source])
        };
        let path = |from: Place, throws: bool, dull: &[(f64, f64)]| {
            let (taps, samples) = way(spec, from, mic, throws, taps, dull);
            late(taps, samples - first)
        };
        let tails = places
            .iter()
            .map(|s| {
                if let Some(f) = fitted {
                    let hiss = if coarse { late(heard(f, 0, 1.0, &lost), behind) } else { vec![0.0] };
                    return [Run::new(heard(f, 0, 1.0, dull)), Run::new(vec![0.0]), Run::new(heard(f, 1, 1.0, &[])), Run::new(vec![0.0]), Run::new(vec![0.0]), Run::new(hiss)];
                }
                let tone = path(*s, true, dull);
                let push = (mic.angle(*s).cos() / C) as f32;
                let thrust = tone.iter().map(|v| v * push).collect();
                // (The jet's roar is made behind the end; of its pattern the half is taken.)
                let bare = path(*s, false, &[]);
                // (The swirls are made here, in steps that dull nothing.)
                let swirl = path(*s, true, &[]).iter().map(|v| v * RHO as f32).collect();
                let hiss = if coarse { late(path(*s, true, &lost).iter().map(|v| v * RHO as f32).collect(), behind) } else { vec![0.0] };
                [Run::new(tone.iter().map(|v| v * RHO as f32).collect()), Run::new(thrust), Run::new(bare.clone()), Run::new(bare), Run::new(swirl), Run::new(hiss)]
            })
            .collect();
        // (Of an engine with more cylinders than the one the channel was fitted with, the others are taken as the last
        // two of that one, a bank each: a guess.)
        let share = |k: usize| {
            let near = fitted.map_or(&[][..], |f| &f.nearer);
            match near.len() {
                0 => 1.0,
                1 => near[0] as f32,
                n => near[if k < n { k } else { n - 2 + (k - n) % 2 }] as f32,
            }
        };
        // (A fitted channel has its turbocharger's sound with its inlet's place unknown: one response for both ends.)
        // (What coarse pipes dull is the engine's flow alone.)
        let (drawn, whole, whistles) = match fitted {
            Some(f) => (heard(f, 2, 1.0, stifled), heard(f, 2, 1.0, &[]), heard(f, 3, 1.0, &[])),
            None => { let whole = path(inlet, true, &[]); (path(inlet, true, stifled), whole.clone(), whole) }
        };
        let to_block = match fitted {
            Some(f) => heard(f, 4, 1.0 / (4.0 * std::f64::consts::PI), &[]),
            None => path(block, false, &[]),
        };
        // (At a metre the structure's filter, of unit power, is as loud as the blows; the path is for a point.)
        let metre = (4.0 * std::f64::consts::PI) as f32;
        let body: Vec<f32> = to_block.iter().map(|v| v * metre).collect();
        let mut dice = Dice::new(4242);
        let mut tones = |blades: f64| -> Vec<f64> {
            let last = (2.0 * blades + 1.0) as usize;
            let raw: Vec<f64> = (1..=last).map(|m| { let m = m as f64; (-(m - blades).abs() / 1.5).exp() + 0.6 * (-(m - 2.0 * blades).abs() / 1.5).exp() + 0.16 * (0.2 + 0.8 * dice.even()) + if m == 1.0 { 0.35 } else { 0.0 } }).collect();
            let whole = raw.iter().map(|v| v * v).sum::<f64>().sqrt();
            raw.iter().map(|v| v / whole * std::f64::consts::SQRT_2).collect()
        };
        let tones = [tones(spec.turbo.blades), tones(spec.turbo.vanes)];
        let area = places[0].radius.powi(2) * std::f64::consts::PI;
        Self {
            gains: mic.gains.map(|g| 10f64.powf(g / 20.0) as f32),
            tails,
            hiss: (0..if coarse { count as u64 } else { 0 }).map(|k| Lost::new(spec, seed + 101 + 1000 * k)).collect(),
            roars: (0..count).map(|k| Roar::new(seed + 31 + k as u64)).collect(),
            thrust: vec![0.0; count],
            areas: vec![area; count],
            inlet: Run::new(drawn.iter().map(|v| v * RHO as f32).collect()),
            edge: Run::new(whole.iter().map(|v| v * metre).collect()),
            mouth: Run::new(whistles.iter().map(|v| v * metre).collect()),
            swirls: (0..count).map(|k| Swirl::new(seed + 81 + k as u64)).collect(),
            gulps: Swirl::new(seed + 91),
            one: fitted.is_some(),
            blown: vec![0.0; spec.cylinders()],
            near: (0..spec.cylinders()).map(share).collect(),
            grain: (0..spec.layout.fires.len() as u64).map(|k| Dice::new(seed + 71 + 1000 * k)).collect(),
            breath: Roar::new(seed + 41),
            block: if fitted.is_some() {
                vec![Run::new(body)]
            } else {
                modes(spec, spec.cylinders()).iter().map(|m| Run::new(both(m, &body))).collect()
            },
            rush: [Band::new(seed + 51), Band::new(seed + 52)],
            sways: [vec![0.0; tones[0].len()], vec![0.0; tones[1].len()]],
            tones,
            turn: 0.0,
            dice: Dice::new(seed + 61),
            spec: spec.clone(),
        }
    }

    /// Go on from where another listener to the same engine is, for when a
    /// number has changed in the midst of a run.
    pub fn follow(&mut self, other: &Listener) {
        for (a, b) in self.tails.iter_mut().zip(&other.tails) {
            a.iter_mut().zip(b).for_each(|(a, b)| a.follow(b));
        }
        self.inlet.follow(&other.inlet);
        self.mouth.follow(&other.mouth);
        self.edge.follow(&other.edge);
        if self.blown.len() == other.blown.len() {
            self.blown.clone_from(&other.blown);
        }
        self.block.iter_mut().zip(&other.block).for_each(|(a, b)| a.follow(b));
        if self.thrust.len() == other.thrust.len() {
            self.thrust.clone_from(&other.thrust);
        }
        if (0..2).all(|k| self.sways[k].len() == other.sways[k].len()) {
            self.sways.clone_from(&other.sways);
        }
        self.turn = other.turn;
    }

    /// The pressure (Pa) each source makes at the microphone from sample
    /// `from` of a take to its end: what comes after goes on from it.
    pub fn apart(&mut self, take: &Take, from: usize) -> [Vec<f32>; SOURCES.len()] {
        let n = take.len() - from;
        let mut out: [Vec<f32>; SOURCES.len()] = std::array::from_fn(|_| vec![0.0; n]);
        let db = |level: f64| 2e-5 * 10f64.powf(level / 20.0);
        let s = &self.spec;
        // The shaft's tones, the turbine's at the tailpipe.
        let full = crate::engine::full_speed(s);
        let (mut whistle, mut hum, mut breath) = (vec![0.0f32; n], vec![0.0f32; n], vec![0.0f32; n]);
        if s.turbocharged() {
            let (loud, low) = (db(s.whine.compressor), db(s.whine.turbine));
            let rush = db(s.whine.rush);
            for i in 0..n {
                let speed = take.shaft[0][from + i] as f64;
                let share = (speed / full).max(0.0);
                let strong = share.powi(4);
                self.turn = (self.turn + speed / RATE).rem_euclid(2.0 * std::f64::consts::PI);
                let first = speed / (2.0 * std::f64::consts::PI);
                if i % 64 == 0 {
                    for sways in &mut self.sways {
                        // (Each tone swells and fades, a few times a second.)
                        sways.iter_mut().for_each(|v| *v = 0.985 * *v + 0.06 * self.dice.normal());
                    }
                }
                let mut sum = [0.0; 2];
                for (k, sum) in sum.iter_mut().enumerate() {
                    for (m, (a, sway)) in self.tones[k].iter().zip(&self.sways[k]).enumerate() {
                        let m = (m + 1) as f64;
                        if m * first < 0.42 * RATE {
                            *sum += a * (1.0 + sway) * (self.turn * m + 1.7 * m * m).sin();
                        }
                    }
                }
                let wide = 0.8 * self.rush[0].next(1900.0, 0.7) + 0.6 * self.rush[1].next(0.5 * s.turbo.blades * first.max(50.0), 1.2);
                whistle[i] = (strong * (loud * sum[0] + rush * wide)) as f32;
                hum[i] = (strong * low * sum[1]) as f32;
            }
            if self.one {
                whistle.iter_mut().zip(&hum).for_each(|(w, h)| *w += h);
            }
            self.mouth.add(&whistle, &mut out[3]);
        }
        // The noise of each cylinder's burning: it lasts as long as that and its dying away, some 2 ms.
        // (So loud as is told when the blows are as hard as a turbocharged racing engine's at full load.)
        let scale = db(s.structure.level) / 170.0;
        let grains: Vec<Vec<f32>> = take.block.iter().zip(&mut self.blown).zip(&mut self.grain).map(|((blows, blown), dice)| {
            blows[from..].iter().map(|b| {
                *blown += ((*b as f64).powi(2) - *blown) / (0.002 * RATE);
                (dice.normal() * blown.sqrt() * scale) as f32
            }).collect()
        }).collect();
        // The tailpipes: the sound of the flow's change and of the thrust's, and the jet.
        for (k, tail) in self.tails.iter_mut().enumerate() {
            let [change, speed, heat, rough, pace] = &take.tail[k];
            tail[0].add(&change[from..], &mut out[0]);
            let area = self.areas[k];
            let (mut push, mut jet, mut swirl) = (vec![0.0f32; n], vec![0.0f32; n], vec![0.0f32; n]);
            let d = 2.0 * (area / std::f64::consts::PI).sqrt();
            for i in 0..n {
                // (The stream at the mouth, its flow counted at the air's pressure.)
                let (u, t) = ((speed[from + i] as f64).clamp(-700.0, 900.0), heat[from + i].max(200.0) as f64);
                let rho = 101_325.0 / (287.6 * t);
                let force = if u > 0.0 { rho * u * u * area } else { 0.0 };
                push[i] = ((force - self.thrust[k]) * RATE) as f32;
                self.thrust[k] = force;
                let roar = &mut self.roars[k];
                // (Eddies take the speed on as they are carried off.)
                let u = u.abs();
                roar.speed += (u - roar.speed) * (u.max(20.0) / (0.3 * d * RATE)).min(1.0);
                let m = roar.speed / C;
                let hot = 0.05 * ((t - 298.0) / 298.0).abs();
                let power = s.noise.jet * 8e-5 * std::f64::consts::FRAC_PI_8 * d * d * RHO * roar.speed.powi(3) * (m.powi(5) + hot * m.powi(3));
                swirl[i] = self.swirls[k].next(s.noise.mouth, u, d) as f32;
                jet[i] = (roar.next((0.5 * roar.speed / d).max(60.0)) * (power * RHO * C * 4.0 * std::f64::consts::PI).sqrt()) as f32;
            }
            if self.one {
                jet.fill(0.0);
                if k == 0 {
                    // (Of every cylinder alike: the noise of one alone would tick once a cycle.)
                    let near = (self.near.iter().map(|v| v * v).sum::<f32>() / self.near.len().max(1) as f32).sqrt() * 10f32.powf(s.noise.burning as f32 / 20.0);
                    for noise in &grains {
                        jet.iter_mut().zip(noise).for_each(|(j, v)| *j += v * near);
                    }
                }
            }
            tail[1].add(&push, &mut out[0]);
            tail[2].add(&jet, &mut out[1]);
            tail[4].add(&swirl, &mut out[1]);
            if let Some(hiss) = self.hiss.get_mut(k) {
                let lost = hiss.again(&rough[from..], &pace[from..]);
                tail[5].add(&lost, &mut out[0]);
            }
            if k == 0 && s.turbocharged() && !self.one {
                // (In the path's measure a source at a metre is 4 pi strong.)
                hum.iter_mut().for_each(|v| *v *= (4.0 * std::f64::consts::PI) as f32);
                tail[3].add(&hum, &mut out[3]);
            }
        }
        // The air inlet, and the noise of the air at its edge.
        let [change, speed] = &take.inlet;
        self.inlet.add(&change[from..], &mut out[2]);
        let (area, d) = (std::f64::consts::PI * (0.5e-3 * s.plenum.mouth).powi(2), 1e-3 * s.plenum.mouth);
        for (i, b) in breath.iter_mut().enumerate() {
            let u = (speed[from + i] as f64).abs().min(340.0);
            // (A push on the edge: power as the speed's sixth, a three thousandth of the stream's at the speed of sound.)
            let power = s.noise.inlet * 3e-4 * 0.5 * RHO * area * u.powi(3) * (u / C).powi(3);
            let rough = RHO / (4.0 * std::f64::consts::PI) * self.gulps.next(s.noise.airbox, u, d);
            *b = (rough + self.breath.next((1.0 * u / d).max(60.0)) * (power * RHO * C / (4.0 * std::f64::consts::PI)).sqrt()) as f32;
        }
        self.edge.add(&breath, &mut out[2]);
        // The structure.
        if self.one {
            // (One way for all the cylinders, each as loud as it is near.)
            let mut sum = vec![0.0f32; n];
            for (blows, near) in take.block.iter().zip(&self.near) {
                sum.iter_mut().zip(&blows[from..]).for_each(|(s, v)| *s += v * near * scale as f32);
            }
            self.block[0].add(&sum, &mut out[4]);
        } else {
            let rough = s.structure.rough as f32;
            for ((run, blows), noise) in self.block.iter_mut().zip(&take.block).zip(&grains) {
                let scaled: Vec<f32> = blows[from..].iter().zip(noise).map(|(v, n)| v * scale as f32 + rough * n).collect();
                run.add(&scaled, &mut out[4]);
            }
        }
        for (out, gain) in out.iter_mut().zip(self.gains) {
            out.iter_mut().for_each(|v| *v *= gain);
        }
        out
    }

    /// All of them together.
    pub fn hear(&mut self, take: &Take, from: usize) -> Vec<f32> {
        let [mut sum, rest @ ..] = self.apart(take, from);
        for r in rest {
            sum.iter_mut().zip(r).for_each(|(s, r)| *s += r);
        }
        sum
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_microphone_comes_back_from_its_file() {
        let fitted = Mic::read("name = b\nexhaust = 100:-20.5 10000:-20\nnoise = 200:3\nnearer = 1 0.5\nspread = 12\nways = a").expect("a microphone");
        assert_eq!(Mic::read(&fitted.write()), Ok(fitted));
        let place = Mic::read("name = c\nat = 1 -0.5 2\nground = 0.6\nresponse = 100:0 1000:-6").expect("a place");
        assert!(place.fitted.is_none() && place.at == [1.0, -0.5, 2.0]);
        assert_eq!(Mic::read(&place.write()), Ok(place));
        let ideal = Mic::read("name = d\nideal = 1").expect("the ideal one");
        assert!(ideal.ideal && ideal.fitted.is_none());
        assert_eq!(Mic::read(&ideal.write()), Ok(ideal));
    }

    #[test]
    fn the_ideal_microphone_colours_nothing_and_does_not_care_where_things_are() {
        let spec = Spec::read("name = a\n[layout]\nfires = 0 360\n[block]\nbore = 80\nstroke = 60\n[running]\nlimit = 9000").expect("an engine");
        let ideal = Mic::places(&spec).pop().expect("places");
        assert!(ideal.ideal);
        // A source that throws alike all about: as loud at a metre at every frequency, and at once.
        let from = Place { at: [1.0, 0.2, 0.3], faces: 0.0, radius: 0.0 };
        let (taps, late) = way(&spec, from, &ideal, false, 768, &[]);
        let mut x: Vec<Turn> = (0..1024).map(|k| Turn(taps.get(k).map_or(0.0, |v| *v as f64), 0.0)).collect();
        fourier(&mut x, false);
        for (k, v) in x.iter().enumerate().skip(1).take((16_000.0 / RATE * 1024.0) as usize) {
            let db = 20.0 * (v.size() * 4.0 * std::f64::consts::PI).log10();
            assert!(db.abs() < 0.1, "{db:.2} dB at {:.0} Hz", k as f64 * RATE / 1024.0);
        }
        let there = way(&spec, Place { at: [-3.0, 1.0, 0.9], ..from }, &ideal, false, 768, &[]);
        assert!(there.0 == taps && there.1 == late);
    }

    #[test]
    fn a_recordings_channel_hears_by_its_responses() {
        let mic = Mic::read("name = a\nexhaust = 100:-20 10000:-20 # flat\n\nnearer = 1 0.5").expect("a microphone");
        let spec = Spec::read("name = a\n[layout]\nfires = 0 360\n[block]\nbore = 80\nstroke = 60\n[running]\nlimit = 9000").expect("an engine");
        let n = 4096;
        let wave: Vec<f32> = (0..n).map(|k| (0.05 * k as f32).sin()).collect();
        let still = vec![0.0f32; n];
        let take = Take { every: 1, tail: vec![[wave.clone(), still.clone(), vec![300.0; n], still.clone(), still.clone()]], inlet: [wave.clone(), still.clone()], block: vec![wave.clone(), wave], shaft: [still.clone(), still.clone()], marks: vec![], rpm: still.clone(), pedal: still };
        let parts = Listener::new(&spec, &mic, 1, 8).apart(&take, 0);
        let rms = |v: &[f32]| (v[1000..].iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / (n - 1000) as f64).sqrt();
        assert!((rms(&parts[0]) - 0.1 * 0.5f64.sqrt()).abs() < 2e-3, "{}", rms(&parts[0]));
        assert!([2, 4].iter().all(|k| rms(&parts[*k]) == 0.0));
        assert!(Mic::read("exhaust = 200:1 100:1").is_err() && Mic::read("horn = 1:1").is_err());
    }

    #[test]
    fn in_pieces_it_sounds_as_in_one() {
        let spec = Spec::read("name = a\n[layout]\nfires = 0 360\n[block]\nbore = 80\nstroke = 60\n[running]\nlimit = 9000\n[turbo]\nboost = 1").expect("an engine");
        assert!(spec.turbocharged());
        let n = 8192;
        let wave = |a: f32, b: f32| -> Vec<f32> { (0..n).map(|k| a + b * (0.05 * k as f32).sin()).collect() };
        let take = |n: usize| {
            let cut = |x: Vec<f32>| x[..n].to_vec();
            Take { every: 1, tail: vec![[cut(wave(0.0, 9.0)), cut(wave(300.0, 50.0)), cut(wave(900.0, 0.0)), cut(wave(0.05, 0.02)), cut(wave(5000.0, 2000.0))]], inlet: [cut(wave(0.0, 1.0)), cut(wave(80.0, 5.0))], block: vec![cut(wave(0.0, 1.0)); 2], shaft: [cut(wave(9000.0, 0.0)), cut(wave(9000.0, 0.0))], marks: vec![], rpm: vec![0.0; n], pedal: vec![0.0; n] }
        };
        let fitted = Mic::read("name = a\nexhaust = 100:0\njet = 100:10\ninlet = 100:0\nturbo = 100:5\nstructure = 100:0").expect("a microphone");
        for mic in Mic::places(&spec).iter().take(1).chain([&fitted]) {
            let whole = Listener::new(&spec, mic, 1, 1).apart(&take(n), 0);
            let mut ear = Listener::new(&spec, mic, 1, 1);
            let mut pieces = ear.apart(&take(2048), 0);
            for (k, to) in [(1, 4096), (2, 8192)] {
                let next = ear.apart(&take(to), 2048 * k);
                pieces.iter_mut().zip(next).for_each(|(p, n)| p.extend(n));
            }
            for (k, (a, b)) in whole.iter().zip(&pieces).enumerate() {
                let most = a.iter().fold(0.0f32, |m, v| m.max(v.abs()));
                assert!(most > 0.0 && a.iter().zip(b).all(|(a, b)| (a - b).abs() <= 1e-4 * most), "{}, {}", mic.name, SOURCES[k]);
            }
        }
    }

    #[test]
    fn an_open_end_throws_the_sound_as_the_exact_theory_has_it() {
        // (On the axis the exact power gain is 1.935 at ka 1, 4.545 at 2, over a monopole of the same power; here
        // it is told against the volume flow: twice as loud for short waves, as loud for long ones.)
        assert!((thrown(0.01, 0.0) - 1.0).abs() < 0.02);
        for (ka, angle, db) in [(1.0, 90.0, -3.6), (1.0, 180.0, -3.2), (2.0, 90.0, -9.7), (2.0, 150.0, -11.7), (3.0, 180.0, -16.2)] {
            let got = 20.0 * (thrown(ka, f64::to_radians(angle)) / thrown(ka, 0.0)).log10();
            assert!((got - db).abs() < 0.6, "ka {ka} at {angle}: {got} against {db}");
        }
    }

    #[test]
    fn the_air_takes_what_the_norm_says() {
        for (f, db) in [(1000.0, 4.66e-3), (4000.0, 29.7e-3), (8000.0, 105e-3)] {
            assert!((air(f) / db - 1.0).abs() < 0.08, "{f}: {}", air(f));
        }
    }

    #[test]
    fn what_is_scattered_is_as_loud_everywhere_and_over_in_time() {
        let x = scattered(7.0, 5);
        let whole: f32 = x.iter().map(|v| v * v).sum();
        assert!((whole - 1.0).abs() < 0.05, "{whole}");
        // (Half of it in the first few milliseconds, none of it far over the rest.)
        let soon: f32 = x[..(0.01 * RATE) as usize].iter().map(|v| v * v).sum();
        assert!(soon > 0.5 * whole, "{soon}");
        let most = x.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(most < 0.4, "{most}");
        for f in [200.0, 1000.0, 4000.0, 12_000.0] {
            let (mut a, mut b) = (0.0, 0.0);
            for (k, v) in x.iter().enumerate() {
                let turn = 2.0 * std::f64::consts::PI * f * k as f64 / RATE;
                (a, b) = (a + *v as f64 * turn.cos(), b + *v as f64 * turn.sin());
            }
            let db = 10.0 * (a * a + b * b).log10();
            assert!(db.abs() < 2.0, "{f}: {db}");
        }
        assert_eq!(scattered(0.0, 5), vec![1.0]);
    }

    #[test]
    fn the_least_filter_is_as_loud_as_told() {
        let gain = |f: f64| 1.0 / (1.0 + (f / 2000.0).powi(2)).sqrt();
        let taps = least(gain, 512);
        for f in [200.0, 1000.0, 2000.0, 8000.0] {
            let (mut re, mut im) = (0.0, 0.0);
            for (k, t) in taps.iter().enumerate() {
                let a = 2.0 * std::f64::consts::PI * f * k as f64 / RATE;
                (re, im) = (re + *t as f64 * a.cos(), im + *t as f64 * a.sin());
            }
            assert!((re.hypot(im) / gain(f) - 1.0).abs() < 0.02, "{f}");
        }
        // And no filter of that loudness is sooner: most of it is at the start.
        let whole: f32 = taps.iter().map(|t| t * t).sum();
        assert!(taps[..32].iter().map(|t| t * t).sum::<f32>() > 0.95 * whole);
    }

    #[test]
    fn noise_is_as_strong_as_told_whatever_its_pitch() {
        for f in [300.0, 1500.0] {
            let mut roar = Roar::new(3);
            let mut band = Band::new(4);
            let (mut a, mut b) = (0.0, 0.0);
            for k in 0..200_000 {
                let (x, y) = (roar.next(f), band.next(f, 1.0));
                if k > 20_000 {
                    (a, b) = (a + x * x / 180_000.0, b + y * y / 180_000.0);
                }
            }
            assert!(a.sqrt() > 0.75 && a.sqrt() < 1.25, "roar at {f}: {}", a.sqrt());
            assert!(b.sqrt() > 0.6 && b.sqrt() < 1.4, "band at {f}: {}", b.sqrt());
        }
    }
}
