//! Speak n Spell: the 1978 UK Speak & Spell's own words, and any other word synthesised by
//! eSpeak NG and re-encoded for its TMC0281 speech chip.

use nih_plug::prelude::*;
use sns_core::{Edition, SpeakNSpell};

pub mod espeak;

pub struct AnyWord;

impl Edition for AnyWord {
    const NAME: &'static str = "Speak n Spell";
    const CLAP_ID: &'static str = "personal.speak-n-spell-tts";
    const DESCRIPTION: &'static str = "TMC0281 LPC speech instrument: the Speak & Spell UK 1978 voice, saying any word";
    const VST3_CLASS_ID: [u8; 16] = *b"SpeakNSpellTTS!!";
    const TAGLINE: &'static str = "UK 1978 · ANY WORD";
    const SYNTHESISES: bool = true;

    fn speak(word: &str) -> Option<(Vec<f32>, f32)> {
        espeak::speak(word)
    }
}

type Plugin = SpeakNSpell<AnyWord>;

nih_export_clap!(Plugin);
nih_export_vst3!(Plugin);
