//! In-game opponent mirror for versus mode: a small render-only copy of the
//! opponent's board (stack + active piece + score) fed by `net::OpponentBoard`.

use bevy::prelude::*;
use tetris_core::board::Playfield as CorePlayfield;
use tetris_core::engine::shape;

use crate::game::Engine;
use crate::game_config::{
    BOARD_SIZE, BORDER_COLOR, CELL_SIZE, GRID_WIDTH_CELLS, PALETTE, PieceType,
    VISIBLE_GRID_HEIGHT_CELLS, border_rects, to_bevy_color,
};
use crate::net::{OpponentBoard, PendingGarbage, in_versus};
use crate::setup::despawn_all;
use crate::state::AppState;
use crate::ui_styles::text_style;

/// Mirror cell side in pixels.
const MIRROR_CELL: f32 = 12.0;
/// World-space center of the mirror board.
const MIRROR_CENTER: Vec2 = Vec2::new(310.0, -230.0);
const MIRROR_BORDER: f32 = 2.0;
const EMPTY_CELL_COLOR: Color = Color::srgba(1.0, 1.0, 1.0, 0.06);

/// Marker for every entity belonging to the mirror view.
#[derive(Component)]
pub struct OpponentViewUi;

#[derive(Component)]
struct OpponentCell {
    x: i32,
    y: i32,
}

#[derive(Component)]
struct OpponentActiveCell;

#[derive(Component)]
struct OpponentScoreText;

/// Red bar left of the local board showing queued incoming garbage rows.
#[derive(Component)]
struct GarbageMeter;

const GARBAGE_METER_WIDTH: f32 = 8.0;
const GARBAGE_METER_COLOR: Color = Color::srgb(0.9, 0.2, 0.2);

pub struct VersusUiPlugin;

impl Plugin for VersusUiPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(AppState::Playing), spawn_opponent_view.run_if(in_versus))
            .add_systems(
                Update,
                (
                    (update_opponent_cells, update_opponent_active, update_opponent_score)
                        .run_if(resource_changed::<OpponentBoard>),
                    update_garbage_meter,
                )
                    .run_if(in_state(AppState::Playing))
                    .run_if(in_versus),
            )
            .add_systems(OnExit(AppState::Playing), despawn_all::<OpponentViewUi>);
    }
}

/// World position of the center of mirror cell `(x, y)`; `y = 0` is the
/// bottom row, hidden rows are not rendered.
fn mirror_cell_pos(x: i32, y: i32) -> Vec2 {
    let w = GRID_WIDTH_CELLS as f32 * MIRROR_CELL;
    let h = VISIBLE_GRID_HEIGHT_CELLS as f32 * MIRROR_CELL;
    MIRROR_CENTER
        + Vec2::new(
            (x as f32 + 0.5) * MIRROR_CELL - w / 2.0,
            (y as f32 + 0.5) * MIRROR_CELL - h / 2.0,
        )
}

fn mirror_cell_sprite(color: Color) -> Sprite {
    Sprite { color, custom_size: Some(Vec2::splat(MIRROR_CELL * 0.92)), ..default() }
}

fn spawn_opponent_view(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    mut opponent: ResMut<OpponentBoard>,
) {
    // Force a repaint of all cells on (re)spawn.
    opponent.set_changed();

    let w = GRID_WIDTH_CELLS as f32 * MIRROR_CELL;
    let h = VISIBLE_GRID_HEIGHT_CELLS as f32 * MIRROR_CELL;
    for (size, offset) in border_rects(w, h, MIRROR_BORDER) {
        commands.spawn((
            Sprite { color: BORDER_COLOR, custom_size: Some(size), ..default() },
            Transform::from_translation((MIRROR_CENTER + offset).extend(0.0)),
            OpponentViewUi,
        ));
    }

    for y in 0..VISIBLE_GRID_HEIGHT_CELLS {
        for x in 0..GRID_WIDTH_CELLS {
            let pos = mirror_cell_pos(x, y);
            commands.spawn((
                mirror_cell_sprite(EMPTY_CELL_COLOR),
                Transform::from_xyz(pos.x, pos.y, 0.1),
                OpponentCell { x, y },
                OpponentViewUi,
            ));
        }
    }

    for _ in 0..4 {
        commands.spawn((
            mirror_cell_sprite(Color::WHITE),
            Transform::from_xyz(MIRROR_CENTER.x, MIRROR_CENTER.y, 0.2),
            Visibility::Hidden,
            OpponentActiveCell,
            OpponentViewUi,
        ));
    }

    commands.spawn((
        Text2d::new("OPPONENT"),
        text_style(&asset_server, 18.0, Color::WHITE),
        Transform::from_xyz(MIRROR_CENTER.x, MIRROR_CENTER.y + h / 2.0 + 18.0, 0.1),
        OpponentViewUi,
    ));
    commands.spawn((
        Text2d::new("Score: 0"),
        text_style(&asset_server, 14.0, Color::srgb(0.8, 0.8, 0.8)),
        Transform::from_xyz(MIRROR_CENTER.x, MIRROR_CENTER.y - h / 2.0 - 16.0, 0.1),
        OpponentScoreText,
        OpponentViewUi,
    ));

    // Incoming-garbage meter, hugging the left edge of the local board.
    commands.spawn((
        Sprite {
            color: GARBAGE_METER_COLOR,
            custom_size: Some(Vec2::new(GARBAGE_METER_WIDTH, 0.0)),
            ..default()
        },
        Transform::from_xyz(0.0, 0.0, 0.1),
        Visibility::Hidden,
        GarbageMeter,
        OpponentViewUi,
    ));
}

