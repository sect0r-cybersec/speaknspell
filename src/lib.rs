use nih_plug::prelude::*;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU8, Ordering};
use std::sync::{Arc, RwLock};

mod editor;
pub mod lpc;
pub mod rom;
pub mod speech;
pub mod tms5100;
pub mod vsm;

use speech::{Resampler, Voice, DISPLAY_LEN};
use vsm::Vocabulary;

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
}

pub struct SpeakNSpell {
    params: Arc<SnsParams>,
    shared: Arc<Shared>,
    voice: Voice,
    resampler: Resampler,
    seen_say_requests: u32,
    pitch_ratio: f32,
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

impl Default for SpeakNSpell {
    fn default() -> Self {
        // The ROM is compiled in, so a parse failure is a build-time mistake.
        let vocab = Arc::new(Vocabulary::parse(rom::load()).expect("embedded VSM is invalid"));
        Self {
            params: Arc::new(SnsParams::default()),
            shared: Arc::new(Shared {
                display: Default::default(),
                speaking: AtomicBool::new(false),
                say_requests: AtomicU32::new(0),
                audition: AtomicI32::new(-1),
                preview_word: AtomicI32::new(-1),
                vocab,
            }),
            voice: Voice::default(),
            resampler: Resampler::new(44100.0),
            seen_say_requests: 0,
            pitch_ratio: 1.0,
        }
    }
}

impl SpeakNSpell {
    fn start_text(&mut self) {
        // The editor holds this lock only briefly; if it is busy, replay the last script.
        if let Ok(text) = self.params.text.try_read() {
            self.voice.script.build(&self.shared.vocab, &text);
        }
        self.voice.start();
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

impl Plugin for SpeakNSpell {
    const NAME: &'static str = "Speak n Spell";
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
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        editor::create(self.params.clone(), self.shared.clone())
    }

    fn initialize(
        &mut self,
        _layout: &AudioIOLayout,
        buffer_config: &BufferConfig,
        _context: &mut impl InitContext<Self>,
    ) -> bool {
        self.resampler = Resampler::new(buffer_config.sample_rate);
        self.seen_say_requests = self.shared.say_requests.load(Ordering::Relaxed);
        true
    }

    fn reset(&mut self) {
        self.voice.stop();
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
        let preview = self.shared.preview_word.swap(-1, Ordering::Relaxed);
        if preview >= 0 {
            if let Some(word) = self.shared.vocab.words.get(preview as usize) {
                self.voice.script.single(word.addr, &word.spelling);
                self.pitch_ratio = 1.0;
                self.voice.start();
            }
        }
        let audition = self.shared.audition.swap(-1, Ordering::Relaxed);
        if audition >= 0 {
            if let Some(&addr) = self.shared.vocab.phrases.get(audition as usize) {
                let label = format_phrase_label(audition as usize + 1);
                self.voice.script.single(addr, &label);
                self.pitch_ratio = 1.0;
                self.voice.start();
            }
        }

        let rom = &self.shared.vocab.rom;
        let mut next_event = context.next_event();
        for (i, channels) in buffer.iter_samples().enumerate() {
            while let Some(event) = next_event {
                if event.timing() > i as u32 {
                    break;
                }
                match event {
                    NoteEvent::NoteOn { note, .. } => {
                        self.pitch_ratio = 2f32.powf((note as f32 - ROOT_NOTE as f32) / 12.0);
                        if let Ok(text) = self.params.text.try_read() {
                            self.voice.script.build(&self.shared.vocab, &text);
                        }
                        self.voice.start();
                    }
                    NoteEvent::Choke { .. } => self.voice.stop(),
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
            let voice = &mut self.voice;
            let s = self.resampler.next(|| voice.next_chip_sample(rom, speed, pitch)) * gain * HEADROOM;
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

impl ClapPlugin for SpeakNSpell {
    const CLAP_ID: &'static str = "personal.speak-n-spell";
    const CLAP_DESCRIPTION: Option<&'static str> =
        Some("TMC0281 LPC speech instrument using a Speak & Spell UK 1978 VSM dump");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::Instrument,
        ClapFeature::Synthesizer,
        ClapFeature::Stereo,
        ClapFeature::Mono,
    ];
}

impl Vst3Plugin for SpeakNSpell {
    const VST3_CLASS_ID: [u8; 16] = *b"SpeakNSpellUK78!";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] =
        &[Vst3SubCategory::Instrument, Vst3SubCategory::Synth];
}

nih_export_clap!(SpeakNSpell);
nih_export_vst3!(SpeakNSpell);
