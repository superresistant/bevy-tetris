//! Active/ghost piece entities, held-piece mirror, engine-driven visual
//! effects, and landed-block rendering. Game rules live in
//! `tetris_core::engine`; this module only draws them.

use bevy::prelude::*;
use bevy::sprite::Anchor;
use bevy::state::prelude::in_state;
use bevy::text::{Justify, TextColor, TextFont, TextLayout};
use rand::{Rng, rng};
use std::collections::HashMap;
use tetris_core::engine::{ClearInfo, GameEvent, Spin};

use crate::board::{
    LandedBlock, LandedBlockPool, Playfield, recycle_block_entity, spawn_block_from_pool,
};
use crate::effects::{TemporaryEffect, TemporaryEffectPool, spawn_pooled};
use crate::events::EngineEvent;
use crate::game::{Engine, GameSystemSets};
use crate::game_config::{
    self, CELL_SIZE, GHOST_PIECE_COLOR, GRID_WIDTH_CELLS, PieceType, VISIBLE_GRID_HEIGHT_CELLS,
    cell_sprite, grid_to_world, to_bevy_color,
};
use crate::state::AppState;

#[derive(Component, Debug, Clone, Copy)]
pub struct PieceCell;

#[derive(Component, Debug)]
pub struct PieceChildren(pub [Entity; 4]);

/// Render/net mirror of the engine's active piece. `grid_pos` is the SRS
/// rotation-box origin; mutated only on real changes so `Changed` is exact.
#[derive(Component, Debug, PartialEq)]
pub struct ActivePiece {
    pub grid_pos: IVec2,
    pub shape_coords: [(i32, i32); 4],
    pub rotation_state: u8,
    pub piece_type: PieceType,
}

#[derive(Component, Debug, PartialEq)]
pub struct GhostPiece {
    pub grid_pos: IVec2,
    pub shape_coords: [(i32, i32); 4],
}

/// Lifetime of the per-cell motion trail spawned behind a falling piece.
pub const TRAIL_CELL_LIFETIME: f32 = 0.05;

#[derive(Resource, Debug, Clone, Default, PartialEq)]
pub struct HeldPiece {
    pub piece_type: Option<PieceType>,
}

#[derive(SystemSet, Debug, Hash, PartialEq, Eq, Clone)]
pub enum PieceSystemSets {
    Render,
    VisualEffects,
}

pub struct PiecePlugin;

impl Plugin for PiecePlugin {
    fn build(&self, app: &mut App) {
        use PieceSystemSets::*;
        app.init_resource::<LandedBlockPool>()
            .configure_sets(
                Update,
                (Render.after(GameSystemSets::Sync), VisualEffects.after(Render))
                    .run_if(in_state(AppState::Playing)),
            )
            .add_systems(
                Update,
                (
                    (
                        sync_piece_entities,
                        render_playfield_system.run_if(resource_changed::<Playfield>),
                    )
                        .in_set(Render),
                    engine_event_effects.in_set(VisualEffects),
                ),
            );
    }
}

fn attach_piece_cells(commands: &mut Commands, parent: Entity, color: Color) {
    let children: [Entity; 4] = std::array::from_fn(|_| {
        commands.spawn((cell_sprite(color, 1.0), Transform::default())).id()
    });
    for &c in &children {
        commands.entity(parent).add_child(c);
    }
    commands.entity(parent).insert(PieceChildren(children));
}

/// Spawns the persistent active and ghost piece entities for a new game;
/// `sync_piece_entities` positions and recolours them every frame.
pub fn spawn_piece_entities(commands: &mut Commands) {
    let placeholder = PieceType::O;
    let active = commands
        .spawn((
            ActivePiece {
                grid_pos: IVec2::ZERO,
                shape_coords: [(0, 0); 4],
                rotation_state: 0,
                piece_type: placeholder,
            },
            PieceCell,
            Transform::from_xyz(0.0, 0.0, 1.0),
            Visibility::Hidden,
        ))
        .id();
    attach_piece_cells(commands, active, to_bevy_color(placeholder.color()));
    let ghost = commands
        .spawn((
            GhostPiece { grid_pos: IVec2::ZERO, shape_coords: [(0, 0); 4] },
            Transform::from_xyz(0.0, 0.0, 0.9),
            Visibility::Hidden,
        ))
        .id();
    attach_piece_cells(commands, ghost, to_bevy_color(GHOST_PIECE_COLOR));
}

type CellQuery<'w, 's> = Query<
    'w,
    's,
    (&'static mut Transform, &'static mut Sprite),
    (Without<ActivePiece>, Without<GhostPiece>),
