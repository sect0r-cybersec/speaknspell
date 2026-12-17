//! Turns typed text into a script of VSM clips and plays it through the TMC0281 core,
//! resampled from 8 kHz to the host rate. Nothing here allocates after construction.

use crate::tms5100::{Tms5100, CHIP_RATE};
use crate::vsm::Vocabulary;

pub const DISPLAY_LEN: usize = 10;
/// Speech memory: the 32 KiB ROM, then up to 32 KiB of clips synthesised for the current phrase.
pub const MEM_SIZE: usize = 0x10000;
const MAX_ITEMS: usize = 512;
/// Pauses between clips, in chip samples at speed 1.0.
const LETTER_GAP: f32 = 0.08 * CHIP_RATE;
const WORD_GAP: f32 = 0.16 * CHIP_RATE;

#[derive(Clone, Copy)]
struct Item {
    addr: u16,
    gap_after: f32,
    display: [u8; DISPLAY_LEN],
}

const EMPTY_ITEM: Item = Item { addr: 0, gap_after: 0.0, display: [b' '; DISPLAY_LEN] };

fn display_from(text: &[u8]) -> [u8; DISPLAY_LEN] {
    let mut d = [b' '; DISPLAY_LEN];
    // Show the tail of long words so the letter being spelt stays visible.
    let start = text.len().saturating_sub(DISPLAY_LEN);
    for (i, c) in text[start..].iter().enumerate() {
        d[i] = c.to_ascii_uppercase();
    }
    d
}

/// The words of `text`: runs of letters and digits, `#` included so `#12` stays whole. With
/// `apostrophes`, an apostrophe between letters is kept too ("don't"), for synthesis.
pub fn tokens(text: &str, apostrophes: bool) -> impl Iterator<Item = &[u8]> {
    let b = text.as_bytes();
    let mut i = 0;
    std::iter::from_fn(move || {
        let word = |j: usize| {
            b[j].is_ascii_alphanumeric()
                || b[j] == b'#'
                || (apostrophes && b[j] == b'\'' && j > 0 && j + 1 < b.len() && b[j - 1].is_ascii_alphabetic() && b[j + 1].is_ascii_alphabetic())
        };
        while i < b.len() && !word(i) {
            i += 1;
        }
        let start = i;
        while i < b.len() && word(i) {
            i += 1;
        }
        (i > start).then(|| &b[start..i])
    })
}

#[derive(Clone)]
pub struct Script {
    items: [Item; MAX_ITEMS],
    len: usize,
}

impl Default for Script {
    fn default() -> Self {
        Self { items: [EMPTY_ITEM; MAX_ITEMS], len: 0 }
    }
}

impl Script {
    fn push(&mut self, it: Item) {
        if self.len < MAX_ITEMS {
            self.items[self.len] = it;
            self.len += 1;
        }
    }

    /// Words found in the ROM are spoken whole and `#n` is phrase n. Any other word comes from
    /// `generated` (the clip address of a word synthesised into the memory), or is spelt out if it
    /// isn't there or there is no `generated` lookup.
    pub fn build(&mut self, vocab: &Vocabulary, text: &str, generated: Option<&dyn Fn(&[u8]) -> Option<u16>>) {
        self.len = 0;
        for token in tokens(text, generated.is_some()) {
            if token[0] == b'#' {
                let n = token[1..]
                    .iter()
                    .take_while(|c| c.is_ascii_digit())
                    .fold(0usize, |acc, c| acc.saturating_mul(10).saturating_add((c - b'0') as usize));
                if n >= 1 && n <= vocab.phrases.len() {
                    let mut label = *b"PHRASE    ";
                    let digits = [b'0' + (n / 10) as u8, b'0' + (n % 10) as u8];
                    let ds: &[u8] = if n >= 10 { &digits } else { &digits[1..] };
                    label[7..7 + ds.len()].copy_from_slice(ds);
                    self.push(Item { addr: vocab.phrases[n - 1], gap_after: WORD_GAP, display: label });
                }
                continue;
            }
            if let Some(addr) = vocab.find_word(token).or_else(|| generated.and_then(|g| g(token))) {
                self.push(Item { addr, gap_after: WORD_GAP, display: display_from(token) });
                continue;
            }
            let letters: usize = token.iter().filter(|c| c.is_ascii_alphabetic()).count();
            let mut seen = 0;
            for (i, c) in token.iter().enumerate() {
                if !c.is_ascii_alphabetic() {
                    continue;
                }
                seen += 1;
                let addr = vocab.letters[(c.to_ascii_uppercase() - b'A') as usize];
                let gap = if seen == letters { WORD_GAP } else { LETTER_GAP };
                self.push(Item { addr, gap_after: gap, display: display_from(&token[..=i]) });
            }
        }
    }

