//! Terminal grid: an `alacritty_terminal` `Term` fed with PTY output,
//! exposing the visible cells for the UI to draw.

use alacritty_terminal::event::VoidListener;
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::Config as TermConfig;
use alacritty_terminal::vte::ansi::{ClearMode, Color, Handler, NamedColor, Processor};
use alacritty_terminal::Term;

/// Dimensions adapter for `alacritty_terminal`.
#[derive(Clone, Copy, Debug)]
pub struct GridSize {
    pub lines: usize,
    pub columns: usize,
}

impl Dimensions for GridSize {
    fn total_lines(&self) -> usize {
        self.lines
    }

    fn screen_lines(&self) -> usize {
        self.lines
    }

    fn columns(&self) -> usize {
        self.columns
    }
}

/// One visible cell, ready for the UI to draw.
#[derive(Debug, Clone, Copy)]
pub struct CellView {
    pub line: usize,
    pub col: usize,
    pub ch: char,
    pub fg: [u8; 3],
    /// `None` means the default terminal background.
    pub bg: Option<[u8; 3]>,
    pub bold: bool,
    pub underline: bool,
    pub inverse: bool,
}

/// Standard 16-colour ANSI palette (xterm defaults).
const ANSI16: [[u8; 3]; 16] = [
    [0, 0, 0],       // Black
    [205, 49, 49],   // Red
    [13, 188, 121],  // Green
    [229, 229, 16],  // Yellow
    [36, 114, 200],  // Blue
    [188, 63, 188],  // Magenta
    [17, 168, 205],  // Cyan
    [229, 229, 229], // White
    [102, 102, 102], // Bright black
    [255, 0, 0],     // Bright red
    [0, 255, 0],     // Bright green
    [255, 255, 0],   // Bright yellow
    [92, 92, 255],   // Bright blue
    [255, 0, 255],   // Bright magenta
    [0, 255, 255],   // Bright cyan
    [255, 255, 255], // Bright white
];

fn ansi256(index: u8) -> [u8; 3] {
    match index {
        0..=15 => ANSI16[index as usize],
        16..=231 => {
            let i = index - 16;
            let r = i / 36;
            let g = (i % 36) / 6;
            let b = i % 6;
            let conv = |v: u8| if v == 0 { 0 } else { 55 + v * 40 };
            [conv(r), conv(g), conv(b)]
        }
        _ => {
            let v = 8 + (index - 232) * 10;
            [v, v, v]
        }
    }
}

fn named_color(color: NamedColor, fg_default: [u8; 3], bg_default: [u8; 3]) -> [u8; 3] {
    use NamedColor::*;
    match color {
        Black => ANSI16[0],
        Red => ANSI16[1],
        Green => ANSI16[2],
        Yellow => ANSI16[3],
        Blue => ANSI16[4],
        Magenta => ANSI16[5],
        Cyan => ANSI16[6],
        White => ANSI16[7],
        BrightBlack => ANSI16[8],
        BrightRed => ANSI16[9],
        BrightGreen => ANSI16[10],
        BrightYellow => ANSI16[11],
        BrightBlue => ANSI16[12],
        BrightMagenta => ANSI16[13],
        BrightCyan => ANSI16[14],
        BrightWhite => ANSI16[15],
        Foreground | BrightForeground => fg_default,
        Background => bg_default,
        Cursor => fg_default,
        DimBlack => [64, 64, 64],
        DimRed => [128, 32, 32],
        DimGreen => [32, 128, 32],
        DimYellow => [128, 128, 32],
        DimBlue => [32, 32, 128],
        DimMagenta => [128, 32, 128],
        DimCyan => [32, 128, 128],
        DimWhite => [160, 160, 160],
        DimForeground => {
            let [r, g, b] = fg_default;
            [r * 2 / 3, g * 2 / 3, b * 2 / 3]
        }
    }
}

fn resolve_color(color: &Color, fg_default: [u8; 3], bg_default: [u8; 3]) -> [u8; 3] {
    match color {
        Color::Spec(rgb) => [rgb.r, rgb.g, rgb.b],
        Color::Indexed(i) => ansi256(*i),
        Color::Named(named) => named_color(*named, fg_default, bg_default),
    }
}

pub struct TerminalGrid {
    term: Term<VoidListener>,
    parser: Processor,
    cols: usize,
    rows: usize,
    fg_default: [u8; 3],
    bg_default: [u8; 3],
}

impl TerminalGrid {
    pub fn new(cols: usize, rows: usize, fg_default: [u8; 3], bg_default: [u8; 3]) -> Self {
        let size = GridSize {
            lines: rows.max(1),
            columns: cols.max(1),
        };
        let term = Term::new(TermConfig::default(), &size, VoidListener);
        Self {
            term,
            parser: Processor::new(),
            cols: cols.max(1),
            rows: rows.max(1),
            fg_default,
            bg_default,
        }
    }

