//! Piece movement: gravity, horizontal, rotation, collision, lock delay.
//!
//! Public surface: `MovementPlugin`, `MovementSystemSets`, `LockDelayTimer`,
//! `GravityTimer`, `CurrentGravityParameters`, `is_position_valid`.

use crate::board::Playfield;
use crate::effects::{TemporaryEffect, TemporaryEffectPool, spawn_pooled};
use crate::events::{
    HardDropEvent, LockPieceEvent, MoveEvent, PieceCollisionEvent, PieceMovedDownEvent,
    RotateEvent, SoftDropEvent, SonicDropEvent, SpawnTrailEvent,
};
use crate::game_config::{
    self, BASE_GRAVITY_INTERVAL, BASE_GRAVITY_STEPS, CELL_SIZE, GRID_WIDTH_CELLS,
    GameSpeedSettings, LOCK_DELAY_DURATION, PieceType, cell_sprite, grid_to_world,
};
use crate::piece::{ActivePiece, PieceChildren};
use crate::state::AppState;
use bevy::prelude::*;
use bevy::state::prelude::in_state;
use rand::Rng;
use std::time::Duration;

// ---------------------------------------------------------------------
// Plugin + ordering
// ---------------------------------------------------------------------

#[derive(SystemSet, Debug, Hash, PartialEq, Eq, Clone)]
pub enum MovementSystemSets {
    ResetGravityParams,
    HoldPieceHandling,
    HorizontalMovement,
    RotationHandling,
    GravityApplication,
    MovementOutcome,
    LockPieceCheck,
}

pub struct MovementPlugin;

impl Plugin for MovementPlugin {
    fn build(&self, app: &mut App) {
        use MovementSystemSets::*;
        app.init_resource::<GravityTimer>()
            .init_resource::<CurrentGravityParameters>()
            .init_resource::<LockDelayTimer>()
            .configure_sets(
                Update,
                (
                    ResetGravityParams,
                    HoldPieceHandling,
                    HorizontalMovement,
                    RotationHandling,
                    GravityApplication,
                    MovementOutcome,
                    LockPieceCheck,
                )
                    .chain()
                    .run_if(in_state(AppState::Playing)),
            )
            .add_systems(
                Update,
                (
                    reset_gravity_on_soft_drop_change.in_set(ResetGravityParams),
                    handle_horizontal_movement.in_set(HorizontalMovement),
                    handle_rotation.in_set(RotationHandling),
                    apply_gravity_system.in_set(GravityApplication),
                    handle_piece_movement_outcome.in_set(MovementOutcome),
                    check_lock_piece.in_set(LockPieceCheck),
                ),
            );
    }
}

// ---------------------------------------------------------------------
// Resources
// ---------------------------------------------------------------------

#[derive(Resource)]
pub struct LockDelayTimer {
    pub timer: Timer,
    pub is_active: bool,
}

impl Default for LockDelayTimer {
    fn default() -> Self {
        Self {
            timer: Timer::from_seconds(LOCK_DELAY_DURATION, TimerMode::Once),
            is_active: false,
        }
    }
}

impl LockDelayTimer {
    /// Deactivate the lock delay and reset its countdown.
    pub fn cancel(&mut self) {
        self.is_active = false;
        self.timer.reset();
    }
}

#[derive(Resource)]
pub struct GravityTimer(pub Timer);

impl Default for GravityTimer {
    fn default() -> Self {
        Self(Timer::from_seconds(
            BASE_GRAVITY_INTERVAL,
            TimerMode::Repeating,
        ))
    }
}

#[derive(Resource, Debug, Clone)]
pub struct CurrentGravityParameters {
    pub interval_seconds: f32,
    pub steps_per_tick: u32,
}

impl Default for CurrentGravityParameters {
    fn default() -> Self {
        Self {
            interval_seconds: BASE_GRAVITY_INTERVAL,
            steps_per_tick: BASE_GRAVITY_STEPS,
        }
    }
}

// ---------------------------------------------------------------------
// Collision predicate + lock-delay state machine
// ---------------------------------------------------------------------

