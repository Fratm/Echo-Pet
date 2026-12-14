//! The editable PETSCII screen and its conversion to/from .seq byte streams.

use crate::charset::{CharSet, Font};
use crate::petscii::*;

pub const WIDTH: usize = 40;
pub const DEFAULT_ROWS: usize = 25;
pub const MAX_ROWS: usize = 1000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Cell {
    /// Screen code 0-255; bit 7 set = reverse video.
    pub code: u8,
    /// Foreground color 0-15.
    pub color: u8,
}

impl Cell {
    pub const fn blank(color: u8) -> Self {
        Cell { code: 0x20, color }
    }
    /// A plain (non-reversed) space: its color is invisible.
    pub fn is_blank(&self) -> bool {
        self.code == 0x20
    }
    pub fn reversed(&self) -> bool {
        self.code & 0x80 != 0
    }
    /// Equality as it looks on screen (all plain spaces look the same).
    pub fn looks_like(&self, o: &Cell) -> bool {
        (self.is_blank() && o.is_blank()) || self == o
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Screen {
    pub rows: usize,
    pub cells: Vec<Cell>,
    pub charset: CharSet,
}

#[derive(Clone, Copy, Debug)]
pub struct ExportOptions {
    /// Start the file with {CLR} (0x93).
    pub clear_screen: bool,
    /// Emit the charset switch code (0x0E lowercase / 0x8E uppercase).
    pub set_charset: bool,
    /// End with a carriage return after the last line.
    pub trailing_cr: bool,
}

impl Default for ExportOptions {
    fn default() -> Self {
        ExportOptions { clear_screen: true, set_charset: true, trailing_cr: true }
    }
}

impl Screen {
    pub fn new(rows: usize, charset: CharSet) -> Self {
        let rows = rows.clamp(1, MAX_ROWS);
        Screen { rows, cells: vec![Cell::blank(1); rows * WIDTH], charset }
    }

    pub fn get(&self, x: usize, y: usize) -> Cell {
        self.cells[y * WIDTH + x]
    }

    pub fn set(&mut self, x: usize, y: usize, c: Cell) {
        if x < WIDTH && y < self.rows {
            self.cells[y * WIDTH + x] = c;
        }
    }

    pub fn resize(&mut self, rows: usize) {
        let rows = rows.clamp(1, MAX_ROWS);
        self.cells.resize(rows * WIDTH, Cell::blank(1));
        self.rows = rows;
    }

    pub fn ensure_rows(&mut self, rows: usize) {
        if rows > self.rows {
            self.resize(rows);
        }
    }

    pub fn clear(&mut self) {
        for c in self.cells.iter_mut() {
            *c = Cell::blank(c.color);
        }
    }

    fn row_is_blank(&self, y: usize) -> bool {
        (0..WIDTH).all(|x| self.get(x, y).is_blank())
    }

    /// Number of rows that contain anything visible.
    pub fn used_rows(&self) -> usize {
        (0..self.rows).rev().find(|&y| !self.row_is_blank(y)).map_or(0, |y| y + 1)
    }

    /// Encode as a PETSCII byte stream (.seq).
    ///
    /// Rows shorter than 40 columns end with {CR}. A row that fills all 40
    /// columns gets no {CR} because the C64 cursor wraps by itself (a CR there
    /// would add an empty line). {CR} turns reverse off on the C64, which the
    /// encoder tracks so it re-sends {RVS ON} when needed.
    pub fn encode(&self, opts: &ExportOptions) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.rows * 45);
        if opts.set_charset {
            out.push(match self.charset {
                CharSet::Upper => UPPERCASE,
                CharSet::Lower => LOWERCASE,
            });
        }
        if opts.clear_screen {
            out.push(CLR);
        }
        let used = self.used_rows();
        let mut color: Option<u8> = None;
        let mut rvs = false;
        for y in 0..used {
            let end = (0..WIDTH).rev().find(|&x| !self.get(x, y).is_blank()).map_or(0, |x| x + 1);
            for x in 0..end {
                let cell = self.get(x, y);
                let want_rvs = cell.reversed();
                if !cell.is_blank() && color != Some(cell.color) {
                    out.push(COLOR_CODES[cell.color as usize & 15]);
                    color = Some(cell.color);
                }
                if want_rvs != rvs {
                    out.push(if want_rvs { RVS_ON } else { RVS_OFF });
                    rvs = want_rvs;
                }
                out.push(screen_to_petscii(cell.code));
            }
            let last = y + 1 == used;
            if end < WIDTH && (!last || opts.trailing_cr) {
                out.push(CR);
                rvs = false;
            }
        }
        if rvs {
            out.push(RVS_OFF);
        }
        out
    }