    pub fn single(&mut self, addr: u16, display: &[u8]) {
        self.len = 0;
        self.push(Item { addr, gap_after: 0.0, display: display_from(display) });
    }
}

/// A phrase ready to play: its script and the memory its clips are in. Built off the audio thread
/// whenever the text changes, then handed over whole.
pub struct Program {
    /// Which text request this was built for.
    pub generation: u32,
    pub script: Script,
    /// `MEM_SIZE` bytes: the ROM, then generated clips.
    pub mem: Vec<u8>,
}

impl Program {
    /// `synth` turns a word the ROM doesn't have into an encoded clip (bitstream ending with a
    /// stop frame); `None` from it, or no `synth`, spells the word out.
    pub fn build(vocab: &Vocabulary, text: &str, generation: u32, synth: Option<&dyn Fn(&str) -> Option<Vec<u8>>>) -> Self {
        let mut mem = vocab.rom.clone();
        mem.reserve_exact(MEM_SIZE - mem.len());
        let mut clips: Vec<(Vec<u8>, u16)> = Vec::new();
        if let Some(synth) = synth {
            for token in tokens(text, true) {
                let lower = token.to_ascii_lowercase();
                if token[0] == b'#' || vocab.find_word(token).is_some() || clips.iter().any(|(w, _)| *w == lower) {
                    continue;
                }
                let Some(bits) = synth(std::str::from_utf8(&lower).unwrap_or_default()) else { continue };
                // Clips that don't fit are spelt instead.
                if mem.len() + bits.len() <= MEM_SIZE {
                    clips.push((lower, mem.len() as u16));
                    mem.extend_from_slice(&bits);
                }
            }
        }
        mem.resize(MEM_SIZE, 0);
        let mut script = Script::default();
        let lookup = |w: &[u8]| clips.iter().find(|(c, _)| c.eq_ignore_ascii_case(w)).map(|(_, a)| *a);
        script.build(vocab, text, synth.map(|_| &lookup as &dyn Fn(&[u8]) -> Option<u16>));
        Self { generation, script, mem }
    }
}

/// Windowed-sinc interpolator, 16 taps x 256 phases, 8 kHz in -> host rate out.
const TAPS: usize = 16;
const PHASES: usize = 256;

pub struct Resampler {
    table: Vec<[f32; TAPS]>,
    hist: [f32; TAPS],
    frac: f64,
    base_step: f64,
    step: f64,
}

impl Resampler {
    pub fn new(host_rate: f32) -> Self {
        let ratio = (host_rate / CHIP_RATE).min(1.0);
        let fc = 0.92 * ratio as f64;
        let mut table = vec![[0f32; TAPS]; PHASES + 1];
        for (p, row) in table.iter_mut().enumerate() {
            let frac = p as f64 / PHASES as f64;
            let mut sum = 0.0;
            let mut tmp = [0f64; TAPS];
            for (j, t) in tmp.iter_mut().enumerate() {
                let x = (j as f64 - (TAPS / 2 - 1) as f64) - frac;
                let s = if x.abs() < 1e-9 { 1.0 } else { (std::f64::consts::PI * x * fc).sin() / (std::f64::consts::PI * x * fc) };
                let wpos = (x / (TAPS as f64 / 2.0)).clamp(-1.0, 1.0);
                let w = 0.42 + 0.5 * (std::f64::consts::PI * wpos).cos() + 0.08 * (2.0 * std::f64::consts::PI * wpos).cos();
                *t = s * w;
                sum += *t;
            }
            for (j, t) in tmp.iter().enumerate() {
                row[j] = (t / sum) as f32;
            }
        }
        let base_step = CHIP_RATE as f64 / host_rate as f64;
        Self { table, hist: [0.0; TAPS], frac: 0.0, base_step, step: base_step }
    }

