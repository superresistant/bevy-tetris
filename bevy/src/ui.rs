use bevy::prelude::*;
use bevy::state::prelude::in_state;

use crate::game_config::{
    self, CELL_SIZE, GRID_WIDTH_CELLS, PieceType, VISIBLE_GRID_HEIGHT_CELLS, cell_sprite,
    to_bevy_color,
};
use crate::piece::{HeldPiece, PieceQueue};
use crate::state::AppState;

#[derive(Component)]
pub struct NextPreviewPiece;

#[derive(Component)]
pub struct HoldPreviewPiece;

pub struct TetrisUiPlugin;

impl Plugin for TetrisUiPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            update_piece_previews.run_if(in_state(AppState::Playing)),
        );
    }
}

fn spawn_preview_piece<T: Component>(
    commands: &mut Commands,
    piece_type: PieceType,
    world_pos: Vec3,
    marker: T,
) {
    let color = to_bevy_color(piece_type.color());
    let shape = game_config::get_piece_shape_coords(piece_type, 0);
    // PIECE_SHAPES rotation 0 is not uniformly centered around the origin:
    // the I tetromino sits at cells x = 0..3 while every other piece is
    // roughly centered on x = 0. Rendering them all with the same anchor
    // makes the I preview look shifted right (and clip off the window when
    // used in the NEXT queue). Recenter on the piece's bounding box so
    // every preview lines up around `world_pos`.
    let mut min_x = i32::MAX;
    let mut max_x = i32::MIN;
    let mut min_y = i32::MAX;
    let mut max_y = i32::MIN;
    for &(x, y) in &shape {
        min_x = min_x.min(x);
        max_x = max_x.max(x);
        min_y = min_y.min(y);
        max_y = max_y.max(y);
    }
    let cx = (min_x + max_x) as f32 * 0.5;
    let cy = (min_y + max_y) as f32 * 0.5;
    commands
        .spawn((Transform::from_translation(world_pos), marker))
        .with_children(|parent| {
            for &(x, y) in &shape {
                parent.spawn((
                    cell_sprite(color, 1.0),
                    Transform::from_xyz(
                        (x as f32 - cx) * CELL_SIZE,
                        (y as f32 - cy) * CELL_SIZE,
                        0.0,
                    ),
                ));
            }
        });
}

pub fn update_piece_previews(
    mut commands: Commands,
    piece_queue: Res<PieceQueue>,
    held_piece: Res<HeldPiece>,
    next_query: Query<Entity, With<NextPreviewPiece>>,
    hold_query: Query<Entity, With<HoldPreviewPiece>>,
) {
    for e in next_query.iter().chain(hold_query.iter()) {
        commands.entity(e).despawn();
    }

    let board_w = GRID_WIDTH_CELLS as f32 * CELL_SIZE;
    let board_h = VISIBLE_GRID_HEIGHT_CELLS as f32 * CELL_SIZE;
    let top_y = board_h / 2.0 - 2.0 * CELL_SIZE;
    // 2.5 cells of clearance from the playfield border. With the bounding-
    // box centering above, an I tetromino preview spans 4 cells = 160 px
    // around its anchor, so a 2.5-cell offset keeps the I inside the
    // default 800 px-wide window with ~20 px of margin on each side.
    let lateral_offset = 2.5 * CELL_SIZE;

    if let Some(piece_type) = held_piece.piece_type {
        let pos = Vec3::new(-board_w / 2.0 - lateral_offset, top_y, 1.0);
        spawn_preview_piece(&mut commands, piece_type, pos, HoldPreviewPiece);
    }

    for (idx, piece_type) in piece_queue.queue.iter().rev().take(3).enumerate() {
        let pos = Vec3::new(
            board_w / 2.0 + lateral_offset,
            top_y - idx as f32 * 3.0 * CELL_SIZE,
            1.0,
        );
        spawn_preview_piece(&mut commands, *piece_type, pos, NextPreviewPiece);
    }
}
