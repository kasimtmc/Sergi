//! A big window's choices, kept apart from the UI: whether the window is wide, how many columns it fits, where the
//! keyboard's focus goes in a grid of day sections, which cells a selection box covers.
//!
//! A grid here is its entries as the UI lays them out: a header takes a row of its own, items fill rows of `columns`.

use crate::GridEntry;

/// The width (dp) from which the wide arrangement is used (Material's medium window).
pub const WIDE_FROM_DP: f32 = 600.0;
/// A cell's width (dp) the columns aim at.
pub const CELL_DP: f32 = 180.0;

pub fn is_wide(width_dp: f32) -> bool {
    width_dp >= WIDE_FROM_DP
}

/// The columns a width fits, 2 to 12.
pub fn columns_for(width_dp: f32) -> u32 {
    ((width_dp / CELL_DP).round() as u32).clamp(2, 12)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
}

/// The grid's rows: each a list of entry indices (a header's row holds the header alone) and whether it is items.
fn rows(entries: &[GridEntry], columns: u32) -> Vec<(bool, Vec<usize>)> {
    let columns = columns.max(1) as usize;
    let mut out: Vec<(bool, Vec<usize>)> = Vec::new();
    for (i, e) in entries.iter().enumerate() {
        match e {
            GridEntry::Item(_) => match out.last_mut() {
                Some((true, row)) if row.len() < columns => row.push(i),
                _ => out.push((true, vec![i])),
            },
            _ => out.push((false, vec![i])),
        }
    }
    out
}

/// Where the focus (an entry index) goes for `key`; a focus that isn't on a cell starts at the first cell.
pub fn move_focus(focus: usize, key: Key, entries: &[GridEntry], columns: u32, page_rows: u32) -> usize {
    let item_rows: Vec<Vec<usize>> = rows(entries, columns).into_iter().filter(|r| r.0).map(|r| r.1).collect();
    let cells: Vec<usize> = item_rows.iter().flatten().copied().collect();
    let Some(&first) = cells.first() else { return focus };
    let Some(at) = cells.iter().position(|c| *c == focus) else { return first };
    let (row, col) = item_rows
        .iter()
        .enumerate()
        .find_map(|(r, cells)| cells.iter().position(|c| *c == focus).map(|c| (r, c)))
        .unwrap_or((0, 0));
    let in_row = |r: usize| item_rows[r][col.min(item_rows[r].len() - 1)];
    let last_row = item_rows.len() - 1;
    match key {
        Key::Left => cells[at.saturating_sub(1)],
        Key::Right => cells[(at + 1).min(cells.len() - 1)],
        Key::Up => in_row(row.saturating_sub(1)),
        Key::Down => in_row((row + 1).min(last_row)),
        Key::PageUp => in_row(row.saturating_sub(page_rows.max(1) as usize)),
        Key::PageDown => in_row((row + page_rows.max(1) as usize).min(last_row)),
        Key::Home => first,
        Key::End => *cells.last().unwrap(),
    }
}

/// The cells (entry indices) in the box between two (row, column) corners of the grid, in grid order.
pub fn cells_in_box(entries: &[GridEntry], columns: u32, from: (usize, usize), to: (usize, usize)) -> Vec<usize> {
    let (r0, r1) = (from.0.min(to.0), from.0.max(to.0));
    let (c0, c1) = (from.1.min(to.1), from.1.max(to.1));
    rows(entries, columns)
        .into_iter()
        .enumerate()
        .filter(|(r, row)| row.0 && (r0..=r1).contains(r))
        .flat_map(|(_, row)| row.1.into_iter().enumerate().filter(|(c, _)| (c0..=c1).contains(c)).map(|(_, i)| i).collect::<Vec<_>>())
        .collect()
}
