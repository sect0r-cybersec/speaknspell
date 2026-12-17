//! Dev tool: render a phrase the way the Speak n Spell plugin does (ROM words from the ROM, other
//! words from eSpeak NG re-encoded for the chip) to a 48 kHz WAV.
//! Usage: cargo run --release -p speak_n_spell --example say -- "<text>" <out.wav>
use sns_core::{lpc, rom, speech::{Program, Resampler, Voice}, vsm::Vocabulary};
use speak_n_spell::espeak;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let vocab = Vocabulary::parse(rom::load()).unwrap();
    let synth = |w: &str| espeak::speak(w).map(|(x, rate)| lpc::encode(&x, rate));
    let program = Program::build(&vocab, &a[1], 1, Some(&synth));
    if let Some(e) = espeak::error() {
        eprintln!("eSpeak NG unavailable: {e}");
    }
    // Pitch of the generated clips, to compare with the ROM's (mean index 13.3).
    let mut pitches = Vec::new();
    let mut addr = 0x8000;
    while addr < program.mem.len() && program.mem[addr] != 0 {
        let frames = lpc::decode(&program.mem, addr);
        pitches.extend(frames.iter().filter(|f| f.pitch != 0).map(|f| f.pitch as f32));
        addr += lpc::pack(&frames).len();
    }
    if !pitches.is_empty() {
        println!("generated clips: mean pitch index {:.1} over {} voiced frames", pitches.iter().sum::<f32>() / pitches.len() as f32, pitches.len());
    }
    let mut voice = Voice::default();
    voice.script.clone_from(&program.script);
    voice.start();
    let rate = 48000u32;
    let mut rs = Resampler::new(rate as f32);
    let mut pcm: Vec<i16> = Vec::new();
    let mut tail = 0;
    while tail < rate / 10 {
        let s = rs.next(|| voice.next_chip_sample(&program.mem, 1.0, 1.0));
        pcm.push((s * 0.5 * 32767.0) as i16);
        if !voice.is_active() {
            tail += 1;
        }
    }
    let mut w = Vec::new();
    let data_len = (pcm.len() * 2) as u32;
    for chunk in [&b"RIFF"[..], &(36 + data_len).to_le_bytes(), b"WAVEfmt ", &16u32.to_le_bytes(), &1u16.to_le_bytes(), &1u16.to_le_bytes()] {
        w.extend_from_slice(chunk);
    }
    for chunk in [&rate.to_le_bytes()[..], &(rate * 2).to_le_bytes(), &2u16.to_le_bytes(), &16u16.to_le_bytes(), b"data", &data_len.to_le_bytes()] {
        w.extend_from_slice(chunk);
    }
    for s in &pcm {
        w.extend_from_slice(&s.to_le_bytes());
    }
    std::fs::write(&a[2], w).unwrap();
    println!("{:.2} s", pcm.len() as f32 / rate as f32);
}
