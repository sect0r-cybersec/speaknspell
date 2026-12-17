//! TMC0281 (TMS5100, 1978 Speak & Spell) LPC speech synthesiser.
//!
//! A port of MAME's `src/devices/sound/tms5110.cpp` (non-"perfect interpolation" path, SPEAK
//! command, analogue output) with the `T0280B_0281A` tables from `tms5110r.hxx`.
//! MAME code: BSD-3-Clause, copyright-holders Frank Palazzolo, Jarek Burczynski, Aaron Giles,
//! Jonathan Gevaryahu, Couriersud.
//!
//! Two non-hardware controls are added: `steps` (how many sequencer ticks to run per output
//! sample, giving speed without pitch change) and `pitch_ratio` (scales the pitch counter rate).
//! With steps = 1 and pitch_ratio = 1.0 the output is identical to MAME's.

/// Native output rate: 640 kHz master clock / 80.
pub const CHIP_RATE: f32 = 8000.0;

pub(crate) const KBITS: [u32; 10] = [5, 5, 4, 4, 4, 4, 4, 3, 3, 3];
pub(crate) const ENERGY: [i32; 16] = [0, 0, 1, 1, 2, 3, 5, 7, 10, 15, 21, 30, 43, 61, 86, 0];
pub(crate) const PITCH: [i32; 32] = [
    0, 41, 43, 45, 47, 49, 51, 53, 55, 58, 60, 63, 66, 70, 73, 76, 79, 83, 87, 90, 94, 99, 103,
    107, 112, 118, 123, 129, 134, 140, 147, 153,
];
const K1: [i32; 32] = [
    -501, -497, -493, -488, -480, -471, -460, -446, -427, -405, -378, -344, -305, -259, -206, -148,
    -86, -21, 45, 110, 171, 227, 277, 320, 357, 388, 413, 434, 451, 464, 474, 498,
];
const K2: [i32; 32] = [
    -349, -328, -305, -280, -252, -223, -192, -158, -124, -88, -51, -14, 23, 60, 97, 133, 167, 199,
    230, 259, 286, 310, 333, 354, 372, 389, 404, 417, 429, 439, 449, 506,
];
const K3: [i32; 16] = [
    -397, -365, -327, -282, -229, -170, -104, -36, 35, 104, 169, 228, 281, 326, 364, 396,
];
const K4: [i32; 16] = [
    -369, -334, -293, -245, -191, -131, -67, -1, 64, 128, 188, 243, 291, 332, 367, 397,
];
const K5: [i32; 16] = [
    -319, -286, -250, -211, -168, -122, -74, -25, 24, 73, 121, 167, 210, 249, 285, 318,
];
const K6: [i32; 16] = [
    -290, -252, -209, -163, -114, -62, -9, 44, 97, 147, 194, 238, 278, 313, 344, 371,
];
const K7: [i32; 16] = [
    -291, -256, -216, -174, -128, -80, -31, 19, 69, 117, 163, 206, 246, 283, 316, 345,
];
const K8: [i32; 8] = [-218, -133, -38, 59, 152, 235, 305, 361];
const K9: [i32; 8] = [-226, -157, -82, -3, 76, 151, 220, 280];
const K10: [i32; 8] = [-179, -122, -61, 1, 62, 123, 179, 231];
pub(crate) const CHIRP: [u8; 52] = [
    0x00, 0x2a, 0xd4, 0x32, 0xb2, 0x12, 0x25, 0x14, 0x02, 0xe1, 0xc5, 0x02, 0x5f, 0x5a, 0x05, 0x0f,
    0x26, 0xfc, 0xa5, 0xa5, 0xd6, 0xdd, 0xdc, 0xfc, 0x25, 0x2b, 0x22, 0x21, 0x0f, 0xff, 0xf8, 0xee,
    0xed, 0xef, 0xf7, 0xf6, 0xfa, 0x00, 0x03, 0x02, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00,
];
const INTERP: [u32; 8] = [0, 3, 3, 3, 2, 2, 1, 1];
/// Safety stop for corrupt data: 1200 frames = 30 s.
const MAX_FRAMES: u32 = 1200;

pub(crate) fn ktable(i: usize, idx: usize) -> i32 {
    match i {
        0 => K1[idx],
        1 => K2[idx],
        2 => K3[idx],
        3 => K4[idx],
        4 => K5[idx],
        5 => K6[idx],
        6 => K7[idx],
        7 => K8[idx],
        8 => K9[idx],
        _ => K10[idx],
    }
}

#[inline]
fn matrix_multiply(mut a: i32, mut b: i32) -> i32 {
    while a > 511 {
        a -= 1024;
    }
    while a < -512 {
        a += 1024;
    }
    while b > 16383 {
        b -= 32768;
    }
    while b < -16384 {
        b += 32768;
    }
    (a * b) >> 9
}

