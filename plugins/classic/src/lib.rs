//! Speak n Spell Classic: the 1978 UK Speak & Spell's 236 words, spelling out anything else.

use nih_plug::prelude::*;
use sns_core::{Edition, SpeakNSpell};

pub struct Classic;

impl Edition for Classic {
    const NAME: &'static str = "Speak n Spell Classic";
    // The IDs the plugin had before the split, so existing projects open it as Classic.
    const CLAP_ID: &'static str = "personal.speak-n-spell";
    const DESCRIPTION: &'static str = "TMC0281 LPC speech instrument using a Speak & Spell UK 1978 VSM dump";
    const VST3_CLASS_ID: [u8; 16] = *b"SpeakNSpellUK78!";
    const TAGLINE: &'static str = "UK 1978 · 236 WORDS";
    const SYNTHESISES: bool = false;

    fn speak(_word: &str) -> Option<(Vec<f32>, f32)> {
        None
    }
}

type Plugin = SpeakNSpell<Classic>;

nih_export_clap!(Plugin);
nih_export_vst3!(Plugin);