pub fn is_position_valid(
    shape_coords: &[(i32, i32)],
    target_anchor_grid_pos: IVec2,
    playfield: &Playfield,
) -> bool {
    for &(local_x, local_y) in shape_coords.iter() {
        let cell_abs_x = target_anchor_grid_pos.x + local_x;
        let cell_abs_y = target_anchor_grid_pos.y + local_y;
        if !(0..GRID_WIDTH_CELLS).contains(&cell_abs_x) {
            return false;
        }
        if cell_abs_y < 0 {
            return false;
        }
        if playfield.is_cell_occupied(cell_abs_x, cell_abs_y) {
            return false;
        }
    }
    true
}

pub fn handle_piece_movement_outcome(
    mut piece_moved_reader: MessageReader<PieceMovedDownEvent>,
    mut collision_reader: MessageReader<PieceCollisionEvent>,
    mut lock_delay: ResMut<LockDelayTimer>,
    piece_query: Query<&ActivePiece>,
    playfield: Res<Playfield>,
) {
    if piece_moved_reader.read().len() > 0 {
        lock_delay.cancel();
    }
    if collision_reader.read().len() > 0
        && let Ok(active_piece) = piece_query.single()
    {
        let one_step_down = active_piece.grid_pos - IVec2::Y;
        let should_lock = !is_position_valid(&active_piece.shape_coords, one_step_down, &playfield);
        if should_lock != lock_delay.is_active {
            lock_delay.is_active = should_lock;
            lock_delay.timer.reset();
        }
    }
}

pub fn check_lock_piece(
    time: Res<Time>,
    mut lock_delay: ResMut<LockDelayTimer>,
    mut ev_lock_piece: MessageWriter<LockPieceEvent>,
    piece_query: Query<&ActivePiece>,
    playfield: Res<Playfield>,
) {
    if !lock_delay.is_active || !lock_delay.timer.tick(time.delta()).just_finished() {
        return;
    }
    if let Ok(active_piece) = piece_query.single() {
        let one_step_down = active_piece.grid_pos - IVec2::Y;
        if !is_position_valid(&active_piece.shape_coords, one_step_down, &playfield) {
            ev_lock_piece.write(LockPieceEvent);
        }
    }
    lock_delay.cancel();
}

// ---------------------------------------------------------------------
// Horizontal movement (left / right / sonic drop)
// ---------------------------------------------------------------------

pub fn handle_horizontal_movement(
    mut piece_query: Query<&mut ActivePiece>,
    mut ev_move: MessageReader<MoveEvent>,
    mut ev_sonic_drop: MessageReader<SonicDropEvent>,
    mut lock_delay: ResMut<LockDelayTimer>,
    playfield: Res<Playfield>,
) {
    let Ok(mut active_piece) = piece_query.single_mut() else {
        return;
    };
    if let Some(event) = ev_sonic_drop.read().next() {
        let mut current_x = active_piece.grid_pos.x;
        while is_position_valid(
            &active_piece.shape_coords,
            IVec2::new(current_x + event.direction, active_piece.grid_pos.y),
            &playfield,
        ) {
            current_x += event.direction;
        }
        if current_x != active_piece.grid_pos.x {
            active_piece.grid_pos.x = current_x;
            if lock_delay.is_active {
                lock_delay.cancel();
            }
        }
        ev_move.clear();
        return;
    }
    let delta_x: i32 = ev_move.read().map(|e| e.direction).sum();
    if delta_x != 0 {
        let target = active_piece.grid_pos + IVec2::new(delta_x.signum(), 0);
        if is_position_valid(&active_piece.shape_coords, target, &playfield) {
            active_piece.grid_pos = target;
            if lock_delay.is_active {
                lock_delay.cancel();
            }
        }
    }
}

// ---------------------------------------------------------------------
// Rotation with wall kicks
// ---------------------------------------------------------------------

