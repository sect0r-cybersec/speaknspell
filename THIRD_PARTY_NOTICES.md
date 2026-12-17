# Third-party notices

## Wear texture

`assets/wear.png` and `assets/wear.bin` are made from "Black Grunge Dust Speckle Texture" by
OpenClipart, via https://freesvg.org/black-grunge-dust-speckle-texture, released under
CC0 1.0 (public domain). `tools/make_wear_mask.py` crops it and converts it to a mask.

## eSpeak NG

The Speak n Spell plugin (not Classic) statically links eSpeak NG 1.52.0 from
https://github.com/espeak-ng/espeak-ng (`vendor/espeak-ng`, a git submodule) and embeds its
compiled British English voice data. eSpeak NG is released under the GNU General Public License
version 3 or later (`vendor/espeak-ng/COPYING`). Its UCD Tools library (`src/ucd-tools`) is also
GPLv3 or later, with Unicode data files under the Unicode Terms of Use
(`vendor/espeak-ng/COPYING.UCD`).

## nih_plug_egui

`vendor/nih_plug_egui` is a modified copy of nih-plug's `nih_plug_egui`, Copyright (c) 2022-2024
Robbert van der Helm, under the ISC licence in `vendor/nih_plug_egui/LICENSE`.

## MAME TMS5110 emulation

`src/tms5100.rs` is a port of MAME's `src/devices/sound/tms5110.cpp` (copyright-holders: Frank
Palazzolo, Jarek Burczynski, Aaron Giles, Jonathan Gevaryahu, Couriersud) and its coefficient tables
in `tms5110r.hxx` (copyright-holders: Frank Palazzolo, Couriersud, Jonathan Gevaryahu), used under
the BSD-3-Clause licence:

```
Copyright the MAME tms5110 copyright-holders listed above

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are
met:

1. Redistributions of source code must retain the above copyright
   notice, this list of conditions and the following disclaimer.

2. Redistributions in binary form must reproduce the above copyright
   notice, this list of conditions and the following disclaimer in the
   documentation and/or other materials provided with the distribution.

3. Neither the name of the copyright holder nor the names of its
   contributors may be used to endorse or promote products derived from
   this software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS
IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED
TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A
PARTICULAR PURPOSE ARE DISCLAIMED.  IN NO EVENT SHALL THE COPYRIGHT
HOLDER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED
TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR
PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF
LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING
NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS
SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
```