    pub fn reset(&mut self) {
        self.hist = [0.0; TAPS];
        self.frac = 0.0;
    }

    /// Run the chip `factor` times faster than its native 8 kHz. Used for formant shift: the
    /// caller divides speed and pitch by the same factor, so only the formants move.
    pub fn set_rate_scale(&mut self, factor: f32) {
        self.step = self.base_step * factor as f64;
    }

    /// `source` is called once per chip sample needed.
    #[inline]
    pub fn next(&mut self, mut source: impl FnMut() -> f32) -> f32 {
        self.frac += self.step;
        while self.frac >= 1.0 {
            self.frac -= 1.0;
            self.hist.copy_within(1.., 0);
            self.hist[TAPS - 1] = source();
        }
        let row = &self.table[(self.frac * PHASES as f64) as usize];
        self.hist.iter().zip(row.iter()).map(|(a, b)| a * b).sum()
    }
}

/// Plays a script: one voice, retriggerable.
pub struct Voice {
    pub script: Script,
    pos: usize,
    gap: f32,
    in_clip: bool,
    active: bool,
    chip: Tms5100,
    speed_acc: f32,
}

impl Default for Voice {
    fn default() -> Self {
        Self {
            script: Script::default(),
            pos: 0,
            gap: 0.0,
            in_clip: false,
            active: false,
            chip: Tms5100::default(),
            speed_acc: 0.0,
        }
    }
}

impl Voice {
    pub fn start(&mut self) {
        self.pos = 0;
        self.gap = 0.0;
        self.in_clip = false;
        self.speed_acc = 0.0;
        self.chip.stop();
        self.active = self.script.len > 0;
    }

