//! Dev tool: render text through the plugin's own script + voice + resampler path to a WAV.
//! Usage: cargo run --example phrase -- "<text>" <out.wav> [speed] [pitch_semitones] [rate]
use sns_core::{rom, speech::{Resampler, Voice}, vsm::Vocabulary};

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let speed: f32 = a.get(3).map(|s| s.parse().unwrap()).unwrap_or(1.0);
    let pitch: f32 = 2f32.powf(a.get(4).map(|s| s.parse().unwrap()).unwrap_or(0.0) / 12.0);
    let rate: u32 = a.get(5).map(|s| s.parse().unwrap()).unwrap_or(48000);
    let vocab = Vocabulary::parse(rom::load()).unwrap();
    let mut voice = Voice::default();
    voice.script.build(&vocab, &a[1], None);
    voice.start();
    let mut rs = Resampler::new(rate as f32);
    let mut pcm: Vec<i16> = Vec::new();
    let mut tail = 0;
    while tail < rate / 10 {
        let s = rs.next(|| voice.next_chip_sample(&vocab.rom, speed, pitch));
        pcm.push((s.clamp(-1.0, 1.0) * 32767.0) as i16);
        if !voice.is_active() { tail += 1; }
    }
    let mut w = Vec::new();
    let data_len = (pcm.len() * 2) as u32;
    w.extend_from_slice(b"RIFF"); w.extend_from_slice(&(36 + data_len).to_le_bytes());
    w.extend_from_slice(b"WAVEfmt "); w.extend_from_slice(&16u32.to_le_bytes());
    w.extend_from_slice(&1u16.to_le_bytes()); w.extend_from_slice(&1u16.to_le_bytes());
    w.extend_from_slice(&rate.to_le_bytes()); w.extend_from_slice(&(rate * 2).to_le_bytes());
    w.extend_from_slice(&2u16.to_le_bytes()); w.extend_from_slice(&16u16.to_le_bytes());
    w.extend_from_slice(b"data"); w.extend_from_slice(&data_len.to_le_bytes());
    for s in &pcm { w.extend_from_slice(&s.to_le_bytes()); }
    std::fs::write(&a[2], w).unwrap();
    println!("{} samples ({:.2} s) at {} Hz", pcm.len(), pcm.len() as f32 / rate as f32, rate);
}
