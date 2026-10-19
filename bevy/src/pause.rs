//! Pause overlay shown on `AppState::Paused`.

use bevy::prelude::*;
use bevy::text::{Justify, TextColor, TextFont, TextLayout};
use bevy::ui::{AlignItems, JustifyContent, Node, PositionType, Val};
use bevy::state::prelude::{OnEnter, OnExit};

use crate::setup::despawn_all;
use crate::state::AppState;

#[derive(Component)]
pub struct PausedOverlay;

pub struct PausePlugin;

impl Plugin for PausePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(AppState::Paused), setup_pause_overlay)
            .add_systems(OnExit(AppState::Paused), despawn_all::<PausedOverlay>);
    }
}

fn setup_pause_overlay(mut commands: Commands, asset_server: Res<AssetServer>) {
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.6)),
            PausedOverlay,
        ))
        .with_children(|parent| {
            parent.spawn((
                Text::new("PAUSED \u{2013} P to resume"),
                TextFont {
                    font: asset_server.load("fonts/FiraSans-Bold.ttf").into(),
                    font_size: FontSize::Px(48.0),
                    ..default()
                },
                TextColor(Color::WHITE),
                TextLayout::justify(Justify::Center),
            ));
        });
}