pub fn handle_rotation(
    mut commands: Commands,
    mut effect_pool: ResMut<TemporaryEffectPool>,
    mut piece_query: Query<(Entity, &mut ActivePiece, &PieceChildren), With<ActivePiece>>,
    mut transform_query: Query<&mut Transform>,
    mut ev_rotate: MessageReader<RotateEvent>,
    mut lock_delay: ResMut<LockDelayTimer>,
    playfield: Res<Playfield>,
) {
    // Messages are double-buffered for two update cycles, so a single
    // RotateEvent stays visible to an unread reader on two consecutive
    // frames. We must drain the reader (clear / read) on every entry, or
    // one tap fires this system twice -- which on I/S/Z pieces (2 rotation
    // states) lands back where it started and looks like the input was
    // ignored. See bevy_ecs MessageReader::is_empty docs for the canonical
    // "is_empty + clear" pattern.
    if ev_rotate.is_empty() {
        return;
    }
    ev_rotate.clear();
    if let Ok((_piece_entity, mut active_piece, existing_children)) = piece_query.single_mut() {
        let piece_type = active_piece.piece_type;
        if piece_type.get_num_rotation_states() <= 1 {
            return;
        }
        let next_rotation_state =
            (active_piece.rotation_state + 1) % piece_type.get_num_rotation_states();
        let new_coords = game_config::get_piece_shape_coords(piece_type, next_rotation_state);
        const KICKS_DEFAULT: &[IVec2] = &[IVec2::ZERO, IVec2::new(1, 0), IVec2::new(-1, 0)];
        const KICKS_I: &[IVec2] = &[
            IVec2::ZERO,
            IVec2::new(1, 0),
            IVec2::new(-1, 0),
            IVec2::new(2, 0),
            IVec2::new(-2, 0),
        ];
        let kicks: &[IVec2] = if piece_type == PieceType::I { KICKS_I } else { KICKS_DEFAULT };
        for &kick_offset in kicks {
            let test_grid_pos = active_piece.grid_pos + kick_offset;
            if is_position_valid(&new_coords, test_grid_pos, &playfield) {
                active_piece.grid_pos = test_grid_pos;
                active_piece.shape_coords = new_coords;
                active_piece.rotation_state = next_rotation_state;
                for (child_entity, &(local_x, local_y)) in
                    existing_children.0.iter().zip(new_coords.iter())
                {
                    if let Ok(mut child_transform) = transform_query.get_mut(*child_entity) {
                        child_transform.translation.x = local_x as f32 * CELL_SIZE;
                        child_transform.translation.y = local_y as f32 * CELL_SIZE;
                    }
                }
                spawn_rotation_sparkles(
                    &mut commands,
                    &mut effect_pool.available,
                    grid_to_world(active_piece.grid_pos.x, active_piece.grid_pos.y),
                );
                if lock_delay.is_active {
                    lock_delay.cancel();
                }
                return;
            }
        }
    }
}

fn spawn_rotation_sparkles(commands: &mut Commands, pool: &mut Vec<Entity>, center: Vec2) {
    let mut rng = rand::rng();
    for _ in 0..4 {
        let angle = rng.random_range(0.0..std::f32::consts::TAU);
        let speed = rng.random_range(80.0..120.0);
        spawn_pooled(
            commands,
            pool,
            (
                cell_sprite(Color::srgba(1.0, 1.0, 0.5, 0.8), 0.15),
                Transform::from_xyz(center.x, center.y, 1.5),
                TemporaryEffect {
                    timer: Timer::new(
                        Duration::from_secs_f32(rng.random_range(0.15..0.3)),
                        TimerMode::Once,
                    ),
                    initial_velocity: Some(Vec2::new(angle.cos() * speed, angle.sin() * speed)),
                    fade_out: true,
                    shrink: true,
                    ..default()
                },
            ),
        );
    }
}

// ---------------------------------------------------------------------
// Gravity tick + hard drop
// ---------------------------------------------------------------------

