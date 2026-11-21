use bevy::prelude::*;
use tetris_core::engine::GameEvent;

// Since Bevy 0.18: buffered events are `Message`s; `Event` is reserved for
// observer events. Reader/Writer types follow the same rename.

/// Everything the rules engine reported during a tick, in order.
#[derive(Message, Debug, Clone)]
pub struct EngineEvent(pub GameEvent);

/// Versus: local player gives up (Escape during an online match).
#[derive(Message, Debug, Clone, Copy)]
pub struct ForfeitEvent;

/// Versus: local player pressed the rematch key on the game-over screen.
#[derive(Message, Debug, Clone, Copy)]
pub struct RematchPressedEvent;

/// Versus: garbage owed to the opponent, computed by the engine at lock
/// time after the offset rule (own clears cancel pending garbage first).
#[derive(Message, Debug, Clone, Copy)]
pub struct OutgoingGarbageEvent {
    pub lines: u8,
}
