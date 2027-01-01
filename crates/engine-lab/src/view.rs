//! The pictures: the engine's harmonics against a recording's, and how a
//! sound's spectrum goes on in time.

use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, Rect, Sense, Stroke, Ui};
use engine_sim::listen::{fourier, Turn};
use engine_sim::measure::{lines, K};

pub const OURS: Color32 = Color32::from_rgb(0x4c, 0x9a, 0xe8);
pub const THEIRS: Color32 = Color32::from_rgb(0xf0, 0x9a, 0x3e);

/// The recordings' harmonics, as `sound-lab reference` writes them.
pub struct Reference {
    pub name: String,
    rows: Vec<Row>,
}

struct Row {
    class: usize,
    rpm: f64,
    cycles: f64,
    power: Vec<f64>,
}

impl Reference {
    pub fn read(name: &str, text: &str) -> Option<Self> {
        let rows: Vec<Row> = text
            .lines()
            .skip(1)
            .filter_map(|l| {
                let v: Vec<f64> = l.split(',').map(|v| v.parse().unwrap_or(f64::NAN)).collect();
                (v.len() >= 6 + 2 * K).then(|| Row { class: v[1] as usize, rpm: v[2], cycles: v[3], power: v[6..6 + K].to_vec() })
            })
            .collect();
        (!rows.is_empty()).then(|| Self { name: name.to_string(), rows })
    }

    /// The harmonics' power about a speed (within 4 %) at a pedal: the mean
    /// of the recordings' levels, each taken as loud as the others.
    pub fn at(&self, rpm: f64, pedal: f64) -> Option<Vec<f64>> {
        let class = if pedal >= 0.95 { 0 } else if pedal > 0.05 { 1 } else { 2 };
        let (mut sum, mut all) = (vec![0.0; K], 0.0);
        for r in self.rows.iter().filter(|r| r.class == class && (r.rpm / rpm).ln().abs() < 0.04) {
            let whole: f64 = r.power[1..60].iter().sum::<f64>().max(1e-30);
            let weight = r.cycles.min(40.0);
            sum.iter_mut().zip(&r.power).for_each(|(s, p)| *s += weight * (p / whole).max(1e-9).ln());
            all += weight;
        }
        (all > 0.0).then(|| sum.iter().map(|s| (s / all).exp()).collect())
    }
}

/// The harmonics' power (line and noise) in a sound whose cycles are
/// marked: of its last second or so.
pub fn harmonics(sound: &[f32], marks: &[f64]) -> Option<Vec<f64>> {
    let marks = &marks[marks.len().saturating_sub(65)..];
    if marks.len() < 10 {
        return None;
    }
    // (Only what runs steadily has lines.)
    let long = |k: usize| marks[k + 1] - marks[k];
    let n = marks.len() - 1;
    let (first, last) = (long(0), long(n - 1));
    if (first / last - 1.0).abs() > 0.01 {
        return None;
    }
    let l = lines(sound, marks);
    // (The noise is counted as a line's height squared.)
    Some(l.line.iter().zip(&l.floor).map(|(a, f)| a.0 * a.0 + a.1 * a.1 + f).collect())
}

const SHOWN: usize = 48;
const DEEP: f64 = 45.0;
const OVER: f64 = 6.0;

