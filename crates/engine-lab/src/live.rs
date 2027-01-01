//! The engine running as it is listened to: one thread simulates it in
//! steps as coarse as the computer keeps up with, another makes of that
//! what the two microphones hear.

use crate::sound::{soft, Queue};
use engine_sim::engine::{Engine, Gauges, Take, Want, RATE};
use engine_sim::listen::{Listener, Mic, SOURCES};
use engine_sim::measure::quick;
use engine_sim::render::Course;
use engine_sim::spec::Spec;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

/// What turns the crank.
#[derive(Clone)]
pub enum Drive {
    /// A brake that holds the speed asked for.
    Held,
    /// Nothing: the engine revs out of gear as its torque lets it.
    Free,
    /// A run laid down before, over and over.
    Along(Arc<Course>),
}

#[derive(Clone)]
pub struct Controls {
    pub on: bool,
    pub spec: Arc<Spec>,
    /// The microphones at the left and the right ear.
    pub mics: [Arc<Mic>; 2],
    pub drive: Drive,
    pub rpm: f64,
    pub pedal: f64,
    /// How loud each source is taken (dB).
    pub gains: [f64; SOURCES.len()],
    /// Pa to full scale.
    pub scale: f32,
}

/// How much sound is kept for a look at it (samples).
pub const KEPT: usize = 1 << 16;

/// What the live engine shows.
#[derive(Clone, Default)]
pub struct Seen {
    pub gauges: Gauges,
    pub rpm: f64,
    pub pedal: f64,
    /// How long a second of sound takes to simulate (s).
    pub cost: f64,
    pub said: Option<String>,
    /// The left microphone's last sound (Pa), and where in it cycles begin.
    pub sound: Vec<f32>,
    pub marks: Vec<f64>,
}

pub struct Live {
    pub controls: Arc<Mutex<Controls>>,
    pub seen: Arc<Mutex<Seen>>,
    stop: Arc<AtomicBool>,
}

/// Samples simulated at a time, and how many are kept ahead of the card.
const CHUNK: usize = 240;
const AHEAD: usize = 3360;

/// Whether one engine's gas fits into the other's pipes.
fn alike(a: &Spec, b: &Spec) -> bool {
    a.layout.fires == b.layout.fires
        && a.layout.bank == b.layout.bank
        && a.turbocharged() == b.turbocharged()
        && a.tailpipe.pipes == b.tailpipe.pipes
        && a.turbo.entries == b.turbo.entries
        && (a.tailpipe.silencer > 0.0) == (b.tailpipe.silencer > 0.0)
}

