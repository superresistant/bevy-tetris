//! Pause overlay shown on `AppState::Paused`.

use bevy::prelude::*;

use crate::game_config::KeyBindings;
use crate::setup::{despawn_all, format_key};
use crate::state::AppState;
use crate::ui_styles::{heading_style, screen_root};

#[derive(Component)]
pub struct PausedOverlay;

pub struct PausePlugin;

impl Plugin for PausePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(AppState::Paused), setup_pause_overlay)
            .add_systems(OnExit(AppState::Paused), despawn_all::<PausedOverlay>);
    }
}

fn setup_pause_overlay(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    bindings: Res<KeyBindings>,
) {
    commands
        .spawn((
            Node { position_type: PositionType::Absolute, ..screen_root(0.0) },
            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.6)),
            PausedOverlay,
        ))
        .with_children(|parent| {
            parent.spawn((
                Text::new(format!("PAUSED \u{2013} {} to resume", format_key(bindings.pause))),
                heading_style(&asset_server),
                TextLayout::justify(Justify::Center),
            ));
        });
}
