//! Active piece, ghost piece, hold/queue resources, piece visuals, and the
//! piece-related system schedule.

use bevy::prelude::*;
use bevy::sprite::Anchor;
use bevy::text::{Justify, TextColor, TextFont, TextLayout};
use bevy::state::prelude::{NextState, in_state};
use rand::{Rng, rng};
use std::collections::HashMap;
use tetris_core::piece_queue as core_queue;

use crate::board::{
    LandedBlock, LandedBlockPool, Playfield, recycle_block_entity, spawn_block_from_pool,
};
use crate::effects::{TemporaryEffect, TemporaryEffectPool, spawn_pooled};
use crate::events::{HoldPieceEvent, LockPieceEvent, OutgoingGarbageEvent, SpawnTrailEvent};
use crate::game_config::{
    self, CELL_SIZE, GHOST_PIECE_COLOR, GRID_WIDTH_CELLS, PieceType, SPAWN_POSITION_GRID,
    VISIBLE_GRID_HEIGHT_CELLS, cell_sprite, grid_to_world, to_bevy_color,
};
use crate::movement::{LockDelayTimer, MovementSystemSets, is_position_valid};
use crate::net::PendingGarbage;
use crate::score::{AchievementStats, LinesClearedEvent};
use crate::state::AppState;

// ---------------------------------------------------------------------
// Components and resources
// ---------------------------------------------------------------------

#[derive(Component, Debug, Clone, Copy)]
pub struct PieceCell;

#[derive(Component, Debug)]
pub struct PieceChildren(pub [Entity; 4]);

#[derive(Component, Debug)]
pub struct ActivePiece {
    pub grid_pos: IVec2,
    pub shape_coords: [(i32, i32); 4],
    pub rotation_state: u8,
    pub piece_type: PieceType,
}

#[derive(Component, Debug)]
pub struct GhostPiece {
    pub grid_pos: IVec2,
    pub shape_coords: [(i32, i32); 4],
}

/// Lifetime of the per-cell motion trail spawned behind a falling piece.
pub const TRAIL_CELL_LIFETIME: f32 = 0.05;

#[derive(Resource, Debug, Clone, Default)]
pub struct HeldPiece {
    pub piece_type: Option<PieceType>,
    pub rotation_state: Option<u8>,
}

#[derive(Resource, Debug, Clone, Copy)]
pub struct CanHold(pub bool);

impl Default for CanHold {
    fn default() -> Self {
        Self(true)
    }
}

#[derive(Resource, Debug, Default, Deref, DerefMut)]
pub struct PieceQueue(pub core_queue::PieceQueue);

// ---------------------------------------------------------------------
// Plugin + ordering
// ---------------------------------------------------------------------

#[derive(SystemSet, Debug, Hash, PartialEq, Eq, Clone)]
pub enum PieceSystemSets {
    PieceHandling,
    GhostPieceHandling,
    VisualEffects,
}

pub struct PiecePlugin;

impl Plugin for PiecePlugin {
    fn build(&self, app: &mut App) {
        use PieceSystemSets::*;
        app.init_resource::<LandedBlockPool>()
            .configure_sets(
                Update,
                (
                    PieceHandling
                        .after(MovementSystemSets::HoldPieceHandling)
                        .after(MovementSystemSets::LockPieceCheck),
                    GhostPieceHandling.after(PieceHandling),
                    VisualEffects.after(PieceHandling),
                )
                    .run_if(in_state(AppState::Playing)),
            )
            .add_systems(
                Update,
                (
                    handle_hold_piece_system.in_set(MovementSystemSets::HoldPieceHandling),
                    handle_piece_lock.in_set(PieceHandling),
                    (
                        spawn_ghost_piece_system,
                        update_ghost_piece_position_system.after(spawn_ghost_piece_system),
                    )
                        .in_set(GhostPieceHandling),
                    (
                        update_piece_cell_visuals,
                        update_ghost_piece_visuals_system,
                        spawn_trail_visuals_system,
                        render_playfield_system
                            .run_if(bevy::prelude::resource_changed::<Playfield>),
                    )
                        .in_set(VisualEffects),
                ),
            );
    }
}

// ---------------------------------------------------------------------
// Spawning helpers
// ---------------------------------------------------------------------

/// Spawn cell sprites at each `shape_coords` offset, parent them to `parent`,
/// and attach a `PieceChildren` index. Used by both active and ghost pieces.
fn attach_piece_cells(
    commands: &mut Commands,
    parent: Entity,
    shape_coords: &[(i32, i32); 4],
    color: Color,
) {
    let children: [Entity; 4] = std::array::from_fn(|i| {
        let (x, y) = shape_coords[i];
        commands
            .spawn((
                cell_sprite(color, 1.0),
                Transform::from_xyz(x as f32 * CELL_SIZE, y as f32 * CELL_SIZE, 0.0),
            ))
            .id()
    });
    for &c in &children {
        commands.entity(parent).add_child(c);
    }
    commands.entity(parent).insert(PieceChildren(children));
}