>;

fn place_cells(
    children: &PieceChildren,
    shape: &[(i32, i32); 4],
    color: Option<Color>,
    cells: &mut CellQuery,
) {
    for (child, &(x, y)) in children.0.iter().zip(shape) {
        if let Ok((mut t, mut sprite)) = cells.get_mut(*child) {
            t.translation.x = x as f32 * CELL_SIZE;
            t.translation.y = y as f32 * CELL_SIZE;
            if let Some(color) = color {
                sprite.color = color;
            }
        }
    }
}

#[allow(clippy::type_complexity)]
pub fn sync_piece_entities(
    engine: Res<Engine>,
    mut active_q: Query<(&mut ActivePiece, &mut Transform, &mut Visibility, &PieceChildren)>,
    mut ghost_q: Query<
        (&mut GhostPiece, &mut Transform, &mut Visibility, &PieceChildren),
        Without<ActivePiece>,
    >,
    mut cells: CellQuery,
) {
    let Ok((mut active, mut a_t, mut a_vis, a_children)) = active_q.single_mut() else { return };
    let Ok((mut ghost, mut g_t, mut g_vis, g_children)) = ghost_q.single_mut() else { return };
    let (Some(a), Some(ghost_y)) = (engine.active(), engine.ghost_y()) else {
        a_vis.set_if_neq(Visibility::Hidden);
        g_vis.set_if_neq(Visibility::Hidden);
        return;
    };
    let shape = game_config::get_piece_shape_coords(a.kind, a.rot);
    let kind_changed = active.piece_type != a.kind;
    let new_active = ActivePiece {
        grid_pos: IVec2::new(a.x, a.y),
        shape_coords: shape,
        rotation_state: a.rot,
        piece_type: a.kind,
    };
    if *active != new_active || *a_vis == Visibility::Hidden {
        place_cells(
            a_children,
            &shape,
            kind_changed.then(|| to_bevy_color(a.kind.color())),
            &mut cells,
        );
        let w = grid_to_world(a.x, a.y);
        a_t.translation = Vec3::new(w.x, w.y, a_t.translation.z);
        active.set_if_neq(new_active);
        *a_vis = Visibility::Visible;
    }
    let new_ghost = GhostPiece { grid_pos: IVec2::new(a.x, ghost_y), shape_coords: shape };
    if *ghost != new_ghost || *g_vis == Visibility::Hidden {
        place_cells(g_children, &shape, None, &mut cells);
        let w = grid_to_world(a.x, ghost_y);
        g_t.translation = Vec3::new(w.x, w.y, g_t.translation.z);
        ghost.set_if_neq(new_ghost);
        *g_vis = Visibility::Visible;
    }
}

pub fn engine_event_effects(
    mut commands: Commands,
    mut effect_pool: ResMut<TemporaryEffectPool>,
    mut events: MessageReader<EngineEvent>,
    engine: Res<Engine>,
    asset_server: Res<AssetServer>,
) {
    let pool = &mut effect_pool.available;
    let mut hard_drop: Option<u32> = None;
    for EngineEvent(event) in events.read() {
        match event {
            GameEvent::Fell { cells, .. } => {
                if let Some(a) = engine.active() {
                    for i in 1..=*cells as i32 {
                        let trail = a.cells().map(|(x, y)| (x, y + i));
                        spawn_trail(&mut commands, pool, &trail);
                    }
                }
            }
            GameEvent::HardDropped { cells, .. } => hard_drop = Some(*cells),
            GameEvent::Rotated => {
                if let Some(a) = engine.active() {
                    spawn_rotation_sparkles(&mut commands, pool, grid_to_world(a.x + 1, a.y + 1));
                }
            }
            GameEvent::Locked { cells, .. } => {
                if let Some(dist) = hard_drop.take() {
                    for i in 1..=dist as i32 {
                        let trail = cells.map(|(x, y)| (x, y + i));
                        spawn_trail(&mut commands, pool, &trail);
                    }
                    spawn_hard_drop_dust(&mut commands, pool, cells);
                }
                spawn_lock_flash(&mut commands, pool, cells);
            }
            GameEvent::Cleared(info) => {
                spawn_line_clear_effects(&mut commands, pool, &asset_server, info);
            }
            _ => {}
        }
    }
}

