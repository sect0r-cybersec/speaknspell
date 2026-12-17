//! LPC encoder for the TMC0281: turns speech audio into the chip's frame bitstream, so the
//! emulated chip can say words the ROM doesn't have.
//!
//! Per 25 ms frame (200 samples at 8 kHz): autocorrelation and Levinson-Durbin give 10 reflection
//! coefficients, a normalised cross-correlation search gives pitch and voicing, and the prediction
//! error gives the excitation level. Each is then snapped to the chip's own tables. The constants
//! are checked by re-encoding the chip's own output of every ROM word (see the tests).

use crate::tms5100::{ktable, CHIP_RATE, CHIRP, ENERGY, KBITS, PITCH};

/// Samples per frame at 8 kHz.
pub const FRAME: usize = 200;
/// LPC analysis window (Hamming), in samples.
const LPC_WIN: usize = 240;
/// Pitch analysis: correlation length and the lag range the chip can play (its pitch table runs
/// from 41 to 153 samples, 195 Hz down to 52 Hz).
const PITCH_LEN: usize = 240;
const MIN_LAG: usize = 38;
const MAX_LAG: usize = 160;

/// One chip frame as table indices. `energy` 0 is silence; `pitch` 0 is unvoiced (only K1-K4 are
/// sent then).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Frame {
    pub energy: u8,
    pub pitch: u8,
    pub k: [u8; 10],
}

/// Analysis settings. `Default` is for speech from a synthesiser: the timing, voicing and chirp
/// settings come from the round-trip test, and the tone shaping brings the result nearer the
/// ROM's balance. [`Settings::faithful`] reproduces the input's own tone.
#[derive(Clone, Copy, Debug)]
pub struct Settings {
    /// Where frame n's analysis windows are centred, relative to n * FRAME. The chip glides to a
    /// frame's values during that frame, so they hold best near its end.
    pub offset: isize,
    /// Peak normalised correlation above which a frame counts as voiced.
    pub voicing: f32,
    /// A period a half or a third as long wins if it correlates at least this fraction as well
    /// as the best; above 1.0 the check is off.
    pub octave: f32,
    /// Divide voiced spectra by the chirp's, since the chip colours them with it again on playback.
    /// Halves the K errors on voiced frames in the round-trip test.
    pub chirp_comp: bool,
    /// First-order pre-emphasis (y[n] = x[n] - a x[n-1]) before the LPC analysis. The chip
    /// plays without de-emphasis, so this brightens the result. Off by default: eSpeak NG's
    /// British voice already matches the ROM's treble.
    pub pre_emphasis: f32,
    /// Corner of a 2nd-order high-pass before the LPC analysis, in Hz; 0 for none. 400 Hz brings
    /// eSpeak NG's bass down to the ROM's: average spectra of a test sentence against the ROM's
    /// phrases, relative to 400-800 Hz, were within 1 dB below 400 Hz and above 1.5 kHz.
    pub high_pass: f32,
    /// Scale the input so its loudest 25 ms has this RMS (full scale = 1.0), so every word comes
    /// out at the ROM's level; 0 leaves the level alone. 1.0 gave eSpeak NG words an active RMS
    /// of -11.3 dBFS through the chip against -11.0 for ROM words, clipping less than the ROM
    /// (0.57% of samples against 0.88%).
    pub level: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self { offset: 200, voicing: 0.45, octave: 0.97, chirp_comp: true, pre_emphasis: 0.0, high_pass: 400.0, level: 1.0 }
    }
}

impl Settings {
    /// No tone shaping: what the round-trip test checks.
    pub fn faithful() -> Self {
        Self { pre_emphasis: 0.0, high_pass: 0.0, level: 0.0, ..Self::default() }
    }
}

/// FFT size for the chirp compensation.
const NFFT: usize = 512;

