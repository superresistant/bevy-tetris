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
