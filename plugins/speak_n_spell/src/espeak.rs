//! eSpeak NG, statically linked (see build.rs), synthesising British English into a buffer.
//!
//! eSpeak NG keeps global state, so every call goes through one process-wide lock: several
//! plugin instances can share it. Its data is embedded and unpacked once into the user's local
//! app data folder, because eSpeak NG only reads data from disk.

use std::ffi::{c_char, c_int, c_long, c_void, CString};
use std::path::PathBuf;
use std::sync::Mutex;

mod data {
    include!(concat!(env!("OUT_DIR"), "/espeak_data.rs"));
}

// From vendor/espeak-ng/src/include/espeak-ng/espeak_ng.h and speak_lib.h (1.52.0).
type Status = c_int;
const ENS_OK: Status = 0;
const ENOUTPUT_MODE_SYNCHRONOUS: c_int = 0x0001;
const ESPEAK_RATE: c_int = 1;
const ESPEAK_PITCH: c_int = 3;
const ESPEAK_RANGE: c_int = 4;
const POS_CHARACTER: c_int = 1;
const ESPEAK_CHARS_UTF8: u32 = 1;

/// `t_espeak_callback`: samples (NULL at the end), sample count, event list. Non-zero stops.
type SynthCallback = extern "C" fn(*mut i16, c_int, *mut c_void) -> c_int;

extern "C" {
    fn espeak_ng_InitializePath(path: *const c_char);
    fn espeak_ng_Initialize(context: *mut *mut c_void) -> Status;
    fn espeak_ng_InitializeOutput(output_mode: c_int, buffer_length: c_int, device: *const c_char) -> Status;
    fn espeak_ng_GetSampleRate() -> c_int;
    fn espeak_ng_SetVoiceByName(name: *const c_char) -> Status;
    fn espeak_ng_SetParameter(parameter: c_int, value: c_int, relative: c_int) -> Status;
    fn espeak_ng_SetRandSeed(seed: c_long) -> Status;
    fn espeak_SetSynthCallback(callback: SynthCallback);
    fn espeak_ng_Synthesize(
        text: *const c_void,
        size: usize,
        position: u32,
        position_type: c_int,
        end_position: u32,
        flags: u32,
        unique_identifier: *mut u32,
        user_data: *mut c_void,
    ) -> Status;
}

/// Voice settings. The default British English voice matched the ROM's treble best of the ones
/// tried; the pitch brings its average near the ROM speaker's.
pub const VOICE: &str = "en";
pub const PITCH: c_int = 58;
pub const RANGE: c_int = 50;
pub const RATE: c_int = 150;

struct Engine {
    rate: f32,
}

/// `None` until first use; `Some(Err)` if eSpeak NG couldn't start (then words are spelt).
static ENGINE: Mutex<Option<Result<Engine, String>>> = Mutex::new(None);
/// Samples from the callback for the synthesis in progress (only touched under `ENGINE`).
static SAMPLES: Mutex<Vec<i16>> = Mutex::new(Vec::new());

extern "C" fn collect(wav: *mut i16, n: c_int, _events: *mut c_void) -> c_int {
    if !wav.is_null() && n > 0 {
        // Safety: eSpeak NG passes `n` valid samples at `wav` for the duration of the call.
        let s = unsafe { std::slice::from_raw_parts(wav, n as usize) };
        SAMPLES.lock().unwrap_or_else(|e| e.into_inner()).extend_from_slice(s);
    }
    0
}