/// Power spectrum (bins 0..=NFFT/2) of `x`, by direct DFT using a cosine/sine table.
fn power_spectrum(x: &[f64], cos: &[f64], sin: &[f64]) -> Vec<f64> {
    (0..=NFFT / 2)
        .map(|b| {
            let (mut re, mut im) = (0f64, 0f64);
            for (n, v) in x.iter().enumerate() {
                let i = (b * n) % NFFT;
                re += v * cos[i];
                im -= v * sin[i];
            }
            re * re + im * im
        })
        .collect()
}

/// Autocorrelation lags 0..=10 from a one-sided power spectrum (inverse DFT of an even spectrum).
fn autocorr_from_spectrum(p: &[f64], cos: &[f64]) -> [f64; 11] {
    let mut r = [0f64; 11];
    for (m, rm) in r.iter_mut().enumerate() {
        let mut acc = p[0] + p[NFFT / 2] * if m % 2 == 0 { 1.0 } else { -1.0 };
        for (b, pb) in p.iter().enumerate().take(NFFT / 2).skip(1) {
            acc += 2.0 * pb * cos[(b * m) % NFFT];
        }
        *rm = acc / NFFT as f64;
    }
    r
}

/// Encode mono speech at `rate` Hz into a TMC0281 clip, ending with a stop frame.
pub fn encode(samples: &[f32], rate: f32) -> Vec<u8> {
    encode_with(samples, rate, Settings::default())
}

pub fn encode_with(samples: &[f32], rate: f32, set: Settings) -> Vec<u8> {
    let mut x = resample(samples, rate, CHIP_RATE);
    if set.level > 0.0 {
        let loudest = x.chunks(FRAME).map(|c| (c.iter().map(|v| v * v).sum::<f32>() / c.len() as f32).sqrt()).fold(0.0, f32::max);
        if loudest > 1e-6 {
            x.iter_mut().for_each(|v| *v *= set.level / loudest);
        }
    }
    pack(trim(&analyse(&x, set)))
}

/// Band-limited resampling (windowed sinc), for preparing input at the chip's 8 kHz.
pub fn resample(x: &[f32], from: f32, to: f32) -> Vec<f32> {
    if (from - to).abs() < 1e-3 {
        return x.to_vec();
    }
    // Cut-off just under the lower Nyquist, in cycles per input sample.
    let cut = 0.45 * from.min(to) / from;
    let half = (16.0 / (2.0 * cut)).ceil() as isize;
    let n_out = (x.len() as f64 * to as f64 / from as f64).round() as usize;
    let step = from as f64 / to as f64;
    let mut out = Vec::with_capacity(n_out);
    for n in 0..n_out {
        let t = n as f64 * step;
        let c = t.floor() as isize;
        let mut acc = 0.0f64;
        for j in (c - half + 1)..=(c + half) {
            if j < 0 || j as usize >= x.len() {
                continue;
            }
            let d = t - j as f64;
            let arg = 2.0 * cut as f64 * d;
            let sinc = if arg.abs() < 1e-9 { 1.0 } else { (std::f64::consts::PI * arg).sin() / (std::f64::consts::PI * arg) };
            let w = d / half as f64;
            let blackman = 0.42 + 0.5 * (std::f64::consts::PI * w).cos() + 0.08 * (2.0 * std::f64::consts::PI * w).cos();
            acc += x[j as usize] as f64 * 2.0 * cut as f64 * sinc * blackman;
        }
        out.push(acc as f32);
    }
    out
}

/// `len` samples of `x` from `start`, zero outside it.
fn segment(x: &[f32], start: isize, len: usize) -> Vec<f32> {
    (0..len)
        .map(|i| {
            let j = start + i as isize;
            if j >= 0 && (j as usize) < x.len() { x[j as usize] } else { 0.0 }
        })
        .collect()
}

