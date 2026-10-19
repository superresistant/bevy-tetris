use crate::game_config::{GARBAGE_PALETTE_INDEX, GRID_HEIGHT_CELLS, GRID_WIDTH_CELLS};

#[derive(Debug, Clone)]
pub struct Playfield {
    pub cells: Vec<Option<u8>>,
}

impl Default for Playfield {
    fn default() -> Self {
        Self {
            cells: vec![None; (GRID_WIDTH_CELLS * GRID_HEIGHT_CELLS) as usize],
        }
    }
}

impl Playfield {
    pub fn idx(x: i32, y: i32) -> usize {
        (y * GRID_WIDTH_CELLS + x) as usize
    }

    pub fn reset(&mut self) {
        for cell in self.cells.iter_mut() {
            *cell = None;
        }
    }

    pub fn is_cell_occupied(&self, x: i32, y: i32) -> bool {
        if !(0..GRID_WIDTH_CELLS).contains(&x) {
            return true;
        }
        if y >= GRID_HEIGHT_CELLS {
            return false;
        }
        if y < 0 {
            return true;
        }
        self.cells[Self::idx(x, y)].is_some()
    }

    pub fn set_cell(&mut self, x: i32, y: i32, index: u8) {
        if (0..GRID_WIDTH_CELLS).contains(&x) && (0..GRID_HEIGHT_CELLS).contains(&y) {
            let idx = Self::idx(x, y);
            self.cells[idx] = Some(index);
        }
    }

    /// Flat byte snapshot of the board for network transfer.
    /// `0` is an empty cell, anything else is a palette index.
    pub fn snapshot(&self) -> Vec<u8> {
        self.cells.iter().map(|c| c.unwrap_or(0)).collect()
    }

    /// Overwrites the board from a `snapshot`. Returns `false` (board
    /// untouched) when the byte length does not match the cell count.
    pub fn apply_snapshot(&mut self, data: &[u8]) -> bool {
        if data.len() != self.cells.len() {
            return false;
        }
        for (cell, &value) in self.cells.iter_mut().zip(data) {
            *cell = if value == 0 { None } else { Some(value) };
        }
        true
    }

    /// Versus mode: shifts the whole stack up by `count` rows (rows pushed
    /// past the top are lost) and fills the bottom `count` rows with garbage
    /// blocks, leaving a hole at column `hole_x` in each inserted row.
    pub fn insert_garbage_rows(&mut self, count: u32, hole_x: i32) {
        if count == 0 {
            return;
        }
        let width = GRID_WIDTH_CELLS as usize;
        let height = GRID_HEIGHT_CELLS as usize;
        let count = (count as usize).min(height);
        let hole = hole_x.clamp(0, GRID_WIDTH_CELLS - 1) as usize;

        // Row y = 0 is the bottom; higher indices are higher rows. Garbage
        // enters at the bottom, everything else moves up.
        let mut new_cells = Vec::with_capacity(width * height);
        for _ in 0..count {
            for x in 0..width {
                new_cells.push(if x == hole { None } else { Some(GARBAGE_PALETTE_INDEX) });
            }
        }
        new_cells.extend_from_slice(&self.cells[..width * (height - count)]);
        self.cells = new_cells;
    }

    /// Removes fully-occupied rows, shifts rows above down, and returns
    /// the count and original (pre-shift) row indices of cleared lines.
    pub fn check_and_clear_lines_with_indices(&mut self) -> (u32, Vec<usize>) {
        let width = GRID_WIDTH_CELLS as usize;
        let height = GRID_HEIGHT_CELLS as usize;

        let cleared_y_indices: Vec<usize> = (0..height)
            .filter(|&y| {
                let start = y * width;
                self.cells[start..start + width].iter().all(Option::is_some)
            })
            .collect();

        if cleared_y_indices.is_empty() {
            return (0, cleared_y_indices);
        }

        // Rebuild the cell buffer by skipping cleared rows and padding the
        // top with empty rows. Walking once top-down keeps it O(width*height).
        let cleared_set: std::collections::HashSet<usize> =
            cleared_y_indices.iter().copied().collect();
        let mut new_cells = Vec::with_capacity(self.cells.len());
        for y in 0..height {
            if cleared_set.contains(&y) {
                continue;
            }
            let start = y * width;
            new_cells.extend_from_slice(&self.cells[start..start + width]);
        }
        new_cells.resize(width * height, None);
        self.cells = new_cells;

        (cleared_y_indices.len() as u32, cleared_y_indices)
    }
}
