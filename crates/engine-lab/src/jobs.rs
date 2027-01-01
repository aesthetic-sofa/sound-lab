//! What takes longer than a moment: runs in fine steps, recordings for the
//! sound pipeline, banks. One at a time, on a thread of its own.

use engine_sim::engine::RATE;
use engine_sim::listen::Mic;
use engine_sim::record::{record, Plan, Progress};
use engine_sim::render::{heard, run, Course};
use engine_sim::spec::Spec;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// A sound to listen to again: a run, or a part of a recording.
#[derive(Clone)]
pub struct Clip {
    pub name: String,
    /// Left and right, as loud as they were (Pa for a run).
    pub sound: [Arc<Vec<f32>>; 2],
}

impl Clip {
    pub fn seconds(&self) -> f64 {
        self.sound[0].len() as f64 / RATE
    }
}

/// What a bank is made of: an existing one and the lists it was made from,
/// and where the new one goes.
#[derive(Clone)]
pub struct Bank {
    pub old: String,
    pub engines: String,
    pub exhausts: String,
    pub new: String,
}

#[derive(Clone)]
pub enum Job {
    Run { name: String, spec: Arc<Spec>, course: Arc<Course>, mics: [Arc<Mic>; 2], every: usize },
    Record { spec: Arc<Spec>, engine: [Arc<Mic>; 2], exhaust: Arc<Mic>, every: usize, folder: String, bank: Option<Bank> },
}

pub struct Running {
    pub what: String,
    pub progress: Arc<Progress>,
    pub began: Instant,
    end: Arc<Mutex<Option<Result<Done, String>>>>,
}

pub enum Done {
    Clip(Clip),
    Said(String),
}

impl Running {
    pub fn start(job: Job, shown: impl Fn() + Send + 'static) -> Self {
        let progress = Arc::new(Progress::default());
        let end = Arc::new(Mutex::new(None));
        let what = match &job {
            Job::Run { name, .. } => name.clone(),
            Job::Record { folder, .. } => format!("Recording into {folder}"),
        };
        let (p, e) = (progress.clone(), end.clone());
        std::thread::spawn(move || {
            let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(job, &p))).unwrap_or_else(|_| Err("It broke off: see the console.".to_string()));
            if let Ok(mut e) = e.lock() {
                *e = Some(out);
            }
            shown();
        });
        Self { what, progress, began: Instant::now(), end }
    }

    /// Its result, once.
    pub fn done(&self) -> Option<Result<Done, String>> {
        self.end.lock().ok()?.take()
    }
}

fn work(job: Job, progress: &Progress) -> Result<Done, String> {
    match job {
        Job::Run { name, spec, course, mics, every } => {
            let take = run(&spec, &course, every, progress).ok_or("Stopped.")?;
            // (Both ears at one microphone: heard once.)
            let same = Arc::ptr_eq(&mics[0], &mics[1]);
            let both = heard(&spec, &mics.iter().take(if same { 1 } else { 2 }).map(|m| (**m).clone()).collect::<Vec<_>>(), &take);
            if both.iter().flatten().any(|v| !v.is_finite()) {
                return Err("The gas ran away with these numbers: nothing to hear.".to_string());
            }
            let mut both = both.into_iter().map(Arc::new);
            let Some(l) = both.next() else { return Err("No sound.".to_string()) };
            let r = both.next().unwrap_or_else(|| l.clone());
            Ok(Done::Clip(Clip { name, sound: [l, r] }))
        }
        Job::Record { spec, engine, exhaust, every, folder, bank } => {
            if folder.trim().is_empty() || folder.contains(char::is_whitespace) {
                return Err("The folder's path must have no spaces: the lists part their words at them.".to_string());
            }
            std::fs::create_dir_all(&folder).map_err(|e| format!("{folder}: {e}"))?;
            let mics = [(*engine[0]).clone(), (*engine[1]).clone(), (*exhaust).clone()];
            let plan = Plan::whole(&spec, every);
            let r = record(&spec, &mics, &plan, progress).ok_or("Stopped.")?;
            if r.sound.iter().flatten().any(|v| !v.is_finite()) {
                return Err("The gas ran away at some speed: nothing was written.".to_string());
            }
            let mut lists = Vec::new();
            for (name, which) in [("engine", vec![0, 1]), ("exhaust", vec![2])] {
                let line = r.write(&format!("{folder}/{name}.wav"), &which).map_err(|e| e.to_string())?;
                let list = format!("{folder}/{name}.txt");
                let who = which.iter().map(|k| mics[*k].name.as_str()).collect::<Vec<_>>().join(" and ");
                std::fs::write(&list, format!("# {}, simulated: {who}\n{line}\n", spec.name)).map_err(|e| e.to_string())?;
                lists.push(list);
            }
            std::fs::write(format!("{folder}/engine_file.txt"), spec.write()).map_err(|e| e.to_string())?;
            let Some(b) = bank else { return Ok(Done::Said(format!("Recorded: {} and {}.", lists[0], lists[1]))) };
            // (The pipeline's own program, built beside this one.)
            let program = std::env::current_exe().map_err(|e| e.to_string())?.with_file_name(if cfg!(windows) { "sound-lab.exe" } else { "sound-lab" });
            if !Path::new(&program).exists() {
                return Err(format!("Recorded, but {} is missing: cargo build --release makes it.", program.display()));
            }
            let out = std::process::Command::new(&program)
                .args(["simulated", &b.old, &b.engines, &b.exhausts, &lists[0], &lists[1], &b.new])
                .output()
                .map_err(|e| e.to_string())?;
            if !out.status.success() {
                return Err(format!("Recorded, but the bank failed: {}", String::from_utf8_lossy(&out.stderr).lines().last().unwrap_or("no reason given")));
            }
            Ok(Done::Said(format!("Bank written: {}.", b.new)))
        }
    }
}

/// A part of a recording as a clip, at the run's rate.
pub fn load(path: &str, from: f64, to: f64) -> Result<Clip, String> {
    let (channels, rate) = engine_sim::wav::read(path, from, to).map_err(|e| e.to_string())?;
    let first = channels.first().filter(|c| c.len() > 4).ok_or("Nothing of it lies between those times.")?;
    let n = ((first.len() - 3) as f64 * RATE / rate) as usize;
    let bring = |x: &Vec<f32>| -> Vec<f32> {
        if rate == RATE {
            return x.clone();
        }
        (0..n)
            .map(|k| {
                let t = k as f64 * rate / RATE + 1.0;
                let (i, t) = (t as usize, t.fract() as f32);
                let (a, b, c, d) = (x[i - 1], x[i], x[(i + 1).min(x.len() - 1)], x[(i + 2).min(x.len() - 1)]);
                b + 0.5 * t * (c - a + t * (2.0 * a - 5.0 * b + 4.0 * c - d + t * (3.0 * (b - c) + d - a)))
            })
            .collect()
    };
    let name = Path::new(path).file_stem().map_or(path.to_string(), |s| s.to_string_lossy().into_owned());
    Ok(Clip { name: format!("{name}, {from:.0} to {:.0} s", from + first.len() as f64 / rate), sound: [Arc::new(bring(first)), Arc::new(bring(channels.get(1).unwrap_or(first)))] })
}
