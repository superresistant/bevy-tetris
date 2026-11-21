use tetris_core::{
    board::Playfield,
    game_config::{GRID_HEIGHT_CELLS, GRID_WIDTH_CELLS},
};

fn fill_row(field: &mut Playfield, y: i32, value: u8) {
    for x in 0..GRID_WIDTH_CELLS {
        field.set_cell(x, y, value);
    }
}

#[test]
fn clears_single_line() {
    let mut field = Playfield::default();
    fill_row(&mut field, 0, 1);
    let (count, indices) = field.check_and_clear_lines_with_indices();
    assert_eq!(count, 1);
    assert_eq!(indices, vec![0]);
    for x in 0..GRID_WIDTH_CELLS {
        assert!(!field.is_cell_occupied(x, GRID_HEIGHT_CELLS - 1));
    }
}

#[test]
fn clears_a_tetris_at_once() {
    let mut field = Playfield::default();
    for y in 0..4 {
        fill_row(&mut field, y, 1);
    }
    let (count, indices) = field.check_and_clear_lines_with_indices();
    assert_eq!(count, 4);
    assert_eq!(indices, vec![0, 1, 2, 3]);
    for y in 0..GRID_HEIGHT_CELLS {
        for x in 0..GRID_WIDTH_CELLS {
            assert!(!field.is_cell_occupied(x, y), "cell ({x}, {y}) should be empty");
        }
    }
}

#[test]
fn non_contiguous_clears_shift_remaining_rows_down() {
    let mut field = Playfield::default();
    // Build:  row 0 full, row 1 has a single survivor, row 2 full
    fill_row(&mut field, 0, 1);
    field.set_cell(3, 1, 2);
    fill_row(&mut field, 2, 1);

    let (count, indices) = field.check_and_clear_lines_with_indices();
    assert_eq!(count, 2);
    assert_eq!(indices, vec![0, 2]);

    // The survivor that was at (3, 1) should now sit at row 0 after both
    // full rows below/above it cleared and the stack shifted down.
    assert!(field.is_cell_occupied(3, 0), "survivor block should have shifted to row 0");
    for x in 0..GRID_WIDTH_CELLS {
        if x != 3 {
            assert!(!field.is_cell_occupied(x, 0), "row 0 column {x} should be empty");
        }
    }
}

#[test]
fn is_cell_occupied_treats_walls_as_solid_and_ceiling_as_air() {
    let field = Playfield::default();
    assert!(field.is_cell_occupied(-1, 0), "left wall is solid");
    assert!(field.is_cell_occupied(GRID_WIDTH_CELLS, 0), "right wall is solid");
    assert!(field.is_cell_occupied(0, -1), "floor is solid");
    assert!(!field.is_cell_occupied(0, GRID_HEIGHT_CELLS), "above the field is empty");
}

#[test]
fn reset_clears_every_cell() {
    let mut field = Playfield::default();
    fill_row(&mut field, 0, 1);
    fill_row(&mut field, 5, 2);
    field.reset();
    for y in 0..GRID_HEIGHT_CELLS {
        for x in 0..GRID_WIDTH_CELLS {
            assert!(!field.is_cell_occupied(x, y));
        }
    }
}

#[test]
fn snapshot_roundtrip_preserves_cells() {
    let mut field = Playfield::default();
    field.set_cell(0, 0, 1);
    field.set_cell(9, 5, 7);
    field.set_cell(4, 21, 3);
    let snap = field.snapshot();
    assert_eq!(snap.len(), tetris_core::net::BOARD_CELL_COUNT);

    let mut other = Playfield::default();
    assert!(other.apply_snapshot(&snap));
    assert_eq!(other.cells, field.cells);

    // Wrong length leaves the board untouched.
    let before = other.cells.clone();
    assert!(!other.apply_snapshot(&snap[1..]));
    assert_eq!(other.cells, before);
}

#[test]
fn garbage_rows_shift_stack_up_and_leave_a_hole() {
    use tetris_core::game_config::GARBAGE_PALETTE_INDEX;
    let mut field = Playfield::default();
    field.set_cell(3, 0, 5); // existing block on the floor

    field.insert_garbage_rows(2, 7);

    // Existing block moved up by two rows.
    assert!(field.is_cell_occupied(3, 2));
    assert!(
        !field.is_cell_occupied(3, 0)
            || field.cells[Playfield::idx(3, 0)] == Some(GARBAGE_PALETTE_INDEX)
    );
    // Bottom two rows are garbage with a hole at x = 7.
    for y in 0..2 {
        for x in 0..GRID_WIDTH_CELLS {
            let cell = field.cells[Playfield::idx(x, y)];
            if x == 7 {
                assert_eq!(cell, None, "hole expected at ({x}, {y})");
            } else {
                assert_eq!(cell, Some(GARBAGE_PALETTE_INDEX), "garbage expected at ({x}, {y})");
            }
        }
    }
}

#[test]
fn garbage_rows_drop_overflowing_top_rows() {
    let mut field = Playfield::default();
    // Fill the top row; inserting garbage must push it out of the board.
    fill_row(&mut field, GRID_HEIGHT_CELLS - 1, 2);
    field.insert_garbage_rows(1, 0);
    for x in 0..GRID_WIDTH_CELLS {
        assert_ne!(
            field.cells[Playfield::idx(x, GRID_HEIGHT_CELLS - 1)],
            Some(2),
            "old top row should have been pushed out"
        );
    }
    // Zero rows is a no-op.
    let before = field.cells.clone();
    field.insert_garbage_rows(0, 4);
    assert_eq!(field.cells, before);
}
