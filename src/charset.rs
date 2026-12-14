//! Character set glyphs. A built-in, original 8x8 font is always available
//! (letters from the public-domain font8x8, graphics drawn procedurally).
//! For pixel-exact output you can load a real C64 `chargen` ROM (4096 bytes),
//! e.g. the one shipped with VICE or dumped from your own C64.

use std::path::{Path, PathBuf};

pub type Glyph = [u8; 8]; // one byte per row, MSB = leftmost pixel

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum CharSet {
    /// Uppercase / graphics (C64 power-on default)
    #[default]
    Upper,
    /// Lowercase / uppercase
    Lower,
}

impl CharSet {
    pub fn label(self) -> &'static str {
        match self {
            CharSet::Upper => "Upper/Graphics",
            CharSet::Lower => "Lower/Upper",
        }
    }
}

#[derive(Clone)]
pub struct Font {
    pub upper: [Glyph; 256],
    pub lower: [Glyph; 256],
}

impl Font {
    pub fn glyph(&self, set: CharSet, code: u8) -> &Glyph {
        match set {
            CharSet::Upper => &self.upper[code as usize],
            CharSet::Lower => &self.lower[code as usize],
        }
    }

    /// Load from a C64 character ROM image. 4096 bytes (upper set then lower set);
    /// larger images (e.g. 8192 bytes) use the first 4096 bytes.
    pub fn from_rom(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() < 4096 {
            return Err(format!(
                "chargen ROM must be at least 4096 bytes (got {})",
                bytes.len()
            ));
        }
        let mut f = Font { upper: [[0; 8]; 256], lower: [[0; 8]; 256] };
        for i in 0..256 {
            f.upper[i].copy_from_slice(&bytes[i * 8..i * 8 + 8]);
            f.lower[i].copy_from_slice(&bytes[2048 + i * 8..2048 + i * 8 + 8]);
        }
        Ok(f)
    }

    pub fn from_rom_file(path: &Path) -> Result<Self, String> {
        let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Self::from_rom(&bytes)
    }

    pub fn builtin() -> Self {
        let mut f = Font { upper: [[0; 8]; 256], lower: [[0; 8]; 256] };
        for sc in 0u8..128 {
            let u = base_glyph(sc, CharSet::Upper);
            let l = base_glyph(sc, CharSet::Lower);
            f.upper[sc as usize] = u;
            f.lower[sc as usize] = l;
            f.upper[sc as usize + 128] = invert(u);
            f.lower[sc as usize + 128] = invert(l);
        }
        f
    }
}

/// Where we look for a chargen ROM at startup, in order.
pub fn rom_search_paths() -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Ok(p) = std::env::var("PETSCII_CHARGEN") {
        v.push(PathBuf::from(p));
    }
    if let Some(p) = saved_rom_path() {
        v.push(p);
    }
    let names = ["chargen", "chargen-901225-01.bin"];
    let mut dirs_: Vec<PathBuf> = vec![
        "/usr/share/vice/C64".into(),
        "/usr/lib/vice/C64".into(),
        "/usr/lib64/vice/C64".into(),
        "/usr/local/share/vice/C64".into(),
        "/usr/local/lib/vice/C64".into(),
    ];
    if let Some(d) = dirs::data_dir() {
        dirs_.push(d.join("vice/C64"));
    }
    if let Some(h) = dirs::home_dir() {
        dirs_.push(h.join(".vice/C64"));
    }
    for d in dirs_ {
        for n in names {
            v.push(d.join(n));
        }
    }
    v
}

/// The copy of a user-chosen ROM we keep in the config dir.
pub fn saved_rom_path() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("petscii-edit").join("chargen"))
}

pub fn find_rom() -> Option<(PathBuf, Font)> {
    for p in rom_search_paths() {
        if p.is_file() {
            if let Ok(f) = Font::from_rom_file(&p) {
                return Some((p, f));
            }
        }
    }
    None
}

fn invert(g: Glyph) -> Glyph {
    let mut o = g;
    for b in o.iter_mut() {
        *b = !*b;
    }
    o
}

fn ascii(c: u8) -> Glyph {
    let g = font8x8::legacy::BASIC_LEGACY[c as usize];
    let mut o = [0u8; 8];
    for i in 0..8 {
        o[i] = g[i].reverse_bits(); // font8x8 is LSB-left; we are MSB-left
    }
    o
}

