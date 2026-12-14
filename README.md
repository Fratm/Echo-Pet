# PETSCII Edit

A standalone desktop editor for C64 PETSCII screens, written in Rust (egui).
It saves raw PETSCII byte streams (`.seq`). These are the files a BBS sends
as-is to C64 callers: color codes, {RVS ON}/{RVS OFF}, {CLR} and the
charset switch are all included.

## Build

    cargo build --release
    ./target/release/petscii-edit [file.seq]

Linux is the main target (X11 and Wayland, OpenGL). The same source builds on
Windows and macOS. You don't need any `-devel` packages: file dialogs go through
the XDG desktop portal, which Fedora Workstation already ships.

## Editing

| Tool | What it does |
|---|---|
| Draw (F2) | Left-drag paints the brush character. Space stamps the brush at the cursor. |
| Type (F3) | Click to place the cursor, then type like the C64 screen editor. |
| Color (F4) | Recolors cells without changing the characters. |
| Fill (F5) | Flood-fills an area of identical cells. |
| Select (F6) | Rectangle select. Ctrl+C/X/V, Del clears it, Edit > Fill fills it. |

- **Ctrl+1…8 / Alt+1…8** pick colors (the CTRL and C= rows of a C64).
- **Ctrl+9 / Ctrl+0** turn RVS on/off.
- **Right-click / right-drag** erases, in any tool. **Middle-click** or **Shift+right-click** picks up a cell's character, color and reverse.
- Pasting text from another program types it in. Pasting cells copied in the editor keeps colors.
- The canvas is 40 columns, 1–1000 rows. The yellow lines mark each 25-row C64 screen.
- **Upper/Graphics vs Lower/Upper** is a whole-screen setting, the same as on a real C64.
- The **Background** color is preview only, because PETSCII can't set it. The caller's terminal program decides it.

## File format notes

- A row shorter than 40 columns ends with {CR}. A full 40-column row gets no CR,
  because the C64 cursor wraps by itself and a CR there would add a blank line.
- {CR} turns reverse off on a C64. The encoder re-sends {RVS ON} where it's needed.
- Spaces don't trigger color codes, so the output stays small.
- On load, the file is played back on a virtual screen that grows downward instead
  of scrolling. Cursor moves, HOME, CLR, DEL and INST are handled.

## Real C64 font (optional)

The built-in font is original: letters come from the public-domain font8x8, and
the graphics characters are drawn in code. For a pixel-exact look, use
**View > Load chargen ROM…** and pick a 4096-byte `chargen` file, either from
VICE or dumped from your own C64. The editor keeps a copy in
`~/.config/petscii-edit/chargen` and loads it automatically after that. It also
checks the usual VICE paths and `$PETSCII_CHARGEN`.

## Command line (no window)

    petscii-edit --dump menu.seq                  # show {CODES} spelled out
    petscii-edit --to-png menu.seq menu.png --zoom 2
    petscii-edit --to-ascii menu.seq menu.txt     # ASCII fallback version
    petscii-edit --to-utf8 menu.seq menu.txt
    petscii-edit --from-text menu.txt menu.seq [--upper] [--color 14]

`--to-ascii` produces the plain ASCII version of a PETSCII screen, for callers
whose terminals don't support PETSCII.
