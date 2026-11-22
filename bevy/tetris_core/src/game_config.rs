use crate::color::Color;

pub const GRID_WIDTH_CELLS: i32 = 10;
pub const VISIBLE_GRID_HEIGHT_CELLS: i32 = 20;
/// Spawn buffer above the visible board.
pub const HIDDEN_ROWS: i32 = 2;
pub const GRID_HEIGHT_CELLS: i32 = VISIBLE_GRID_HEIGHT_CELLS + HIDDEN_ROWS;

/// 0 = empty, 1..=7 = I J L O S T Z, 8 = garbage.
pub const PALETTE: [Color; 9] = [
    Color::srgba(0.0, 0.0, 0.0, 0.0),
    Color::srgb(0.0, 1.0, 1.0),   // I
    Color::srgb(0.0, 0.0, 1.0),   // J
    Color::srgb(1.0, 0.5, 0.0),   // L
    Color::srgb(1.0, 1.0, 0.0),   // O
    Color::srgb(0.0, 1.0, 0.0),   // S
    Color::srgb(0.5, 0.0, 0.5),   // T
    Color::srgb(1.0, 0.0, 0.0),   // Z
    Color::srgb(0.45, 0.45, 0.5), // garbage
];

/// Palette slot used for versus-mode garbage rows.
pub const GARBAGE_PALETTE_INDEX: u8 = 8;

/// Variant order matches the `PALETTE` colour order.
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
    pub const ALL: [PieceType; 7] = [
        PieceType::I,
        PieceType::J,
        PieceType::L,
        PieceType::O,
        PieceType::S,
        PieceType::T,
        PieceType::Z,
    ];

    /// Index into `PALETTE` (slot 0 is the empty cell).
    pub fn palette_index(&self) -> u8 {
        *self as u8 + 1
    }

    /// Inverse of the enum discriminant (0..=6).
    pub fn from_index(index: u8) -> Option<PieceType> {
        Self::ALL.get(index as usize).copied()
    }

    pub fn color(&self) -> Color {
        PALETTE[self.palette_index() as usize]
    }
}