/// Reflection coefficients (positive k1 for a low-pass spectrum) and the final prediction error.
fn levinson(r: &[f64; 11]) -> ([f64; 10], f64) {
    let mut a = [0f64; 11];
    let mut k = [0f64; 10];
    let mut err = r[0];
    for i in 1..=10 {
        if err <= 0.0 {
            break;
        }
        let mut acc = r[i];
        for j in 1..i {
            acc -= a[j] * r[i - j];
        }
        let ki = (acc / err).clamp(-0.999, 0.999);
        let prev = a;
        a[i] = ki;
        for j in 1..i {
            a[j] = prev[j] - ki * prev[i - j];
        }
        err *= 1.0 - ki * ki;
        k[i - 1] = ki;
    }
    (k, err)
}

/// Best pitch lag and its normalised correlation, from a low-passed copy of the signal.
fn pitch(lp: &[f32], centre: isize, octave: f32) -> (f32, f32) {
    let s = segment(lp, centre - (PITCH_LEN / 2) as isize, PITCH_LEN + MAX_LAG);
    let e0: f64 = s[..PITCH_LEN].iter().map(|v| (*v as f64).powi(2)).sum();
    if e0 <= 1e-12 {
        return (0.0, 0.0);
    }
    let nccf = |lag: usize| -> f32 {
        let (mut c, mut e1) = (0f64, 0f64);
        for n in 0..PITCH_LEN {
            c += s[n] as f64 * s[n + lag] as f64;
            e1 += (s[n + lag] as f64).powi(2);
        }
        if e1 <= 1e-12 { 0.0 } else { (c / (e0 * e1).sqrt()) as f32 }
    };
    let scores: Vec<f32> = (0..=MAX_LAG).map(|l| if l >= MIN_LAG { nccf(l) } else { 0.0 }).collect();
    let mut best = MIN_LAG;
    for l in MIN_LAG..=MAX_LAG {
        if scores[l] > scores[best] {
            best = l;
        }
    }
    // Prefer the shortest period that correlates nearly as well (avoids octave-down errors).
    for div in [3usize, 2] {
        let l = (best as f32 / div as f32).round() as usize;
        if l >= MIN_LAG {
            let local = (l.saturating_sub(2)..=(l + 2).min(MAX_LAG)).max_by(|a, b| scores[*a].total_cmp(&scores[*b])).unwrap();
            if scores[local] > octave * scores[best] {
                best = local;
                break;
            }
        }
    }
    // Refine to a fraction of a sample with a parabola through the peak and its neighbours.
    let lag = if best > MIN_LAG && best < MAX_LAG {
        let (a, b, c) = (scores[best - 1], scores[best], scores[best + 1]);
        let den = a - 2.0 * b + c;
        if den < 0.0 { best as f32 + (0.5 * (a - c) / den).clamp(-0.5, 0.5) } else { best as f32 }
    } else {
        best as f32
    };
    (lag, scores[best])
}

/// Index of the table entry nearest `v`.
fn nearest(len: usize, v: f64, entry: impl Fn(usize) -> f64) -> usize {
    (0..len).min_by(|a, b| (entry(*a) - v).abs().total_cmp(&(entry(*b) - v).abs())).unwrap()
}

