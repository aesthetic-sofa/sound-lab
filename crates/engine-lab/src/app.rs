//! The window.

use crate::jobs::{load, Bank, Clip, Done, Job, Running};
use crate::live::{Controls, Drive, Live};
use crate::mics::{held, Desk, Held};
use crate::sound::{open, silent, soft, Card, Queue};
use crate::view::{harmonics, orders, picture, spectrogram, Reference, OURS, THEIRS};
use eframe::egui::{self, vec2, Color32, RichText, Ui};
use engine_sim::engine::{Want, RATE};
use engine_sim::listen::{Mic, SOURCES};
use engine_sim::measure::Loads;
use engine_sim::record::stretch;
use engine_sim::render::Course;
use engine_sim::spec::{Spec, FIELDS, SECTIONS};
use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// What the engine is made to do.
#[derive(Clone, Copy, PartialEq)]
enum Way {
    Held,
    Free,
    Sweep,
    Gears,
    Lap,
}

const WAYS: [(Way, &str, &str); 5] = [
    (Way::Held, "Hold a speed", "A brake holds the speed; the pedal sets the load"),
    (Way::Free, "Rev freely", "Out of gear: the engine's own torque turns it. Hold the space bar for full pedal"),
    (Way::Sweep, "Sweep", "From idle to the limiter on full pedal and back with the pedal up"),
    (Way::Gears, "Through the gears", "Pulls away and shifts up through six gears"),
    (Way::Lap, "Lap", "Follows a table of time, rpm and throttle, or the engine's own demand if it has that, such as data/session81_lap8.csv"),
];

pub struct App {
    queue: Arc<Queue>,
    card: Result<Card, String>,
    live: Live,
    on: bool,

    /// The engine as its file has it, as it is now, and as it was before
    /// each change.
    files: Vec<String>,
    file: String,
    saved: Spec,
    spec: Spec,
    undo: Vec<Spec>,
    changed: Instant,
    settled: bool,
    save_as: String,
    lists: [String; 5],
    lists_wrong: Option<String>,
    find: String,
    sized: (String, String, String, f64, f64, f64),

    mics: Vec<Arc<Mic>>,
    /// Each one's file, and how it is there.
    held: Vec<Held>,
    desk: Desk,
    /// Since when the live engine has the microphones it has.
    handed: Instant,
    ears: [usize; 2],
    volume: f64,
    gains: [f64; SOURCES.len()],
    /// The loudest microphone's level at full load (Pa), found aside.
    level: Arc<Mutex<Option<f32>>>,
    scale: f32,

    way: Way,
    rpm: f64,
    pedal: f64,
    sweep: f64,
    lap: String,
    part: [f64; 2],
    along: Option<Arc<Course>>,
    /// A lap as this engine is to follow it, being found aside.
    laid: Arc<Mutex<Option<Arc<Course>>>>,

    references: Vec<Reference>,
    reference: usize,
    ours: Option<Vec<f64>>,
    looked: Instant,

    every: usize,
    job: Option<Running>,
    clips: Vec<Clip>,
    shown: usize,
    image: Option<(usize, egui::TextureHandle)>,
    playing: Option<(usize, usize)>,
    recording: (String, [f64; 2]),

    folder: String,
    /// The microphones of a bank's engine layers, and its exhaust's.
    layers: [usize; 2],
    exhaust: usize,
    make_bank: bool,
    bank: Bank,

    said: String,
    picture: Option<(String, f64, Instant)>,
}

/// The lists of `[layout]` as text.
fn lists(spec: &Spec) -> [String; 5] {
    let l = &spec.layout;
    let text = |v: &[f64]| v.iter().map(|x| format!("{x}")).collect::<Vec<_>>().join(" ");
    [text(&l.fires), l.bank.iter().map(usize::to_string).collect::<Vec<_>>().join(" "), text(&l.longer), text(&l.richer), text(&l.nearer)]
}

fn engines() -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir("engines").into_iter().flatten().flatten().map(|e| format!("engines/{}", e.file_name().to_string_lossy())).filter(|n| n.ends_with(".txt")).collect();
    out.sort();
    out
}

fn read(path: &str) -> Result<Spec, String> {
    Spec::read(&std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?).map_err(|e| format!("{path}: {e}"))
}

