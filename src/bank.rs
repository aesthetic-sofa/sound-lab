//! The fitted tables as one file, for a player that has no recordings:
//! each engine layer (its filter, its tables, how it lives), and the
//! plank, the transmission, the kerbs and the wind, each already at the
//! size it is heard at against the engine. JSON; numbers to six
//! figures.

use crate::model::{Engine, Life};

fn number(v: f64) -> String {
    if v.is_finite() { format!("{v:.6e}") } else { "0".to_string() }
}

pub fn list(v: &[f64]) -> String {
    format!("[{}]", v.iter().map(|x| number(*x)).collect::<Vec<_>>().join(","))
}

/// Power by bin of `step` Hz.
pub fn spectrum(step: f64, power: &[f64]) -> String {
    format!("{{\"step\":{},\"power\":{}}}", number(step), list(power))
}

/// What a simulated engine's layer has besides (no real recording tells
/// them apart from all else in it): how its noise swells and dies through
/// the cycle, a table at a time (see `model::pulses`), and its bangs, as
/// they are to stand in the file.
#[derive(Default)]
pub struct More {
    pub pulse: [Vec<Vec<Vec<f64>>>; 3],
    pub bangs: Option<String>,
    /// How a lift dies away: see `after`.
    pub after: Option<String>,
}

/// How much louder than at rest a channel is right after a lift (dB), and
/// for how long (s), from the table the recorder writes beside its sound.
pub fn after(table: &str, channel: usize) -> Option<String> {
    let (louder, lasts) = table.lines().nth(channel)?.split_once(',')?;
    Some(format!("{{\"louder\":{},\"lasts\":{}}}", number(louder.parse().ok()?), number(lasts.parse().ok()?)))
}

fn short(v: &[f64]) -> String {
    format!("[{}]", v.iter().map(|x| if x.abs() < 5e-4 { "0".to_string() } else { format!("{x:.3}") }).collect::<Vec<_>>().join(","))
}

/// A layer's bangs from the table the recorder writes beside its sound
/// (`engine_sim::record::Recording::write`): the channel's own.
pub fn bangs(table: &str, channel: usize, rate: f64) -> Option<String> {
    let mut rows = table.lines().map(|l| l.split(',').map(|v| v.parse::<f64>().unwrap_or(0.0)).collect::<Vec<f64>>());
    let of: [f64; 6] = rows.next()?.try_into().ok()?;
    let mut kinds: [(f64, Vec<String>); 3] = Default::default();
    for r in rows.filter(|r| r.len() > 5 && r[0] as usize == channel && (r[1] as usize) < 3) {
        let kind = &mut kinds[r[1] as usize];
        kind.0 = r[2];
        kind.1.push(format!("{{\"rpm\":{},\"sound\":[{}]}}", number(r[3]), r[4..].iter().map(|v| format!("{v:.3e}")).collect::<Vec<_>>().join(",")));
    }
    Some(format!(
        "{{\"rate\":{},\"idle\":{},\"limit\":{},\"few\":{},\"blip\":{},\"heats\":{},\"cools\":{},\"kinds\":[{}]}}",
        number(rate), number(of[0]), number(of[1]), number(of[2]), number(of[3]), number(of[4]), number(of[5]),
        kinds.iter().map(|(often, waves)| format!("{{\"often\":{},\"waves\":[{}]}}", number(*often), waves.join(","))).collect::<Vec<_>>().join(",")
    ))
}

/// An engine layer: its name, how much of it goes to the left and the
/// right, the engine, how it lives and what more there is.
pub fn engine(name: &str, out: [f64; 2], e: &Engine, life: &Life, more: &More) -> String {
    // (The filter as far as the harmonics go: 11 kHz.)
    let bins = ((11_500.0 / e.response.step) as usize).min(e.response.gain.len());
    let tables = e.tables.iter().zip(&more.pulse).map(|(class, pulse)| {
        let pulsing = |i: usize| pulse.get(i).map_or(String::new(), |p| format!(",\"pulse\":[{}]", p.iter().map(|b| short(b)).collect::<Vec<_>>().join(",")));
        format!("[{}]", class.iter().enumerate().map(|(i, t)| format!("{{\"rpm\":{},\"load\":{},\"phase\":{},\"moves\":{},\"detail\":{}{}}}", number(t.rpm), number(t.load), list(&t.phase), list(&t.moves), list(&t.detail), pulsing(i))).collect::<Vec<_>>().join(","))
    }).collect::<Vec<_>>().join(",");
    let besides = format!(
        "{}{}{}",
        if more.pulse.iter().all(Vec::is_empty) { String::new() } else { format!(",\"by_load\":true,\"pulse_to\":{}", list(&crate::model::PULSE_TO)) },
        more.bangs.as_ref().map_or(String::new(), |b| format!(",\"bangs\":{b}")),
        more.after.as_ref().map_or(String::new(), |a| format!(",\"after\":{a}"))
    );
    let usual = e.usual.iter().map(|class| format!("[{},{}]", list(&class[0]), list(&class[1]))).collect::<Vec<_>>().join(",");
    let u = &life.unloaded;
    let b = &life.brap;
    format!(
        "{{\"name\":\"{name}\",\"out\":{},\"response\":{{\"step\":{},\"gain\":{},\"phase\":{}}},\"tilt\":[{}],\"level\":[{}],\"low\":[{}],\"tables\":[{tables}],\"usual\":[{usual}],\"beyond\":\"{:?}\",\"life\":{{\"grit\":{},\"lasting\":{},\"off\":{},\"drift\":[{}],\"spells\":{},\"rough\":{},\"dip\":{},\"unloaded\":{{\"quiet\":{},\"rasp\":{},\"rumble\":{},\"dull\":{},\"swing\":{}}},\"brap\":{{\"chance\":{},\"high\":{},\"lasts\":{},\"lead\":{},\"stray\":{}}},\"levelled\":{},\"own_pedal\":{}}}{besides}}}",
        list(&out),
        number(e.response.step),
        list(&e.response.gain[..bins]),
        list(&e.response.phase[..bins]),
        e.tilt.iter().map(|t| list(t)).collect::<Vec<_>>().join(","),
        e.level.iter().map(|l| list(&[l.0, l.1])).collect::<Vec<_>>().join(","),
        e.low.iter().map(|l| l.map_or("null".to_string(), |l| list(&[l.0, l.1]))).collect::<Vec<_>>().join(","),
        e.beyond,
        number(life.grit),
        list(&[life.lasting.0, life.lasting.1]),
        number(life.off),
        life.drift.iter().map(|d| list(&[d.0, d.1])).collect::<Vec<_>>().join(","),
        number(life.spells),
        number(life.rough),
        number(life.dip),
        number(u.quiet),
        number(u.rasp),
        number(u.rumble),
        number(u.dull),
        number(u.swing),
        number(b.chance),
        list(&[b.high.0, b.high.1]),
        list(&[b.lasts.0, b.lasts.1]),
        number(b.lead),
        number(b.stray),
        life.levelled,
        life.own_pedal,
    )
}
