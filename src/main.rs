//! Engine sound from recordings, an experiment: find the engine's speed
//! in an onboard recording, cut the recording by the engine's cycles, and
//! play the cycles back to another lap's rpm and throttle.

mod align;
mod cycles;
mod fft;
mod gearbox;
mod bank;
mod kerb;
mod wind;
mod ground;
mod model;
mod pulses;
mod synth;
mod tele;
mod track;
mod wav;

/// A bank's recordings, a line each: <recording.wav> <cycles.csv> <usable from s> <to s> [gain] [dearer]
/// and after a recording's line, for a stretch of it not to be played: skip <from s> <to s>
/// and, for the fitted engine to count every usable cycle of it under an rpm where the clean ones are too few
/// (see model::templates): loose <under rpm>
///
/// Stretches where the engine is turned down under something else (a
/// radio message: the level a quarter down on the recording's own at
/// that throttle and the cycles unlike its others) are found and left
/// out too; not in a recording whose line ends in the word unmasked.
fn sources(list: &str) -> std::io::Result<(Vec<synth::Source>, f64)> {
    let mut sources = Vec::new();
    let mut rate = 48_000.0;
    for line in std::fs::read_to_string(list)?.lines().filter(|l| !l.trim().is_empty() && !l.starts_with('#')) {
        let p: Vec<&str> = line.split_whitespace().collect();
        let number = |k: usize, d: f64| p.get(k).and_then(|a| a.parse().ok()).unwrap_or(d);
        if p[0] == "skip" {
            if let Some(s) = sources.last_mut() {
                let s: &mut synth::Source = s;
                for i in 0..s.time.len() {
                    if s.time[i] >= number(1, 0.0) && s.time[i] <= number(2, 0.0) {
                        s.usable[i] = false;
                    }
                }
            }
            continue;
        }
        // (`loose <rpm> every`: under that rpm every usable cycle as one gathering, and none of the clean ones
        // alone. For an idle: its cycles that fit the tracker's shape are the fewer and not the usual ones, and
        // which of its harmonics lead changes from one half second to the next (7th, 8th, 9th), so that
        // gatherings by 8 % of revs each hold another pattern and the engine between them none.)
        if p[0] == "loose" {
            if let Some(s) = sources.last_mut() {
                let s: &mut synth::Source = s;
                s.loose = number(1, 0.0);
                s.every = p.get(2) == Some(&"every");
            }
            continue;
        }
        // (A recording added after the sound of those before it was judged: its tables are laid against theirs,
        // which stay as they were without it.)
        if p[0] == "added" {
            if let Some(s) = sources.last_mut() {
                let s: &mut synth::Source = s;
                s.added = true;
            }
            continue;
        }
        // (A recording whose loudness was evened out when it was made: what its cycles are made of counts, how
        // loud they are against each other does not.)
        if p[0] == "pressed" {
            if let Some(s) = sources.last_mut() {
                let s: &mut synth::Source = s;
                s.pressed = true;
            }
            continue;
        }
        let (from, to, gain) = (number(2, f64::MIN), number(3, f64::MAX), number(4, 1.0) as f32);
        let wav = wav::read(p[0])?;
        rate = wav.rate;
        let mut marks = Vec::new();
        let (mut time, mut fit, mut level, mut load) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for line in std::fs::read_to_string(p[1])?.lines().skip(1) {
            let v: Vec<f64> = line.split(',').map(|x| x.trim().parse().unwrap_or(f64::NAN)).collect();
            marks.push(v[0]);
            if v[1].is_finite() {
                time.push(v[1]);
                fit.push(v[3] as f32);
                level.push(v[4] as f32 * gain);
                load.push((v[6] / 100.0) as f32);
            }
        }
        // Playable: within the stretch given, with a throttle known.
        let mut usable: Vec<bool> = (0..time.len()).map(|i| time[i] > from && time[i] < to && load[i].is_finite()).collect();
        // Turned down under something else: over 41 cycles (about a
        // quarter of a second) the level a quarter under the
        // recording's own and the fit under 0.6; and half a second
        // either side of such.
        let middle = |v: &mut Vec<f32>| {
            v.sort_by(|a, b| a.total_cmp(b));
            v.get(v.len() / 2).copied().unwrap_or(0.0)
        };
        // (Off the throttle an engine is quieter of itself: each cycle
        // against the recording's level at its own throttle.)
        let class = |l: f32| if l >= 0.95 { 0 } else if l > 0.05 { 1 } else { 2 };
        let own: Vec<f32> = (0..3).map(|c| middle(&mut (0..time.len()).filter(|i| usable[*i] && class(load[*i]) == c).map(|i| level[i]).collect())).collect();
        let n = time.len();
        let masking = p.last() != Some(&"unmasked");
        let down: Vec<bool> = (0..n)
            .map(|i| {
                let near = i.saturating_sub(20)..(i + 21).min(n);
                masking
                    && usable[i]
                    && middle(&mut near.clone().map(|k| level[k]).collect()) < 0.75 * own[class(load[i])]
                    && middle(&mut near.map(|k| fit[k]).collect()) < 0.6
            })
            .collect();
        let mut masked: Vec<(f64, f64)> = Vec::new();
        for i in 0..n {
            if down[i] {
                match masked.last_mut() {
                    Some(m) if time[i] - m.1 < 1.0 => m.1 = time[i],
                    _ => masked.push((time[i], time[i])),
                }
            }
        }
        for i in 0..n {
            if masked.iter().any(|m| time[i] > m.0 - 0.5 && time[i] < m.1 + 0.5) {
                usable[i] = false;
            }
        }
        if !masked.is_empty() {
            let told: Vec<String> = masked.iter().map(|m| format!("{:.1} to {:.1} s", m.0 - 0.5, m.1 + 0.5)).collect();
            eprintln!("  {}: turned down under something else, left out: {}", p[0], told.join(", "));
        }
        let x = wav.channels.iter().map(|c| c.iter().map(|v| v * gain).collect()).collect();
        sources.push(synth::Source { x, cycles: cycles::Cycles { marks, fit, level }, time, load, usable, dearer: number(5, 0.0), loose: 0.0, every: false, pressed: false, added: false });
    }
    Ok((sources, rate))
}

/// One of a bank's engine layers: of the engine's (0) or the exhaust's (1) recordings, its name, how loud it is left and
/// right, and what was fitted.
struct Layer {
    which: usize,
    name: String,
    out: [f64; 2],
    engine: model::Engine,
    more: bank::More,
}

/// The engine and the exhaust fitted to their lists of recordings, as a bank's layers; the recordings' rate; and how
/// strong each is at full throttle at 0.9 of its highest revs. `exhaust`: the exhaust's level against the engine's
/// (dB). `known`: the recordings say how loud the engine is at all revs (the simulated ones do; the real exhaust's do
/// not).
fn layers(lists: [&str; 2], exhaust: f64, known: bool) -> std::io::Result<(Vec<Layer>, f64, [f64; 2])> {
    let mut engines: Vec<Layer> = Vec::new();
    let mut powers = [0.0; 2];
    let mut rate = 48_000.0;
    for (which, list) in lists.into_iter().enumerate() {
        let (sources, r) = sources(list)?;
        rate = r;
        let mut like: Option<usize> = None;
        let channels = sources[0].x.len();
        for c in 0..channels {
            let templates = model::templates(&sources, rate, Some(c));
            let fit = model::fit(&templates, sources.len(), &|_| true, 0);
            let mut engine = model::Engine::new(&templates, &fit, rate, like.map(|k: usize| &engines[k].engine));
            let mut more = bank::More::default();
            if known {
                engine.exactly(&templates);
                more.pulse = model::pulses(&sources[0], rate, c, &engine);
                let beside = std::fs::read_to_string(list)?.lines().find(|l| !l.trim().is_empty() && !l.starts_with('#')).and_then(|l| l.split_whitespace().next().map(|p| format!("{p}.bangs.csv")));
                more.after = beside.as_ref().and_then(|p| std::fs::read_to_string(p.replace(".bangs.csv", ".lifts.csv")).ok()).and_then(|t| bank::after(&t, c));
                more.bangs = beside.and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| bank::bangs(&t, c, rate));
            }
            if which == 1 && !known {
                // (The exhaust at idle is a film's, whose level says nothing, and the layer is levelled:
                // as loud at idle as flat out, 2.6 dB under the onboard layers there, where off the pedal
                // from 6500 rpm up, as judged by ear, it is 8.3 to 9.7 dB under them. So 6.4 dB down at
                // idle, on and off the pedal.)
                for c in [1, 2] {
                    engine.low[c] = engine.low[c].or(Some((4013.0, engine.level_at(c, model::LINE) - 6.4)));
                }
            }
            let size = if which == 0 { 1.0 } else { 10f64.powf(exhaust / 20.0) };
            let (name, out) = match (which, channels, c) {
                (0, 1, _) => ("engine".to_string(), [size, size]),
                (0, _, 0) => ("engine, left".to_string(), [size, 0.0]),
                (0, _, _) => ("engine, right".to_string(), [0.0, size]),
                (_, 1, _) => ("exhaust".to_string(), [size, size]),
                (_, _, 0) => ("exhaust, left".to_string(), [size, 0.0]),
                _ => ("exhaust, right".to_string(), [0.0, size]),
            };
            eprintln!("{name}: tables {} full, {} part, {} off the pedal", engine.tables[0].len(), engine.tables[1].len(), engine.tables[2].len());
            powers[which] += engine.power_at(0.9 * engine.covers(0).map_or(12_000.0, |c| c.1), 0) / channels as f64;
            engines.push(Layer { which, name, out, engine, more });
            like.get_or_insert(engines.len() - 1);
        }
    }
    Ok((engines, rate, powers))
}

/// Layers as the bank's file has them, the engine's and the exhaust's each turned up by a gain.
fn written(layers: &[Layer], gains: [f64; 2], known: bool) -> Vec<String> {
    let drift = [(0.0, 0.6), (1.1, 1.4), (1.6, 1.4)];
    // (What a real recording hides of the sound off the pedal, for its loudness was evened out; a simulated one has it.)
    let unloaded = |u: model::Unloaded| if known { model::Unloaded { quiet: 0.0, rasp: 0.0, rumble: 0.0, dull: 0.0, swing: 0.0 } } else { u };
    // (Nor does a simulated exhaust need bursts made up for it: it has bangs of its own.)
    let bursts = if known { 0.0 } else { 1.0 };
    let lives = [
        model::Life { grit: 1.0, lasting: model::BETWEEN, off: 1.0, drift, spells: 0.7, rough: 0.55, dip: 0.5, shifts: true, whine: -200.0, wheel: 7.15,
            unloaded: unloaded(model::Unloaded { quiet: 2.0, rasp: 0.0, rumble: 6.0, dull: 0.5, swing: 0.0 }),
            brap: model::Brap { chance: 0.0, high: (5.0, 11.0), lasts: (0.02, 0.065), lead: 0.045, stray: 0.0 }, levelled: false, own_pedal: false },
        model::Life { grit: 1.0, lasting: model::BETWEEN, off: 1.0, drift, spells: 0.7, rough: 0.55, dip: 0.5, shifts: true, whine: -200.0, wheel: 7.15,
            unloaded: unloaded(model::Unloaded { quiet: 3.0, rasp: 0.0, rumble: 3.0, dull: 2.0, swing: 1.3 }),
            brap: model::Brap { chance: bursts, high: (3.5, 8.0), lasts: (0.02, 0.065), lead: 0.045, stray: 0.6 * bursts }, levelled: !known, own_pedal: true },
    ];
    layers.iter().map(|l| bank::engine(&l.name, l.out.map(|v| gains[l.which] * v), &l.engine, &lives[l.which], &l.more)).collect()
}

/// The wind fitted to the recordings of a list (each line: recording, its cycles, its timing feed), a voice for
/// each channel.
fn winds(list: &str) -> std::io::Result<Vec<wind::Voice>> {
    let table = |path: &str| -> std::io::Result<Vec<Vec<f64>>> {
        Ok(std::fs::read_to_string(path)?.lines().skip(1).map(|l| l.split(',').map(|v| v.trim().parse().unwrap_or(f64::NAN)).collect()).collect())
    };
    let mut frames: [Vec<Vec<wind::Frame>>; 2] = [Vec::new(), Vec::new()];
    for line in std::fs::read_to_string(list)?.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        let p: Vec<&str> = line.split_whitespace().collect();
        let recording = wav::read(p[0])?;
        let (rows, feed) = (table(p[1])?, table(p[2])?);
        for (c, f) in frames.iter_mut().enumerate() {
            f.push(wind::hear(&recording.channels[c.min(recording.channels.len() - 1)], recording.rate, &rows, &feed));
        }
    }
    let db = |v: f64| 10.0 * v.max(1e-30).log10();
    Ok(frames
        .iter()
        .enumerate()
        .map(|(c, f)| {
            let v = wind::Voice::fit(f);
            eprintln!("wind, channel {c}: {} frames; it goes with the dynamic pressure to the power {:.2} (the speed to {:.1})", v.frames, v.power, 2.0 * v.power);
            eprintln!("  at 250 km/h by third octave from 40 Hz (dB against all): {}", v.bands.iter().map(|w| if *w > 0.0 { format!("{:.0}", db(*w)) } else { "-".to_string() }).collect::<Vec<_>>().join(" "));
            eprintln!("  what stays:                                              {}", v.rest.iter().map(|w| format!("{:.0}", db(*w))).collect::<Vec<_>>().join(" "));
            v
        })
        .collect())
}