/// Draw the simulated engine's harmonics as bars and the recording's as
/// marks over them, each against its own loudest; say how far apart they
/// are.
pub fn orders(ui: &mut Ui, ours: Option<&[f64]>, theirs: Option<&[f64]>, rpm: f64, height: f32) -> Option<f64> {
    let (response, painter) = ui.allocate_painter(vec2(ui.available_width(), height), Sense::hover());
    let whole = response.rect;
    let area = Rect::from_min_max(whole.min + vec2(38.0, 6.0), whole.max - vec2(6.0, 20.0));
    let dim = ui.visuals().weak_text_color();
    let grid = Stroke::new(1.0, ui.visuals().faint_bg_color.gamma_multiply(2.5));
    let small = FontId::proportional(11.0);
    painter.rect_filled(whole, 4.0, ui.visuals().extreme_bg_color);
    for db in [0.0, 10.0, 20.0, 30.0, 40.0] {
        let y = area.top() + ((db + OVER) / (DEEP + OVER)) as f32 * area.height();
        painter.line_segment([pos2(area.left(), y), pos2(area.right(), y)], grid);
        painter.text(pos2(area.left() - 4.0, y), Align2::RIGHT_CENTER, if db == 0.0 { "0 dB".to_string() } else { format!("-{db:.0}") }, small.clone(), dim);
    }
    let wide = area.width() / SHOWN as f32;
    for k in (1..=SHOWN).filter(|k| k % 6 == 0) {
        painter.text(pos2(area.left() + (k as f32 - 0.5) * wide, area.bottom() + 3.0), Align2::CENTER_TOP, format!("{}", k / 2), small.clone(), dim);
    }
    // Each against its loudest harmonic; both laid so that they agree best over the strong ones.
    let level = |p: &[f64]| -> Vec<f64> {
        let most = p[..SHOWN].iter().fold(1e-30, |m: f64, v| m.max(*v));
        p[..SHOWN].iter().map(|v| 10.0 * (v / most).max(1e-9).log10()).collect()
    };
    let y = |db: f64| area.top() + ((OVER - db).clamp(0.0, DEEP + OVER) / (DEEP + OVER)) as f32 * area.height();
    let (ours, theirs) = (ours.map(level), theirs.map(level));
    let mut apart = None;
    let mut shift = 0.0;
    if let (Some(a), Some(b)) = (&ours, &theirs) {
        let strong: Vec<usize> = (1..SHOWN).filter(|k| b[*k] > -30.0).collect();
        if !strong.is_empty() {
            let n = strong.len() as f64;
            shift = strong.iter().map(|k| a[*k] - b[*k]).sum::<f64>() / n;
            apart = Some((strong.iter().map(|k| (a[*k] - b[*k] - shift).powi(2)).sum::<f64>() / n).sqrt());
        }
    }
    if let Some(a) = &ours {
        for (k, db) in a.iter().enumerate() {
            let x = area.left() + k as f32 * wide;
            painter.rect_filled(Rect::from_min_max(pos2(x + 0.18 * wide, y(*db)), pos2(x + 0.82 * wide, area.bottom())), 1.0, OURS);
        }
    }
    if let Some(b) = &theirs {
        for (k, db) in b.iter().enumerate().filter(|b| *b.1 + shift > -DEEP) {
            let x = area.left() + k as f32 * wide;
            painter.line_segment([pos2(x, y(db + shift)), pos2(x + wide, y(db + shift))], Stroke::new(2.5, THEIRS));
        }
    }
    if ours.is_none() {
        painter.text(area.center(), Align2::CENTER_CENTER, "Shown while the engine runs at a steady speed.", FontId::proportional(13.0), dim);
    }
    if let Some(at) = response.hover_pos().filter(|p| area.contains(*p)) {
        let k = (((at.x - area.left()) / wide) as usize).min(SHOWN - 1);
        let say = |v: &Option<Vec<f64>>, by: f64| v.as_ref().map_or("none".to_string(), |v| format!("{:.1} dB", v[k] + by));
        let text = format!("Order {} ({:.0} Hz)\nsimulated {}\nrecorded {}", (k + 1) as f64 / 2.0, (k + 1) as f64 * rpm / 120.0, say(&ours, 0.0), say(&theirs, shift));
        response.on_hover_text_at_pointer(text);
    }
    apart
}

/// How far up the picture of a sound goes (Hz).
pub const UP_TO: f64 = 6000.0;

