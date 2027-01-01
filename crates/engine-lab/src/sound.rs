//! The sound card: a queue that the live engine or a clip fills and the
//! card empties.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// Sound on its way out: left and right, 48 000 a second.
#[derive(Default)]
pub struct Queue {
    frames: Mutex<VecDeque<[f32; 2]>>,
    /// Frames the card asked for and did not get, while something played.
    pub missed: AtomicU64,
}

impl Queue {
    pub fn len(&self) -> usize {
        self.frames.lock().map_or(0, |q| q.len())
    }

    pub fn put(&self, left: &[f32], right: &[f32]) {
        if let Ok(mut q) = self.frames.lock() {
            q.extend(left.iter().zip(right).map(|(l, r)| [*l, *r]));
        }
    }

    pub fn clear(&self) {
        if let Ok(mut q) = self.frames.lock() {
            q.clear();
        }
    }
}

/// Above nine tenths of full scale the sound is bent, not cut.
pub fn soft(v: f32) -> f32 {
    let a = v.abs();
    if a <= 0.9 { v } else { v.signum() * (0.9 + 0.1 * ((a - 0.9) / 0.1).tanh()) }
}

/// The open card; silent when dropped.
pub struct Card {
    _stream: Option<cpal::Stream>,
    pub name: String,
}

/// Open the computer's usual output and let it empty the queue.
pub fn open(queue: Arc<Queue>) -> Result<Card, String> {
    let device = cpal::default_host().default_output_device().ok_or("no sound output")?;
    let name = device.description().map_or("sound output".to_string(), |d| d.to_string());
    let config = device.default_output_config().map_err(|e| e.to_string())?;
    let (format, mut config) = (config.sample_format(), config.config());
    config.buffer_size = cpal::BufferSize::Default;
    let (channels, step) = (config.channels as usize, 48_000.0 / config.sample_rate as f64);
    // (Where the card's rate is another: the frames about the instant asked for, joined by a cubic.)
    let mut about = [[0.0f32; 2]; 4];
    let mut at = 1.0f64;
    let mut playing = false;
    let mut next = move |out: &mut [f32]| {
        let Ok(mut q) = queue.frames.lock() else { return };
        for frame in out.chunks_mut(channels) {
            while at >= 1.0 {
                at -= 1.0;
                about.rotate_left(1);
                about[3] = match q.pop_front() {
                    Some(f) => {
                        playing = true;
                        f
                    }
                    None => {
                        if playing {
                            queue.missed.fetch_add(1, Ordering::Relaxed);
                        }
                        // (Out of sound: fades rather than stops.)
                        let last = about[2];
                        playing = last[0].abs() + last[1].abs() > 1e-4;
                        [last[0] * 0.995, last[1] * 0.995]
                    }
                };
            }
            let t = at as f32;
            let value = |c: usize| {
                let [a, b, d, e] = [about[0][c], about[1][c], about[2][c], about[3][c]];
                b + 0.5 * t * (d - a + t * (2.0 * a - 5.0 * b + 4.0 * d - e + t * (3.0 * (b - d) + e - a)))
            };
            for (c, v) in frame.iter_mut().enumerate() {
                *v = if channels == 1 { 0.5 * (value(0) + value(1)) } else if c < 2 { value(c) } else { 0.0 };
            }
            at += step;
        }
    };
    let failed = |e: cpal::Error| eprintln!("sound output: {e}");
    let stream = match format {
        cpal::SampleFormat::F32 => device.build_output_stream(config, move |out: &mut [f32], _: &_| next(out), failed, None),
        cpal::SampleFormat::I16 => {
            let mut plain = Vec::new();
            device.build_output_stream(
                config,
                move |out: &mut [i16], _: &_| {
                    plain.resize(out.len(), 0.0);
                    next(&mut plain);
                    out.iter_mut().zip(&plain).for_each(|(o, v)| *o = (v.clamp(-1.0, 1.0) * 32_767.0) as i16);
                },
                failed,
                None,
            )
        }
        other => return Err(format!("{name}: samples of a kind not written here ({other})")),
    }
    .map_err(|e| e.to_string())?;
    stream.play().map_err(|e| e.to_string())?;
    Ok(Card { _stream: Some(stream), name })
}

/// No card: the queue is emptied as fast as one would, unheard.
pub fn silent(queue: Arc<Queue>) -> Card {
    std::thread::spawn(move || {
        let (began, mut gone) = (std::time::Instant::now(), 0usize);
        loop {
            std::thread::sleep(std::time::Duration::from_millis(5));
            let due = (began.elapsed().as_secs_f64() * 48_000.0) as usize;
            if let Ok(mut q) = queue.frames.lock() {
                let n = (due - gone).min(q.len());
                q.drain(..n);
            }
            gone = due;
        }
    });
    Card { _stream: None, name: "silent".to_string() }
}
