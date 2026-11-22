use bevy::prelude::*;
use tetris_core::engine::shape;

use crate::game::Engine;
use crate::game_config::{BOARD_SIZE, CELL_SIZE, PieceType, cell_sprite, to_bevy_color};
use crate::piece::HeldPiece;
use crate::state::AppState;

#[derive(Component)]
pub struct NextPreviewPiece;

#[derive(Component)]
pub struct HoldPreviewPiece;

pub struct TetrisUiPlugin;

impl Plugin for TetrisUiPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, update_piece_previews.run_if(in_state(AppState::Playing)));
    }
}

fn spawn_preview_piece<T: Component>(
    commands: &mut Commands,
    kind: PieceType,
    world_pos: Vec3,
    marker: T,
) {
    let color = to_bevy_color(kind.color());
    let cells = shape(kind, 0);
    // Shapes are rotation-box local, so recenter on the bounding box to
    // line every preview up around `world_pos`.
    let mut min_x = i32::MAX;
    let mut max_x = i32::MIN;
    let mut min_y = i32::MAX;
    let mut max_y = i32::MIN;
    for &(x, y) in &cells {
        min_x = min_x.min(x);
        max_x = max_x.max(x);
        min_y = min_y.min(y);
        max_y = max_y.max(y);
    }
    let cx = (min_x + max_x) as f32 * 0.5;
    let cy = (min_y + max_y) as f32 * 0.5;
    commands
        .spawn((Transform::from_translation(world_pos), Visibility::default(), marker))
        .with_children(|parent| {
            for &(x, y) in &cells {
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

/// Held piece and the first three upcoming pieces, as last drawn.
type Previews = (Option<PieceType>, [Option<PieceType>; 3]);

pub fn update_piece_previews(
    mut commands: Commands,
    engine: Res<Engine>,
    held_piece: Res<HeldPiece>,
    mut shown: Local<Previews>,
    next_query: Query<Entity, With<NextPreviewPiece>>,
    hold_query: Query<Entity, With<HoldPreviewPiece>>,
) {
    let mut upcoming = engine.upcoming();
    let wanted: Previews = (held_piece.kind, std::array::from_fn(|_| upcoming.next()));
    if *shown == wanted && !next_query.is_empty() {
        return;
    }
    for e in next_query.iter().chain(hold_query.iter()) {
        commands.entity(e).despawn();
    }

    let top_y = BOARD_SIZE.y / 2.0 - 2.0 * CELL_SIZE;
    // Keeps a centred I preview (4 cells) inside the window.
    let lateral_offset = 2.5 * CELL_SIZE;

    if let Some(kind) = wanted.0 {
        let pos = Vec3::new(-BOARD_SIZE.x / 2.0 - lateral_offset, top_y, 1.0);
        spawn_preview_piece(&mut commands, kind, pos, HoldPreviewPiece);
    }

    for (idx, &kind) in wanted.1.iter().flatten().enumerate() {
        let pos = Vec3::new(
            BOARD_SIZE.x / 2.0 + lateral_offset,
            top_y - idx as f32 * 3.0 * CELL_SIZE,
            1.0,
        );
        spawn_preview_piece(&mut commands, kind, pos, NextPreviewPiece);
    }
    *shown = wanted;
}