#[inline]
fn clip_analog(v: i32) -> i16 {
    let mut c = v.clamp(-2048, 2047);
    c &= !0xF;
    ((c << 4) | ((c & 0x7F0) >> 3) | ((c & 0x400) >> 10)) as i16
}

pub struct Tms5100 {
    // VSM read pointer (bytes serialise LSB first)
    addr: usize,
    bit: u32,
    frames: u32,
    // frame targets
    new_energy: usize,
    new_pitch: usize,
    new_k: [usize; 10],
    // current interpolated values
    energy: i32,
    prev_energy: i32,
    pitch: i32,
    k: [i32; 10],
    zpar: i32,
    uv_zpar: i32,
    inhibit: bool,
    // sequencer
    subcycle: u32,
    subc_reload: u32,
    pc: u32,
    ip: u32,
    old_e: bool,
    old_p: bool,
    talk: bool,
    talkd: bool,
    spen: bool,
    // generator
    pitch_count: f32,
    pitch_zero: bool,
    rng: u32,
    u: [i32; 11],
    x: [i32; 10],
}

impl Default for Tms5100 {
    fn default() -> Self {
        Self {
            addr: 0,
            bit: 0,
            frames: 0,
            new_energy: 0,
            new_pitch: 0,
            new_k: [0; 10],
            energy: 0,
            prev_energy: 0,
            pitch: 0,
            k: [0; 10],
            zpar: 0,
            uv_zpar: 0,
            inhibit: true,
            subcycle: 0,
            subc_reload: 1,
            pc: 0,
            ip: 0,
            old_e: true,
            old_p: true,
            talk: false,
            talkd: false,
            spen: false,
            pitch_count: 0.0,
            pitch_zero: false,
            rng: 0x1FFF,
            u: [0; 11],
            x: [0; 10],
        }
    }
}

impl Tms5100 {
    /// Equivalent of a hard reset followed by LOAD ADDRESS + SPEAK. Starts at the RESETL4 point
    /// so speech begins on the next sample (like MAME's FAST_START_HACK).
    pub fn speak(&mut self, addr: u16) {
        *self = Self::default();
        self.addr = addr as usize;
        self.spen = true;
        self.talk = true;
        self.zpar = 1;
        self.uv_zpar = 1;
        self.ip = 7;
        self.pc = 12;
        self.subcycle = 1;
    }

    pub fn stop(&mut self) {
        *self = Self::default();
    }

    pub fn talking(&self) -> bool {
        self.talkd
    }

    pub fn is_idle(&self) -> bool {
        !self.talk && !self.talkd && !self.spen
    }

    fn read_bits(&mut self, rom: &[u8], n: u32) -> usize {
        let mut v = 0usize;
        for _ in 0..n {
            let byte = rom[self.addr & (rom.len() - 1)];
            v = (v << 1) | ((byte >> self.bit) & 1) as usize;
            self.bit += 1;
            if self.bit == 8 {
                self.bit = 0;
                self.addr += 1;
            }
        }
        v
    }

    fn parse_frame(&mut self, rom: &[u8]) {
        self.uv_zpar = 0;
        self.zpar = 0;
        self.frames += 1;
        self.new_energy = self.read_bits(rom, 4);
        if self.frames > MAX_FRAMES {
            self.new_energy = 15;
        }
        if self.new_energy == 0 || self.new_energy == 15 {
            return;
        }
        let rep = self.read_bits(rom, 1);
        self.new_pitch = self.read_bits(rom, 5);
        self.uv_zpar = (self.new_pitch == 0) as i32;
        if rep != 0 {
            return;
        }
        for i in 0..4 {
            self.new_k[i] = self.read_bits(rom, KBITS[i]);
        }
        if self.new_pitch == 0 {
            return;
        }
        for i in 4..10 {
            self.new_k[i] = self.read_bits(rom, KBITS[i]);
        }
    }

    fn update_params(&mut self, rom: &[u8]) {
        if self.ip == 0 && self.pc == 12 && self.subcycle == 1 {
            self.parse_frame(rom);
            if self.new_energy == 15 {
                self.talk = false;
                self.spen = false;
            }
            let new_uv = self.new_pitch == 0;
            let new_sil = self.new_energy == 0;
            self.inhibit =
                (!self.old_p && new_uv) || (self.old_p && !new_uv) || (self.old_e && !new_sil);
        } else if self.subcycle == 2 {
            let inh = (self.inhibit && self.ip != 0) as i32;
            let sh = INTERP[self.ip as usize];
            match self.pc {
                0 => {
                    if self.ip == 0 {
                        self.pitch_zero = false;
                    }
                    let t = ENERGY[self.new_energy];
                    self.energy =
                        (self.energy + (((t - self.energy) * (1 - inh)) >> sh)) * (1 - self.zpar);
                }
                1 => {
                    let t = PITCH[self.new_pitch];
                    self.pitch =
                        (self.pitch + (((t - self.pitch) * (1 - inh)) >> sh)) * (1 - self.zpar);
                }
                2..=11 => {
                    let i = (self.pc - 2) as usize;
                    let t = ktable(i, self.new_k[i]);
                    let z = if i < 4 { self.zpar } else { self.uv_zpar };
                    self.k[i] = (self.k[i] + (((t - self.k[i]) * (1 - inh)) >> sh)) * (1 - z);
                }
                _ => {}
            }
        }
    }

