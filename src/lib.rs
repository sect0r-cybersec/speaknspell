//! Shared core of the Speak n Spell plugins. Each plugin crate supplies an [`Edition`] and exports
//! `SpeakNSpell<ItsEdition>`.

use nih_plug::prelude::*;
use std::collections::HashMap;
use std::marker::PhantomData;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, RwLock};

mod editor;
pub mod lpc;
pub mod rom;
pub mod speech;
pub mod tms5100;
pub mod vsm;

use speech::{Program, Resampler, Voice, DISPLAY_LEN};
use vsm::Vocabulary;

/// What differs between the plugins built on this core.
pub trait Edition: 'static + Send + Sync {
    const NAME: &'static str;
    const CLAP_ID: &'static str;
    const DESCRIPTION: &'static str;
    const VST3_CLASS_ID: [u8; 16];
    /// Second line of the small print in the footer.
    const TAGLINE: &'static str;
    /// Whether `speak` makes words; if not, words the ROM doesn't have are spelt out letter by
    /// letter, as the toy does.
    const SYNTHESISES: bool;
    /// Speech audio for a word the ROM doesn't have: mono samples and their sample rate. `None`
    /// spells the word out. Called on the background thread, never the audio thread.
    fn speak(word: &str) -> Option<(Vec<f32>, f32)>;
}

/// MIDI note that plays at the recorded pitch.
pub const ROOT_NOTE: u8 = 60;
/// The chip clips at full scale and the resampler overshoots slightly, so leave 6 dB headroom.
const HEADROOM: f32 = 0.5;

/// State shared between the audio thread and the editor.
pub struct Shared {
    pub display: [AtomicU8; DISPLAY_LEN],
    pub speaking: AtomicBool,
    /// Incremented by the editor's SAY IT button.
    pub say_requests: AtomicU32,
    /// Phrase index to audition (0-based), or -1.
    pub audition: AtomicI32,
    /// Word to preview (index into `vocab.words`), or -1.
    pub preview_word: AtomicI32,
    pub vocab: Arc<Vocabulary>,
    /// Number of the latest text sent for building; a program for it is ready once
    /// `ready.generation` matches.
    pub text_generation: AtomicU32,
    handover: Mutex<Handover>,
}

/// Programs passing between the background thread and the audio thread. The audio thread swaps a
/// `ready` program for its current one and leaves the old one in `retired`, so all freeing
/// happens on the background thread.
#[derive(Default)]
struct Handover {
    ready: Option<Box<Program>>,
    retired: Option<Box<Program>>,
}

/// Background work: build the program for this text.
pub struct Render {
    text: String,
    generation: u32,
}

/// How long a trigger waits for the program of newly changed text before playing the old one.
const MAX_WAIT_S: f32 = 1.0;

pub struct SpeakNSpell<E: Edition> {
    params: Arc<SnsParams>,
    shared: Arc<Shared>,
    program: Box<Program>,
    voice: Voice,
    resampler: Resampler,
    seen_say_requests: u32,
    pitch_ratio: f32,
    sample_rate: f32,
    /// Samples left to wait for a program before starting anyway; 0 when nothing is waiting.
    start_pending: u32,
    _edition: PhantomData<E>,
}

#[derive(Params)]
pub struct SnsParams {
    #[persist = "editor-state"]
    editor_state: Arc<nih_plug_egui::EguiState>,

    /// The phrase typed into the text box.
    #[persist = "text"]
    pub text: Arc<RwLock<String>>,

    #[id = "gain"]
    pub gain: FloatParam,
    #[id = "speed"]
    pub speed: FloatParam,
    #[id = "pitch"]
    pub pitch: FloatParam,
    #[id = "formant"]
    pub formant: FloatParam,
}

impl Default for SnsParams {
    fn default() -> Self {
        Self {
            editor_state: editor::default_state(),
            text: Arc::new(RwLock::new(String::from("colour honour"))),
            gain: FloatParam::new(
                "Gain",
                util::db_to_gain(0.0),
                FloatRange::Skewed {
                    min: util::db_to_gain(-24.0),
                    max: util::db_to_gain(12.0),
                    factor: FloatRange::gain_skew_factor(-24.0, 12.0),
                },
            )
            .with_smoother(SmoothingStyle::Logarithmic(30.0))
            .with_unit(" dB")
            .with_value_to_string(formatters::v2s_f32_gain_to_db(1))
            .with_string_to_value(formatters::s2v_f32_gain_to_db()),
            speed: FloatParam::new(
                "Speed",
                1.0,
                FloatRange::Skewed { min: 0.5, max: 2.0, factor: FloatRange::skew_factor(-1.0) },
            )
            .with_unit("x")
            .with_value_to_string(formatters::v2s_f32_rounded(2)),
            formant: FloatParam::new("Formant", 0.0, FloatRange::Linear { min: -12.0, max: 12.0 })
                .with_step_size(0.1)
                .with_unit(" st")
                .with_value_to_string(formatters::v2s_f32_rounded(1)),
            pitch: FloatParam::new("Pitch", 0.0, FloatRange::Linear { min: -12.0, max: 12.0 })
                .with_step_size(0.1)
                .with_unit(" st")
                .with_value_to_string(formatters::v2s_f32_rounded(1)),
        }
    }
}

