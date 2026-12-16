use std::collections::VecDeque;
use vte::{Params, Perform};

/// Terminal foreground/background color decoded from ANSI SGR escape codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnsiColor {
    Default,
    Indexed(u8),
    Rgb(u8, u8, u8),
}

impl AnsiColor {
    /// Convert ANSI color into 0xRRGGBB using the active theme's 16-color ANSI palette.
    pub fn to_rgb_u32(self, default_rgb: u32, palette: &[u32; 16]) -> u32 {
        match self {
            Self::Default => default_rgb,
            Self::Rgb(r, g, b) => ((r as u32) << 16) | ((g as u32) << 8) | (b as u32),
            Self::Indexed(idx) => match idx {
                0..=15 => palette[idx as usize],
                16..=231 => {
                    let n = idx - 16;
                    let r = (n / 36) * 51;
                    let g = ((n / 6) % 6) * 51;
                    let b = (n % 6) * 51;
                    ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
                }
                232..=255 => {
                    let v = 8 + (idx - 232) * 10;
                    ((v as u32) << 16) | ((v as u32) << 8) | (v as u32)
                }
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TermCell {
    pub ch: char,
    pub fg: AnsiColor,
    pub bg: AnsiColor,
    pub bold: bool,
}

impl Default for TermCell {
    fn default() -> Self {
        Self {
            ch: ' ',
            fg: AnsiColor::Default,
            bg: AnsiColor::Default,
            bold: false,
        }
    }
}

/// VT100/ANSI terminal screen grid with scrollback ring buffer.
pub struct TerminalScreen {
    pub rows: usize,
    pub cols: usize,
    pub cursor_row: usize,
    pub cursor_col: usize,
    grid: Vec<Vec<TermCell>>,
    scrollback: VecDeque<Vec<TermCell>>,
    max_scrollback: usize,
    fg: AnsiColor,
    bg: AnsiColor,
    bold: bool,
}

impl TerminalScreen {
    pub fn new(rows: usize, cols: usize, max_scrollback: usize) -> Self {
        let rows = rows.max(4);
        let cols = cols.max(20);
        Self {
            rows,
            cols,
            cursor_row: 0,
            cursor_col: 0,
            grid: vec![vec![TermCell::default(); cols]; rows],
            scrollback: VecDeque::with_capacity(max_scrollback.min(4096)),
            max_scrollback,
            fg: AnsiColor::Default,
            bg: AnsiColor::Default,
            bold: false,
        }
    }

    pub fn resize(&mut self, rows: usize, cols: usize) {
        let rows = rows.max(4);
        let cols = cols.max(20);
        self.rows = rows;
        self.cols = cols;
        self.grid.resize_with(rows, || vec![TermCell::default(); cols]);
        for line in &mut self.grid {
            line.resize(cols, TermCell::default());
        }
        self.cursor_row = self.cursor_row.min(rows - 1);
        self.cursor_col = self.cursor_col.min(cols - 1);
    }

    /// Return visible screen rows (each trimmed of trailing empty cells for crisp rendering).
    pub fn visible_lines(&self) -> Vec<Vec<TermCell>> {
        self.grid.clone()
    }

    pub fn all_lines_with_scrollback(&self) -> Vec<Vec<TermCell>> {
        let mut out = Vec::with_capacity(self.scrollback.len() + self.grid.len());
        out.extend(self.scrollback.iter().cloned());
        out.extend(self.grid.iter().cloned());
        out
    }

    fn newline(&mut self) {
        if self.cursor_row + 1 < self.rows {
            self.cursor_row += 1;
        } else {
            let popped = self.grid.remove(0);
            if self.scrollback.len() >= self.max_scrollback {
                self.scrollback.pop_front();
            }
            self.scrollback.push_back(popped);
            self.grid.push(vec![TermCell::default(); self.cols]);
        }
    }

    fn apply_sgr(&mut self, params: &Params) {
        let flat: Vec<u16> = params.iter().map(|p| p.first().copied().unwrap_or(0)).collect();
        if flat.is_empty() {
            self.fg = AnsiColor::Default;
            self.bg = AnsiColor::Default;
            self.bold = false;
            return;
        }

        let mut i = 0;
        while i < flat.len() {
            match flat[i] {
                0 => {
                    self.fg = AnsiColor::Default;
                    self.bg = AnsiColor::Default;
                    self.bold = false;
                }
                1 => self.bold = true,
                22 => self.bold = false,
                30..=37 => self.fg = AnsiColor::Indexed((flat[i] - 30) as u8),
                39 => self.fg = AnsiColor::Default,
                40..=47 => self.bg = AnsiColor::Indexed((flat[i] - 40) as u8),
                49 => self.bg = AnsiColor::Default,
                90..=97 => self.fg = AnsiColor::Indexed((flat[i] - 90 + 8) as u8),
                100..=107 => self.bg = AnsiColor::Indexed((flat[i] - 100 + 8) as u8),
                38 if i + 2 < flat.len() && flat[i + 1] == 5 => {
                    self.fg = AnsiColor::Indexed(flat[i + 2] as u8);
                    i += 2;
                }
                38 if i + 4 < flat.len() && flat[i + 1] == 2 => {
                    self.fg = AnsiColor::Rgb(flat[i + 2] as u8, flat[i + 3] as u8, flat[i + 4] as u8);
                    i += 4;
                }
                48 if i + 2 < flat.len() && flat[i + 1] == 5 => {
                    self.bg = AnsiColor::Indexed(flat[i + 2] as u8);
                    i += 2;
                }
                48 if i + 4 < flat.len() && flat[i + 1] == 2 => {
                    self.bg = AnsiColor::Rgb(flat[i + 2] as u8, flat[i + 3] as u8, flat[i + 4] as u8);
                    i += 4;
                }
                _ => {}
            }
            i += 1;
        }
    }
}

impl Perform for TerminalScreen {
    fn print(&mut self, c: char) {
        if self.cursor_col >= self.cols {
            self.cursor_col = 0;
            self.newline();
        }
        self.grid[self.cursor_row][self.cursor_col] = TermCell {
            ch: c,
            fg: self.fg,
            bg: self.bg,
            bold: self.bold,
        };
        self.cursor_col += 1;
    }

    fn execute(&mut self, byte: u8) {
        match byte {
            b'\r' => self.cursor_col = 0,
            b'\n' => {
                self.newline();
            }
            0x08 => {
                self.cursor_col = self.cursor_col.saturating_sub(1);
            }
            b'\t' => {
                let next_tab = ((self.cursor_col / 8) + 1) * 8;
                self.cursor_col = next_tab.min(self.cols - 1);
            }
            _ => {}
        }
    }

    fn csi_dispatch(&mut self, params: &Params, _intermediates: &[u8], _ignore: bool, action: char) {
        let p = |idx: usize, default: usize| -> usize {
            params
                .iter()
                .nth(idx)
                .and_then(|s| s.first().copied())
                .map(|v| if v == 0 { default } else { v as usize })
                .unwrap_or(default)
        };

        match action {
            'm' => self.apply_sgr(params),
            'H' | 'f' => {
                let row = p(0, 1).saturating_sub(1).min(self.rows - 1);
                let col = p(1, 1).saturating_sub(1).min(self.cols - 1);
                self.cursor_row = row;
                self.cursor_col = col;
            }
            'A' => self.cursor_row = self.cursor_row.saturating_sub(p(0, 1)),
            'B' => self.cursor_row = (self.cursor_row + p(0, 1)).min(self.rows - 1),
            'C' => self.cursor_col = (self.cursor_col + p(0, 1)).min(self.cols - 1),
            'D' => self.cursor_col = self.cursor_col.saturating_sub(p(0, 1)),
            'G' => self.cursor_col = p(0, 1).saturating_sub(1).min(self.cols - 1),
            'J' => {
                let mode = params
                    .iter()
                    .next()
                    .and_then(|s| s.first().copied())
                    .unwrap_or(0);
                match mode {
                    2 | 3 => {
                        for row in &mut self.grid {
                            row.fill(TermCell::default());
                        }
                        self.cursor_row = 0;
                        self.cursor_col = 0;
                    }
                    0 => {
                        for col in self.cursor_col..self.cols {
                            self.grid[self.cursor_row][col] = TermCell::default();
                        }
                        for row in (self.cursor_row + 1)..self.rows {
                            self.grid[row].fill(TermCell::default());
                        }
                    }
                    _ => {}
                }
            }
            'K' => {
                let mode = params
                    .iter()
                    .next()
                    .and_then(|s| s.first().copied())
                    .unwrap_or(0);
                match mode {
                    0 => {
                        for col in self.cursor_col..self.cols {
                            self.grid[self.cursor_row][col] = TermCell::default();
                        }
                    }
                    1 => {
                        for col in 0..=self.cursor_col.min(self.cols - 1) {
                            self.grid[self.cursor_row][col] = TermCell::default();
                        }
                    }
                    2 => self.grid[self.cursor_row].fill(TermCell::default()),
                    _ => {}
                }
            }
            _ => {}
        }
    }
}
