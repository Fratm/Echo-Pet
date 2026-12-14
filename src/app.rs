//! The egui editor window.

use crate::charset::{self, CharSet, Font};
use crate::petscii::{self, COLOR_NAMES, PALETTE};
use crate::screen::{Cell, ExportOptions, Screen, MAX_ROWS, WIDTH};
use eframe::egui::{
    self, Color32, ColorImage, Event, Key, Modifiers, Pos2, Rect, Sense, Stroke, StrokeKind,
    TextureHandle, TextureOptions, Vec2,
};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};

const UNDO_LIMIT: usize = 300;

/// Printable label for a screen code: the character itself when the UI font
/// has it (ASCII), otherwise nothing (PETSCII graphics aren't in egui's font).
fn ui_char(sc: u8, set: CharSet) -> String {
    let c = petscii::screen_to_unicode(sc, set);
    if c.is_ascii_graphic() {
        format!("'{c}'")
    } else {
        String::new()
    }
}
const PAL_SCALE: f32 = 2.5; // character palette pixel scale

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tool {
    Draw,
    Type,
    Color,
    Fill,
    Select,
}

impl Tool {
    const ALL: [Tool; 5] = [Tool::Draw, Tool::Type, Tool::Color, Tool::Fill, Tool::Select];
    fn label(self) -> &'static str {
        match self {
            Tool::Draw => "Draw (F2)",
            Tool::Type => "Type (F3)",
            Tool::Color => "Color (F4)",
            Tool::Fill => "Fill (F5)",
            Tool::Select => "Select (F6)",
        }
    }
    fn hint(self) -> &'static str {
        match self {
            Tool::Draw => "Left-drag paints the brush character. Right-drag erases. Middle-click or Shift+right-click picks up a character + color.",
            Tool::Type => "Click to place the cursor, then type. Ctrl+1-8 / Alt+1-8 change color, Ctrl+9/0 = RVS on/off.",
            Tool::Color => "Left-drag recolors cells without changing the characters.",
            Tool::Fill => "Click to flood-fill an area of identical cells with the brush.",
            Tool::Select => "Drag to select. Ctrl+C / Ctrl+X / Ctrl+V, Delete clears, Fill button fills with the brush.",
        }
    }
}

enum Pending {
    New,
    Open,
    OpenPath(PathBuf),
    ImportText,
    Quit,
}

#[derive(Clone, Copy, Debug)]
struct Sel {
    x0: usize,
    y0: usize,
    x1: usize,
    y1: usize,
}

impl Sel {
    fn from_points(a: (usize, usize), b: (usize, usize)) -> Self {
        Sel { x0: a.0.min(b.0), y0: a.1.min(b.1), x1: a.0.max(b.0), y1: a.1.max(b.1) }
    }
    fn w(&self) -> usize {
        self.x1 - self.x0 + 1
    }
    fn h(&self) -> usize {
        self.y1 - self.y0 + 1
    }
}

struct Clip {
    w: usize,
    h: usize,
    cells: Vec<Cell>,
    text: String,
}

pub struct EditorApp {
    screen: Screen,
    path: Option<PathBuf>,
    modified: bool,
    undo: VecDeque<Screen>,
    redo: Vec<Screen>,
    typing_burst: bool,

    tool: Tool,
    brush: u8, // base screen code 0-127
    rvs: bool,
    fg: u8,
    bg: u8,

    cursor: (usize, usize),
    sel: Option<Sel>,
    sel_anchor: Option<(usize, usize)>,
    clip: Option<Clip>,
    stroke_active: bool,
    last_paint: Option<(usize, usize)>,
    erase_active: bool,
    last_erase: Option<(usize, usize)>,
    hover: Option<(usize, usize)>,

    zoom: f32,
    grid: bool,
    page_marks: bool,

    builtin_font: Font,
    rom_font: Option<Font>,
    rom_path: Option<PathBuf>,
    use_rom: bool,

    canvas_tex: Option<TextureHandle>,
    palette_tex: Option<TextureHandle>,
    canvas_dirty: bool,
    palette_dirty: bool,

    export: ExportOptions,
    pending: Option<Pending>,
    allow_close: bool,
    show_help: bool,
    status: String,
    title: String,
    rows_edit: usize,
    size_cache: Option<usize>,
}

impl EditorApp {
    pub fn new(cc: &eframe::CreationContext<'_>, path: Option<PathBuf>) -> Self {
        cc.egui_ctx.set_visuals(egui::Visuals::dark());
        let (rom_path, rom_font) = match charset::find_rom() {
            Some((p, f)) => (Some(p), Some(f)),
            None => (None, None),
        };
        let status = match &rom_path {
            Some(p) => format!("Using C64 character ROM: {}", p.display()),
            None => "Using built-in font (View > Load chargen ROM… for the real C64 font)".into(),
        };
        let mut app = EditorApp {
            screen: Screen::new(25, CharSet::Upper),
            path: None,
            modified: false,
            undo: VecDeque::new(),
            redo: Vec::new(),
            typing_burst: false,
            tool: Tool::Draw,
            brush: 0x51,
            rvs: false,
            fg: 1,
            bg: 0,
            cursor: (0, 0),
            sel: None,
            sel_anchor: None,
            clip: None,
            stroke_active: false,
            last_paint: None,
            erase_active: false,
            last_erase: None,
            hover: None,
            zoom: 3.0,
            grid: true,
            page_marks: true,
            builtin_font: Font::builtin(),
            use_rom: rom_font.is_some(),
            rom_font,
            rom_path,
            canvas_tex: None,
            palette_tex: None,
            canvas_dirty: true,
            palette_dirty: true,
            export: ExportOptions::default(),
            pending: None,
            allow_close: false,
            show_help: false,
            status,
            title: String::new(),
            rows_edit: 25,
            size_cache: None,
        };
        if let Some(p) = path {
            if p.exists() {
                app.open_path(&p);
            } else {
                app.path = Some(p); // new file, saved on first Ctrl+S
            }
        }
        app
    }

    fn font(&self) -> &Font {
        match (&self.rom_font, self.use_rom) {
            (Some(f), true) => f,
            _ => &self.builtin_font,
        }
    }

    // ---------------------------------------------------------------- state

