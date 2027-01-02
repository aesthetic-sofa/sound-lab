//! The microphones' desk: what each makes of the sound, to be seen, drawn
//! over and kept.

use crate::view::{OURS, THEIRS};
use eframe::egui::{self, pos2, vec2, Align2, FontId, Pos2, Rect, RichText, Sense, Stroke, Ui};
use engine_sim::listen::{Mic, SOURCES};
use engine_sim::spec::Spec;
use std::sync::Arc;

/// Where the microphones' files are.
const FOLDER: &str = "data/microphones";

type Points = Vec<(f64, f64)>;

/// A microphone as it was found: its file (none: one of an engine's
/// places), and how it is there.
pub struct Held {
    pub file: String,
    pub saved: Arc<Mic>,
}

/// The places about an engine, and then the microphones that have files:
/// the recordings' channels there are for it, and those kept from the desk.
pub fn held(spec: &Spec) -> Vec<Held> {
    let mut out: Vec<Held> = Mic::places(spec).into_iter().map(|m| Held { file: String::new(), saved: Arc::new(m) }).collect();
    let mut files: Vec<String> = std::fs::read_dir(FOLDER).into_iter().flatten().flatten().map(|e| format!("{FOLDER}/{}", e.file_name().to_string_lossy())).filter(|f| f.ends_with(".txt")).collect();
    files.sort();
    for file in files {
        match std::fs::read_to_string(&file).map_err(|e| e.to_string()).and_then(|t| Mic::read(&t)) {
            Ok(m) => out.push(Held { file, saved: Arc::new(m) }),
            Err(e) => eprintln!("{file}: {e}"),
        }
    }
    out
}

/// What is being done to them.
#[derive(Default)]
pub struct Desk {
    pub open: bool,
    pub mic: usize,
    /// A curve is being changed just now.
    pub moving: bool,
    source: usize,
    /// What is done to one source's curve is done to the others'.
    alike: bool,
    undo: Vec<(usize, Arc<Mic>)>,
    /// The name a copy is to have, and of which microphone.
    name: (usize, String),
    nearer: (usize, String),
    /// The scale's ends (dB) and the pointer's last place while a curve is drawn.
    drawn: Option<([f64; 2], Pos2)>,
    /// Something is held down: all it does is one change.
    down: bool,
}

/// The curve of a microphone that is looked at: a place has one for all.
fn curve(m: &mut Mic, source: usize) -> &mut Points {
    match &mut m.fitted {
        Some(f) => &mut f.responses[source],
        None => &mut m.response,
    }
}

/// A curve without what is narrower than about a third of an octave.
fn smooth(points: &[(f64, f64)]) -> Points {
    let share = |a: f64, b: f64| (-((a / b).log2() / 0.17).powi(2)).exp();
    // (Points stand closer here than there: each counts for as much of the scale as it has to itself.)
    let room = |k: usize| (points[(k + 1).min(points.len() - 1)].0 / points[k.saturating_sub(1)].0).log2().max(1e-6);
    points
        .iter()
        .map(|(f, _)| {
            let (sum, all) = points.iter().enumerate().fold((0.0, 0.0), |s, (k, p)| { let w = share(*f, p.0) * room(k); (s.0 + w * p.1, s.1 + w) });
            (*f, sum / all)
        })
        .collect()
}

/// Lay those points of a curve that the pointer went over where it went.
fn draw(points: &mut Points, from: (f64, f64), to: (f64, f64), near: f64) {
    let (a, b) = if from.0 <= to.0 { (from, to) } else { (to, from) };
    for p in points.iter_mut().filter(|p| p.0 >= a.0 / near && p.0 <= b.0 * near) {
        let t = if b.0 > a.0 { ((p.0 / a.0).ln() / (b.0 / a.0).ln()).clamp(0.0, 1.0) } else { 1.0 };
        p.1 = a.1 + t * (b.1 - a.1);
    }
}

/// What a curve says at a frequency.
fn level(points: &[(f64, f64)], f: f64) -> f64 {
    let k = points.partition_point(|p| p.0 < f);
    match (k.checked_sub(1).map(|k| points[k]), points.get(k)) {
        (Some(a), Some(b)) => a.1 + (b.1 - a.1) * (f / a.0).ln() / (b.0 / a.0).ln(),
        (Some(p), None) | (None, Some(&p)) => p.1,
        (None, None) => 0.0,
    }
}