fn spawn_active_piece(
    commands: &mut Commands,
    grid_pos: IVec2,
    piece_type: PieceType,
    rotation_state: u8,
    achievements: &mut AchievementStats,
    spawn_time: f64,
) {
    achievements.last_piece_spawn_time = spawn_time;
    let shape_coords = game_config::get_piece_shape_coords(piece_type, rotation_state);
    let world_pos = grid_to_world(grid_pos.x, grid_pos.y);

    let parent = commands
        .spawn((
            ActivePiece {
                grid_pos,
                shape_coords,
                rotation_state,
                piece_type,
            },
            Transform::from_xyz(world_pos.x, world_pos.y, 1.0),
            Visibility::Visible,
        ))
        .id();
    attach_piece_cells(commands, parent, &shape_coords, to_bevy_color(piece_type.color()));
    commands.entity(parent).insert(PieceCell);
}

/// Spawns the very first piece when the game starts.
pub fn spawn_initial_piece(
    mut commands: Commands,
    mut piece_queue: ResMut<PieceQueue>,
    mut achievements: ResMut<AchievementStats>,
    time: Res<Time>,
) {
    spawn_active_piece(
        &mut commands,
        IVec2::new(SPAWN_POSITION_GRID.0, SPAWN_POSITION_GRID.1),
        piece_queue.next_piece(),
        0,
        &mut achievements,
        time.elapsed_secs_f64(),
    );
}

// ---------------------------------------------------------------------
// Active piece: position visuals
// ---------------------------------------------------------------------

pub fn update_piece_cell_visuals(
    mut query: Query<(&ActivePiece, &mut Transform), Changed<ActivePiece>>,
) {
    for (p, mut t) in query.iter_mut() {
        let w = grid_to_world(p.grid_pos.x, p.grid_pos.y);
        t.translation = Vec3::new(w.x, w.y, t.translation.z);
    }
}

// ---------------------------------------------------------------------
// Piece lock + line clear
// ---------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
pub fn handle_piece_lock(
    mut commands: Commands,
    mut effect_pool: ResMut<TemporaryEffectPool>,
    mut lock_event_reader: MessageReader<LockPieceEvent>,
    active_piece_query: Query<(Entity, &ActivePiece)>,
    ghost_piece_query: Query<Entity, With<GhostPiece>>,
    mut can_hold_res: ResMut<CanHold>,
    mut playfield: ResMut<Playfield>,
    mut piece_queue: ResMut<PieceQueue>,
    asset_server: Res<AssetServer>,
    mut next_state: ResMut<NextState<AppState>>,
    mut lines_cleared_events: MessageWriter<LinesClearedEvent>,
    mut achievements: ResMut<AchievementStats>,
    mut pending_garbage: ResMut<PendingGarbage>,
    mut outgoing_garbage: MessageWriter<OutgoingGarbageEvent>,
    time: Res<Time>,
) {
    if lock_event_reader.read().next().is_none() {
        return;
    }

    let Ok((piece_entity, locked)) = active_piece_query.single() else {
        error!("LockPieceEvent received, but no/multiple ActivePiece found.");
        return;
    };

    stamp_piece_into_playfield(
        &mut commands,
        &mut effect_pool.available,
        &mut playfield,
        locked,
    );

    let (lines_cleared_count, cleared_y_indices) = playfield.check_and_clear_lines_with_indices();

    let clear_time = (time.elapsed_secs_f64() - achievements.last_piece_spawn_time) as f32;
    lines_cleared_events.write(LinesClearedEvent {
        lines: lines_cleared_count,
        clear_time,
    });

    if lines_cleared_count > 0 {
        spawn_line_clear_effects(
            &mut commands,
            &mut effect_pool.available,
            &asset_server,
            &cleared_y_indices,
            lines_cleared_count,
        );
    }

    commands.entity(piece_entity).despawn();
    if let Ok(ghost_entity) = ghost_piece_query.single() {
        commands.entity(ghost_entity).despawn();
    }

    // Versus garbage, offset rule: garbage earned by this clear first
    // cancels pending incoming garbage; only the remainder is sent. What
    // remains pending enters between the lock and the next spawn, so the
    // spawn-validity check below also decides top-out by garbage.
    let earned = tetris_core::net::garbage_for_clear(lines_cleared_count) as u32;
    let cancelled = earned.min(pending_garbage.0);
    pending_garbage.0 -= cancelled;
    let outgoing = (earned - cancelled) as u8;
    if outgoing > 0 {
        outgoing_garbage.write(OutgoingGarbageEvent { lines: outgoing });
    }
    let incoming_garbage = std::mem::take(&mut pending_garbage.0);
    if incoming_garbage > 0 {
        let hole = rng().random_range(0..GRID_WIDTH_CELLS);
        playfield.insert_garbage_rows(incoming_garbage, hole);
    }

    let spawn_pos = IVec2::new(SPAWN_POSITION_GRID.0, SPAWN_POSITION_GRID.1);
    let next_piece_type = piece_queue.next_piece();

    if !is_position_valid(
        &game_config::get_piece_shape_coords(next_piece_type, 0),
        spawn_pos,
        &playfield,
    ) {
        info!("Game Over: next piece cannot spawn.");
        next_state.set(AppState::GameOver);
    } else {
        spawn_active_piece(
            &mut commands,
            spawn_pos,
            next_piece_type,
            0,
            achievements.as_mut(),
            time.elapsed_secs_f64(),
        );
    }

    can_hold_res.0 = true;
}