pub fn reset_gravity_on_soft_drop_change(
    mut soft_drop_reader: MessageReader<SoftDropEvent>,
    mut gravity_timer: ResMut<GravityTimer>,
    mut current_gravity_params: ResMut<CurrentGravityParameters>,
    game_speed_settings: Res<GameSpeedSettings>,
) {
    for event in soft_drop_reader.read() {
        let new_params = if event.is_starting {
            &game_speed_settings.soft_drop_gravity
        } else {
            &game_speed_settings.base_gravity
        };
        current_gravity_params.interval_seconds = new_params.interval_seconds;
        current_gravity_params.steps_per_tick = new_params.steps_per_tick;
        gravity_timer.0.set_duration(Duration::from_secs_f32(
            current_gravity_params.interval_seconds,
        ));
        gravity_timer.0.reset();
        if current_gravity_params.interval_seconds == 0.0 {
            gravity_timer.0.tick(Duration::ZERO);
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn apply_gravity_system(
    time: Res<Time>,
    mut commands: Commands,
    mut effect_pool: ResMut<TemporaryEffectPool>,
    mut gravity_timer: ResMut<GravityTimer>,
    current_gravity_params: Res<CurrentGravityParameters>,
    mut piece_query: Query<&mut ActivePiece>,
    mut ev_piece_moved: MessageWriter<PieceMovedDownEvent>,
    mut ev_collision: MessageWriter<PieceCollisionEvent>,
    mut ev_spawn_trail: MessageWriter<SpawnTrailEvent>,
    mut ev_hard_drop: MessageReader<HardDropEvent>,
    mut ev_lock_piece: MessageWriter<LockPieceEvent>,
    mut lock_delay: ResMut<LockDelayTimer>,
    playfield: Res<Playfield>,
) {
    if ev_hard_drop.read().next().is_some() {
        if let Ok(mut active_piece) = piece_query.single_mut() {
            // Walk the piece down one cell at a time, emitting a trail event
            // at every intermediate position, until it hits the stack.
            let original_y = active_piece.grid_pos.y;
            let mut final_y = original_y;
            while is_position_valid(
                &active_piece.shape_coords,
                IVec2::new(active_piece.grid_pos.x, final_y - 1),
                &playfield,
            ) {
                final_y -= 1;
                ev_spawn_trail.write(SpawnTrailEvent {
                    grid_pos: IVec2::new(active_piece.grid_pos.x, final_y),
                    shape_coords: active_piece.shape_coords,
                });
            }
            if final_y < original_y {
                active_piece.grid_pos.y = final_y;
                ev_piece_moved.write(PieceMovedDownEvent);
            }
            // Always signal collision and lock immediately after a hard drop.
            ev_collision.write(PieceCollisionEvent);
            ev_lock_piece.write(LockPieceEvent);
            spawn_hard_drop_dust(
                &mut commands,
                &mut effect_pool.available,
                &active_piece,
                final_y,
            );
            gravity_timer.0.reset();
            lock_delay.cancel();
        }
    } else {
        gravity_timer.0.tick(time.delta());
        if gravity_timer.0.just_finished()
            && let Ok(mut active_piece) = piece_query.single_mut()
        {
            let mut actual_cells_moved_this_tick = 0;
            let original_grid_pos_for_trail = active_piece.grid_pos;
            for _step in 0..current_gravity_params.steps_per_tick {
                let next_potential_grid_pos = active_piece.grid_pos - IVec2::Y;
                if is_position_valid(
                    &active_piece.shape_coords,
                    next_potential_grid_pos,
                    &playfield,
                ) {
                    active_piece.grid_pos = next_potential_grid_pos;
                    actual_cells_moved_this_tick += 1;
                } else {
                    ev_collision.write(PieceCollisionEvent);
                    break;
                }
            }
            if actual_cells_moved_this_tick > 0 {
                ev_piece_moved.write(PieceMovedDownEvent);
                for i in 0..actual_cells_moved_this_tick {
                    ev_spawn_trail.write(SpawnTrailEvent {
                        grid_pos: original_grid_pos_for_trail - IVec2::Y * (i + 1),
                        shape_coords: active_piece.shape_coords,
                    });
                }
            }
        }
    }
}

fn spawn_hard_drop_dust(
    commands: &mut Commands,
    pool: &mut Vec<Entity>,
    active_piece: &ActivePiece,
    final_y: i32,
) {
    let mut rng = rand::rng();
    let lowest_local_y = active_piece
        .shape_coords
        .iter()
        .map(|&(_, ly)| ly)
        .min()
        .unwrap_or(0);
    for _ in 0..5 {
        let cell = active_piece.shape_coords[rng.random_range(0..active_piece.shape_coords.len())];
        let world_pos = grid_to_world(active_piece.grid_pos.x + cell.0, final_y + lowest_local_y);
        let velocity = Vec2::new(
            rng.random_range(-50.0..50.0),
            rng.random_range(30.0..80.0),
        );
        spawn_pooled(
            commands,
            pool,
            (
                cell_sprite(Color::srgba(0.8, 0.8, 0.8, 0.7), 0.2),
                Transform::from_xyz(world_pos.x, world_pos.y, 1.5),
                TemporaryEffect {
                    timer: Timer::from_seconds(rng.random_range(0.2..0.4), TimerMode::Once),
                    initial_velocity: Some(velocity),
                    fade_out: true,
                    shrink: true,
                    ..default()
                },
            ),
        );
    }
}
