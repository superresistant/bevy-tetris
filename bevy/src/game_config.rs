use bevy::prelude::*;
use bevy_pkv::PkvStore;
use serde::{Deserialize, Serialize};
use tetris_core::color::Color as CoreColor;

pub use tetris_core::game_config::*;

#[derive(Resource)]
pub struct PkvResource(pub PkvStore);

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
    pub rotate: KeyCode,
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

impl Default for KeyBindings {
    fn default() -> Self {
        Self {
            move_left: KeyCode::ArrowLeft,
            move_right: KeyCode::ArrowRight,
            soft_drop: KeyCode::ArrowDown,
            rotate: KeyCode::ArrowUp,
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

/// PKV keys. Renaming any of these silently invalidates saved user data.
pub mod pkv_keys {
    pub const KEY_BINDINGS: &str = "key_bindings";
    pub const HIGH_SCORE: &str = "high_score";
    pub const HIGHEST_LEVEL: &str = "highest_level";
    pub const MOST_TETRISES: &str = "most_tetrises";
    pub const FASTEST_LINE_CLEAR: &str = "fastest_line_clear";
}

/// Read a PKV value, returning `T::default()` when the key is missing.
pub fn pkv_get<T: serde::de::DeserializeOwned + Default>(pkv: &mut PkvResource, key: &str) -> T {
    pkv.0.get(key).unwrap_or_default()
}

/// Read an optional PKV value (`None` when the key is missing).
pub fn pkv_get_opt<T: serde::de::DeserializeOwned>(pkv: &mut PkvResource, key: &str) -> Option<T> {
    pkv.0.get(key).ok()
}

/// Write a PKV value, logging failures rather than propagating them.
pub fn pkv_set<T: serde::Serialize>(pkv: &mut PkvResource, key: &str, value: &T) {
    if let Err(err) = pkv.0.set(key, value) {
        error!("Failed to save {}: {}", key, err);
    }
}

#[derive(Resource, Debug, Clone)]
pub struct GravitySettings {
    pub interval_seconds: f32,
    pub steps_per_tick: u32,
}

impl Default for GravitySettings {
    fn default() -> Self {
        Self {
            interval_seconds: BASE_GRAVITY_INTERVAL,
            steps_per_tick: BASE_GRAVITY_STEPS,
        }
    }
}

#[derive(Resource, Debug)]
pub struct GameSpeedSettings {
    pub base_gravity: GravitySettings,
    pub soft_drop_gravity: GravitySettings,
}

impl Default for GameSpeedSettings {
    fn default() -> Self {
        Self {
            base_gravity: GravitySettings::default(),
            soft_drop_gravity: GravitySettings {
                interval_seconds: SOFT_DROP_SPEED_INTERVAL_FAST,
                steps_per_tick: SOFT_DROP_STEPS_FAST,
            },
        }
    }
}