fn stamp_piece_into_playfield(
    commands: &mut Commands,
    effect_pool: &mut Vec<Entity>,
    playfield: &mut Playfield,
    locked: &ActivePiece,
) {
    let palette_index = locked.piece_type.palette_index();
    for &(local_x, local_y) in locked.shape_coords.iter() {
        let cell_abs_x = locked.grid_pos.x + local_x;
        let cell_abs_y = locked.grid_pos.y + local_y;
        playfield.set_cell(cell_abs_x, cell_abs_y, palette_index);

        let world_pos = grid_to_world(cell_abs_x, cell_abs_y);
        spawn_pooled(
            commands,
            effect_pool,
            (
                cell_sprite(Color::srgba(1.0, 1.0, 1.0, 0.7), 1.0),
                Transform::from_xyz(world_pos.x, world_pos.y, 1.5),
                TemporaryEffect {
                    timer: Timer::from_seconds(0.15, TimerMode::Once),
                    fade_out: true,
                    ..default()
                },
            ),
        );
    }
}

fn spawn_line_clear_effects(
    commands: &mut Commands,
    effect_pool: &mut Vec<Entity>,
    asset_server: &AssetServer,
    cleared_y_indices: &[usize],
    lines_cleared_count: u32,
) {
    const PARTICLES_SPAWN_STEP: usize = 2;
    let is_tetris = lines_cleared_count >= 4;
    let mut rng_instance = rng();

    for &y_idx in cleared_y_indices {
        for x_grid in (0..GRID_WIDTH_CELLS).step_by(PARTICLES_SPAWN_STEP) {
            let world_pos = grid_to_world(x_grid, y_idx as i32);
            let velocity = Vec2::new(
                rng_instance.random_range(-70.0..70.0),
                rng_instance.random_range(-30.0..30.0) + if is_tetris { 50.0 } else { 20.0 },
            );
            let particle_color = Color::srgba(
                rng_instance.random_range(0.7..1.0),
                rng_instance.random_range(0.7..1.0),
                1.0,
                0.6,
            );
            spawn_pooled(
                commands,
                effect_pool,
                (
                    cell_sprite(particle_color, 0.25),
                    Transform::from_xyz(world_pos.x, world_pos.y, 1.6),
                    TemporaryEffect {
                        timer: Timer::from_seconds(
                            rng_instance.random_range(0.3..0.6),
                            TimerMode::Once,
                        ),
                        initial_velocity: Some(velocity),
                        fade_out: true,
                        shrink: true,
                        ..default()
                    },
                ),
            );
        }
    }

    if is_tetris {
        let board_w = GRID_WIDTH_CELLS as f32 * CELL_SIZE;
        let board_h = VISIBLE_GRID_HEIGHT_CELLS as f32 * CELL_SIZE;
        spawn_pooled(
            commands,
            effect_pool,
            (
                Sprite {
                    color: Color::srgba(1.0, 1.0, 0.8, 0.4),
                    custom_size: Some(Vec2::new(board_w, board_h)),
                    ..default()
                },
                Transform::from_xyz(0.0, 0.0, 2.0),
                TemporaryEffect {
                    timer: Timer::from_seconds(0.25, TimerMode::Once),
                    fade_out: true,
                    ..default()
                },
            ),
        );
    }

    let label = match lines_cleared_count {
        1 => "SINGLE!",
        2 => "DOUBLE!",
        3 => "TRIPLE!",
        _ => "TETRIS!",
    };
    let popup_y_grid = VISIBLE_GRID_HEIGHT_CELLS as f32 / 2.0 + 1.0;
    let pos = grid_to_world(GRID_WIDTH_CELLS / 2, popup_y_grid as i32);
    spawn_pooled(
        commands,
        effect_pool,
        (
            Text2d::new(label),
            TextFont {
                font: asset_server.load("fonts/FiraSans-Bold.ttf"),
                font_size: CELL_SIZE * 0.8,
                ..default()
            },
            TextColor(Color::WHITE),
            TextLayout::new_with_justify(Justify::Center),
            Anchor::CENTER,
            Transform::from_xyz(pos.x, pos.y, 2.1),
            TemporaryEffect {
                timer: Timer::from_seconds(0.8, TimerMode::Once),
                initial_velocity: Some(Vec2::new(0.0, CELL_SIZE * 0.5)),
                fade_out: true,
                ..default()
            },
        ),
    );
}

