//! Dev tool: render one VSM clip at native 8 kHz, raw i16 LE, only the samples where the chip is
//! talking. Used to check the Rust core against the Python reference port of MAME.
//! Usage: cargo run --example render -- <hex addr> <out.raw> [speed] [pitch_ratio]
use speak_n_spell::{rom, tms5100::Tms5100};

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let addr = u16::from_str_radix(&a[1], 16).unwrap();
    let speed: f32 = a.get(3).map(|s| s.parse().unwrap()).unwrap_or(1.0);
    let pitch: f32 = a.get(4).map(|s| s.parse().unwrap()).unwrap_or(1.0);
    let rom = rom::load();
    let mut chip = Tms5100::default();
    chip.speak(addr);
    let mut out = Vec::new();
    let mut acc = 0.0f32;
    let mut started = false;
    for _ in 0..80000 {
        acc += speed;
        let steps = acc as u32;
        acc -= steps as f32;
        let talking = chip.talking();
        let s = chip.next_sample(&rom, steps, pitch);
        if talking {
            started = true;
            out.extend_from_slice(&s.to_le_bytes());
        } else if started {
            break;
        }
    }
    std::fs::write(&a[2], out).unwrap();
}
