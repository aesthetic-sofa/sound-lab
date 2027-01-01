//! WAV files: 16 bit PCM or 32 bit float in, 16 bit PCM out.

use std::io::{self, Read, Write};

pub struct Wav {
    pub rate: f64,
    pub channels: Vec<Vec<f32>>,
}

impl Wav {
    /// The channels' mean.
    pub fn mono(&self) -> Vec<f32> {
        let n = self.channels.len() as f32;
        (0..self.channels[0].len())
            .map(|k| self.channels.iter().map(|c| c[k]).sum::<f32>() / n)
            .collect()
    }
}

fn bad(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what.to_owned())
}

pub fn read(path: &str) -> io::Result<Wav> {
    let mut b = Vec::new();
    std::fs::File::open(path)?.read_to_end(&mut b)?;
    if b.len() < 12 || &b[0..4] != b"RIFF" || &b[8..12] != b"WAVE" {
        return Err(bad("not a WAV file"));
    }
    let u16_at = |o: usize| u16::from_le_bytes([b[o], b[o + 1]]);
    let u32_at = |o: usize| u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
    let (mut at, mut format) = (12, None);
    while at + 8 <= b.len() {
        let size = u32_at(at + 4) as usize;
        let body = at + 8;
        match &b[at..at + 4] {
            b"fmt " => format = Some((u16_at(body), u16_at(body + 2), u32_at(body + 4), u16_at(body + 14))),
            b"data" => {
                let (kind, channels, rate, bits) = format.ok_or_else(|| bad("data before fmt"))?;
                let end = (body + size).min(b.len());
                let width = bits as usize / 8;
                let frames = (end - body) / (width * channels as usize);
                let mut out = vec![Vec::with_capacity(frames); channels as usize];
                for k in 0..frames {
                    for (c, ch) in out.iter_mut().enumerate() {
                        let o = body + (k * channels as usize + c) * width;
                        ch.push(match (kind, bits) {
                            (1, 16) => i16::from_le_bytes([b[o], b[o + 1]]) as f32 / 32768.0,
                            (3, 32) => f32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]),
                            _ => return Err(bad("neither 16 bit PCM nor 32 bit float")),
                        });
                    }
                }
                return Ok(Wav { rate: rate as f64, channels: out });
            }
            _ => {}
        }
        at = body + size + (size & 1);
    }
    Err(bad("no data"))
}

pub fn write(path: &str, rate: f64, channels: &[&[f32]]) -> io::Result<()> {
    let frames = channels[0].len();
    let bytes = (frames * channels.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + bytes as usize);
    out.extend(b"RIFF");
    out.extend((36 + bytes).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend((channels.len() as u16).to_le_bytes());
    out.extend((rate as u32).to_le_bytes());
    out.extend((rate as u32 * channels.len() as u32 * 2).to_le_bytes());
    out.extend((channels.len() as u16 * 2).to_le_bytes());
    out.extend(16u16.to_le_bytes());
    out.extend(b"data");
    out.extend(bytes.to_le_bytes());
    for k in 0..frames {
        for c in channels {
            let v = (c[k].clamp(-1.0, 1.0) * 32767.0).round() as i16;
            out.extend(v.to_le_bytes());
        }
    }
    std::fs::File::create(path)?.write_all(&out)
}
