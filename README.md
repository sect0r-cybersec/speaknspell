# Speak n Spell

A CLAP and VST3 instrument for Windows that emulates the TMC0281 (TMS5100) LPC speech chip from
the 1978 UK Speak & Spell, using a dump of the toy's voice ROMs.

![Speak n Spell plugin](docs/screenshot.png)

- Type a phrase. Words in the ROM (236 of them) are spoken whole. Anything else is spelt out
  letter by letter, as the toy does it. `#1` to `#39` insert the ROM's phrase clips.
- A MIDI note plays the whole phrase. Note 60 (C5 in FL Studio, C3 in Ableton) is the original
  pitch, and other notes transpose it.
- The knobs are Gain, Speed and Pitch. Speed and pitch are independent of each other.
- Drag the bottom-right corner to resize the window.

## ROMs

The ROMs aren't included. Dump your own unit's two voice ROMs into `roms/`:

| File | SHA1 |
|---|---|
| `roms/cd2303` | `b68c3120a63a61db474feb5d71a6e5dd67910d80` |
| `roms/cd2304` | `c13c95ad15f1923a4841f66504e0f22646e71d99` |

## Build and install

```powershell
cargo xtask bundle speak_n_spell --release
```

Then double-click `installer\Install.cmd`. It installs to `Common Files\CLAP` and
`Common Files\VST3`, after a Windows admin prompt. `Install (current user).cmd` needs no admin.

## Credits

The chip emulation is ported from MAME's `tms5110` (BSD-3-Clause). See
[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md). It is built with
[nih-plug](https://github.com/robbert-vdh/nih-plug) (ISC). The VST3 bindings are GPLv3.

This is an unofficial fan project, not affiliated with Texas Instruments. Speak & Spell is their
trademark.