    fn push_undo(&mut self) {
        self.undo.push_back(self.screen.clone());
        if self.undo.len() > UNDO_LIMIT {
            self.undo.pop_front();
        }
        self.redo.clear();
    }

    fn changed(&mut self) {
        self.modified = true;
        self.canvas_dirty = true;
        self.size_cache = None;
        self.rows_edit = self.screen.rows;
    }

    fn undo(&mut self) {
        if let Some(s) = self.undo.pop_back() {
            self.redo.push(std::mem::replace(&mut self.screen, s));
            self.after_history();
        }
    }

    fn redo(&mut self) {
        if let Some(s) = self.redo.pop() {
            self.undo.push_back(std::mem::replace(&mut self.screen, s));
            self.after_history();
        }
    }

    fn after_history(&mut self) {
        self.typing_burst = false;
        self.palette_dirty = true;
        self.clamp_cursor();
        self.sel = None;
        self.changed();
    }

    fn clamp_cursor(&mut self) {
        self.cursor.0 = self.cursor.0.min(WIDTH - 1);
        self.cursor.1 = self.cursor.1.min(self.screen.rows - 1);
    }

    fn brush_cell(&self) -> Cell {
        Cell { code: self.brush | if self.rvs { 0x80 } else { 0 }, color: self.fg }
    }

    fn set_doc(&mut self, s: Screen, path: Option<PathBuf>) {
        self.screen = s;
        self.path = path;
        self.undo.clear();
        self.redo.clear();
        self.sel = None;
        self.cursor = (0, 0);
        self.typing_burst = false;
        self.palette_dirty = true;
        self.changed();
        self.modified = false;
    }

    // ---------------------------------------------------------------- files

    fn request(&mut self, p: Pending) {
        if self.modified {
            self.pending = Some(p);
        } else {
            self.run_pending(p);
        }
    }

    fn run_pending(&mut self, p: Pending) {
        match p {
            Pending::New => {
                self.set_doc(Screen::new(25, self.screen.charset), None);
                self.status = "New screen".into();
            }
            Pending::Open => {
                if let Some(p) = self.file_dialog().pick_file() {
                    self.open_path(&p);
                }
            }
            Pending::OpenPath(p) => self.open_path(&p),
            Pending::ImportText => self.import_text(),
            Pending::Quit => {
                self.allow_close = true;
            }
        }
    }

    fn file_dialog(&self) -> rfd::FileDialog {
        let mut d = rfd::FileDialog::new()
            .add_filter("PETSCII stream", &["seq", "pet", "SEQ", "PET"])
            .add_filter("All files", &["*"]);
        if let Some(dir) = self.path.as_ref().and_then(|p| p.parent()) {
            d = d.set_directory(dir);
        }
        d
    }

