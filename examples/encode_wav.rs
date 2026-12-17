//! Dev tool: encode a speech WAV for the TMC0281 and render it back through the chip, to hear what
//! the encoder does with any voice.
//! Usage: cargo run --release --example encode_wav -- <in.wav> <out.wav> [pitch_semitones] [pre_emphasis] [high_pass_hz] [chirp_comp 0|1]
use sns_core::{lpc, speech::Resampler, tms5100::Tms5100};

/// Mono samples and rate from a 16-bit PCM WAV.
fn read_wav(path: &str) -> (Vec<f32>, f32) {
    let b = std::fs::read(path).unwrap();
    assert!(&b[0..4] == b"RIFF" && &b[8..12] == b"WAVE", "not a WAV file");
    let (mut pos, mut channels, mut rate, mut data) = (12, 1usize, 0u32, None);
    while pos + 8 <= b.len() {
        let id = &b[pos..pos + 4];
        let len = u32::from_le_bytes(b[pos + 4..pos + 8].try_into().unwrap()) as usize;
        let body = &b[pos + 8..(pos + 8 + len).min(b.len())];
        if id == b"fmt " {
            assert_eq!(u16::from_le_bytes([body[0], body[1]]), 1, "only PCM");
            assert_eq!(u16::from_le_bytes([body[14], body[15]]), 16, "only 16-bit");
            channels = u16::from_le_bytes([body[2], body[3]]) as usize;
            rate = u32::from_le_bytes(body[4..8].try_into().unwrap());
        } else if id == b"data" {
            data = Some(body);
        }
        pos += 8 + len + (len & 1);
    }
    let pcm: Vec<f32> = data.expect("no data chunk").chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0).collect();
    (pcm.chunks(channels).map(|f| f.iter().sum::<f32>() / channels as f32).collect(), rate as f32)
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let pitch = 2f32.powf(a.get(3).map(|s| s.parse().unwrap()).unwrap_or(0.0) / 12.0);
    let (x, rate) = read_wav(&a[1]);
    let pre_emphasis = a.get(4).map(|s| s.parse().unwrap()).unwrap_or(lpc::Settings::default().pre_emphasis);
    let d = lpc::Settings::default();
    let high_pass = a.get(5).map(|s| s.parse().unwrap()).unwrap_or(d.high_pass);
    let chirp_comp = a.get(6).map(|s| s == "1").unwrap_or(d.chirp_comp);
    let mut mem = lpc::encode_with(&x, rate, lpc::Settings { pre_emphasis, high_pass, chirp_comp, ..d });
    let bytes = mem.len();
    let decoded = lpc::decode(&mem, 0);
    let frames = decoded.len();
    let voiced: Vec<f32> = decoded.iter().filter(|f| f.pitch != 0).map(|f| f.pitch as f32).collect();
    let mean_pitch = voiced.iter().sum::<f32>() / voiced.len().max(1) as f32;
    mem.resize(bytes.next_power_of_two().max(256), 0);
    let mut chip = Tms5100::default();
    chip.speak(0);
    let out_rate = 48000u32;
    let mut rs = Resampler::new(out_rate as f32);
    let mut pcm: Vec<i16> = Vec::new();
    let mut tail = 0;
    while tail < out_rate / 10 {
        let s = rs.next(|| chip.next_sample(&mem, 1, pitch) as f32 / 32768.0);
        pcm.push((s * 0.5 * 32767.0) as i16);
        if chip.is_idle() {
            tail += 1;
        }
    }
    let mut w = Vec::new();
    let data_len = (pcm.len() * 2) as u32;
    w.extend_from_slice(b"RIFF");
    w.extend_from_slice(&(36 + data_len).to_le_bytes());
    w.extend_from_slice(b"WAVEfmt ");
    w.extend_from_slice(&16u32.to_le_bytes());
    w.extend_from_slice(&1u16.to_le_bytes());
    w.extend_from_slice(&1u16.to_le_bytes());
    w.extend_from_slice(&out_rate.to_le_bytes());
    w.extend_from_slice(&(out_rate * 2).to_le_bytes());
    w.extend_from_slice(&2u16.to_le_bytes());
    w.extend_from_slice(&16u16.to_le_bytes());
    w.extend_from_slice(b"data");
    w.extend_from_slice(&data_len.to_le_bytes());
    for s in &pcm {
        w.extend_from_slice(&s.to_le_bytes());
    }
    std::fs::write(&a[2], w).unwrap();
    println!("mean pitch index {mean_pitch:.1} over {} voiced frames", voiced.len());
    println!("{:.2} s in -> {frames} frames, {bytes} bytes ({:.0} bit/s) -> {:.2} s out", x.len() as f32 / rate, bytes as f32 * 8.0 / (frames as f32 * 0.025), pcm.len() as f32 / out_rate as f32);
}