fn mean(points: &[(f64, f64)]) -> f64 {
    points.iter().map(|p| p.1).sum::<f64>() / points.len().max(1) as f64
}

impl Desk {
    /// Show it. When one was saved: which it was made from and which it is
    /// now, or what went wrong.
    pub fn show(&mut self, ui: &mut Ui, mics: &mut Vec<Arc<Mic>>, held: &mut Vec<Held>) -> Option<Result<(usize, usize), String>> {
        let others = mics.iter().zip(held.iter()).filter(|(m, h)| ***m != *h.saved).count();
        let head = if others > 0 { format!("Microphones ({others} changed)") } else { "Microphones".to_string() };
        self.moving = false;
        egui::CollapsingHeader::new(RichText::new(head).strong()).id_salt("microphones").default_open(self.open).show(ui, |ui| self.inside(ui, mics, held)).body_returned.flatten()
    }

    fn inside(&mut self, ui: &mut Ui, mics: &mut Vec<Arc<Mic>>, held: &mut Vec<Held>) -> Option<Result<(usize, usize), String>> {
        let k = self.mic.min(mics.len() - 1);
        let was = mics[k].clone();
        let mut m = (*was).clone();
        let saved = held[k].saved.clone();
        let mut back = false;
        ui.horizontal_wrapped(|ui| {
            egui::ComboBox::from_id_salt("desk").width(220.0).selected_text(m.name.clone()).show_ui(ui, |ui| {
                for (k, m) in mics.iter().enumerate() {
                    ui.selectable_value(&mut self.mic, k, m.name.clone());
                }
            });
            if ui.add_enabled(!self.undo.is_empty(), egui::Button::new("Undo")).clicked() {
                if let Some((k, old)) = self.undo.pop() {
                    (self.mic, mics[k]) = (k, old);
                }
            }
            if ui.add_enabled(m != *saved, egui::Button::new("Back as it was")).clicked() {
                m = (*saved).clone();
                back = true;
            }
        });
        if self.mic != k || *mics[k] != *was {
            return None;
        }
        if let Some(f) = &m.fitted {
            let heard: Vec<bool> = f.responses.iter().map(|r| !r.is_empty()).collect();
            ui.horizontal_wrapped(|ui| {
                ui.label("What it makes of");
                for (s, name) in ["the exhaust", "burning's noise", "the air inlet", "the turbocharger", "the structure"].into_iter().enumerate().take(SOURCES.len()) {
                    ui.selectable_value(&mut self.source, s, if heard[s] { RichText::new(name) } else { RichText::new(name).weak() });
                }
                ui.checkbox(&mut self.alike, "Change all alike").on_hover_text("What is drawn or moved here goes for the other curves too: for what the microphone does to everything, such as a ringing");
            });
        } else if m.ideal {
            ui.label("A metre from every source at once, in the open: no bodywork, no ground, no recording's colour. Mix it with the sources' levels above.");
        } else {
            ui.horizontal_wrapped(|ui| {
                ui.label("Stands");
                for (at, name) in m.at.iter_mut().zip(["forwards of the rear axle", "to the left", "over the ground"]) {
                    ui.add(egui::DragValue::new(at).speed(0.01).range(-50.0..=50.0).max_decimals(2).suffix(" m"));
                    ui.label(name);
                }
                ui.label("The ground sends back");
                ui.add(egui::DragValue::new(&mut m.ground).speed(0.01).range(0.0..=1.0).max_decimals(2));
            });
        }
        let was_curve = curve(&mut (*saved).clone(), self.source).clone();
        let place = m.fitted.is_none();
        let c = curve(&mut m, self.source);
        if c.is_empty() {
            ui.horizontal(|ui| {
                ui.label(if place { "It hears all frequencies alike." } else { "It does not hear this at all." });
                if ui.button("Give it a curve").clicked() {
                    *c = (0..25).map(|k| (63.0 * 2f64.powf(k as f64 / 3.0), 0.0)).collect();
                }
            });
        } else {
            self.drawing(ui, c, &was_curve);
            ui.horizontal_wrapped(|ui| {
                ui.label("The whole curve");
                let mut by = mean(c) - mean(&was_curve);
                let before = by;
                if ui.add(egui::DragValue::new(&mut by).speed(0.2).range(-60.0..=60.0).max_decimals(1).suffix(" dB")).on_hover_text("Against how it is in its file").changed() {
                    c.iter_mut().for_each(|p| p.1 += by - before);
                }
                if ui.button("Smoother").on_hover_text("Evens out what is narrower than a third of an octave, such as a ringing at one frequency. More with every press").clicked() {
                    *c = smooth(c);
                }
                ui.label(RichText::new("Draw over the curve to change it; a double click adds a point.").weak());
            });
        }
        let (before, now) = (curve(&mut (*was).clone(), self.source).clone(), curve(&mut m, self.source).clone());
        if let Some(f) = m.fitted.as_mut().filter(|_| self.alike && !back && !before.is_empty() && !now.is_empty() && before != now) {
            for (_, c) in f.responses.iter_mut().enumerate().filter(|r| r.0 != self.source) {
                c.iter_mut().for_each(|p| p.1 += level(&now, p.0) - level(&before, p.0));
            }
        }
        if let Some(f) = &mut m.fitted {
            ui.horizontal_wrapped(|ui| {
                ui.label("Spread");
                ui.add(egui::DragValue::new(&mut f.spread).speed(0.1).range(0.0..=20.0).max_decimals(1).suffix(" ms")).on_hover_text("Over how long the sound comes in, by many ways round the car: short is dry and sharp");
                ui.label("How near each cylinder is");
                let text = f.nearer.iter().map(f64::to_string).collect::<Vec<_>>().join(" ");
                let id = ui.make_persistent_id("nearer");
                if self.nearer.0 != k || !ui.memory(|m| m.has_focus(id)) {
                    self.nearer = (k, text);
                }
                let r = ui.add(egui::TextEdit::singleline(&mut self.nearer.1).id(id).desired_width(300.0));
                if r.changed() {
                    if let Ok(v) = self.nearer.1.split_whitespace().map(str::parse::<f64>).collect::<Result<Vec<_>, _>>() {
                        if v.iter().all(|v| v.is_finite()) {
                            f.nearer = v;
                        }
                    }
                }
            });
        }
        // What was done: all of one drag is one change.
        let down = ui.input(|i| i.pointer.any_down());
        if m != *was {
            if !(self.down && down) {
                self.undo.push((k, was));
                if self.undo.len() > 200 {
                    self.undo.remove(0);
                }
            }
            self.down = down;
            self.moving = true;
            mics[k] = Arc::new(m);
        } else if !down {
            self.down = false;
        }
        let mut out = None;
        ui.horizontal_wrapped(|ui| {
            if self.name.0 != k || self.name.1.is_empty() && !ui.memory(|m| m.focused().is_some()) {
                self.name = (k, if held[k].file.is_empty() || saved.fitted.as_ref().is_some_and(|f| f.ways.is_empty()) { format!("{}, changed", saved.name) } else { saved.name.clone() });
            }
            if ui.button("Save as").on_hover_text(format!("A file in {FOLDER}. Under its own name it overwrites its own file; under another it is a new microphone, and this one goes back to what it was")).clicked() {
                out = Some(self.keep(k, mics, held));
            }
            ui.add(egui::TextEdit::singleline(&mut self.name.1).desired_width(260.0));
        });
        out
    }