    fn stem(&self) -> String {
        self.path
            .as_ref()
            .and_then(|p| p.file_stem())
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "untitled".into())
    }

    fn open_path(&mut self, p: &Path) {
        match std::fs::read(p) {
            Ok(bytes) => {
                let head = &bytes[..bytes.len().min(4)];
                self.export.clear_screen = head.contains(&petscii::CLR);
                self.export.set_charset =
                    head.contains(&petscii::LOWERCASE) || head.contains(&petscii::UPPERCASE);
                let mut s = Screen::decode(&bytes, self.fg);
                s.ensure_rows(25);
                self.set_doc(s, Some(p.to_path_buf()));
                self.status = format!("Opened {} ({} bytes)", p.display(), bytes.len());
            }
            Err(e) => self.status = format!("Could not open {}: {e}", p.display()),
        }
    }

    /// Returns true if saved.
    fn save(&mut self) -> bool {
        match self.path.clone() {
            Some(p) => self.write_to(&p),
            None => self.save_as(),
        }
    }

    fn save_as(&mut self) -> bool {
        let name = format!("{}.seq", self.stem());
        match self.file_dialog().set_file_name(name).save_file() {
            Some(p) => self.write_to(&p),
            None => false,
        }
    }

    fn write_to(&mut self, p: &Path) -> bool {
        let bytes = self.screen.encode(&self.export);
        match std::fs::write(p, &bytes) {
            Ok(()) => {
                self.path = Some(p.to_path_buf());
                self.modified = false;
                self.status = format!("Saved {} ({} bytes)", p.display(), bytes.len());
                true
            }
            Err(e) => {
                self.status = format!("Save failed: {e}");
                false
            }
        }
    }

    fn export_text(&mut self, unicode: bool) {
        let suffix = if unicode { "-utf8.txt" } else { ".txt" };
        let Some(p) = rfd::FileDialog::new()
            .add_filter("Text", &["txt", "asc", "ans"])
            .set_file_name(format!("{}{}", self.stem(), suffix))
            .save_file()
        else {
            return;
        };
        let text = if unicode { self.screen.to_unicode() } else { self.screen.to_ascii() };
        self.status = match std::fs::write(&p, text) {
            Ok(()) => format!("Exported {}", p.display()),
            Err(e) => format!("Export failed: {e}"),
        };
    }

    fn export_png(&mut self) {
        let Some(p) = rfd::FileDialog::new()
            .add_filter("PNG image", &["png"])
            .set_file_name(format!("{}.png", self.stem()))
            .save_file()
        else {
            return;
        };
        self.status = match self.screen.write_png(&p, self.font(), self.bg, 2) {
            Ok(()) => format!("Exported {}", p.display()),
            Err(e) => format!("PNG export failed: {e}"),
        };
    }

    fn import_text(&mut self) {
        let Some(p) = rfd::FileDialog::new()
            .add_filter("Text", &["txt", "asc", "nfo", "diz"])
            .add_filter("All files", &["*"])
            .pick_file()
        else {
            return;
        };
        match std::fs::read(&p) {
            Ok(b) => {
                let text = String::from_utf8_lossy(&b);
                let mut s = Screen::from_text(&text, CharSet::Lower, self.fg);
                s.ensure_rows(25);
                self.set_doc(s, None);
                self.modified = true;
                self.status = format!("Imported {} as lowercase/uppercase PETSCII", p.display());
            }
            Err(e) => self.status = format!("Import failed: {e}"),
        }
    }

    fn load_rom(&mut self) {
        let Some(p) = rfd::FileDialog::new().set_title("Select a C64 chargen ROM (4096 bytes)").pick_file()
        else {
            return;
        };
        match Font::from_rom_file(&p) {
            Ok(f) => {
                // Keep a copy so it's found automatically next time.
                let mut kept = String::new();
                if let Some(dst) = charset::saved_rom_path() {
                    if dst != p {
                        if let Some(dir) = dst.parent() {
                            let _ = std::fs::create_dir_all(dir);
                        }
                        if std::fs::copy(&p, &dst).is_ok() {
                            kept = format!(" (copied to {})", dst.display());
                        }
                    }
                }
                self.rom_font = Some(f);
                self.rom_path = Some(p.clone());
                self.use_rom = true;
                self.canvas_dirty = true;
                self.palette_dirty = true;
                self.status = format!("Loaded ROM font {}{kept}", p.display());
            }
            Err(e) => self.status = format!("Not a chargen ROM: {e}"),
        }
    }

    // ---------------------------------------------------------------- editing

    fn begin_typing(&mut self) {
        if !self.typing_burst {
            self.push_undo();
            self.typing_burst = true;
        }
    }

    fn type_char(&mut self, ch: char) {
        if ch == '\n' {
            self.newline();
            return;
        }
        if ch == '\r' {
            return;
        }
        let Some(sc) = petscii::char_to_screen(ch, self.screen.charset) else { return };
        self.begin_typing();
        let (x, y) = self.cursor;
        self.screen.ensure_rows(y + 1);
        self.screen.set(x, y, Cell { code: sc ^ if self.rvs { 0x80 } else { 0 }, color: self.fg });
        if x + 1 >= WIDTH {
            if y + 1 < MAX_ROWS {
                self.screen.ensure_rows(y + 2);
                self.cursor = (0, y + 1);
            }
        } else {
            self.cursor.0 += 1;
        }
        self.changed();
    }

    fn newline(&mut self) {
        let y = self.cursor.1 + 1;
        if y < MAX_ROWS {
            if y >= self.screen.rows {
                self.begin_typing();
                self.screen.ensure_rows(y + 1);
                self.changed();
            }
            self.cursor = (0, y);
        }
    }

    fn backspace(&mut self) {
        let (x, y) = self.cursor;
        if x == 0 {
            return;
        }
        self.begin_typing();
        let c = self.screen.get(x - 1, y);
        self.screen.set(x - 1, y, Cell::blank(c.color));
        self.cursor.0 -= 1;
        self.changed();
    }

    fn delete_at_cursor(&mut self) {
        let (x, y) = self.cursor;
        self.begin_typing();
        for i in x..WIDTH - 1 {
            let n = self.screen.get(i + 1, y);
            self.screen.set(i, y, n);
        }
        let c = self.screen.get(WIDTH - 1, y);
        self.screen.set(WIDTH - 1, y, Cell::blank(c.color));
        self.changed();
    }

    fn insert_at_cursor(&mut self) {
        let (x, y) = self.cursor;
        self.begin_typing();
        for i in (x + 1..WIDTH).rev() {
            let p = self.screen.get(i - 1, y);
            self.screen.set(i, y, p);
        }
        self.screen.set(x, y, Cell::blank(self.fg));
        self.changed();
    }

    fn move_cursor(&mut self, dx: i32, dy: i32) {
        self.typing_burst = false;
        let x = (self.cursor.0 as i32 + dx).clamp(0, WIDTH as i32 - 1) as usize;
        let y = (self.cursor.1 as i32 + dy).clamp(0, self.screen.rows as i32 - 1) as usize;
        self.cursor = (x, y);
    }

    fn paint(&mut self, x: usize, y: usize) {
        let cur = self.screen.get(x, y);
        let new = match self.tool {
            Tool::Color => Cell { code: cur.code, color: self.fg },
            _ => self.brush_cell(),
        };
        if cur != new {
            self.screen.set(x, y, new);
            self.changed();
        }
    }

    /// Erase one cell to a plain space (its color is kept, as on the C64).
    fn erase(&mut self, x: usize, y: usize) {
        let cur = self.screen.get(x, y);
        if !cur.is_blank() {
            self.screen.set(x, y, Cell::blank(cur.color));
            self.changed();
        }
    }

    /// Paint or erase every cell on the line from `from` to `to`, so fast
    /// mouse moves don't leave gaps.
    fn stroke_line(&mut self, from: (usize, usize), to: (usize, usize), erase: bool) {
        let (lx, ly) = (from.0 as f32, from.1 as f32);
        let (x, y) = (to.0 as f32, to.1 as f32);
        let steps = (x - lx).abs().max((y - ly).abs()) as i32;
        for s in 1..=steps.max(1) {
            let t = s as f32 / steps.max(1) as f32;
            let ix = (lx + (x - lx) * t).round() as usize;
            let iy = (ly + (y - ly) * t).round() as usize;
            if erase {
                self.erase(ix, iy);
            } else {
                self.paint(ix, iy);
            }
        }
    }

    fn flood_fill(&mut self, x: usize, y: usize) {
        let target = self.screen.get(x, y);
        let brush = self.brush_cell();
        if target == brush {
            return;
        }
        self.push_undo();
        let mut seen = vec![false; self.screen.cells.len()];
        let mut stack = vec![(x, y)];
        while let Some((cx, cy)) = stack.pop() {
            let i = cy * WIDTH + cx;
            if seen[i] || !self.screen.get(cx, cy).looks_like(&target) {
                continue;
            }
            seen[i] = true;
            self.screen.set(cx, cy, brush);
            if cx > 0 {
                stack.push((cx - 1, cy));
            }
            if cx + 1 < WIDTH {
                stack.push((cx + 1, cy));
            }
            if cy > 0 {
                stack.push((cx, cy - 1));
            }
            if cy + 1 < self.screen.rows {
                stack.push((cx, cy + 1));
            }
        }
        self.changed();
    }

    fn pick(&mut self, x: usize, y: usize) {
        let c = self.screen.get(x, y);
        self.brush = c.code & 0x7F;
        self.rvs = c.reversed();
        self.fg = c.color;
        self.palette_dirty = true;
        self.status = format!(
            "Picked screen code ${:02X} {}, {}",
            c.code,
            ui_char(c.code, self.screen.charset),
            COLOR_NAMES[c.color as usize]
        );
    }

    fn copy_sel(&mut self, ctx: &egui::Context) -> bool {
        let Some(s) = self.sel else { return false };
        let mut cells = Vec::with_capacity(s.w() * s.h());
        let mut text = String::new();
        for y in s.y0..=s.y1 {
            let mut line = String::new();
            for x in s.x0..=s.x1 {
                let c = self.screen.get(x, y);
                cells.push(c);
                let ch = petscii::screen_to_unicode(c.code, self.screen.charset);
                line.push(if ch == '\u{00A0}' { ' ' } else { ch });
            }
            text.push_str(line.trim_end());
            if y != s.y1 {
                text.push('\n');
            }
        }
        ctx.copy_text(text.clone());
        self.clip = Some(Clip { w: s.w(), h: s.h(), cells, text });
        self.status = format!("Copied {}×{} cells", s.w(), s.h());
        true
    }

    fn clear_sel(&mut self) {
        let Some(s) = self.sel else { return };
        self.push_undo();
        for y in s.y0..=s.y1 {
            for x in s.x0..=s.x1 {
                let c = self.screen.get(x, y);
                self.screen.set(x, y, Cell::blank(c.color));
            }
        }
        self.changed();
    }

    fn fill_sel(&mut self) {
        let Some(s) = self.sel else { return };
        self.push_undo();
        let b = self.brush_cell();
        for y in s.y0..=s.y1 {
            for x in s.x0..=s.x1 {
                self.screen.set(x, y, b);
            }
        }
        self.changed();
    }

    fn paste(&mut self, text: &str) {
        // Our own copy (keeps colors and reverse) if the clipboard still holds it.
        let ours = self.clip.as_ref().is_some_and(|c| c.text.trim_end() == text.trim_end());
        if ours {
            let clip = self.clip.take().unwrap();
            self.push_undo();
            let (cx, cy) = self.cursor;
            let h = clip.h.min(MAX_ROWS - cy);
            self.screen.ensure_rows(cy + h);
            for j in 0..h {
                for i in 0..clip.w {
                    if cx + i < WIDTH {
                        self.screen.set(cx + i, cy + j, clip.cells[j * clip.w + i]);
                    }
                }
            }
            self.sel = Some(Sel {
                x0: cx,
                y0: cy,
                x1: (cx + clip.w - 1).min(WIDTH - 1),
                y1: cy + h.saturating_sub(1),
            });
            self.clip = Some(clip);
            self.changed();
            self.status = "Pasted".into();
        } else {
            self.typing_burst = false;
            let start_x = self.cursor.0;
            for ch in text.chars() {
                if ch == '\n' {
                    self.newline();
                    self.cursor.0 = start_x;
                } else if ch == '\t' {
                    self.type_char(' ');
                } else {
                    self.type_char(ch);
                }
            }
            self.typing_burst = false;
        }
    }

    // ---------------------------------------------------------------- input

    fn handle_input(&mut self, ctx: &egui::Context) {
        if ctx.egui_wants_keyboard_input() || self.pending.is_some() {
            return;
        }
        let events = ctx.input(|i| i.events.clone());
        for ev in events {
            match ev {
                Event::Key { key, pressed: true, modifiers, .. } => self.on_key(ctx, key, modifiers),
                Event::Text(t) if self.tool == Tool::Type => {
                    for ch in t.chars() {
                        self.type_char(ch);
                    }
                }
                Event::Copy => {
                    self.copy_sel(ctx);
                }
                Event::Cut => {
                    if self.copy_sel(ctx) {
                        self.clear_sel();
                    }
                }
                Event::Paste(t) => self.paste(&t),
                _ => {}
            }
        }
    }

    fn on_key(&mut self, ctx: &egui::Context, key: Key, m: Modifiers) {
        let digit = match key {
            Key::Num1 => Some(0),
            Key::Num2 => Some(1),
            Key::Num3 => Some(2),
            Key::Num4 => Some(3),
            Key::Num5 => Some(4),
            Key::Num6 => Some(5),
            Key::Num7 => Some(6),
            Key::Num8 => Some(7),
            _ => None,
        };
        if m.command {
            match key {
                Key::S if m.shift => {
                    self.save_as();
                }
                Key::S => {
                    self.save();
                }
                Key::O => self.request(Pending::Open),
                Key::N => self.request(Pending::New),
                Key::Z if m.shift => self.redo(),
                Key::Z => self.undo(),
                Key::Y => self.redo(),
                Key::A => {
                    self.sel = Some(Sel { x0: 0, y0: 0, x1: WIDTH - 1, y1: self.screen.rows - 1 });
                    self.tool = Tool::Select;
                }
                Key::Num9 => self.rvs = true,
                Key::Num0 => self.rvs = false,
                Key::Plus | Key::Equals => self.zoom = (self.zoom + 1.0).min(8.0),
                Key::Minus => self.zoom = (self.zoom - 1.0).max(1.0),
                _ => {
                    if let Some(d) = digit {
                        self.fg = d;
                    }
                }
            }
            self.palette_dirty = true;
            return;
        }
        if m.alt {
            if let Some(d) = digit {
                self.fg = d + 8;
                self.palette_dirty = true;
            }
            return;
        }
        match key {
            Key::F1 => self.show_help = !self.show_help,
            Key::F2 => self.tool = Tool::Draw,
            Key::F3 => self.tool = Tool::Type,
            Key::F4 => self.tool = Tool::Color,
            Key::F5 => self.tool = Tool::Fill,
            Key::F6 => self.tool = Tool::Select,
            Key::ArrowLeft => self.move_cursor(-1, 0),
            Key::ArrowRight => self.move_cursor(1, 0),
            Key::ArrowUp => self.move_cursor(0, -1),
            Key::ArrowDown => self.move_cursor(0, 1),
            Key::Escape => self.sel = None,
            Key::Delete if self.tool == Tool::Select && self.sel.is_some() => self.clear_sel(),
            _ => {}
        }
        if self.tool == Tool::Type {
            match key {
                Key::Enter => self.newline(),
                Key::Backspace => self.backspace(),
                Key::Delete => self.delete_at_cursor(),
                Key::Insert => self.insert_at_cursor(),
                Key::Home => self.cursor.0 = 0,
                Key::End => {
                    let y = self.cursor.1;
                    let end = (0..WIDTH).rev().find(|&x| !self.screen.get(x, y).is_blank());
                    self.cursor.0 = end.map_or(0, |e| (e + 1).min(WIDTH - 1));
                }
                _ => {}
            }
        } else if self.tool == Tool::Draw && key == Key::Space {
            // stamp the brush at the cursor and move right
            self.push_undo();
            let (x, y) = self.cursor;
            self.paint(x, y);
            self.move_cursor(1, 0);
        }
        let _ = ctx;
    }

    // ---------------------------------------------------------------- textures

    fn refresh_textures(&mut self, ctx: &egui::Context) {
        if self.canvas_dirty || self.canvas_tex.is_none() {
            let (w, h, px) = self.screen.render_rgba(self.font(), self.bg);
            let img = ColorImage::from_rgba_unmultiplied([w, h], &px);
            match &mut self.canvas_tex {
                Some(t) => t.set(img, TextureOptions::NEAREST),
                None => self.canvas_tex = Some(ctx.load_texture("canvas", img, TextureOptions::NEAREST)),
            }
            self.canvas_dirty = false;
        }
        if self.palette_dirty || self.palette_tex.is_none() {
            let font = self.font().clone();
            let (w, h) = (16 * 8, 8 * 8);
            let mut px = vec![0u8; w * h * 4];
            let fgc = PALETTE[self.fg as usize];
            let bgc = PALETTE[self.bg as usize];
            for sc in 0..128usize {
                let code = sc as u8 | if self.rvs { 0x80 } else { 0 };
                let g = font.glyph(self.screen.charset, code);
                let (cx, cy) = (sc % 16, sc / 16);
                for (r, bits) in g.iter().enumerate() {
                    for c in 0..8 {
                        let rgb = if bits & (0x80 >> c) != 0 { fgc } else { bgc };
                        let i = ((cy * 8 + r) * w + cx * 8 + c) * 4;
                        px[i..i + 3].copy_from_slice(&rgb);
                        px[i + 3] = 255;
                    }
                }
            }
            let img = ColorImage::from_rgba_unmultiplied([w, h], &px);
            match &mut self.palette_tex {
                Some(t) => t.set(img, TextureOptions::NEAREST),
                None => self.palette_tex = Some(ctx.load_texture("palette", img, TextureOptions::NEAREST)),
            }
            self.palette_dirty = false;
        }
    }

    // ---------------------------------------------------------------- UI

    fn menu_bar(&mut self, ui: &mut egui::Ui) {
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button("File", |ui| {
                if ui.button("New            Ctrl+N").clicked() {
                    self.request(Pending::New);
                }
                if ui.button("Open…          Ctrl+O").clicked() {
                    self.request(Pending::Open);
                }
                if ui.button("Import text file…").on_hover_text("Turn an ASCII/UTF-8 text file into a PETSCII screen").clicked() {
                    self.request(Pending::ImportText);
                }
                ui.separator();
                if ui.button("Save           Ctrl+S").clicked() {
                    self.save();
                }
                if ui.button("Save As…  Ctrl+Shift+S").clicked() {
                    self.save_as();
                }
                ui.separator();
                if ui.button("Export ASCII fallback (.txt)…").clicked() {
                    self.export_text(false);
                }
                if ui.button("Export Unicode text (.txt)…").clicked() {
                    self.export_text(true);
                }
                if ui.button("Export PNG preview…").clicked() {
                    self.export_png();
                }
                ui.separator();
                if ui.button("Quit").clicked() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
            ui.menu_button("Edit", |ui| {
                if ui.add_enabled(!self.undo.is_empty(), egui::Button::new("Undo   Ctrl+Z")).clicked() {
                    self.undo();
                }
                if ui.add_enabled(!self.redo.is_empty(), egui::Button::new("Redo   Ctrl+Y")).clicked() {
                    self.redo();
                }
                ui.separator();
                if ui.button("Select all   Ctrl+A").clicked() {
                    self.sel = Some(Sel { x0: 0, y0: 0, x1: WIDTH - 1, y1: self.screen.rows - 1 });
                    self.tool = Tool::Select;
                }
                if ui.add_enabled(self.sel.is_some(), egui::Button::new("Copy   Ctrl+C")).clicked() {
                    let ctx = ui.ctx().clone();
                    self.copy_sel(&ctx);
                }
                if ui.add_enabled(self.sel.is_some(), egui::Button::new("Cut   Ctrl+X")).clicked() {
                    let ctx = ui.ctx().clone();
                    if self.copy_sel(&ctx) {
                        self.clear_sel();
                    }
                }
                if ui.add_enabled(self.clip.is_some(), egui::Button::new("Paste at cursor   Ctrl+V")).clicked() {
                    let t = self.clip.as_ref().map(|c| c.text.clone()).unwrap_or_default();
                    self.paste(&t);
                }
                if ui.add_enabled(self.sel.is_some(), egui::Button::new("Clear selection   Del")).clicked() {
                    self.clear_sel();
                }
                if ui.add_enabled(self.sel.is_some(), egui::Button::new("Fill selection with brush")).clicked() {
                    self.fill_sel();
                }
                ui.separator();
                if ui.button("Clear screen").clicked() {
                    self.push_undo();
                    self.screen.clear();
                    self.changed();
                }
            });
            ui.menu_button("View", |ui| {
                ui.horizontal(|ui| {
                    ui.label("Zoom");
                    ui.add(egui::Slider::new(&mut self.zoom, 1.0..=8.0).step_by(1.0).suffix("×"));
                });
                ui.checkbox(&mut self.grid, "Show cell grid");
                ui.checkbox(&mut self.page_marks, "Mark every 25 rows (one C64 screen)");
                ui.separator();
                let has_rom = self.rom_font.is_some();
                if ui
                    .add_enabled(has_rom, egui::Checkbox::new(&mut self.use_rom, "Use C64 ROM font"))
                    .on_hover_text(match &self.rom_path {
                        Some(p) => p.display().to_string(),
                        None => "No chargen ROM loaded".into(),
                    })
                    .changed()
                {
                    self.canvas_dirty = true;
                    self.palette_dirty = true;
                }
                if ui.button("Load chargen ROM…").clicked() {
                    self.load_rom();
                }
            });
            ui.menu_button("Help", |ui| {
                if ui.button("Keyboard shortcuts   F1").clicked() {
                    self.show_help = true;
                }
            });
        });
    }

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            for t in Tool::ALL {
                if ui.selectable_label(self.tool == t, t.label()).on_hover_text(t.hint()).clicked() {
                    self.tool = t;
                    self.typing_burst = false;
                }
            }
            ui.separator();
            if ui.toggle_value(&mut self.rvs, "RVS").on_hover_text("Reverse video (Ctrl+9 on, Ctrl+0 off)").changed() {
                self.palette_dirty = true;
            }
            ui.separator();
            let mut cs = self.screen.charset;
            ui.label("Charset:");
            ui.selectable_value(&mut cs, CharSet::Upper, CharSet::Upper.label());
            ui.selectable_value(&mut cs, CharSet::Lower, CharSet::Lower.label());
            if cs != self.screen.charset {
                self.push_undo();
                self.screen.charset = cs;
                self.palette_dirty = true;
                self.changed();
            }
            ui.separator();
            ui.label("Rows:");
            ui.add(egui::DragValue::new(&mut self.rows_edit).range(1..=MAX_ROWS));
            if ui.add_enabled(self.rows_edit != self.screen.rows, egui::Button::new("Apply")).clicked() {
                if self.rows_edit < self.screen.used_rows() {
                    self.status = format!(
                        "Rows {}..{} had content and were removed (Ctrl+Z to undo)",
                        self.rows_edit + 1,
                        self.screen.used_rows()
                    );
                }
                self.push_undo();
                self.screen.resize(self.rows_edit);
                self.clamp_cursor();
                self.sel = None;
                self.changed();
            }
            if ui.button("Trim").on_hover_text("Shrink to the last row with content").clicked() {
                let used = self.screen.used_rows().max(1);
                if used != self.screen.rows {
                    self.push_undo();
                    self.screen.resize(used);
                    self.clamp_cursor();
                    self.sel = None;
                    self.changed();
                }
            }
        });
    }

    fn side_panel(&mut self, ui: &mut egui::Ui) {
        ui.heading("Colors");
        ui.label(format!("Text: {}  (Ctrl/Alt+1-8)", COLOR_NAMES[self.fg as usize]));
        let sw = 36.0;
        for row in 0..2 {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                for col in 0..8 {
                    let i = (row * 8 + col) as u8;
                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(sw, 24.0), Sense::click());
                    let [r, g, b] = PALETTE[i as usize];
                    ui.painter().rect_filled(rect, 3.0, Color32::from_rgb(r, g, b));
                    if i == self.fg {
                        ui.painter().rect_stroke(rect, 3.0, Stroke::new(3.0, Color32::YELLOW), StrokeKind::Outside);
                    } else if resp.hovered() {
                        ui.painter().rect_stroke(rect, 3.0, Stroke::new(1.0, Color32::GRAY), StrokeKind::Outside);
                    }
                    let shortcut = if i < 8 { format!("Ctrl+{}", i + 1) } else { format!("Alt+{}", i - 7) };
                    if resp.on_hover_text(format!("{}  ({shortcut})", COLOR_NAMES[i as usize])).clicked() {
                        self.fg = i;
                        self.palette_dirty = true;
                    }
                }
            });
        }
        ui.add_space(6.0);
        let mut bg = self.bg;
        egui::ComboBox::from_label("Background (preview)")
            .selected_text(COLOR_NAMES[bg as usize])
            .show_ui(ui, |ui| {
                for (i, n) in COLOR_NAMES.iter().enumerate() {
                    ui.selectable_value(&mut bg, i as u8, *n);
                }
            })
            .response
            .on_hover_text("PETSCII can't set the background color: that's up to the caller's terminal program. This only changes the preview.");
        if bg != self.bg {
            self.bg = bg;
            self.canvas_dirty = true;
            self.palette_dirty = true;
        }

        ui.separator();
        ui.heading("Characters");
        ui.label(format!("{} set{}", self.screen.charset.label(), if self.rvs { ", reversed" } else { "" }));
        if let Some(tex) = &self.palette_tex {
            let size = Vec2::new(128.0 * PAL_SCALE, 64.0 * PAL_SCALE);
            let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
            let p = ui.painter();
            p.image(tex.id(), rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
            let cs = 8.0 * PAL_SCALE;
            let grid = Stroke::new(1.0, Color32::from_black_alpha(140));
            for i in 1..16 {
                let x = rect.min.x + i as f32 * cs;
                p.line_segment([Pos2::new(x, rect.min.y), Pos2::new(x, rect.max.y)], grid);
            }
            for i in 1..8 {
                let y = rect.min.y + i as f32 * cs;
                p.line_segment([Pos2::new(rect.min.x, y), Pos2::new(rect.max.x, y)], grid);
            }
            let cell_rect = |sc: u8| {
                Rect::from_min_size(
                    rect.min + Vec2::new((sc % 16) as f32 * cs, (sc / 16) as f32 * cs),
                    Vec2::splat(cs),
                )
            };
            p.rect_stroke(cell_rect(self.brush), 0.0, Stroke::new(2.0, Color32::YELLOW), StrokeKind::Outside);
            if let Some(pos) = resp.hover_pos() {
                let rel = pos - rect.min;
                let sc = ((rel.y / cs) as u8).min(7) * 16 + ((rel.x / cs) as u8).min(15);
                p.rect_stroke(cell_rect(sc), 0.0, Stroke::new(1.0, Color32::WHITE), StrokeKind::Inside);
                let resp = resp.on_hover_text(format!(
                    "Screen code ${:02X}  PETSCII ${:02X}  {}",
                    sc,
                    petscii::screen_to_petscii(sc),
                    ui_char(sc, self.screen.charset)
                ));
                if resp.clicked() {
                    self.brush = sc;
                    if self.tool == Tool::Type || self.tool == Tool::Select || self.tool == Tool::Color {
                        self.tool = Tool::Draw;
                    }
                }
            }
        }
        ui.label(format!(
            "Brush: screen ${:02X}  PETSCII ${:02X} {}",
            self.brush | if self.rvs { 0x80 } else { 0 },
            petscii::screen_to_petscii(self.brush),
            ui_char(self.brush, self.screen.charset)
        ));

        ui.separator();
        ui.heading("Save options");
        ui.checkbox(&mut self.export.clear_screen, "Start with {CLR} (clear screen)");
        ui.checkbox(&mut self.export.set_charset, "Include charset switch code");
        ui.checkbox(&mut self.export.trailing_cr, "End with {CR}");
        let size = *self.size_cache.get_or_insert_with(|| self.screen.encode(&self.export).len());
        ui.label(format!("Stream size: {size} bytes"));
        ui.add_space(6.0);
        ui.label(egui::RichText::new(self.tool.hint()).weak().italics());
    }

    fn canvas(&mut self, ui: &mut egui::Ui) {
        let z = self.zoom;
        let cell = 8.0 * z;
        let size = Vec2::new(WIDTH as f32 * cell, self.screen.rows as f32 * cell);
        // Border-colored frame around the screen, like the C64.
        let [br, bgc, bb] = PALETTE[self.bg as usize];
        egui::Frame::new()
            .fill(Color32::from_rgb(br, bgc, bb).gamma_multiply(0.6))
            .inner_margin(12.0)
            .show(ui, |ui| {
                let (rect, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
                let rows = self.screen.rows;
                let to_cell = |p: Pos2, clamp: bool| -> Option<(usize, usize)> {
                    let rel = p - rect.min;
                    let (cx, cy) = ((rel.x / cell).floor(), (rel.y / cell).floor());
                    if clamp {
                        Some((
                            cx.clamp(0.0, WIDTH as f32 - 1.0) as usize,
                            cy.clamp(0.0, rows as f32 - 1.0) as usize,
                        ))
                    } else if cx >= 0.0 && cy >= 0.0 && (cx as usize) < WIDTH && (cy as usize) < rows {
                        Some((cx as usize, cy as usize))
                    } else {
                        None
                    }
                };
                self.hover = resp.hover_pos().and_then(|p| to_cell(p, false));

                let (pressed, down, sec_pressed, sec_down, mid_pressed, shift, pos) = ui.input(|i| {
                    (
                        i.pointer.primary_pressed(),
                        i.pointer.primary_down(),
                        i.pointer.secondary_pressed(),
                        i.pointer.secondary_down(),
                        i.pointer.button_pressed(egui::PointerButton::Middle),
                        i.modifiers.shift,
                        i.pointer.interact_pos(),
                    )
                });
                if pressed && resp.hovered() && self.pending.is_none() {
                    if let Some((x, y)) = pos.and_then(|p| to_cell(p, false)) {
                        self.stroke_active = true;
                        self.typing_burst = false;
                        self.cursor = (x, y);
                        match self.tool {
                            Tool::Draw | Tool::Color => {
                                self.push_undo();
                                self.paint(x, y);
                                self.last_paint = Some((x, y));
                            }
                            Tool::Fill => self.flood_fill(x, y),
                            Tool::Select => {
                                self.sel_anchor = Some((x, y));
                                self.sel = Some(Sel::from_points((x, y), (x, y)));
                            }
                            Tool::Type => {}
                        }
                    }
                }
                if self.stroke_active && down {
                    if let Some((x, y)) = pos.and_then(|p| to_cell(p, true)) {
                        match self.tool {
                            Tool::Draw | Tool::Color if self.last_paint != Some((x, y)) => {
                                // fill gaps when the mouse moves fast
                                if let Some(last) = self.last_paint {
                                    self.stroke_line(last, (x, y), false);
                                } else {
                                    self.paint(x, y);
                                }
                                self.last_paint = Some((x, y));
                            }
                            Tool::Select => {
                                if let Some(a) = self.sel_anchor {
                                    self.sel = Some(Sel::from_points(a, (x, y)));
                                }
                            }
                            _ => {}
                        }
                    }
                }
                if !down {
                    self.stroke_active = false;
                    self.last_paint = None;
                }
                // Middle-click or Shift+right-click: pick up character + color.
                // Right-click / right-drag: erase (any tool).
                if (mid_pressed || (sec_pressed && shift)) && resp.hovered() && self.pending.is_none() {
                    if let Some((x, y)) = self.hover {
                        self.pick(x, y);
                    }
                } else if sec_pressed && !self.stroke_active && resp.hovered() && self.pending.is_none() {
                    if let Some((x, y)) = pos.and_then(|p| to_cell(p, false)) {
                        self.push_undo();
                        self.typing_burst = false;
                        self.erase_active = true;
                        self.erase(x, y);
                        self.last_erase = Some((x, y));
                    }
                }
                if self.erase_active && sec_down {
                    if let Some(cell) = pos.and_then(|p| to_cell(p, true)) {
                        if self.last_erase != Some(cell) {
                            let from = self.last_erase.unwrap_or(cell);
                            self.stroke_line(from, cell, true);
                            self.last_erase = Some(cell);
                        }
                    }
                }
                if !sec_down {
                    self.erase_active = false;
                    self.last_erase = None;
                }

                // ---- draw
                let painter = ui.painter();
                if let Some(tex) = &self.canvas_tex {
                    painter.image(tex.id(), rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                }
                let clip = ui.clip_rect();
                if self.grid && z >= 2.0 {
                    let stroke = Stroke::new(1.0, Color32::from_white_alpha(18));
                    for i in 1..WIDTH {
                        let x = rect.min.x + i as f32 * cell;
                        painter.line_segment([Pos2::new(x, rect.min.y.max(clip.min.y)), Pos2::new(x, rect.max.y.min(clip.max.y))], stroke);
                    }
                    let first = ((clip.min.y - rect.min.y) / cell).max(1.0) as usize;
                    let last = (((clip.max.y - rect.min.y) / cell) as usize + 1).min(self.screen.rows);
                    for i in first..last {
                        let y = rect.min.y + i as f32 * cell;
                        painter.line_segment([Pos2::new(rect.min.x, y), Pos2::new(rect.max.x, y)], stroke);
                    }
                }
                if self.page_marks {
                    let stroke = Stroke::new(2.0, Color32::from_rgba_unmultiplied(255, 200, 0, 110));
                    let mut r = 25;
                    while r < self.screen.rows {
                        let y = rect.min.y + r as f32 * cell;
                        painter.line_segment([Pos2::new(rect.min.x, y), Pos2::new(rect.max.x, y)], stroke);
                        painter.text(
                            Pos2::new(rect.max.x + 2.0, y),
                            egui::Align2::LEFT_CENTER,
                            format!("{r}"),
                            egui::FontId::monospace(10.0),
                            Color32::from_rgb(255, 200, 0),
                        );
                        r += 25;
                    }
                }
                let cell_rect = |x: usize, y: usize, w: usize, h: usize| {
                    Rect::from_min_size(
                        rect.min + Vec2::new(x as f32 * cell, y as f32 * cell),
                        Vec2::new(w as f32 * cell, h as f32 * cell),
                    )
                };
                if let Some(s) = self.sel {
                    let r = cell_rect(s.x0, s.y0, s.w(), s.h());
                    painter.rect_filled(r, 0.0, Color32::from_rgba_unmultiplied(80, 160, 255, 50));
                    painter.rect_stroke(r, 0.0, Stroke::new(2.0, Color32::from_rgb(80, 160, 255)), StrokeKind::Inside);
                }
                if let Some((x, y)) = self.hover {
                    painter.rect_stroke(cell_rect(x, y, 1, 1), 0.0, Stroke::new(1.0, Color32::from_white_alpha(160)), StrokeKind::Inside);
                }
                // cursor
                let blink = ui.input(|i| i.time) % 1.0 < 0.6;
                let (cx, cy) = self.cursor;
                if self.tool == Tool::Type {
                    if blink {
                        painter.rect_filled(cell_rect(cx, cy, 1, 1), 0.0, Color32::from_white_alpha(110));
                    }
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
                } else {
                    painter.rect_stroke(cell_rect(cx, cy, 1, 1), 0.0, Stroke::new(1.0, Color32::from_rgb(255, 120, 0)), StrokeKind::Inside);
                }
                // keep the cursor in view while typing
                if self.tool == Tool::Type && self.typing_burst {
                    ui.scroll_to_rect(cell_rect(cx, cy, 1, 1), None);
                }
            });
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let (x, y) = self.hover.unwrap_or(self.cursor);
            let c = self.screen.get(x, y);
            ui.monospace(format!(
                "Col {:2} Row {:3} | ${:02X} {:3} {} | Cursor {},{} | {} rows",
                x,
                y,
                c.code,
                ui_char(c.code, self.screen.charset),
                COLOR_NAMES[c.color as usize],
                self.cursor.0,
                self.cursor.1,
                self.screen.rows
            ));
            ui.separator();
            ui.label(&self.status);
        });
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        if self.pending.is_some() {
            let mut choice = None;
            egui::Modal::new(egui::Id::unique("unsaved")).show(ctx, |ui| {
                ui.heading("Unsaved changes");
                ui.label(format!("Save changes to {}?", self.stem()));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("Save").clicked() {
                        choice = Some(0);
                    }
                    if ui.button("Don't save").clicked() {
                        choice = Some(1);
                    }
                    if ui.button("Cancel").clicked() {
                        choice = Some(2);
                    }
                });
            });
            match choice {
                Some(0) => {
                    if self.save() {
                        let p = self.pending.take().unwrap();
                        self.run_pending(p);
                    }
                }
                Some(1) => {
                    let p = self.pending.take().unwrap();
                    self.modified = false;
                    self.run_pending(p);
                }
                Some(2) => self.pending = None,
                _ => {}
            }
        }
        if self.allow_close {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }

        egui::Window::new("Keyboard shortcuts")
            .open(&mut self.show_help)
            .resizable(false)
            .show(ctx, |ui| {
                egui::Grid::new("keys").striped(true).show(ui, |ui| {
                    for (k, d) in [
                        ("F2 / F3 / F4 / F5 / F6", "Draw / Type / Color / Fill / Select tool"),
                        ("Ctrl+1 … Ctrl+8", "Colors 1-8 (black … yellow), like CTRL on a C64"),
                        ("Alt+1 … Alt+8", "Colors 9-16 (orange … light grey), like C= on a C64"),
                        ("Ctrl+9 / Ctrl+0", "Reverse on / off"),
                        ("Right-click / right-drag", "Erase (works in every tool)"),
                        ("Middle-click / Shift+right-click", "Pick up character, color and reverse from the screen"),
                        ("Arrows", "Move the cursor"),
                        ("Space (Draw tool)", "Stamp the brush at the cursor and move right"),
                        ("Enter / Backspace / Del / Ins", "Text editing in the Type tool"),
                        ("Ctrl+C / Ctrl+X / Ctrl+V", "Copy / cut selection, paste at cursor"),
                        ("Del (Select tool)", "Clear selection"),
                        ("Ctrl+A", "Select all"),
                        ("Ctrl+Z / Ctrl+Y", "Undo / redo"),
                        ("Ctrl+N / Ctrl+O / Ctrl+S", "New / open / save (Ctrl+Shift+S = save as)"),
                        ("Ctrl + / Ctrl -", "Zoom in / out"),
                    ] {
                        ui.monospace(k);
                        ui.label(d);
                        ui.end_row();
                    }
                });
                ui.add_space(6.0);
                ui.label("Pasting text from another program types it at the cursor; pasting something copied in this editor keeps colors and reverse.");
            });
    }

    fn update_title(&mut self, ctx: &egui::Context) {
        let name = self
            .path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "untitled".into());
        let t = format!("{}{} — PETSCII Edit", name, if self.modified { " *" } else { "" });
        if t != self.title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(t.clone()));
            self.title = t;
        }
    }
}

impl eframe::App for EditorApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();

        // Ask before closing with unsaved changes.
        if ctx.input(|i| i.viewport().close_requested()) && self.modified && !self.allow_close {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.pending = Some(Pending::Quit);
        }
        // Files dropped onto the window
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect());
        if let Some(p) = dropped.into_iter().next() {
            self.request(Pending::OpenPath(p));
        }

        self.handle_input(&ctx);
        self.refresh_textures(&ctx);
        self.update_title(&ctx);

        egui::Panel::top("menu").show(ui, |ui| {
            self.menu_bar(ui);
            ui.add_space(2.0);
            self.toolbar(ui);
            ui.add_space(2.0);
        });
        egui::Panel::bottom("status").show(ui, |ui| self.status_bar(ui));
        egui::Panel::left("side").resizable(false).default_size(350.0).show(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| self.side_panel(ui));
        });
        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::both().auto_shrink(false).show(ui, |ui| self.canvas(ui));
        });

        self.dialogs(&ctx);
    }
}
