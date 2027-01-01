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

/// An engine layer: its name, how much of it goes to the left and the
/// right, the engine and how it lives.
pub fn engine(name: &str, out: [f64; 2], e: &Engine, life: &Life) -> String {
    // (The filter as far as the harmonics go: 11 kHz.)
    let bins = ((11_500.0 / e.response.step) as usize).min(e.response.gain.len());
    let tables = e.tables.iter().map(|class| {
        format!("[{}]", class.iter().map(|t| format!("{{\"rpm\":{},\"load\":{},\"phase\":{},\"moves\":{},\"detail\":{}}}", number(t.rpm), number(t.load), list(&t.phase), list(&t.moves), list(&t.detail))).collect::<Vec<_>>().join(","))
    }).collect::<Vec<_>>().join(",");
    let usual = e.usual.iter().map(|class| format!("[{},{}]", list(&class[0]), list(&class[1]))).collect::<Vec<_>>().join(",");
    let u = &life.unloaded;
    let b = &life.brap;
    format!(
        "{{\"name\":\"{name}\",\"out\":{},\"response\":{{\"step\":{},\"gain\":{},\"phase\":{}}},\"tilt\":[{}],\"level\":[{}],\"low\":[{}],\"tables\":[{tables}],\"usual\":[{usual}],\"beyond\":\"{:?}\",\"life\":{{\"grit\":{},\"lasting\":{},\"off\":{},\"drift\":[{}],\"spells\":{},\"rough\":{},\"dip\":{},\"unloaded\":{{\"quiet\":{},\"rasp\":{},\"rumble\":{},\"dull\":{},\"swing\":{}}},\"brap\":{{\"chance\":{},\"high\":{},\"lasts\":{},\"lead\":{},\"stray\":{}}},\"levelled\":{},\"own_pedal\":{}}}}}",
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
