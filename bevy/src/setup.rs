use bevy::prelude::*;
use tetris_core::engine::Game;
use tetris_core::rng::entropy_seed;

use crate::board::{LandedBlock, Playfield};
use crate::effects::{MainCamera, TemporaryEffect};
use crate::game::Engine;
use crate::game_config::{BACKGROUND_COLOR, BOARD_SIZE, BORDER_COLOR, KeyBindings, border_rects};
use crate::net::{NextQueueSeed, PendingGarbage};
use crate::piece::{ActivePiece, GhostPiece, HeldPiece, spawn_piece_entities};
use crate::score::{Level, LevelText, RunStats, Score, ScoreLevelUi, ScoreText};
use crate::ui::{HoldPreviewPiece, NextPreviewPiece};
use crate::ui_styles::text_style;

#[derive(Component)]
pub struct InputHintText;

const BORDER_THICKNESS: f32 = 2.0;
const HINT_FONT_SIZE: f32 = 20.0;
const SCORE_FONT_SIZE: f32 = 22.0;

pub fn setup_scene(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    mut clear_color: ResMut<ClearColor>,
    bindings: Res<KeyBindings>,
) {
    commands.spawn((Camera2d, MainCamera));
    clear_color.0 = BACKGROUND_COLOR;

    for (size, offset) in border_rects(BOARD_SIZE.x, BOARD_SIZE.y, BORDER_THICKNESS) {
        commands.spawn((
            Sprite { color: BORDER_COLOR, custom_size: Some(size), ..default() },
            Transform::from_translation(offset.extend(0.0)),
        ));
    }

    // Bottom-up from the window's bottom-left corner.
    let lines = [
        format!(
            "{} : Hard drop    {} : Hold",
            format_key(bindings.hard_drop),
            format_key(bindings.hold)
        ),
        format!(
            "{} / {} : Move    {} / {} / {} : Rotate CW / CCW / 180",
            format_key(bindings.move_left),
            format_key(bindings.move_right),
            format_key(bindings.rotate),
            format_key(bindings.rotate_ccw),
            format_key(bindings.rotate_180)
        ),
        format!("{} : Soft drop", format_key(bindings.soft_drop)),
    ];
    let hint = || text_style(&asset_server, HINT_FONT_SIZE, Color::WHITE);
    for (i, text) in lines.into_iter().enumerate() {
        let bottom = Val::Px(10.0 + i as f32 * 25.0);
        commands.spawn((Text::new(text), hint(), Node { bottom, ..label_node() }, InputHintText));
    }
    commands.spawn((
        Text::new(format!("{} : Pause", format_key(bindings.pause))),
        hint(),
        Node { top: Val::Px(10.0), ..label_node() },
        InputHintText,
    ));

    // Below the hold preview, which occupies the top-left corner.
    let score = || text_style(&asset_server, SCORE_FONT_SIZE, Color::WHITE);
    commands.spawn((
        Text::new("Score: 0"),
        score(),
        Node { top: Val::Px(150.0), ..label_node() },
        Visibility::Hidden,
        ScoreText,
        ScoreLevelUi,
    ));
    commands.spawn((
        Text::new("Level: 1"),
        score(),
        Node { top: Val::Px(175.0), ..label_node() },
        Visibility::Hidden,
        LevelText,
        ScoreLevelUi,
    ));
}

fn label_node() -> Node {
    Node { position_type: PositionType::Absolute, left: Val::Px(10.0), ..default() }
}

pub fn format_key(key: KeyCode) -> String {
    if key == KeyCode::Escape {
        return "Esc".into();
    }
    let debug = format!("{key:?}");
    debug.strip_prefix("Key").or_else(|| debug.strip_prefix("Arrow")).unwrap_or(&debug).to_string()
}

pub fn check_single_camera(q: Query<Entity, With<Camera2d>>) {
    assert_eq!(q.iter().count(), 1, "expected exactly one Camera2d");
}

/// Top-level entities that belong to one game run (children go with their
/// parent).
pub type RunEntities = Or<(
    With<ActivePiece>,
    With<GhostPiece>,
    With<NextPreviewPiece>,
    With<HoldPreviewPiece>,
    With<LandedBlock>,
    With<TemporaryEffect>,
)>;

pub fn teardown_run(mut commands: Commands, entities: Query<Entity, RunEntities>) {
    for entity in &entities {
        commands.entity(entity).despawn();
    }
}

/// Starts a fresh run (the previous one was torn down when it ended).
pub fn start_run(
    mut commands: Commands,
    mut engine: ResMut<Engine>,
    mut playfield: ResMut<Playfield>,
    mut held_piece: ResMut<HeldPiece>,
    mut score: ResMut<Score>,
    mut level: ResMut<Level>,
    mut run_stats: ResMut<RunStats>,
    mut next_seed: ResMut<NextQueueSeed>,
    mut inbox: ResMut<PendingGarbage>,
) {
    // Versus matches share a seed so both players face the same pieces;
    // solo games use an entropy seed.
    engine.0 = Game::new(next_seed.0.take().unwrap_or_else(entropy_seed));
    playfield.reset();
    inbox.0 = 0;
    *held_piece = HeldPiece::default();
    *score = Score::default();
    *level = Level::default();
    *run_stats = default();
    spawn_piece_entities(&mut commands);
}

pub fn despawn_all<M: Component>(mut commands: Commands, query: Query<Entity, With<M>>) {
    for entity in &query {
        commands.entity(entity).despawn();
    }
}
