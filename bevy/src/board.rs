use crate::effects::spawn_pooled;
use bevy::prelude::*;
use tetris_core::board as core;

/// Bevy `Resource` newtype around the engine-agnostic playfield.
#[derive(Resource, Debug, Clone, Default, Deref, DerefMut)]
pub struct Playfield(pub core::Playfield);

#[derive(Component)]
pub struct LandedBlock {
    pub x: i32,
    pub y: i32,
}

#[derive(Resource, Default)]
pub struct LandedBlockPool {
    pub available: Vec<Entity>,
}

pub fn spawn_block_from_pool<B: Bundle>(
    commands: &mut Commands,
    pool: &mut LandedBlockPool,
    bundle: B,
) -> Entity {
    spawn_pooled(commands, &mut pool.available, bundle)
}

pub fn recycle_block_entity(
    commands: &mut Commands,
    pool: &mut LandedBlockPool,
    entity: Entity,
) {
    commands
        .entity(entity)
        .remove::<(LandedBlock, Sprite, Transform, Visibility)>();
    pool.available.push(entity);
}
