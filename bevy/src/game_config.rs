use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use tetris_core::color::Color as CoreColor;

pub use tetris_core::game_config::*;

pub const WINDOW_WIDTH: u32 = 800;
pub const WINDOW_HEIGHT: u32 = 800;

pub const CELL_SIZE: f32 = 40.0;
/// Visible board size in pixels.
pub const BOARD_SIZE: Vec2 =
    Vec2::new(GRID_WIDTH_CELLS as f32 * CELL_SIZE, VISIBLE_GRID_HEIGHT_CELLS as f32 * CELL_SIZE);

pub const GHOST_PIECE_COLOR: Color = Color::srgba(0.2, 0.7, 0.9, 0.3);
pub const BACKGROUND_COLOR: Color = Color::srgb(0.1, 0.1, 0.15);
pub const BORDER_COLOR: Color = Color::srgb(0.3, 0.3, 0.4);

/// World position of the centre of board cell `(grid_x, grid_y)`.
pub fn grid_to_world(grid_x: i32, grid_y: i32) -> Vec2 {
    Vec2::new(
        (grid_x as f32 - GRID_WIDTH_CELLS as f32 / 2.0 + 0.5) * CELL_SIZE,
        (grid_y as f32 - GRID_HEIGHT_CELLS as f32 / 2.0 + 0.5) * CELL_SIZE
            + HIDDEN_ROWS as f32 / 2.0 * CELL_SIZE,
    )
}

/// Size and centre offset of the four border bars around a `w` x `h` board
/// with bar thickness `t`.
pub fn border_rects(w: f32, h: f32, t: f32) -> [(Vec2, Vec2); 4] {
    [
        (Vec2::new(t, h + t * 2.0), Vec2::new(-w / 2.0 - t / 2.0, 0.0)),
        (Vec2::new(t, h + t * 2.0), Vec2::new(w / 2.0 + t / 2.0, 0.0)),
        (Vec2::new(w + t * 2.0, t), Vec2::new(0.0, -h / 2.0 - t / 2.0)),
        (Vec2::new(w + t * 2.0, t), Vec2::new(0.0, h / 2.0 + t / 2.0)),
    ]
}

/// Bridge a Bevy-free `tetris_core` colour to a Bevy `Color`.
pub fn to_bevy_color(c: CoreColor) -> Color {
    Color::srgba(c.0, c.1, c.2, c.3)
}

/// Square `Sprite` of side `CELL_SIZE * factor`.
pub fn cell_sprite(color: Color, factor: f32) -> Sprite {
    Sprite { color, custom_size: Some(Vec2::splat(CELL_SIZE * factor)), ..default() }
}

#[derive(Resource, Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct KeyBindings {
    pub move_left: KeyCode,
    pub move_right: KeyCode,
    pub soft_drop: KeyCode,
    /// Rotate clockwise.
    pub rotate: KeyCode,
    pub rotate_ccw: KeyCode,
    pub rotate_180: KeyCode,
    pub hard_drop: KeyCode,
    pub hold: KeyCode,
    pub pause: KeyCode,
    pub back_to_menu: KeyCode,
    pub start: KeyCode,
    pub restart: KeyCode,
    pub options: KeyCode,
    pub versus: KeyCode,
}

impl Default for KeyBindings {
    fn default() -> Self {
        Self {
            move_left: KeyCode::ArrowLeft,
            move_right: KeyCode::ArrowRight,
            soft_drop: KeyCode::ArrowDown,
            rotate: KeyCode::ArrowUp,
            rotate_ccw: KeyCode::KeyZ,
            rotate_180: KeyCode::KeyA,
            hard_drop: KeyCode::Space,
            hold: KeyCode::KeyC,
            pause: KeyCode::KeyP,
            back_to_menu: KeyCode::Escape,
            start: KeyCode::Enter,
            restart: KeyCode::KeyR,
            options: KeyCode::KeyO,
            versus: KeyCode::KeyV,
        }
    }
}
