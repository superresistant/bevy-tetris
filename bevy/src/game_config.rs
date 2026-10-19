use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use tetris_core::color::Color as CoreColor;

pub use tetris_core::game_config::*;

pub const WINDOW_WIDTH: f32 = 800.0;
pub const WINDOW_HEIGHT: f32 = 800.0;

/// Bridge a Bevy-free `tetris_core` colour to a Bevy `Color`.
pub fn to_bevy_color(c: CoreColor) -> Color {
    Color::srgba(c.0, c.1, c.2, c.3)
}

/// Build a square `Sprite` of side `CELL_SIZE * factor`. Used for piece
/// cells (factor 1.0) and various particle effects (smaller factors).
pub fn cell_sprite(color: Color, factor: f32) -> Sprite {
    Sprite {
        color,
        custom_size: Some(Vec2::splat(CELL_SIZE * factor)),
        ..default()
    }
}

#[derive(Resource, Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct KeyBindings {
    pub move_left: KeyCode,
    pub move_right: KeyCode,
    pub soft_drop: KeyCode,
    /// Rotate clockwise.
    pub rotate: KeyCode,
    #[serde(default = "default_rotate_ccw_key")]
    pub rotate_ccw: KeyCode,
    #[serde(default = "default_rotate_180_key")]
    pub rotate_180: KeyCode,
    pub hard_drop: KeyCode,
    pub hold: KeyCode,
    pub pause: KeyCode,
    pub back_to_menu: KeyCode,
    pub start: KeyCode,
    pub restart: KeyCode,
    pub options: KeyCode,
    /// `serde(default)` so bindings saved before this field existed still
    /// deserialize instead of resetting everything to defaults.
    #[serde(default = "default_versus_key")]
    pub versus: KeyCode,
}

fn default_versus_key() -> KeyCode {
    KeyCode::KeyV
}

fn default_rotate_ccw_key() -> KeyCode {
    KeyCode::KeyZ
}

fn default_rotate_180_key() -> KeyCode {
    KeyCode::KeyA
}

impl Default for KeyBindings {
    fn default() -> Self {
        Self {
            move_left: KeyCode::ArrowLeft,
            move_right: KeyCode::ArrowRight,
            soft_drop: KeyCode::ArrowDown,
            rotate: KeyCode::ArrowUp,
            rotate_ccw: default_rotate_ccw_key(),
            rotate_180: default_rotate_180_key(),
            hard_drop: KeyCode::Space,
            hold: KeyCode::KeyC,
            pause: KeyCode::KeyP,
            back_to_menu: KeyCode::Escape,
            start: KeyCode::Enter,
            restart: KeyCode::KeyR,
            options: KeyCode::KeyO,
            versus: default_versus_key(),
        }
    }
}