fn rows(from: usize, to: usize, v: u8) -> Glyph {
    let mut g = [0u8; 8];
    for r in from..=to {
        g[r] = v;
    }
    g
}

fn or(a: Glyph, b: Glyph) -> Glyph {
    let mut o = a;
    for i in 0..8 {
        o[i] |= b[i];
    }
    o
}

fn flip_h(g: Glyph) -> Glyph {
    g.map(|b| b.reverse_bits())
}

fn flip_v(g: Glyph) -> Glyph {
    let mut o = g;
    o.reverse();
    o
}

const V_MID: u8 = 0x18; // 2px vertical line through the centre
const H_FULL: u8 = 0xFF;

fn base_glyph(sc: u8, set: CharSet) -> Glyph {
    let lower = set == CharSet::Lower;
    match sc {
        0x00 => ascii(b'@'),
        0x01..=0x1A => {
            if lower {
                ascii(b'a' + sc - 1)
            } else {
                ascii(b'A' + sc - 1)
            }
        }
        0x1B => ascii(b'['),
        0x1C => [0x1C, 0x32, 0x30, 0x7C, 0x30, 0x62, 0xFC, 0x00], // pound
        0x1D => ascii(b']'),
        0x1E => [0x18, 0x3C, 0x7E, 0x18, 0x18, 0x18, 0x18, 0x00], // up arrow
        0x1F => [0x00, 0x10, 0x30, 0x7F, 0x7F, 0x30, 0x10, 0x00], // left arrow
        0x20..=0x3F => ascii(sc),
        0x41..=0x5A if lower => ascii(b'A' + sc - 0x41),
        _ => graphic(sc, lower),
    }
}

