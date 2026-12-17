# Speak n Spell

CLAP and VST3 instruments for Windows that emulate the TMC0281 (TMS5100) LPC speech chip from
the 1978 UK Speak & Spell, using a dump of the toy's voice ROMs. There are two plugins:

- **Speak n Spell Classic** says the ROM's 236 words and spells out anything else letter by
  letter, as the toy does. It keeps the plugin IDs from before the split, so existing projects
  open it.
- **Speak n Spell** says the ROM's words the same way and synthesises any other word (numbers
  too): speech from eSpeak NG's British English voice is re-encoded into the chip's own LPC frames
  and played by the same emulated chip. The first time it runs, it unpacks eSpeak NG's voice data
  (about 0.9 MB) into `%LOCALAPPDATA%\Speak n Spell`.

![Speak n Spell plugin](docs/screenshot.png)

- Type a phrase. Words in the ROM (236 of them) are spoken whole. `#1` to `#39` insert the ROM's
  phrase clips.
- Click the speaker grille (left of the display) for every word in the ROM, A to Z in letter-range
  tabs. Clicking a word adds it to the end of the phrase and speaks it. Delete Word and Clear
  edit the phrase.
- A MIDI note plays the whole phrase. Note 60 (C5 in FL Studio, C3 in Ableton) is the original
  pitch, and other notes transpose it.
- The knobs are Gain, Speed, Pitch and Formant, and each one works independently of the others.
  Ctrl-click or double-click a knob to reset it.
- To change the window size, click SIZE (75 to 150%) or drag the bottom-right corner. Dragging
  keeps the proportions.

## How new words are made

`src/lpc.rs` analyses speech in 25 ms frames: autocorrelation and Levinson-Durbin for the 10
reflection coefficients, a normalised cross-correlation search for pitch and voicing, and the
prediction error for the excitation level, all snapped to the chip's tables. Voiced spectra are
divided by the spectrum of the chip's chirp excitation first, because the chip colours them with
it again on playback. A test re-encodes the chip's own rendering of every ROM word and checks the
frames come back close to the ROM's.

eSpeak NG's voice was chosen and the shaping set by comparing average spectra, pitch and level
against the ROM: a 400 Hz high-pass before analysis, each word scaled to the ROM's level, and
eSpeak's pitch raised slightly. A word can sound very slightly different from one render to the
next, because eSpeak NG's pitch flutter carries on from the previous word.

To hear the encoder on any recording: `cargo run --release --example encode_wav -- in.wav out.wav`.
To render a phrase as the plugin would: `cargo run --release -p speak_n_spell --example say --
"any words" out.wav`.

## ROMs

The ROMs aren't included. Dump your own unit's two voice ROMs into `roms/`:

| File | SHA1 |
|---|---|
| `roms/cd2303` | `b68c3120a63a61db474feb5d71a6e5dd67910d80` |
| `roms/cd2304` | `c13c95ad15f1923a4841f66504e0f22646e71d99` |

## Build and install

You need Rust, CMake and a C compiler (Visual Studio's on Windows). eSpeak NG is a git submodule:
clone with `--recurse-submodules`, or run `git submodule update --init` in an existing clone.

```powershell
cargo xtask bundle -p speak_n_spell_classic -p speak_n_spell --release
```

Then run the install script for your platform. Both plugins in both formats go to the standard
folders by default.

```powershell
.\install.ps1                      # Windows, all users (admin prompt)
.\install.ps1 -Plugin Classic      # one plugin: Classic or SpeakNSpell
.\install.ps1 -Format CLAP -PerUser
.\install.ps1 -Vst3Dir D:\Plugins  # pick your own folder
```

```bash
./install.sh                        # macOS / Linux, system folders (sudo)
./install.sh --plugin classic       # one plugin: classic or speak-n-spell
./install.sh --format vst3 --user
./install.sh --clap-dir ~/plugins   # pick your own folder
```

The code is a workspace: `sns_core` (the repository root: chip, ROM, encoder, editor) and one
small crate per plugin under `plugins/`.

Add `-Uninstall` / `--uninstall` to remove it, or `-DryRun` / `--dry-run` to see what it would do.

## Credits

The chip emulation is ported from MAME's `tms5110` (BSD-3-Clause). See
[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md). It is built with
[nih-plug](https://github.com/robbert-vdh/nih-plug) (ISC). The VST3 bindings are GPLv3.
`vendor/nih_plug_egui` holds a patched copy that fixes resizing on scaled displays and keyboard
input on Windows; see its README.

This is an unofficial fan project, not affiliated with Texas Instruments. Speak & Spell is their
trademark.
