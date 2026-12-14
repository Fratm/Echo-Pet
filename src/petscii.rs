//! PETSCII tables: control codes, colors, screen-code <-> PETSCII conversion,
//! and Unicode / ASCII mappings.

use crate::charset::CharSet;

/// PETSCII control bytes for the 16 C64 colors, indexed by color number.
pub const COLOR_CODES: [u8; 16] = [
    0x90, 0x05, 0x1C, 0x9F, 0x9C, 0x1E, 0x1F, 0x9E, 0x81, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9A, 0x9B,
];

pub const COLOR_NAMES: [&str; 16] = [
    "Black", "White", "Red", "Cyan", "Purple", "Green", "Blue", "Yellow", "Orange", "Brown",
    "Light red", "Dark grey", "Grey", "Light green", "Light blue", "Light grey",
];

/// Approximate C64 palette (Colodore-style values).
pub const PALETTE: [[u8; 3]; 16] = [
    [0x00, 0x00, 0x00],
    [0xFF, 0xFF, 0xFF],
    [0x81, 0x33, 0x38],
    [0x75, 0xCE, 0xC8],
    [0x8E, 0x3C, 0x97],
    [0x56, 0xAC, 0x4D],
    [0x2E, 0x2C, 0x9B],
    [0xED, 0xF1, 0x71],
    [0x8E, 0x50, 0x29],
    [0x55, 0x38, 0x00],
    [0xC4, 0x6C, 0x71],
    [0x4A, 0x4A, 0x4A],
    [0x7B, 0x7B, 0x7B],
    [0xA9, 0xFF, 0x9F],
    [0x70, 0x6D, 0xEB],
    [0xB2, 0xB2, 0xB2],
];

pub const RVS_ON: u8 = 0x12;
pub const RVS_OFF: u8 = 0x92;
pub const CR: u8 = 0x0D;
pub const SHIFT_CR: u8 = 0x8D;
pub const CLR: u8 = 0x93;
pub const HOME: u8 = 0x13;
pub const CRSR_DOWN: u8 = 0x11;
pub const CRSR_UP: u8 = 0x91;
pub const CRSR_RIGHT: u8 = 0x1D;
pub const CRSR_LEFT: u8 = 0x9D;
pub const LOWERCASE: u8 = 0x0E;
pub const UPPERCASE: u8 = 0x8E;
pub const DEL: u8 = 0x14;
pub const INST: u8 = 0x94;

pub fn color_index(code: u8) -> Option<u8> {
    COLOR_CODES.iter().position(|&c| c == code).map(|i| i as u8)
}

/// Convert a screen code (0-127, reverse bit ignored) to the PETSCII byte that prints it.
pub fn screen_to_petscii(sc: u8) -> u8 {
    let sc = sc & 0x7F;
    match sc {
        0x00..=0x1F => sc + 0x40,
        0x20..=0x3F => sc,
        0x40..=0x5F => sc + 0x80,
        _ => sc + 0x40, // 0x60..=0x7F -> 0xA0..=0xBF
    }
}

/// Convert a printable PETSCII byte to a screen code. Returns `None` for control codes.
pub fn petscii_to_screen(p: u8) -> Option<u8> {
    match p {
        0x20..=0x3F => Some(p),
        0x40..=0x5F => Some(p - 0x40),
        0x60..=0x7F => Some(p - 0x20),
        0xA0..=0xBF => Some(p - 0x40),
        0xC0..=0xFE => Some(p - 0x80),
        0xFF => Some(0x5E),
        _ => None,
    }
}

/// Unicode equivalents for screen codes 0-127 in the uppercase/graphics set.
/// (Uses the "Symbols for Legacy Computing" block where needed.)
const UNI_UPPER: [char; 128] = [
    '@', 'A', 'B', 'C', 'D', 'E', 'F', 'G', 'H', 'I', 'J', 'K', 'L', 'M', 'N', 'O', //
    'P', 'Q', 'R', 'S', 'T', 'U', 'V', 'W', 'X', 'Y', 'Z', '[', '£', ']', '↑', '←', //
    ' ', '!', '"', '#', '$', '%', '&', '\'', '(', ')', '*', '+', ',', '-', '.', '/', //
    '0', '1', '2', '3', '4', '5', '6', '7', '8', '9', ':', ';', '<', '=', '>', '?', //
    '─', '♠', '\u{1FB72}', '\u{1FB78}', '\u{1FB77}', '\u{1FB76}', '\u{1FB7A}', '\u{1FB71}', //
    '\u{1FB74}', '╮', '╰', '╯', '\u{1FB7C}', '╲', '╱', '\u{1FB7D}', //
    '\u{1FB7E}', '●', '\u{1FB7B}', '♥', '\u{1FB70}', '╭', '╳', '○', //
    '♣', '\u{1FB75}', '♦', '┼', '\u{1FB8C}', '│', 'π', '◥', //
    '\u{00A0}', '▌', '▄', '▔', '▁', '▏', '▒', '▕', '\u{1FB8F}', '◤', '\u{1FB87}', '├', '▗', '└', '┐', '▂', //
    '┌', '┴', '┬', '┤', '▎', '▍', '\u{1FB88}', '\u{1FB82}', '\u{1FB83}', '▃', '\u{1FB7F}', '▖', '▝', '┘', '▘', '▚',
];