impl<E: Edition> Default for SpeakNSpell<E> {
    fn default() -> Self {
        // The ROM is compiled in, so a parse failure is a build-time mistake.
        let vocab = Arc::new(Vocabulary::parse(rom::load()).expect("embedded VSM is invalid"));
        let program = Box::new(Program::build(&vocab, "", 0, None));
        Self {
            params: Arc::new(SnsParams::default()),
            shared: Arc::new(Shared {
                display: Default::default(),
                speaking: AtomicBool::new(false),
                say_requests: AtomicU32::new(0),
                audition: AtomicI32::new(-1),
                preview_word: AtomicI32::new(-1),
                vocab,
                text_generation: AtomicU32::new(0),
                handover: Mutex::new(Handover::default()),
            }),
            program,
            voice: Voice::default(),
            resampler: Resampler::new(44100.0),
            seen_say_requests: 0,
            pitch_ratio: 1.0,
            sample_rate: 44100.0,
            start_pending: 0,
            _edition: PhantomData,
        }
    }
}

impl Shared {
    /// A task that builds the program for `text`, superseding any earlier text.
    fn render(&self, text: String) -> Render {
        let generation = self.text_generation.fetch_add(1, Ordering::AcqRel) + 1;
        Render { text, generation }
    }
}

impl<E: Edition> SpeakNSpell<E> {
    /// Take the newest built program, if there is one and the lock is free. Never frees memory.
    fn collect_program(&mut self) {
        let Ok(mut h) = self.shared.handover.try_lock() else { return };
        if let Some(p) = h.ready.take() {
            debug_assert!(h.retired.is_none());
            h.retired = Some(std::mem::replace(&mut self.program, p));
        }
    }

    /// Start the phrase, waiting briefly if the text has changed and its program isn't built yet.
    fn start_text(&mut self) {
        self.start_pending = (MAX_WAIT_S * self.sample_rate) as u32;
        self.try_start_text();
    }

    fn try_start_text(&mut self) {
        if self.start_pending == 0 {
            return;
        }
        if self.program.generation != self.shared.text_generation.load(Ordering::Acquire) {
            self.collect_program();
        }
        let current = self.program.generation == self.shared.text_generation.load(Ordering::Acquire);
        if current || self.start_pending == 1 {
            self.start_pending = 0;
            self.voice.script.clone_from(&self.program.script);
            self.voice.start();
        }
    }

    fn publish_display(&self) {
        let blank = [b' '; DISPLAY_LEN];
        let d = self.voice.display().unwrap_or(&blank);
        for (slot, c) in self.shared.display.iter().zip(d.iter()) {
            slot.store(*c, Ordering::Relaxed);
        }
        self.shared.speaking.store(self.voice.is_active(), Ordering::Relaxed);
    }
}