fn graphic(sc: u8, lower: bool) -> Glyph {
    let corner_rt_dn: Glyph = [0, 0, 0, 0x07, 0x0F, 0x1C, 0x18, 0x18]; // ╭
    let hline_mid = rows(3, 4, H_FULL);
    let vline_mid = [V_MID; 8];
    let col = |c: u32| [0x80u8 >> c; 8];
    match sc {
        0x40 => hline_mid,                                      // ─
        0x41 => [0x18, 0x3C, 0x7E, 0xFF, 0xFF, 0x18, 0x3C, 0x00], // ♠
        0x42 => col(3),
        0x43 => rows(3, 3, H_FULL),
        0x44 => rows(2, 2, H_FULL),
        0x45 => rows(1, 1, H_FULL),
        0x46 => rows(5, 5, H_FULL),
        0x47 => col(2),
        0x48 => col(5),
        0x49 => flip_h(corner_rt_dn),          // ╮
        0x4A => flip_v(corner_rt_dn),          // ╰
        0x4B => flip_h(flip_v(corner_rt_dn)),  // ╯
        0x4C => or(col(0), rows(7, 7, H_FULL)), // left + bottom
        0x4D => diag_down(),                   // ╲
        0x4E => flip_h(diag_down()),           // ╱
        0x4F => or(col(0), rows(0, 0, H_FULL)), // left + top
        0x50 => or(col(7), rows(0, 0, H_FULL)), // right + top
        0x51 => [0x00, 0x3C, 0x7E, 0x7E, 0x7E, 0x7E, 0x3C, 0x00], // ●
        0x52 => rows(6, 6, H_FULL),
        0x53 => [0x66, 0xFF, 0xFF, 0xFF, 0x7E, 0x3C, 0x18, 0x00], // ♥
        0x54 => col(1),
        0x55 => corner_rt_dn,                   // ╭
        0x56 => or(diag_down(), flip_h(diag_down())), // ╳
        0x57 => [0x00, 0x3C, 0x66, 0x42, 0x42, 0x66, 0x3C, 0x00], // ○
        0x58 => [0x3C, 0x3C, 0xDB, 0xFF, 0xFF, 0xDB, 0x18, 0x3C], // ♣
        0x59 => col(6),
        0x5A => [0x18, 0x3C, 0x7E, 0xFF, 0x7E, 0x3C, 0x18, 0x00], // ♦
        0x5B => or(vline_mid, hline_mid),       // ┼
        0x5C => [0xA0, 0x50, 0xA0, 0x50, 0xA0, 0x50, 0xA0, 0x50], // left half shade
        0x5D => vline_mid,                      // │
        0x5E if lower => [0xCC, 0xCC, 0x33, 0x33, 0xCC, 0xCC, 0x33, 0x33], // checkerboard
        0x5E => [0x00, 0x00, 0xFE, 0x6C, 0x6C, 0x6C, 0x66, 0x00], // π
        0x5F if lower => stripes(false),
        0x5F => {
            let mut g = [0u8; 8];
            for (i, r) in g.iter_mut().enumerate() {
                *r = 0xFFu8 >> i; // ◥
            }
            g
        }
        0x60 => [0; 8],
        0x61 => [0xF0; 8],               // ▌
        0x62 => rows(4, 7, H_FULL),      // ▄
        0x63 => rows(0, 0, H_FULL),      // ▔
        0x64 => rows(7, 7, H_FULL),      // ▁
        0x65 => [0x80; 8],               // ▏
        0x66 => [0xAA, 0x55, 0xAA, 0x55, 0xAA, 0x55, 0xAA, 0x55], // ▒
        0x67 => [0x01; 8],               // ▕
        0x68 => [0, 0, 0, 0, 0xAA, 0x55, 0xAA, 0x55], // lower half shade
        0x69 if lower => stripes(true),
        0x69 => {
            let mut g = [0u8; 8];
            for (i, r) in g.iter_mut().enumerate() {
                *r = 0xFFu8 << i; // ◤
            }
            g
        }
        0x6A => [0x03; 8],                                  // right quarter
        0x6B => or(vline_mid, rows(3, 4, 0x1F)),             // ├
        0x6C => rows(4, 7, 0x0F),                            // ▗
        0x6D => or(rows(0, 4, V_MID), rows(3, 4, 0x1F)),     // └
        0x6E => or(rows(3, 7, V_MID), rows(3, 4, 0xF8)),     // ┐
        0x6F => rows(6, 7, H_FULL),                          // ▂
        0x70 => or(rows(3, 7, V_MID), rows(3, 4, 0x1F)),     // ┌
        0x71 => or(rows(0, 4, V_MID), hline_mid),            // ┴
        0x72 => or(rows(3, 7, V_MID), hline_mid),            // ┬
        0x73 => or(vline_mid, rows(3, 4, 0xF8)),             // ┤
        0x74 => [0xC0; 8],                                   // ▎
        0x75 => [0xE0; 8],                                   // ▍
        0x76 => [0x07; 8],                                   // right 3/8
        0x77 => rows(0, 1, H_FULL),                          // upper quarter
        0x78 => rows(0, 2, H_FULL),                          // upper 3/8
        0x79 => rows(5, 7, H_FULL),                          // ▃
        0x7A if lower => [0x00, 0x01, 0x03, 0x06, 0xCC, 0x78, 0x30, 0x00], // ✓
        0x7A => or(col(7), rows(7, 7, H_FULL)),              // right + bottom
        0x7B => rows(4, 7, 0xF0),                            // ▖
        0x7C => rows(0, 3, 0x0F),                            // ▝
        0x7D => or(rows(0, 4, V_MID), rows(3, 4, 0xF8)),     // ┘
        0x7E => rows(0, 3, 0xF0),                            // ▘
        0x7F => or(rows(0, 3, 0xF0), rows(4, 7, 0x0F)),      // ▚
        _ => [0xFF, 0x81, 0x81, 0x81, 0x81, 0x81, 0x81, 0xFF],
    }
}

fn diag_down() -> Glyph {
    let mut g = [0u8; 8];
    for (i, r) in g.iter_mut().enumerate() {
        *r = (0xC0u16 >> i) as u8;
    }
    g
}

fn stripes(left: bool) -> Glyph {
    let mut g = [0u8; 8];
    for (i, r) in g.iter_mut().enumerate() {
        *r = if left {
            0xCCu8.rotate_left(i as u32)
        } else {
            0xCCu8.rotate_right(i as u32)
        };
    }
    g
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_has_reverse_half() {
        let f = Font::builtin();
        assert_eq!(f.upper[0x20], [0; 8]);
        assert_eq!(f.upper[0xA0], [0xFF; 8]);
        assert_ne!(f.upper[0x01], f.lower[0x01]); // 'A' vs 'a'
    }

    #[test]
    fn rom_size_check() {
        assert!(Font::from_rom(&[0u8; 100]).is_err());
        assert!(Font::from_rom(&[0u8; 4096]).is_ok());
    }
}