    /// Write a microphone's file, and have it among the others.
    fn keep(&mut self, k: usize, mics: &mut Vec<Arc<Mic>>, held: &mut Vec<Held>) -> Result<(usize, usize), String> {
        let name = self.name.1.trim().to_string();
        let mut m = (*mics[k]).clone();
        if name.is_empty() || name.contains(['#', '=']) {
            return Err("A microphone needs a name, without # or =.".to_string());
        }
        // (Two of one name could not be told apart.)
        let same = mics.iter().position(|o| o.name == name);
        if same.is_some_and(|s| s != k) {
            return Err(format!("There is a microphone called {name} already."));
        }
        if same == Some(k) && held[k].file.is_empty() {
            return Err("The engine's own places have no files: give it another name.".to_string());
        }
        let file = if same == Some(k) {
            held[k].file.clone()
        } else {
            let file = format!("{FOLDER}/{}.txt", name.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join("_"));
            if std::path::Path::new(&file).exists() {
                return Err(format!("{file} is there already: give it another name."));
            }
            file
        };
        // (A copy has the ways of the one it was made from: it differs by what was changed alone.)
        if let Some(f) = m.fitted.as_mut().filter(|f| f.ways.is_empty() && m.name != name) {
            f.ways = m.name.clone();
        }
        m.name = name;
        std::fs::create_dir_all(FOLDER).and_then(|()| std::fs::write(&file, m.write())).map_err(|e| format!("{file}: {e}"))?;
        // (As its file has it: rounded.)
        let m = Arc::new(Mic::read(&m.write())?);
        if same == Some(k) {
            mics[k] = m.clone();
            held[k].saved = m;
            return Ok((k, k));
        }
        mics[k] = held[k].saved.clone();
        mics.push(m.clone());
        held.push(Held { file, saved: m });
        self.undo.clear();
        self.mic = mics.len() - 1;
        Ok((k, self.mic))
    }