    /// Decode a PETSCII byte stream by "playing" it on a virtual 40-column
    /// screen that grows downward instead of scrolling.
    pub fn decode(bytes: &[u8], start_color: u8) -> Screen {
        let mut s = Screen::new(DEFAULT_ROWS, CharSet::Upper);
        for c in s.cells.iter_mut() {
            c.color = start_color;
        }
        let (mut x, mut y) = (0usize, 0usize);
        let mut color = start_color;
        let mut rvs = false;
        let mut seen_charset = false;
        for &b in bytes {
            if let Some(ci) = color_index(b) {
                color = ci;
                continue;
            }
            match b {
                CR | SHIFT_CR => {
                    x = 0;
                    y += 1;
                    rvs = false;
                }
                RVS_ON => rvs = true,
                RVS_OFF => rvs = false,
                CLR => {
                    s.clear();
                    x = 0;
                    y = 0;
                }
                HOME => {
                    x = 0;
                    y = 0;
                }
                CRSR_DOWN => y += 1,
                CRSR_UP => y = y.saturating_sub(1),
                CRSR_RIGHT => {
                    x += 1;
                    if x >= WIDTH {
                        x = 0;
                        y += 1;
                    }
                }
                CRSR_LEFT => {
                    if x > 0 {
                        x -= 1;
                    } else if y > 0 {
                        y -= 1;
                        x = WIDTH - 1;
                    }
                }
                LOWERCASE | UPPERCASE => {
                    // The whole C64 screen switches at once, so the first switch
                    // in the file decides how the screen looks.
                    if !seen_charset {
                        s.charset = if b == LOWERCASE { CharSet::Lower } else { CharSet::Upper };
                        seen_charset = true;
                    }
                }
                DEL => {
                    if x > 0 {
                        x -= 1;
                        if y < s.rows {
                            for i in x..WIDTH - 1 {
                                let n = s.get(i + 1, y);
                                s.set(i, y, n);
                            }
                            s.set(WIDTH - 1, y, Cell::blank(color));
                        }
                    }
                }
                INST => {
                    if y < s.rows {
                        for i in (x + 1..WIDTH).rev() {
                            let p = s.get(i - 1, y);
                            s.set(i, y, p);
                        }
                        s.set(x, y, Cell::blank(color));
                    }
                }
                _ => {
                    if let Some(sc) = petscii_to_screen(b) {
                        if y >= MAX_ROWS {
                            break;
                        }
                        s.ensure_rows(y + 1);
                        s.set(x, y, Cell { code: sc | if rvs { 0x80 } else { 0 }, color });
                        x += 1;
                        if x >= WIDTH {
                            x = 0;
                            y += 1;
                        }
                    }
                    // other control codes (bell, case lock, F-keys...) are ignored
                }
            }
        }
        s
    }

    /// Build a screen from plain text (one line per row, long lines wrap).
    pub fn from_text(text: &str, charset: CharSet, color: u8) -> Screen {
        let mut s = Screen::new(DEFAULT_ROWS, charset);
        let mut y = 0;
        for line in text.lines() {
            let mut x = 0;
            for ch in line.chars() {
                if ch == '\t' {
                    x = (x / 8 + 1) * 8;
                    if x >= WIDTH {
                        x = 0;
                        y += 1;
                    }
                    continue;
                }
                let sc = char_to_screen(ch, charset).unwrap_or(0x20);
                if y >= MAX_ROWS {
                    return s;
                }
                s.ensure_rows(y + 1);
                s.set(x, y, Cell { code: sc, color });
                x += 1;
                if x >= WIDTH {
                    x = 0;
                    y += 1;
                }
            }
            if x > 0 || line.is_empty() {
                y += 1;
            }
        }
        s
    }

    fn to_text(&self, f: impl Fn(u8) -> char) -> String {
        let mut out = String::new();
        for y in 0..self.used_rows() {
            let line: String = (0..WIDTH).map(|x| f(self.get(x, y).code)).collect();
            out.push_str(line.trim_end());
            out.push('\n');
        }
        out
    }

    /// Plain ASCII fallback (graphics approximated with - | + # etc.).
    pub fn to_ascii(&self) -> String {
        let set = self.charset;
        self.to_text(|c| screen_to_ascii(c, set))
    }

    /// UTF-8 text using Unicode "Symbols for Legacy Computing" (colors dropped).
    pub fn to_unicode(&self) -> String {
        let set = self.charset;
        self.to_text(|c| {
            let ch = screen_to_unicode(c, set);
            if ch == '\u{00A0}' {
                ' '
            } else {
                ch
            }
        })
    }