/// Unpack the data into `<local app data>/Speak n Spell/espeak-ng-<hash>`, once.
fn unpack() -> Result<PathBuf, String> {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    let root = base.join("Speak n Spell").join(format!("espeak-ng-{:016x}", data::HASH));
    let ready = root.join("ready");
    if ready.exists() {
        return Ok(root);
    }
    // Write into a fresh folder, then rename, so a half-written copy is never used.
    let tmp = root.with_extension(format!("tmp{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    for (name, bytes) in data::FILES {
        let p = tmp.join("espeak-ng-data").join(name);
        std::fs::create_dir_all(p.parent().unwrap()).map_err(|e| format!("{}: {e}", p.display()))?;
        std::fs::write(&p, bytes).map_err(|e| format!("{}: {e}", p.display()))?;
    }
    std::fs::write(tmp.join("ready"), b"").map_err(|e| e.to_string())?;
    if std::fs::rename(&tmp, &root).is_err() {
        // Another instance got there first.
        let _ = std::fs::remove_dir_all(&tmp);
        if !ready.exists() {
            return Err(format!("could not create {}", root.display()));
        }
    }
    Ok(root)
}

fn start() -> Result<Engine, String> {
    let root = unpack()?;
    let path = CString::new(root.to_string_lossy().as_bytes()).map_err(|e| e.to_string())?;
    let voice = CString::new(VOICE).unwrap();
    // Safety: plain C calls with valid NUL-terminated strings; serialised by ENGINE's lock.
    unsafe {
        espeak_ng_InitializePath(path.as_ptr());
        let mut ctx: *mut c_void = std::ptr::null_mut();
        let s = espeak_ng_Initialize(&mut ctx);
        if s != ENS_OK {
            return Err(format!("espeak_ng_Initialize failed: {s:#x}"));
        }
        let s = espeak_ng_InitializeOutput(ENOUTPUT_MODE_SYNCHRONOUS, 0, std::ptr::null());
        if s != ENS_OK {
            return Err(format!("espeak_ng_InitializeOutput failed: {s:#x}"));
        }
        let s = espeak_ng_SetVoiceByName(voice.as_ptr());
        if s != ENS_OK {
            return Err(format!("voice {VOICE} not found: {s:#x}"));
        }
        espeak_ng_SetParameter(ESPEAK_RATE, RATE, 0);
        espeak_ng_SetParameter(ESPEAK_PITCH, PITCH, 0);
        espeak_ng_SetParameter(ESPEAK_RANGE, RANGE, 0);
        espeak_SetSynthCallback(collect);
        Ok(Engine { rate: espeak_ng_GetSampleRate() as f32 })
    }
}

/// Speak `text` (UTF-8): mono samples in -1..1 and their sample rate. `None` if eSpeak NG isn't
/// available or the text produced no sound.
pub fn speak(text: &str) -> Option<(Vec<f32>, f32)> {
    let mut engine = ENGINE.lock().unwrap_or_else(|e| e.into_inner());
    let rate = match engine.get_or_insert_with(start) {
        Ok(e) => e.rate,
        Err(_) => return None,
    };
    let c = CString::new(text).ok()?;
    SAMPLES.lock().unwrap_or_else(|e| e.into_inner()).clear();
    // Safety: synchronous mode, so eSpeak NG has finished with `c` when this returns.
    let s = unsafe {
        // Same seed every time: the same word always sounds the same.
        espeak_ng_SetRandSeed(1);
        espeak_ng_Synthesize(
            c.as_ptr() as *const c_void,
            c.as_bytes_with_nul().len(),
            0,
            POS_CHARACTER,
            0,
            ESPEAK_CHARS_UTF8,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    let samples = std::mem::take(&mut *SAMPLES.lock().unwrap_or_else(|e| e.into_inner()));
    if s != ENS_OK || samples.is_empty() {
        return None;
    }
    Some((samples.iter().map(|v| *v as f32 / 32768.0).collect(), rate))
}

/// Why eSpeak NG isn't available, if it failed to start.
pub fn error() -> Option<String> {
    ENGINE.lock().ok()?.as_ref()?.as_ref().err().cloned()
}

#[cfg(test)]
mod tests {
    #[test]
    fn speaks_british_english() {
        let (x, rate) = super::speak("synthesiser").expect(&super::error().unwrap_or_default());
        assert_eq!(rate, 22050.0);
        let secs = x.len() as f32 / rate;
        assert!((0.4..2.0).contains(&secs), "{secs} s");
        let peak = x.iter().fold(0f32, |m, v| m.max(v.abs()));
        assert!(peak > 0.05, "peak {peak}");
        // Its noise isn't repeatable, but the encoded clip should be close: same length, nearly
        // the same frames.
        let (y, _) = super::speak("synthesiser").unwrap();
        let (a, b) = (sns_core::lpc::encode(&x, rate), sns_core::lpc::encode(&y, rate));
        let (fa, fb) = (sns_core::lpc::decode(&a, 0), sns_core::lpc::decode(&b, 0));
        let same = fa.iter().zip(&fb).filter(|(p, q)| p == q).count();
        let worst = fa.iter().zip(&fb).map(|(p, q)| {
            let d = |a: u8, b: u8| (a as i32 - b as i32).abs();
            (0..10).map(|i| d(p.k[i], q.k[i])).max().unwrap().max(d(p.pitch, q.pitch)).max(d(p.energy, q.energy))
        });
        let mut hist = [0usize; 4];
        worst.for_each(|w| hist[(w as usize).min(3)] += 1);
        println!("{} vs {} frames, {same} identical; largest field difference per frame 0/1/2/3+: {hist:?}", fa.len(), fb.len());
        assert_eq!(fa.len(), fb.len());
    }
}

