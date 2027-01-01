//! The car's data as the timing feed has it, a few samples a second:
//! `t,rpm,throttle,brake` and whatever else, with t in s from the lap's
//! start.

pub struct Tele {
    pub t: Vec<f64>,
    pub rpm: Vec<f64>,
    pub throttle: Vec<f64>,
    pub brake: Vec<f64>,
}

pub fn read(path: &str) -> std::io::Result<Tele> {
    let text = std::fs::read_to_string(path)?;
    let mut cols = vec![Vec::new(); 4];
    for line in text.lines().skip(1) {
        let v: Vec<f64> = line.split(',').filter_map(|x| x.trim().parse().ok()).collect();
        // (A file with fewer columns: nothing in those it lacks.)
        if v.len() >= 2 {
            for (k, c) in cols.iter_mut().enumerate() {
                c.push(v.get(k).copied().unwrap_or(0.0));
            }
        }
    }
    let mut it = cols.into_iter();
    let mut next = || it.next().unwrap_or_default();
    Ok(Tele { t: next(), rpm: next(), throttle: next(), brake: next() })
}

/// `ys` at `x` on the line through the samples either side; none outside.
pub fn at(xs: &[f64], ys: &[f64], x: f64) -> Option<f64> {
    if xs.is_empty() || x < xs[0] || x > xs[xs.len() - 1] {
        return None;
    }
    let hi = xs.partition_point(|v| *v <= x).min(xs.len() - 1).max(1);
    let lo = hi - 1;
    let f = (x - xs[lo]) / (xs[hi] - xs[lo]).max(1e-9);
    Some(ys[lo] + (ys[hi] - ys[lo]) * f.clamp(0.0, 1.0))
}

impl Tele {
    /// The least and the most rpm of the samples within `within` s of `t`.
    pub fn range(&self, t: f64, within: f64) -> Option<(f64, f64)> {
        let from = self.t.partition_point(|v| *v < t - within);
        let to = self.t.partition_point(|v| *v <= t + within);
        // (And the sample either side, for a gap in the feed.)
        let (from, to) = (from.saturating_sub(1), (to + 1).min(self.t.len()));
        if t < self.t[0] - within || t > self.t[self.t.len() - 1] + within {
            return None;
        }
        let r = &self.rpm[from..to];
        Some((r.iter().cloned().fold(f64::MAX, f64::min), r.iter().cloned().fold(f64::MIN, f64::max)))
    }
}