    fn generate(&mut self) -> i16 {
        let exc: i32 = if self.old_p {
            if self.rng & 1 != 0 {
                !0x3F
            } else {
                0x40
            }
        } else {
            let idx = (self.pitch_count as usize).min(51);
            CHIRP[idx] as i8 as i32
        };
        for _ in 0..20 {
            let b = ((self.rng >> 12) ^ (self.rng >> 3) ^ (self.rng >> 2) ^ self.rng) & 1;
            self.rng = (self.rng << 1) | b;
        }
        let (u, x, k) = (&mut self.u, &mut self.x, &self.k);
        u[10] = matrix_multiply(self.prev_energy, exc << 6);
        for i in (0..10).rev() {
            u[i] = u[i + 1] - matrix_multiply(k[i], x[i]);
        }
        for i in (1..10).rev() {
            x[i] = x[i - 1] + matrix_multiply(k[i - 1], u[i - 1]);
        }
        x[0] = u[0];
        self.prev_energy = self.energy;
        let mut v = u[0];
        while v > 16383 {
            v -= 32768;
        }
        while v < -16384 {
            v += 32768;
        }
        clip_analog(v)
    }

    fn advance_counters(&mut self, talking: bool) {
        self.subcycle += 1;
        if self.subcycle == 2 && self.pc == 12 {
            if self.ip == 7 {
                if talking {
                    if self.inhibit {
                        self.pitch_zero = true;
                    }
                    self.old_e = self.new_energy == 0;
                    self.old_p = self.new_pitch == 0;
                }
                self.talkd = self.talk;
                if !self.talk && self.spen {
                    self.talk = true;
                }
            }
            self.subcycle = self.subc_reload;
            self.pc = 0;
            self.ip = (self.ip + 1) & 7;
        } else if self.subcycle == 3 {
            self.subcycle = self.subc_reload;
            self.pc += 1;
        }
    }

    /// Produce one output sample. `steps` sequencer ticks are run for it (1 = normal speed).
    pub fn next_sample(&mut self, rom: &[u8], steps: u32, pitch_ratio: f32) -> i16 {
        let talking = self.talkd;
        if talking && steps > 0 {
            self.update_params(rom);
        }
        let out = if talking { self.generate() } else { 0 };
        if steps > 0 {
            self.advance_counters(talking);
        }
        if talking {
            self.pitch_count += pitch_ratio;
            if self.pitch_count >= self.pitch as f32 || self.pitch_zero {
                self.pitch_count = 0.0;
            }
        }
        for _ in 1..steps {
            let t = self.talkd;
            if t {
                self.update_params(rom);
            }
            self.advance_counters(t);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Run COLOUR (0x1966) and count glottal pulses (pitch counter wraps while voiced),
    /// plus total talking samples.
    fn pulses(speed: f32, ratio: f32) -> (u32, u32) {
        let rom = crate::rom::load();
        let mut c = Tms5100::default();
        c.speak(0x1966);
        let (mut n, mut samples, mut acc) = (0, 0, 0.0f32);
        for _ in 0..40000 {
            acc += speed;
            let steps = acc as u32;
            acc -= steps as f32;
            let before = c.pitch_count;
            let voiced = c.talkd && !c.old_p && c.pitch > 0;
            if c.talkd {
                samples += 1;
            }
            c.next_sample(&rom, steps, ratio);
            if voiced && c.pitch_count < before {
                n += 1;
            }
            if c.is_idle() {
                break;
            }
        }
        (n, samples)
    }

    #[test]
    fn pitch_ratio_scales_pulse_rate_not_length() {
        let (p1, s1) = pulses(1.0, 1.0);
        let (p2, s2) = pulses(1.0, 2.0);
        assert_eq!(s1, s2, "pitch must not change duration");
        let r = p2 as f32 / p1 as f32;
        assert!((1.85..2.15).contains(&r), "pulse ratio {r} ({p1} -> {p2})");
    }

    #[test]
    fn speed_scales_length_not_pulse_period() {
        let (p1, s1) = pulses(1.0, 1.0);
        let (p2, s2) = pulses(2.0, 1.0);
        let len = s2 as f32 / s1 as f32;
        assert!((0.45..0.55).contains(&len), "length ratio {len}");
        // Same pitch over half the time: about half the pulses.
        let rate = (p2 as f32 / s2 as f32) / (p1 as f32 / s1 as f32);
        assert!((0.9..1.1).contains(&rate), "pulse rate ratio {rate}");
    }
}