/// Frames for 8 kHz speech. One frame per 200 samples.
pub fn analyse(x: &[f32], set: Settings) -> Vec<Frame> {
    // Two one-pole low-passes at about 900 Hz keep formants from confusing the pitch search.
    let mut lp = Vec::with_capacity(x.len());
    let (mut y1, mut y2) = (0f32, 0f32);
    let a = (-2.0 * std::f32::consts::PI * 900.0 / CHIP_RATE).exp();
    for &v in x {
        y1 = (1.0 - a) * v + a * y1;
        y2 = (1.0 - a) * y1 + a * y2;
        lp.push(y2);
    }
    // The signal the spectra are taken from: shaped towards the Speak & Spell's balance.
    let mut xa = x.to_vec();
    if set.high_pass > 0.0 {
        // RBJ biquad high-pass, Q = 0.707.
        let w = 2.0 * std::f32::consts::PI * set.high_pass / CHIP_RATE;
        let alpha = w.sin() / (2.0 * std::f32::consts::FRAC_1_SQRT_2);
        let a0 = 1.0 + alpha;
        let b = [(1.0 + w.cos()) / 2.0 / a0, -(1.0 + w.cos()) / a0, (1.0 + w.cos()) / 2.0 / a0];
        let a = [-2.0 * w.cos() / a0, (1.0 - alpha) / a0];
        let (mut x1, mut x2, mut y1, mut y2) = (0f32, 0f32, 0f32, 0f32);
        for v in xa.iter_mut() {
            let y = b[0] * *v + b[1] * x1 + b[2] * x2 - a[0] * y1 - a[1] * y2;
            (x2, x1, y2, y1) = (x1, *v, y1, y);
            *v = y;
        }
    }
    if set.pre_emphasis != 0.0 {
        for n in (1..xa.len()).rev() {
            xa[n] -= set.pre_emphasis * xa[n - 1];
        }
    }
    let hamming: Vec<f64> = (0..LPC_WIN)
        .map(|i| 0.54 - 0.46 * (2.0 * std::f64::consts::PI * i as f64 / (LPC_WIN - 1) as f64).cos())
        .collect();
    let win_power: f64 = hamming.iter().map(|w| w * w).sum::<f64>() / LPC_WIN as f64;
    let chirp_power: f64 = CHIRP.iter().map(|c| (*c as i8 as f64).powi(2)).sum();
    let cos: Vec<f64> = (0..NFFT).map(|i| (2.0 * std::f64::consts::PI * i as f64 / NFFT as f64).cos()).collect();
    let sin: Vec<f64> = (0..NFFT).map(|i| (2.0 * std::f64::consts::PI * i as f64 / NFFT as f64).sin()).collect();
    // The chirp's power spectrum, floored so its nulls don't blow up the division.
    let chirp: Vec<f64> = CHIRP.iter().map(|c| *c as i8 as f64).collect();
    let mut chirp_spec = power_spectrum(&chirp, &cos, &sin);
    let floor = chirp_spec.iter().cloned().fold(0.0, f64::max) * 0.01;
    chirp_spec.iter_mut().for_each(|v| *v = v.max(floor));

    let n_frames = x.len().div_ceil(FRAME);
    let mut frames = Vec::with_capacity(n_frames);
    for f in 0..n_frames {
        let centre = (f * FRAME) as isize + set.offset;
        let seg = segment(&xa, centre - (LPC_WIN / 2) as isize, LPC_WIN);
        let w: Vec<f64> = seg.iter().zip(&hamming).map(|(s, h)| *s as f64 * h).collect();
        let mut r = [0f64; 11];
        for (lag, rl) in r.iter_mut().enumerate() {
            *rl = (lag..LPC_WIN).map(|n| w[n] * w[n - lag]).sum::<f64>() / LPC_WIN as f64 / win_power;
        }
        // Mean power, in chip output units (full scale = 1.0).
        if r[0] < 1e-9 {
            frames.push(Frame::default());
            continue;
        }
        // A little white-noise correction keeps the filter stable on very clean input.
        r[0] *= 1.0 + 1e-4;
        let (lag, score) = pitch(&lp, centre, set.octave);
        let voiced = score >= set.voicing;
        let (k, err) = if voiced && set.chirp_comp {
            let p = power_spectrum(&w, &cos, &sin);
            let q: Vec<f64> = p.iter().zip(&chirp_spec).map(|(a, c)| a / c / (LPC_WIN as f64 * win_power)).collect();
            let mut rq = autocorr_from_spectrum(&q, &cos);
            rq[0] *= 1.0 + 1e-4;
            let (k, err) = levinson(&rq);
            // Without the chirp's own power, the energy formula below divides by 1.
            (k, err * chirp_power)
        } else {
            levinson(&r)
        };

        // The chip scales its excitation by the energy value before the lattice filter: noise is
        // +/-8E (in 1/2048ths of full scale); the chirp gives (E/8)^2 * sum(chirp^2) / period per
        // sample. Match that to the prediction error.
        let e = if voiced {
            8.0 * 2048.0 * (err * lag as f64 / chirp_power).sqrt()
        } else {
            256.0 * err.sqrt()
        };
        let energy = if e < 0.5 { 0 } else { nearest(15, (e + 0.5).ln(), |i| (ENERGY[i] as f64 + 0.5).ln()).max(1) };
        if energy == 0 {
            frames.push(Frame::default());
            continue;
        }
        let pitch = if voiced { nearest(31, lag as f64, |i| PITCH[i + 1] as f64) + 1 } else { 0 };
        let mut kq = [0u8; 10];
        let n_k = if voiced { 10 } else { 4 };
        for i in 0..n_k {
            // The chip's coefficients have the opposite sign (and 1/512 units).
            let v = -k[i] * 512.0;
            kq[i] = nearest(1 << KBITS[i], v, |j| ktable(i, j) as f64) as u8;
        }
        frames.push(Frame { energy: energy as u8, pitch: pitch as u8, k: kq });
    }
    frames
}