    pub fn stop(&mut self) {
        self.active = false;
        self.chip.stop();
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn display(&self) -> Option<&[u8; DISPLAY_LEN]> {
        if !self.active || self.script.len == 0 {
            return None;
        }
        // During the gap after a clip, keep showing that clip's text.
        let i = if self.in_clip { self.pos } else { self.pos.saturating_sub(1) };
        Some(&self.script.items[i.min(self.script.len - 1)].display)
    }

    /// One 8 kHz sample in -1..1.
    pub fn next_chip_sample(&mut self, rom: &[u8], speed: f32, pitch_ratio: f32) -> f32 {
        if !self.active {
            return 0.0;
        }
        if !self.in_clip {
            if self.gap > 0.0 {
                self.gap -= speed;
                return 0.0;
            }
            if self.pos >= self.script.len {
                self.active = false;
                return 0.0;
            }
            self.chip.speak(self.script.items[self.pos].addr);
            self.in_clip = true;
        }
        self.speed_acc += speed;
        let steps = self.speed_acc as u32;
        self.speed_acc -= steps as f32;
        let s = self.chip.next_sample(rom, steps, pitch_ratio);
        if self.chip.is_idle() {
            self.in_clip = false;
            self.gap = self.script.items[self.pos].gap_after;
            self.pos += 1;
        }
        s as f32 / 32768.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{rom, vsm::Vocabulary};

    /// Render text through the voice + resampler at 48 kHz with a formant factor; return the
    /// number of output samples until the voice finishes.
    fn rendered_len(formant: f32) -> usize {
        let vocab = Vocabulary::parse(rom::load()).unwrap();
        let mut voice = Voice::default();
        voice.script.build(&vocab, "colour honour", None);
        voice.start();
        let mut rs = Resampler::new(48000.0);
        rs.set_rate_scale(formant);
        let mut n = 0;
        while voice.is_active() && n < 48000 * 10 {
            rs.next(|| voice.next_chip_sample(&vocab.rom, 1.0 / formant, 1.0 / formant));
            n += 1;
        }
        n
    }

    #[test]
    fn formant_shift_keeps_duration() {
        let base = rendered_len(1.0) as f32;
        for f in [0.5f32, 2.0] {
            let r = rendered_len(f) as f32 / base;
            assert!((0.98..1.02).contains(&r), "formant {f}: length ratio {r}");
        }
    }
}

#[cfg(test)]
mod program_tests {
    use super::*;
    use crate::{lpc, rom, tms5100::Tms5100, vsm::Vocabulary};

    fn render(mem: &[u8], addr: u16) -> Vec<i16> {
        let mut chip = Tms5100::default();
        chip.speak(addr);
        let mut out = Vec::new();
        while !chip.is_idle() && out.len() < 8000 * 30 {
            out.push(chip.next_sample(mem, 1, 1.0));
        }
        out
    }

    #[test]
    fn rom_clips_play_the_same_from_program_memory() {
        let vocab = Vocabulary::parse(rom::load()).unwrap();
        let p = Program::build(&vocab, "", 0, None);
        assert_eq!(p.mem.len(), MEM_SIZE);
        let addrs = vocab.words.iter().map(|w| w.addr).chain(vocab.letters).chain(vocab.phrases.iter().copied());
        for a in addrs {
            assert_eq!(render(&vocab.rom, a), render(&p.mem, a), "clip at {a:#06x}");
        }
    }

    #[test]
    fn tokens_keep_inner_apostrophes_only_for_synthesis() {
        let t = |s, a| tokens(s, a).map(|t| String::from_utf8_lossy(t).into_owned()).collect::<Vec<_>>();
        assert_eq!(t("don't 'quote' #3, rock&roll", true), ["don't", "quote", "#3", "rock", "roll"]);
        assert_eq!(t("don't 'quote' #3, rock&roll", false), ["don", "t", "quote", "#3", "rock", "roll"]);
    }

    #[test]
    fn synthesised_words_go_after_the_rom() {
        let vocab = Vocabulary::parse(rom::load()).unwrap();
        // A stand-in synthesiser: 0.3 s of a 120 Hz buzz for any word.
        let buzz: Vec<f32> = (0..2400).map(|i| if i % 67 == 0 { 0.8 } else { 0.0 }).collect();
        let clip = lpc::encode(&buzz, 8000.0);
        let synth = |w: &str| (w == "robot").then(|| clip.clone());
        let p = Program::build(&vocab, "colour ROBOT robot xq", 7, Some(&synth));
        assert_eq!(p.generation, 7);
        assert_eq!(&p.mem[0x8000..0x8000 + clip.len()], &clip[..]);
        let mut v = Voice::default();
        v.script.clone_from(&p.script);
        // colour, robot, robot, then x and q spelt.
        assert_eq!(v.script.len, 5);
        assert_eq!(v.script.items[0].addr, vocab.find_word(b"colour").unwrap());
        assert_eq!(v.script.items[1].addr, 0x8000);
        assert_eq!(v.script.items[2].addr, 0x8000);
        assert_eq!(&v.script.items[1].display[..5], b"ROBOT");
        assert_eq!(v.script.items[3].addr, vocab.letters[(b'X' - b'A') as usize]);
        assert!(lpc::decode(&p.mem, 0x8000).len() >= 10);
    }
}

#[cfg(test)]
mod formant_probe {
    use super::*;
    use crate::{rom, vsm::Vocabulary};

    fn render(formant: f32) -> Vec<f32> {
        let vocab = Vocabulary::parse(rom::load()).unwrap();
        let mut voice = Voice::default();
        voice.script.build(&vocab, "colour honour", None);
        voice.start();
        let mut rs = Resampler::new(48000.0);
        rs.set_rate_scale(formant);
        let mut out = Vec::new();
        while voice.is_active() && out.len() < 48000 * 10 {
            out.push(rs.next(|| voice.next_chip_sample(&vocab.rom, 1.0 / formant, 1.0 / formant)));
        }
        out
    }

    fn zero_crossings_per_s(x: &[f32]) -> f32 {
        let zc = x.windows(2).filter(|w| (w[0] >= 0.0) != (w[1] >= 0.0)).count();
        zc as f32 / (x.len() as f32 / 48000.0)
    }

    #[test]
    fn formant_moves_spectrum() {
        let base = zero_crossings_per_s(&render(1.0));
        let up = zero_crossings_per_s(&render(1.5));
        let ratio = up / base;
        println!("zero crossings/s: base {base:.0}, formant x1.5 {up:.0}, ratio {ratio:.2}");
        assert!((1.25..1.75).contains(&ratio), "ratio {ratio}");
    }
}