/// Unicode character for a screen code in the given character set.
pub fn screen_to_unicode(sc: u8, set: CharSet) -> char {
    let sc = sc & 0x7F;
    if set == CharSet::Lower {
        match sc {
            0x01..=0x1A => return (b'a' + sc - 1) as char,
            0x41..=0x5A => return (b'A' + sc - 0x41) as char,
            0x5E => return '\u{1FB95}',
            0x5F => return '\u{1FB98}',
            0x69 => return '\u{1FB99}',
            0x7A => return '✓',
            _ => {}
        }
    }
    UNI_UPPER[sc as usize]
}

/// Map a typed/imported character to a screen code for the given set.
pub fn char_to_screen(c: char, set: CharSet) -> Option<u8> {
    match c {
        'a'..='z' => return Some(c as u8 - b'a' + 1),
        'A'..='Z' => {
            return Some(match set {
                CharSet::Upper => c as u8 - b'A' + 1,
                CharSet::Lower => c as u8 - b'A' + 0x41,
            })
        }
        ' '..='?' => return Some(c as u8),
        '_' => return Some(0x64),
        '^' => return Some(0x1E),
        '|' => return Some(0x5D),
        '\\' if set == CharSet::Upper => return Some(0x4D),
        '\u{00A0}' => return Some(0x20),
        // not in the ROM, but available as reversed characters
        '█' => return Some(0xA0),
        '▀' => return Some(0x62 | 0x80),
        '▐' => return Some(0x61 | 0x80),
        _ => {}
    }
    (0u8..128).find(|&sc| screen_to_unicode(sc, set) == c)
}

/// Plain-ASCII approximation of a screen code, for the ASCII fallback export.
pub fn screen_to_ascii(sc: u8, set: CharSet) -> char {
    let base = sc & 0x7F;
    let u = screen_to_unicode(base, set);
    if u.is_ascii() {
        return u;
    }
    match u {
        '£' => '#',
        '↑' => '^',
        '←' => '_',
        '\u{00A0}' => ' ',
        '─' | '\u{1FB78}' | '\u{1FB77}' | '\u{1FB76}' | '\u{1FB7A}' | '\u{1FB7B}' | '▔' => '-',
        '▁' | '▂' | '▃' => '_',
        '│' | '\u{1FB72}' | '\u{1FB71}' | '\u{1FB74}' | '\u{1FB70}' | '\u{1FB75}' | '▏' | '▕'
        | '▎' | '▍' | '\u{1FB87}' | '\u{1FB88}' => '|',
        '╮' | '╰' | '╯' | '╭' | '┼' | '├' | '└' | '┐' | '┌' | '┴' | '┬' | '┤' | '┘'
        | '\u{1FB7C}' | '\u{1FB7D}' | '\u{1FB7E}' | '\u{1FB7F}' => '+',
        '╲' => '\\',
        '╱' => '/',
        '╳' => 'X',
        '●' | '♠' | '♥' | '♣' | '♦' => '*',
        '○' => 'o',
        'π' => 'n',
        '✓' => 'v',
        _ => '#', // blocks, shades, triangles
    }
}

/// Human-readable name for a control byte (used by the --dump command).
pub fn control_name(b: u8) -> Option<String> {
    if let Some(i) = color_index(b) {
        return Some(format!("{{{}}}", COLOR_NAMES[i as usize].to_uppercase()));
    }
    let s = match b {
        RVS_ON => "{RVS ON}",
        RVS_OFF => "{RVS OFF}",
        CR => "{CR}",
        SHIFT_CR => "{SHIFT CR}",
        CLR => "{CLR}",
        HOME => "{HOME}",
        CRSR_DOWN => "{DOWN}",
        CRSR_UP => "{UP}",
        CRSR_RIGHT => "{RIGHT}",
        CRSR_LEFT => "{LEFT}",
        LOWERCASE => "{LOWER}",
        UPPERCASE => "{UPPER}",
        DEL => "{DEL}",
        INST => "{INST}",
        0x07 => "{BELL}",
        0x08 => "{LOCK CASE}",
        0x09 => "{UNLOCK CASE}",
        0x0A => "{LF}",
        _ => return None,
    };
    Some(s.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screen_petscii_roundtrip() {
        for sc in 0u8..128 {
            let p = screen_to_petscii(sc);
            assert_eq!(petscii_to_screen(p), Some(sc), "sc {sc:#04x} -> {p:#04x}");
        }
    }

    #[test]
    fn alternate_petscii_ranges() {
        assert_eq!(petscii_to_screen(0x61), Some(0x41)); // same as 0xC1
        assert_eq!(petscii_to_screen(0xE1), Some(0x61)); // same as 0xA1
        assert_eq!(petscii_to_screen(0xFF), Some(0x5E)); // pi
        assert_eq!(petscii_to_screen(0x0D), None);
    }

    #[test]
    fn unicode_roundtrip() {
        for set in [CharSet::Upper, CharSet::Lower] {
            for sc in 0u8..128 {
                if sc == 0x60 {
                    continue; // NBSP maps back to space by design
                }
                let c = screen_to_unicode(sc, set);
                assert_eq!(char_to_screen(c, set), Some(sc), "{set:?} sc {sc:#04x} {c}");
            }
        }
    }

    #[test]
    fn colors_unique() {
        for (i, c) in COLOR_CODES.iter().enumerate() {
            assert_eq!(color_index(*c), Some(i as u8));
        }
    }
}
