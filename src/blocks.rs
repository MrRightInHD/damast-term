//! Find command blocks in the cell grid.
//!
//! The shell integration marks the cells of every prompt and every output
//! with an invisible link ("dmst-p-<n>" or "dmst-o-<n>"). This module searches
//! the grid for these marks.

use alacritty_terminal::event::EventListener;
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line, Point};
use alacritty_terminal::term::Term;
use alacritty_terminal::term::cell::{Cell, Flags};

use crate::shell::{OUTPUT_LINK, PROMPT_LINK};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Prompt(u64),
    Output(u64),
}

/// Mark of a cell, if any.
pub fn mark_of(cell: &Cell) -> Option<Mark> {
    // Fast exit: cells without extra data have no link
    cell.extra.as_ref()?;
    let link = cell.hyperlink()?;
    let id = link.id();
    if let Some(n) = id.strip_prefix(PROMPT_LINK) {
        n.parse().ok().map(Mark::Prompt)
    } else if let Some(n) = id.strip_prefix(OUTPUT_LINK) {
        n.parse().ok().map(Mark::Output)
    } else {
        None
    }
}

pub fn topmost_line<T>(term: &Term<T>) -> i32 {
    -(term.grid().history_size() as i32)
}

pub fn bottommost_line<T>(term: &Term<T>) -> i32 {
    term.screen_lines() as i32 - 1
}

/// Prompt number, if the line contains a prompt.
pub fn line_prompt<T>(term: &Term<T>, line: i32) -> Option<u64> {
    let row = &term.grid()[Line(line)];
    (0..term.columns()).find_map(|c| match mark_of(&row[Column(c)]) {
        Some(Mark::Prompt(id)) => Some(id),
        _ => None,
    })
}

/// All lines with a prompt in the whole scrollback: (line, prompt number).
pub fn all_prompts<T>(term: &Term<T>) -> Vec<(i32, u64)> {
    let mut result: Vec<(i32, u64)> = Vec::new();
    for line in topmost_line(term)..=bottommost_line(term) {
        if let Some(id) = line_prompt(term, line) {
            // Count multi-line prompts only once
            if result.last().map(|(_, last)| *last) != Some(id) {
                result.push((line, id));
            }
        }
    }
    result
}

/// Finds the prompt a line belongs to (searching upwards, limited).
pub fn prompt_above<T>(term: &Term<T>, line: i32, limit: usize) -> Option<(i32, u64)> {
    let top = topmost_line(term);
    let mut current = line;
    let mut steps = 0;
    while current >= top && steps <= limit {
        if let Some(id) = line_prompt(term, current) {
            // For multi-line prompts return the first line
            let mut first = current;
            while first > top && line_prompt(term, first - 1) == Some(id) {
                first -= 1;
            }
            return Some((first, id));
        }
        current -= 1;
        steps += 1;
    }
    None
}

/// Text of a line without trailing spaces.
fn line_text<T>(term: &Term<T>, line: i32) -> String {
    let row = &term.grid()[Line(line)];
    let mut text = String::new();
    for c in 0..term.columns() {
        let cell = &row[Column(c)];
        if cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
            continue;
        }
        text.push(cell.c);
        if let Some(extra) = cell.zerowidth() {
            text.extend(extra);
        }
    }
    text.trim_end().to_string()
}

fn line_wraps<T>(term: &Term<T>, line: i32) -> bool {
    let row = &term.grid()[Line(line)];
    let last = term.columns().saturating_sub(1);
    row[Column(last)].flags.contains(Flags::WRAPLINE)
}

/// Output of a command as text (without prompt and input).
pub fn output_text<T>(term: &Term<T>, prompt: u64) -> Option<String> {
    let (output_start, end) = output_range(term, prompt)?;
    let mut text = String::new();
    for line in output_start..=end {
        text.push_str(&line_text(term, line));
        if !line_wraps(term, line) {
            text.push('\n');
        }
    }
    Some(text.trim_end_matches('\n').to_string())
}

/// First and last line of a command's output.
pub fn output_range<T>(term: &Term<T>, prompt: u64) -> Option<(i32, i32)> {
    let top = topmost_line(term);
    let bottom = bottommost_line(term);
    let start = (top..=bottom).find(|&l| line_prompt(term, l) == Some(prompt))?;
    // End: the next different prompt
    let end = (start + 1..=bottom)
        .find(|&l| line_prompt(term, l).is_some_and(|id| id != prompt))
        .map(|l| l - 1)
        .unwrap_or(bottom);
    // Start of the output: first line with this command's output mark
    let output_start = (start..=end).find(|&l| {
        let row = &term.grid()[Line(l)];
        (0..term.columns()).any(|c| mark_of(&row[Column(c)]) == Some(Mark::Output(prompt)))
    })?;
    Some((output_start, end))
}

/// Where the input of the current prompt starts (cell after the prompt).
pub fn input_start<T: EventListener>(term: &Term<T>, prompt: u64) -> Option<Point> {
    let cursor = term.grid().cursor.point;
    let top = topmost_line(term).max(cursor.line.0 - 30);
    let columns = term.columns();
    for line in (top..=cursor.line.0).rev() {
        let row = &term.grid()[Line(line)];
        if let Some(c) = (0..columns).rev().find(|&c| mark_of(&row[Column(c)]) == Some(Mark::Prompt(prompt))) {
            return Some(if c + 1 < columns {
                Point::new(Line(line), Column(c + 1))
            } else {
                Point::new(Line(line + 1), Column(0))
            });
        }
    }
    None
}

/// Cells of the current input: from the start of the input to the end of the
/// (possibly wrapped) line the cursor is in.
pub fn input_cells<T>(term: &Term<T>, start: Point) -> Vec<(Point, char)> {
    let cursor = term.grid().cursor.point;
    let columns = term.columns();
    let bottom = bottommost_line(term);
    if start.line > cursor.line || start.line.0 > bottom {
        return Vec::new();
    }
    let mut end_line = cursor.line.0;
    while end_line < bottom && line_wraps(term, end_line) {
        end_line += 1;
    }
    let mut cells = Vec::new();
    for line in start.line.0..=end_line {
        let row = &term.grid()[Line(line)];
        let from = if line == start.line.0 { start.column.0 } else { 0 };
        for c in from..columns {
            let cell = &row[Column(c)];
            if cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
                continue;
            }
            cells.push((Point::new(Line(line), Column(c)), cell.c));
        }
    }
    // Remove trailing spaces, but never cut before the cursor
    while let Some((point, c)) = cells.last() {
        if (*c == ' ' || *c == '\0') && *point >= cursor {
            cells.pop();
        } else {
            break;
        }
    }
    cells
}
