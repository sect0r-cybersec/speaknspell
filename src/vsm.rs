//! Parser for the Speak & Spell (UK, 1978) voice synthesis memory (VSM): TMS6100-style ROMs
//! CD2303 (0x0000-0x3FFF) and CD2304 (0x4000-0x7FFF).
//!
//! Layout, worked out from the dump itself:
//! - 0x00..0x04: word counts for the four difficulty levels (54, 54, 64, 64).
//! - 0x04..0x0C: four little-endian pointers to each level's word-pointer table.
//! - 0x0C..0x82: 59 little-endian pointers to stand-alone clips. Entries 0-25 are the letters A-Z
//!   (Z points at 0x7E81, a clip patched in at the end of the second ROM). Entries 26-58 are phrases.
//! - 0x025A..0x051C: six more phrase clips that are not in that table but are referenced from word
//!   entries (homophone hints).
//! - Word entry: one byte per letter (bits 0-4 = letter, A = 0; bit 6 = last letter; bit 7 =
//!   syllable start), then little-endian speech pointers, terminated by 0x0001. The first pointer
//!   is the word itself; extra pointers are homophone hints ("... as in ...").

pub const ROM_SIZE: usize = 0x8000;

/// The six phrase clips that live between the pointer tables and the clip table.
const EXTRA_PHRASES: [u16; 6] = [0x025A, 0x02D4, 0x03AF, 0x03EE, 0x0453, 0x04C1];

pub struct Word {
    /// Upper-case ASCII spelling.
    pub spelling: Vec<u8>,
    /// Address of the word's own speech data.
    pub addr: u16,
}

pub struct Vocabulary {
    pub rom: Vec<u8>,
    /// Speech addresses for A..Z.
    pub letters: [u16; 26],
    /// Phrase clips, exposed as #1..#N.
    pub phrases: Vec<u16>,
    /// All words, sorted by spelling for binary search.
    pub words: Vec<Word>,
    /// The ROM's four word lists, in ROM order, as indices into `words`.
    pub lists: Vec<Vec<usize>>,
}

#[derive(Debug)]
pub enum VsmError {
    WrongSize(usize),
    Malformed(&'static str),
}

impl std::fmt::Display for VsmError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            VsmError::WrongSize(n) => write!(f, "expected 32768 bytes of VSM data, got {n}"),
            VsmError::Malformed(m) => write!(f, "malformed VSM: {m}"),
        }
    }
}

impl Vocabulary {
    pub fn parse(rom: Vec<u8>) -> Result<Self, VsmError> {
        if rom.len() != ROM_SIZE {
            return Err(VsmError::WrongSize(rom.len()));
        }
        let w = |a: usize| -> u16 { rom[a] as u16 | (rom[a + 1] as u16) << 8 };

        let mut letters = [0u16; 26];
        for (i, l) in letters.iter_mut().enumerate() {
            *l = w(0x0C + 2 * i);
        }
        let mut phrases: Vec<u16> = (26..59).map(|i| w(0x0C + 2 * i)).collect();
        phrases.extend_from_slice(&EXTRA_PHRASES);

        let mut words = Vec::new();
        let mut list_spellings: Vec<Vec<Vec<u8>>> = vec![Vec::new(); 4];
        for level in 0..4 {
            let count = rom[level] as usize;
            let table = w(4 + 2 * level) as usize;
            for i in 0..count {
                let mut a = w(table + 2 * i) as usize;
                let mut spelling = Vec::new();
                loop {
                    let b = *rom.get(a).ok_or(VsmError::Malformed("word runs off ROM"))?;
                    a += 1;
                    let l = b & 0x1F;
                    if l >= 26 || spelling.len() > 16 {
                        return Err(VsmError::Malformed("bad letter code"));
                    }
                    spelling.push(b'A' + l);
                    if b & 0x40 != 0 {
                        break;
                    }
                }
                let addr = w(a);
                if addr == 1 || addr as usize >= ROM_SIZE {
                    return Err(VsmError::Malformed("bad speech pointer"));
                }
                list_spellings[level].push(spelling.clone());
                words.push(Word { spelling, addr });
            }
        }
        words.sort_by(|a, b| a.spelling.cmp(&b.spelling));
        words.dedup_by(|a, b| a.spelling == b.spelling);

        let lists = list_spellings
            .iter()
            .map(|l| {
                l.iter()
                    .filter_map(|sp| words.binary_search_by(|w| w.spelling.cmp(sp)).ok())
                    .collect()
            })
            .collect();

        Ok(Self { rom, letters, phrases, words, lists })
    }

    /// Case-insensitive lookup without allocating (safe on the audio thread).
    pub fn find_word(&self, token: &[u8]) -> Option<u16> {
        self.words
            .binary_search_by(|w| {
                let a = w.spelling.iter();
                let b = token.iter().map(|c| c.to_ascii_uppercase());
                a.copied().cmp(b)
            })
            .ok()
            .map(|i| self.words[i].addr)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_uk_vsm() {
        let v = Vocabulary::parse(crate::rom::load()).unwrap();
        assert_eq!(v.words.len(), 236);
        assert_eq!(v.letters[25], 0x7E81);
        assert_eq!(v.phrases.len(), 39);
        assert_eq!(v.find_word(b"colour"), Some(0x1966));
        assert_eq!(v.find_word(b"COLOR"), None);
        let sizes: Vec<usize> = v.lists.iter().map(|l| l.len()).collect();
        assert_eq!(sizes, vec![54, 54, 64, 64]);
        assert_eq!(v.words[v.lists[0][0]].spelling, b"COLOUR");
        assert_eq!(v.words[v.lists[3][63]].spelling, b"YACHT");
    }
}