impl Live {
    pub fn new(controls: Controls, queue: Arc<Queue>, shown: impl Fn() + Send + 'static) -> Self {
        let controls = Arc::new(Mutex::new(controls));
        let seen = Arc::new(Mutex::new(Seen::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let (give, get) = mpsc::sync_channel::<Take>(3);
        {
            let (controls, seen, stop, queue) = (controls.clone(), seen.clone(), stop.clone(), queue.clone());
            std::thread::spawn(move || simulate(&controls, &seen, &stop, &queue, &give));
        }
        {
            let (controls, seen) = (controls.clone(), seen.clone());
            std::thread::spawn(move || listen(&controls, &seen, &queue, &get, &shown));
        }
        Self { controls, seen, stop }
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn simulate(controls: &Mutex<Controls>, seen: &Mutex<Seen>, stop: &AtomicBool, queue: &Queue, give: &mpsc::SyncSender<Take>) {
    quick();
    let mut engine: Option<(Arc<Spec>, Engine<f32>)> = None;
    let (mut rpm, mut pedal, mut cut, mut push) = (0.0f64, 0.0f64, false, 0.0f64);
    let mut made = 0u64;
    let mut along = 0.0f64;
    let mut cost = 0.0f64;
    while !stop.load(Ordering::Relaxed) {
        let Ok(c) = controls.lock().map(|c| c.clone()) else { return };
        if !c.on {
            along = 0.0;
            std::thread::sleep(Duration::from_millis(30));
            continue;
        }
        let spec = &c.spec;
        if engine.as_ref().is_none_or(|e| !Arc::ptr_eq(&e.0, spec)) {
            // (Each with turbulence of its own: while a slider moves the same tenth of a second would be heard again.)
            made += 1;
            let mut new = Engine::<f32>::new(spec, 1, made);
            match &engine {
                Some((was, old)) if alike(was, spec) => {
                    new.follow(old);
                    new.set(Want { rpm, pedal, fuel: 1.0 });
                }
                _ => {
                    rpm = if rpm > 0.0 { rpm.clamp(spec.running.idle, spec.running.limit) } else { spec.running.idle };
                    new.set(Want { rpm, pedal, fuel: 1.0 });
                }
            }
            engine = Some((spec.clone(), new));
        }
        let Some((_, e)) = &mut engine else { continue };
        if queue.len() > AHEAD {
            std::thread::sleep(Duration::from_millis(1));
            continue;
        }
        let dt = CHUNK as f64 / RATE;
        let (limit, idle) = (spec.running.limit, spec.running.idle);
        let mut fuel = 1.0;
        match &c.drive {
            Drive::Held => {
                // (The brake takes the crank to another speed in its own time: no faster than the engine might by
                // itself, or it would be taken for a gear shift.)
                let most = limit * dt;
                rpm += (c.rpm - rpm).clamp(-most, most);
                pedal += (c.pedal - pedal).clamp(-20.0 * dt, 20.0 * dt);
            }
            Drive::Free => {
                // (An idling engine is kept from stalling with the pedal, a little and then as long as it takes.)
                let short = (idle - rpm) / idle;
                push = (push + 1.5 * short * dt).clamp(0.0, 0.25);
                let asked = c.pedal.max((push + 1.5 * short).clamp(0.0, 0.5));
                pedal += (asked - pedal).clamp(-20.0 * dt, 20.0 * dt);
                cut = if cut { rpm > limit - 0.012 * limit } else { rpm > limit };
                let turning = rpm * std::f64::consts::PI / 30.0 + e.gauges.torque * dt / spec.running.inertia;
                rpm = (turning * 30.0 / std::f64::consts::PI).clamp(0.5 * idle, 1.05 * limit);
            }
            Drive::Along(course) => {
                along += dt;
                if along > course.seconds() {
                    along = 0.0;
                }
                let want = course.at(along);
                let most = 15.0 * limit * dt;
                rpm += (want.rpm - rpm).clamp(-most, most);
                pedal = want.pedal;
            }
        }
        if cut {
            fuel = 0.0;
        }
        if !matches!(c.drive, Drive::Free) {
            cut = false;
        }
        let began = Instant::now();
        let mut take = Take::default();
        // (Numbers a slider can reach may break the gas; the window then says so and begins again.)
        let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| e.run(CHUNK, Want { rpm, pedal, fuel }, &mut take))).is_ok();
        cost += (began.elapsed().as_secs_f64() / dt - cost) * 0.02;
        let fell = !ran || !e.sound() || take.tail.iter().flat_map(|t| &t[0]).any(|v| !v.is_finite());
        if let Ok(mut s) = seen.lock() {
            (s.gauges, s.rpm, s.pedal, s.cost) = (e.gauges, rpm, pedal, cost);
            if fell {
                s.said = Some("The gas ran away with these numbers: started afresh. Undo the last change if it goes on.".to_string());
            }
        }
        if fell {
            engine = None;
            std::thread::sleep(Duration::from_millis(200));
            continue;
        }
        if give.send(take).is_err() {
            return;
        }
    }
}

fn listen(controls: &Mutex<Controls>, seen: &Mutex<Seen>, queue: &Queue, get: &mpsc::Receiver<Take>, shown: &dyn Fn()) {
    quick();
    type Ears = (Arc<Spec>, [Arc<Mic>; 2], Vec<Listener>);
    let mut ears: Option<Ears> = None;
    let mut count = 0usize;
    let mut made = 0u64;
    while let Ok(take) = get.recv() {
        let Ok(c) = controls.lock().map(|c| c.clone()) else { return };
        let same = ears.as_ref().is_some_and(|e| Arc::ptr_eq(&e.0, &c.spec) && (0..2).all(|k| Arc::ptr_eq(&e.1[k], &c.mics[k])));
        let mut fresh = false;
        if !same {
            // (Both ears at one microphone: heard once.)
            let many = if Arc::ptr_eq(&c.mics[0], &c.mics[1]) { 1 } else { 2 };
            made += 1;
            let mut new: Vec<Listener> = (0..many).map(|k| Listener::new(&c.spec, &c.mics[k], 1 + k as u64 + 10_000 * made, 1)).collect();
            match &ears {
                // (Only the engine's numbers are others: what was on its way goes on.)
                Some((_, mics, old)) if old.len() == many && (0..2).all(|k| mics[k].name == c.mics[k].name) => new.iter_mut().zip(old).for_each(|(a, b)| a.follow(b)),
                _ => fresh = true,
            }
            ears = Some((c.spec.clone(), c.mics.clone(), new));
        }
        let Some((_, _, listeners)) = &mut ears else { continue };
        let gains = c.gains.map(|g| 10f32.powf(g as f32 / 20.0));
        let n = take.len();
        let heard: Vec<Vec<f32>> = listeners
            .iter_mut()
            .map(|l| {
                let parts = l.apart(&take, 0);
                (0..n).map(|i| parts.iter().zip(gains).map(|(p, g)| p[i] * g).sum()).collect()
            })
            .collect();
        let mut out: Vec<Vec<f32>> = heard.iter().map(|h| h.iter().map(|v| soft(v * c.scale)).collect()).collect();
        if fresh {
            // (New filters start from silence: let in over the chunk.)
            out.iter_mut().for_each(|x| x.iter_mut().enumerate().for_each(|(i, v)| *v *= i as f32 / n as f32));
        }
        queue.put(&out[0], &out[out.len() - 1]);
        if let Ok(mut s) = seen.lock() {
            let at = s.sound.len() as f64;
            s.sound.extend(&heard[0]);
            s.marks.extend(take.marks.iter().map(|m| m + at));
            if s.sound.len() > KEPT + 8 * CHUNK {
                let over = s.sound.len() - KEPT;
                s.sound.drain(..over);
                s.marks.iter_mut().for_each(|m| *m -= over as f64);
                s.marks.retain(|m| *m >= 0.0);
            }
        }
        count += 1;
        if count % 8 == 0 {
            shown();
        }
    }
}