/// Drop silent frames at both ends.
pub fn trim(frames: &[Frame]) -> &[Frame] {
    let start = frames.iter().position(|f| f.energy != 0).unwrap_or(frames.len());
    let end = frames.iter().rposition(|f| f.energy != 0).map_or(start, |i| i + 1);
    &frames[start..end]
}

/// Serialise frames as the chip reads them (fields MSB first, bytes filled LSB first) and add a
/// stop frame.
pub fn pack(frames: &[Frame]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut bit = 0u32;
    let mut put = |v: u32, n: u32| {
        for i in (0..n).rev() {
            if bit == 0 {
                out.push(0u8);
            }
            let last = out.len() - 1;
            out[last] |= (((v >> i) & 1) as u8) << bit;
            bit = (bit + 1) % 8;
        }
    };
    for f in frames {
        put(f.energy as u32, 4);
        if f.energy == 0 {
            continue;
        }
        put(0, 1); // not a repeat
        put(f.pitch as u32, 5);
        let n_k = if f.pitch == 0 { 4 } else { 10 };
        for i in 0..n_k {
            put(f.k[i] as u32, KBITS[i]);
        }
    }
    put(15, 4);
    out
}

/// Read a clip's frames from speech memory (for tests and tools). Repeat frames take the previous
/// frame's coefficients; unvoiced frames have K5-K10 cleared.
pub fn decode(mem: &[u8], addr: usize) -> Vec<Frame> {
    let (mut a, mut bit) = (addr, 0u32);
    let mut get = |n: u32| -> u32 {
        let mut v = 0;
        for _ in 0..n {
            v = (v << 1) | ((mem[a % mem.len()] >> bit) & 1) as u32;
            bit += 1;
            if bit == 8 {
                bit = 0;
                a += 1;
            }
        }
        v
    };
    let mut frames = Vec::new();
    let mut prev_k = [0u8; 10];
    while frames.len() < 1200 {
        let energy = get(4) as u8;
        if energy == 15 {
            break;
        }
        if energy == 0 {
            frames.push(Frame::default());
            continue;
        }
        let repeat = get(1) == 1;
        let pitch = get(5) as u8;
        let mut k = prev_k;
        if !repeat {
            let n_k = if pitch == 0 { 4 } else { 10 };
            for i in 0..n_k {
                k[i] = get(KBITS[i]) as u8;
            }
        }
        prev_k = k;
        if pitch == 0 {
            k[4..].fill(0);
        }
        frames.push(Frame { energy, pitch, k });
    }
    frames
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{rom, tms5100::Tms5100, vsm::Vocabulary};

    /// The chip's output for a clip at 8 kHz, from the SPEAK command until it stops.
    fn render(mem: &[u8], addr: u16) -> Vec<f32> {
        let mut chip = Tms5100::default();
        chip.speak(addr);
        let mut out = Vec::new();
        while !chip.is_idle() && out.len() < 8000 * 10 {
            out.push(chip.next_sample(mem, 1, 1.0) as f32 / 32768.0);
        }
        out
    }

    struct Score {
        frames: usize,
        voicing_agree: f32,
        pitch_err: f32,
        energy_err: f32,
        k_err: [f32; 4],
    }

    /// Re-encode the chip's rendering of every ROM word and compare with the ROM's own frames.
    fn round_trip(set: Settings) -> Score {
        let vocab = Vocabulary::parse(rom::load()).unwrap();
        let (mut n, mut agree, mut voiced_n) = (0usize, 0usize, 0usize);
        let (mut pe, mut ee) = (0f32, 0f32);
        let mut ke = [0f32; 4];
        for w in &vocab.words {
            let original = decode(&vocab.rom, w.addr as usize);
            let ours = analyse(&render(&vocab.rom, w.addr), set);
            // Compare each frame with its neighbours steady, so the chip's glide between frames
            // doesn't count against the encoder.
            for i in 1..original.len().saturating_sub(1).min(ours.len()) {
                let (p, o, q) = (original[i - 1], original[i], original[i + 1]);
                if o.energy == 0 || p.energy == 0 || (p.pitch == 0) != (o.pitch == 0) || p.k[..2] != o.k[..2] || q.energy == 0 {
                    continue;
                }
                let e = ours[i];
                n += 1;
                if (o.pitch == 0) == (e.pitch == 0) {
                    agree += 1;
                }
                ee += (o.energy as f32 - e.energy as f32).abs();
                for j in 0..4 {
                    ke[j] += (o.k[j] as f32 - e.k[j] as f32).abs();
                }
                if o.pitch != 0 && e.pitch != 0 {
                    voiced_n += 1;
                    pe += (o.pitch as f32 - e.pitch as f32).abs();
                }
            }
        }
        let nf = n as f32;
        Score {
            frames: n,
            voicing_agree: agree as f32 / nf,
            pitch_err: pe / voiced_n.max(1) as f32,
            energy_err: ee / nf,
            k_err: ke.map(|v| v / nf),
        }
    }

    #[test]
    fn pack_decode_round_trip() {
        let frames = vec![
            Frame { energy: 9, pitch: 12, k: [3, 30, 7, 15, 1, 2, 3, 4, 5, 6] },
            Frame { energy: 0, ..Frame::default() },
            Frame { energy: 4, pitch: 0, k: [31, 0, 15, 8, 0, 0, 0, 0, 0, 0] },
        ];
        let mut mem = pack(&frames);
        mem.resize(64, 0);
        assert_eq!(decode(&mem, 0), frames);
    }

    #[test]
    fn re_encodes_rom_words() {
        let s = round_trip(Settings::faithful());
        println!(
            "{} steady frames: voicing agrees {:.1}%, mean |error| pitch {:.2}, energy {:.2}, K1-K4 {:?} (table steps)",
            s.frames,
            s.voicing_agree * 100.0,
            s.pitch_err,
            s.energy_err,
            s.k_err
        );
        // Measured with the defaults: 91.5% voicing, pitch 1.11, energy 0.45, K [1.12, 2.00, 0.88,
        // 0.84]. Without the chirp compensation K1-K4 were [1.66, 3.52, 1.45, 1.53].
        assert!(s.voicing_agree > 0.9);
        assert!(s.pitch_err < 1.25);
        assert!(s.energy_err < 0.6);
        assert!(s.k_err[0] < 1.25 && s.k_err[1] < 2.1 && s.k_err[2] < 1.0 && s.k_err[3] < 1.0);
    }

    /// Sweep the analysis offset and voicing threshold. Run with --ignored --nocapture.
    #[test]
    #[ignore]
    fn sweep_settings() {
        for offset in [100, 150, 175, 200, 225] {
            for voicing in [0.35, 0.45, 0.55] {
                let s = round_trip(Settings { offset, voicing, ..Settings::faithful() });
                println!(
                    "offset {offset:4} voicing {voicing:.2}: voiced {:.1}% pitch {:.2} energy {:.2} K {:?}",
                    s.voicing_agree * 100.0,
                    s.pitch_err,
                    s.energy_err,
                    s.k_err
                );
            }
        }
    }
}