    /// Render to RGBA pixels (320 x rows*8).
    pub fn render_rgba(&self, font: &Font, bg: u8) -> (usize, usize, Vec<u8>) {
        let w = WIDTH * 8;
        let h = self.rows * 8;
        let mut px = vec![0u8; w * h * 4];
        let bgc = PALETTE[bg as usize & 15];
        for y in 0..self.rows {
            for x in 0..WIDTH {
                let cell = self.get(x, y);
                let g = font.glyph(self.charset, cell.code);
                let fgc = PALETTE[cell.color as usize & 15];
                for (r, bits) in g.iter().enumerate() {
                    for c in 0..8 {
                        let on = bits & (0x80 >> c) != 0;
                        let rgb = if on { fgc } else { bgc };
                        let i = ((y * 8 + r) * w + x * 8 + c) * 4;
                        px[i..i + 3].copy_from_slice(&rgb);
                        px[i + 3] = 255;
                    }
                }
            }
        }
        (w, h, px)
    }

    /// Write a PNG preview (only the used rows, at least one), scaled by `zoom`.
    pub fn write_png(
        &self,
        path: &std::path::Path,
        font: &Font,
        bg: u8,
        zoom: usize,
    ) -> Result<(), String> {
        let mut trimmed = self.clone();
        trimmed.resize(self.used_rows().max(1));
        let (w, h, px) = trimmed.render_rgba(font, bg);
        let z = zoom.max(1);
        let (zw, zh) = (w * z, h * z);
        let mut out = vec![0u8; zw * zh * 3];
        for y in 0..zh {
            for x in 0..zw {
                let si = ((y / z) * w + x / z) * 4;
                let di = (y * zw + x) * 3;
                out[di..di + 3].copy_from_slice(&px[si..si + 3]);
            }
        }
        let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
        let mut enc = png::Encoder::new(std::io::BufWriter::new(file), zw as u32, zh as u32);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        let mut wr = enc.write_header().map_err(|e| e.to_string())?;
        wr.write_image_data(&out).map_err(|e| e.to_string())?;
        Ok(())
    }
}

/// Annotated dump of a .seq stream, e.g. `{CLR}{WHITE}HELLO{CR}`.
pub fn dump(bytes: &[u8]) -> String {
    let mut out = String::new();
    let mut set = CharSet::Upper;
    for &b in bytes {
        if b == LOWERCASE {
            set = CharSet::Lower;
        } else if b == UPPERCASE {
            set = CharSet::Upper;
        }
        if let Some(n) = control_name(b) {
            out.push_str(&n);
            if b == CR {
                out.push('\n');
            }
        } else if let Some(sc) = petscii_to_screen(b) {
            out.push(screen_to_unicode(sc, set));
        } else {
            out.push_str(&format!("{{${b:02X}}}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Screen {
        let mut s = Screen::new(25, CharSet::Lower);
        for (i, ch) in "Hello, EchoBBS!".chars().enumerate() {
            s.set(i, 0, Cell { code: char_to_screen(ch, CharSet::Lower).unwrap(), color: 7 });
        }
        for x in 0..WIDTH {
            s.set(x, 2, Cell { code: 0xA0, color: (x % 16) as u8 }); // full reversed bar
        }
        s.set(5, 4, Cell { code: 0x55, color: 3 });
        s.set(6, 4, Cell { code: 0x40 | 0x80, color: 3 });
        s.set(7, 4, Cell { code: 0x49, color: 14 });
        s
    }

    #[test]
    fn encode_decode_roundtrip() {
        let s = sample();
        let bytes = s.encode(&ExportOptions::default());
        let d = Screen::decode(&bytes, 1);
        assert_eq!(d.charset, CharSet::Lower);
        for y in 0..s.used_rows() {
            for x in 0..WIDTH {
                assert!(s.get(x, y).looks_like(&d.get(x, y)), "mismatch at {x},{y}");
            }
        }
    }

    #[test]
    fn full_row_has_no_cr() {
        let s = sample();
        let bytes = s.encode(&ExportOptions::default());
        let text = dump(&bytes);
        // row 1 is empty -> lone CR; row 2 is full width -> no CR right after it
        assert!(text.contains("{CR}\n{CR}\n"));
        assert_eq!(bytes[0], LOWERCASE);
        assert_eq!(bytes[1], CLR);
    }

    #[test]
    fn ascii_roundtrip_text() {
        let s = Screen::from_text("MAIN MENU\n\n[M]essages\n", CharSet::Lower, 1);
        assert_eq!(s.to_ascii(), "MAIN MENU\n\n[M]essages\n");
    }

    #[test]
    fn decode_cursor_moves() {
        let bytes = [CLR, b'A', CRSR_RIGHT, b'B', CRSR_DOWN, CRSR_LEFT, b'C'];
        let s = Screen::decode(&bytes, 1);
        assert_eq!(s.get(0, 0).code, 1);
        assert_eq!(s.get(2, 0).code, 2);
        assert_eq!(s.get(2, 1).code, 3);
    }
}
