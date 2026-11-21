use crate::board::{LandedBlock, Playfield};
use crate::effects::{MainCamera, TemporaryEffect};
use crate::game::Engine;
use crate::game_config::{
    BACKGROUND_COLOR, BORDER_COLOR, CELL_SIZE, GRID_WIDTH_CELLS, KeyBindings,
    VISIBLE_GRID_HEIGHT_CELLS, to_bevy_color,
};
use crate::net::{NextQueueSeed, PendingGarbage};
use crate::piece::{ActivePiece, GhostPiece, HeldPiece, spawn_piece_entities};
use crate::score::{LevelText, ScoreLevelUI, ScoreText};
use crate::ui::{HoldPreviewPiece, NextPreviewPiece};
use tetris_core::engine::Game;
use tetris_core::rng::entropy_seed;

#[derive(Component)]
pub struct InputHintText;
use bevy::prelude::*;
use bevy::text::{Justify, TextColor, TextFont, TextLayout};
use bevy::ui::{PositionType, Val};

const BORDER_THICKNESS: f32 = 2.0;
const HINT_FONT_SIZE: f32 = 20.0;
const SCORE_FONT_SIZE: f32 = 22.0;

pub fn setup_game(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    mut clear_color: ResMut<ClearColor>,
    bindings: Res<KeyBindings>,
) {
    commands.spawn((Camera2d, MainCamera));
    clear_color.0 = to_bevy_color(BACKGROUND_COLOR);

    let board_w = GRID_WIDTH_CELLS as f32 * CELL_SIZE;
    let board_h = VISIBLE_GRID_HEIGHT_CELLS as f32 * CELL_SIZE;
    let t = BORDER_THICKNESS;
    let color = to_bevy_color(BORDER_COLOR);
    for (size, pos) in [
        (Vec2::new(t, board_h + t * 2.0), Vec3::new(-board_w / 2.0 - t / 2.0, 0.0, 0.0)),
        (Vec2::new(t, board_h + t * 2.0), Vec3::new(board_w / 2.0 + t / 2.0, 0.0, 0.0)),
        (Vec2::new(board_w + t * 2.0, t), Vec3::new(0.0, -board_h / 2.0 - t / 2.0, 0.0)),
        (Vec2::new(board_w + t * 2.0, t), Vec3::new(0.0, board_h / 2.0 + t / 2.0, 0.0)),
    ] {
        commands.spawn((
            Sprite { color, custom_size: Some(size), ..default() },
            Transform::from_translation(pos),
        ));
    }

    let font: Handle<Font> = asset_server.load(crate::ui_styles::FIRA_BOLD);
    let lines = [
        format!("{} : Soft drop", format_key(bindings.soft_drop)),
        format!(
            "{} / {} : Move    {} / {} / {} : Rotate CW / CCW / 180",
            format_key(bindings.move_left),
            format_key(bindings.move_right),
            format_key(bindings.rotate),
            format_key(bindings.rotate_ccw),
            format_key(bindings.rotate_180)
        ),
        format!(
            "{} : Hard drop    {} : Hold",
            format_key(bindings.hard_drop),
            format_key(bindings.hold)
        ),
        format!("{} : Pause", format_key(bindings.pause)),
    ];
    for (i, text) in lines.iter().take(3).enumerate() {
        spawn_hint_label(
            &mut commands,
            &font,
            text,
            Val::Px(10.0 + (2 - i) as f32 * 25.0),
            Val::Auto,
        );
    }
    spawn_hint_label(&mut commands, &font, &lines[3], Val::Auto, Val::Px(10.0));

    // Place score/level *below* the held-piece preview slot (which lives in
    // the top-left corner in world space, roughly window y = 20..120 for an
    // I-piece in hold) so the two HUD elements stop overlapping.
    spawn_score_label(&mut commands, &font, "Score: 0", 150.0, ScoreText);
    spawn_score_label(&mut commands, &font, "Level: 1", 175.0, LevelText);
}

fn spawn_hint_label(
    commands: &mut Commands,
    font: &Handle<Font>,
    text: &str,
    bottom: Val,
    top: Val,
) {
    commands.spawn((
        Text::new(text),
        TextFont {
            font: font.clone().into(),
            font_size: FontSize::Px(HINT_FONT_SIZE),
            ..default()
        },
        TextColor(Color::WHITE),
        TextLayout { justify: Justify::Left, ..default() },
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(10.0),
            bottom,
            top,
            ..default()
        },
        InputHintText,
    ));
}

fn spawn_score_label<M: Component>(
    commands: &mut Commands,
    font: &Handle<Font>,
    initial: &str,
    top_px: f32,
    marker: M,
) {
    commands.spawn((
        Text::new(initial),
        TextFont {
            font: font.clone().into(),
            font_size: FontSize::Px(SCORE_FONT_SIZE),
            ..default()
        },
        TextColor(Color::WHITE),
        TextLayout::justify(Justify::Left),
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(10.0),
            top: Val::Px(top_px),
            ..default()
        },
        Visibility::Hidden,
        marker,
        ScoreLevelUI,
    ));
}

pub fn format_key(key: KeyCode) -> String {
    let debug = format!("{key:?}");
    debug.strip_prefix("Key").or_else(|| debug.strip_prefix("Arrow")).unwrap_or(&debug).to_string()
}

/// Debug assertion to ensure exactly one Camera2d entity exists
pub fn check_single_camera(q: Query<Entity, With<Camera2d>>) {
    assert!(q.iter().count() == 1, "Found multiple Camera2d entities");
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

pub fn teardown_game(mut commands: Commands, entities: Query<Entity, RunEntities>) {
    for entity in &entities {
        commands.entity(entity).despawn();
    }
}

/// Starts a fresh run (the previous one was torn down when it ended).
pub fn game_reset_and_setup(
    mut commands: Commands,
    mut engine: ResMut<Engine>,
    mut playfield: ResMut<Playfield>,
    mut held_piece: ResMut<HeldPiece>,
    mut score: ResMut<crate::score::Score>,
    mut level: ResMut<crate::score::Level>,
    mut lines_cleared: ResMut<crate::score::LinesCleared>,
    mut run_stats: ResMut<crate::score::RunStats>,
    mut next_seed: ResMut<NextQueueSeed>,
    mut pending_garbage: ResMut<PendingGarbage>,
) {
    // Versus matches share a seed so both players face the same pieces;
    // solo games use an entropy seed.
    engine.0 = Game::new(next_seed.0.take().unwrap_or_else(entropy_seed));
    playfield.reset();
    pending_garbage.0 = 0;
    *held_piece = HeldPiece::default();
    *score = crate::score::Score::default();
    *level = crate::score::Level::default();
    *lines_cleared = crate::score::LinesCleared::default();
    *run_stats = default();
    spawn_piece_entities(&mut commands);
}

/// Generic system: despawn every entity carrying marker component `M`.
/// Used by screen `OnExit` handlers and the input-hint clean-up.
pub fn despawn_all<M: Component>(mut commands: Commands, query: Query<Entity, With<M>>) {
    for entity in &query {
        commands.entity(entity).despawn();
    }
}
