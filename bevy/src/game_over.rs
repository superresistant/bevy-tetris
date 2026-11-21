//! Game-over screen. Restart input lives in `input::handle_game_over_input`.

use bevy::prelude::*;
use bevy::sprite::Anchor;
use bevy::state::prelude::{OnEnter, OnExit};
use bevy::text::{Justify, TextColor, TextFont, TextLayout};

use crate::net::{VersusOutcome, VersusResult};
use crate::score::{Level, update_achievement_records, update_high_score};
use crate::setup::despawn_all;
use crate::state::{AppState, GameMode};

#[derive(Component)]
pub struct GameOverUI;

/// Markers for the lines that can change after spawn (e.g. a loss upgraded
/// to a draw when the opponent's simultaneous top-out arrives).
#[derive(Component)]
pub struct GameOverHeadline;

#[derive(Component)]
pub struct GameOverDetail;

pub struct GameOverPlugin;

impl Plugin for GameOverPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            OnEnter(AppState::GameOver),
            (setup_game_over, update_high_score, update_achievement_records),
        )
        .add_systems(
            Update,
            refresh_versus_outcome.run_if(bevy::state::prelude::in_state(AppState::GameOver)),
        )
        .add_systems(OnExit(AppState::GameOver), despawn_all::<GameOverUI>);
    }
}

/// Maps the versus result to the texts shown on the game-over screen.
fn outcome_lines(
    mode: GameMode,
    result: &VersusResult,
    level_text: &str,
) -> (&'static str, Color, String) {
    match (mode, &result.0) {
        (GameMode::Solo, _) => ("GAME OVER", Color::srgb_u8(255, 0, 0), level_text.to_string()),
        (GameMode::Versus, Some(VersusOutcome::Win { reason })) => {
            ("YOU WIN!", Color::srgb_u8(0, 220, 80), reason.clone())
        }
        (GameMode::Versus, Some(VersusOutcome::Draw)) => {
            ("DRAW", Color::srgb_u8(230, 230, 100), "Both players topped out".into())
        }
        (GameMode::Versus, _) => ("YOU LOSE", Color::srgb_u8(255, 0, 0), level_text.to_string()),
    }
}

/// The result can change shortly after the screen spawned (draw upgrade,
/// opponent disconnect while we sit on the screen); keep the text honest.
#[allow(clippy::type_complexity)]
fn refresh_versus_outcome(
    mode: Res<GameMode>,
    result: Res<VersusResult>,
    level: Res<Level>,
    mut texts: ParamSet<(
        Query<(&mut Text2d, &mut TextColor), With<GameOverHeadline>>,
        Query<&mut Text2d, With<GameOverDetail>>,
    )>,
) {
    if !result.is_changed() || result.is_added() || *mode != GameMode::Versus {
        return;
    }
    let level_text = format!("Level Reached: {}", level.0 + 1);
    let (headline, color, detail) = outcome_lines(*mode, &result, &level_text);
    for (mut text, mut text_color) in texts.p0().iter_mut() {
        text.0 = headline.to_string();
        text_color.0 = color;
    }
    for mut text in texts.p1().iter_mut() {
        text.0 = detail.clone();
    }
}

fn setup_game_over(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    level: Res<Level>,
    mode: Res<GameMode>,
    result: Res<VersusResult>,
) {
    let font: Handle<Font> = asset_server.load("fonts/FiraSans-Bold.ttf");
    let level_text = format!("Level Reached: {}", level.0 + 1);

    // Versus: report the match outcome instead of the solo game-over text.
    // `announce_local_loss` (net.rs) runs in the same OnEnter schedule and
    // may not have filled the result yet, so an unset result means a loss;
    // `refresh_versus_outcome` corrects the text if the result changes.
    let (headline, headline_color, detail) = outcome_lines(*mode, &result, &level_text);
    let restart_hint = match *mode {
        GameMode::Solo => "Press R to Restart",
        GameMode::Versus => "R: Rematch    Esc: Menu",
    };

    let spawn_line = |commands: &mut Commands, text: &str, size: f32, color: Color, y: f32| {
        commands
            .spawn((
                Text2d::new(text),
                TextFont { font: font.clone().into(), font_size: FontSize::Px(size), ..default() },
                TextColor(color),
                TextLayout::justify(Justify::Center),
                Anchor::CENTER,
                Transform::from_xyz(0.0, y, 10.0),
                GameOverUI,
            ))
            .id()
    };
    let headline_id = spawn_line(&mut commands, headline, 80.0, headline_color, 0.0);
    commands.entity(headline_id).insert(GameOverHeadline);
    let detail_id = spawn_line(&mut commands, &detail, 30.0, Color::WHITE, -50.0);
    commands.entity(detail_id).insert(GameOverDetail);
    spawn_line(&mut commands, restart_hint, 30.0, Color::WHITE, -80.0);
}
