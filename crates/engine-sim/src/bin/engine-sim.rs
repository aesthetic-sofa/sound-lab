//! The simulated engine from the command line.

use engine_sim::engine::{Take, Want};
use engine_sim::listen::{Listener, Mic};
use engine_sim::measure::{beside, each, hands, lines, settled, steady, K};
use engine_sim::record::{record, Plan, Progress};
use engine_sim::spec::Spec;
use std::collections::BTreeMap;
use std::sync::atomic::Ordering;

const HELP: &str = "engine-sim <command>

harmonics <points.txt> <out.bin> [steps a sample] [cycles] [settling s]
    each line of points.txt: <engine file> <rpm> <pedal 0 to 1>. For each, for each of its sources (the tailpipe's
    flow's change, the air inlet's, each cylinder's blows): harmonics 1 to 240 as real part, imaginary part and
    noise, 32-bit floats one after the other. How the engine does goes to standard output.
variants <points.txt> <out.bin> [cycles] [settling s] [settling s of the others]
    the same in coarse steps, for engines that differ a little: all go on from where the first file's engine has
    settled.
sources <points.txt> <microphone> <out.bin> [steps a sample: 8] [cycles: 16]
    the same numbers for what a microphone (a file, see `listen::Mic::read`) hears of each source: the exhaust, its
    jet (or the noise of a recording's channel), the air inlet, the turbocharger, the structure.
places <engine file>
    the microphones there are for an engine.
record <engine file> <folder> [steps a sample: 8] [microphone]...
    a recording for the sound pipeline: every speed from under idle to the limiter in steps of 2 %, at no load,
    half the torque it can give and all of it. A microphone is a place's number (see places), a recording's channel (a file), or two of them
    with a + between, which become one file's left and right. Left out: all the places. Each gives a sound file, a
    table of its cycles and a list that names both.
";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(e) = run(&args) {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

fn engine(path: &str) -> Result<Spec, String> {
    Spec::read(&std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?).map_err(|e| format!("{path}: {e}"))
}

type Points = (BTreeMap<String, Spec>, Vec<(String, Want)>);

/// Read a list of engines at speeds and pedals.
fn points(path: &str) -> Result<Points, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    let mut engines = BTreeMap::new();
    let mut points = Vec::new();
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let w: Vec<&str> = line.split_whitespace().collect();
        let [file, rpm, pedal] = w[..] else { return Err(format!("not an engine, a speed and a pedal: {line}")) };
        if !engines.contains_key(file) {
            engines.insert(file.to_string(), engine(file)?);
        }
        let of = |v: &str| v.parse::<f64>().map_err(|_| format!("{v} is not a number"));
        points.push((file.to_string(), Want { rpm: of(rpm)?, pedal: of(pedal)?, fuel: 1.0 }));
    }
    Ok((engines, points))
}

