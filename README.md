# Speak n Spell

A CLAP and VST3 instrument that speaks with the voice of a 1978 UK Speak & Spell. It emulates the
TMC0281 (TMS5100) LPC speech chip and plays words straight from your own dump of the two UK voice
ROMs (CD2303 and CD2304).

## How it plays

- Type into the text box. Words in the ROM (236 of them, for example COLOUR, HONOUR, BUTCHER) are
  spoken whole. Any other word is spelt out letter by letter, as the toy does it.
- `#1` to `#39` insert the phrase clips. Click a chip to hear it; right-click to add it to the text.
  The phrases are numbered, not named, because no public map of the ROM's phrase table exists.
- A MIDI note-on speaks the whole text from the start. Note 60 plays at the original pitch; other
  notes transpose it. SAY IT (or Enter in the text box) does the same at the original pitch.
- Knobs: Gain (-24 to +12 dB), Speed (0.5x to 2x, keeps pitch), Pitch (+/-12 semitones, keeps
  speed). Drag to adjust, Shift-drag for fine control, double-click to reset.

## Build

The ROMs are compiled in and are git-ignored. Put them in `roms/` first:

```
roms/cd2303   SHA1 b68c3120a63a61db474feb5d71a6e5dd67910d80
roms/cd2304   SHA1 c13c95ad15f1923a4841f66504e0f22646e71d99
```

Then:

```
cargo xtask bundle speak_n_spell --release
```

This builds `target/bundled/Speak n Spell.clap` and `Speak n Spell.vst3`. Copy them into
`C:\Program Files\Common Files\CLAP` and `C:\Program Files\Common Files\VST3`.

## Accuracy

`src/tms5100.rs` ports MAME's `tms5110.cpp` with the TMC0281 tables from `tms5110r.hxx`
(BSD-3-Clause). With Speed at 1.0 and Pitch at 0, the chip output is sample-identical to an
independent Python port of the same MAME code, for all 301 clips. Speed and pitch are additions
that are not in the hardware.

## Licences

nih-plug is ISC. The VST3 bindings are GPLv3, so VST3 builds fall under the GPL. That is fine
for personal use.
