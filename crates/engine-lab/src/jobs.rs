//! What takes longer than a moment: runs in fine steps, recordings for the
//! sound pipeline, banks. One at a time, on a thread of its own.

use engine_sim::engine::{Take, RATE};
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
    /// A run's engine and what it gave out, to be heard again otherwise.
    pub made: Option<Made>,
}

#[derive(Clone)]
pub struct Made {
    pub what: String,
    pub spec: Arc<Spec>,
    take: Arc<Take>,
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
    /// (The microphones have the levels of the sources in them.)
    Run { name: String, what: String, spec: Arc<Spec>, course: Arc<Course>, mics: [Arc<Mic>; 2], every: usize },
    Again { name: String, made: Made, mics: [Arc<Mic>; 2] },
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
            Job::Run { name, .. } | Job::Again { name, .. } => name.clone(),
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
        Job::Run { name, what, spec, course, mics, every } => {
            let take = Arc::new(run(&spec, &course, every, progress).ok_or("Stopped.")?);
            listen(name, Made { what, spec, take }, &mics)
        }
        Job::Again { name, made, mics } => listen(name, made, &mics),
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

/// What two microphones hear of a run.
fn listen(name: String, made: Made, mics: &[Arc<Mic>; 2]) -> Result<Done, String> {
    // (Both ears at one microphone: heard once.)
    let same = mics[0] == mics[1];
    let both = heard(&made.spec, &mics.iter().take(if same { 1 } else { 2 }).map(|m| (**m).clone()).collect::<Vec<_>>(), &made.take);
    if both.iter().flatten().any(|v| !v.is_finite()) {
        return Err("The gas ran away with these numbers: nothing to hear.".to_string());
    }
    let mut both = both.into_iter().map(Arc::new);
    let Some(l) = both.next() else { return Err("No sound.".to_string()) };
    let r = both.next().unwrap_or_else(|| l.clone());
    Ok(Done::Clip(Clip { name, sound: [l, r], made: Some(made) }))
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
    Ok(Clip { name: format!("{name}, {from:.0} to {:.0} s", from + first.len() as f64 / rate), sound: [Arc::new(bring(first)), Arc::new(bring(channels.get(1).unwrap_or(first)))], made: None })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clip(job: Job) -> Clip {
        match work(job, &Progress::default()) {
            Ok(Done::Clip(c)) => c,
            Ok(Done::Said(s)) | Err(s) => panic!("{s}"),
        }
    }

    #[test]
    fn a_source_s_level_reaches_a_run_and_one_heard_again() {
        let spec = Arc::new(Spec::read("name = a\n[layout]\nfires = 0 240 480\n[block]\nbore = 80\nstroke = 60\n[running]\nlimit = 9000").expect("an engine"));
        let mic = Mic::read("name = a\nexhaust = 100:-20 10000:-20\nnoise = 100:40 10000:40").expect("a microphone");
        let mut quiet = mic.clone();
        quiet.gains[1] = -80.0;
        let run = |m: &Mic| {
            let m = Arc::new(m.clone());
            clip(Job::Run { name: String::new(), what: String::new(), spec: spec.clone(), course: Arc::new(Course::steady(6000.0, 1.0, 0.25)), mics: [m.clone(), m], every: 2 })
        };
        let loud = |c: &Clip| c.sound[0].iter().map(|v| f64::from(*v).powi(2)).sum::<f64>();
        let (with, without) = (run(&mic), run(&quiet));
        assert!(loud(&with) > 1.5 * loud(&without), "{} {}", loud(&with), loud(&without));
        let quiet = Arc::new(quiet);
        let again = clip(Job::Again { name: String::new(), made: with.made.expect("a run"), mics: [quiet.clone(), quiet] });
        assert!(again.sound[0] == without.sound[0]);
    }
}