fn run(args: &[String]) -> Result<(), String> {
    let number = |k: usize, or: f64| args.get(k).map_or(Ok(or), |v| v.parse::<f64>().map_err(|_| format!("{v} is not a number")));
    match args.first().map(String::as_str) {
        Some(command @ ("harmonics" | "variants")) if args.len() >= 3 => {
            let (engines, points) = points(&args[1])?;
            let told = |take: &Take| {
                let mut out: Vec<f32> = Vec::new();
                for x in [&take.tail[0][0], &take.inlet[0]].into_iter().chain(&take.block) {
                    let l = lines(x, &take.marks);
                    for k in 0..K {
                        out.extend([l.line[k].0 as f32, l.line[k].1 as f32, l.floor[k] as f32]);
                    }
                }
                out
            };
            let done = if command == "harmonics" {
                let (every, cycles, settle) = (number(3, 2.0)? as usize, number(4, 12.0)? as usize, number(5, 0.6)?);
                each(&points, hands(), |(file, want)| {
                    let (take, g) = steady::<f64>(&engines[file], every, *want, settle, cycles, 1);
                    (told(&take), g)
                })
            } else {
                let (cycles, settle, other) = (number(3, 12.0)? as usize, number(4, 0.6)?, number(5, 0.15)?);
                let first = points.first().ok_or("no points")?.0.clone();
                let mut wants: Vec<Want> = Vec::new();
                for (_, w) in &points {
                    if !wants.iter().any(|o| o.rpm == w.rpm && o.pedal == w.pedal) {
                        wants.push(*w);
                    }
                }
                let bases = each(&wants, hands(), |w| settled(&engines[&first], *w, settle, 1));
                each(&points, hands(), |(file, want)| {
                    let base = wants.iter().position(|o| o.rpm == want.rpm && o.pedal == want.pedal).expect("each was settled");
                    let (take, g) = beside(&bases[base], &engines[file], *want, other, cycles, 1);
                    (told(&take), g)
                })
            };
            let mut bytes = Vec::new();
            for ((file, w), (out, g)) in points.iter().zip(&done) {
                out.iter().for_each(|v| bytes.extend(v.to_le_bytes()));
                println!("{file} {:.0} {:.2} kW {:.1} Nm {:.1} boost {:.2} back {:.2} peak {:.0} lambda {:.2} fuel {:.1} before {:.0} after {:.0} shaft {:.1} gate {:.2}", w.rpm, w.pedal, g.power, g.torque, g.boost, g.back, g.peak, g.lambda, g.fuel, g.before, g.after, g.shaft, g.gate);
            }
            std::fs::write(&args[2], bytes).map_err(|e| e.to_string())
        }
        Some("sources") if args.len() >= 4 => {
            let (engines, points) = points(&args[1])?;
            let mic = Mic::read(&std::fs::read_to_string(&args[2]).map_err(|e| format!("{}: {e}", args[2]))?).map_err(|e| format!("{}: {e}", args[2]))?;
            let (every, cycles) = (number(4, 8.0)? as usize, number(5, 16.0)? as usize);
            let done = each(&points, hands(), |(file, want)| {
                let (take, _) = steady::<f64>(&engines[file], every, *want, 0.6, cycles + 2, 1);
                let heard = Listener::new(&engines[file], &mic, 1, every).apart(&take, 0);
                // (The first cycles go to what was on its way to the microphone.)
                let marks: Vec<f64> = take.marks.iter().copied().filter(|m| *m > 900.0).collect();
                heard.iter().flat_map(|x| {
                    let l = lines(x, &marks);
                    (0..K).flat_map(move |k| [l.line[k].0 as f32, l.line[k].1 as f32, l.floor[k] as f32])
                }).collect::<Vec<f32>>()
            });
            let bytes: Vec<u8> = done.iter().flatten().flat_map(|v| v.to_le_bytes()).collect();
            std::fs::write(&args[3], bytes).map_err(|e| e.to_string())
        }
        Some("places") if args.len() >= 2 => {
            for (k, m) in Mic::places(&engine(&args[1])?).iter().enumerate() {
                println!("{}  {} ({:.2} m forwards, {:.2} left, {:.2} up from the rear axle on the ground)", k + 1, m.name, m.at[0], m.at[1], m.at[2]);
            }
            Ok(())
        }
        Some("record") if args.len() >= 3 => {
            let spec = engine(&args[1])?;
            let every = number(3, 8.0)? as usize;
            let places = Mic::places(&spec);
            let find = |name: &str| -> Result<Mic, String> {
                if let Ok(k) = name.parse::<usize>() {
                    return places.get(k.wrapping_sub(1)).cloned().ok_or(format!("there is no place {k}"));
                }
                Mic::read(&std::fs::read_to_string(name).map_err(|e| format!("{name}: {e}"))?).map_err(|e| format!("{name}: {e}"))
            };
            let asked: Vec<String> = if args.len() > 4 { args[4..].to_vec() } else { (1..=places.len()).map(|k| k.to_string()).collect() };
            let (mut mics, mut files) = (Vec::new(), Vec::new());
            for a in &asked {
                let from = mics.len();
                for name in a.split('+') {
                    mics.push(find(name)?);
                }
                files.push((from..mics.len()).collect::<Vec<usize>>());
            }
            let (plan, progress) = (Plan::whole(&spec, every), Progress::default());
            let began = std::time::Instant::now();
            let ended = std::sync::atomic::AtomicBool::new(false);
            let recording = std::thread::scope(|s| {
                s.spawn(|| {
                    let mut told = 0;
                    while !ended.load(Ordering::Relaxed) {
                        std::thread::sleep(std::time::Duration::from_millis(200));
                        let (done, of) = (progress.done.load(Ordering::Relaxed), progress.of.load(Ordering::Relaxed));
                        if of > 0 && done * 10 / of > told {
                            told = done * 10 / of;
                            eprintln!("{done} of {of} stretches, {:.0} s", began.elapsed().as_secs_f64());
                        }
                    }
                });
                let out = record(&spec, &mics, &plan, &progress);
                ended.store(true, Ordering::Relaxed);
                out
            })
            .ok_or("stopped")?;
            std::fs::create_dir_all(&args[2]).map_err(|e| e.to_string())?;
            for which in files {
                let name: String = mics[which[0]].name.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
                let path = format!("{}/{name}.wav", args[2].trim_end_matches(['/', '\\']));
                if path.contains(char::is_whitespace) {
                    return Err(format!("{path}: the lists part their words at spaces, so a path can have none"));
                }
                let line = recording.write(&path, &which).map_err(|e| e.to_string())?;
                let list = path.replace(".wav", ".txt");
                std::fs::write(&list, format!("# {}, simulated: {}\n{line}\n", spec.name, which.iter().map(|k| mics[*k].name.as_str()).collect::<Vec<_>>().join(" and "))).map_err(|e| e.to_string())?;
                println!("{list}");
            }
            Ok(())
        }
        _ => {
            print!("{HELP}");
            Ok(())
        }
    }
}