/// Bar as tall as the pending garbage rows, anchored to the board's
/// bottom-left so it grows the way the garbage will.
fn update_garbage_meter(
    inbox: Res<PendingGarbage>,
    engine: Res<Engine>,
    mut meter: Query<(&mut Sprite, &mut Transform, &mut Visibility), With<GarbageMeter>>,
) {
    let pending = inbox.0 + engine.pending_garbage();
    let rows = pending.min(VISIBLE_GRID_HEIGHT_CELLS as u32);
    let height = rows as f32 * CELL_SIZE;
    for (mut sprite, mut transform, mut visibility) in meter.iter_mut() {
        if rows == 0 {
            *visibility = Visibility::Hidden;
            continue;
        }
        sprite.custom_size = Some(Vec2::new(GARBAGE_METER_WIDTH, height));
        transform.translation.x = -BOARD_SIZE.x / 2.0 - GARBAGE_METER_WIDTH / 2.0 - 4.0;
        transform.translation.y = -BOARD_SIZE.y / 2.0 + height / 2.0;
        *visibility = Visibility::Visible;
    }
}

fn update_opponent_cells(
    opponent: Res<OpponentBoard>,
    mut cells: Query<(&OpponentCell, &mut Sprite)>,
) {
    for (cell, mut sprite) in cells.iter_mut() {
        let index = opponent.cells[CorePlayfield::idx(cell.x, cell.y)] as usize;
        sprite.color = if index == 0 || index >= PALETTE.len() {
            EMPTY_CELL_COLOR
        } else {
            to_bevy_color(PALETTE[index])
        };
    }
}

fn update_opponent_active(
    opponent: Res<OpponentBoard>,
    mut cells: Query<(&mut Transform, &mut Visibility, &mut Sprite), With<OpponentActiveCell>>,
) {
    let decoded = opponent
        .active
        .and_then(|a| PieceType::from_index(a.kind).map(|kind| (kind, shape(kind, a.rot), a)));
    let Some((kind, piece_cells, active)) = decoded else {
        for (_, mut vis, _) in cells.iter_mut() {
            *vis = Visibility::Hidden;
        }
        return;
    };
    let color = to_bevy_color(kind.color());
    for ((mut transform, mut vis, mut sprite), &(dx, dy)) in
        cells.iter_mut().zip(piece_cells.iter())
    {
        let x = active.x as i32 + dx;
        let y = active.y as i32 + dy;
        if (0..GRID_WIDTH_CELLS).contains(&x) && (0..VISIBLE_GRID_HEIGHT_CELLS).contains(&y) {
            let pos = mirror_cell_pos(x, y);
            transform.translation.x = pos.x;
            transform.translation.y = pos.y;
            sprite.color = color;
            *vis = Visibility::Visible;
        } else {
            *vis = Visibility::Hidden;
        }
    }
}

fn update_opponent_score(
    opponent: Res<OpponentBoard>,
    mut query: Query<&mut Text2d, With<OpponentScoreText>>,
) {
    for mut text in query.iter_mut() {
        text.0 = format!("Score: {}  Lv {}", opponent.points, opponent.level + 1);
    }
}