/// An engine's file's own remarks, kept when it is saved again.
fn remarks(text: &str) -> String {
    let head: Vec<&str> = text.lines().take_while(|l| !l.trim_start().starts_with('[')).filter(|l| l.trim_start().starts_with('#')).collect();
    if head.is_empty() { String::new() } else { head.join("\n") + "\n" }
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, file: Option<String>, picture: Option<(String, f64, Vec<String>)>) -> Self {
        cc.egui_ctx.set_theme(egui::Theme::Dark);
        cc.egui_ctx.all_styles_mut(|s| {
            s.spacing.slider_width = 150.0;
            s.spacing.item_spacing = vec2(8.0, 6.0);
        });
        let files = engines();
        let file = file.or_else(|| files.iter().find(|f| f.contains("2026")).or(files.first()).cloned()).unwrap_or_default();
        let (spec, said) = match read(&file) {
            Ok(s) => (s, String::new()),
            Err(e) => (Spec::sized("New engine", vec![0.0, 180.0, 360.0, 540.0], vec![1; 4], 86.0, 86.0, 7000.0), format!("{e}. Start this program in the folder that holds the engines folder.")),
        };
        let held = held(&spec);
        let mics: Vec<Arc<Mic>> = held.iter().map(|h| h.saved.clone()).collect();
        let queue = Arc::new(Queue::default());
        let controls = Controls {
            on: false,
            spec: Arc::new(spec.clone()),
            mics: [mics[2].clone(), mics[2].clone()],
            drive: Drive::Held,
            rpm: spec.running.idle,
            pedal: 0.0,
            gains: [0.0; SOURCES.len()],
            scale: 0.005,
        };
        let ctx = cc.egui_ctx.clone();
        let live = Live::new(controls, queue.clone(), move || ctx.request_repaint());
        let mut references: Vec<Reference> = Vec::new();
        for (name, file) in [("On board left", "onboard_0"), ("On board right", "onboard_1"), ("Exhaust", "exhaust"), ("Monza on board, left", "monza_0"), ("Monza on board, right", "monza_1")] {
            references.extend(std::fs::read_to_string(format!("data/reference/{file}.csv")).ok().and_then(|t| Reference::read(name, &t)));
        }
        let mut app = Self {
            card: if picture.is_some() { Ok(silent(queue.clone())) } else { open(queue.clone()) },
            queue,
            live,
            on: false,
            files,
            save_as: file.clone(),
            file,
            saved: spec.clone(),
            lists: lists(&spec),
            lists_wrong: None,
            rpm: (0.8 * spec.running.limit).round(),
            sized: ("New engine".into(), "0 180 360 540".into(), "1 1 1 1".into(), 86.0, 86.0, 7000.0),
            folder: "out/simulated".into(),
            spec,
            undo: Vec::new(),
            changed: Instant::now(),
            settled: true,
            find: String::new(),
            mics,
            held,
            desk: Desk::default(),
            handed: Instant::now(),
            ears: [2, 2],
            volume: 0.0,
            gains: [0.0; SOURCES.len()],
            level: Arc::default(),
            scale: 0.005,
            way: Way::Held,
            pedal: 1.0,
            sweep: 10.0,
            lap: "data/session81_lap8.csv".into(),
            part: [0.0, 30.0],
            along: None,
            laid: Arc::default(),
            references,
            reference: 0,
            ours: None,
            looked: Instant::now(),
            every: 4,
            job: None,
            clips: Vec::new(),
            shown: 0,
            image: None,
            playing: None,
            recording: ("source/poles/gbr_antonelli.wav".into(), [0.0, 20.0]),
            layers: [2, 2],
            exhaust: 2,
            make_bank: true,
            bank: Bank { old: "data/bank/mercedes_2026.json".into(), engines: "data/bank_mercedes_low.txt".into(), exhausts: "data/exhaust/bank_exhaust_low.txt".into(), new: "data/bank/simulated.json".into() },
            said,
            picture: picture.as_ref().map(|p| (p.0.clone(), p.1, Instant::now())),
        };
        // (The ears are at the exhaust: where the recordings had it, or behind it.)
        if let Some(k) = app.references.iter().position(|r| r.name == "Exhaust") {
            app.reference = k;
        }
        if let Some(k) = app.mic("Exhaust on board") {
            (app.exhaust, app.ears) = (k, [k, k]);
        }
        if let (Some(l), Some(r)) = (app.mic("On board left"), app.mic("On board right")) {
            app.layers = [l, r];
        }
        app.desk.mic = app.ears[0];
        app.weigh();
        for what in picture.iter().flat_map(|p| &p.2) {
            match what.as_str() {
                "live" => app.on = true,
                "free" => app.way = Way::Free,
                "sweep" => app.way = Way::Sweep,
                "gears" => app.way = Way::Gears,
                "lap" => app.way = Way::Lap,
                "run" => app.make(&cc.egui_ctx),
                "load" => app.bring(),
                "bank" => app.record(&cc.egui_ctx),
                "mics" => app.desk.open = true,
                "ideal" => {
                    if let Some(k) = app.mic("Ideal") {
                        (app.ears, app.desk.mic) = ([k, k], k);
                    }
                }
                _ => {}
            }
            app.lay();
        }
        app.pass();
        app
    }

    fn mic(&self, name: &str) -> Option<usize> {
        self.mics.iter().position(|m| m.name == name)
    }

    /// Find aside how loud the engine is at full load at the two ears.
    fn weigh(&mut self) {
        let level = Arc::new(Mutex::new(None));
        self.level = level.clone();
        let (spec, mics) = (self.spec.clone(), self.ears.map(|k| (*self.mics[k]).clone()));
        std::thread::spawn(move || {
            let (sound, _) = stretch(&spec, &mics, Want { rpm: 0.85 * spec.running.limit, pedal: 1.0, fuel: 1.0 }, 9, 2, 1);
            let most = sound.iter().map(|x| (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()).fold(0.0f32, f32::max);
            if let Ok(mut l) = level.lock() {
                *l = (most.is_finite() && most > 0.0).then_some(most);
            }
        });
    }

    fn course(&self) -> Result<Course, String> {
        let r = &self.spec.running;
        Ok(match self.way {
            Way::Held | Way::Free => Course::steady(self.rpm, self.pedal, 3.0),
            Way::Sweep => Course::sweep(r.idle, 0.97 * r.limit, self.sweep),
            Way::Gears => Course::gears(&self.spec),
            Way::Lap => {
                let c = Course::read(&std::fs::read_to_string(&self.lap).map_err(|e| format!("{}: {e}", self.lap))?).map_err(|e| format!("{}: {e}", self.lap))?;
                let to = self.part[1].min(c.seconds());
                if self.part[0] >= to {
                    return Err(format!("The lap is {:.1} s long.", c.seconds()));
                }
                c.part(self.part[0], to)
            }
        })
    }

    /// Lay the course again after what it is made of has changed.
    fn lay(&mut self) {
        self.along = None;
        // (What is still being found for another course finds nobody.)
        self.laid = Arc::default();
        // (What the engine does of its own may be another: see `pass`.)
        self.settled = false;
        if matches!(self.way, Way::Sweep | Way::Gears | Way::Lap) {
            match self.course() {
                // (What the engine gives at each pedal takes some seconds to find.)
                Ok(c) if c.told => {
                    let (spec, slot) = (self.spec.clone(), self.laid.clone());
                    std::thread::spawn(move || {
                        let found = Arc::new(c.laid(|| Loads::new(&spec)));
                        if let Ok(mut slot) = slot.lock() {
                            *slot = Some(found);
                        }
                    });
                }
                Ok(c) => self.along = Some(Arc::new(c)),
                Err(e) => self.said = e,
            }
        }
    }

    /// Hand the live engine what is set.
    fn pass(&mut self) {
        if let Some(found) = self.laid.lock().ok().and_then(|mut l| l.take()) {
            self.along = Some(found);
        }
        if let Some(level) = self.level.lock().ok().and_then(|mut l| l.take()) {
            self.scale = 0.16 / level;
        }
        let Ok(mut c) = self.live.controls.lock() else { return };
        c.on = self.on;
        c.rpm = self.rpm;
        c.pedal = self.pedal;
        c.gains = self.gains;
        c.scale = self.scale * 10f32.powf(self.volume as f32 / 20.0);
        c.drive = match (self.way, &self.along) {
            (Way::Free, _) => Drive::Free,
            (Way::Sweep | Way::Gears | Way::Lap, Some(a)) => Drive::Along(a.clone()),
            _ => Drive::Held,
        };
        // (While a curve is drawn, ten microphones a second are enough too.)
        if self.handed.elapsed().as_millis() > 100 {
            self.handed = Instant::now();
            c.mics = self.ears.map(|k| self.mics[k.min(self.mics.len() - 1)].clone());
        }
        // (While a slider moves, ten engines a second are enough.)
        if !self.settled && self.changed.elapsed().as_millis() > 100 {
            self.settled = true;
            let mut spec = self.spec.clone();
            if self.way == Way::Free {
                // (Out of gear nothing shifts down when its revs leap: it would race.)
                spec.running.blip = 0.0;
            }
            c.spec = Arc::new(spec);
        }
    }

    /// A number was changed from what `before` was.
    fn change(&mut self, before: Spec) {
        // (A slider's whole way is one change.)
        if self.undo.is_empty() || self.changed.elapsed().as_millis() > 700 {
            self.undo.push(before);
            if self.undo.len() > 200 {
                self.undo.remove(0);
            }
        }
        self.changed = Instant::now();
        self.settled = false;
        self.places();
    }

    /// The microphones stand where the engine's numbers put them.
    fn places(&mut self) {
        for (k, m) in Mic::places(&self.spec).into_iter().enumerate() {
            if self.held[k].saved.at != m.at {
                // (One that was moved by hand stays as far from there.)
                let mut moved = (*self.mics[k]).clone();
                (0..3).for_each(|i| moved.at[i] += m.at[i] - self.held[k].saved.at[i]);
                self.mics[k] = Arc::new(moved);
                self.held[k].saved = Arc::new(m);
            }
        }
    }

    /// Take another engine whole.
    fn take(&mut self, spec: Spec) {
        self.lists = lists(&spec);
        self.lists_wrong = None;
        self.rpm = self.rpm.clamp(spec.running.idle, spec.running.limit);
        self.spec = spec;
        self.settled = false;
        self.changed = Instant::now();
        self.places();
        self.lay();
    }

    fn stop_clip(&mut self) {
        if self.playing.take().is_some() {
            self.queue.clear();
        }
    }

    fn play(&mut self, k: usize) {
        let Some(clip) = self.clips.get(k).cloned() else { return };
        self.on = false;
        self.queue.clear();
        // (As loud as the live engine: by its loudest quarter of a second.)
        let loud = clip.sound.iter().flat_map(|x| x.chunks(12_000)).map(|c| (c.iter().map(|v| v * v).sum::<f32>() / c.len() as f32).sqrt()).fold(1e-9f32, f32::max);
        let gain = 0.16 / loud * 10f32.powf(self.volume as f32 / 20.0);
        let [l, r] = clip.sound.map(|x| x.iter().map(|v| soft(v * gain)).collect::<Vec<f32>>());
        self.queue.put(&l, &r);
        self.playing = Some((k, l.len()));
        self.shown = k;
    }

    fn start(&mut self, job: Job, ctx: &egui::Context) {
        let ctx = ctx.clone();
        self.said.clear();
        self.job = Some(Running::start(job, move || ctx.request_repaint()));
    }

    /// What the engine is made to do, in words.
    fn what(&self) -> String {
        WAYS.iter().find(|w| w.0 == self.way).map_or("", |w| w.1).to_lowercase()
    }

    /// A microphone with the sources as loud as they are set.
    fn levelled(&self, k: usize) -> Arc<Mic> {
        let mut m = (*self.mics[k]).clone();
        m.gains.iter_mut().zip(self.gains).for_each(|(a, b)| *a += b);
        Arc::new(m)
    }

    /// The sources' names, as the microphones have them.
    fn names(&self) -> [&'static str; SOURCES.len()] {
        let fitted = self.ears.map(|k| self.mics[k].fitted.is_some());
        let noise = match fitted {
            [true, true] => "Burning's noise",
            [false, false] => "Jet and swirls",
            _ => "Burning's noise, jet",
        };
        ["Exhaust", noise, "Air inlet", "Turbocharger", "Structure"]
    }

    /// What a run is called: what it does, where it is heard and what is
    /// louder or quieter than it is.
    fn called(&self, what: &str) -> String {
        let [l, r] = self.ears.map(|k| format!("{}{}", self.mics[k].name, if *self.mics[k] == *self.held[k].saved { "" } else { " (changed)" }));
        let mut out = format!("{what}; {}", if l == r { l } else { format!("{l}, {r}") });
        for (name, g) in self.names().iter().zip(self.gains).filter(|g| g.1 != 0.0) {
            out += &if g < -79.0 { format!("; no {}", name.to_lowercase()) } else { format!("; {} {g:+.1} dB", name.to_lowercase()) };
        }
        out
    }

    /// Hear a run again as the microphones and levels are now.
    fn again(&mut self, k: usize, ctx: &egui::Context) {
        let Some(made) = self.clips.get(k).and_then(|c| c.made.clone()) else { return };
        let job = Job::Again { name: self.called(&made.what), made, mics: self.ears.map(|k| self.levelled(k)) };
        self.start(job, ctx);
    }

    /// Make a run in fine steps of it.
    fn make(&mut self, ctx: &egui::Context) {
        let what = self.what();
        match self.course() {
            Ok(c) => {
                let at = if self.way == Way::Held { format!(" {:.0} rpm, {:.0} %", self.rpm, 100.0 * self.pedal) } else { String::new() };
                let what = format!("{}, {what}{at}", self.spec.name);
                let job = Job::Run { name: self.called(&what), what, spec: Arc::new(self.spec.clone()), course: Arc::new(c), mics: self.ears.map(|k| self.levelled(k)), every: self.every };
                self.start(job, ctx);
            }
            Err(e) => self.said = e,
        }
    }

    /// Bring in a part of a recording.
    fn bring(&mut self) {
        match load(self.recording.0.trim(), self.recording.1[0], self.recording.1[1]) {
            Ok(c) => {
                self.clips.push(c);
                self.shown = self.clips.len() - 1;
            }
            Err(e) => self.said = e,
        }
    }

    /// Record the engine, and make its bank.
    fn record(&mut self, ctx: &egui::Context) {
        let same = self.make_bank && self.bank.new.trim() == self.bank.old.trim();
        if same {
            self.said = "The new bank would overwrite the one it starts from: give it another name.".to_string();
        } else {
            let job = Job::Record {
                spec: Arc::new(self.spec.clone()),
                engine: self.layers.map(|k| self.levelled(k)),
                exhaust: self.levelled(self.exhaust),
                every: self.every,
                folder: self.folder.trim().to_string(),
                bank: self.make_bank.then(|| self.bank.clone()),
            };
            self.start(job, ctx);
        }
    }

    fn top(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            let text = if self.on { "Stop" } else { "Run" };
            if ui.add_sized([76.0, 30.0], egui::Button::new(RichText::new(text).size(15.0).strong()).fill(if self.on { Color32::from_rgb(0x8a, 0x3a, 0x32) } else { Color32::from_rgb(0x2a, 0x66, 0x3f) })).clicked() {
                self.stop_clip();
                self.on = !self.on;
                if !self.on {
                    self.queue.clear();
                }
            }
            ui.separator();
            let mut heard = false;
            for (side, name) in ["Left ear", "Right ear"].into_iter().enumerate() {
                ui.label(name);
                egui::ComboBox::from_id_salt(name).width(190.0).selected_text(self.mics[self.ears[side]].name.clone()).show_ui(ui, |ui| {
                    for (k, m) in self.mics.iter().enumerate() {
                        heard |= ui.selectable_value(&mut self.ears[side], k, m.name.clone()).changed();
                    }
                });
            }
            if ui.button("Same in both").on_hover_text("The left ear's microphone in the right ear too").clicked() {
                heard |= self.ears[0] != self.ears[1];
                self.ears[1] = self.ears[0];
            }
            if heard {
                self.weigh();
            }
            ui.separator();
            ui.label("Volume");
            ui.add(egui::Slider::new(&mut self.volume, -40.0..=12.0).suffix(" dB").max_decimals(0));
            if let Err(e) = &self.card {
                ui.colored_label(THEIRS, format!("No sound: {e}"));
            }
        });
    }

    fn left(&mut self, ui: &mut Ui) {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let mut picked = None;
            egui::ComboBox::from_id_salt("engine").width(ui.available_width() - 8.0).selected_text(RichText::new(&self.spec.name).strong()).show_ui(ui, |ui| {
                for f in &self.files {
                    if ui.selectable_label(*f == self.file, f.trim_start_matches("engines/")).clicked() {
                        picked = Some(f.clone());
                    }
                }
            });
            if let Some(f) = picked {
                match read(&f) {
                    Ok(s) => {
                        self.undo.clear();
                        self.saved = s.clone();
                        (self.file, self.save_as) = (f.clone(), f);
                        self.take(s);
                        self.weigh();
                    }
                    Err(e) => self.said = e,
                }
            }
        });
        ui.horizontal(|ui| {
            if ui.add_enabled(!self.undo.is_empty(), egui::Button::new("Undo")).clicked() {
                if let Some(s) = self.undo.pop() {
                    self.take(s);
                }
            }
            if ui.add_enabled(self.spec != self.saved, egui::Button::new("Back to the file")).clicked() {
                self.undo.push(self.spec.clone());
                self.take(self.saved.clone());
            }
        });
        ui.horizontal(|ui| {
            if ui.button("Save as").clicked() {
                let old = std::fs::read_to_string(&self.file).unwrap_or_default();
                let text = self.spec.write();
                let (name, rest) = text.split_once('\n').unwrap_or((&text, ""));
                match std::fs::write(&self.save_as, format!("{name}\n{}{rest}", remarks(&old))) {
                    Ok(()) => {
                        self.said = format!("Saved: {}.", self.save_as);
                        self.saved = self.spec.clone();
                        self.file = self.save_as.clone();
                        self.files = engines();
                    }
                    Err(e) => self.said = format!("{}: {e}", self.save_as),
                }
            }
            ui.add(egui::TextEdit::singleline(&mut self.save_as).desired_width(f32::INFINITY));
        });
        ui.add(egui::TextEdit::singleline(&mut self.find).hint_text("Find a number").desired_width(f32::INFINITY));
        ui.separator();
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            let find = self.find.trim().to_lowercase();
            if find.is_empty() {
                self.layout(ui);
            }
            for (section, title) in SECTIONS {
                let fields: Vec<_> = FIELDS.iter().filter(|f| f.section == *section && (find.is_empty() || format!("{title} {} {}", f.name, f.help).to_lowercase().contains(&find))).collect();
                if fields.is_empty() {
                    continue;
                }
                let others = fields.iter().filter(|f| (f.get)(&self.spec) != (f.get)(&self.saved)).count();
                let head = if others > 0 { format!("{title} ({others} changed)") } else { title.to_string() };
                egui::CollapsingHeader::new(head).id_salt(section).default_open(matches!(*section, "exhaust" | "tailpipe")).open((!find.is_empty()).then_some(true)).show(ui, |ui| {
                    for f in fields {
                        let (mut v, file) = ((f.get)(&self.spec), (f.get)(&self.saved));
                        ui.horizontal(|ui| {
                            let name = f.name.replace('_', " ");
                            let label = if v != file { RichText::new(name).color(OURS).strong() } else { RichText::new(name) };
                            ui.add_sized([86.0, 18.0], egui::Label::new(label).truncate()).on_hover_text(f.help);
                            let wide = f.low > 0.0 && f.high / f.low > 60.0;
                            let unit = if f.unit.is_empty() { String::new() } else { format!(" {}", f.unit) };
                            let r = ui.add(egui::Slider::new(&mut v, f.low..=f.high).logarithmic(wide).suffix(unit).smart_aim(true)).on_hover_text(f.help);
                            if r.changed() {
                                let before = self.spec.clone();
                                (f.set)(&mut self.spec, v);
                                self.change(before);
                            }
                            if (f.get)(&self.spec) != file && ui.small_button("x").on_hover_text("Back to the file's").clicked() {
                                let before = self.spec.clone();
                                (f.set)(&mut self.spec, file);
                                self.change(before);
                            }
                        });
                    }
                });
            }
        });
    }

    fn layout(&mut self, ui: &mut Ui) {
        egui::CollapsingHeader::new("Cylinders and banks").id_salt("layout").show(ui, |ui| {
            let help = [
                ("fires at", "Crank angle each cylinder fires at, 0 to 720 degrees"),
                ("bank", "The number of each cylinder's exhaust collector, from 1"),
                ("longer", "Each primary's length over the common one, mm: a difference between the banks changes the character most"),
                ("richer", "Each cylinder's heat over the others', %"),
                ("nearer", "Each cylinder's share of the structure's sound"),
            ];
            let mut edited = false;
            for (k, (name, help)) in help.into_iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.add_sized([86.0, 18.0], egui::Label::new(name)).on_hover_text(help);
                    edited |= ui.add(egui::TextEdit::singleline(&mut self.lists[k]).desired_width(f32::INFINITY)).on_hover_text(help).lost_focus();
                });
            }
            if edited && self.lists != lists(&self.spec) {
                match self.listed() {
                    Ok(s) => {
                        let before = self.spec.clone();
                        self.lists_wrong = None;
                        self.change(before);
                        self.take(s);
                    }
                    Err(e) => self.lists_wrong = Some(e),
                }
            }
            if let Some(e) = &self.lists_wrong {
                ui.colored_label(THEIRS, e);
            }
        });
        egui::CollapsingHeader::new("New engine from a few numbers").id_salt("sized").show(ui, |ui| {
            ui.label("The rest is set by the usual proportions of racing and road engines.");
            let s = &mut self.sized;
            for (name, text) in [("name", &mut s.0), ("fires at", &mut s.1), ("bank", &mut s.2)] {
                ui.horizontal(|ui| {
                    ui.add_sized([86.0, 18.0], egui::Label::new(name));
                    ui.add(egui::TextEdit::singleline(text).desired_width(f32::INFINITY));
                });
            }
            for (name, v, range, unit) in [("bore", &mut s.3, 50.0..=130.0, " mm"), ("stroke", &mut s.4, 30.0..=120.0, " mm"), ("limit", &mut s.5, 3000.0..=22_000.0, " rpm")] {
                ui.horizontal(|ui| {
                    ui.add_sized([86.0, 18.0], egui::Label::new(name));
                    ui.add(egui::Slider::new(v, range).suffix(unit));
                });
            }
            if ui.button("Make it").clicked() {
                let s = &self.sized;
                let text = format!("name = {}\n[layout]\nfires = {}\nbank = {}\n[block]\nbore = {}\nstroke = {}\n[running]\nlimit = {}\n", s.0, s.1, s.2, s.3, s.4, s.5);
                match Spec::read(&text) {
                    Ok(new) => {
                        self.undo.push(self.spec.clone());
                        self.saved = new.clone();
                        self.file = String::new();
                        self.save_as = format!("engines/{}.txt", s.0.to_lowercase().replace(' ', "-"));
                        self.take(new);
                        self.weigh();
                    }
                    Err(e) => self.said = e,
                }
            }
        });
    }

    /// The engine with its lists as they are typed.
    fn listed(&self) -> Result<Spec, String> {
        let mut s = self.spec.clone();
        let numbers = |k: usize| -> Result<Vec<f64>, String> { self.lists[k].split_whitespace().map(|v| v.parse::<f64>().map_err(|_| format!("Not a number: {v}"))).collect() };
        s.layout.fires = numbers(0)?;
        s.layout.bank = numbers(1)?.iter().map(|v| *v as usize).collect();
        (s.layout.longer, s.layout.richer, s.layout.nearer) = (numbers(2)?, numbers(3)?, numbers(4)?);
        // (The reader of files knows what fits together.)
        Spec::read(&s.write())
    }

    fn running(&mut self, ui: &mut Ui) {
        let limit = self.spec.running.limit;
        ui.horizontal_wrapped(|ui| {
            let mut other = false;
            for (way, name, help) in WAYS {
                other |= ui.selectable_value(&mut self.way, way, name).on_hover_text(help).changed();
            }
            if other {
                self.lay();
                self.settled = false;
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().slider_width = 300.0;
            match self.way {
                Way::Held => {
                    ui.label("Speed");
                    ui.add(egui::Slider::new(&mut self.rpm, 0.8 * self.spec.running.idle..=limit).suffix(" rpm").max_decimals(0));
                    ui.label("Pedal");
                    let mut p = 100.0 * self.pedal;
                    ui.add(egui::Slider::new(&mut p, 0.0..=100.0).suffix(" %").max_decimals(0));
                    self.pedal = 0.01 * p;
                }
                Way::Free => {
                    ui.label("Pedal");
                    let mut p = 100.0 * self.pedal;
                    ui.add(egui::Slider::new(&mut p, 0.0..=100.0).suffix(" %").max_decimals(0));
                    self.pedal = 0.01 * p;
                    ui.label("or hold the space bar");
                }
                Way::Sweep => {
                    ui.label("Takes");
                    if ui.add(egui::Slider::new(&mut self.sweep, 3.0..=40.0).suffix(" s").max_decimals(0)).changed() {
                        self.lay();
                    }
                }
                Way::Gears => {
                    ui.label(format!("{:.0} s, shifting at {:.0} rpm", self.along.as_ref().map_or(0.0, |a| a.seconds()), 0.9 * limit));
                }
                Way::Lap => {
                    let mut other = ui.add(egui::TextEdit::singleline(&mut self.lap).desired_width(240.0)).lost_focus();
                    ui.label("from");
                    other |= ui.add(egui::DragValue::new(&mut self.part[0]).range(0.0..=600.0).suffix(" s")).changed();
                    ui.label("to");
                    other |= ui.add(egui::DragValue::new(&mut self.part[1]).range(0.0..=600.0).suffix(" s")).changed();
                    if other {
                        self.lay();
                    }
                }
            }
        });
    }

    fn gauges(&mut self, ui: &mut Ui) {
        let (g, rpm, pedal, cost, said) = {
            let Ok(mut s) = self.live.seen.lock() else { return };
            (s.gauges, s.rpm, s.pedal, s.cost, s.said.take())
        };
        if let Some(s) = said {
            self.said = s;
        }
        let turbo = self.spec.turbocharged();
        let mut all = vec![
            ("Speed", format!("{rpm:.0} rpm")),
            ("Pedal", format!("{:.0} %", 100.0 * pedal)),
            ("Power", format!("{:.0} kW", g.power)),
            ("Torque", format!("{:.0} Nm", g.torque)),
            ("Air to fuel", format!("lambda {:.2}", g.lambda)),
            ("Fuel", format!("{:.0} kg/h", g.fuel)),
            ("Cylinder peak", format!("{:.0} bar", g.peak)),
            ("Exhaust gas", format!("{:.0} K", g.before)),
        ];
        if turbo {
            all.extend([("Boost", format!("{:.2} bar", g.boost)), ("Before turbine", format!("{:.2} bar", g.back)), ("Turbocharger", format!("{:.0} 000 rpm", g.shaft)), ("Wastegate", format!("{:.0} %", 100.0 * g.gate))]);
        }
        let columns = all.len().div_ceil(2);
        egui::Grid::new("gauges").num_columns(columns).min_col_width(ui.available_width() / columns as f32 - 10.0).spacing([8.0, 8.0]).show(ui, |ui| {
            for (k, (name, value)) in all.iter().enumerate() {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.label(RichText::new(*name).size(11.0).weak());
                    ui.label(RichText::new(if self.on { value.as_str() } else { "-" }).size(17.0));
                });
                if (k + 1) % columns == 0 {
                    ui.end_row();
                }
            }
        });
        if self.on && cost > 0.9 {
            ui.colored_label(THEIRS, format!("This computer needs {cost:.1} s for a second of sound: it will break up. Close what else is running, or make a run below instead."));
        }
    }

    fn sources(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.label("Sources").on_hover_text("How loud each is, live, in runs made from now on and in banks. A run already made: Hear again, beside it");
            ui.spacing_mut().slider_width = 70.0;
            for (k, name) in self.names().into_iter().enumerate() {
                let mut on = self.gains[k] > -79.0;
                if ui.checkbox(&mut on, name).changed() {
                    self.gains[k] = if on { 0.0 } else { -80.0 };
                }
                if on {
                    ui.add(egui::DragValue::new(&mut self.gains[k]).range(-30.0..=30.0).speed(0.2).suffix(" dB").max_decimals(1));
                }
            }
        });
    }

    fn microphones(&mut self, ui: &mut Ui) {
        let Some(saved) = self.desk.show(ui, &mut self.mics, &mut self.held) else { return };
        match saved {
            Ok((was, now)) => {
                // (A copy takes the place of the one it was made from, wherever that one was listened with.)
                for k in self.ears.iter_mut().chain(&mut self.layers).chain([&mut self.exhaust]).filter(|k| **k == was) {
                    *k = now;
                }
                self.said = format!("Saved: {}.", self.held[now].file);
            }
            Err(e) => self.said = e,
        }
    }

    fn compare(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Harmonics by engine order").strong());
            ui.colored_label(OURS, "simulated, left ear");
            if !self.references.is_empty() {
                ui.colored_label(THEIRS, "recorded:");
                egui::ComboBox::from_id_salt("reference").selected_text(self.references[self.reference].name.clone()).show_ui(ui, |ui| {
                    for (k, r) in self.references.iter().enumerate() {
                        ui.selectable_value(&mut self.reference, k, r.name.clone());
                    }
                });
            }
        });
        if self.on && self.looked.elapsed().as_millis() > 400 {
            self.looked = Instant::now();
            let kept = self.live.seen.lock().ok().map(|s| (s.sound.clone(), s.marks.clone()));
            self.ours = kept.and_then(|(x, m)| harmonics(&x, &m));
        }
        let (rpm, pedal) = self.live.seen.lock().map_or((self.rpm, self.pedal), |s| if self.on { (s.rpm, s.pedal) } else { (self.rpm, self.pedal) });
        let theirs = self.references.get(self.reference).and_then(|r| r.at(rpm, pedal));
        let apart = orders(ui, self.ours.as_deref(), theirs.as_deref(), rpm, 190.0);
        let text = match (apart, theirs.is_some(), self.references.is_empty()) {
            (_, _, true) => "No recordings' harmonics in data/reference to set beside it.".to_string(),
            (Some(a), ..) => format!("{a:.1} dB apart over the recording's strong harmonics"),
            (None, true, _) => "Run the engine at this speed to compare.".to_string(),
            (None, false, _) => "The recordings have nothing at this speed and pedal.".to_string(),
        };
        ui.label(RichText::new(text).weak());
    }

    fn runs(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let busy = self.job.is_some();
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Runs in fine steps").strong());
            ui.label("Quality");
            for (every, name, help) in [(2, "Draft", "The notes are right to about 1 kHz; some seconds"), (4, "Good", "The notes are right to about 3 kHz"), (8, "Full", "As the banks are made; the slowest")] {
                ui.selectable_value(&mut self.every, every, name).on_hover_text(help);
            }
            let what = self.what();
            if ui.add_enabled(!busy, egui::Button::new(format!("Make a run: {what}"))).clicked() {
                self.make(&ctx);
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("Or bring in a recording");
            ui.add(egui::TextEdit::singleline(&mut self.recording.0).desired_width(260.0));
            ui.label("from");
            ui.add(egui::DragValue::new(&mut self.recording.1[0]).range(0.0..=7200.0).suffix(" s"));
            ui.label("to");
            ui.add(egui::DragValue::new(&mut self.recording.1[1]).range(0.0..=7200.0).suffix(" s"));
            if ui.button("Bring in").clicked() {
                self.bring();
            }
        });
        let now = self.playing.map(|(k, n)| (k, (n - self.queue.len().min(n)) as f64 / RATE));
        if self.playing.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(40));
            if self.queue.len() == 0 {
                self.playing = None;
            }
        }
        let (mut gone, mut again) = (None, None);
        for k in 0..self.clips.len() {
            ui.horizontal(|ui| {
                let plays = self.playing.is_some_and(|p| p.0 == k);
                if ui.add_sized([46.0, 18.0], egui::Button::new(if plays { "Stop" } else { "Play" })).clicked() {
                    let was = plays;
                    self.stop_clip();
                    if !was {
                        self.play(k);
                    }
                }
                let text = format!("{} ({:.1} s)", self.clips[k].name, self.clips[k].seconds());
                if ui.selectable_label(self.shown == k, text).clicked() {
                    self.shown = k;
                }
                if ui.small_button("Save").on_hover_text("As a sound file in the out folder").clicked() {
                    let clip = &self.clips[k];
                    let name: String = clip.name.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
                    let path = format!("out/{name}.wav");
                    let most = clip.sound.iter().flat_map(|x| x.iter()).fold(1e-9f32, |m, v| m.max(v.abs()));
                    let channels = [clip.sound[0].to_vec(), clip.sound[1].to_vec()];
                    self.said = match std::fs::create_dir_all("out").and_then(|()| engine_sim::wav::write(&path, &channels, most / 0.95)) {
                        Ok(()) => format!("Saved: {path}."),
                        Err(e) => format!("{path}: {e}"),
                    };
                }
                if self.clips[k].made.is_some() && ui.add_enabled(!busy, egui::Button::new("Hear again").small()).on_hover_text("The same run as the microphones and the sources' levels are now, as a new one beside it: some seconds. The engine's numbers stay those it was made with").clicked() {
                    again = Some(k);
                }
                if ui.small_button("Remove").clicked() {
                    gone = Some(k);
                }
            });
        }
        if let Some(k) = again {
            self.again(k, &ctx);
        }
        if let Some(k) = gone {
            self.stop_clip();
            self.clips.remove(k);
            self.image = None;
            self.shown = self.shown.min(self.clips.len().saturating_sub(1));
        }
        if let Some(clip) = self.clips.get(self.shown) {
            if self.image.as_ref().is_none_or(|i| i.0 != self.shown) {
                self.image = picture(&clip.sound[0], RATE).map(|p| (self.shown, ctx.load_texture("clip", p, egui::TextureOptions::LINEAR)));
            }
            if let Some((_, t)) = &self.image {
                spectrogram(ui, t, clip.seconds(), now.filter(|n| n.0 == self.shown).map(|n| n.1), 210.0);
            }
        }
    }

    fn banks(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        egui::CollapsingHeader::new(RichText::new("Record the engine and make its bank").strong()).id_salt("bank").show(ui, |ui| {
            ui.label("Records every speed from under idle to the limiter, with the pedal up, half down and down, as if on a silent test bed, from the microphones below. With a bank to start from, a new one is written that has these in place of its engine and exhaust; its wind, kerbs, plank and gearbox stay.");
            egui::Grid::new("bank").num_columns(2).show(ui, |ui| {
                for (side, name) in ["Engine, left", "Engine, right"].into_iter().enumerate() {
                    ui.label(name);
                    egui::ComboBox::from_id_salt(name).width(260.0).selected_text(self.mics[self.layers[side]].name.clone()).show_ui(ui, |ui| {
                        for (k, m) in self.mics.iter().enumerate() {
                            ui.selectable_value(&mut self.layers[side], k, m.name.clone());
                        }
                    });
                    ui.end_row();
                }
                ui.label("Exhaust");
                egui::ComboBox::from_id_salt("exhaust").width(260.0).selected_text(self.mics[self.exhaust].name.clone()).show_ui(ui, |ui| {
                    for (k, m) in self.mics.iter().enumerate() {
                        ui.selectable_value(&mut self.exhaust, k, m.name.clone());
                    }
                });
                ui.end_row();
                ui.label("Recordings go to");
                ui.add(egui::TextEdit::singleline(&mut self.folder).desired_width(360.0));
                ui.end_row();
                ui.label("");
                ui.checkbox(&mut self.make_bank, "Make the bank too");
                ui.end_row();
                if self.make_bank {
                    for (name, text) in [("Bank to start from", &mut self.bank.old), ("its engine's list", &mut self.bank.engines), ("its exhaust's list", &mut self.bank.exhausts), ("New bank", &mut self.bank.new)] {
                        ui.label(name);
                        ui.add(egui::TextEdit::singleline(text).desired_width(360.0));
                        ui.end_row();
                    }
                }
            });
            if self.gains.iter().any(|g| *g != 0.0) {
                ui.colored_label(THEIRS, "The sources' levels set above go into the bank too.");
            }
            if ui.add_enabled(self.job.is_none(), egui::Button::new("Record")).on_hover_text("In the quality chosen above; Full takes some minutes").clicked() {
                self.record(&ctx);
            }
        });
    }

    fn bottom(&mut self, ui: &mut Ui) {
        let mut ended = false;
        if let Some(job) = &self.job {
            if let Some(done) = job.done() {
                ended = true;
                match done {
                    Ok(Done::Clip(c)) => {
                        self.said = format!("Done in {:.0} s.", job.began.elapsed().as_secs_f64());
                        self.clips.push(c);
                        self.shown = self.clips.len() - 1;
                    }
                    Ok(Done::Said(s)) | Err(s) => self.said = s,
                }
            } else {
                let (done, of) = (job.progress.done.load(Ordering::Relaxed), job.progress.of.load(Ordering::Relaxed).max(1));
                let share = done as f32 / of as f32;
                ui.horizontal(|ui| {
                    ui.label(&job.what);
                    let text = if done >= of { "finishing".to_string() } else { format!("{done} of {of}") };
                    ui.add(egui::ProgressBar::new(share).desired_width(260.0).text(text));
                    ui.label(format!("{:.0} s", job.began.elapsed().as_secs_f64()));
                    if ui.button("Stop").clicked() {
                        job.progress.stop.store(true, Ordering::Relaxed);
                    }
                });
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
            }
        }
        if ended {
            self.job = None;
        }
        if !self.said.is_empty() {
            ui.label(&self.said);
        } else if self.job.is_none() {
            let card = self.card.as_ref().map_or("no sound output".to_string(), |c| c.name.clone());
            ui.label(RichText::new(format!("{}; {card}", if self.file.is_empty() { "not saved yet" } else { &self.file })).weak());
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let held = self.pedal;
        if self.way == Way::Free && !ctx.egui_wants_keyboard_input() && ui.input(|i| i.key_down(egui::Key::Space)) {
            self.pedal = 1.0;
        }
        self.pass();
        self.pedal = held;
        if !self.settled || self.desk.moving {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
        egui::Panel::top("top").show(ui, |ui| {
            ui.add_space(4.0);
            self.top(ui);
            ui.add_space(4.0);
        });
        egui::Panel::bottom("bottom").show(ui, |ui| {
            ui.add_space(2.0);
            self.bottom(ui);
            ui.add_space(2.0);
        });
        egui::Panel::left("left").default_size(390.0).size_range(330.0..=560.0).resizable(true).show(ui, |ui| self.left(ui));
        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                self.running(ui);
                ui.separator();
                self.gauges(ui);
                ui.separator();
                self.sources(ui);
                self.microphones(ui);
                ui.add_space(4.0);
                self.compare(ui);
                ui.separator();
                self.runs(ui);
                ui.separator();
                self.banks(ui);
            });
        });
        if let Some((path, after, began)) = &self.picture {
            ctx.request_repaint();
            if began.elapsed().as_secs_f64() > *after && self.job.is_none() {
                let (path, end) = (path.clone(), ctx.clone());
                self.picture = None;
                let shot = egui::ScreenshotCallback::new(move |image| {
                    if let Err(e) = bitmap(&path, &image) {
                        eprintln!("{path}: {e}");
                    }
                    end.send_viewport_cmd(egui::ViewportCommand::Close);
                });
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(shot));
                ctx.request_repaint();
            }
        }
    }
}

/// Write a picture as a bitmap file.
fn bitmap(path: &str, image: &egui::ColorImage) -> std::io::Result<()> {
    let [w, h] = image.resolution();
    let row = (3 * w).div_ceil(4) * 4;
    let mut out = Vec::with_capacity(54 + row * h);
    out.extend(b"BM");
    out.extend(((54 + row * h) as u32).to_le_bytes());
    out.extend([0u8; 4]);
    out.extend(54u32.to_le_bytes());
    out.extend(40u32.to_le_bytes());
    out.extend((w as i32).to_le_bytes());
    out.extend((h as i32).to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(24u16.to_le_bytes());
    out.extend([0u8; 24]);
    for y in (0..h).rev() {
        for p in &image.pixels()[y * w..(y + 1) * w] {
            out.extend([p.b(), p.g(), p.r()]);
        }
        out.extend(std::iter::repeat_n(0u8, row - 3 * w));
    }
    if let Some(folder) = Path::new(path).parent() {
        std::fs::create_dir_all(folder)?;
    }
    std::fs::write(path, out)
}
