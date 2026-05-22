//! Game-over screen. Restart input lives in `input::handle_game_over_input`.

use bevy::prelude::*;
use bevy::sprite::Anchor;
use bevy::text::{Justify, TextColor, TextFont, TextLayout};
use bevy::state::prelude::{OnEnter, OnExit};

use crate::score::{Level, update_achievement_records, update_high_score};
use crate::setup::despawn_all;
use crate::state::AppState;

#[derive(Component)]
pub struct GameOverUI;

pub struct GameOverPlugin;

impl Plugin for GameOverPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            OnEnter(AppState::GameOver),
            (setup_game_over, update_high_score, update_achievement_records),
        )
        .add_systems(OnExit(AppState::GameOver), despawn_all::<GameOverUI>);
    }
}

fn setup_game_over(mut commands: Commands, asset_server: Res<AssetServer>, level: Res<Level>) {
    let font: Handle<Font> = asset_server.load("fonts/FiraSans-Bold.ttf");
    let level_text = format!("Level Reached: {}", level.0 + 1);
    for (text, size, color, y) in [
        ("GAME OVER", 80.0, Color::srgb_u8(255, 0, 0), 0.0),
        (level_text.as_str(), 30.0, Color::WHITE, -50.0),
        ("Press R to Restart", 30.0, Color::WHITE, -80.0),
    ] {
        commands.spawn((
            Text2d::new(text),
            TextFont { font: font.clone(), font_size: size, ..default() },
            TextColor(color),
            TextLayout::new_with_justify(Justify::Center),
            Anchor::CENTER,
            Transform::from_xyz(0.0, y, 10.0),
            GameOverUI,
        ));
    }
}
