use crate::game_config::{GARBAGE_PALETTE_INDEX, GRID_HEIGHT_CELLS, GRID_WIDTH_CELLS};

#[derive(Debug, Clone)]
pub struct Playfield {
    pub cells: Vec<Option<u8>>,
}

impl Default for Playfield {
    fn default() -> Self {
        Self { cells: vec![None; (GRID_WIDTH_CELLS * GRID_HEIGHT_CELLS) as usize] }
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
    /// blocks, leaving a hole at column `hole` in each inserted row. Returns
    /// whether an occupied row was pushed out.
    pub fn insert_garbage_rows(&mut self, count: u32, hole: usize) -> bool {
        let width = GRID_WIDTH_CELLS as usize;
        let height = GRID_HEIGHT_CELLS as usize;
        let count = (count as usize).min(height);
        let kept = width * (height - count);
        let overflow = self.cells[kept..].iter().any(Option::is_some);

        let mut new_cells = Vec::with_capacity(width * height);
        for _ in 0..count {
            for x in 0..width {
                new_cells.push(if x == hole { None } else { Some(GARBAGE_PALETTE_INDEX) });
            }
        }
        new_cells.extend_from_slice(&self.cells[..kept]);
        self.cells = new_cells;
        overflow
    }

    /// Removes fully-occupied rows, shifts rows above down, and returns
    /// the original (pre-shift) indices of the cleared rows.
    pub fn clear_lines(&mut self) -> Vec<i32> {
        let width = GRID_WIDTH_CELLS as usize;
        let height = GRID_HEIGHT_CELLS as usize;

        let cleared: Vec<i32> = (0..height)
            .filter(|&y| {
                let start = y * width;
                self.cells[start..start + width].iter().all(Option::is_some)
            })
            .map(|y| y as i32)
            .collect();
        if cleared.is_empty() {
            return cleared;
        }

        // Keep surviving rows in order (bottom first); pad the top with empty rows.
        let mut new_cells = Vec::with_capacity(self.cells.len());
        for y in 0..height {
            if cleared.contains(&(y as i32)) {
                continue;
            }
            let start = y * width;
            new_cells.extend_from_slice(&self.cells[start..start + width]);
        }
        new_cells.resize(width * height, None);
        self.cells = new_cells;
        cleared
    }
}
