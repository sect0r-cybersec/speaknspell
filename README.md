# Speak n Spell

A CLAP and VST3 instrument for Windows that emulates the TMC0281 (TMS5100) LPC speech chip from
the 1978 UK Speak & Spell, using a dump of the toy's voice ROMs.

![Speak n Spell plugin](docs/screenshot.png)

- Type a phrase. Words in the ROM (236 of them) are spoken whole. Anything else is spelt out
  letter by letter, as the toy does it. `#1` to `#39` insert the ROM's phrase clips.
- Click the speaker grille (left of the display) for every word in the ROM, A to Z in letter-range
  tabs. Clicking a word adds it to the end of the phrase and speaks it. Delete Word and Clear
  edit the phrase.
- A MIDI note plays the whole phrase. Note 60 (C5 in FL Studio, C3 in Ableton) is the original
  pitch, and other notes transpose it.
- The knobs are Gain, Speed, Pitch and Formant, and each one works independently of the others.
  Ctrl-click or double-click a knob to reset it.
- To change the window size, click SIZE (75 to 150%) or drag the bottom-right corner.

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

Then run the install script for your platform. Both formats go to the standard folders by default.

```powershell
.\install.ps1                      # Windows, all users (admin prompt)
.\install.ps1 -Format CLAP -PerUser
.\install.ps1 -Vst3Dir D:\Plugins  # pick your own folder
```

```bash
./install.sh                        # macOS / Linux, system folders (sudo)
./install.sh --format vst3 --user
./install.sh --clap-dir ~/plugins   # pick your own folder
```

Add `-Uninstall` / `--uninstall` to remove it, or `-DryRun` / `--dry-run` to see what it would do.

## Credits

The chip emulation is ported from MAME's `tms5110` (BSD-3-Clause). See
[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md). It is built with
[nih-plug](https://github.com/robbert-vdh/nih-plug) (ISC). The VST3 bindings are GPLv3.
`vendor/nih_plug_egui` holds a patched copy that fixes resizing on scaled displays and keyboard
input on Windows; see its README.

This is an unofficial fan project, not affiliated with Texas Instruments. Speak & Spell is their
trademark.