// ---------------------------------------------------------------------
// Hold piece
// ---------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
pub fn handle_hold_piece_system(
    mut commands: Commands,
    mut ev_hold_piece: MessageReader<HoldPieceEvent>,
    active_piece_query: Query<(Entity, &ActivePiece)>,
    ghost_piece_query: Query<Entity, With<GhostPiece>>,
    mut held_piece_res: ResMut<HeldPiece>,
    mut can_hold_res: ResMut<CanHold>,
    mut lock_delay_timer: ResMut<LockDelayTimer>,
    mut piece_queue: ResMut<PieceQueue>,
    mut achievements: ResMut<AchievementStats>,
    time: Res<Time>,
) {
    if ev_hold_piece.read().next().is_none() {
        return;
    }
    if !can_hold_res.0 {
        info!("Cannot hold piece, already used this turn.");
        return;
    }

    if let Ok((active_entity, active_piece_data)) = active_piece_query.single() {
        commands.entity(active_entity).despawn();
        if let Ok(ghost_entity) = ghost_piece_query.single() {
            commands.entity(ghost_entity).despawn();
        }

        let spawn_pos = IVec2::new(SPAWN_POSITION_GRID.0, SPAWN_POSITION_GRID.1);
        let previously_held = held_piece_res.piece_type;
        let held_rotation = held_piece_res.rotation_state.unwrap_or(0);

        // Swap: the currently active piece goes into hold; whatever was in
        // hold (or the next queued piece) becomes active.
        held_piece_res.piece_type = Some(active_piece_data.piece_type);
        held_piece_res.rotation_state = Some(0);

        let (next_type, next_rotation) = match previously_held {
            Some(t) => (t, held_rotation),
            None => (piece_queue.next_piece(), 0),
        };
        spawn_active_piece(
            &mut commands,
            spawn_pos,
            next_type,
            next_rotation,
            achievements.as_mut(),
            time.elapsed_secs_f64(),
        );

        can_hold_res.0 = false;
        lock_delay_timer.cancel();
    } else {
        error!("HoldPieceEvent received, but no/multiple ActivePiece found.");
    }
}

// ---------------------------------------------------------------------
// Motion trail behind a falling piece
// ---------------------------------------------------------------------

pub fn spawn_trail_visuals_system(
    mut commands: Commands,
    mut effect_pool: ResMut<TemporaryEffectPool>,
    mut trail_event_reader: MessageReader<SpawnTrailEvent>,
) {
    const TRAIL_COLOR: Color = Color::srgba(0.8, 0.8, 1.0, 0.35);

    for event in trail_event_reader.read() {
        let world_pos = grid_to_world(event.grid_pos.x, event.grid_pos.y);
        for &(local_x, local_y) in event.shape_coords.iter() {
            spawn_pooled(
                &mut commands,
                &mut effect_pool.available,
                (
                    cell_sprite(TRAIL_COLOR, 1.0),
                    Transform::from_xyz(
                        world_pos.x + (local_x as f32 * CELL_SIZE),
                        world_pos.y + (local_y as f32 * CELL_SIZE),
                        0.5, // Below active piece, above playfield.
                    ),
                    TemporaryEffect {
                        timer: Timer::from_seconds(TRAIL_CELL_LIFETIME, TimerMode::Once),
                        fade_out: true,
                        ..default()
                    },
                ),
            );
        }
    }
}

// ---------------------------------------------------------------------
// Ghost piece
// ---------------------------------------------------------------------