    /// Feed raw PTY output into the grid.
    pub fn feed(&mut self, bytes: &[u8]) {
        self.parser.advance(&mut self.term, bytes);
    }

    pub fn resize(&mut self, cols: usize, rows: usize) {
        let (cols, rows) = (cols.max(1), rows.max(1));
        if cols == self.cols && rows == self.rows {
            return;
        }
        self.cols = cols;
        self.rows = rows;
        self.term.resize(GridSize {
            lines: rows,
            columns: cols,
        });
    }

    pub fn cols(&self) -> usize {
        self.cols
    }

    pub fn rows(&self) -> usize {
        self.rows
    }

    /// Visible cells in reading order.
    pub fn cells(&self) -> Vec<CellView> {
        let content = self.term.renderable_content();
        let mut out = Vec::with_capacity(self.cols * self.rows);
        for indexed in content.display_iter {
            let cell = indexed.cell;
            let point = indexed.point;
            let mut fg = resolve_color(&cell.fg, self.fg_default, self.bg_default);
            let mut bg = resolve_color(&cell.bg, self.fg_default, self.bg_default);
            let inverse = cell.flags.contains(Flags::INVERSE);
            if inverse {
                std::mem::swap(&mut fg, &mut bg);
            }
            let is_default_bg = cell.bg == Color::Named(NamedColor::Background) && !inverse;
            out.push(CellView {
                line: point.line.0.max(0) as usize,
                col: point.column.0,
                ch: cell.c,
                fg,
                bg: if is_default_bg { None } else { Some(bg) },
                bold: cell.flags.contains(Flags::BOLD),
                underline: cell.flags.contains(Flags::UNDERLINE),
                inverse,
            });
        }
        out
    }

    /// Cursor position as (line, column) in visible coordinates.
    pub fn cursor(&self) -> (usize, usize) {
        let content = self.term.renderable_content();
        let point = content.cursor.point;
        (point.line.0.max(0) as usize, point.column.0)
    }

    /// How many lines of scrollback are currently shown (0 = bottom).
    pub fn display_offset(&self) -> usize {
        self.term.renderable_content().display_offset
    }

    /// Scroll the viewport: positive `delta` shows older lines.
    pub fn scroll(&mut self, delta: i32) {
        self.term.scroll_display(Scroll::Delta(delta));
    }

    pub fn scroll_to_bottom(&mut self) {
        self.term.scroll_display(Scroll::Bottom);
    }

    /// Clear the scrollback history (Ctrl+K).
    pub fn clear_scrollback(&mut self) {
        self.term.clear_screen(ClearMode::Saved);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid() -> TerminalGrid {
        TerminalGrid::new(20, 5, [205, 214, 244], [30, 30, 46])
    }

    fn visible_text(g: &TerminalGrid) -> String {
        let mut lines: Vec<Vec<char>> = vec![vec![' '; g.cols()]; g.rows()];
        for cell in g.cells() {
            if cell.line < g.rows() && cell.col < g.cols() {
                lines[cell.line][cell.col] = cell.ch;
            }
        }
        lines
            .iter()
            .map(|l| l.iter().collect::<String>().trim_end().to_string())
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn plain_text_lands_in_grid() {
        let mut g = grid();
        g.feed(b"hello");
        assert!(visible_text(&g).starts_with("hello"));
    }

    #[test]
    fn newline_and_carriage_return() {
        let mut g = grid();
        g.feed(b"one\r\ntwo");
        let text = visible_text(&g);
        assert!(text.starts_with("one\ntwo"));
    }

    #[test]
    fn cursor_moves_with_text() {
        let mut g = grid();
        g.feed(b"abc");
        assert_eq!(g.cursor(), (0, 3));
    }

    #[test]
    fn ansi_colour_is_parsed() {
        let mut g = grid();
        g.feed(b"\x1b[31mred\x1b[0m");
        let cells = g.cells();
        let first = cells.iter().find(|c| c.ch == 'r').unwrap();
        assert_eq!(first.fg, [205, 49, 49]);
        assert!(!first.bold);
    }

    #[test]
    fn resize_keeps_text() {
        let mut g = grid();
        g.feed(b"hello");
        g.resize(40, 10);
        assert_eq!(g.cols(), 40);
        assert_eq!(g.rows(), 10);
        assert!(visible_text(&g).starts_with("hello"));
    }

    #[test]
    fn scrollback_and_scroll_to_bottom() {
        let mut g = grid();
        for i in 0..10 {
            g.feed(format!("line{i}\r\n").as_bytes());
        }
        g.scroll(3);
        assert!(g.display_offset() > 0);
        g.scroll_to_bottom();
        assert_eq!(g.display_offset(), 0);
    }
}
