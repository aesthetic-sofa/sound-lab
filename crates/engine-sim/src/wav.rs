//! Sound files: sixteen bits, as many channels as there are lists.

/// Write each list of samples as a channel, `loud` being full scale.
pub fn write(path: &str, channels: &[Vec<f32>], loud: f32) -> std::io::Result<()> {
    let n = channels.iter().map(Vec::len).min().unwrap_or(0);
    let (many, rate) = (channels.len() as u32, crate::engine::RATE as u32);
    let size = n as u32 * many * 2;
    let mut out = Vec::with_capacity(44 + size as usize);
    out.extend(b"RIFF");
    out.extend((36 + size).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend((many as u16).to_le_bytes());
    out.extend(rate.to_le_bytes());
    out.extend((rate * many * 2).to_le_bytes());
    out.extend((many as u16 * 2).to_le_bytes());
    out.extend(16u16.to_le_bytes());
    out.extend(b"data");
    out.extend(size.to_le_bytes());
    for k in 0..n {
        for c in channels {
            out.extend(((c[k] / loud * 32_767.0).round().clamp(-32_768.0, 32_767.0) as i16).to_le_bytes());
        }
    }
    std::fs::write(path, out)
}

/// Read a sound file (whole numbers of 16, 24 or 32 bits, or 32-bit
/// floats): its channels, full scale being 1, and its rate; only from one
/// time to another (s).
pub fn read(path: &str, from: f64, to: f64) -> std::io::Result<(Vec<Vec<f32>>, f64)> {
    use std::io::{Read, Seek, SeekFrom};
    let wrong = |what: &str| std::io::Error::other(format!("{path}: {what}"));
    let mut file = std::io::BufReader::new(std::fs::File::open(path)?);
    let mut head = [0u8; 12];
    file.read_exact(&mut head)?;
    if &head[..4] != b"RIFF" || &head[8..] != b"WAVE" {
        return Err(wrong("not a wave file"));
    }
    let mut kind: Option<(u16, usize, f64, u16)> = None;
    loop {
        let mut chunk = [0u8; 8];
        file.read_exact(&mut chunk).map_err(|_| wrong("no sound in it"))?;
        let size = u32::from_le_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]) as u64;
        if &chunk[..4] == b"fmt " {
            let mut f = vec![0u8; size as usize];
            file.read_exact(&mut f)?;
            if f.len() < 16 {
                return Err(wrong("its format is cut short"));
            }
            let two = |k: usize| u16::from_le_bytes([f[k], f[k + 1]]);
            // (The long form keeps the format's number further on.)
            let format = if two(0) == 0xFFFE && f.len() >= 26 { two(24) } else { two(0) };
            kind = Some((format, two(2) as usize, u32::from_le_bytes([f[4], f[5], f[6], f[7]]) as f64, two(14)));
            file.seek(SeekFrom::Current((size % 2) as i64))?;
        } else if &chunk[..4] == b"data" {
            let (format, many, rate, bits) = kind.ok_or_else(|| wrong("its sound comes before its format"))?;
            let bytes = bits as usize / 8;
            if many == 0 || rate <= 0.0 || !matches!((format, bits), (1, 16 | 24 | 32) | (3, 32)) {
                return Err(wrong("a format not read here"));
            }
            let frame = (many * bytes) as u64;
            let first = ((from.max(0.0) * rate) as u64 * frame).min(size);
            let last = ((to.max(0.0) * rate).min(4e9) as u64 * frame).clamp(first, size / frame * frame);
            file.seek(SeekFrom::Current(first as i64))?;
            let mut raw = Vec::new();
            file.take(last - first).read_to_end(&mut raw)?;
            let value = |b: &[u8]| match (format, bits) {
                (3, _) => f32::from_le_bytes([b[0], b[1], b[2], b[3]]),
                (_, 16) => i16::from_le_bytes([b[0], b[1]]) as f32 / 32_768.0,
                (_, 24) => (i32::from_le_bytes([0, b[0], b[1], b[2]]) >> 8) as f32 / 8_388_608.0,
                _ => i32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f32 / 2_147_483_648.0,
            };
            let channels = (0..many).map(|c| raw.chunks_exact(frame as usize).map(|f| value(&f[c * bytes..(c + 1) * bytes])).collect()).collect();
            return Ok((channels, rate));
        } else {
            file.seek(SeekFrom::Current((size + size % 2) as i64))?;
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn what_is_written_is_read() {
        let path = std::env::temp_dir().join(format!("engine-sim-{}.wav", std::process::id()));
        let path = path.to_str().expect("a plain path");
        let x: Vec<f32> = (0..9600).map(|k| (0.01 * k as f32).sin()).collect();
        super::write(path, &[x.clone(), vec![0.5; 9600]], 2.0).expect("written");
        let (y, rate) = super::read(path, 0.1, 0.15).expect("read");
        std::fs::remove_file(path).expect("removed");
        assert_eq!((y.len(), y[0].len(), rate), (2, 2400, 48_000.0));
        assert!((0..2400).all(|k| (y[0][k] - 0.5 * x[4800 + k]).abs() < 1e-4 && (y[1][k] - 0.25).abs() < 1e-4));
    }
}
