//! The VSM dump is embedded at build time from `roms/` (git-ignored, never committed).

const CD2303: &[u8] = include_bytes!("../roms/cd2303");
const CD2304: &[u8] = include_bytes!("../roms/cd2304");

pub fn load() -> Vec<u8> {
    let mut v = Vec::with_capacity(CD2303.len() + CD2304.len());
    v.extend_from_slice(CD2303);
    v.extend_from_slice(CD2304);
    v
}