fn spawn_trail(commands: &mut Commands, pool: &mut Vec<Entity>, cells: &[(i32, i32); 4]) {
    const TRAIL_COLOR: Color = Color::srgba(0.8, 0.8, 1.0, 0.35);
    for &(x, y) in cells {
        if y >= VISIBLE_GRID_HEIGHT_CELLS {
            continue;
        }
        let w = grid_to_world(x, y);
        spawn_pooled(
            commands,
            pool,
            (
                cell_sprite(TRAIL_COLOR, 1.0),
                Transform::from_xyz(w.x, w.y, 0.5),
                TemporaryEffect {
                    timer: Timer::from_seconds(TRAIL_CELL_LIFETIME, TimerMode::Once),
                    fade_out: true,
                    ..default()
                },
            ),
        );
    }
}

fn spawn_lock_flash(commands: &mut Commands, pool: &mut Vec<Entity>, cells: &[(i32, i32); 4]) {
    for &(x, y) in cells {
        let w = grid_to_world(x, y);
        spawn_pooled(
            commands,
            pool,
            (
                cell_sprite(Color::srgba(1.0, 1.0, 1.0, 0.7), 1.0),
                Transform::from_xyz(w.x, w.y, 1.5),
                TemporaryEffect {
                    timer: Timer::from_seconds(0.15, TimerMode::Once),
                    fade_out: true,
                    ..default()
                },
            ),
        );
    }
}

fn spawn_rotation_sparkles(commands: &mut Commands, pool: &mut Vec<Entity>, center: Vec2) {
    let mut rng = rng();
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
                    timer: Timer::from_seconds(rng.random_range(0.15..0.3), TimerMode::Once),
                    initial_velocity: Some(Vec2::new(angle.cos() * speed, angle.sin() * speed)),
                    fade_out: true,
                    shrink: true,
                    ..default()
                },
            ),
        );
    }
}

fn spawn_hard_drop_dust(commands: &mut Commands, pool: &mut Vec<Entity>, cells: &[(i32, i32); 4]) {
    let mut rng = rng();
    let bottom = cells.iter().map(|c| c.1).min().unwrap_or(0);
    for _ in 0..5 {
        let x = cells[rng.random_range(0..cells.len())].0;
        let w = grid_to_world(x, bottom);
        let velocity = Vec2::new(rng.random_range(-50.0..50.0), rng.random_range(30.0..80.0));
        spawn_pooled(
            commands,
            pool,
            (
                cell_sprite(Color::srgba(0.8, 0.8, 0.8, 0.7), 0.2),
                Transform::from_xyz(w.x, w.y, 1.5),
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

/// Popup text for a clear, e.g. "B2B T-SPIN DOUBLE".
pub fn clear_label(info: &ClearInfo) -> String {
    let lines = ["", "SINGLE", "DOUBLE", "TRIPLE", "TETRIS"][info.lines.min(4) as usize];
    let mut label = match info.spin {
        Spin::None => lines.to_string(),
        Spin::Mini => format!("T-SPIN MINI {lines}"),
        Spin::Full => format!("T-SPIN {lines}"),
    }
    .trim()
    .to_string();
    if info.b2b {
        label = format!("B2B x{} {label}", info.streak - 1);
    }
    if info.perfect {
        label.push_str("\nPERFECT CLEAR");
    }
    label
}

fn spawn_line_clear_effects(
    commands: &mut Commands,
    effect_pool: &mut Vec<Entity>,
    asset_server: &AssetServer,
    info: &ClearInfo,
) {
    let lines_cleared_count = info.lines;
    const PARTICLES_SPAWN_STEP: usize = 2;
    let is_tetris = lines_cleared_count >= 4 || info.perfect;
    let mut rng_instance = rng();

    for &y_idx in &info.rows {
        for x_grid in (0..GRID_WIDTH_CELLS).step_by(PARTICLES_SPAWN_STEP) {
            let world_pos = grid_to_world(x_grid, y_idx);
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

    let label = format!("{}!", clear_label(info));
    let popup_y_grid = VISIBLE_GRID_HEIGHT_CELLS as f32 / 2.0 + 1.0;
    let pos = grid_to_world(GRID_WIDTH_CELLS / 2, popup_y_grid as i32);
    spawn_pooled(
        commands,
        effect_pool,
        (
            Text2d::new(label),
            TextFont {
                font: asset_server.load("fonts/FiraSans-Bold.ttf").into(),
                font_size: FontSize::Px(CELL_SIZE * 0.8),
                ..default()
            },
            TextColor(Color::WHITE),
            TextLayout::justify(Justify::Center),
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

    for (entity, _color) in existing_blocks.values() {
        recycle_block_entity(&mut commands, &mut block_pool, *entity);
    }
}