pub fn spawn_ghost_piece_system(
    mut commands: Commands,
    active_piece_query: Query<&ActivePiece, Added<ActivePiece>>,
    existing_ghost_query: Query<Entity, With<GhostPiece>>,
) {
    if let Ok(active_piece) = active_piece_query.single() {
        for old_ghost_entity in &existing_ghost_query {
            commands.entity(old_ghost_entity).despawn();
        }

        let shape = active_piece.shape_coords;
        let world_pos = grid_to_world(active_piece.grid_pos.x, active_piece.grid_pos.y);
        let parent = commands
            .spawn((
                GhostPiece { grid_pos: active_piece.grid_pos, shape_coords: shape },
                Transform::from_xyz(world_pos.x, world_pos.y, 0.9),
                Visibility::Visible,
            ))
            .id();
        attach_piece_cells(&mut commands, parent, &shape, to_bevy_color(GHOST_PIECE_COLOR));
    }
}

#[allow(clippy::type_complexity)]
pub fn update_ghost_piece_position_system(
    active_piece_query: Query<&ActivePiece, Or<(Added<ActivePiece>, Changed<ActivePiece>)>>,
    mut ghost_piece_query: Query<&mut GhostPiece>,
    playfield: Res<Playfield>,
) {
    if let Ok(active_piece) = active_piece_query.single()
        && let Ok(mut ghost_piece) = ghost_piece_query.single_mut()
    {
        let shape = active_piece.shape_coords;
        let mut projected_y = active_piece.grid_pos.y;
        while is_position_valid(
            &shape,
            IVec2::new(active_piece.grid_pos.x, projected_y - 1),
            &playfield,
        ) {
            projected_y -= 1;
        }
        let new_ghost_grid_pos = IVec2::new(active_piece.grid_pos.x, projected_y);
        if ghost_piece.grid_pos != new_ghost_grid_pos {
            ghost_piece.grid_pos = new_ghost_grid_pos;
        }
        if ghost_piece.shape_coords != shape {
            ghost_piece.shape_coords = shape;
        }
    }
}

pub fn update_ghost_piece_visuals_system(
    mut parent_query: Query<(&GhostPiece, &mut Transform, &PieceChildren), Changed<GhostPiece>>,
    mut child_transforms: Query<&mut Transform, Without<GhostPiece>>,
) {
    for (ghost, mut t, children) in parent_query.iter_mut() {
        let w = grid_to_world(ghost.grid_pos.x, ghost.grid_pos.y);
        t.translation = Vec3::new(w.x, w.y, t.translation.z);

        for (child, &(lx, ly)) in children.0.iter().zip(ghost.shape_coords.iter()) {
            if let Ok(mut ct) = child_transforms.get_mut(*child) {
                ct.translation.x = lx as f32 * CELL_SIZE;
                ct.translation.y = ly as f32 * CELL_SIZE;
            }
        }
    }
}

// ---------------------------------------------------------------------
// Playfield rendering (landed blocks)
// ---------------------------------------------------------------------

pub fn render_playfield_system(
    mut commands: Commands,
    playfield: Res<Playfield>,
    mut block_pool: ResMut<LandedBlockPool>,
    mut landed_block_query: Query<(
        Entity,
        &LandedBlock,
        &mut Sprite,
        &mut Visibility,
        &mut Transform,
    )>,
) {
    let mut existing_blocks: HashMap<(i32, i32), (Entity, Color)> = HashMap::new();
    for (entity, landed_block, sprite, visibility, _transform) in landed_block_query.iter_mut() {
        if *visibility == Visibility::Visible {
            existing_blocks.insert((landed_block.x, landed_block.y), (entity, sprite.color));
        }
    }

    for y in 0..VISIBLE_GRID_HEIGHT_CELLS {
        for x in 0..GRID_WIDTH_CELLS {
            if let Some(index) = playfield.cells[tetris_core::board::Playfield::idx(x, y)] {
                let new_color = to_bevy_color(game_config::PALETTE[index as usize]);
                if let Some((entity, old_color)) = existing_blocks.remove(&(x, y)) {
                    if old_color != new_color
                        && let Ok(mut components) = landed_block_query.get_mut(entity)
                    {
                        components.2.color = new_color;
                    }
                } else {
                    let world_pos = grid_to_world(x, y);
                    spawn_block_from_pool(
                        &mut commands,
                        &mut block_pool,
                        (
                            cell_sprite(new_color, 1.0),
                            Transform::from_xyz(world_pos.x, world_pos.y, 0.0),
                            Visibility::Visible,
                            LandedBlock { x, y },
                        ),
                    );
                }
            }
        }
    }

    for (_coords, (entity, _color)) in existing_blocks.iter() {
        recycle_block_entity(&mut commands, &mut block_pool, *entity);
    }
}
