use crate::color::Color;
use glam::Vec2;

pub const GRID_WIDTH_CELLS: i32 = 10;
/// Number of visible rows on the board.
pub const VISIBLE_GRID_HEIGHT_CELLS: i32 = 20;
/// Extra hidden rows above the visible playfield for piece spawn buffer.
pub const HIDDEN_ROWS: i32 = 2;
/// Total rows in the playfield grid including hidden buffer rows.
pub const GRID_HEIGHT_CELLS: i32 = VISIBLE_GRID_HEIGHT_CELLS + HIDDEN_ROWS;
pub const CELL_SIZE: f32 = 40.0;

pub const GHOST_PIECE_COLOR: Color = Color::srgba(0.2, 0.7, 0.9, 0.3);
pub const BACKGROUND_COLOR: Color = Color::srgb(0.1, 0.1, 0.15);
pub const BORDER_COLOR: Color = Color::srgb(0.3, 0.3, 0.4);

/// Block palette indexed by `PieceType::palette_index`.
///
/// Slot 0 is the empty/transparent slot, slots 1..=7 are tetrimino colours
/// in the order I, J, L, O, S, T, Z, slot 8 is the versus-mode garbage
/// block. `PieceType::color` reads from this array so the palette is the
/// single source of truth.
pub const PALETTE: [Color; 9] = [
    Color::srgba(0.0, 0.0, 0.0, 0.0),
    Color::srgb(0.0, 1.0, 1.0), // I
    Color::srgb(0.0, 0.0, 1.0), // J
    Color::srgb(1.0, 0.5, 0.0), // L
    Color::srgb(1.0, 1.0, 0.0), // O
    Color::srgb(0.0, 1.0, 0.0), // S
    Color::srgb(0.5, 0.0, 0.5), // T
    Color::srgb(1.0, 0.0, 0.0), // Z
    Color::srgb(0.45, 0.45, 0.5), // garbage
];

/// Palette slot used for versus-mode garbage rows.
pub const GARBAGE_PALETTE_INDEX: u8 = 8;

pub const BASE_GRAVITY_INTERVAL: f32 = 1.0;
pub const BASE_GRAVITY_STEPS: u32 = 1;
pub const SOFT_DROP_SPEED_INTERVAL_FAST: f32 = 0.016;
pub const SOFT_DROP_STEPS_FAST: u32 = 5;
pub const DAS_INITIAL_DELAY: f32 = 0.133;
pub const DAS_REPEAT_INTERVAL: f32 = 0.010;

pub const LOCK_DELAY_DURATION: f32 = 0.5;

/// Variant order matches the `PALETTE` colour order and `PIECE_SHAPES` index.
/// Do not reorder without updating both.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum PieceType {
    I = 0,
    J,
    L,
    O,
    S,
    T,
    Z,
}

impl PieceType {
    /// Index into `PALETTE`. Slot 0 is reserved for the empty cell, so the
    /// enum's discriminant (0..=6) is shifted to (1..=7).
    pub fn palette_index(&self) -> u8 {
        *self as u8 + 1
    }

    /// Inverse of the enum discriminant (0..=6). Used to decode pieces
    /// received over the network.
    pub fn from_index(index: u8) -> Option<PieceType> {
        Some(match index {
            0 => PieceType::I,
            1 => PieceType::J,
            2 => PieceType::L,
            3 => PieceType::O,
            4 => PieceType::S,
            5 => PieceType::T,
            6 => PieceType::Z,
            _ => return None,
        })
    }

    pub fn get_num_rotation_states(&self) -> u8 {
        PIECE_SHAPES[*self as usize].len() as u8
    }

    pub fn color(&self) -> Color {
        PALETTE[self.palette_index() as usize]
    }
}

/// All piece rotations, indexed by `PieceType::palette_index() - 1`.
/// Sub-slice length equals `PieceType::get_num_rotation_states()`.
pub const PIECE_SHAPES: [&[[(i32, i32); 4]]; 7] = [
    // I
    &[[(0, 0), (1, 0), (2, 0), (3, 0)], [(1, 0), (1, -1), (1, -2), (1, -3)]],
    // J
    &[
        [(-1, 1), (-1, 0), (0, 0), (1, 0)],
        [(0, 1), (1, 1), (0, 0), (0, -1)],
        [(-1, 0), (0, 0), (1, 0), (1, -1)],
        [(0, 1), (0, 0), (-1, -1), (0, -1)],
    ],
    // L
    &[
        [(1, 1), (-1, 0), (0, 0), (1, 0)],
        [(0, 1), (0, 0), (0, -1), (1, -1)],
        [(-1, 0), (0, 0), (1, 0), (-1, -1)],
        [(-1, 1), (0, 1), (0, 0), (0, -1)],
    ],
    // O
    &[[(0, 0), (1, 0), (0, 1), (1, 1)]],
    // S
    &[[(0, 1), (1, 1), (-1, 0), (0, 0)], [(-1, 1), (-1, 0), (0, 0), (0, -1)]],
    // T
    &[
        [(0, 1), (-1, 0), (0, 0), (1, 0)],
        [(0, 1), (0, 0), (1, 0), (0, -1)],
        [(-1, 0), (0, 0), (1, 0), (0, -1)],
        [(0, 1), (-1, 0), (0, 0), (0, -1)],
    ],
    // Z
    &[[(-1, 1), (0, 1), (0, 0), (1, 0)], [(1, 1), (0, 0), (1, 0), (0, -1)]],
];

/// Returns the four cell offsets for `piece_type` at `rotation_state`.
pub fn get_piece_shape_coords(piece_type: PieceType, rotation_state: u8) -> [(i32, i32); 4] {
    let table = PIECE_SHAPES[piece_type as usize];
    table[(rotation_state % table.len() as u8) as usize]
}

/// Starting anchor position for a new piece.
///
/// `y = VISIBLE_GRID_HEIGHT_CELLS - 2` places the anchor on the second-to-top
/// visible row, so every spawn-rotation tetromino (max local_y = 1) lands
/// with its topmost cell on the top visible row -- the classic Tetris look
/// where the freshly spawned piece is fully inside the playfield at the
/// top, instead of starting hidden in the buffer above and dripping into
/// view over several gravity ticks. The two `HIDDEN_ROWS` above are still
/// reserved for the stack to grow into before game-over fires.
pub const SPAWN_POSITION_GRID: (i32, i32) = (GRID_WIDTH_CELLS / 2 - 1, VISIBLE_GRID_HEIGHT_CELLS - 2);

pub fn grid_to_world(grid_x: i32, grid_y: i32) -> Vec2 {
    Vec2::new(
        (grid_x as f32 - GRID_WIDTH_CELLS as f32 / 2.0 + 0.5) * CELL_SIZE,
        (grid_y as f32 - GRID_HEIGHT_CELLS as f32 / 2.0 + 0.5) * CELL_SIZE + HIDDEN_ROWS as f32 / 2.0 * CELL_SIZE,
    )
}