    /// The curve, to be drawn over, and behind it how it is in its file.
    fn drawing(&mut self, ui: &mut Ui, points: &mut Points, was: &[(f64, f64)]) {
        const ENDS: [f64; 2] = [60.0, 18_000.0];
        let (response, painter) = ui.allocate_painter(vec2(ui.available_width(), 230.0), Sense::click_and_drag());
        let whole = response.rect;
        let area = Rect::from_min_max(whole.min + vec2(44.0, 6.0), whole.max - vec2(6.0, 20.0));
        // (The scale stands still while the curve is drawn.)
        let [low, high] = self.drawn.map_or_else(
            || {
                let (lo, hi) = points.iter().chain(was).fold((f64::MAX, f64::MIN), |s, p| (s.0.min(p.1), s.1.max(p.1)));
                [(lo / 10.0).floor() * 10.0 - 10.0, (hi / 10.0).ceil() * 10.0 + 10.0]
            },
            |d| d.0,
        );
        let x = |f: f64| area.left() + ((f / ENDS[0]).ln() / (ENDS[1] / ENDS[0]).ln()) as f32 * area.width();
        let y = |db: f64| area.bottom() - ((db - low) / (high - low)) as f32 * area.height();
        let at = |p: Pos2| (ENDS[0] * (ENDS[1] / ENDS[0]).powf(f64::from((p.x - area.left()) / area.width()).clamp(0.0, 1.0)), low + (high - low) * f64::from((area.bottom() - p.y) / area.height()).clamp(0.0, 1.0));
        let (dim, small) = (ui.visuals().weak_text_color(), FontId::proportional(11.0));
        let grid = Stroke::new(1.0, ui.visuals().faint_bg_color.gamma_multiply(2.5));
        painter.rect_filled(whole, 4.0, ui.visuals().extreme_bg_color);
        let step = if high - low > 70.0 { 20.0 } else { 10.0 };
        let mut db = (low / step).ceil() * step;
        while db <= high {
            painter.line_segment([pos2(area.left(), y(db)), pos2(area.right(), y(db))], grid);
            painter.text(pos2(area.left() - 4.0, y(db)), Align2::RIGHT_CENTER, format!("{db:.0} dB"), small.clone(), dim);
            db += step;
        }
        for f in [100.0, 200.0, 500.0, 1000.0, 2000.0, 5000.0, 10_000.0] {
            painter.line_segment([pos2(x(f), area.top()), pos2(x(f), area.bottom())], grid);
            painter.text(pos2(x(f), area.bottom() + 3.0), Align2::CENTER_TOP, if f < 1000.0 { format!("{f:.0} Hz") } else { format!("{:.0} k", f / 1000.0) }, small.clone(), dim);
        }
        if response.drag_started() {
            if let Some(p) = ui.input(|i| i.pointer.press_origin()).filter(|p| area.expand(8.0).contains(*p)) {
                self.drawn = Some(([low, high], p));
            }
        }
        if let (Some((ends, last)), Some(p)) = (self.drawn, response.interact_pointer_pos()) {
            // (Within four dots of the pointer.)
            draw(points, at(last), at(p), (ENDS[1] / ENDS[0]).powf(f64::from(4.0 / area.width())));
            self.drawn = Some((ends, p));
        }
        if !response.dragged() {
            self.drawn = None;
        }
        if response.double_clicked() {
            if let Some((f, db)) = response.interact_pointer_pos().filter(|p| area.contains(*p)).map(at) {
                let k = points.partition_point(|p| p.0 < f);
                let free = |p: Option<&(f64, f64)>| p.is_none_or(|p| (p.0 / f).ln().abs() > 0.005);
                if free(points.get(k)) && free(k.checked_sub(1).and_then(|k| points.get(k))) {
                    points.insert(k, (f, db));
                }
            }
        }
        let line = |points: &[(f64, f64)]| -> Vec<Pos2> {
            let ends = points.first().map(|p| (ENDS[0], p.1)).into_iter().chain(points.iter().copied()).chain(points.last().map(|p| (ENDS[1], p.1)));
            ends.filter(|p| (ENDS[0]..=ENDS[1]).contains(&p.0)).map(|p| pos2(x(p.0), y(p.1).clamp(area.top(), area.bottom()))).collect()
        };
        if was != points.as_slice() {
            painter.add(egui::Shape::line(line(was), Stroke::new(1.5, THEIRS.gamma_multiply(0.6))));
        }
        painter.add(egui::Shape::line(line(points), Stroke::new(2.0, OURS)));
        for p in points.iter().filter(|p| (ENDS[0]..=ENDS[1]).contains(&p.0)) {
            painter.circle_filled(pos2(x(p.0), y(p.1).clamp(area.top(), area.bottom())), 2.5, OURS);
        }
        if let Some(p) = response.hover_pos().filter(|p| area.contains(*p)) {
            let (f, db) = at(p);
            response.on_hover_text_at_pointer(format!("{f:.0} Hz, {db:.1} dB"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_curve_goes_where_it_is_drawn_and_nowhere_else() {
        let flat: Points = (0..20).map(|k| (100.0 * 1.2f64.powi(k), 0.0)).collect();
        for (from, to) in [((200.0, -10.0), (800.0, -20.0)), ((800.0, -20.0), (200.0, -10.0))] {
            let mut c = flat.clone();
            draw(&mut c, from, to, 1.01);
            assert!(c.iter().all(|p| if (200.0..=800.0).contains(&p.0) { p.1 <= -10.0 && p.1 >= -20.0 } else { p.1 == 0.0 || (190.0..850.0).contains(&p.0) }));
            assert!(c.windows(2).filter(|w| w[0].0 > 200.0 && w[1].0 < 800.0).all(|w| w[1].1 < w[0].1));
        }
    }

    /// The desk with a mouse at it.
    #[test]
    fn a_drag_changes_the_curves_and_one_undo_takes_it_back() {
        let first = Arc::new(Mic::read("name = a\nexhaust = 80:0 400:0 900:0 1000:0 1100:0 3000:0 16000:0\ninlet = 80:5 1000:5 16000:5").expect("a microphone"));
        let (mut mics, mut held) = (vec![first.clone()], vec![Held { file: "a".into(), saved: first.clone() }]);
        let mut desk = Desk { open: true, alike: true, ..Default::default() };
        let ctx = egui::Context::default();
        let mut time = 0.0;
        let mut frame = |events: Vec<egui::Event>, desk: &mut Desk, mics: &mut Vec<Arc<Mic>>| {
            time += 0.1;
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900.0, 700.0))), time: Some(time), events, ..Default::default() };
            let _ = ctx.run_ui(input, |ui| {
                desk.show(ui, mics, &mut held);
            });
        };
        let button = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::default() };
        for _ in 0..4 {
            frame(vec![], &mut desk, &mut mics);
        }
        frame(vec![egui::Event::PointerMoved(pos2(400.0, 120.0))], &mut desk, &mut mics);
        frame(vec![button(pos2(400.0, 120.0), true)], &mut desk, &mut mics);
        for x in [420.0, 460.0, 500.0, 540.0] {
            frame(vec![egui::Event::PointerMoved(pos2(x, 120.0))], &mut desk, &mut mics);
        }
        frame(vec![button(pos2(540.0, 120.0), false)], &mut desk, &mut mics);
        let f = mics[0].fitted.as_ref().expect("fitted");
        assert!(f.responses[0][3].1 > 1.0, "{:?}", f.responses[0]);
        assert!(f.responses[0][0].1 == 0.0 && f.responses[0][6].1 == 0.0);
        assert!((f.responses[2][1].1 - 5.0 - f.responses[0][3].1).abs() < 1e-9, "the inlet's as much");
        assert_eq!(desk.undo.len(), 1);
        assert!(desk.undo[0].1 == first);
    }

    #[test]
    fn smoother_evens_out_a_hole_and_keeps_a_slope() {
        let mut c: Points = (0..60).map(|k| (100.0 * 1.06f64.powi(k), -0.2 * k as f64)).collect();
        let straight = smooth(&c);
        assert!(c[10..50].iter().zip(&straight[10..50]).all(|(a, b)| (a.1 - b.1).abs() < 0.1));
        c[30].1 -= 40.0;
        // (At -46 before; one press leaves some of it.)
        assert!(smooth(&c)[30].1 > -20.0, "{}", smooth(&c)[30].1);
    }
}