/// A sound's spectrum in time as a picture: time to the right, frequency
/// upwards, the louder the brighter.
pub fn picture(sound: &[f32], rate: f64) -> Option<egui::ColorImage> {
    let size = 2048;
    if sound.len() < size {
        return None;
    }
    let (wide, high) = (700usize.min((sound.len() - size) / 64 + 1), (UP_TO * size as f64 / rate) as usize);
    let mut power = vec![0.0f32; wide * high];
    for x in 0..wide {
        let from = if wide > 1 { (sound.len() - size) * x / (wide - 1) } else { 0 };
        let mut s: Vec<Turn> = (0..size).map(|i| Turn(sound[from + i] as f64 * (0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / size as f64).cos()), 0.0)).collect();
        fourier(&mut s, false);
        for y in 0..high {
            power[y * wide + x] = (s[y].0 * s[y].0 + s[y].1 * s[y].1) as f32;
        }
    }
    let most = power.iter().fold(1e-30f32, |m, v| m.max(*v));
    let mut rgb = Vec::with_capacity(3 * wide * high);
    for y in (0..high).rev() {
        for x in 0..wide {
            let v = (1.0 + 10.0 * (power[y * wide + x] / most).max(1e-9).log10() / 62.0).clamp(0.0, 1.0);
            // (From the ground's colour over blue to near white.)
            let stops = [[16.0, 18.0, 24.0], [24.0, 54.0, 104.0], [56.0, 128.0, 200.0], [150.0, 205.0, 235.0], [250.0, 250.0, 240.0]];
            let at = v * 4.0;
            let (i, t) = ((at as usize).min(3), at - (at as usize).min(3) as f32);
            rgb.extend((0..3).map(|c| (stops[i][c] + (stops[i + 1][c] - stops[i][c]) * t) as u8));
        }
    }
    Some(egui::ColorImage::from_rgb([wide, high], &rgb))
}

/// Draw such a picture with its scales, and a line where the sound is now.
pub fn spectrogram(ui: &mut Ui, texture: &egui::TextureHandle, seconds: f64, now: Option<f64>, height: f32) {
    let (response, painter) = ui.allocate_painter(vec2(ui.available_width(), height), Sense::hover());
    let whole = response.rect;
    let area = Rect::from_min_max(whole.min + vec2(38.0, 4.0), whole.max - vec2(6.0, 18.0));
    let dim = ui.visuals().weak_text_color();
    let small = FontId::proportional(11.0);
    painter.image(texture.id(), area, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    for khz in 0..=(UP_TO / 1000.0) as usize {
        let y = area.bottom() - (khz as f64 * 1000.0 / UP_TO) as f32 * area.height();
        painter.text(pos2(area.left() - 4.0, y), Align2::RIGHT_CENTER, if khz == 0 { "0 Hz".to_string() } else { format!("{khz} k") }, small.clone(), dim);
    }
    let step = [0.1, 0.2, 0.5, 1.0, 2.0, 5.0, 10.0, 20.0, 50.0].into_iter().find(|s| seconds / s <= 10.0).unwrap_or(100.0);
    for k in 0..=(seconds / step) as usize {
        let x = area.left() + (k as f64 * step / seconds) as f32 * area.width();
        painter.text(pos2(x, area.bottom() + 2.0), Align2::CENTER_TOP, format!("{} s", ((k as f64 * step) * 10.0).round() / 10.0), small.clone(), dim);
    }
    if let Some(t) = now {
        let x = area.left() + (t / seconds).clamp(0.0, 1.0) as f32 * area.width();
        painter.line_segment([pos2(x, area.top()), pos2(x, area.bottom())], Stroke::new(1.5, THEIRS));
    }
    if let Some(p) = response.hover_pos().filter(|p| area.contains(*p)) {
        let (t, f) = ((p.x - area.left()) as f64 / area.width() as f64 * seconds, (area.bottom() - p.y) as f64 / area.height() as f64 * UP_TO);
        response.on_hover_text_at_pointer(format!("{t:.2} s, {f:.0} Hz"));
    }
}
