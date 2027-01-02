//! A window on the simulated engine: run it, hear it from any place, turn
//! its numbers, set it beside the recordings, and make its sound banks.
//!
//! `engine-lab [engine file]`, from the folder that holds `engines`.

mod app;
mod jobs;
mod live;
mod mics;
mod sound;
mod view;

use eframe::egui;

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // (`--picture <file.bmp> <seconds> [live] [free|sweep|gears|lap] [run] [load] [bank] [mics] [ideal]`: to look at the window with
    // nobody at it. Does those things, and after so long and when what it began is done writes a picture, and ends.)
    let picture = args.iter().position(|a| a == "--picture").and_then(|k| Some((args.get(k + 1)?.clone(), args.get(k + 2)?.parse::<f64>().ok()?, args[k + 3..].to_vec())));
    let file = args.first().filter(|a| !a.starts_with("--")).cloned();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1380.0, 900.0]).with_min_inner_size([980.0, 640.0]),
        ..Default::default()
    };
    eframe::run_native("Engine lab", options, Box::new(move |cc| Ok(Box::new(app::App::new(cc, file, picture)))))
}