impl<E: Edition> Plugin for SpeakNSpell<E> {
    const NAME: &'static str = E::NAME;
    const VENDOR: &'static str = "Personal";
    const URL: &'static str = "";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[
        AudioIOLayout {
            main_input_channels: None,
            main_output_channels: NonZeroU32::new(2),
            ..AudioIOLayout::const_default()
        },
        AudioIOLayout {
            main_input_channels: None,
            main_output_channels: NonZeroU32::new(1),
            ..AudioIOLayout::const_default()
        },
    ];

    const MIDI_INPUT: MidiConfig = MidiConfig::Basic;
    const SAMPLE_ACCURATE_AUTOMATION: bool = true;

    type SysExMessage = ();
    type BackgroundTask = Render;

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn task_executor(&mut self) -> TaskExecutor<Self> {
        let shared = self.shared.clone();
        // Encoded clips by word, so retyping a phrase only synthesises its new words.
        let cache: Mutex<HashMap<String, Option<Vec<u8>>>> = Mutex::new(HashMap::new());
        Box::new(move |task: Render| {
            // A newer text has been sent: skip straight to it.
            if task.generation != shared.text_generation.load(Ordering::Acquire) {
                return;
            }
            let synth = |word: &str| -> Option<Vec<u8>> {
                let mut cache = cache.lock().unwrap_or_else(|e| e.into_inner());
                if cache.len() > 2000 {
                    cache.clear();
                }
                cache
                    .entry(word.to_string())
                    .or_insert_with(|| E::speak(word).map(|(samples, rate)| lpc::encode(&samples, rate)))
                    .clone()
            };
            let synth_ref: Option<&dyn Fn(&str) -> Option<Vec<u8>>> = if E::SYNTHESISES { Some(&synth) } else { None };
            let program = Box::new(Program::build(&shared.vocab, &task.text, task.generation, synth_ref));
            let mut h = shared.handover.lock().unwrap_or_else(|e| e.into_inner());
            h.retired = None;
            h.ready = Some(program);
        })
    }

    fn editor(&mut self, async_executor: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        let shared = self.shared.clone();
        let render = move |text: String| async_executor.execute_background(shared.render(text));
        editor::create(self.params.clone(), self.shared.clone(), E::NAME, E::TAGLINE, Arc::new(render))
    }

    fn initialize(
        &mut self,
        _layout: &AudioIOLayout,
        buffer_config: &BufferConfig,
        context: &mut impl InitContext<Self>,
    ) -> bool {
        self.resampler = Resampler::new(buffer_config.sample_rate);
        self.sample_rate = buffer_config.sample_rate;
        self.seen_say_requests = self.shared.say_requests.load(Ordering::Relaxed);
        // Also runs after the host restores state, so the saved phrase is ready before any note.
        // `execute` runs the task here and now.
        let text = self.params.text.read().map(|t| t.clone()).unwrap_or_default();
        context.execute(self.shared.render(text));
        self.collect_program();
        true
    }

    fn reset(&mut self) {
        self.voice.stop();
        self.start_pending = 0;
        self.resampler.reset();
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        _aux: &mut AuxiliaryBuffers,
        context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        let requests = self.shared.say_requests.load(Ordering::Relaxed);
        if requests != self.seen_say_requests {
            self.seen_say_requests = requests;
            self.pitch_ratio = 1.0;
            self.start_text();
        }
        self.try_start_text();
        let preview = self.shared.preview_word.swap(-1, Ordering::Relaxed);
        if preview >= 0 {
            if let Some(word) = self.shared.vocab.words.get(preview as usize) {
                self.voice.script.single(word.addr, &word.spelling);
                self.pitch_ratio = 1.0;
                self.start_pending = 0;
                self.voice.start();
            }
        }
        let audition = self.shared.audition.swap(-1, Ordering::Relaxed);
        if audition >= 0 {
            if let Some(&addr) = self.shared.vocab.phrases.get(audition as usize) {
                let label = format_phrase_label(audition as usize + 1);
                self.voice.script.single(addr, &label);
                self.pitch_ratio = 1.0;
                self.start_pending = 0;
                self.voice.start();
            }
        }

        let mut next_event = context.next_event();
        for (i, channels) in buffer.iter_samples().enumerate() {
            while let Some(event) = next_event {
                if event.timing() > i as u32 {
                    break;
                }
                match event {
                    NoteEvent::NoteOn { note, .. } => {
                        self.pitch_ratio = 2f32.powf((note as f32 - ROOT_NOTE as f32) / 12.0);
                        self.start_text();
                    }
                    NoteEvent::Choke { .. } => {
                        self.start_pending = 0;
                        self.voice.stop();
                    }
                    _ => {}
                }
                next_event = context.next_event();
            }

            let gain = self.params.gain.smoothed.next();
            // Formant shift runs the chip faster or slower (moving its formants) and divides
            // speed and pitch by the same factor, so only the formants change.
            let formant = 2f32.powf(self.params.formant.smoothed.next() / 12.0);
            self.resampler.set_rate_scale(formant);
            let speed = self.params.speed.smoothed.next() / formant;
            let pitch = self.pitch_ratio * 2f32.powf(self.params.pitch.smoothed.next() / 12.0) / formant;
            if self.start_pending > 1 {
                self.start_pending -= 1;
            }
            let (voice, mem) = (&mut self.voice, &self.program.mem);
            let s = self.resampler.next(|| voice.next_chip_sample(mem, speed, pitch)) * gain * HEADROOM;
            for sample in channels {
                *sample = s;
            }
        }

        self.publish_display();
        ProcessStatus::Normal
    }
}

/// "PHRASE 12" style label without allocating.
pub fn format_phrase_label(n: usize) -> [u8; 9] {
    let mut l = *b"PHRASE   ";
    if n >= 10 {
        l[7] = b'0' + (n / 10 % 10) as u8;
        l[8] = b'0' + (n % 10) as u8;
    } else {
        l[7] = b'0' + n as u8;
    }
    l
}

impl<E: Edition> ClapPlugin for SpeakNSpell<E> {
    const CLAP_ID: &'static str = E::CLAP_ID;
    const CLAP_DESCRIPTION: Option<&'static str> = Some(E::DESCRIPTION);
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::Instrument,
        ClapFeature::Synthesizer,
        ClapFeature::Stereo,
        ClapFeature::Mono,
    ];
}

impl<E: Edition> Vst3Plugin for SpeakNSpell<E> {
    const VST3_CLASS_ID: [u8; 16] = E::VST3_CLASS_ID;
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] =
        &[Vst3SubCategory::Instrument, Vst3SubCategory::Synth];
}