fn main() -> std::io::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("track") => {
            // track <recording.wav> <feed.csv> <out.csv> [offset] [window=4096]
            // (a longer window for low revs, where the comb's teeth lie too close for the usual one)
            let wav = wav::read(&args[2])?;
            let feed = tele::read(&args[3])?;
            let x = wav.mono();
            let offset = match args.get(5).and_then(|a| a.parse().ok()) {
                Some(o) => o,
                None => {
                    let heard = align::Heard::new(&x, wav.rate);
                    let Some(found) = heard.offset(&feed, 0.0, heard.length) else {
                        eprintln!("the feed does not cover the recording");
                        return Ok(());
                    };
                    eprintln!("the feed's time begins {:.3} s into the recording (standing {:.1} spreads over the median, {:.1} over the next)", found.offset, found.over, found.clear);
                    found.offset
                }
            };
            let t = match args.get(6).and_then(|a| a.parse::<usize>().ok()) {
                Some(window) => track::follow(&x, wav.rate, Some(&feed), offset, window, track::HOP, (2500.0, 14500.0)),
                None => track::track(&x, wav.rate, &feed, offset),
            };
            let mut out = String::from("t,rpm,salience,feed_rpm,throttle,brake\n");
            let mut errors = Vec::new();
            for k in 0..t.rpm.len() {
                let (fr, th, br) = t.feed[k].unwrap_or((f64::NAN, f64::NAN, f64::NAN));
                if fr.is_finite() && t.salience[k] > 0.5 {
                    errors.push((t.rpm[k] / fr).ln().abs());
                }
                out += &format!(
                    "{:.3},{:.0},{:.2},{:.0},{:.0},{:.0}\n",
                    (k * track::HOP) as f64 / wav.rate - offset, t.rpm[k], t.salience[k], fr, th, br
                );
            }
            errors.sort_by(|a, b| a.total_cmp(b));
            let q = |f: f64| 100.0 * errors[((errors.len() - 1) as f64 * f) as usize];
            eprintln!("tracked against the feed: median {:.2} % apart, 90th centile {:.2} %, of {} frames", q(0.5), q(0.9), errors.len());
            std::fs::write(&args[4], out)?;
            // And cut by its cycles: <out.csv>.cycles.csv
            let c = cycles::cut(&x, wav.rate, &t);
            let mut out = String::from("mark,t,rpm,fit,level,feed_rpm,throttle,brake\n");
            for i in 0..c.len() {
                let frame = ((c.marks[i] / track::HOP as f64) as usize).min(t.feed.len() - 1);
                let (fr, th, br) = t.feed[frame].unwrap_or((f64::NAN, f64::NAN, f64::NAN));
                out += &format!(
                    "{:.3},{:.4},{:.1},{:.3},{:.5},{:.0},{:.0},{:.0}\n",
                    c.marks[i], c.marks[i] / wav.rate - offset, c.rpm(i, wav.rate), c.fit[i], c.level[i], fr, th, br
                );
            }
            out += &format!("{:.3},,,,,,,\n", c.marks[c.len()]);
            std::fs::write(format!("{}.cycles.csv", args[4]), out)?;
        }
        Some("pitch") => {
            // pitch <recording.wav> <out.csv> [from s=0] [to s=end] [window=16384] [rpm from=2500] [rpm to=14500]: the
            // engine's speed from the recording alone, 20 times a second, for a recording no timing feed covers:
            // t,rpm,salience.
            let wav = wav::read(&args[2])?;
            let x = wav.mono();
            let arg = |k: usize, d: f64| args.get(k).and_then(|a| a.parse::<f64>().ok()).unwrap_or(d);
            let (from, to) = (arg(4, 0.0), arg(5, x.len() as f64 / wav.rate));
            let window = arg(6, 16384.0) as usize;
            let hop = (wav.rate / 20.0) as usize;
            let part = &x[(from * wav.rate) as usize..((to * wav.rate) as usize).min(x.len())];
            let t = track::follow(part, wav.rate, None, 0.0, window, hop, (arg(7, 2500.0), arg(8, 14500.0)));
            let mut out = String::from("t,rpm,salience\n");
            for k in 0..t.rpm.len() {
                out += &format!("{:.3},{:.0},{:.2}\n", from + (k * hop) as f64 / wav.rate, t.rpm[k], t.salience[k]);
            }
            std::fs::write(&args[3], out)?;
        }
        Some("align") => {
            // align <recording.wav> <feed.csv> [window s]: where the feed lies in each stretch of the recording
            // (a recording may be cut, or go from one car to another).
            let wav = wav::read(&args[2])?;
            let feed = tele::read(&args[3])?;
            let heard = align::Heard::new(&wav.mono(), wav.rate);
            let window = args.get(4).and_then(|a| a.parse::<f64>().ok()).unwrap_or(heard.length);
            let mut from = 0.0;
            while from + 0.5 * window < heard.length {
                let to = (from + window).min(heard.length);
                match heard.offset(&feed, from, to) {
                    Some(f) => eprintln!("  {from:6.1} to {to:6.1} s: the feed's time begins {:9.3} s into the recording ({:.1} spreads over the median, {:.1} over the next)", f.offset, f.over, f.clear),
                    None => eprintln!("  {from:6.1} to {to:6.1} s: no feed"),
                }
                from += 0.5 * window;
            }
        }
        Some("play") => {
            // play <bank.txt> <target.csv> <out.wav> [exclude s] [off gain] [clean] [switch] [rough] [log.csv or -] [join]
            // The bank, a line a recording: <recording.wav> <cycles.csv> <usable from s> <to s> [gain]
            // The target: t,rpm,load (0 to 100) and whatever else.
            let (sources, rate) = sources(&args[2])?;
            let bank = synth::Bank::join(sources, rate);
            let text = std::fs::read_to_string(&args[3])?;
            let arg = |k: usize, d: f64| args.get(k).and_then(|a| a.parse().ok()).unwrap_or(d);
            let (from, to) = (f64::MIN, f64::MAX);
            let mut target = synth::Target { t: Vec::new(), rpm: Vec::new(), load: Vec::new() };
            for line in text.lines().skip(1) {
                let v: Vec<f64> = line.split(',').map(|x| x.trim().parse().unwrap_or(f64::NAN)).collect();
                if v.len() >= 3 && v[0] >= from && v[0] <= to && v[1].is_finite() && v[2].is_finite() {
                    target.t.push(v[0]);
                    target.rpm.push(v[1]);
                    target.load.push(v[2] / 100.0);
                }
            }
            let options = synth::Options { exclude: arg(5, 0.0), off_gain: arg(6, 1.0) as f32, fade: 0.25, stay: 1.5, margin: 1.5, shifts: true, switch: arg(8, 1.0), join: arg(11, 0.0), across: 0.9, clean: arg(7, 1.0), rough: arg(9, 0.0) as f32 };
            eprintln!("{} recorded upshifts, from {:.0} to {:.0} rpm", bank.shifts.len(),
                bank.shifts.iter().map(|s| s.before.exp()).fold(f64::MAX, f64::min), bank.shifts.iter().map(|s| s.before.exp()).fold(0.0, f64::max));
            let (out, r) = synth::play(&bank, &target, &options);
            // How the rpm played lies against the rpm asked for.
            let mut apart: Vec<f64> = r.played.iter().enumerate().map(|(k, p)| {
                let t = target.t[0] + (k * 240) as f64 / rate;
                let hi = target.t.partition_point(|v| *v <= t).clamp(1, target.t.len() - 1);
                (p / target.rpm[hi - 1]).ln().abs().min((p / target.rpm[hi]).ln().abs())
            }).collect();
            apart.sort_by(|a, b| a.total_cmp(b));
            eprintln!("  rpm played against asked: median {:.2} % apart, 90th centile {:.2} %, 99th {:.2} %; upshifts asked {}, played from recorded ones {}",
                100.0 * apart[apart.len() / 2], 100.0 * apart[apart.len() * 9 / 10], 100.0 * apart[apart.len() * 99 / 100], r.shifts.0, r.shifts.1);
            let q = |f: f64| 100.0 * r.stretch[((r.stretch.len() - 1) as f64 * f) as usize];
            eprintln!(
                "{:.1} s, {} cycles, {} splices ({:.1} a second); runs: median {} cycles, longest {}; stretched: median {:.2} %, 90th centile {:.2} %, most {:.2} %",
                out[0].len() as f64 / rate, r.cycles, r.splices, r.splices as f64 / (out[0].len() as f64 / rate),
                r.runs[r.runs.len() / 2], r.runs[r.runs.len() - 1], q(0.5), q(0.9), q(1.0)
            );
            let by = |lo: f64, hi: f64| r.begun.iter().filter(|b| b.1 >= lo && b.1 < hi).count();
            eprintln!("  splices at full throttle {}, at part {}, off it {}", by(0.95, 9.0), by(0.05, 0.95), by(-9.0, 0.05));
            eprintln!("  cycles played from each recording at full throttle, part and off: {:?}; splices from one recording to another: {}", r.shares, r.crossings);
            if !r.low.is_empty() {
                let q = |f: f64| 100.0 * (r.low[((r.low.len() - 1) as f64 * f) as usize].exp() - 1.0);
                eprintln!("  where under 9000 rpm is asked ({} cycles), stretched: median {:.2} %, 90th centile {:.2} %", r.low.len(), q(0.5), q(0.9));
            }
            if !r.fits.is_empty() {
                eprintln!("  fit of the cycles played at full throttle: median {:.2}, 10th centile {:.2}", r.fits[r.fits.len() / 2], r.fits[r.fits.len() / 10]);
            }
            if !r.joins.is_empty() {
                let q = |f: f64| r.joins[((r.joins.len() - 1) as f64 * f) as usize];
                eprintln!("  how unlike the cycle spliced to is to the one that would have followed: median {:.2}, 90th centile {:.2}", q(0.5), q(0.9));
            }
            if let Some(path) = args.get(10).filter(|p| p.as_str() != "-") {
                let rows: Vec<String> = r.log.iter().map(|l| format!("{:.3},{},{:.3},{}", l.0, l.1, l.2, l.3 as u8)).collect();
                std::fs::write(path, format!("t,recording,its time,splice\n{}\n", rows.join("\n")))?;
            }
            let channels: Vec<&[f32]> = out.iter().map(Vec::as_slice).collect();
            wav::write(&args[4], rate, &channels)?;
        }
        Some("compare") => {
            // compare <a.wav> <a from s> <b.wav> <b from s> <seconds>: levels by third octave, and how far apart
            // the two are frame by frame.
            let (a, b) = (wav::read(&args[2])?, wav::read(&args[4])?);
            let arg = |k: usize| args.get(k).and_then(|x| x.parse::<f64>().ok()).unwrap_or(0.0);
            let cut = |w: &wav::Wav, from: f64| -> Vec<f32> {
                let x = w.mono();
                let a = ((from * w.rate) as usize).min(x.len());
                x[a..(a + (arg(6) * w.rate) as usize).min(x.len())].to_vec()
            };
            let (xa, xb) = (cut(&a, arg(3)), cut(&b, arg(5)));
            let n = 4096;
            let (fa, fb) = (fft::spectra(&xa, n, n / 2, n), fft::spectra(&xb, n, n / 2, n));
            let bin = a.rate / n as f64;
            let edges: Vec<f64> = (0..=27).map(|k| 44.7 * 2f64.powf(k as f64 / 3.0)).collect();
            let bands = |f: &[f32]| -> Vec<f64> {
                edges.windows(2).map(|e| {
                    let (lo, hi) = ((e[0] / bin) as usize, ((e[1] / bin) as usize).min(n / 2));
                    f[lo..hi.max(lo + 1)].iter().map(|v| (*v as f64).powi(2)).sum::<f64>() + 1e-12
                }).collect()
            };
            let frames = fa.len().min(fb.len());
            let (mut la, mut lb) = (vec![0.0; 27], vec![0.0; 27]);
            let mut apart = Vec::new();
            for k in 0..frames {
                let (pa, pb) = (bands(&fa[k]), bands(&fb[k]));
                let mut d = 0.0;
                for i in 0..27 {
                    la[i] += pa[i] / frames as f64;
                    lb[i] += pb[i] / frames as f64;
                    if (4..24).contains(&i) {
                        d += (10.0 * (pa[i] / pb[i]).log10()).abs() / 20.0;
                    }
                }
                apart.push(d);
            }
            apart.sort_by(|x, y| x.total_cmp(y));
            let mut line = String::new();
            for i in 0..27 {
                line += &format!("{:.0} Hz {:+.1}  ", (edges[i] * edges[i + 1]).sqrt(), 10.0 * (lb[i] / la[i]).log10());
            }
            eprintln!("b over a by third octave (dB): {line}");
            let level = |x: &[f32]| 10.0 * (x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / x.len() as f64).log10();
            eprintln!("levels: a {:.1} dB, b {:.1} dB; frame by frame (110 Hz to 11 kHz, 85 ms): median {:.1} dB apart, 90th centile {:.1} dB",
                level(&xa), level(&xb), apart[apart.len() / 2], apart[apart.len() * 9 / 10]);
        }
        Some("model") => {
            // model <bank.txt> [held out under rpm]: fit the source and filter to the bank's clean cycles; with an
            // rpm, fit only at and above it and say how well the rest is foretold.
            let (sources, rate) = sources(&args[2])?;
            let templates = model::templates(&sources, rate, None);
            let held = args.get(3).and_then(|a| a.parse::<f64>().ok()).unwrap_or(0.0);
            eprintln!("{} templates of {} recordings; by throttle (full, part, off): {:?}", templates.len(), sources.len(),
                (0..3).map(|c| templates.iter().filter(|t| t.class == c).count()).collect::<Vec<_>>());
            // How much of each harmonic is the same from cycle to cycle, at full throttle.
            let mut line = String::new();
            for k in [1, 2, 3, 4, 6, 8, 12, 16, 24, 32, 48, 64, 96, 128] {
                let full: Vec<&model::Template> = templates.iter().filter(|t| t.class == 0 && t.n >= 100).collect();
                let w: f64 = full.iter().map(|t| t.n as f64).sum();
                line += &format!(" {k}:{:.2}", full.iter().map(|t| t.n as f64 * t.steady(k)).sum::<f64>() / w.max(1.0));
            }
            eprintln!("steady part of harmonic k at full throttle:{line}");
            let mut line = String::new();
            for k in [1, 2, 3, 4, 6, 8, 12, 16, 24, 32, 48, 64, 96, 128] {
                let full: Vec<&model::Template> = templates.iter().filter(|t| t.class == 0 && t.n >= 100).collect();
                let w: f64 = full.iter().map(|t| t.n as f64).sum();
                line += &format!(" {k}:{:.2}", full.iter().map(|t| t.n as f64 * (1.0 - (t.moves[k - 1] / (t.power[k - 1] + 1e-30)).min(1.0))).sum::<f64>() / w.max(1.0));
            }
            eprintln!("share of harmonic k's power that is the same in the next cycle:{line}");
            let source_to = args.get(4).and_then(|a| a.parse::<usize>().ok()).unwrap_or(0);
            let fit = model::fit(&templates, sources.len(), &|t| t.rpm >= held, source_to);
            let mut rows: Vec<(f64, f64, f64, usize)> = Vec::new();
            for t in &templates {
                // The same recording's and throttle's template nearest above the held-out line: its cycles played slower.
                let other = templates.iter().filter(|o| o.recording == t.recording && o.class == t.class && o.rpm >= held.max(t.rpm * 1.001))
                    .min_by(|a, b| a.rpm.total_cmp(&b.rpm));
                let (m, o) = model::apart(&fit, t, other, args.get(5).and_then(|a| a.parse::<f64>().ok()).unwrap_or(30.0));
                rows.push((t.rpm, m, o, t.n));
            }
            for (lo, hi) in [(0.0, 6000.0), (6000.0, 7000.0), (7000.0, 8000.0), (8000.0, 9000.0), (9000.0, 10000.0), (10000.0, 11000.0), (11000.0, 12000.0), (12000.0, 20000.0)] {
                let g: Vec<&(f64, f64, f64, usize)> = rows.iter().filter(|r| r.0 >= lo && r.0 < hi && r.2.is_finite()).collect();
                let w: f64 = g.iter().map(|r| r.3 as f64).sum();
                if w > 0.0 {
                    eprintln!("  {lo:6.0} to {hi:6.0} rpm{}: {:3} templates, {:6.0} cycles; the fit {:.1} dB from them, the next template's cycles played slower {:.1} dB",
                        if hi <= held { " (held out)" } else { "" }, g.len(), w,
                        g.iter().map(|r| r.3 as f64 * r.1).sum::<f64>() / w, g.iter().map(|r| r.3 as f64 * r.2).sum::<f64>() / w);
                }
            }
            // Is the filter's phase right too? Within a recording, each full-throttle template against the one with
            // the most cycles, as waveforms (harmonics 2 to 32): as heard, with the filter's gain off, with gain and
            // phase off. If the filter is right, what struck it is the same at all revs.
            let response = model::Response::new(&fit, rate);
            let mut by: std::collections::BTreeMap<i64, ([f64; 3], f64)> = std::collections::BTreeMap::new();
            for r in 0..sources.len() {
                let own: Vec<&model::Template> = templates.iter().filter(|t| t.recording == r && t.class == 0 && t.n >= 30).collect();
                let Some(most) = own.iter().max_by_key(|t| t.n) else { continue };
                let base = model::guises(most, &response);
                for t in &own {
                    let g = model::guises(t, &response);
                    let apart = (10.0 * (t.rpm / most.rpm).ln().abs()).round() as i64;
                    let e = by.entry(apart).or_insert(([0.0; 3], 0.0));
                    for v in 0..3 {
                        e.0[v] += t.n as f64 * model::alike(&base[v][1..], &g[v][1..], 31);
                    }
                    e.1 += t.n as f64;
                }
            }
            for (apart, (sum, w)) in &by {
                eprintln!("  templates {:2.0} % apart in rpm are alike as waveforms: as heard {:.2}, the filter's gain off {:.2}, its gain and phase off {:.2}",
                    10.0 * *apart as f64, sum[0] / w, sum[1] / w, sum[2] / w);
            }
            let mut line = String::new();
            for f in [50.0, 80.0, 125.0, 200.0, 315.0, 500.0, 800.0, 1250.0, 2000.0, 3150.0, 5000.0, 8000.0] {
                line += &format!(" {f:.0}Hz {:+.1}", fit.at(f));
            }
            eprintln!("the filter (dB):{line}");
            let mut line = String::new();
            for k in 1..=24 {
                line += &format!(" {:.1}:{:+.0}", k as f64 / 2.0, fit.source[0][k - 1]);
            }
            eprintln!("the source at full throttle by order (dB):{line}");
            for r in 0..sources.len() {
                let c = |f: f64| fit.colour_at(r, f);
                eprintln!("  recording {r}'s colour at 0.125, 0.25, 0.5, 1, 2, 4, 8 kHz: {:+.1} {:+.1} {:+.1} {:+.1} {:+.1} {:+.1} {:+.1} dB",
                    c(125.0), c(250.0), c(500.0), c(1000.0), c(2000.0), c(4000.0), c(8000.0));
            }
            for (c, name) in ["part", "off"].iter().enumerate() {
                let t = |f: f64| fit.tilt[c + 1][((3.0 * (f / 20.0).log2()).round() as usize).min(29)];
                eprintln!("  {name} throttle against full at 0.125, 0.25, 0.5, 1, 2, 4, 8 kHz: {:+.1} {:+.1} {:+.1} {:+.1} {:+.1} {:+.1} {:+.1} dB",
                    t(125.0), t(250.0), t(500.0), t(1000.0), t(2000.0), t(4000.0), t(8000.0));
            }
        }
        Some("live") => {
            // live <bank.txt> <target.csv> <out.wav> [quick drift=1] [slow drift=1] [spells=0.7] [rough=0.55]
            // [whine dB=-22] [shifts=1] [grit=1] [off gain=1] [dip dB=0.5] [unloaded quieter dB=2] [unloaded rasp dB=5]
            // [torque|pedal] [unloaded rumble dB=6] [unloaded dull dB=0.5] [bursts at downshifts, share of them=0]
            // [unloaded swing dB=0] [burst from dB=5] [to dB=11] [stray bursts a second=0.3] [levelled=0] [part throttle at its own pedal=0]: the fitted engine with
            // what the recordings have beyond it (see model::Life, model::Unloaded, model::Brap). The target:
            // t,rpm,throttle 0 to 100; its sixth and seventh columns the engine's torque and the most it could give
            // there, its ninth the speed (km/h). How much of the engine is heard goes by its own torque (from the
            // least in the lap, where it burns nothing, to the most it could give), or by the pedal if so asked or if
            // the target has no torque.
            let (sources, rate) = sources(&args[2])?;
            let arg = |k: usize, d: f64| args.get(k).and_then(|a| a.parse().ok()).unwrap_or(d);
            let (mut t, mut rpm, mut load, mut speed, mut torque) = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
            for line in std::fs::read_to_string(&args[3])?.lines().skip(1) {
                let v: Vec<f64> = line.split(',').map(|x| x.trim().parse().unwrap_or(f64::NAN)).collect();
                if v.len() >= 3 && v[..3].iter().all(|x| x.is_finite()) {
                    t.push(v[0]);
                    rpm.push(v[1]);
                    load.push(v[2] / 100.0);
                    speed.push(v.get(8).copied().filter(|x| x.is_finite()).unwrap_or(f64::NAN));
                    torque.push((v.get(5).copied().unwrap_or(f64::NAN), v.get(6).copied().unwrap_or(f64::NAN)));
                }
            }
            let speed = speed.iter().all(|v| v.is_finite()).then_some(speed.as_slice());
            // The engine's own load: its torque from the least in the lap (driven, burning nothing) to the most it
            // could give there.
            let least = torque.iter().map(|v| v.0).fold(0.0, f64::min);
            let drive: Vec<f64> = torque.iter().map(|v| ((v.0 - least) / (v.1 - least)).clamp(0.0, 1.0)).collect();
            let by_torque = args.get(16).map(String::as_str) != Some("pedal") && torque.iter().all(|v| v.0.is_finite() && v.1.is_finite() && v.1 > least);
            let drive = by_torque.then_some(drive.as_slice());
            let (quick, slow) = (arg(5, 1.0), arg(6, 1.0));
            let life = model::Life {
                grit: arg(11, 1.0),
                lasting: (1.0, 400.0),
                off: arg(12, 1.0),
                drift: [(0.0, 0.6 * slow), (1.1 * quick, 1.4 * slow), (1.6 * quick, 1.4 * slow)],
                spells: arg(7, 0.7),
                rough: arg(8, 0.55),
                dip: arg(13, 0.5),
                shifts: arg(10, 1.0) > 0.5,
                whine: arg(9, -22.0),
                wheel: 7.15,
                unloaded: model::Unloaded { quiet: arg(14, 2.0), rasp: arg(15, 5.0), rumble: arg(17, 6.0), dull: arg(18, 0.5), swing: arg(20, 0.0) },
                brap: model::Brap { chance: arg(19, 0.0), high: (arg(21, 5.0), arg(22, 11.0)), lasts: (0.02, 0.065), lead: 0.045, stray: arg(23, 0.3) * if arg(19, 0.0) > 0.0 { 1.0 } else { 0.0 } },
                levelled: arg(24, 0.0) > 0.0,
                own_pedal: arg(25, 0.0) > 0.0,
            };
            let mut first: Option<model::Engine> = None;
            let mut out = Vec::new();
            for c in 0..sources[0].x.len() {
                let templates = model::templates(&sources, rate, Some(c));
                let fit = model::fit(&templates, sources.len(), &|_| true, 0);
                let engine = model::Engine::new(&templates, &fit, rate, first.as_ref());
                out.push(engine.live(&t, &rpm, &load, drive, speed, rate, &life, 7, c as u64));
                first.get_or_insert(engine);
            }
            let peak = out.iter().flatten().fold(0.0f32, |m, v| m.max(v.abs()));
            eprintln!("{:.1} s played{}, the engine heard by {}; peak {:.2}", out[0].len() as f64 / rate, if speed.is_some() { " with the final drive's whine" } else { "" },
                if by_torque { format!("its own torque (from {least:.0} Nm)") } else { "the pedal".to_string() }, peak);
            let channels: Vec<&[f32]> = out.iter().map(Vec::as_slice).collect();
            wav::write(&args[4], rate, &channels)?;
        }
        Some("levels") => {
            // levels <sound.wav> <target.csv>: how loud the sound is (dB, all channels' mean power) while the lap
            // asked for is on the pedal, off it, and off it by how hard the engine itself is working.
            let wav = wav::read(&args[2])?;
            let rows: Vec<Vec<f64>> = std::fs::read_to_string(&args[3])?.lines().skip(1)
                .map(|l| l.split(',').map(|v| v.trim().parse().unwrap_or(f64::NAN)).collect()).collect();
            let least = rows.iter().map(|v| v[5]).fold(0.0, f64::min);
            let mut sums = [(0.0f64, 0usize); 6];
            for w in rows.windows(2) {
                let (a, b) = (((w[0][0] - rows[0][0]) * wav.rate) as usize, (((w[1][0] - rows[0][0]) * wav.rate) as usize).min(wav.channels[0].len()));
                if b <= a {
                    continue;
                }
                let power = wav.channels.iter().map(|c| c[a..b].iter().map(|v| (*v as f64).powi(2)).sum::<f64>()).sum::<f64>() / ((b - a) * wav.channels.len()) as f64;
                let working = ((w[0][5] - least) / (w[0][6] - least)).clamp(0.0, 1.0);
                let which = if w[0][2] >= 95.0 { Some(0) } else if w[0][2] > 5.0 { Some(1) } else { None };
                for k in which.into_iter().chain((w[0][2] <= 5.0).then_some(2)).chain((w[0][2] <= 5.0).then_some(if working < 0.1 { 3 } else if working < 0.9 { 4 } else { 5 })) {
                    sums[k] = (sums[k].0 + power, sums[k].1 + 1);
                }
            }
            let names = ["pedal full", "pedal part", "pedal off", "pedal off, engine burning nothing", "pedal off, engine part loaded", "pedal off, engine fully loaded"];
            for (name, (sum, count)) in names.iter().zip(sums) {
                eprintln!("  {name}: {:.1} dB ({:.1} s)", 10.0 * (sum / count.max(1) as f64).max(1e-12).log10(), count as f64 * 0.02);
            }
        }
        Some("engine") => {
            // engine <bank.txt> <target.csv> <out.wav> [grit] [recorded|struck] [off gain]: fit the engine to the
            // bank and play the target (t,rpm,load 0 to 100) with it.
            let (sources, rate) = sources(&args[2])?;
            // (The first channel's engine; the others' are made below, like it.)
            let templates = model::templates(&sources, rate, Some(0));
            let fit = model::fit(&templates, sources.len(), &|_| true, 0);
            let engine = model::Engine::new(&templates, &fit, rate, None);
            for (c, name) in ["full throttle", "part", "off"].iter().enumerate() {
                let t = &engine.tables[c];
                let mut from = std::collections::BTreeMap::new();
                t.iter().for_each(|x| *from.entry(x.recording).or_insert(0usize) += 1);
                eprintln!("  {name}: level {:+.1} dB at 10000 rpm, {:+.1} dB for twice the rpm; {} tables from {:.0} to {:.0} rpm, by recording {:?}",
                    engine.level[c].0 - engine.level[0].0, engine.level[c].1 * std::f64::consts::LN_2, t.len(),
                    t.first().map_or(0.0, |x| x.rpm), t.last().map_or(0.0, |x| x.rpm), from);
                if let Some((rpm, level)) = engine.low[c] {
                    eprintln!("    under {:.0} rpm: {:+.1} dB at {rpm:.0} rpm against the line's {:+.1} at {:.0}", model::LINE, level - engine.level[0].0, engine.level[c].0 + engine.level[c].1 * (model::LINE / 10_000.0).ln() - engine.level[0].0, model::LINE);
                }
            }
            // The engine's power against the recordings' own, where they have cycles.
            for (c, name) in ["full throttle", "part", "off"].iter().enumerate() {
                let mut line = String::new();
                for (lo, hi) in [(0.0, 7000.0), (7000.0, 8000.0), (8000.0, 9000.0), (9000.0, 10000.0), (10000.0, 11000.0), (11000.0, 12000.0), (12000.0, 20000.0)] {
                    let (mut sum, mut level, mut w) = (0.0, 0.0, 0.0);
                    for t in templates.iter().filter(|t| t.class == c && t.rpm >= lo && t.rpm < hi) {
                        let own: f64 = (1..=((11_000.0 * 120.0 / t.rpm) as usize).min(model::K)).map(|k| 0.5 * t.power[k - 1]).sum();
                        sum += t.n as f64 * 10.0 * (engine.power_at(t.rpm, c) / own.max(1e-30)).log10();
                        level += t.n as f64 * 10.0 * own.max(1e-30).log10();
                        w += t.n as f64;
                    }
                    if w > 0.0 {
                        line += &format!("  to {hi:.0}: {:+.1} dB ({w:.0}; theirs {:.1} dB)", sum / w, level / w);
                    }
                }
                eprintln!("  the engine's power over the recorded cycles', {name}:{line}");
            }
            let (mut t, mut rpm, mut load) = (Vec::new(), Vec::new(), Vec::new());
            for line in std::fs::read_to_string(&args[3])?.lines().skip(1) {
                let v: Vec<f64> = line.split(',').map(|x| x.trim().parse().unwrap_or(f64::NAN)).collect();
                if v.len() >= 3 && v[..3].iter().all(|x| x.is_finite()) {
                    t.push(v[0]);
                    rpm.push(v[1]);
                    load.push(v[2] / 100.0);
                }
            }
            let grit = args.get(5).and_then(|a| a.parse::<f64>().ok()).unwrap_or(1.0);
            let phases = if args.get(6).map(String::as_str) == Some("struck") { model::Phases::Struck } else { model::Phases::Recorded };
            let off = args.get(7).and_then(|a| a.parse::<f64>().ok()).unwrap_or(1.0);
            let lasting = (args.get(8).and_then(|a| a.parse::<f64>().ok()).unwrap_or(1.0), args.get(9).and_then(|a| a.parse::<f64>().ok()).unwrap_or(400.0));
            let mut out = vec![engine.play(&t, &rpm, &load, rate, grit, phases, off, lasting, None, 0)];
            for c in 1..sources[0].x.len() {
                let templates = model::templates(&sources, rate, Some(c));
                let fit = model::fit(&templates, sources.len(), &|_| true, 0);
                out.push(model::Engine::new(&templates, &fit, rate, Some(&engine)).play(&t, &rpm, &load, rate, grit, phases, off, lasting, None, c as u64));
            }
            let peak = out.iter().flatten().fold(0.0f32, |m, v| m.max(v.abs()));
            eprintln!("{:.1} s played; peak {:.2}", out[0].len() as f64 / rate, peak);
            let channels: Vec<&[f32]> = out.iter().map(Vec::as_slice).collect();
            wav::write(&args[4], rate, &channels)?;
        }
        Some("hybrid") => {
            // hybrid <bank.txt> <target.csv> <out.wav> [recorded share] [grit] [off gain] [clean] [switch] [rough] [join]
            // The fitted engine plays what repeats from cycle to cycle; the recorded cycles, with that taken out,
            // what does not.
            let (sources, rate) = sources(&args[2])?;
            // An engine a channel, the later ones like the first.
            let mut fits = Vec::new();
            let mut engines: Vec<model::Engine> = Vec::new();
            for c in 0..sources[0].x.len() {
                let templates = model::templates(&sources, rate, Some(c));
                let fit = model::fit(&templates, sources.len(), &|_| true, 0);
                let engine = model::Engine::new(&templates, &fit, rate, engines.first());
                fits.push(fit);
                engines.push(engine);
            }
            let mut bank = synth::Bank::join(sources, rate);
            let (rest, taken, shares) = model::residual(&bank);
            eprintln!("what repeats from cycle to cycle: {:.0} % of the recordings' power, taken out", 100.0 * taken);
            bank.x = rest;
            let arg = |k: usize, d: f64| args.get(k).and_then(|a| a.parse().ok()).unwrap_or(d);
            let mut target = synth::Target { t: Vec::new(), rpm: Vec::new(), load: Vec::new() };
            for line in std::fs::read_to_string(&args[3])?.lines().skip(1) {
                let v: Vec<f64> = line.split(',').map(|x| x.trim().parse().unwrap_or(f64::NAN)).collect();
                if v.len() >= 3 && v[..3].iter().all(|x| x.is_finite()) {
                    target.t.push(v[0]);
                    target.rpm.push(v[1]);
                    target.load.push(v[2] / 100.0);
                }
            }
            let options = synth::Options { exclude: 0.0, off_gain: arg(7, 1.0) as f32, fade: 0.25, stay: 1.5, margin: 1.5, shifts: true, switch: arg(9, 1.0), join: arg(11, 4.0), across: 0.9, clean: arg(8, 4.0), rough: arg(10, 0.8) as f32 };
            let (mut out, r) = synth::play(&bank, &target, &options);
            eprintln!("  the recorded part: {} cycles, {} splices, {} from one recording to another; upshifts asked {}, played from recorded ones {}",
                r.cycles, r.splices, r.crossings, r.shifts.0, r.shifts.1);
            let parts = arg(12, 3.0) as usize;
            for (k, share) in r.shares.iter().enumerate() {
                let c = |f: f64| fits[0].colour_at(k, f);
                eprintln!("    recording {k}: {:5} cycles played; its colour at 0.5, 1, 2, 3, 4, 6, 8 kHz: {:+.1} {:+.1} {:+.1} {:+.1} {:+.1} {:+.1} {:+.1} dB",
                    share.iter().sum::<usize>(), c(500.0), c(1000.0), c(2000.0), c(3000.0), c(4000.0), c(6000.0), c(8000.0));
            }
            for (channel, fit) in out.iter_mut().zip(&fits) {
                model::correct(std::slice::from_mut(channel), rate, fit, &r.turned, 240, (parts & 1 != 0, parts & 2 != 0));
            }
            // (Argument 13, 0: the engine plays its steady part whatever the recorded cycle had taken out.)
            let follow: Vec<f64> = r.turned.iter().map(|t| shares[t.2]).collect();
            // (The recorded part, each cycle less the mean of its eight neighbours, has that mean's noise over its
            // own: 15 % in power.)
            let share = arg(5, 0.93) as f32;
            let power = |x: &[f32]| x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / x.len().max(1) as f64;
            for (c, channel) in out.iter_mut().enumerate() {
                let engine_part = engines[c].play(&target.t, &target.rpm, &target.load, rate, arg(6, 0.0), model::Phases::Recorded, arg(7, 1.0), (1.0, 400.0),
                    (arg(13, 1.0) > 0.0).then_some(follow.as_slice()), c as u64);
                eprintln!("  channel {c}: the engine {:.1} dB, the recorded part {:.1} dB", 10.0 * power(&engine_part).log10(), 10.0 * power(channel).log10() + 20.0 * (share as f64).max(1e-9).log10());
                for (o, e) in channel.iter_mut().zip(&engine_part) {
                    *o = *o * share + e;
                }
            }
            let peak = out.iter().flatten().fold(0.0f32, |m, v| m.max(v.abs()));
            eprintln!("{:.1} s played; peak {:.2}", out[0].len() as f64 / rate, peak);
            let channels: Vec<&[f32]> = out.iter().map(Vec::as_slice).collect();
            wav::write(&args[4], rate, &channels)?;
        }
        Some("texture") => {
            // texture <sound.wav> <cycles.csv> [throttle from] [to]: what lies between the harmonics. Two cycles
            // taken as one period: its even harmonics are the cycle's own, its odd ones fall midway between them.
            // A sound that repeats exactly has nothing there; noise has as much there as on the harmonics.
            let wav = wav::read(&args[2])?;
            let x = wav.mono();
            let arg = |k: usize, d: f64| args.get(k).and_then(|a| a.parse().ok()).unwrap_or(d);
            if wav.channels.len() > 1 {
                // How alike the two channels are: as they are, and their high frequencies; each at the best of the
                // lags within 2 ms.
                let alike = |a: &[f32], b: &[f32]| {
                    let n = a.len().min(b.len()).min(40 * 48_000);
                    let norm = |v: &[f32]| v[100..n - 100].iter().map(|s| (*s as f64).powi(2)).sum::<f64>().sqrt();
                    (-96i64..=96).map(|lag| {
                        let dot: f64 = (100..n - 100).map(|k| a[k] as f64 * b[(k as i64 + lag) as usize] as f64).sum();
                        (dot / (norm(a) * norm(b)).max(1e-30), lag)
                    }).fold((f64::MIN, 0), |m, v| if v.0 > m.0 { v } else { m })
                };
                let high = |v: &[f32]| -> Vec<f32> { (0..v.len()).map(|n| if n >= 2 { v[n] - 2.0 * v[n - 1] + v[n - 2] } else { 0.0 }).collect() };
                let (l, r) = (&wav.channels[0], &wav.channels[1]);
                let (whole, top) = (alike(l, r), alike(&high(l), &high(r)));
                eprintln!("left and right alike by {:.2} (right {} samples after left), their high frequencies by {:.2}", whole.0, whole.1, top.0);
            }
            let rows: Vec<Vec<f64>> = std::fs::read_to_string(&args[3])?.lines().skip(1)
                .map(|l| l.split(',').map(|v| v.trim().parse().unwrap_or(f64::NAN)).collect()).collect();
            let edges = [177.0, 354.0, 707.0, 1414.0, 2828.0, 5657.0, 11314.0];
            let mut on = [0.0f64; 6];
            let mut between = [0.0f64; 6];
            let mut pairs = 0;
            // And how the high frequencies (the sound's second difference: mostly above 3 kHz) come and go within
            // the cycle: their power by twenty-fourth of a cycle, as each cycle has it, and as the mean cycle has.
            let high: Vec<f32> = (0..x.len()).map(|n| if n >= 2 { x[n] - 2.0 * x[n - 1] + x[n - 2] } else { 0.0 }).collect();
            let mut profile = [0.0f64; 24];
            let (mut within, mut cycles) = (0.0f64, 0usize);
            for w in rows.windows(2) {
                let (a, b) = (w[0][0], w[1][0]);
                if w[0][6] < arg(4, 95.0) || w[0][6] > arg(5, 101.0) || w[0][3] < 0.6 || a < 0.0 || b >= x.len() as f64 {
                    continue;
                }
                let mut own = [0.0f64; 24];
                let mut count = [0usize; 24];
                for n in a.ceil() as usize..b.ceil() as usize {
                    let bin = (((n as f64 - a) / (b - a) * 24.0) as usize).min(23);
                    own[bin] += (high[n] as f64).powi(2);
                    count[bin] += 1;
                }
                let mean = own.iter().zip(&count).map(|(p, c)| p / (*c).max(1) as f64).sum::<f64>() / 24.0;
                if mean <= 0.0 {
                    continue;
                }
                let own: Vec<f64> = own.iter().zip(&count).map(|(p, c)| p / (*c).max(1) as f64 / mean).collect();
                within += (own.iter().map(|v| (v - 1.0).powi(2)).sum::<f64>() / 24.0).sqrt();
                own.iter().zip(profile.iter_mut()).for_each(|(o, p)| *p += o);
                cycles += 1;
            }
            let steady = (profile.iter().map(|p| (p / cycles.max(1) as f64 - 1.0).powi(2)).sum::<f64>() / 24.0).sqrt();
            eprintln!("{cycles} cycles; the high frequencies' power within the cycle varies by {:.2} of its mean in a cycle, by {:.2} in the mean cycle",
                within / cycles.max(1) as f64, steady);
            for w in rows.windows(3) {
                let (a, m, b) = (w[0][0], w[1][0], w[2][0]);
                let alike = ((b - m) / (m - a)).ln().abs() < 0.02;
                let throttle = w[0][6] >= arg(4, 95.0) && w[0][6] <= arg(5, 101.0) && w[1][6] >= arg(4, 95.0) && w[1][6] <= arg(5, 101.0);
                if !alike || !throttle || w[0][3] < 0.6 || w[1][3] < 0.6 || a < 0.0 || b >= x.len() as f64 {
                    continue;
                }
                let f0 = wav.rate / (b - a);
                let h = model::harmonics_to(&x, a, b, (11_000.0 / f0) as usize);
                for (j, v) in h.iter().enumerate() {
                    let f = (j + 1) as f64 * f0;
                    if let Some(band) = edges.windows(2).position(|e| f >= e[0] && f < e[1]) {
                        let p = v.0 * v.0 + v.1 * v.1;
                        if (j + 1) % 2 == 0 { on[band] += p } else { between[band] += p }
                    }
                }
                pairs += 1;
            }
            let mut line = String::new();
            for b in 0..6 {
                line += &format!("  {:.0} Hz: {:+.1} dB", (edges[b] * edges[b + 1]).sqrt(), 10.0 * (between[b] / on[b].max(1e-30)).log10());
            }
            eprintln!("{pairs} pairs of cycles; between the harmonics against on them, by octave:{line}");
        }
        Some("six") => {
            // six <bank.txt> [held out under rpm] [starts]: do six pulses a cycle, each along its own path, explain the
            // steady harmonics' levels better than a filter alone? Fitted on the first channel at and above the rpm
            // given; judged on what was held out, and on the second channel.
            let (sources, rate) = sources(&args[2])?;
            let held = args.get(3).and_then(|a| a.parse::<f64>().ok()).unwrap_or(0.0);
            let starts = args.get(4).and_then(|a| a.parse::<usize>().ok()).unwrap_or(8);
            let templates = model::templates(&sources, rate, Some(0));
            let points = pulses::points(&templates);
            let used: Vec<bool> = templates.iter().map(|t| t.rpm >= held).collect();
            eprintln!("{} steady harmonics of {} templates ({} fitted on)", points.len(), templates.len(), used.iter().filter(|u| **u).count());
            let nothing = vec![0.0; points.len()];
            let plain = pulses::smooth(&templates, sources.len(), &points, &used, &nothing);
            let said_plain: Vec<f64> = points.iter().map(|p| plain.shape(&templates[p.template], p.f)).collect();
            // The paths and what the pulses share, in turn.
            let mut array = nothing.clone();
            let mut paths: Option<pulses::Paths> = None;
            let mut shared = pulses::smooth(&templates, sources.len(), &points, &used, &array);
            for round in 0..4 {
                let rest: Vec<f64> = points.iter().map(|p| p.y - shared.shape(&templates[p.template], p.f)).collect();
                let (p, loss) = pulses::paths(&templates, &points, &used, &rest, if round == 0 { starts } else { 1 }, paths);
                paths = Some(p);
                array = points.iter().map(|q| p.level(q.k, q.f)).collect();
                shared = pulses::smooth(&templates, sources.len(), &points, &used, &array);
                eprintln!("  round {round}: loss {loss:.0}; loudness {:?}; delays (ms) {:?}", p.gain.map(|g| (g * 100.0).round() / 100.0), p.delay.map(|d| (d * 1e5).round() / 100.0));
            }
            let said_six: Vec<f64> = points.iter().zip(&array).map(|(p, a)| shared.shape(&templates[p.template], p.f) + a).collect();
            // The same harmonic of the nearest template fitted on, of the same recording and throttle: its cycles
            // played slower or faster.
            let said_other: Vec<f64> = points.iter().map(|p| {
                let t = &templates[p.template];
                templates.iter().enumerate().filter(|(i, o)| *i != p.template && used[*i] && o.recording == t.recording && o.class == t.class)
                    .min_by(|a, b| (a.1.rpm / t.rpm).ln().abs().total_cmp(&(b.1.rpm / t.rpm).ln().abs()))
                    .map_or(f64::NAN, |(_, o)| 10.0 * (o.mean[p.k - 1].0.powi(2) + o.mean[p.k - 1].1.powi(2) + 1e-30).log10())
            }).collect();
            for (lo, hi) in [(0.0, 7000.0), (7000.0, 8000.0), (8000.0, 9000.0), (9000.0, 10000.0), (10000.0, 11000.0), (11000.0, 12000.0), (12000.0, 20000.0)] {
                let which = |t: &model::Template| t.rpm >= lo && t.rpm < hi;
                let (a, n) = pulses::apart(&templates, &points, &said_plain, &which);
                let (b, _) = pulses::apart(&templates, &points, &said_six, &which);
                let known: Vec<pulses::Point> = points.iter().zip(&said_other).filter(|(_, o)| o.is_finite()).map(|(p, _)| *p).collect();
                let other: Vec<f64> = said_other.iter().copied().filter(|o| o.is_finite()).collect();
                let (c, _) = pulses::apart(&templates, &known, &other, &which);
                if n > 0 {
                    eprintln!("  {lo:6.0} to {hi:6.0} rpm{}: {n:5} harmonics; a filter alone {a:.2} dB from them, six pulses {b:.2} dB, the nearest template's cycles {c:.2} dB",
                        if hi <= held { " (held out)" } else { "" });
                }
            }
            // The second channel, never fitted on: its own filter, the first channel's paths.
            if sources[0].x.len() > 1 {
                let templates = model::templates(&sources, rate, Some(1));
                let points = pulses::points(&templates);
                let all = vec![true; templates.len()];
                let nothing = vec![0.0; points.len()];
                let plain = pulses::smooth(&templates, sources.len(), &points, &all, &nothing);
                let said_plain: Vec<f64> = points.iter().map(|p| plain.shape(&templates[p.template], p.f)).collect();
                if let Some(p) = paths {
                    let array: Vec<f64> = points.iter().map(|q| p.level(q.k, q.f)).collect();
                    let shared = pulses::smooth(&templates, sources.len(), &points, &all, &array);
                    let said_six: Vec<f64> = points.iter().zip(&array).map(|(q, a)| shared.shape(&templates[q.template], q.f) + a).collect();
                    let (a, n) = pulses::apart(&templates, &points, &said_plain, &|_| true);
                    let (b, _) = pulses::apart(&templates, &points, &said_six, &|_| true);
                    eprintln!("  the second channel ({n} harmonics), its own filter: alone {a:.2} dB, with the first channel's six pulses {b:.2} dB");
                }
            }
        }
        Some("shifts") => {
            // shifts <bank.txt> [out.csv]: the recorded upshifts, each against the straight lines its rpm (logarithm)
            // follows before it (150 to 60 ms before) and after it (150 to 350 ms after): how far the rpm is from the
            // line of its side every 10 ms, the level against the level before, and each shift's own figures. The rpm
            // is taken over two cycles at a time (a cut misplaced makes one cycle short and the next long).
            let (sources, rate) = sources(&args[2])?;
            let bank = synth::Bank::join(sources, rate);
            let mono: Vec<f32> = (0..bank.x[0].len()).map(|k| bank.x.iter().map(|c| c[k]).sum::<f32>() / bank.x.len() as f32).collect();
            const FROM: f64 = -0.15;
            const BINS: usize = 50;
            let marks = &bank.cycles.marks;
            let line = |points: &[(f64, f64)]| -> Option<(f64, f64)> {
                let n = points.len() as f64;
                if points.len() < 5 {
                    return None;
                }
                let (mt, mr) = (points.iter().map(|p| p.0).sum::<f64>() / n, points.iter().map(|p| p.1).sum::<f64>() / n);
                let slope = points.iter().map(|p| (p.0 - mt) * (p.1 - mr)).sum::<f64>() / points.iter().map(|p| (p.0 - mt).powi(2)).sum::<f64>().max(1e-12);
                Some((mr - slope * mt, slope))
            };
            let mut away: Vec<Vec<f64>> = vec![Vec::new(); BINS];
            let mut level: Vec<Vec<f64>> = vec![Vec::new(); BINS];
            let mut fit: Vec<Vec<f64>> = vec![Vec::new(); BINS];
            let (mut sizes, mut falls, mut dips, mut dip_at, mut dip_wide, mut under, mut under_at, mut flare, mut sag, mut swing, mut swing_at, mut rise) =
                (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
            let mut shown = 0;
            for s in &bank.shifts {
                if s.cycle < 30 || s.cycle + 50 >= bank.cycles.len() {
                    continue;
                }
                let (from, to) = (s.cycle - 26, s.cycle + 46);
                if (from..to).any(|j| bank.load[j] < 0.9) {
                    continue;
                }
                // (Two cycles at a time, three of those for the middle one.)
                let two: Vec<f64> = (from..to).map(|j| (240.0 * rate / (marks[j + 2] - marks[j])).ln()).collect();
                let r: Vec<f64> = (0..two.len()).map(|k| { let mut w = [two[k.saturating_sub(1)], two[k], two[(k + 1).min(two.len() - 1)]]; w.sort_by(|a, b| a.total_cmp(b)); w[1] }).collect();
                let half = 0.5 * (s.before + s.after);
                let Some(k) = (1..r.len()).rev().find(|k| r[*k - 1] > half && r[*k] <= half) else { continue };
                let at = |k: usize| marks[from + k + 1];
                let centre = at(k - 1) + (r[k - 1] - half) / (r[k - 1] - r[k]).max(1e-9) * (at(k) - at(k - 1));
                let t: Vec<f64> = (0..r.len()).map(|k| (at(k) - centre) / rate).collect();
                let points = |a: f64, b: f64| -> Vec<(f64, f64)> { t.iter().zip(&r).filter(|(t, _)| **t >= a && **t <= b).map(|(t, r)| (*t, *r)).collect() };
                let (Some(pre), Some(post)) = (line(&points(-0.15, -0.06)), line(&points(0.15, 0.35))) else { continue };
                let size = (post.0) - (pre.0);
                if size > -0.05 {
                    continue;
                }
                let d: Vec<f64> = t.iter().zip(&r).map(|(t, r)| if *t < 0.0 { r - (pre.0 + pre.1 * t) } else { r - (post.0 + post.1 * t) }).collect();
                sizes.push(size);
                rise.push(post.1);
                for (t, d) in t.iter().zip(&d) {
                    let bin = (t - FROM) / 0.01;
                    if bin >= 0.0 && (bin as usize) < BINS {
                        away[bin as usize].push(100.0 * d);
                    }
                }
                for j in from..to {
                    let bin = ((0.5 * (marks[j] + marks[j + 1]) - centre) / rate - FROM) / 0.01;
                    if bin >= 0.0 && (bin as usize) < BINS {
                        fit[bin as usize].push(bank.cycles.fit[j] as f64);
                    }
                }
                let rms = |at: f64, half: f64| {
                    let (a, b) = (((at - half) * rate + centre).max(0.0) as usize, (((at + half) * rate + centre) as usize).min(mono.len()));
                    (mono[a..b].iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / (b - a).max(1) as f64).sqrt()
                };
                let before = rms(-0.11, 0.04);
                let l: Vec<f64> = (0..BINS * 2).map(|b| 20.0 * (rms(FROM + 0.005 * (b as f64 + 0.5), 0.005) / before.max(1e-9)).max(1e-6).log10()).collect();
                for b in 0..BINS {
                    level[b].push(0.5 * (l[2 * b] + l[2 * b + 1]));
                }
                // Its own figures. The fall: from a tenth of it done (for the last time) to nine tenths (for the first).
                let part = |k: usize| (r[k] - (pre.0 + pre.1 * t[k])) / ((post.0 + post.1 * t[k]) - (pre.0 + pre.1 * t[k]));
                let begun = (0..r.len()).rev().find(|k| t[*k] < 0.0 && part(*k) < 0.1).map(|k| t[k]).unwrap_or(f64::NAN);
                let done = (0..r.len()).find(|k| t[*k] > begun && part(*k) > 0.9).map(|k| t[k]).unwrap_or(f64::NAN);
                falls.push(1000.0 * (done - begun));
                let within = |a: f64, b: f64| -> Vec<usize> { (0..r.len()).filter(|k| t[*k] >= a && t[*k] <= b).collect() };
                if let Some(k) = within(0.0, 0.12).into_iter().min_by(|a, b| d[*a].total_cmp(&d[*b])) {
                    under.push(100.0 * d[k]);
                    under_at.push(1000.0 * t[k]);
                }
                flare.push(100.0 * within(-0.06, -0.012).into_iter().map(|k| d[k]).fold(f64::MIN, f64::max));
                sag.push(100.0 * within(-0.06, -0.012).into_iter().map(|k| d[k]).fold(f64::MAX, f64::min));
                let lowest = (10..36).min_by(|a, b| l[*a].total_cmp(&l[*b])).unwrap_or(30);
                dips.push(l[lowest]);
                dip_at.push(1000.0 * (FROM + 0.005 * (lowest as f64 + 0.5)));
                dip_wide.push(5.0 * (0..l.len()).filter(|b| l[*b] < 0.5 * l[lowest]).filter(|b| (*b as i64 - lowest as i64).abs() < 30).count() as f64);
                // How it swings after: the rate (5 to 40 Hz) at which its distance from the line turns most.
                let after: Vec<usize> = within(0.02, 0.33);
                let mean = after.iter().map(|k| d[*k]).sum::<f64>() / after.len().max(1) as f64;
                let mut best = (0.0, 0.0);
                let mut f = 5.0;
                while f <= 40.0 {
                    let (mut c, mut q) = (0.0, 0.0);
                    for k in &after {
                        let angle = 2.0 * std::f64::consts::PI * f * t[*k];
                        c += (d[*k] - mean) * angle.cos();
                        q += (d[*k] - mean) * angle.sin();
                    }
                    let size = 2.0 * c.hypot(q) / after.len().max(1) as f64;
                    if size > best.0 {
                        best = (size, f);
                    }
                    f += 0.5;
                }
                swing.push(100.0 * best.0);
                swing_at.push(best.1);
                if shown < 6 && sizes.len() % 30 == 5 {
                    shown += 1;
                    eprintln!("  one of them (falls by {:.1} %): {}", -100.0 * size,
                        t.iter().zip(&d).filter(|(t, _)| **t > -0.1 && **t < 0.3).map(|(t, d)| format!("{:+.0} ms {:+.1} %", 1000.0 * t, 100.0 * d)).collect::<Vec<_>>().join(", "));
                }
            }
            let centile = |v: &[f64], f: f64| -> f64 {
                let mut s: Vec<f64> = v.iter().cloned().filter(|x| x.is_finite()).collect();
                s.sort_by(|a, b| a.total_cmp(b));
                if s.is_empty() { f64::NAN } else { s[((s.len() - 1) as f64 * f) as usize] }
            };
            let three = |v: &[f64]| format!("{:.1} ({:.1} to {:.1})", centile(v, 0.5), centile(v, 0.16), centile(v, 0.84));
            eprintln!("{} upshifts; the rpm falls by {} %; afterwards it rises by {} % a second", sizes.len(),
                three(&sizes.iter().map(|s| 100.0 * (1.0 - s.exp())).collect::<Vec<_>>()), three(&rise.iter().map(|s| 100.0 * s).collect::<Vec<_>>()));
            eprintln!("  the fall takes {} ms; in the 60 ms before, the rpm goes up to {} % over its line and down to {} % under", three(&falls), three(&flare), three(&sag));
            eprintln!("  within 120 ms after it is at most {} % under its line, {} ms after; then it swings by {} % at {} Hz", three(&under), three(&under_at), three(&swing), three(&swing_at));
            eprintln!("  the level dips by {} dB, {} ms from the middle of the fall, for {} ms (under half the dip)", three(&dips), three(&dip_at), three(&dip_wide));
            let mut rows = vec!["t,away,away16,away84,level,level16,level84,fit".to_string()];
            for b in 0..BINS {
                let at = FROM + 0.01 * (b as f64 + 0.5);
                rows.push(format!("{at:.3},{:.3},{:.3},{:.3},{:.3},{:.3},{:.3},{:.3}", centile(&away[b], 0.5), centile(&away[b], 0.16), centile(&away[b], 0.84),
                    centile(&level[b], 0.5), centile(&level[b], 0.16), centile(&level[b], 0.84), centile(&fit[b], 0.5)));
                eprintln!("  {:+5.0} ms: the rpm {:+5.2} % from its line ({:+5.2} to {:+5.2}); level {:+5.1} dB ({:+5.1} to {:+5.1}); like its template {:.2}", 1000.0 * at,
                    centile(&away[b], 0.5), centile(&away[b], 0.16), centile(&away[b], 0.84), centile(&level[b], 0.5), centile(&level[b], 0.16), centile(&level[b], 0.84), centile(&fit[b], 0.5));
            }
            if let Some(path) = args.get(3) {
                std::fs::write(path, rows.join("\n") + "\n")?;
            }
        }
        Some("orders") => {
            // orders <bank.txt> [throttle from=95] [rpm from=10000] [rpm to=12000] [harmonic stands dB=5]
            // [line stands dB=6] [channel=all as one] [throttle to=101]: is there a tone that follows the
            // engine without being one of its cycle's harmonics, or one that comes and goes with the gear? Each
            // recording is read at equal steps of crank angle (512 a cycle), sixteen cycles at a time, so that
            // anything turning with the engine at any ratio is a sharp line; the spectra are averaged gear by gear
            // (the gear from the timing feed).
            let arg = |k: usize, d: f64| args.get(k).and_then(|a| a.parse().ok()).unwrap_or(d);
            const PER: usize = 512;
            const CYCLES: usize = 16;
            const N: usize = PER * CYCLES;
            const TOP: usize = 100;
            let fft = fft::Fft::new(N);
            let window = fft::hann(N);
            let mut sum: Vec<Vec<f64>> = vec![vec![0.0; CYCLES * TOP + 8]; 10];
            let mut frames = vec![0usize; 10];
            for line in std::fs::read_to_string(&args[2])?.lines().filter(|l| !l.trim().is_empty() && !l.starts_with('#') && !l.starts_with("skip")) {
                let p: Vec<&str> = line.split_whitespace().collect();
                let wav = wav::read(p[0])?;
                let x: Vec<f32> = match args.get(8).and_then(|a| a.parse::<usize>().ok()) {
                    Some(c) => wav.channels[c.min(wav.channels.len() - 1)].clone(),
                    None => (0..wav.channels[0].len()).map(|k| wav.channels.iter().map(|c| c[k]).sum::<f32>() / wav.channels.len() as f32).collect(),
                };
                let table = |path: &str| -> std::io::Result<Vec<Vec<f64>>> {
                    Ok(std::fs::read_to_string(path)?.lines().skip(1).map(|l| l.split(',').map(|v| v.trim().parse().unwrap_or(f64::NAN)).collect()).collect())
                };
                let rows = table(p[1])?;
                let feed = table(&p[1].replace("_track.csv.cycles.csv", "_feed.csv"))?;
                // The gear at a time: the feed's, where the samples either side agree.
                let gear = |t: f64| -> Option<usize> {
                    let i = feed.partition_point(|r| r[0] <= t);
                    (i > 0 && i < feed.len() && feed[i - 1][4] == feed[i][4] && feed[i][4] >= 1.0 && feed[i][4] <= 8.0).then(|| feed[i][4] as usize)
                };
                let (mut re, mut im) = (vec![0.0f32; N], vec![0.0f32; N]);
                let mut j = 1;
                while j + CYCLES + 1 < rows.len() {
                    let good = (j..j + CYCLES).all(|k| rows[k][6] >= arg(3, 95.0) && rows[k][6] < arg(9, 101.0) && rows[k][3] >= 0.5 && (rows[k][2] / rows[k - 1][2]).ln().abs() < 0.03
                        && rows[k][2] >= arg(4, 10000.0) && rows[k][2] <= arg(5, 12000.0))
                        && rows[j][0] > 2.0 && rows[j + CYCLES][0] + 2.0 < x.len() as f64;
                    let g = gear(rows[j][1]).filter(|g| Some(*g) == gear(rows[j + CYCLES][1]));
                    if let (true, Some(g)) = (good, g) {
                        for c in 0..CYCLES {
                            let (a, b) = (rows[j + c][0], rows[j + c + 1][0]);
                            for q in 0..PER {
                                let at = a + (b - a) * q as f64 / PER as f64;
                                let (i, f) = (at.floor() as usize, (at - at.floor()) as f32);
                                let (y0, y1, y2, y3) = (x[i - 1], x[i], x[i + 1], x[i + 2]);
                                let v = y1 + 0.5 * f * (y2 - y0 + f * (2.0 * y0 - 5.0 * y1 + 4.0 * y2 - y3 + f * (3.0 * (y1 - y2) + y3 - y0)));
                                re[c * PER + q] = v * window[c * PER + q];
                                im[c * PER + q] = 0.0;
                            }
                        }
                        fft.forward(&mut re, &mut im);
                        let power: Vec<f64> = (0..sum[g].len()).map(|b| (re[b] as f64).powi(2) + (im[b] as f64).powi(2)).collect();
                        let total: f64 = power[CYCLES..].iter().sum::<f64>().max(1e-30);
                        for (s, v) in sum[g].iter_mut().zip(&power) {
                            *s += v / total;
                        }
                        frames[g] += 1;
                        j += CYCLES / 2;
                    } else {
                        j += 1;
                    }
                }
            }
            // Each harmonic of the cycle, gear by gear (dB of the frame's whole power), and what stands between them.
            let level = |g: usize, k: usize| 10.0 * ((CYCLES * k - 2..=CYCLES * k + 2).map(|b| sum[g][b]).sum::<f64>() / frames[g].max(1) as f64 + 1e-12).log10();
            let gears: Vec<usize> = (1..10).filter(|g| frames[*g] >= 20).collect();
            eprintln!("frames by gear: {}", gears.iter().map(|g| format!("{g}: {}", frames[*g])).collect::<Vec<_>>().join(", "));
            for &g in &gears {
                let mut stands = Vec::new();
                for k in 1..=TOP {
                    let mut others: Vec<f64> = gears.iter().filter(|o| **o != g).map(|o| level(*o, k)).collect();
                    others.sort_by(|a, b| a.total_cmp(b));
                    let middle = others[others.len() / 2];
                    if level(g, k) - middle >= arg(6, 5.0) && level(g, k) > -30.0 {
                        stands.push(format!("order {:.1} ({:+.0} dB over the other gears, at {:.0} dB)", k as f64 / 2.0, level(g, k) - middle, level(g, k)));
                    }
                }
                let db = |b: usize| 10.0 * (sum[g][b] / frames[g] as f64 + 1e-12).log10();
                let mut between = Vec::new();
                for b in CYCLES + 4..CYCLES * TOP - 4 {
                    let off = b % CYCLES;
                    if !(4..=CYCLES - 4).contains(&off) || db(b) < db(b - 1) || db(b) < db(b + 1) {
                        continue;
                    }
                    // Against what else lies between the harmonics near it.
                    let mut near: Vec<f64> = (b.saturating_sub(3 * CYCLES)..(b + 3 * CYCLES).min(sum[g].len())).filter(|o| (4..=CYCLES - 4).contains(&(o % CYCLES)) && o.abs_diff(b) > 2).map(db).collect();
                    near.sort_by(|a, b| a.total_cmp(b));
                    let floor = near[near.len() / 2];
                    if db(b) - floor >= arg(7, 6.0) {
                        between.push((db(b) - floor, format!("order {:.2} ({:+.0} dB over what is about it, at {:.0} dB)", b as f64 / (2 * CYCLES) as f64, db(b) - floor, db(b))));
                    }
                }
                between.sort_by(|a, b| b.0.total_cmp(&a.0));
                eprintln!("gear {g}:\n  harmonics louder than in the other gears: {}\n  lines between the harmonics: {}", if stands.is_empty() { "none".to_string() } else { stands.join("; ") },
                    if between.is_empty() { "none".to_string() } else { between.iter().take(8).map(|b| b.1.clone()).collect::<Vec<_>>().join("; ") });
            }
        }
        Some("bursts") => {
            // bursts <sound.wav> <cycles.csv> [throttle from=95] [to=101]: how the power of three bands moves from
            // millisecond to millisecond (5 ms windows every 1 ms), against its own mean over 100 ms: how much it
            // spreads, how far its peaks reach, whether the bands move together, and whether it repeats a cycle or
            // a third of one (240 degrees, the firing pattern's own period) later.
            let wav = wav::read(&args[2])?;
            let x = &wav.channels[0];
            let arg = |k: usize, d: f64| args.get(k).and_then(|a| a.parse().ok()).unwrap_or(d);
            let rows: Vec<Vec<f64>> = std::fs::read_to_string(&args[3])?.lines().skip(1)
                .map(|l| l.split(',').map(|v| v.trim().parse().unwrap_or(f64::NAN)).collect()).collect();
            const N: usize = 256;
            const HOP: usize = 48;
            let spectra = fft::spectra(x, N, HOP, N);
            let frames = spectra.len();
            let edges = [600.0, 2000.0, 5000.0, 11000.0];
            let bin = wav.rate / N as f64;
            let power: Vec<[f64; 3]> = (0..frames).map(|f| {
                let mut p = [0.0; 3];
                for (b, p) in p.iter_mut().enumerate() {
                    let (lo, hi) = ((edges[b] / bin) as usize, ((edges[b + 1] / bin) as usize).min(spectra[f].len()));
                    *p = spectra[f][lo..hi].iter().map(|v| (*v as f64).powi(2)).sum::<f64>() + 1e-20;
                }
                p
            }).collect();
            // Frames in a steady stretch of the throttle asked for, with the cycle's length there (frames).
            let mut cycle = vec![0.0; frames];
            let mut at = 0;
            for (f, c) in cycle.iter_mut().enumerate() {
                let sample = (f * HOP) as f64;
                while at + 1 < rows.len() && rows[at + 1][0] <= sample {
                    at += 1;
                }
                let near: Vec<usize> = (at.saturating_sub(40)..(at + 40).min(rows.len().saturating_sub(1))).filter(|j| (rows[*j][0] - sample).abs() < 0.15 * wav.rate).collect();
                if rows[at][0] <= sample && at + 1 < rows.len() && near.len() > 10
                    && near.iter().all(|&j| rows[j][6] >= arg(4, 95.0) && rows[j][6] <= arg(5, 101.0) && rows[j][3] >= 0.5 && (j == 0 || (rows[j][2] / rows[j - 1][2]).ln().abs() < 0.03)) {
                    *c = (rows[at + 1][0] - rows[at][0]) / HOP as f64;
                }
            }
            const HALF: usize = 50;
            let r: Vec<Option<[f64; 3]>> = (0..frames).map(|f| {
                if f < HALF || f + HALF >= frames || (f - HALF..=f + HALF).any(|k| cycle[k] == 0.0) {
                    return None;
                }
                let mut out = [0.0; 3];
                for (b, o) in out.iter_mut().enumerate() {
                    *o = power[f][b] / ((f - HALF..=f + HALF).map(|k| power[k][b]).sum::<f64>() / (2 * HALF + 1) as f64);
                }
                Some(out)
            }).collect();
            let names = ["600 to 2000 Hz", "2000 to 5000 Hz", "5000 to 11000 Hz"];
            for b in 0..3 {
                let mut v: Vec<f64> = r.iter().flatten().map(|p| p[b]).collect();
                v.sort_by(|a, b| a.total_cmp(b));
                let n = v.len().max(1);
                let spread = (v.iter().map(|p| (p - 1.0).powi(2)).sum::<f64>() / n as f64).sqrt();
                let fourth = v.iter().map(|p| (p - 1.0).powi(4)).sum::<f64>() / n as f64 / spread.powi(4).max(1e-30);
                let centile = |f: f64| 10.0 * v[((n - 1) as f64 * f) as usize].log10();
                // A lag in cycles: the frames that far apart, by the cycle's own length there.
                let repeats = |lag: f64| -> f64 {
                    let (mut top, mut bottom) = (0.0, 0.0);
                    for f in 0..frames {
                        let Some(a) = r[f] else { continue };
                        let Some(Some(c)) = r.get(f + (lag * cycle[f]).round() as usize) else { continue };
                        top += (a[b] - 1.0) * (c[b] - 1.0);
                        bottom += (a[b] - 1.0).powi(2);
                    }
                    top / bottom.max(1e-30)
                };
                let together = if b < 2 {
                    let (mut top, mut one, mut two) = (0.0, 0.0, 0.0);
                    for p in r.iter().flatten() {
                        top += (p[b] - 1.0) * (p[b + 1] - 1.0);
                        one += (p[b] - 1.0).powi(2);
                        two += (p[b + 1] - 1.0).powi(2);
                    }
                    format!("; moves with the band above by {:.2}", top / (one * two).sqrt().max(1e-30))
                } else {
                    String::new()
                };
                eprintln!("  {}: {} frames; spreads by {:.2} of its mean (fourth moment {:.1}); 1 % of frames under {:+.1} dB, 1 % over {:+.1} dB, 0.1 % over {:+.1} dB; repeats by {:.2} a third of a cycle on, {:.2} a cycle on, {:.2} 0.41 of a cycle on{}",
                    names[b], n, spread, fourth, centile(0.01), centile(0.99), centile(0.999), repeats(1.0 / 3.0), repeats(1.0), repeats(0.41), together);
            }
        }
        Some("drift") => {
            // drift <sound.wav> <cycles.csv> [throttle from=95] [to=101]: how each harmonic's own level moves in time
            // (dB, root mean square), at each rate of moving: what is left between its means over 3 cycles and 9,
            // 9 and 33, 33 and 129. Harmonics in three groups.
            let wav = wav::read(&args[2])?;
            let x = &wav.channels[0];
            let arg = |k: usize, d: f64| args.get(k).and_then(|a| a.parse().ok()).unwrap_or(d);
            let rows: Vec<Vec<f64>> = std::fs::read_to_string(&args[3])?.lines().skip(1)
                .map(|l| l.split(',').map(|v| v.trim().parse().unwrap_or(f64::NAN)).collect()).collect();
            let n = rows.len().saturating_sub(1);
            const TOP: usize = 60;
            let good: Vec<bool> = (0..n).map(|i| rows[i][6] >= arg(4, 95.0) && rows[i][6] <= arg(5, 101.0) && rows[i][3] >= 0.5 && rows[i][0] >= 0.0 && rows[i + 1][0] < x.len() as f64
                && (150.0..3000.0).contains(&(rows[i + 1][0] - rows[i][0])) && (i == 0 || (rows[i][2] / rows[i - 1][2]).ln().abs() < 0.03)).collect();
            let level: Vec<Vec<f64>> = (0..n).map(|i| if good[i] {
                model::harmonics_to(x, rows[i][0], rows[i + 1][0], TOP).iter().map(|a| a.0 * a.0 + a.1 * a.1).collect()
            } else { Vec::new() }).collect();
            let groups = [(2usize, 8usize), (9, 24), (25, 60)];
            for (from, to) in groups {
                let mut line = format!("  harmonics {from} to {to}:");
                for (near, far) in [(1usize, 4usize), (4, 16), (16, 64)] {
                    let (mut sum, mut count) = (0.0, 0usize);
                    for k in from..=to {
                        // (Means of the power, then dB: one faint cycle is not a deep hole.)
                        let mean = |i: usize, half: usize| -> Option<f64> {
                            let (a, b) = (i.checked_sub(half)?, i + half);
                            (b < n && (a..=b).all(|j| good[j])).then(|| 10.0 * ((a..=b).map(|j| level[j][k - 1]).sum::<f64>() / (b - a + 1) as f64 + 1e-20).log10())
                        };
                        for i in 0..n {
                            if let (Some(a), Some(b)) = (mean(i, near), mean(i, far)) {
                                sum += (a - b).powi(2);
                                count += 1;
                            }
                        }
                    }
                    line += &format!("  {:.2} dB between {} and {} cycles", (sum / count.max(1) as f64).sqrt(), 2 * near + 1, 2 * far + 1);
                }
                eprintln!("{line}");
            }
        }
        Some("wobble") => {
            // wobble <cycles.csv> [throttle from=95] [to=101]: how unevenly the rpm moves at a steady throttle, away
            // from gear shifts: the rpm over n cycles against the mean of the n before and the n after (%, root mean
            // square, and the middle 68 %'s half width). A cut misplaced by a fixed time gives figures falling as 1/n;
            // a real swing of the engine's speed does not fall so.
            let arg = |k: usize, d: f64| args.get(k).and_then(|a| a.parse().ok()).unwrap_or(d);
            let rows: Vec<Vec<f64>> = std::fs::read_to_string(&args[2])?.lines().skip(1)
                .map(|l| l.split(',').map(|v| v.trim().parse().unwrap_or(f64::NAN)).collect()).collect();
            let n = rows.len().saturating_sub(1);
            let good: Vec<bool> = (0..n).map(|i| rows[i][6] >= arg(3, 95.0) && rows[i][6] <= arg(4, 101.0) && rows[i][3] >= 0.5
                && (i == 0 || (rows[i][2] / rows[i - 1][2]).ln().abs() < 0.03)).collect();
            // (Steady: every cycle within 60 either side is.)
            let mut run = vec![0usize; n + 1];
            for i in 0..n {
                run[i + 1] = run[i] + good[i] as usize;
            }
            let steady = |i: usize| i >= 60 && i + 66 < n && run[i + 60] - run[i - 60] == 120;
            let mut line = String::new();
            for span in [1usize, 2, 4, 8, 16, 32] {
                let rate = |i: usize| (span as f64 / (rows[i + span][0] - rows[i][0])).ln();
                let mut d: Vec<f64> = (60..n.saturating_sub(60)).filter(|i| steady(*i)).map(|i| 100.0 * (rate(i) - 0.5 * (rate(i - span) + rate(i + span)))).collect();
                d.sort_by(|a, b| a.total_cmp(b));
                if d.is_empty() {
                    continue;
                }
                let rms = (d.iter().map(|v| v * v).sum::<f64>() / d.len() as f64).sqrt();
                let half = 0.5 * (d[(d.len() - 1) * 84 / 100] - d[(d.len() - 1) * 16 / 100]);
                line += &format!("  over {span} cycles {rms:.3} % (middle {half:.3} %);");
            }
            eprintln!("{line}");
        }
        Some("shifttone") => {
            // shifttone <bank.txt>: the tone through the recorded upshifts. Each cycle about a shift against the
            // steady full-throttle cycles of its own recording at its own rpm (2 % bins), band by band (dB), every
            // 20 ms from the middle of the fall; and, for comparison, the same recordings' off-throttle cycles
            // against their full-throttle ones.
            let (sources, rate) = sources(&args[2])?;
            let bank = synth::Bank::join(sources, rate);
            let mono: Vec<f32> = (0..bank.x[0].len()).map(|k| bank.x.iter().map(|c| c[k]).sum::<f32>() / bank.x.len() as f32).collect();
            let marks = &bank.cycles.marks;
            let n = bank.cycles.len();
            let edges = [0.0, 300.0, 700.0, 1500.0, 3000.0, 6000.0, 11000.0];
            let bands = |j: usize| -> [f64; 6] {
                let length = marks[j + 1] - marks[j];
                let count = ((11_000.0 * length / rate) as usize).clamp(4, model::K);
                let mut out = [0.0; 6];
                for (k, a) in model::harmonics_to(&mono, marks[j], marks[j + 1], count).iter().enumerate() {
                    let f = (k + 1) as f64 * rate / length;
                    if let Some(b) = (0..6).find(|b| f >= edges[*b] && f < edges[*b + 1]) {
                        out[b] += a.0 * a.0 + a.1 * a.1;
                    }
                }
                out
            };
            let mut near = vec![false; n];
            for s in &bank.shifts {
                for j in s.cycle.saturating_sub(40)..(s.cycle + 60).min(n) {
                    near[j] = true;
                }
            }
            let bin = |j: usize| (bank.rpm[j] / 0.02).round() as i64;
            let mut steady: std::collections::HashMap<(usize, i64, usize), ([f64; 6], usize)> = std::collections::HashMap::new();
            for j in 0..n {
                let class = model::class(bank.load[j]);
                if bank.usable[j] && bank.cycles.fit[j] >= 0.7 && !near[j] && class != 1 {
                    let e = steady.entry((bank.origin[j], bin(j), class)).or_insert(([0.0; 6], 0));
                    for (s, v) in e.0.iter_mut().zip(bands(j)) {
                        *s += v;
                    }
                    e.1 += 1;
                }
            }
            let centile = |v: &mut Vec<f64>, f: f64| -> f64 {
                v.sort_by(|a, b| a.total_cmp(b));
                if v.is_empty() { f64::NAN } else { v[((v.len() - 1) as f64 * f) as usize] }
            };
            let mut off: Vec<Vec<f64>> = vec![Vec::new(); 7];
            for ((origin, b, class), (sum, count)) in &steady {
                if let (2, Some((full, full_count))) = (*class, steady.get(&(*origin, *b, 0))) {
                    if *count >= 20 && *full_count >= 20 {
                        for k in 0..6 {
                            off[k].push(10.0 * ((sum[k] / *count as f64) / (full[k] / *full_count as f64)).log10());
                        }
                        off[6].push(10.0 * ((sum.iter().sum::<f64>() / *count as f64) / (full.iter().sum::<f64>() / *full_count as f64)).log10());
                    }
                }
            }
            eprintln!("off the throttle against full throttle at the same rpm ({} bins), dB by band (to 300, 700, 1500, 3000, 6000, 11000 Hz; the whole): {}", off[0].len(),
                off.iter_mut().map(|v| format!("{:+.1}", centile(v, 0.5))).collect::<Vec<_>>().join("  "));
            const FROM: f64 = -0.13;
            const BINS: usize = 19;
            let mut through: Vec<Vec<Vec<f64>>> = vec![vec![Vec::new(); 7]; BINS];
            for s in &bank.shifts {
                if s.cycle < 30 || s.cycle + 50 >= n {
                    continue;
                }
                let half = 0.5 * (s.before + s.after);
                let Some(k) = (s.cycle - 8..s.cycle + 8).rev().find(|k| bank.rpm[*k - 1] > half && bank.rpm[*k] <= half) else { continue };
                let centre = marks[k];
                for j in s.cycle - 26..s.cycle + 46 {
                    let at = ((0.5 * (marks[j] + marks[j + 1]) - centre) / rate - FROM) / 0.02;
                    let Some((full, count)) = steady.get(&(bank.origin[j], bin(j), 0)).filter(|e| e.1 >= 20) else { continue };
                    if at >= 0.0 && (at as usize) < BINS {
                        let b = bands(j);
                        for k in 0..6 {
                            through[at as usize][k].push(10.0 * (b[k] / (full[k] / *count as f64)).max(1e-9).log10());
                        }
                        through[at as usize][6].push(10.0 * (b.iter().sum::<f64>() / (full.iter().sum::<f64>() / *count as f64)).max(1e-9).log10());
                    }
                }
            }
            for (b, v) in through.iter_mut().enumerate() {
                eprintln!("  {:+5.0} ms ({} cycles): {}", 1000.0 * (FROM + 0.02 * (b as f64 + 0.5)), v[0].len(), v.iter_mut().map(|v| format!("{:+.1}", centile(v, 0.5))).collect::<Vec<_>>().join("  "));
            }
        }
        Some("lift") => {
            // lift <bank.txt> [on]: the sound through the driver's lifts (full throttle for half a second, then none
            // for half a second), laid over one another at the instant the feed's throttle passes a half; with "on",
            // through the throttle coming back instead. Every 50 ms: the level by band against the level before
            // (dB, median over the events; no cycle is left out for fitting badly), how much lies between the
            // harmonics against on them from 300 to 3000 Hz (dB), the rpm, and the brake. The feed has a sample every
            // 0.27 s, so the instant is known to 0.15 s or so.
            let on = args.get(3).is_some_and(|a| a == "on");
            const FROM: f64 = -1.0;
            const STEP: f64 = 0.05;
            const BINS: usize = 60;
            let edges = [100.0, 300.0, 700.0, 1500.0, 3000.0, 6000.0, 11000.0];
            const N: usize = 1024;
            const HOP: usize = 480;
            let mut level: Vec<Vec<Vec<f64>>> = vec![vec![Vec::new(); 7]; BINS];
            let mut between: Vec<Vec<f64>> = vec![Vec::new(); BINS];
            let mut revs: Vec<Vec<f64>> = vec![Vec::new(); BINS];
            let mut brake: Vec<Vec<f64>> = vec![Vec::new(); BINS];
            let mut events = 0;
            for line in std::fs::read_to_string(&args[2])?.lines().filter(|l| !l.trim().is_empty() && !l.starts_with('#') && !l.starts_with("skip")) {
                let p: Vec<&str> = line.split_whitespace().collect();
                let wav = wav::read(p[0])?;
                let x = wav.mono();
                let rate = wav.rate;
                let rows: Vec<Vec<f64>> = std::fs::read_to_string(p[1])?.lines().skip(1)
                    .map(|l| l.split(',').map(|v| v.trim().parse().unwrap_or(f64::NAN)).collect()).collect();
                let spectra = fft::spectra(&x, N, HOP, N);
                let bin = rate / N as f64;
                let band = |frame: usize, b: usize| -> f64 {
                    let (lo, hi) = ((edges[b] / bin) as usize, ((edges[b + 1] / bin) as usize).min(spectra[frame].len()));
                    spectra[frame][lo..hi].iter().map(|v| (*v as f64).powi(2)).sum::<f64>()
                };
                // The events: the throttle passing a half between two cycles, steady either side.
                let (was, is) = if on { (0.0, 100.0) } else { (100.0, 0.0) };
                let near = |v: f64, to: f64| (v - to).abs() <= 5.0;
                let mut i = 1;
                while i < rows.len() {
                    let passes = (rows[i - 1][6] - 50.0) * (rows[i][6] - 50.0) <= 0.0 && (rows[i][6] - rows[i - 1][6]) * (is - was) > 0.0;
                    let t0 = rows[i][1];
                    let steady = |a: f64, b: f64, to: f64| {
                        let within: Vec<&Vec<f64>> = rows.iter().filter(|r| r[1] >= t0 + a && r[1] <= t0 + b).collect();
                        within.len() > 10 && within.iter().all(|r| near(r[6], to))
                    };
                    if !(passes && steady(-0.9, -0.4, was) && steady(0.4, 0.9, is)) {
                        i += 1;
                        continue;
                    }
                    events += 1;
                    let centre = rows[i][0];
                    let frame = |at: f64| ((centre + at * rate) / HOP as f64).round().max(0.0) as usize;
                    let mean = |b: usize, a: f64, z: f64| -> f64 {
                        let (lo, hi) = (frame(a), frame(z).min(spectra.len() - 1));
                        (lo..=hi).map(|f| if b < 6 { band(f, b) } else { (0..6).map(|k| band(f, k)).sum() }).sum::<f64>() / (hi - lo + 1) as f64
                    };
                    for q in 0..BINS {
                        let at = FROM + STEP * q as f64;
                        if frame(at + STEP) >= spectra.len() {
                            break;
                        }
                        for b in 0..7 {
                            level[q][b].push(10.0 * (mean(b, at, at + STEP) / mean(b, -0.9, -0.4).max(1e-20)).max(1e-9).log10());
                        }
                    }
                    // Cycle by cycle about it: between the harmonics against on them, two cycles as one period.
                    for w in rows.windows(3).skip(i.saturating_sub(200)).take(500) {
                        let q = ((w[1][1] - t0 - FROM) / STEP).floor();
                        if q < 0.0 || q as usize >= BINS {
                            continue;
                        }
                        revs[q as usize].push(w[1][2]);
                        brake[q as usize].push(w[1][7]);
                        let (a, m, b) = (w[0][0], w[1][0], w[2][0]);
                        if ((b - m) / (m - a)).ln().abs() > 0.03 || a < 0.0 || b >= x.len() as f64 {
                            continue;
                        }
                        let f0 = rate / (b - a);
                        let (mut even, mut odd) = (0.0, 0.0);
                        for (j, v) in model::harmonics_to(&x, a, b, (3000.0 / f0) as usize).iter().enumerate() {
                            if (j + 1) as f64 * f0 >= 300.0 {
                                if (j + 1) % 2 == 0 { even += v.0 * v.0 + v.1 * v.1 } else { odd += v.0 * v.0 + v.1 * v.1 }
                            }
                        }
                        between[q as usize].push(10.0 * (odd / even.max(1e-30)).max(1e-9).log10());
                    }
                    i += 40;
                }
            }
            let middle = |v: &mut Vec<f64>| -> f64 {
                v.sort_by(|a, b| a.total_cmp(b));
                if v.is_empty() { f64::NAN } else { v[v.len() / 2] }
            };
            eprintln!("{events} events; by band to 300, 700, 1500, 3000, 6000, 11000 Hz, then the whole:");
            for q in 0..BINS {
                eprintln!("  {:+5.2} s: {}   between the harmonics {:+5.1} dB   {:5.0} rpm   brake {:3.0}", FROM + STEP * (q as f64 + 0.5),
                    level[q].iter_mut().map(|v| format!("{:+5.1}", middle(v))).collect::<Vec<_>>().join(" "), middle(&mut between[q]), middle(&mut revs[q]), middle(&mut brake[q]));
            }
        }
        Some("braps") => {
            // braps <sound.wav> <cycles.csv> [channel=0] [over dB=6] [list]: bursts of some tens of milliseconds. The
            // power from 750 to 12000 Hz every 5 ms (10 ms windows) against its own quiet level over the 0.6 s about
            // it (the fifth of the frames there that are quietest lie under it); a burst is 15 to 250 ms of it
            // standing over the threshold. Stretches turned down or muted are left out. By the pedal: how far the
            // level swings about its middle (dB, from the 5th centile to the 95th), how many bursts a second, how
            // long, how high, how much of the time is burst, and how many come with the revs jumping up (a
            // downshift: 6 % within 60 ms). Then the sound through the downshifts themselves, off the pedal: each
            // band every 10 ms against the 0.2 s before (dB, the middle over the downshifts).
            let wav = wav::read(&args[2])?;
            let x = &wav.channels[args.get(4).and_then(|a| a.parse::<usize>().ok()).unwrap_or(0).min(wav.channels.len() - 1)];
            let threshold = args.get(5).and_then(|a| a.parse::<f64>().ok()).unwrap_or(6.0);
            let rows: Vec<Vec<f64>> = std::fs::read_to_string(&args[3])?.lines().skip(1)
                .map(|l| l.split(',').map(|v| v.trim().parse().unwrap_or(f64::NAN)).collect()).filter(|r: &Vec<f64>| r.len() > 7 && r[2].is_finite()).collect();
            let mut spans: Vec<(usize, usize, usize)> = Vec::new();
            let mut swing: [Vec<f64>; 3] = [Vec::new(), Vec::new(), Vec::new()];
            let mut burst_time = [0.0f64; 3];
            const N: usize = 512;
            const HOP: usize = 240;
            let spectra = fft::spectra(x, N, HOP, N);
            let frames = spectra.len();
            let bin = wav.rate / N as f64;
            let edges = [300.0, 750.0, 1500.0, 3000.0, 6000.0, 12000.0];
            let band = |f: usize, lo: f64, hi: f64| spectra[f][(lo / bin) as usize..((hi / bin) as usize).min(spectra[f].len())].iter().map(|v| (*v as f64).powi(2)).sum::<f64>();
            let p: Vec<f64> = (0..frames).map(|f| band(f, 750.0, 12000.0)).collect();
            let whole: Vec<f64> = (0..frames).map(|f| band(f, 300.0, 12000.0)).collect();
            let middle = |v: &[f64]| -> f64 {
                let mut s = v.to_vec();
                s.sort_by(|a, b| a.total_cmp(b));
                s[s.len() / 2]
            };
            let usual = middle(&whole);
            // Left out: the whole a quarter of its usual power or less over the 0.6 s about (turned down, muted).
            let mut base = vec![0.0; frames];
            let mut mid = vec![0.0; frames];
            let mut down = vec![false; frames];
            let mut f = 0;
            while f < frames {
                let (a, z) = (f.saturating_sub(60), (f + 60).min(frames));
                let mut near = p[a..z].to_vec();
                near.sort_by(|a, b| a.total_cmp(b));
                let w = middle(&whole[a..z]);
                for g in f..(f + 5).min(frames) {
                    base[g] = near[near.len() / 5];
                    mid[g] = near[near.len() / 2];
                    down[g] = w < 0.25 * usual;
                }
                f += 5;
            }
            let left_out = |f: usize| (f.saturating_sub(100)..(f + 100).min(frames)).any(|g| down[g]);
            let over: Vec<f64> = (0..frames).map(|f| 10.0 * (p[f] / base[f].max(1e-12)).max(1e-9).log10()).collect();
            // The cycle at a sample, and the revs there.
            let cycle_at = |sample: f64| rows.partition_point(|r| r[0] <= sample).saturating_sub(1);
            let revs_at = |sample: f64| rows[cycle_at(sample)][2];
            let jumps = |sample: f64| -> bool {
                (-6..=6).any(|k| {
                    let t = sample + k as f64 * 0.01 * wav.rate;
                    (revs_at(t + 0.03 * wav.rate) / revs_at(t - 0.03 * wav.rate)).ln() > 0.06
                })
            };
            let mut found: [Vec<(f64, f64, bool)>; 3] = [Vec::new(), Vec::new(), Vec::new()];
            let mut seconds = [0.0f64; 3];
            let class = |f: usize| -> Option<usize> {
                let r = &rows[cycle_at((f * HOP) as f64)];
                ((f * HOP) as f64 >= rows[0][0] && ((f * HOP) as f64) < rows[rows.len() - 1][0] && r[6].is_finite() && !left_out(f)).then(|| if r[6] >= 95.0 { 0 } else if r[6] > 5.0 { 1 } else { 2 })
            };
            let mut f = 0;
            while f < frames {
                let Some(c) = class(f) else { f += 1; continue };
                seconds[c] += HOP as f64 / wav.rate;
                swing[c].push(10.0 * (p[f] / mid[f].max(1e-12)).max(1e-9).log10());
                if over[f] < threshold {
                    f += 1;
                    continue;
                }
                let mut z = f;
                while z + 1 < frames && over[z + 1] >= threshold {
                    z += 1;
                }
                let lasts = (z - f + 1) as f64 * HOP as f64 / wav.rate;
                if (0.015..=0.25).contains(&lasts) {
                    let high = over[f..=z].iter().cloned().fold(f64::MIN, f64::max);
                    let shifted = jumps(((f + z) / 2 * HOP) as f64);
                    found[c].push((lasts, high, shifted));
                    spans.push((f, z, c));
                    burst_time[c] += lasts;
                    if args.get(6).is_some() {
                        let r = &rows[cycle_at((f * HOP) as f64)];
                        eprintln!("    {:7.2} s: {:3.0} ms, {:+5.1} dB  {:5.0} rpm  throttle {:3.0}  brake {:3.0}{}", (f * HOP) as f64 / wav.rate, 1000.0 * lasts, high, r[2], r[6], r[7], if shifted { "  with a downshift" } else { "" });
                    }
                }
                seconds[c] += (z - f) as f64 * HOP as f64 / wav.rate;
                f = z + 1;
            }
            for (c, name) in ["full throttle", "part", "off"].iter().enumerate() {
                let v = &found[c];
                let mid = |k: usize| middle(&v.iter().map(|b| if k == 0 { b.0 } else { b.1 }).collect::<Vec<_>>());
                swing[c].sort_by(|a, b| a.total_cmp(b));
                let q = |f: f64| swing[c].get(((swing[c].len().max(1) - 1) as f64 * f) as usize).copied().unwrap_or(f64::NAN);
                let swings = format!("the level swings from {:+.1} to {:+.1} dB about its middle", q(0.05), q(0.95));
                if v.is_empty() {
                    eprintln!("  {name}: {:.1} s, {swings}; no bursts", seconds[c]);
                } else {
                    eprintln!("  {name}: {:.1} s, {swings}; {} bursts ({:.2} a second, {:.0} % of the time), lasting {:.0} ms and {:+.1} dB over the quiet level at the middle; {} of them with a downshift",
                        seconds[c], v.len(), v.len() as f64 / seconds[c].max(1e-9), 100.0 * burst_time[c] / seconds[c].max(1e-9), 1000.0 * mid(0), mid(1), v.iter().filter(|b| b.2).count());
                }
            }
            // The downshifts off the pedal: the cycle where the revs rise fastest, 6 % over 60 ms, 0.15 s apart.
            let mut shifts: Vec<f64> = Vec::new();
            for i in 3..rows.len().saturating_sub(3) {
                let s = rows[i][0];
                let rise = (revs_at(s + 0.03 * wav.rate) / revs_at(s - 0.03 * wav.rate)).ln();
                let best = (-3i64..=3).all(|k| { let t = rows[(i as i64 + k) as usize][0]; (revs_at(t + 0.03 * wav.rate) / revs_at(t - 0.03 * wav.rate)).ln() <= rise });
                if rise > 0.06 && best && rows[i][6] <= 20.0 && !left_out((s / HOP as f64) as usize) && shifts.last().is_none_or(|l| s - l > 0.15 * wav.rate) {
                    shifts.push(s);
                }
            }
            // How high the level stands over the quiet level within 60 ms of a downshift, and away from any.
            let centiles = |v: &mut Vec<f64>| -> String {
                v.sort_by(|a, b| a.total_cmp(b));
                if v.is_empty() { return "none".to_string(); }
                [0.1, 0.25, 0.5, 0.75, 0.9].iter().map(|q| format!("{:+.1}", v[((v.len() - 1) as f64 * q) as usize])).collect::<Vec<_>>().join(" ")
            };
            let top = |f: usize| (f.saturating_sub(12)..(f + 13).min(frames)).map(|g| over[g]).fold(f64::MIN, f64::max);
            let mut at_shift: Vec<f64> = shifts.iter().map(|s| top((s / HOP as f64) as usize)).collect();
            let mut away: Vec<f64> = (0..frames).step_by(30).filter(|f| class(*f) == Some(2) && shifts.iter().all(|s| (s - (*f * HOP) as f64).abs() > 0.15 * wav.rate)).map(top).collect();
            eprintln!("  the level over the quiet level, at its highest within 60 ms (10th, 25th, 50th, 75th, 90th centile, dB): at the {} downshifts off the pedal {}; off the pedal away from them {} ({})",
                shifts.len(), centiles(&mut at_shift), centiles(&mut away), away.len());
            // The bursts off full throttle: when against the nearest downshift, what bands, and how much of a
            // burst is on the firing frequency's harmonics against between them.
            let mut when: Vec<f64> = spans.iter().filter(|b| b.2 != 0).filter_map(|b| {
                let middle = ((b.0 + b.1) / 2 * HOP) as f64;
                shifts.iter().map(|s| 1000.0 * (middle - s) / wav.rate).filter(|d| d.abs() < 100.0).min_by(|a, b| a.abs().total_cmp(&b.abs()))
            }).collect();
            eprintln!("  the bursts' middles against the downshift's (ms): {}", centiles(&mut when));
            let mut profile = String::new();
            for b in 0..5 {
                let mut v: Vec<f64> = spans.iter().filter(|s| s.2 != 0).map(|s| {
                    let (a, z) = (s.0.saturating_sub(60), (s.1 + 60).min(frames));
                    let mut near: Vec<f64> = (a..z).map(|f| band(f, edges[b], edges[b + 1])).collect();
                    near.sort_by(|a, b| a.total_cmp(b));
                    let inside = (s.0..=s.1).map(|f| band(f, edges[b], edges[b + 1])).sum::<f64>() / (s.1 - s.0 + 1) as f64;
                    10.0 * (inside / near[near.len() / 5].max(1e-12)).max(1e-9).log10()
                }).collect();
                v.sort_by(|a, b| a.total_cmp(b));
                profile += &format!(" {:+.1}", v.get(v.len() / 2).copied().unwrap_or(f64::NAN));
            }
            eprintln!("  the bursts over the quiet level by band (dB, the middle):{profile}");
            let comb = |f: usize| -> f64 {
                let fire = revs_at((f * HOP) as f64) / 20.0;
                let (mut on, mut off, mut n_on, mut n_off) = (0.0, 0.0, 0usize, 0usize);
                for k in (750.0 / bin) as usize..(6000.0 / bin) as usize {
                    let d = (k as f64 * bin / fire - (k as f64 * bin / fire).round()).abs();
                    let v = (spectra[f][k] as f64).powi(2);
                    if d < 0.2 { on += v; n_on += 1 } else if d > 0.3 { off += v; n_off += 1 }
                }
                10.0 * ((on / n_on.max(1) as f64) / (off / n_off.max(1) as f64).max(1e-12)).max(1e-9).log10()
            };
            let in_burst = |f: usize| spans.iter().any(|s| f >= s.0 && f <= s.1);
            let mut groups: [Vec<f64>; 3] = [Vec::new(), Vec::new(), Vec::new()];
            for f in 0..frames {
                match class(f) {
                    Some(0) if !in_burst(f) => groups[0].push(comb(f)),
                    Some(2) if !in_burst(f) => groups[1].push(comb(f)),
                    Some(1) | Some(2) if in_burst(f) => groups[2].push(comb(f)),
                    _ => {}
                }
            }
            eprintln!("  on the firing frequency's harmonics against between them, 750 to 6000 Hz (dB, the middle): full throttle {:+.1}, off the pedal between bursts {:+.1}, in the bursts {:+.1}",
                middle(&groups[0]), middle(&groups[1]), if groups[2].is_empty() { f64::NAN } else { middle(&groups[2]) });
            eprintln!("  {} downshifts off the pedal; through them, bands to {}, then the whole:", shifts.len(), edges[1..].iter().map(|e| format!("{e:.0}")).collect::<Vec<_>>().join(", "));
            if shifts.len() >= 3 {
                for step in -8i64..=20 {
                    let mut line = format!("    {:+4} ms:", step * 10);
                    for b in 0..6 {
                        let (lo, hi) = if b < 5 { (edges[b], edges[b + 1]) } else { (300.0, 12000.0) };
                        let v: Vec<f64> = shifts.iter().filter_map(|s| {
                            let f0 = (s / HOP as f64) as i64;
                            let mean = |a: i64, z: i64| -> Option<f64> {
                                (a >= 0 && (z as usize) < frames).then(|| (a..=z).map(|f| band(f as usize, lo, hi)).sum::<f64>() / (z - a + 1) as f64)
                            };
                            Some(10.0 * (mean(f0 + 2 * step, f0 + 2 * step + 1)? / mean(f0 - 60, f0 - 20)?.max(1e-12)).max(1e-9).log10())
                        }).collect();
                        line += &format!(" {:+5.1}", if v.is_empty() { f64::NAN } else { middle(&v) });
                    }
                    let r: Vec<f64> = shifts.iter().map(|s| 100.0 * (revs_at(s + step as f64 * 0.01 * wav.rate) / revs_at(s - 0.1 * wav.rate)).ln()).collect();
                    eprintln!("{line}   revs {:+5.1} %", middle(&r));
                }
            }
        }
        Some("added") => {
            // added <sound.wav> <from s> <to s> <ref from s> <ref to s> [channel=0] [band from Hz=3000] [to Hz=16000]:
            // what a stretch of a recording has over a reference stretch of it (the same engine at the same revs,
            // gear and pedal without the thing in question: the plank on the ground, say). By third octave: the
            // stretch over the reference (dB), and what is added, the one less the other, against the reference's
            // whole power (dB; a dash where nothing is). Then how the band named comes and goes, 10 ms at a time:
            // its level over the reference's middle at the 5th, 25th, 50th, 75th and 95th centile, for the stretch
            // and for the reference itself; the same of what is added alone (the stretch less the reference's
            // middle) about its own middle; and how long a swing of the level lasts (how alike the level is to
            // itself so many ms later, 1 the same, 0 not at all).
            let wav = wav::read(&args[2])?;
            let num = |k: usize, d: f64| args.get(k).and_then(|a| a.parse::<f64>().ok()).unwrap_or(d);
            let x = &wav.channels[(num(7, 0.0) as usize).min(wav.channels.len() - 1)];
            let cut = |from: f64, to: f64| &x[((from * wav.rate) as usize).min(x.len())..((to * wav.rate) as usize).min(x.len())];
            let (here, there) = (cut(num(3, 0.0), num(4, 1.0)), cut(num(5, 0.0), num(6, 1.0)));
            const N: usize = 2048;
            let bin = wav.rate / N as f64;
            let edges: Vec<f64> = (0..=26).map(|k| 44.7 * 2f64.powf(k as f64 / 3.0)).collect();
            let bands = |part: &[f32]| -> Vec<f64> {
                let spectra = fft::spectra(part, N, N / 4, N);
                edges.windows(2).map(|e| {
                    let (lo, hi) = ((e[0] / bin).round() as usize, ((e[1] / bin).round() as usize).min(N / 2));
                    spectra.iter().map(|row| row[lo..hi.max(lo + 1)].iter().map(|v| (*v as f64).powi(2)).sum::<f64>()).sum::<f64>() / spectra.len().max(1) as f64
                }).collect()
            };
            let (a, b) = (bands(here), bands(there));
            let whole: f64 = b.iter().sum();
            eprintln!("the whole: {:+.1} dB over the reference; what is added: {:+.1} dB against the reference's whole", 10.0 * (a.iter().sum::<f64>() / whole).log10(), 10.0 * ((a.iter().sum::<f64>() - whole).max(1e-30) / whole).log10());
            let mut line = String::from("by third octave, over the reference | added against the reference's whole (dB):");
            for k in 0..a.len() {
                let added = a[k] - b[k];
                line += &format!("  {:.0}Hz {:+.1} | {}", (edges[k] * edges[k + 1]).sqrt(), 10.0 * (a[k] / b[k].max(1e-30)).log10(), if added > 0.1 * b[k] { format!("{:.1}", 10.0 * (added / whole).log10()) } else { "-".to_string() });
            }
            eprintln!("{line}");
            // The band's power 10 ms at a time (windows of 512, a step of 240).
            const W: usize = 512;
            const STEP: usize = 240;
            let series = |part: &[f32]| -> Vec<f64> {
                let (lo, hi) = ((num(8, 3000.0) / (wav.rate / W as f64)).round() as usize, ((num(9, 16_000.0) / (wav.rate / W as f64)).round() as usize).min(W / 2));
                fft::spectra(part, W, STEP, W).iter().map(|row| row[lo..hi].iter().map(|v| (*v as f64).powi(2)).sum::<f64>()).filter(|p| *p > 0.0).collect()
            };
            let (p, q) = (series(here), series(there));
            let centile = |v: &[f64], c: f64| { let mut s = v.to_vec(); s.sort_by(|a, b| a.total_cmp(b)); s[((s.len() - 1) as f64 * c) as usize] };
            let middle = centile(&q, 0.5);
            let row = |v: &[f64], over: f64| [0.05, 0.25, 0.5, 0.75, 0.95].iter().map(|c| format!("{:+.1}", 10.0 * (centile(v, *c) / over).max(1e-9).log10())).collect::<Vec<_>>().join(" ");
            eprintln!("the band {:.0} to {:.0} Hz over the reference's middle, 10 ms at a time (5th to 95th centile, dB): the stretch {}; the reference {}", num(8, 3000.0), num(9, 16_000.0), row(&p, middle), row(&q, middle));
            let own: Vec<f64> = p.iter().map(|v| (v - middle).max(1e-3 * middle)).collect();
            eprintln!("what is added alone, about its own middle (dB): {}; its middle {:+.1} dB against the reference's middle", row(&own, centile(&own, 0.5)), 10.0 * (centile(&own, 0.5) / middle).log10());
            let alike = |v: &[f64], lag: usize| -> f64 {
                let l: Vec<f64> = v.iter().map(|p| p.max(1e-30).ln()).collect();
                let mean = l.iter().sum::<f64>() / l.len() as f64;
                let var: f64 = l.iter().map(|x| (x - mean).powi(2)).sum::<f64>();
                (0..l.len().saturating_sub(lag)).map(|i| (l[i] - mean) * (l[i + lag] - mean)).sum::<f64>() / var.max(1e-30)
            };
            let lags = [1usize, 2, 4, 8, 16, 40, 100, 200];
            eprintln!("how alike the level is to itself later: {}", lags.iter().map(|l| format!("{} ms: the stretch {:.2}, what is added {:.2}, the reference {:.2}", 5 * l, alike(&p, *l), alike(&own, *l), alike(&q, *l))).collect::<Vec<_>>().join("; "));
        }
        Some("floor") => {
            // floor <sound.wav> <cycles.csv> <from s> <to s> <ref from s> <ref to s> [channel=0]: what a stretch has
            // over a reference stretch between the engine's harmonics, where a plain comparison sees only the
            // engine (see ground::floor). By third octave: the share of the reference's band that is floor (dB),
            // the stretch's floor over the reference's (dB), and what is added against the reference's whole (dB; a
            // dash where the floor rises by less than a tenth).
            let wav = wav::read(&args[2])?;
            let rows: Vec<Vec<f64>> = std::fs::read_to_string(&args[3])?.lines().skip(1)
                .map(|l| l.split(',').map(|v| v.trim().parse().unwrap_or(f64::NAN)).collect()).collect();
            let num = |k: usize, d: f64| args.get(k).and_then(|a| a.parse::<f64>().ok()).unwrap_or(d);
            let x = &wav.channels[(num(8, 0.0) as usize).min(wav.channels.len() - 1)];
            let edges = ground::edges();
            let measure = |from: f64, to: f64| ground::floor(x, wav.rate, &rows, from, to);
            let (here, _, revs) = measure(num(4, 0.0), num(5, 1.0));
            let (there, whole, other) = measure(num(6, 0.0), num(7, 1.0));
            eprintln!("the stretch about {revs:.0} rpm, the reference about {other:.0} rpm");
            let db = |v: f64| 10.0 * v.max(1e-30).log10();
            let mut sum = 0.0;
            for (b, e) in edges.windows(2).enumerate() {
                let added = here[b].0 - there[b].0;
                if !added.is_finite() {
                    eprintln!("  {:6.0} Hz: nothing between the harmonics; its whole band {:+5.1} dB", (e[0] * e[1]).sqrt(), db(here[b].1 / there[b].1));
                    continue;
                }
                sum += added.max(0.0);
                eprintln!("  {:6.0} Hz: the reference's floor {:+5.1} dB of its band; the stretch's floor over it {:+5.1} dB, its whole band {:+5.1} dB; added {}",
                    (e[0] * e[1]).sqrt(), db(there[b].0 / there[b].1), db(here[b].0 / there[b].0), db(here[b].1 / there[b].1),
                    if added > 0.1 * there[b].0 { format!("{:.1} dB against the reference's whole", db(added / whole)) } else { "-".to_string() });
            }
            eprintln!("added in all: {:.1} dB against the reference's whole", db(sum / whole));
        }
        Some("across") => {
            // across <sound.wav> <from s> <to s> [band from Hz=9000] [to Hz=16000]: how alike a band is in the two
            // channels of a stretch, and in its own two halves. The two channels' coherence in the band (1 the same
            // sound, 0 unrelated); how alike their levels move, 10 ms at a time (the levels' logarithms, 1 together,
            // 0 each its own way); and the same between the band's lower and upper half in the first channel.
            let wav = wav::read(&args[2])?;
            let num = |k: usize, d: f64| args.get(k).and_then(|a| a.parse::<f64>().ok()).unwrap_or(d);
            const W: usize = 512;
            const STEP: usize = 240;
            let (a, z) = ((num(3, 0.0) * wav.rate) as usize, ((num(4, 1.0) * wav.rate) as usize).min(wav.channels[0].len()));
            let (lo, hi) = ((num(5, 9000.0) / (wav.rate / W as f64)).round() as usize, ((num(6, 16_000.0) / (wav.rate / W as f64)).round() as usize).min(W / 2));
            let fft = fft::Fft::new(W);
            let window = fft::hann(W);
            let frames = (z - a - W) / STEP;
            let spectrum = |c: usize, f: usize| -> (Vec<f32>, Vec<f32>) {
                let mut re: Vec<f32> = (0..W).map(|k| wav.channels[c][a + f * STEP + k] * window[k]).collect();
                let mut im = vec![0.0f32; W];
                fft.forward(&mut re, &mut im);
                (re, im)
            };
            let other = 1.min(wav.channels.len() - 1);
            let (mut cross, mut left, mut right) = ((0.0f64, 0.0f64), 0.0f64, 0.0f64);
            let mut levels: [Vec<f64>; 4] = Default::default();
            let mid = (lo + hi) / 2;
            for f in 0..frames {
                let (l, r) = (spectrum(0, f), spectrum(other, f));
                let power = |s: &(Vec<f32>, Vec<f32>), from: usize, to: usize| (from..to).map(|k| (s.0[k] as f64).powi(2) + (s.1[k] as f64).powi(2)).sum::<f64>();
                // The coherence from frames not overlapping, so that a frame counts once.
                if f % 3 == 0 {
                    for k in lo..hi {
                        cross.0 += (l.0[k] * r.0[k] + l.1[k] * r.1[k]) as f64;
                        cross.1 += (l.1[k] * r.0[k] - l.0[k] * r.1[k]) as f64;
                    }
                    left += power(&l, lo, hi);
                    right += power(&r, lo, hi);
                }
                levels[0].push(power(&l, lo, hi).max(1e-30).ln());
                levels[1].push(power(&r, lo, hi).max(1e-30).ln());
                levels[2].push(power(&l, lo, mid).max(1e-30).ln());
                levels[3].push(power(&l, mid, hi).max(1e-30).ln());
            }
            let alike = |p: &[f64], q: &[f64]| -> f64 {
                let (mp, mq) = (p.iter().sum::<f64>() / p.len() as f64, q.iter().sum::<f64>() / q.len() as f64);
                let (mut pq, mut pp, mut qq) = (0.0, 0.0, 0.0);
                for (x, y) in p.iter().zip(q) {
                    pq += (x - mp) * (y - mq);
                    pp += (x - mp).powi(2);
                    qq += (y - mq).powi(2);
                }
                pq / (pp * qq).sqrt().max(1e-30)
            };
            // (Per bin the cross spectrum summed over frames; the coherence here is of the band as a whole, so a
            // delay between the channels lowers it: it says whether the two may be played as one.)
            eprintln!("the two channels' coherence in the band: {:.2}; their levels move together {:.2}; the band's lower and upper half {:.2}",
                (cross.0 * cross.0 + cross.1 * cross.1).sqrt() / (left * right).sqrt().max(1e-30), alike(&levels[0], &levels[1]), alike(&levels[2], &levels[3]));
        }
        Some("ground") | Some("groundcheck") => {
            // ground <ground.txt> <target.csv> <engine.wav> <out.wav> [gain dB=0] [full at mm=1] [shape=0.5]
            // [by speed=1] [attack ms=3] [release ms=60] [flutter dB=3.1] [flutter ms=42] [peaks=0.15]: the plank on the ground
            // along a lap (see ground.rs), as a layer of its own. The target: t, its ninth column the speed (km/h),
            // its tenth how far the lowest point of the plank is off the ground (mm; under nought in the ground).
            // The engine's layer of the same lap (its third column the throttle, 0 to 100) gives the level the
            // plank is set against: the engine's at full throttle.
            // groundcheck <ground.txt> <out.wav> <from s> <to s> [flutter dB=3.1] [flutter ms=42] [peaks=0.15]: the recording
            // itself with the plank's sound as fitted laid over a stretch of it that has none (at the speed and as
            // loud as measured, the plank on the ground throughout), to measure the fit with what measured the
            // recording.
            let check = args[1] == "groundcheck";
            let line = std::fs::read_to_string(&args[2])?.lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with('#')).unwrap_or("").to_string();
            let p: Vec<&str> = line.split_whitespace().collect();
            if p.len() < 7 {
                eprintln!("the ground file needs: <recording.wav> <cycles.csv> <touching from s> <to s> <clear from s> <to s> <speed km/h>");
                return Ok(());
            }
            let of = |k: usize| p[k].parse::<f64>().unwrap_or(f64::NAN);
            let recording = wav::read(p[0])?;
            let rows: Vec<Vec<f64>> = std::fs::read_to_string(p[1])?.lines().skip(1)
                .map(|l| l.split(',').map(|v| v.trim().parse().unwrap_or(f64::NAN)).collect()).collect();
            let scrape = ground::Scrape::fit(&recording.channels, recording.rate, &rows, (of(2), of(3)), (of(4), of(5)));
            let db = |v: f64| 10.0 * v.max(1e-30).log10();
            for c in 0..scrape.adds.len() {
                eprintln!("channel {c}: the plank adds {:.1} dB against the engine's whole; by third octave from 50 Hz: {}", db(scrape.whole(c)),
                    scrape.adds[c].iter().map(|a| if *a > 0.0 { format!("{:.1}", db(*a)) } else { "-".to_string() }).collect::<Vec<_>>().join(" "));
            }
            let arg = |k: usize, d: f64| args.get(k).and_then(|a| a.parse().ok()).unwrap_or(d);
            if check {
                let (from, to) = (arg(4, of(4)), arg(5, of(5)));
                let how = ground::How { full: 0.003, shape: 0.5, speed: of(6), by_speed: 1.0, attack: 0.003, release: 0.025, flutter: (arg(6, 3.1), arg(7, 42.0) / 1000.0), peaks: arg(8, 0.15), gain: 0.0 };
                let (a, z) = ((of(4) * recording.rate) as usize, ((of(5) * recording.rate) as usize).min(recording.channels[0].len()));
                let level: Vec<f64> = recording.channels.iter().map(|x| x[a..z].iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / (z - a) as f64).collect();
                let made = scrape.play(&[0.0, to - from], &[-1.0, -1.0], &[of(6), of(6)], recording.rate, &level, &how, 11);
                let mut out = recording.channels.clone();
                let first = (from * recording.rate) as usize;
                for (o, m) in out.iter_mut().zip(&made) {
                    for (k, v) in m.iter().enumerate() {
                        if first + k < o.len() {
                            o[first + k] += v;
                        }
                    }
                }
                let channels: Vec<&[f32]> = out.iter().map(Vec::as_slice).collect();
                wav::write(&args[3], recording.rate, &channels)?;
                eprintln!("the plank laid over {from} to {to} s");
                return Ok(());
            }
            let (mut t, mut pedal, mut speed, mut height) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
            for line in std::fs::read_to_string(&args[3])?.lines().skip(1) {
                let v: Vec<f64> = line.split(',').map(|x| x.trim().parse().unwrap_or(f64::NAN)).collect();
                if v.len() >= 10 && v[0].is_finite() {
                    t.push(v[0]);
                    pedal.push(v[2]);
                    speed.push(v[8]);
                    height.push(v[9] / 1000.0);
                }
            }
            if t.len() < 2 {
                eprintln!("the target has no tenth column (the lowest point's height, mm)");
                return Ok(());
            }
            let engine = wav::read(&args[4])?;
            // The engine's level at full throttle, each channel.
            let at = |n: usize| (t.partition_point(|x| *x <= t[0] + n as f64 / engine.rate)).clamp(1, t.len()) - 1;
            let level: Vec<f64> = engine.channels.iter().map(|x| {
                let (mut sum, mut n) = (0.0, 0usize);
                for (k, v) in x.iter().enumerate() {
                    if pedal[at(k)] >= 95.0 {
                        sum += (*v as f64).powi(2);
                        n += 1;
                    }
                }
                sum / n.max(1) as f64
            }).collect();
            let how = ground::How { full: arg(7, 1.0) / 1000.0, shape: arg(8, 0.5), speed: of(6), by_speed: arg(9, 1.0), attack: arg(10, 3.0) / 1000.0, release: arg(11, 60.0) / 1000.0,
                flutter: (arg(12, 3.1), arg(13, 42.0) / 1000.0), peaks: arg(14, 0.15), gain: arg(6, 0.0) };
            let out = scrape.play(&t, &height, &speed, engine.rate, &level, &how, 11);
            // How long it is heard, and how loud against the engine while it is.
            let on: Vec<usize> = (0..out[0].len()).filter(|n| height[at(*n)] <= 0.0).collect();
            let loud = |x: &[f32], which: &[usize]| which.iter().map(|n| (x[*n] as f64).powi(2)).sum::<f64>() / which.len().max(1) as f64;
            eprintln!("{:.1} s made; the plank in the ground for {:.2} s of it ({} samples of the lap, the deepest {:.1} mm)", out[0].len() as f64 / engine.rate, on.len() as f64 / engine.rate,
                height.iter().filter(|h| **h <= 0.0).count(), 1000.0 * height.iter().copied().fold(f64::INFINITY, f64::min));
            for (c, x) in out.iter().enumerate() {
                eprintln!("channel {c}: the engine at full throttle {:.1} dB; the plank while in the ground {:+.1} dB against it, over the whole lap {:+.1} dB; peak {:.3}",
                    db(level[c]), db(loud(x, &on) / level[c]), db(x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / x.len() as f64 / level[c]), x.iter().fold(0.0f32, |m, v| m.max(v.abs())));
            }
            let channels: Vec<&[f32]> = out.iter().map(Vec::as_slice).collect();
            wav::write(&args[5], engine.rate, &channels)?;
        }
        Some("tones") => {
            // tones <sound.wav> <cycles.csv> <feed.csv> [channel=1] [from Hz=1000] [to Hz=9000] [step s=0.5]
            // [from s=0] [to s=end] [how many=4]: the strongest lines of a channel, step by step, and what each
            // would be turning with: its frequency, how far it stands over what is about it (dB; the middle of the
            // spectrum within 300 Hz), its level against the channel's whole (dB), its frequency for each km/h
            // of the car's speed (the timing feed's) and for each turn of the crank (its order). Windows of 8192
            // samples, the spectra of a step averaged.
            let wav = wav::read(&args[2])?;
            let table = |path: &str| -> std::io::Result<Vec<Vec<f64>>> {
                Ok(std::fs::read_to_string(path)?.lines().skip(1).map(|l| l.split(',').map(|v| v.trim().parse().unwrap_or(f64::NAN)).collect()).collect())
            };
            let (rows, feed) = (table(&args[3])?, table(&args[4])?);
            let num = |k: usize, d: f64| args.get(k).and_then(|a| a.parse::<f64>().ok()).unwrap_or(d);
            let x = &wav.channels[(num(5, 1.0) as usize).min(wav.channels.len() - 1)];
            const N: usize = 8192;
            let bin = wav.rate / N as f64;
            let (lo, hi) = ((num(6, 1000.0) / bin) as usize, ((num(7, 9000.0) / bin) as usize).min(N / 2 - 1));
            let step = num(8, 0.5);
            let spectra = fft::spectra(x, N, N / 4, N);
            let per = ((step * wav.rate) as usize / (N / 4)).max(1);
            let (from, to) = (num(9, 0.0), num(10, x.len() as f64 / wav.rate));
            let mut f = ((from * wav.rate) as usize / (N / 4)).max(0);
            while f + per <= spectra.len() && ((f + per) * (N / 4)) as f64 / wav.rate <= to {
                let mean: Vec<f64> = (0..N / 2).map(|k| spectra[f..f + per].iter().map(|s| (s[k] as f64).powi(2)).sum::<f64>() / per as f64).collect();
                let whole: f64 = mean.iter().sum();
                // Where the step is in the lap: its cycle's time, the feed there.
                let at = ((f + per / 2) * (N / 4)) as f64;
                let near = rows.partition_point(|r| r[0] < at).min(rows.len() - 1);
                let (lap, rpm) = (rows[near][1], rows[near][2]);
                let i = feed.partition_point(|r| r[0] <= lap).clamp(1, feed.len() - 1);
                let part = ((lap - feed[i - 1][0]) / (feed[i][0] - feed[i - 1][0])).clamp(0.0, 1.0);
                let speed = feed[i - 1][5] + (feed[i][5] - feed[i - 1][5]) * part;
                let mut peaks: Vec<(f64, usize)> = (lo.max(3)..hi).filter(|k| (1..=2).all(|d| mean[*k] >= mean[k - d] && mean[*k] >= mean[k + d])).map(|k| {
                    let wide = (300.0 / bin) as usize;
                    let mut about: Vec<f64> = mean[k.saturating_sub(wide)..(k + wide).min(N / 2)].to_vec();
                    about.sort_by(|a, b| a.total_cmp(b));
                    (mean[k] / about[about.len() / 2], k)
                }).collect();
                peaks.sort_by(|a, b| mean[b.1].total_cmp(&mean[a.1]));
                let mut line = format!("{:6.1} s: {:5.0} rpm {:3.0} km/h gear {:.0} throttle {:3.0} |", (f * (N / 4)) as f64 / wav.rate, rpm, speed, feed[i - 1][4], rows[near][6]);
                for (stands, k) in peaks.iter().take(num(11, 4.0) as usize) {
                    // (The line's own middle: its power's centre over the three bins.)
                    let (a, b, c) = (mean[k - 1], mean[*k], mean[k + 1]);
                    let hz = (*k as f64 + (c - a) / (a + b + c)) * bin;
                    line += &format!(" {:6.0} Hz {:+5.1} over, {:5.1} dB: {:5.2} Hz a km/h, order {:5.2} |", hz, 10.0 * stands.log10(), 10.0 * ((a + b + c) / whole).log10(), hz / speed.max(1.0), hz / (rpm / 60.0));
                }
                eprintln!("{line}");
                f += per;
            }
        }
        Some("kerbs") => {
            // kerbs <sound.wav> <cycles.csv> <feed.csv> [channel=0] [over dB=6]: where the band from 40 to 320 Hz
            // stands over its usual level clear of the engine's own orders (see kerb::hear): each stretch, how far
            // over, how loud against all of the sound, its strongest line and the length of road a cycle of that
            // line takes at the car's speed; then what it adds by third octave from 40 Hz to what is beside it (dB
            // against all of the sound; - where it adds less than 1 dB, ? where the engine's orders leave no room).
            let wav = wav::read(&args[2])?;
            let table = |path: &str| -> std::io::Result<Vec<Vec<f64>>> {
                Ok(std::fs::read_to_string(path)?.lines().skip(1).map(|l| l.split(',').map(|v| v.trim().parse().unwrap_or(f64::NAN)).collect()).collect())
            };
            let (rows, feed) = (table(&args[3])?, table(&args[4])?);
            let num = |k: usize, d: f64| args.get(k).and_then(|a| a.parse::<f64>().ok()).unwrap_or(d);
            let x = &wav.channels[(num(5, 0.0) as usize).min(wav.channels.len() - 1)];
            let heard = kerb::hear(x, wav.rate, &rows, &feed, num(6, 6.0));
            let db = |v: f64| 10.0 * v.max(1e-30).log10();
            eprintln!("40 to 320 Hz clear of the engine's orders is usually {:.1} dB against all of the sound; {} stretches stand {} dB or more over that, {:.1} s in all",
                heard.usual, heard.strikes.len(), num(6, 6.0), heard.strikes.iter().map(|s| s.to - s.from).sum::<f64>());
            eprintln!("the usual by third octave from 40 Hz (dB against all): {}", heard.thirds.iter().map(|v| if v.is_finite() { format!("{:.0}", db(*v)) } else { "?".to_string() }).collect::<Vec<_>>().join(" "));
            for s in &heard.strikes {
                eprintln!("{:6.2} to {:6.2} s: up to {:+5.1} dB over the usual (mean {:+5.1}), {:+5.1} dB against all; {:3.0} km/h gear {:.0} pedal {:3.0}; strongest {:5.1} Hz ({:+5.1} dB over what is about it, {:.2} m of road a cycle)",
                    s.from, s.to, s.most, s.mean, s.against, s.speed, s.gear, s.pedal, s.line, s.stands, s.speed / 3.6 / s.line);
                eprintln!("        adds: {}", s.thirds.iter().zip(&s.beside).map(|(a, u)| if !a.is_finite() || !u.is_finite() { "?".to_string() } else if *a < 1.26 * u { "-".to_string() } else { format!("{:.0}", db(a - u)) }).collect::<Vec<_>>().join(" "));
            }
        }
        Some("kerb") => {
            // kerb <kerbs.txt> <tyres.csv> <target.csv> <all else.wav> <out.wav> [gain dB=0] [reference m/s=2.5]
            // [far dB=-4] [decay ms=8] [patch m=0.2]: the kerbs along a lap (see kerb.rs), as a layer of its own.
            // The kerbs file: recordings with strikes (each with its cycles, its feed, and how far over the usual
            // a strike stands). The tyres: t, the speed (km/h), then each wheel's loaded radius rate (m/s) and
            // load (N), front left, front right, rear left, rear right, as fast as the log has them (a kerb's
            // knocks need 400 samples a second or more).
            // The target (t, rpm, throttle 0 to 100) and the other layers of the same lap give the level the kerbs
            // are set against: all else at full throttle.
            let table = |path: &str| -> std::io::Result<Vec<Vec<f64>>> {
                Ok(std::fs::read_to_string(path)?.lines().skip(1).map(|l| l.split(',').map(|v| v.trim().parse().unwrap_or(f64::NAN)).collect()).collect())
            };
            let mut heard = Vec::new();
            for line in std::fs::read_to_string(&args[2])?.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
                let p: Vec<&str> = line.split_whitespace().collect();
                if p.len() < 4 {
                    eprintln!("a line of the kerbs file needs: <recording.wav> <cycles.csv> <feed.csv> <over dB>");
                    return Ok(());
                }
                let recording = wav::read(p[0])?;
                let (rows, feed) = (table(p[1])?, table(p[2])?);
                for x in &recording.channels {
                    heard.push(kerb::hear(x, recording.rate, &rows, &feed, p[3].parse().unwrap_or(7.0)));
                }
            }
            let arg = |k: usize, d: f64| args.get(k).and_then(|a| a.parse().ok()).unwrap_or(d);
            let how = kerb::How { gain: arg(7, 0.0), reference: arg(8, 2.5), far: arg(9, -4.0), decay: arg(10, 8.0) / 1000.0, patch: arg(11, 0.2) };
            let voice = kerb::Voice::fit(&heard, how.patch);
            let db = |v: f64| 10.0 * v.max(1e-30).log10();
            eprintln!("{} strikes heard; what a strike adds by third octave from 40 Hz (dB against all of the sound): {}; to 320 Hz {:.1} dB, over it {:.1} dB",
                voice.strikes, voice.thirds.iter().map(|v| format!("{:.0}", db(*v))).collect::<Vec<_>>().join(" "), db(voice.thirds[..9].iter().sum()), db(voice.thirds[9..].iter().sum()));
            eprintln!("the car's own answer to 320 Hz, for each Hz with a patch of {} m taken out (dB): {}", how.patch, voice.body.iter().map(|v| format!("{:.0}", db(*v))).collect::<Vec<_>>().join(" "));
            if voice.strikes == 0 {
                return Ok(());
            }
            let tyres = table(&args[3])?;
            if tyres.len() < 2 || tyres[0].len() < 10 {
                eprintln!("the tyres need: t, the speed, then rate and load for each of four wheels");
                return Ok(());
            }
            let step = (tyres[tyres.len() - 1][0] - tyres[0][0]) / (tyres.len() - 1) as f64;
            if step > 0.0025 {
                eprintln!("the log has a sample every {:.0} ms: too slow to carry a kerb's knocks (they need 400 samples a second or more)", 1000.0 * step);
                return Ok(());
            }
            let wheels: [Vec<f64>; 4] = std::array::from_fn(|w| tyres.iter().map(|r| if r[3 + 2 * w] > 1.0 && r[2 + 2 * w].is_finite() { r[2 + 2 * w] } else { 0.0 }).collect());
            let speed: Vec<f64> = tyres.iter().map(|r| r[1] / 3.6).collect();
            let target = table(&args[4])?;
            let (t, pedal): (Vec<f64>, Vec<f64>) = target.iter().filter(|r| r[0].is_finite()).map(|r| (r[0], r[2])).unzip();
            let other = wav::read(&args[5])?;
            let at = |n: usize| (t.partition_point(|x| *x <= t[0] + n as f64 / other.rate)).clamp(1, t.len()) - 1;
            let (mut sum, mut count) = (0.0, 0usize);
            for x in &other.channels {
                for (k, v) in x.iter().enumerate() {
                    if pedal[at(k)] >= 95.0 {
                        sum += (*v as f64).powi(2);
                        count += 1;
                    }
                }
            }
            let level = sum / count.max(1) as f64;
            let out = voice.play(step, &wheels, &speed, other.rate, level, &how, 17);
            // The lap's own strikes: tenths of a second where a side's tyres move at 1 m/s rms or more (about
            // their mean), how hard, and how loud the layer is against all else there.
            let tenth = (0.1 / step) as usize;
            let (mut hard, mut ours, mut theirs) = (Vec::new(), 0.0, 0.0);
            for w in 0..tyres.len() / tenth {
                let rms = |s: usize| -> f64 {
                    let x: Vec<f64> = (w * tenth..(w + 1) * tenth).map(|k| wheels[s][k] + wheels[s + 2][k]).collect();
                    let mean = x.iter().sum::<f64>() / x.len() as f64;
                    (x.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / x.len() as f64).sqrt()
                };
                let most = rms(0).max(rms(1));
                if most >= 1.0 {
                    hard.push(most);
                    let (a, b) = ((w as f64 * 0.1 * other.rate) as usize, (((w + 1) as f64 * 0.1 * other.rate) as usize).min(out[0].len()).min(other.channels[0].len()));
                    for c in 0..2 {
                        ours += out[c][a..b].iter().map(|v| (*v as f64).powi(2)).sum::<f64>();
                        theirs += other.channels[c.min(other.channels.len() - 1)][a..b].iter().map(|v| (*v as f64).powi(2)).sum::<f64>();
                    }
                }
            }
            hard.sort_by(|a, b| a.total_cmp(b));
            eprintln!("{:.1} s made from a log at {:.0} samples a second; all else at full throttle {:.1} dB; peak {:.3}",
                out[0].len() as f64 / other.rate, 1.0 / step, db(level), out.iter().flatten().fold(0.0f32, |m, v| m.max(v.abs())));
            if !hard.is_empty() {
                eprintln!("strikes in the lap: {:.1} s where a side's tyres move at 1 m/s rms or more (middle {:.2}, a tenth of them over {:.2}, the most {:.2} m/s); there the kerbs are {:+.1} dB against all else; over the whole lap {:+.1} dB",
                    0.1 * hard.len() as f64, hard[hard.len() / 2], hard[9 * (hard.len() - 1) / 10], hard[hard.len() - 1], db(ours / theirs.max(1e-30)),
                    db(out.iter().flatten().map(|v| (*v as f64).powi(2)).sum::<f64>() / other.channels.iter().flatten().map(|v| (*v as f64).powi(2)).sum::<f64>().max(1e-30)));
            }
            let channels: Vec<&[f32]> = out.iter().map(Vec::as_slice).collect();
            wav::write(&args[6], other.rate, &channels)?;
        }
        Some("bank") => {
            // bank <engine bank.txt> <exhaust bank.txt> <ground.txt> <gearbox.txt> <kerbs.txt> <wind.txt>
            // <target.csv> <engine.wav> <all else.wav> <out.json> [exhaust dB=-8.2] [ground dB=6] [gear dB=-19]
            // [kerb dB=0] [wind dB=0]: everything fitted, as one file for a player without the recordings (see
            // bank.rs). The engine and the exhaust live as files 13 and 16 have them. The target and the two
            // sounds made for it (the engine alone, and all but the plank, the transmission, the kerbs and the
            // wind) give the levels the other layers are set against: theirs at full throttle. (The exhaust's
            // level: the mixes judged by ear had it 5.19 dB down and, a mono layer spread over two channels by
            // ffmpeg's aformat, 3.01 dB more in each.)
            let table = |path: &str| -> std::io::Result<Vec<Vec<f64>>> {
                Ok(std::fs::read_to_string(path)?.lines().skip(1).map(|l| l.split(',').map(|v| v.trim().parse().unwrap_or(f64::NAN)).collect()).collect())
            };
            let first = |path: &str| -> std::io::Result<Vec<String>> {
                Ok(std::fs::read_to_string(path)?.lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with('#')).unwrap_or("").split_whitespace().map(str::to_string).collect())
            };
            let arg = |k: usize, d: f64| args.get(k).and_then(|a| a.parse().ok()).unwrap_or(d);
            let target: Vec<Vec<f64>> = table(&args[8])?.into_iter().filter(|r| r.len() >= 3 && r[0].is_finite()).collect();
            let full = |path: &str| -> std::io::Result<(Vec<f64>, f64)> {
                let w = wav::read(path)?;
                let at = |n: usize| (target.partition_point(|r| r[0] <= target[0][0] + n as f64 / w.rate)).clamp(1, target.len()) - 1;
                let each: Vec<f64> = w.channels.iter().map(|x| {
                    let (mut sum, mut count) = (0.0, 0usize);
                    for (k, v) in x.iter().enumerate() {
                        if target[at(k)][2] >= 95.0 {
                            sum += (*v as f64).powi(2);
                            count += 1;
                        }
                    }
                    sum / count.max(1) as f64
                }).collect();
                let all = each.iter().sum::<f64>() / each.len().max(1) as f64;
                Ok((each, all))
            };
            let (engine_level, _) = full(&args[9])?;
            let (_, level) = full(&args[10])?;
            let db = |v: f64| 10.0 * v.max(1e-30).log10();
            eprintln!("at full throttle: the engine {} dB, all else {:.1} dB", engine_level.iter().map(|l| format!("{:.1}", db(*l))).collect::<Vec<_>>().join(" and "), db(level));
            let (engines, rate, _) = layers([&args[2], &args[3]], arg(12, -8.2), false)?;
            let engines = written(&engines, [1.0; 2], false);
            const N: usize = 4096;
            // The plank.
            let p = first(&args[4])?;
            let of = |k: usize| p[k].parse::<f64>().unwrap_or(f64::NAN);
            let recording = wav::read(&p[0])?;
            let scrape = ground::Scrape::fit(&recording.channels, recording.rate, &table(&p[1])?, (of(2), of(3)), (of(4), of(5)));
            let ground = format!(r#"{{"spectra":[{}],"gain":{},"full":0.001,"shape":0.5,"speed":{},"by_speed":1,"attack":0.003,"release":0.06,"flutter":[3.1,0.042],"peaks":0.15}}"#,
                (0..2).map(|c| { let l = engine_level[c.min(engine_level.len() - 1)]; bank::spectrum(rate / N as f64, &scrape.bins(c, N, rate).iter().map(|v| v * l).collect::<Vec<_>>()) }).collect::<Vec<_>>().join(","),
                10f64.powf(arg(13, 6.0) / 20.0), of(6) / 3.6);
            // The transmission.
            let p = first(&args[5])?;
            let recording = wav::read(&p[0])?;
            let x = &recording.channels[p[3].parse::<usize>().unwrap_or(1).min(recording.channels.len() - 1)];
            let whine = gearbox::Whine::fit(&gearbox::hear(x, recording.rate, &table(&p[1])?, &table(&p[2])?, p[4].parse().unwrap_or(7.09), 8));
            let harmonic = |d: f64| if d.is_finite() { 10f64.powf(d / 20.0) } else { 0.0 };
            let gear = format!(r#"{{"teeth":56,"size":{},"response":[{}],"second":{},"third":{},"by_load":0.5,"coast":1,"follows":0.03,"motor":350000}}"#,
                (level * 10f64.powf(arg(14, -19.0) / 10.0) * 2.0).sqrt(), whine.response.iter().map(|r| bank::list(&[r.0, r.1])).collect::<Vec<_>>().join(","), harmonic(whine.second), harmonic(whine.third));
            // The kerbs.
            let mut heard = Vec::new();
            for line in std::fs::read_to_string(&args[6])?.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
                let p: Vec<&str> = line.split_whitespace().collect();
                let recording = wav::read(p[0])?;
                let (rows, feed) = (table(p[1])?, table(p[2])?);
                for x in &recording.channels {
                    heard.push(kerb::hear(x, recording.rate, &rows, &feed, p[3].parse().unwrap_or(7.0)));
                }
            }
            let voice = kerb::Voice::fit(&heard, 0.2);
            let size = level * 10f64.powf(arg(15, 0.0) / 10.0) / 2.5f64.powi(2);
            let edges = kerb::edges();
            let mut bursts: Vec<f64> = (0..N / 2).map(|k| {
                let b = edges.partition_point(|e| *e <= k as f64 * rate / N as f64);
                if b <= kerb::LOW || b >= edges.len() { 0.0 } else { voice.thirds[b - 1] / (edges[b] - edges[b - 1]) }
            }).collect();
            let (sum, all): (f64, f64) = (bursts.iter().sum(), voice.thirds[kerb::LOW..].iter().sum());
            bursts.iter_mut().for_each(|b| *b *= size * all / sum.max(1e-30));
            let kerbs = format!(r#"{{"pace":1000,"taps":{},"bursts":{},"far":{},"decay":0.008,"patch":0.2}}"#, bank::list(&voice.knock(1000.0, size)), bank::spectrum(rate / N as f64, &bursts), 10f64.powf(-4.0 / 20.0));
            // The wind.
            let voices = winds(&args[7])?;
            let wind = format!(r#"{{"spectra":[{}],"pressure":{},"power":{}}}"#,
                voices.iter().map(|v| bank::spectrum(rate / N as f64, &v.bins(N, rate).iter().map(|b| b * level * 10f64.powf(arg(16, 0.0) / 10.0)).collect::<Vec<_>>())).collect::<Vec<_>>().join(","),
                wind::Q, bank::list(&voices.iter().map(|v| v.power).collect::<Vec<_>>()));
            let text = format!(r#"{{"version":1,"engines":[{}],"ground":{ground},"gear":{gear},"kerbs":{kerbs},"wind":{wind}}}
"#, engines.join(","));
            std::fs::write(&args[11], &text)?;
            eprintln!("{} written, {:.1} MB", args[11], text.len() as f64 / 1e6);
        }
        Some("simulated") => {
            // simulated <bank.json> <its engine bank.txt> <its exhaust bank.txt> <engine bank.txt> <exhaust bank.txt>
            // <out.json> [exhaust dB=-8.2]: a bank with its engine and exhaust taken from other recordings, those of
            // a simulated engine (engine-sim record), and the rest left as it is: the plank, the transmission, the
            // kerbs and the wind. Each of the two is made as loud at full throttle as the one it stands for.
            let old = std::fs::read_to_string(&args[2])?;
            let wrong = || std::io::Error::other(format!("{}: not a bank", args[2]));
            let (from, to) = (old.find(r#""engines":["#).ok_or_else(wrong)? + 11, old.find(r#"],"ground":"#).ok_or_else(wrong)?);
            let exhaust = args.get(8).and_then(|a| a.parse().ok()).unwrap_or(-8.2);
            let (was, new) = std::thread::scope(|s| {
                let was = s.spawn(|| layers([&args[3], &args[4]], exhaust, false).map(|l| l.2));
                let new = layers([&args[5], &args[6]], exhaust, true);
                (was.join().expect("the old bank's layers"), new)
            });
            let (was, (layers, _, is)) = (was?, new?);
            let engines = written(&layers, [0, 1].map(|k: usize| (was[k] / is[k].max(1e-30)).sqrt()), true);
            let text = format!("{}{}{}", &old[..from], engines.join(","), &old[to..]);
            std::fs::write(&args[7], &text)?;
            eprintln!("{} written, {:.1} MB", args[7], text.len() as f64 / 1e6);
        }
        Some("wind") => {
            // wind <wind.txt> <target.csv> <all else.wav> <out.wav> [gain dB=0]: the wind along a lap (see wind.rs),
            // as a layer of its own, a channel for each of the recordings'. The target: t, rpm, throttle 0 to 100,
            // its ninth column the speed (km/h), taken for the air's in standard air. The other layers of the same
            // lap give the level the wind is set against: all else at full throttle.
            let table = |path: &str| -> std::io::Result<Vec<Vec<f64>>> {
                Ok(std::fs::read_to_string(path)?.lines().skip(1).map(|l| l.split(',').map(|v| v.trim().parse().unwrap_or(f64::NAN)).collect()).collect())
            };
            let voices = winds(&args[2])?;
            let target: Vec<Vec<f64>> = table(&args[3])?.into_iter().filter(|r| r.len() >= 9 && r[0].is_finite() && r[8].is_finite()).collect();
            let t: Vec<f64> = target.iter().map(|r| r[0]).collect();
            let q: Vec<f64> = target.iter().map(|r| wind::pressure(r[8])).collect();
            let other = wav::read(&args[4])?;
            let at = |n: usize| (t.partition_point(|x| *x <= t[0] + n as f64 / other.rate)).clamp(1, t.len()) - 1;
            let (mut sum, mut count) = (0.0, 0usize);
            for x in &other.channels {
                for (k, v) in x.iter().enumerate() {
                    if target[at(k)][2] >= 95.0 {
                        sum += (*v as f64).powi(2);
                        count += 1;
                    }
                }
            }
            let level = sum / count.max(1) as f64;
            let gain = args.get(6).and_then(|a| a.parse().ok()).unwrap_or(0.0);
            let out: Vec<Vec<f32>> = voices.iter().enumerate().map(|(c, v)| v.play(&t, &q, other.rate, level, gain, 31 + c as u64)).collect();
            let db = |v: f64| 10.0 * v.max(1e-30).log10();
            for (lo, hi) in [(100.0, 180.0), (180.0, 250.0), (250.0, 300.0), (300.0, 400.0)] {
                let (mut ours, mut theirs, mut n) = (0.0, 0.0, 0usize);
                for k in 0..out[0].len().min(other.channels[0].len()) {
                    let r = &target[at(k)];
                    if r[8] >= lo && r[8] < hi {
                        ours += (out[0][k] as f64).powi(2);
                        theirs += (other.channels[0][k] as f64).powi(2);
                        n += 1;
                    }
                }
                if n > 0 {
                    eprintln!("  {lo:.0} to {hi:.0} km/h: the wind {:+.1} dB against all else ({:.1} s)", db(ours / theirs.max(1e-30)), n as f64 / other.rate);
                }
            }
            let channels: Vec<&[f32]> = out.iter().map(Vec::as_slice).collect();
            wav::write(&args[5], other.rate, &channels)?;
        }
        Some("windy") => {
            // windy <wind.txt> [channel=0] [pedal from=95] [pedal to=101] [rpm from=9000] [km/h from=80] [to=400]: what lies between the
            // engine's orders against the car's speed (see wind.rs). For each recording a line through its frames
            // at that pedal: each third octave's level as a rise for each doubling of the speed and one for each
            // doubling of the revs; then all recordings together (each one's own level taken out).
            let table = |path: &str| -> std::io::Result<Vec<Vec<f64>>> {
                Ok(std::fs::read_to_string(path)?.lines().skip(1).map(|l| l.split(',').map(|v| v.trim().parse().unwrap_or(f64::NAN)).collect()).collect())
            };
            let num = |k: usize, d: f64| args.get(k).and_then(|a| a.parse::<f64>().ok()).unwrap_or(d);
            let edges = wind::edges();
            let bands = edges.len() - 1;
            let mut all: Vec<wind::Frame> = Vec::new();
            let mut slopes: Vec<(Vec<[f64; 3]>, usize)> = Vec::new();
            eprintln!("bands from (Hz): {}", edges[..bands].iter().map(|e| format!("{e:.0}")).collect::<Vec<_>>().join(" "));
            for line in std::fs::read_to_string(&args[2])?.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
                let p: Vec<&str> = line.split_whitespace().collect();
                let recording = wav::read(p[0])?;
                let (rows, feed) = (table(p[1])?, table(p[2])?);
                let frames = wind::hear(&recording.channels[(num(3, 0.0) as usize).min(recording.channels.len() - 1)], recording.rate, &rows, &feed);
                let mine: Vec<&wind::Frame> = frames.iter().filter(|f| f.pedal >= num(4, 95.0) && f.pedal < num(5, 101.0) && f.rpm >= num(6, 9000.0) && f.speed >= num(7, 80.0) && f.speed < num(8, 400.0)).collect();
                let (fit, count) = wind::lines(&mine);
                let (lo, hi) = mine.iter().fold((f64::MAX, 0.0f64), |m, f| (m.0.min(f.speed), m.1.max(f.speed)));
                eprintln!("{:28} {:4} frames, {:3.0} to {:3.0} km/h; dB a doubling of the speed: {}", p[0].rsplit('/').next().unwrap_or(p[0]), count, lo, hi,
                    fit.iter().map(|f| if f[1].is_finite() { format!("{:+.0}", f[1]) } else { "?".to_string() }).collect::<Vec<_>>().join(" "));
                // (Each recording's own level out: its frames against its line's level.)
                for f in mine {
                    all.push(wind::Frame { at: f.at, speed: f.speed, rpm: f.rpm, pedal: f.pedal, brake: f.brake,
                        thirds: f.thirds.iter().zip(&fit).map(|(v, l)| if l[0].is_finite() { v / 10f64.powf(l[0] / 10.0) } else { f64::NAN }).collect() });
                }
                slopes.push((fit, count));
            }
            let together: Vec<&wind::Frame> = all.iter().collect();
            let (fit, count) = wind::lines(&together);
            let spread = |b: usize, k: usize| -> f64 {
                let v: Vec<f64> = slopes.iter().filter(|s| s.1 >= 40 && s.0[b][k].is_finite()).map(|s| s.0[b][k]).collect();
                let mean = v.iter().sum::<f64>() / v.len().max(1) as f64;
                (v.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / v.len().max(1) as f64).sqrt()
            };
            let level = |b: usize| -> f64 {
                let v: Vec<f64> = slopes.iter().filter(|s| s.1 >= 40 && s.0[b][0].is_finite()).map(|s| s.0[b][0]).collect();
                v.iter().sum::<f64>() / v.len().max(1) as f64
            };
            eprintln!("all together, {count} frames:");
            eprintln!("  dB against all at 250 km/h: {}", (0..bands).map(|b| format!("{:.0}", level(b))).collect::<Vec<_>>().join(" "));
            eprintln!("  dB a doubling of the speed: {}", (0..bands).map(|b| format!("{:+.1}", fit[b][1])).collect::<Vec<_>>().join(" "));
            eprintln!("  (spread over recordings):   {}", (0..bands).map(|b| format!("{:.1}", spread(b, 1))).collect::<Vec<_>>().join(" "));
            eprintln!("  dB a doubling of the revs:  {}", (0..bands).map(|b| format!("{:+.1}", fit[b][2])).collect::<Vec<_>>().join(" "));
        }
        Some("near") => {
            // near <sound.wav> <from s> <to s> [channel=1] [about Hz=2300] [span Hz=400] [points=32768] [over dB=8]:
            // what stands beside a steady line: the strongest line within 60 Hz of `about`, how wide it is, and
            // every other peak within `span` of it that stands `over` dB above what is about it, with how far
            // off it is (Hz) and how far under the line (dB). For the side lines of a gear's teeth: a steady speed.
            let wav = wav::read(&args[2])?;
            let num = |k: usize, d: f64| args.get(k).and_then(|a| a.parse::<f64>().ok()).unwrap_or(d);
            let x = &wav.channels[(num(5, 1.0) as usize).min(wav.channels.len() - 1)];
            let (from, to) = ((num(3, 0.0) * wav.rate) as usize, ((num(4, 1.0) * wav.rate) as usize).min(x.len()));
            let n = num(8, 32768.0) as usize;
            let (fft, window) = (fft::Fft::new(n), fft::hann(n));
            let mut power = vec![0.0f64; n / 2];
            let (mut re, mut im) = (vec![0.0f32; n], vec![0.0f32; n]);
            let (mut at, mut frames) = (from, 0);
            while at + n <= to {
                for k in 0..n {
                    re[k] = x[at + k] * window[k];
                    im[k] = 0.0;
                }
                fft.forward(&mut re, &mut im);
                for b in 0..n / 2 {
                    power[b] += (re[b] as f64).powi(2) + (im[b] as f64).powi(2);
                }
                frames += 1;
                at += n / 4;
            }
            let hz = wav.rate / n as f64;
            let (about, span) = (num(6, 2300.0), num(7, 400.0));
            let line = (((about - 60.0) / hz) as usize..=((about + 60.0) / hz) as usize).max_by(|a, b| power[*a].total_cmp(&power[*b])).unwrap_or(0);
            let db = |v: f64| 10.0 * v.max(1e-30).log10();
            let wide = |under: f64| (line.saturating_sub(200)..line + 200).filter(|b| power[*b] > power[line] * 10f64.powf(-under / 10.0)).count() as f64 * hz;
            eprintln!("{frames} frames of {:.2} s ({hz:.2} Hz apart): the line at {:.1} Hz; {:.1} Hz wide 3 dB under its top, {:.1} Hz wide 10 dB under, {:.1} Hz wide 20 dB under",
                n as f64 / wav.rate, line as f64 * hz, wide(3.0), wide(10.0), wide(20.0));
            let reach = (span / hz) as usize;
            for b in line.saturating_sub(reach).max(45)..(line + reach).min(n / 2 - 45) {
                if b.abs_diff(line) < 4 || power[b] < power[b - 1] || power[b] < power[b + 1] {
                    continue;
                }
                let mut around: Vec<f64> = (b - 40..=b + 40).filter(|k| k.abs_diff(b) > 3 && k.abs_diff(line) > 6).map(|k| power[k]).collect();
                around.sort_by(|a, b| a.total_cmp(b));
                let stands = db(power[b] / around[around.len() / 2]);
                if stands >= num(9, 8.0) {
                    eprintln!("  {:+7.1} Hz: {:+6.1} dB against the line, {:+5.1} dB over what is about it", (b as f64 - line as f64) * hz, db(power[b] / power[line]), stands);
                }
            }
        }
        Some("whine") => {
            // whine <sound.wav> <cycles.csv> <feed.csv> [channel=1] [Hz a km/h=7.09] [list every s=0 (none)]
            // [from s] [to s] [cycles a stretch=8]: the line that turns with the wheels (the final drive's teeth),
            // gear by gear and along the lap (see gearbox::hear). Gear by gear its order and how it stands out;
            // then the line's power against all else (dB) and its second and third harmonic against it, by gear
            // at full throttle, by speed and pedal (full from 95 %, off under 5 %), and by its own frequency at
            // full throttle where the car gathers speed (the fit: gearbox::Whine).
            let wav = wav::read(&args[2])?;
            let table = |path: &str| -> std::io::Result<Vec<Vec<f64>>> {
                Ok(std::fs::read_to_string(path)?.lines().skip(1).map(|l| l.split(',').map(|v| v.trim().parse().unwrap_or(f64::NAN)).collect()).collect())
            };
            let (rows, feed) = (table(&args[3])?, table(&args[4])?);
            let num = |k: usize, d: f64| args.get(k).and_then(|a| a.parse::<f64>().ok()).unwrap_or(d);
            let x = &wav.channels[(num(5, 1.0) as usize).min(wav.channels.len() - 1)];
            let heard = gearbox::hear(x, wav.rate, &rows, &feed, num(6, 7.09), (num(10, 8.0) as usize).max(2));
            for g in 1..=8 {
                if heard.order[g].is_finite() {
                    eprintln!("gear {g}: {:3} stretches, {:.5} km/h for each rpm; the line at order {:.3} ({:.3} Hz a km/h), {:+.1} dB over what is about it",
                        heard.count[g], heard.ratio[g], heard.order[g], heard.order[g] / (60.0 * heard.ratio[g]), heard.stands[g]);
                }
            }
            let every = num(7, 0.0);
            if every > 0.0 {
                let mut next = num(8, 0.0);
                for f in &heard.frames {
                    if f.at >= next && f.at <= num(9, 1e9) {
                        eprintln!("{:6.2} s: gear {} {:5.0} rpm {:3.0} km/h pedal {:3.0}{}: the line {:+6.1} dB against the rest, at {:5.0} Hz; its second {:+6.1}, third {:+6.1} dB against it",
                            f.at, f.gear, f.rpm, f.speed, f.pedal, if f.brake >= 0.5 { " braking" } else if f.gathers >= 1.0 { " gathering speed" } else if f.gathers <= -1.0 { " slowing" } else { "" }, f.line, f.hz, f.second, f.third);
                        next = f.at + every;
                    }
                }
            }
            let middle = |v: &mut Vec<f64>| -> f64 {
                v.sort_by(|a, b| a.total_cmp(b));
                if v.is_empty() { f64::NAN } else { v[v.len() / 2] }
            };
            let tell = |which: &dyn Fn(&gearbox::Frame) -> bool| -> String {
                let mine: Vec<&gearbox::Frame> = heard.frames.iter().filter(|f| which(f)).collect();
                if mine.len() < 4 {
                    return format!("{:3} stretches", mine.len());
                }
                let mut sorted: Vec<f64> = mine.iter().map(|f| f.line).collect();
                sorted.sort_by(|a, b| a.total_cmp(b));
                format!("{:3} stretches: the line {:+6.1} dB against the rest (a quarter under {:+6.1}, a quarter over {:+6.1}); second {:+6.1}, third {:+6.1} dB against it",
                    mine.len(), sorted[sorted.len() / 2], sorted[sorted.len() / 4], sorted[3 * sorted.len() / 4], middle(&mut mine.iter().map(|f| f.second).collect()), middle(&mut mine.iter().map(|f| f.third).collect()))
            };
            for g in 1..=8 {
                if heard.order[g].is_finite() {
                    eprintln!("gear {g}, full throttle: {}", tell(&|f: &gearbox::Frame| f.gear == g && f.pedal >= 95.0));
                }
            }
            for (name, lo, hi) in [("full throttle", 95.0, 1000.0), ("part throttle", 5.0, 95.0), ("off the pedal", -1.0, 5.0)] {
                for s in (60..340).step_by(40) {
                    let line = tell(&|f: &gearbox::Frame| f.pedal >= lo && f.pedal < hi && f.speed >= s as f64 && f.speed < (s + 40) as f64);
                    if !line.trim_start().starts_with("0 stretches") {
                        eprintln!("{name}, {s} to {} km/h: {line}", s + 40);
                    }
                }
            }
            let whine = gearbox::Whine::fit(&heard);
            eprintln!("the fit: {:.3} Hz for each km/h; second {:+.1}, third {:+.1} dB against the line; under full drive by frequency (Hz: dB against the rest | run smoothly):", whine.turns, whine.second, whine.third);
            eprintln!("{}", whine.response.iter().map(|r| format!("{:.0}: {:+.1} | {:+.1}", r.0, r.1, r.2)).collect::<Vec<_>>().join("   "));
            if whine.response.is_empty() {
                eprintln!("(no gear has the line 10 dB over what is about it: nothing to fit)");
                return Ok(());
            }
            // Against the fit at the same frequency: does it go by how hard the gears are driven? (All else grows
            // quieter off the throttle too: how loud it is, against full throttle gathering speed.)
            let from = whine.response.first().map_or(0.0, |r| r.0);
            let usual = middle(&mut heard.frames.iter().filter(|f| f.pedal >= 95.0 && f.gathers >= 1.0 && f.hz >= from).map(|f| f.rest).collect());
            for (name, which) in [
                ("full throttle, gathering speed", (&|f: &gearbox::Frame| f.pedal >= 95.0 && f.gathers >= 1.0) as &dyn Fn(&gearbox::Frame) -> bool),
                ("full throttle, holding speed", &|f: &gearbox::Frame| f.pedal >= 95.0 && f.gathers.abs() < 1.0),
                ("full throttle, slowing", &|f: &gearbox::Frame| f.pedal >= 95.0 && f.gathers <= -1.0),
                ("part throttle (50 to 95 %)", &|f: &gearbox::Frame| f.pedal >= 50.0 && f.pedal < 95.0),
                ("part throttle (5 to 50 %)", &|f: &gearbox::Frame| f.pedal >= 5.0 && f.pedal < 50.0),
                ("off the pedal, no brake", &|f: &gearbox::Frame| f.pedal < 5.0 && f.brake < 0.5),
                ("off the pedal, braking", &|f: &gearbox::Frame| f.pedal < 5.0 && f.brake >= 0.5),
                ("off the pedal, braking, over 240 km/h", &|f: &gearbox::Frame| f.pedal < 5.0 && f.brake >= 0.5 && f.speed >= 240.0),
                ("off the pedal, braking, under 240 km/h", &|f: &gearbox::Frame| f.pedal < 5.0 && f.brake >= 0.5 && f.speed < 240.0),
            ] {
                let mine: Vec<&gearbox::Frame> = heard.frames.iter().filter(|f| which(f) && f.hz >= from).collect();
                let off = middle(&mut mine.iter().map(|f| f.line - whine.level(f.hz, 1.0)).collect());
                let rest = middle(&mut mine.iter().map(|f| f.rest).collect()) - usual;
                let own = middle(&mut mine.iter().map(|f| f.line - whine.level(f.hz, 1.0) + f.rest - usual).collect());
                eprintln!("{name}: {} stretches, the line {off:+.1} dB against the fit at the same frequency with all else {rest:+.1} dB: of its own {own:+.1} dB", mine.len());
            }
        }
        Some("gear") => {
            // gear <gearbox.txt> <target.csv> <all else.wav> <out.wav> [gain dB=-29] [dips=1] [by load=0.5] [coast=1]
            // [follows ms=30] [teeth=56] [motor kW=350]: the transmission's whine along a lap (see gearbox.rs), as
            // a layer of its own. The gearbox file: a recording, its cycles, its timing feed, the channel that
            // hears the gearbox, and a first guess of the line's Hz for each km/h. The target: t, rpm, throttle
            // (0 to 100); its sixth and seventh columns the engine's torque and the most it could give there, its
            // eighth the motor's power (W), its ninth the speed (km/h), its eleventh the final drive's turns a
            // second. The line sits at the final drive's turns times its teeth (or, with no eleventh column, at
            // the recording's Hz for each km/h). The drive's share of full drive: the crank's torque (engine and
            // motor) over the most the engine could give there with the motor's full power (or the pedal, if the
            // target has no torque). The other layers of the same lap give the level the whine is set against:
            // theirs at full throttle. The default gain is what the recording's other channel (by the driver)
            // has of the line against its own engine sound.
            let line = std::fs::read_to_string(&args[2])?.lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with('#')).unwrap_or("").to_string();
            let p: Vec<&str> = line.split_whitespace().collect();
            if p.len() < 5 {
                eprintln!("the gearbox file needs: <recording.wav> <cycles.csv> <feed.csv> <channel> <Hz a km/h>");
                return Ok(());
            }
            let table = |path: &str| -> std::io::Result<Vec<Vec<f64>>> {
                Ok(std::fs::read_to_string(path)?.lines().skip(1).map(|l| l.split(',').map(|v| v.trim().parse().unwrap_or(f64::NAN)).collect()).collect())
            };
            let recording = wav::read(p[0])?;
            let (rows, feed) = (table(p[1])?, table(p[2])?);
            let x = &recording.channels[p[3].parse::<usize>().unwrap_or(1).min(recording.channels.len() - 1)];
            let whine = gearbox::Whine::fit(&gearbox::hear(x, recording.rate, &rows, &feed, p[4].parse().unwrap_or(7.09), 8));
            if whine.response.is_empty() {
                eprintln!("no line found in the recording");
                return Ok(());
            }
            let arg = |k: usize, d: f64| args.get(k).and_then(|a| a.parse().ok()).unwrap_or(d);
            let how = gearbox::How { gain: arg(6, -29.0), dips: arg(7, 1.0), by_load: arg(8, 0.5), coast: arg(9, 1.0), follows: arg(10, 30.0) / 1000.0 };
            let (teeth, motor) = (arg(11, 56.0), 1000.0 * arg(12, 350.0));
            let (mut t, mut pedal, mut speed, mut hz, mut drive) = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
            let (mut by_final, mut by_torque) = (true, true);
            for row in table(&args[3])? {
                let of = |k: usize| row.get(k).copied().unwrap_or(f64::NAN);
                if !of(0).is_finite() || !of(1).is_finite() {
                    continue;
                }
                t.push(of(0));
                pedal.push(of(2));
                speed.push(of(8));
                by_final &= of(10).is_finite();
                hz.push(if by_final { teeth * of(10) } else { whine.turns * of(8) });
                let turning = (of(1) * std::f64::consts::PI / 30.0).max(1.0);
                by_torque &= of(5).is_finite() && of(6).is_finite();
                let motor_now = if of(7).is_finite() { of(7) } else { 0.0 };
                drive.push(if by_torque { (of(5) + motor_now / turning) / (of(6) + motor / turning).max(1.0) } else { of(2) / 100.0 });
            }
            if t.len() < 2 {
                eprintln!("the target has no rows");
                return Ok(());
            }
            if !by_final {
                for k in 0..t.len() {
                    hz[k] = whine.turns * speed[k];
                }
            }
            if !by_torque {
                for k in 0..t.len() {
                    drive[k] = pedal[k] / 100.0;
                }
            }
            let other = wav::read(&args[4])?;
            let at = |n: usize| (t.partition_point(|x| *x <= t[0] + n as f64 / other.rate)).clamp(1, t.len()) - 1;
            // All else at full throttle: the mean square over its channels.
            let (mut sum, mut count) = (0.0, 0usize);
            for x in &other.channels {
                for (k, v) in x.iter().enumerate() {
                    if pedal[at(k)] >= 95.0 {
                        sum += (*v as f64).powi(2);
                        count += 1;
                    }
                }
            }
            let level = sum / count.max(1) as f64;
            let out = whine.play(&t, &hz, &drive, other.rate, level, &how);
            let db = |v: f64| 10.0 * v.max(1e-30).log10();
            eprintln!("{:.1} s made: the line by {}, the drive by {}; {:.3} Hz for each km/h in the recording; all else at full throttle {:.1} dB; peak {:.4}",
                out.len() as f64 / other.rate, if by_final { format!("the final drive's turns and {teeth} teeth") } else { "the speed".to_string() },
                if by_torque { "the torque" } else { "the pedal" }, whine.turns, db(level), out.iter().fold(0.0f32, |m, v| m.max(v.abs())));
            // How loud against all else (each in the same samples), by speed: at full throttle, and off it.
            let loud = |x: &[f32], which: &[usize]| which.iter().map(|n| (x[*n] as f64).powi(2)).sum::<f64>() / which.len().max(1) as f64;
            let rest = |which: &[usize]| other.channels.iter().map(|x| loud(x, which)).sum::<f64>() / other.channels.len() as f64;
            let some = out.len().min(other.channels[0].len());
            for (name, lo, hi) in [("full throttle", 95.0, 1000.0), ("part throttle", 5.0, 95.0), ("off the pedal", -1.0, 5.0)] {
                let mut said = Vec::new();
                for s in (60..340).step_by(40) {
                    let which: Vec<usize> = (0..some).filter(|n| { let k = at(*n); pedal[k] >= lo && pedal[k] < hi && speed[k] >= s as f64 && speed[k] < (s + 40) as f64 }).collect();
                    if which.len() as f64 > 0.3 * other.rate {
                        said.push(format!("{s} to {} km/h {:+.1} dB ({:.1} s)", s + 40, db(loud(&out, &which) / rest(&which)), which.len() as f64 / other.rate));
                    }
                }
                eprintln!("{name}, the whine against all else: {}", said.join("; "));
            }
            let channels: Vec<&[f32]> = other.channels.iter().map(|_| out.as_slice()).collect();
            wav::write(&args[5], other.rate, &channels)?;
        }
        Some("envelope") => {
            // envelope <sound.wav> <channel> <from s> <seconds> [from Hz=1500] [to Hz=6000]: the power of a band
            // millisecond by millisecond (2.7 ms windows), drawn: a row is 100 ms, a character a millisecond, from
            // 12 dB under the stretch's middle (blank) to 12 dB over (@) in steps of 2.4 dB.
            let wav = wav::read(&args[2])?;
            let num = |k: usize, d: f64| args.get(k).and_then(|a| a.parse::<f64>().ok()).unwrap_or(d);
            let x = &wav.channels[(num(3, 0.0) as usize).min(wav.channels.len() - 1)];
            let (from, seconds, lo, hi) = (num(4, 0.0), num(5, 0.5), num(6, 1500.0), num(7, 6000.0));
            const N: usize = 128;
            const HOP: usize = 48;
            let (a, z) = ((from * wav.rate) as usize, (((from + seconds) * wav.rate) as usize).min(x.len()));
            let spectra = fft::spectra(&x[a..z], N, HOP, N);
            let bin = wav.rate / N as f64;
            let p: Vec<f64> = spectra.iter().map(|row| row[(lo / bin) as usize..((hi / bin) as usize).min(row.len())].iter().map(|v| (*v as f64).powi(2)).sum::<f64>()).collect();
            let mut sorted = p.clone();
            sorted.sort_by(|a, b| a.total_cmp(b));
            let middle = sorted[sorted.len() / 2].max(1e-12);
            let marks: Vec<char> = " .:-=+*#%@".chars().collect();
            for (r, row) in p.chunks(100).enumerate() {
                let line: String = row.iter().map(|v| marks[(((10.0 * (v / middle).max(1e-9).log10() + 12.0) / 2.4) as isize).clamp(0, 9) as usize]).collect();
                eprintln!("{:7.2} s |{line}|", from + 0.1 * r as f64);
            }
        }
        Some("crackle") => {
            // crackle <sound.wav> <cycles.csv> [channel=0] [list over dB=0 (none)]: short bursts. The power of four
            // bands every half a millisecond (2.7 ms windows) against its own middle over the 80 ms about it. For
            // the cycles at full throttle, at part and off it, however well they fit: how far the top 1 % and 0.1 %
            // of frames reach (dB), how many peaks a second stand 6 and 10 dB over, how long a peak lasts, and
            // whether the peaks keep to a place in the engine's cycle (1 if all fall at one crank angle, 0 if
            // anywhere; over the whole cycle, a third of it, a sixth of it). With a list threshold, the peaks of
            // the second band above it are listed with what the car is doing.
            let wav = wav::read(&args[2])?;
            let ch = args.get(4).and_then(|a| a.parse::<usize>().ok()).unwrap_or(0).min(wav.channels.len() - 1);
            let list = args.get(5).and_then(|a| a.parse::<f64>().ok()).unwrap_or(0.0);
            let x = &wav.channels[ch];
            let rows: Vec<Vec<f64>> = std::fs::read_to_string(&args[3])?.lines().skip(1)
                .map(|l| l.split(',').map(|v| v.trim().parse().unwrap_or(f64::NAN)).collect()).collect();
            const N: usize = 128;
            const HOP: usize = 24;
            let spectra = fft::spectra(x, N, HOP, N);
            let frames = spectra.len();
            let bin = wav.rate / N as f64;
            let edges = [750.0, 1500.0, 3000.0, 6000.0, 12000.0];
            let per_second = wav.rate / HOP as f64;
            // Each frame's cycle, its class by the pedal, and its place in the cycle.
            let mut at = 0;
            let mut class = vec![3usize; frames];
            let mut place = vec![0.0f64; frames];
            let mut cycle = vec![0usize; frames];
            for f in 0..frames {
                let sample = (f * HOP) as f64;
                while at + 2 < rows.len() && rows[at + 1][0] <= sample {
                    at += 1;
                }
                if at + 1 < rows.len() && rows[at][0] <= sample && rows[at + 1][0] > sample && rows[at][6].is_finite() {
                    class[f] = if rows[at][6] >= 95.0 { 0 } else if rows[at][6] > 5.0 { 1 } else { 2 };
                    place[f] = (sample - rows[at][0]) / (rows[at + 1][0] - rows[at][0]);
                    cycle[f] = at;
                }
            }
            for b in 0..4 {
                let (lo, hi) = ((edges[b] / bin) as usize, (edges[b + 1] / bin) as usize);
                let p: Vec<f64> = spectra.iter().map(|row| row[lo..hi.min(row.len())].iter().map(|v| (*v as f64).powi(2)).sum::<f64>()).collect();
                // Against the middle of the 80 ms about it (found every 5 ms).
                let mut over = vec![f64::NAN; frames];
                let mut f = 0;
                while f < frames {
                    let (a, z) = (f.saturating_sub(80), (f + 80).min(frames));
                    let mut near: Vec<f64> = p[a..z].to_vec();
                    near.sort_by(|a, b| a.total_cmp(b));
                    let middle = near[near.len() / 2];
                    for g in f..(f + 10).min(frames) {
                        if middle > 1e-9 {
                            over[g] = 10.0 * (p[g] / middle).max(1e-9).log10();
                        }
                    }
                    f += 10;
                }
                eprintln!("{:.0} to {:.0} Hz:", edges[b], edges[b + 1]);
                for (c, name) in ["full throttle", "part", "off"].iter().enumerate() {
                    let mut v: Vec<f64> = (0..frames).filter(|f| class[*f] == c && over[*f].is_finite()).map(|f| over[f]).collect();
                    if v.len() < 2000 {
                        continue;
                    }
                    let seconds = v.len() as f64 / per_second;
                    v.sort_by(|a, b| a.total_cmp(b));
                    let q = |f: f64| v[((v.len() - 1) as f64 * f) as usize];
                    let mut line = format!("  {name}: {seconds:.1} s; top 1 % of frames over {:+.1} dB, top 0.1 % over {:+.1} dB;", q(0.99), q(0.999));
                    for threshold in [6.0, 10.0] {
                        let peaks: Vec<usize> = (4..frames.saturating_sub(4)).filter(|f| class[*f] == c && over[*f] >= threshold
                            && (f - 4..=f + 4).all(|g| !(over[g] > over[*f]))).collect();
                        let mut wide: Vec<f64> = peaks.iter().map(|f| {
                            let (mut a, mut z) = (*f, *f);
                            while a > 0 && over[a - 1] >= over[*f] - 6.0 { a -= 1; }
                            while z + 1 < frames && over[z + 1] >= over[*f] - 6.0 { z += 1; }
                            (z - a + 1) as f64 * 1000.0 / per_second
                        }).collect();
                        wide.sort_by(|a, b| a.total_cmp(b));
                        let keeps = |k: f64| -> f64 {
                            let (mut re, mut im) = (0.0, 0.0);
                            for f in &peaks {
                                let angle = 2.0 * std::f64::consts::PI * k * place[*f];
                                re += angle.cos();
                                im += angle.sin();
                            }
                            (re * re + im * im).sqrt() / peaks.len().max(1) as f64
                        };
                        line += &format!(" {:.1} peaks a second over {threshold:.0} dB (lasting {:.1} ms; keeping to the cycle {:.2}, a third {:.2}, a sixth {:.2});",
                            peaks.len() as f64 / seconds, wide.get(wide.len() / 2).copied().unwrap_or(f64::NAN), keeps(1.0), keeps(3.0), keeps(6.0));
                        if b == 1 && list > 0.0 && threshold == 6.0 {
                            for f in peaks.iter().filter(|f| over[**f] >= list) {
                                let r = &rows[cycle[*f]];
                                eprintln!("      {:7.3} s: {:+5.1} dB  {:5.0} rpm  throttle {:3.0}  brake {:3.0}  fit {:.2}  at {:.2} of the cycle", (*f * HOP) as f64 / wav.rate, over[*f], r[2], r[6], r[7], r[3], place[*f]);
                            }
                        }
                    }
                    eprintln!("{line}");
                }
            }
        }
        Some("classes") => {
            // classes <bank.txt> [rpm from=9800] [rpm to=11200]: each recording's part-throttle and off-throttle
            // cycles against its full-throttle ones within the same revs. Every usable cycle counts, however badly
            // it fits. The level of the whole and of each band (dB), and how much lies between the harmonics
            // against on them from 300 to 3000 Hz (two cycles as one period).
            let (sources, rate) = sources(&args[2])?;
            let arg = |k: usize, d: f64| args.get(k).and_then(|a| a.parse::<f64>().ok()).unwrap_or(d);
            let (lo, hi) = (arg(3, 9800.0), arg(4, 11200.0));
            let edges = [40.0, 150.0, 300.0, 600.0, 1200.0, 2400.0, 4800.0, 9600.0, 16000.0];
            eprintln!("bands to {}", edges[1..].iter().map(|e| format!("{e:.0}")).collect::<Vec<_>>().join(", "));
            for (r, s) in sources.iter().enumerate() {
                let x: Vec<f32> = (0..s.x[0].len()).map(|k| s.x.iter().map(|c| c[k]).sum::<f32>() / s.x.len() as f32).collect();
                let marks = &s.cycles.marks;
                let mut bands = [[0.0f64; 8]; 3];
                let mut counts = [0usize; 3];
                let mut between: [Vec<f64>; 3] = [Vec::new(), Vec::new(), Vec::new()];
                for i in 1..s.cycles.len().saturating_sub(1) {
                    let rpm = s.cycles.rpm(i, rate);
                    if !s.usable[i] || rpm < lo || rpm > hi || marks[i] < 0.0 || marks[i + 1] >= x.len() as f64 {
                        continue;
                    }
                    let c = if s.load[i] >= 0.95 { 0 } else if s.load[i] > 0.05 { 1 } else { 2 };
                    let f0 = rate / (marks[i + 1] - marks[i]);
                    for (j, v) in model::harmonics_to(&x, marks[i], marks[i + 1], ((16000.0 / f0) as usize).min(model::K)).iter().enumerate() {
                        let f = (j + 1) as f64 * f0;
                        if let Some(b) = (0..8).find(|b| f >= edges[*b] && f < edges[b + 1]) {
                            bands[c][b] += v.0 * v.0 + v.1 * v.1;
                        }
                    }
                    counts[c] += 1;
                    let (a, mid, b) = (marks[i - 1], marks[i], marks[i + 1]);
                    if s.usable[i - 1] && ((b - mid) / (mid - a)).ln().abs() <= 0.03 && a >= 0.0 {
                        let f0 = rate / (b - a);
                        let (mut even, mut odd) = (0.0, 0.0);
                        for (j, v) in model::harmonics_to(&x, a, b, (3000.0 / f0) as usize).iter().enumerate() {
                            if (j + 1) as f64 * f0 >= 300.0 {
                                if (j + 1) % 2 == 0 { even += v.0 * v.0 + v.1 * v.1 } else { odd += v.0 * v.0 + v.1 * v.1 }
                            }
                        }
                        between[c].push(10.0 * (odd / even.max(1e-30)).max(1e-9).log10());
                    }
                }
                let middle = |v: &mut Vec<f64>| -> f64 {
                    v.sort_by(|a, b| a.total_cmp(b));
                    if v.is_empty() { f64::NAN } else { v[v.len() / 2] }
                };
                let db = |p: f64| 10.0 * p.max(1e-30).log10();
                let mean = |c: usize, b: usize| bands[c][b] / counts[c].max(1) as f64;
                let whole = |c: usize| (0..8).map(|b| mean(c, b)).sum::<f64>();
                eprintln!("recording {r}: {} full-throttle cycles, {} part, {} off, from {lo:.0} to {hi:.0} rpm; between the harmonics at full throttle {:+.1} dB", counts[0], counts[1], counts[2], middle(&mut between[0]));
                for (c, name) in [(1, "part"), (2, "off ")] {
                    eprintln!("  {name} against full: whole {:+5.1} dB; by band {}; between the harmonics {:+5.1} dB", db(whole(c) / whole(0)),
                        (0..8).map(|b| format!("{:+5.1}", db(mean(c, b) / mean(0, b)))).collect::<Vec<_>>().join(" "), middle(&mut between[c]));
                }
            }
        }
        Some("timeline") => {
            // timeline <sound.wav> <cycles.csv> [step s=0.5]: the recording step by step, channel by channel. Its
            // time, the rpm, throttle and brake of the cycles in the step (their middle), their fit; then for each
            // channel the level (dB) of the whole and of the bands to 300, 1500, 6000 and 16000 Hz, and how much
            // lies between the harmonics against on them from 300 to 3000 Hz (dB; two cycles as one period, no
            // cycle left out for fitting badly).
            let wav = wav::read(&args[2])?;
            let rows: Vec<Vec<f64>> = std::fs::read_to_string(&args[3])?.lines().skip(1)
                .map(|l| l.split(',').map(|v| v.trim().parse().unwrap_or(f64::NAN)).collect()).collect();
            let step = args.get(4).and_then(|a| a.parse::<f64>().ok()).unwrap_or(0.5);
            const N: usize = 1024;
            const HOP: usize = 480;
            let edges = [40.0, 300.0, 1500.0, 6000.0, 16000.0];
            let bin = wav.rate / N as f64;
            let spectra: Vec<Vec<Vec<f32>>> = wav.channels.iter().map(|c| fft::spectra(c, N, HOP, N)).collect();
            let middle = |v: &mut Vec<f64>| -> f64 {
                v.sort_by(|a, b| a.total_cmp(b));
                if v.is_empty() { f64::NAN } else { v[v.len() / 2] }
            };
            let steps = (wav.channels[0].len() as f64 / wav.rate / step) as usize;
            for q in 0..steps {
                let (from, to) = (q as f64 * step * wav.rate, (q + 1) as f64 * step * wav.rate);
                let inside: Vec<usize> = (1..rows.len().saturating_sub(1)).filter(|i| rows[*i][0] >= from && rows[*i][0] < to && rows[*i][1].is_finite()).collect();
                let of = |col: usize| middle(&mut inside.iter().map(|i| rows[*i][col]).filter(|v| v.is_finite()).collect());
                let mut line = format!("{:6.1} s: {:5.0} rpm  throttle {:3.0}  brake {:3.0}  fit {:.2} |", q as f64 * step, of(2), of(6), of(7), of(3));
                for (c, x) in wav.channels.iter().enumerate() {
                    let (lo, hi) = ((from / HOP as f64) as usize, ((to / HOP as f64) as usize).min(spectra[c].len()));
                    let band = |b: usize| -> f64 {
                        let (a, z) = ((edges[b] / bin) as usize, (edges[b + 1] / bin) as usize);
                        // (A Hann window of N samples: the squared spectrum summed is 3/8 N times the samples' squared.)
                        (lo..hi).map(|f| spectra[c][f][a..z.min(spectra[c][f].len())].iter().map(|v| (*v as f64).powi(2)).sum::<f64>()).sum::<f64>() / (hi - lo).max(1) as f64
                    };
                    let all: Vec<f64> = (0..4).map(band).collect();
                    let db = |p: f64| 10.0 * p.max(1e-20).log10();
                    let mut between = Vec::new();
                    for i in &inside {
                        let (a, m, b) = (rows[i - 1][0], rows[*i][0], rows[i + 1][0]);
                        if ((b - m) / (m - a)).ln().abs() > 0.03 || a < 0.0 || b >= x.len() as f64 {
                            continue;
                        }
                        let f0 = wav.rate / (b - a);
                        let (mut even, mut odd) = (0.0, 0.0);
                        for (j, v) in model::harmonics_to(x, a, b, (3000.0 / f0) as usize).iter().enumerate() {
                            if (j + 1) as f64 * f0 >= 300.0 {
                                if (j + 1) % 2 == 0 { even += v.0 * v.0 + v.1 * v.1 } else { odd += v.0 * v.0 + v.1 * v.1 }
                            }
                        }
                        between.push(10.0 * (odd / even.max(1e-30)).max(1e-9).log10());
                    }
                    line += &format!("  ch{} {:5.1} ({}) between {:+5.1} |", c, db(all.iter().sum()), all.iter().map(|p| format!("{:5.1}", db(*p))).collect::<Vec<_>>().join(" "), middle(&mut between));
                }
                eprintln!("{line}");
            }
        }
        Some("life") => {
            // life <sound.wav> <cycles.csv>: how the sound's level moves in time at full throttle, away from upshifts.
            // The level (dB) of four bands every 5 ms; how much it varies (dB, root mean square) at each rate of
            // variation: what is left between the means over 10 ms and 40, 40 and 160, 160 and 640 ms.
            let wav = wav::read(&args[2])?;
            let x = &wav.channels[0];
            let rows: Vec<Vec<f64>> = std::fs::read_to_string(&args[3])?.lines().skip(1)
                .map(|l| l.split(',').map(|v| v.trim().parse().unwrap_or(f64::NAN)).collect()).collect();
            const N: usize = 1024;
            const HOP: usize = 240;
            let spectra = fft::spectra(x, N, HOP, N);
            let frames = spectra.len();
            let edges = [150.0, 600.0, 2000.0, 5000.0, 11000.0];
            let bin = wav.rate / N as f64;
            let level = |frame: usize, band: usize| -> f64 {
                let (lo, hi) = ((edges[band] / bin) as usize, (edges[band + 1] / bin) as usize);
                let row = &spectra[frame];
                10.0 * (row[lo..hi.min(row.len())].iter().map(|v| (*v as f64).powi(2)).sum::<f64>() + 1e-20).log10()
            };
            // Frames at full throttle with a steady rpm about them: no cycle within 0.15 s is off full throttle or
            // differs from its neighbour by 3 %.
            let mut steady = vec![false; frames];
            let mut at = 0;
            for (f, ok) in steady.iter_mut().enumerate() {
                let sample = (f * HOP) as f64;
                while at + 1 < rows.len() && rows[at + 1][0] <= sample {
                    at += 1;
                }
                let near: Vec<usize> = (at.saturating_sub(40)..(at + 40).min(rows.len())).filter(|j| (rows[*j][0] - sample).abs() < 0.15 * wav.rate).collect();
                *ok = rows[at][0] <= sample && near.len() > 10
                    && near.iter().all(|&j| rows[j][6] >= 95.0 && rows[j][3] >= 0.5 && (j == 0 || (rows[j][2] / rows[j - 1][2]).ln().abs() < 0.03));
            }
            let mut out = String::new();
            for band in 0..4 {
                let l: Vec<f64> = (0..frames).map(|f| level(f, band)).collect();
                let mean = |f: usize, half: usize| -> Option<f64> {
                    let (a, b) = (f.checked_sub(half)?, f + half);
                    (b < frames && (a..=b).all(|k| steady[k])).then(|| l[a..=b].iter().sum::<f64>() / (b - a + 1) as f64)
                };
                let mut line = format!("  {:.0} to {:.0} Hz:", edges[band], edges[band + 1]);
                for (near, far) in [(1usize, 4usize), (4, 16), (16, 64)] {
                    let d: Vec<f64> = (0..frames).filter_map(|f| Some(mean(f, near)? - mean(f, far)?)).collect();
                    line += &format!("  {:.2} dB between {} and {} ms ({} frames)", (d.iter().map(|v| v * v).sum::<f64>() / d.len().max(1) as f64).sqrt(), near * 10, far * 10, d.len());
                }
                out += &(line + "\n");
            }
            eprint!("{out}");
        }
        Some("variation") => {
            // variation <sound.wav> <cycles.csv> [up to Hz] [throttle from] [to]: how each cycle differs from the
            // cycles about it (the mean of four either side), in its harmonics up to the frequency given.
            let wav = wav::read(&args[2])?;
            let x = &wav.channels[0];
            let arg = |k: usize, d: f64| args.get(k).and_then(|a| a.parse().ok()).unwrap_or(d);
            let rows: Vec<Vec<f64>> = std::fs::read_to_string(&args[3])?.lines().skip(1)
                .map(|l| l.split(',').map(|v| v.trim().parse().unwrap_or(f64::NAN)).collect()).collect();
            let n = rows.len().saturating_sub(1);
            let length = |i: usize| rows[i + 1][0] - rows[i][0];
            let good = |i: usize| i < n && rows[i][6] >= arg(5, 95.0) && rows[i][6] <= arg(6, 101.0) && rows[i][3] >= 0.6 && rows[i][0] >= 0.0 && rows[i + 1][0] < x.len() as f64
                && (150.0..3000.0).contains(&length(i));
            let count = |i: usize| ((arg(4, 3000.0) * length(i) / wav.rate) as usize).clamp(4, model::K);
            let h: Vec<Vec<(f64, f64)>> = (0..n).map(|i| if good(i) { model::harmonics_to(x, rows[i][0], rows[i + 1][0], count(i)) } else { Vec::new() }).collect();
            const P: usize = 360;
            let (mut shares, mut whole, mut six, mut gains, mut slips, mut both) = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
            let mut last: Option<(usize, f64)> = None;
            let mut pairs = (0.0, 0.0, 0.0, 0.0, 0.0);
            for i in 4..n.saturating_sub(4) {
                if !good(i) {
                    continue;
                }
                let near: Vec<usize> = (1..=4).flat_map(|d| [i - d, i + d]).filter(|j| good(*j) && (length(*j) / length(i)).ln().abs() < 0.05).collect();
                if near.len() < 6 {
                    continue;
                }
                let kc = count(i);
                let mut mean = vec![(0.0, 0.0); kc];
                for j in &near {
                    for (m, v) in mean.iter_mut().zip(&h[*j]) {
                        *m = (m.0 + v.0 / near.len() as f64, m.1 + v.1 / near.len() as f64);
                    }
                }
                let power = |v: &[(f64, f64)]| v.iter().map(|a| a.0 * a.0 + a.1 * a.1).sum::<f64>();
                let apart: Vec<(f64, f64)> = h[i].iter().zip(&mean).map(|(a, m)| (a.0 - m.0, a.1 - m.1)).collect();
                // (The mean of eight has an eighth of a cycle's own difference in it.)
                let share = power(&apart) / power(&h[i]).max(1e-30) / (1.0 + 1.0 / near.len() as f64);
                shares.push(share);
                if let Some((j, before)) = last.filter(|l| l.0 + 1 == i) {
                    let _ = j;
                    pairs = (pairs.0 + 1.0, pairs.1 + share, pairs.2 + before, pairs.3 + share * before, pairs.4 + share * share);
                }
                last = Some((i, share));
                // As waveforms over the cycle: the difference, the mean, and the mean's slope.
                let wave = |v: &[(f64, f64)], slope: bool| -> Vec<f64> {
                    (0..P).map(|p| {
                        let angle = 2.0 * std::f64::consts::PI * p as f64 / P as f64;
                        v.iter().enumerate().map(|(k, a)| {
                            let (c, s) = (((k + 1) as f64 * angle).cos(), ((k + 1) as f64 * angle).sin());
                            if slope { -2.0 * std::f64::consts::PI * (k + 1) as f64 * (a.0 * s + a.1 * c) } else { a.0 * c - a.1 * s }
                        }).sum()
                    }).collect()
                };
                let (d, m, m1) = (wave(&apart, false), wave(&mean, false), wave(&mean, true));
                // Least squares: the difference as the mean louder or softer and sooner or later, as a whole; then
                // each sixth of the cycle (the firing intervals, 90 and 150 degrees by turns) on its own.
                let window = |c: usize, p: usize| -> f64 {
                    let edges = [0.0, 0.125, 1.0 / 3.0, 11.0 / 24.0, 2.0 / 3.0, 19.0 / 24.0, 1.0];
                    let at = ((p as f64 + 0.5) / P as f64 + 1.0 - arg(7, 0.0)).rem_euclid(1.0);
                    let rise = |from: f64| (((at - from) / (1.0 / 48.0)).clamp(-1.0, 1.0) * 0.5 + 0.5).clamp(0.0, 1.0);
                    let inside = rise(edges[c]) * (1.0 - rise(edges[c + 1]));
                    // (The first also takes what laps round the end.)
                    if c == 0 { inside + rise(1.0) } else if c == 5 { inside + (1.0 - rise(0.0)) } else { inside }
                };
                let solve = |columns: &[Vec<f64>]| -> (f64, Vec<f64>) {
                    let q = columns.len();
                    let mut a = vec![vec![0.0; q + 1]; q];
                    for r in 0..q {
                        for c in 0..q {
                            a[r][c] = columns[r].iter().zip(&columns[c]).map(|(u, v)| u * v).sum::<f64>();
                        }
                        a[r][r] *= 1.0 + 1e-6;
                        a[r][q] = columns[r].iter().zip(&d).map(|(u, v)| u * v).sum::<f64>();
                    }
                    for c in 0..q {
                        let pivot = (c..q).max_by(|u, v| a[*u][c].abs().total_cmp(&a[*v][c].abs())).unwrap_or(c);
                        a.swap(c, pivot);
                        if a[c][c].abs() < 1e-30 {
                            continue;
                        }
                        for r in 0..q {
                            if r != c {
                                let f = a[r][c] / a[c][c];
                                for k in c..=q {
                                    a[r][k] -= f * a[c][k];
                                }
                            }
                        }
                    }
                    let w: Vec<f64> = (0..q).map(|r| if a[r][r].abs() > 1e-30 { a[r][q] / a[r][r] } else { 0.0 }).collect();
                    let left: f64 = (0..P).map(|p| (d[p] - (0..q).map(|c| w[c] * columns[c][p]).sum::<f64>()).powi(2)).sum();
                    (1.0 - left / d.iter().map(|v| v * v).sum::<f64>().max(1e-30), w)
                };
                let (e1, _) = solve(&[m.clone(), m1.clone()]);
                let columns: Vec<Vec<f64>> = (0..12).map(|c| (0..P).map(|p| window(c / 2, p) * if c % 2 == 0 { m[p] } else { m1[p] }).collect()).collect();
                let (e6, w) = solve(&columns);
                whole.push(e1);
                six.push(e6);
                for c in 0..6 {
                    gains.push(w[2 * c]);
                    // (A slip: sooner or later by so much of a cycle; in seconds by the cycle's length.)
                    slips.push(-w[2 * c + 1] * length(i) / wav.rate);
                }
                both.push((w[0], w[2]));
            }
            let centile = |v: &mut Vec<f64>, f: f64| -> f64 {
                v.sort_by(|a, b| a.total_cmp(b));
                v.get(((v.len().max(1) - 1) as f64 * f) as usize).copied().unwrap_or(f64::NAN)
            };
            let spread = |v: &[f64]| -> f64 {
                let mut s = v.to_vec();
                s.sort_by(|a, b| a.total_cmp(b));
                // (Half the width of the middle 68 %: one standard deviation, were it a bell.)
                if s.is_empty() { f64::NAN } else { 0.5 * (s[(s.len() - 1) * 84 / 100] - s[(s.len() - 1) * 16 / 100]) }
            };
            let follow = (pairs.3 / pairs.0 - pairs.1 * pairs.2 / pairs.0 / pairs.0) / (pairs.4 / pairs.0 - (pairs.1 / pairs.0).powi(2)).max(1e-30);
            let (a0, a1): (Vec<f64>, Vec<f64>) = both.iter().cloned().unzip();
            let together = {
                let n = a0.len().max(1) as f64;
                let (m0, m1) = (a0.iter().sum::<f64>() / n, a1.iter().sum::<f64>() / n);
                let c: f64 = a0.iter().zip(&a1).map(|(u, v)| (u - m0) * (v - m1)).sum::<f64>();
                c / (a0.iter().map(|u| (u - m0).powi(2)).sum::<f64>() * a1.iter().map(|v| (v - m1).powi(2)).sum::<f64>()).sqrt().max(1e-30)
            };
            eprintln!("{} cycles; the share of a cycle's power that is not its neighbours': 10th centile {:.3}, middle {:.3}, 90th {:.3}, 99th {:.3}; one cycle's share follows the last's by {:.2}",
                shares.len(), centile(&mut shares.clone(), 0.1), centile(&mut shares.clone(), 0.5), centile(&mut shares.clone(), 0.9), centile(&mut shares.clone(), 0.99), follow);
            eprintln!("  of that difference, the whole cycle louder or sooner explains {:.2} (middle), each sixth on its own {:.2}; a sixth's loudness spreads by {:.1} %, its timing by {:.0} microseconds; neighbouring sixths' loudness goes together by {:.2}",
                centile(&mut whole, 0.5), centile(&mut six, 0.5), 100.0 * spread(&gains), 1e6 * spread(&slips), together);
        }
        Some("beyond") => {
            // beyond <bank.txt> <rpm> [throttle: 0 full, 1 part, 2 off]: how well the engine foretells revs it has no
            // cycles at. The gatherings of cycles under <rpm> (of one throttle only, if one is named: the others then
            // keep theirs) are left out, the engine is fitted to the rest, and each one left out is set against
            // what the engine says at its revs, harmonic for harmonic (dB, root mean square over the harmonics within
            // 30 dB of its loudest up to 10 kHz, the level apart; each weighed by its cycles), for each way of going
            // beyond the tables (model::Beyond), by how far under the engine's lowest table it lies.
            let (sources, rate) = sources(&args[2])?;
            let under: f64 = args.get(3).and_then(|a| a.parse().ok()).unwrap_or(8000.0);
            let only: Option<usize> = args.get(4).and_then(|a| a.parse().ok());
            let (out, kept): (Vec<model::Template>, Vec<model::Template>) = model::templates(&sources, rate, Some(0)).into_iter().partition(|t| t.rpm < under && only.map_or(true, |c| t.class == c));
            let fit = model::fit(&kept, sources.len(), &|_| true, 0);
            let mut engine = model::Engine::new(&kept, &fit, rate, None);
            let names = ["full throttle", "part", "off"];
            // (Each figure: all the harmonics / the first 36 / the rest / the six loudest of the first 36, how far
            // under the recording's the engine has them.)
            for way in [model::Beyond::Smooth, model::Beyond::Usual, model::Beyond::Low, model::Beyond::Held, model::Beyond::Lent] {
                engine.beyond = way;
                let mut line = format!("{way:?}:");
                for c in 0..3 {
                    let Some((low, _)) = engine.covers(c) else { continue };
                    let mut sums = [([0.0f64; 4], 0.0f64); 3];
                    for t in out.iter().filter(|t| t.class == c && t.n >= 10 && t.rpm < low) {
                        let far = (low / t.rpm).ln();
                        let b = if far < 0.1 { 0 } else if far < 0.2 { 1 } else { 2 };
                        let (a, w) = (engine.apart(t), t.n as f64);
                        sums[b].0 = [sums[b].0[0] + w * a.0 * a.0, sums[b].0[1] + w * a.1 * a.1, sums[b].0[2] + w * a.2 * a.2, sums[b].0[3] + w * a.3];
                        sums[b].1 += w;
                    }
                    line += &format!("  {} (from {low:.0} rpm):", names[c]);
                    for (b, label) in ["to 10 % under", "10 to 20 %", "further"].iter().enumerate() {
                        let (v, w) = sums[b];
                        if w > 0.0 {
                            line += &format!(" {label} {:.1} / {:.1} / {:.1} / {:+.1} dB ({w:.0})", (v[0] / w).sqrt(), (v[1] / w).sqrt(), (v[2] / w).sqrt(), v[3] / w);
                        }
                    }
                }
                eprintln!("{line}");
            }
        }
        Some("said") => {
            // said <bank.txt> <rpm> <throttle: 0 full, 1 part, 2 off>: the fitted engine's first 36 harmonics at that
            // rpm and throttle (dB under the loudest), how much of them moves, and its level by band; and the same
            // of each gathering of cycles within 5 % of that rpm, for what the engine was fitted to there.
            let (sources, rate) = sources(&args[2])?;
            let (rpm, class): (f64, usize) = (args[3].parse().unwrap_or(6500.0), args[4].parse().unwrap_or(2));
            let templates = model::templates(&sources, rate, Some(0));
            let fit = model::fit(&templates, sources.len(), &|_| true, 0);
            let engine = model::Engine::new(&templates, &fit, rate, None);
            let edges = [0.0, 400.0, 1200.0, 3000.0, 6000.0, 11_000.0];
            let row = |name: String, at: f64, level: &dyn Fn(usize) -> f64, moves: &dyn Fn(usize) -> f64| {
                let top = (1..=36).map(|k| level(k)).fold(f64::MIN, f64::max);
                let whole: f64 = (1..=model::K).filter(|k| *k as f64 * at / 120.0 < 11_000.0).map(|k| 10f64.powf(level(k) / 10.0)).sum();
                let bands: Vec<String> = edges.windows(2).map(|e| {
                    let ks: Vec<usize> = (1..=model::K).filter(|k| { let f = *k as f64 * at / 120.0; f >= e[0] && f < e[1] }).collect();
                    let p: f64 = ks.iter().map(|k| 10f64.powf(level(*k) / 10.0)).sum();
                    let mv: f64 = ks.iter().map(|k| moves(*k) * 10f64.powf(level(*k) / 10.0)).sum();
                    format!("{:+.1} ({:.0} %)", 10.0 * (p / whole).log10(), 100.0 * mv / p.max(1e-30))
                }).collect();
                eprintln!("{name}\n  first 36: {}\n  by band to 400, 1200, 3000, 6000, 11000 Hz, of the whole (and how much moves): {}", (1..=36).map(|k| format!("{:.0}", top - level(k))).collect::<Vec<_>>().join(" "), bands.join("  "));
            };
            row(format!("the engine at {rpm:.0} rpm"), rpm, &|k| engine.said(k, rpm, class).0, &|k| engine.said(k, rpm, class).1);
            for t in templates.iter().filter(|t| t.class == class && (t.rpm / rpm).ln().abs() < 0.05) {
                row(format!("recording {}, {} cycles at {:.0} rpm{}", t.recording, t.n, t.rpm, if t.loose { ", loose" } else { "" }), t.rpm, &|k| t.level(k), &|k| (t.moves[k - 1] / (t.power[k - 1] + 1e-30)).min(1.0));
                row(format!("  the engine at {:.0} rpm", t.rpm), t.rpm, &|k| engine.said(k, t.rpm, class).0, &|k| engine.said(k, t.rpm, class).1);
            }
        }
        Some("comb") => {
            // comb <bank.txt> [rpm from=5000] [rpm to=7500] [load from=0] [to=60]: what each recording's cycles are
            // made of at those revs and that pedal, every usable cycle counted however badly it fits. By band: the
            // firing frequency's harmonics (every sixth of the cycle's) and each bank's (every third) against the
            // cycle's others, harmonic for harmonic, and how much of the power is not the same in the cycle after: as
            // the cycles were cut, and (after the stroke) with each cycle slid along to where it best fits the one
            // before, which takes out what the cuts' own wavering adds. (The slide for the even harmonics is found on
            // the odd ones of the first 36 and the other way about, and for those above on all 36: a slide found on
            // the harmonics it is judged by would make noise look steady.)
            // Then the cycle's first 36 harmonics (dB under the loudest), and how the power from 4 to 10 kHz comes
            // and goes within a cycle: its ripple at the cycle's rate, twice it, each bank's (3), the firing rate
            // (6) and twice that, against the ripple at the other rates (what noise has anyway).
            let (sources, rate) = sources(&args[2])?;
            let arg = |k: usize, d: f64| args.get(k).and_then(|x| x.parse::<f64>().ok()).unwrap_or(d);
            let edges = [0.0, 400.0, 1200.0, 3000.0, 6000.0, 11_000.0];
            const SLOTS: usize = 24;
            for (r, s) in sources.iter().enumerate() {
                let x = &s.x[0];
                let (mut power, mut moved, mut slid) = (vec![0.0f64; model::K], vec![0.0f64; model::K], vec![0.0f64; model::K]);
                let (mut count, mut pairs, mut revs) = (0usize, 0usize, 0.0f64);

                let mut ripple = vec![0.0f64; SLOTS / 2 + 1];
                let mut last: Option<(usize, Vec<(f64, f64)>)> = None;
                for i in 0..s.cycles.len() {
                    let (rpm, load) = (s.cycles.rpm(i, rate), 100.0 * s.load[i] as f64);
                    if !s.usable[i] || rpm < arg(3, 5000.0) || rpm >= arg(4, 7500.0) || load < arg(5, 0.0) || load > arg(6, 60.0) || s.cycles.marks[i] < 0.0 || s.cycles.marks[i + 1] >= x.len() as f64 {
                        continue;
                    }
                    let h = model::harmonics(x, s.cycles.marks[i], s.cycles.marks[i + 1]);
                    for k in 0..model::K {
                        power[k] += h[k].0 * h[k].0 + h[k].1 * h[k].1;
                    }
                    if let Some((_, before)) = last.as_ref().filter(|l| l.0 + 1 == i) {
                        for k in 0..model::K {
                            moved[k] += 0.5 * ((h[k].0 - before[k].0).powi(2) + (h[k].1 - before[k].1).powi(2));
                        }
                        let by = [model::slide(before, &h, &|k| k % 2 == 0), model::slide(before, &h, &|k| k % 2 == 1), model::slide(before, &h, &|_| true)];
                        for k in 1..=model::K {
                            let turned = model::slid(h[k - 1], k, by[if k > 36 { 2 } else { k % 2 }]);
                            slid[k - 1] += 0.5 * ((turned.0 - before[k - 1].0).powi(2) + (turned.1 - before[k - 1].1).powi(2));
                        }
                        pairs += 1;
                    }
                    // The band's power along the cycle, from its harmonics; and that power's own harmonics.
                    let (lo, hi) = (((4000.0 * 120.0 / rpm) as usize).max(1), ((10_000.0 * 120.0 / rpm) as usize).min(model::K));
                    let along: Vec<f64> = (0..SLOTS)
                        .map(|q| {
                            let a = 2.0 * std::f64::consts::PI * q as f64 / SLOTS as f64;
                            let (mut re, mut im) = (0.0, 0.0);
                            for k in lo..=hi {
                                let (c, sn) = ((k as f64 * a).cos(), (k as f64 * a).sin());
                                re += h[k - 1].0 * c - h[k - 1].1 * sn;
                                im += h[k - 1].0 * sn + h[k - 1].1 * c;
                            }
                            re * re + im * im
                        })
                        .collect();
                    let mean = along.iter().sum::<f64>() / SLOTS as f64;
                    for (m, v) in ripple.iter_mut().enumerate().skip(1) {
                        let (mut re, mut im) = (0.0, 0.0);
                        for (q, p) in along.iter().enumerate() {
                            let a = 2.0 * std::f64::consts::PI * (m * q) as f64 / SLOTS as f64;
                            re += p * a.cos();
                            im += p * a.sin();
                        }
                        *v += (re * re + im * im).sqrt() / (SLOTS as f64 * mean.max(1e-30));
                    }
                    revs += rpm.ln();
                    count += 1;
                    last = Some((i, h));
                }
                if count < 8 {
                    eprintln!("recording {r}: {count} cycles");
                    continue;
                }
                let rpm = (revs / count as f64).exp();
                let whole: f64 = (1..=model::K).filter(|k| (*k as f64 * rpm / 120.0) < 11_000.0).map(|k| power[k - 1]).sum();
                let mut line = format!("recording {r}: {count} cycles about {rpm:.0} rpm;");
                for e in edges.windows(2) {
                    let ks: Vec<usize> = (1..=model::K).filter(|k| { let f = *k as f64 * rpm / 120.0; f >= e[0] && f < e[1] }).collect();
                    let mean = |pick: &dyn Fn(usize) -> bool| { let v: Vec<f64> = ks.iter().filter(|k| pick(**k)).map(|k| power[k - 1]).collect(); v.iter().sum::<f64>() / v.len().max(1) as f64 };
                    let (firing, bank, rest) = (mean(&|k| k % 6 == 0), mean(&|k| k % 3 == 0 && k % 6 != 0), mean(&|k| k % 3 != 0));
                    let (all, moving, sliding): (f64, f64, f64) = (ks.iter().map(|k| power[k - 1]).sum(), ks.iter().map(|k| moved[k - 1]).sum(), ks.iter().map(|k| slid[k - 1]).sum());
                    line += &format!("  to {:.0} Hz ({:+.1} dB of the whole): firing {:+.1}, banks {:+.1} dB over the rest, {:.0} | {:.0} % moves;", e[1], 10.0 * (all / whole.max(1e-30)).log10(), 10.0 * (firing / rest.max(1e-30)).log10(), 10.0 * (bank / rest.max(1e-30)).log10(),
                        100.0 * (moving / pairs.max(1) as f64) / (all / count as f64).max(1e-30), 100.0 * (sliding / pairs.max(1) as f64) / (all / count as f64).max(1e-30));
                }
                eprintln!("{line}");
                let top = power[..36].iter().cloned().fold(0.0, f64::max).max(1e-30);
                eprintln!("  the first 36 harmonics (dB under the loudest): {}", (0..36).map(|k| format!("{:.0}", -10.0 * (power[k] / top).max(1e-9).log10())).collect::<Vec<_>>().join(" "));
                let at = |m: usize| ripple[m] / count as f64;
                let mut others: Vec<f64> = (1..=SLOTS / 2).filter(|m| ![1, 2, 3, 6, 12].contains(m)).map(at).collect();
                others.sort_by(|a, b| a.total_cmp(b));
                eprintln!("  4 to 10 kHz, the power's ripple within the cycle: at its rate {:.2}, twice {:.2}, each bank's {:.2}, firing {:.2}, twice firing {:.2}; the others' middle {:.2}", at(1), at(2), at(3), at(6), at(12), others[others.len() / 2]);
            }
        }
        Some("tone") => {
            // tone <bank.txt> <rpm from> <to> <load from> <to>: each recording's level by third octave over its
            // cycles at that rpm and load (0 to 100), the later ones against the first.
            let (sources, rate) = sources(&args[2])?;
            let arg = |k: usize| args.get(k).and_then(|x| x.parse::<f64>().ok()).unwrap_or(0.0);
            let n = 4096;
            let fft = fft::Fft::new(n);
            let window = fft::hann(n);
            let edges: Vec<f64> = (0..=27).map(|k| 44.7 * 2f64.powf(k as f64 / 3.0)).collect();
            let bin = rate / n as f64;
            let mut levels: Vec<(Vec<f64>, usize)> = Vec::new();
            for s in &sources {
                let (mut sum, mut count) = (vec![0.0f64; 27], 0usize);
                for i in 0..s.cycles.len() {
                    let (rpm, load) = (s.cycles.rpm(i, rate), 100.0 * s.load[i] as f64);
                    let mid = (0.5 * (s.cycles.marks[i] + s.cycles.marks[i + 1])) as usize;
                    if !s.usable[i] || s.cycles.fit[i] < 0.5 || rpm < arg(3) || rpm >= arg(4) || load < arg(5) || load > arg(6) || mid < n / 2 || mid + n / 2 > s.x[0].len() {
                        continue;
                    }
                    for c in &s.x {
                        let mut re: Vec<f32> = (0..n).map(|k| c[mid - n / 2 + k] * window[k]).collect();
                        let mut im = vec![0.0f32; n];
                        fft.forward(&mut re, &mut im);
                        for (b, e) in edges.windows(2).enumerate() {
                            let (lo, hi) = ((e[0] / bin) as usize, ((e[1] / bin) as usize).min(n / 2));
                            sum[b] += (lo..hi.max(lo + 1)).map(|k| (re[k] as f64).powi(2) + (im[k] as f64).powi(2)).sum::<f64>();
                        }
                    }
                    count += 1;
                }
                levels.push((sum.iter().map(|v| v / count.max(1) as f64 + 1e-18).collect(), count));
            }
            let total = |l: &[f64]| 10.0 * l.iter().sum::<f64>().log10();
            for (k, (l, count)) in levels.iter().enumerate() {
                let mut line = format!("recording {k}: {count} cycles, level {:+.1} dB", total(l) - total(&levels[0].0));
                if k > 0 {
                    line += "; by third octave against the first (dB), levels made equal:";
                    for b in 2..26 {
                        line += &format!(" {:.0}Hz {:+.1}", (edges[b] * edges[b + 1]).sqrt(), 10.0 * (l[b] / levels[0].0[b]).log10() - (total(l) - total(&levels[0].0)));
                    }
                }
                eprintln!("{line}");
            }
        }
        Some("reference") => {
            // reference <bank.txt> <channel> <out.csv>: the recordings' gatherings of cycles (model::templates) as a
            // table, for the simulated engine to be set against: a row for each gathering (its recording, throttle
            // class, rpm, cycles, pedal, whether its level counts), then the power of its harmonics 1 to K, then how
            // much of each moves.
            let (sources, rate) = sources(&args[2])?;
            let templates = model::templates(&sources, rate, args[3].parse().ok());
            let mut out = format!("recording,class,rpm,n,load,level counts,{},{}\n", (1..=model::K).map(|k| format!("p{k}")).collect::<Vec<_>>().join(","), (1..=model::K).map(|k| format!("m{k}")).collect::<Vec<_>>().join(","));
            for t in &templates {
                let row = |v: &[f64]| v.iter().map(|x| format!("{x:.4e}")).collect::<Vec<_>>().join(",");
                out += &format!("{},{},{:.1},{},{:.3},{},{},{}\n", t.recording, t.class, t.rpm, t.n, t.load, !t.pressed as u8, row(&t.power), row(&t.moves));
            }
            std::fs::write(&args[4], out)?;
            eprintln!("{} gatherings", templates.len());
        }
        Some("spectrum") => {
            // spectrum <recording.wav> <from s> <to s> [rpm]: the mean spectrum's peaks.
            let wav = wav::read(&args[2])?;
            let x = wav.mono();
            let (from, to): (f64, f64) = (args[3].parse().unwrap_or(0.0), args[4].parse().unwrap_or(1.0));
            let rpm: Option<f64> = args.get(5).and_then(|a| a.parse().ok());
            let n = 16384;
            let part = &x[(from * wav.rate) as usize..((to * wav.rate) as usize).min(x.len())];
            let frames = fft::spectra(part, n, n / 4, n);
            let mut mean = vec![0.0f64; n / 2];
            for f in &frames {
                for (m, v) in mean.iter_mut().zip(f) {
                    *m += (*v as f64).powi(2) / frames.len() as f64;
                }
            }
            let bin = wav.rate / n as f64;
            let db = |v: f64| 10.0 * (v + 1e-12).log10();
            let total: f64 = mean.iter().sum();
            // Energy by band.
            for (lo, hi) in [(0.0, 100.0), (100.0, 300.0), (300.0, 700.0), (700.0, 1500.0), (1500.0, 3000.0), (3000.0, 6000.0), (6000.0, 12000.0), (12000.0, 24000.0)] {
                let e: f64 = mean[(lo / bin) as usize..((hi / bin) as usize).min(n / 2)].iter().sum();
                eprintln!("  {lo:6.0}-{hi:6.0} Hz: {:6.1} dB of the whole", db(e / total));
            }
            let mut peaks: Vec<(f64, usize)> = (3..n / 2 - 3)
                .filter(|k| (1..=3).all(|d| mean[*k] > mean[k - d] && mean[*k] > mean[k + d]))
                .map(|k| (mean[k], k))
                .collect();
            peaks.sort_by(|a, b| b.0.total_cmp(&a.0));
            let top = peaks[0].0;
            let mut shown: Vec<(f64, usize)> = peaks.into_iter().take(40).collect();
            shown.sort_by_key(|p| p.1);
            for (v, k) in shown {
                let f = k as f64 * bin;
                let order = rpm.map_or(String::new(), |r| format!("  order {:.2}", f / (r / 60.0)));
                eprintln!("  {f:8.1} Hz {:6.1} dB{order}", db(v / top));
            }
        }
        _ => eprintln!("track <recording.wav> <feed.csv> <out.csv> [offset]"),
    }
    Ok(())
}
