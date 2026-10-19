use bevy::prelude::*;

// Bevy 0.18: buffered events are `Message`s; `Event` is reserved for
// observer events. Reader/Writer types follow the same rename.

#[derive(Message, Debug, Clone, Copy)] pub struct PieceMovedDownEvent;
#[derive(Message, Debug, Clone, Copy)] pub struct PieceCollisionEvent;
#[derive(Message, Debug, Clone, Copy)] pub struct LockPieceEvent;
#[derive(Message, Debug, Clone, Copy)] pub struct RotateEvent;
#[derive(Message, Debug, Clone, Copy)] pub struct HardDropEvent;
#[derive(Message, Debug, Clone, Copy)] pub struct HoldPieceEvent;

#[derive(Message, Debug, Clone, Copy)]
pub struct SoftDropEvent { pub is_starting: bool }

#[derive(Message, Debug, Clone, Copy)]
pub struct SpawnTrailEvent {
    pub grid_pos: IVec2,
    pub shape_coords: [(i32, i32); 4],
}

/// Horizontal shift by one cell. `direction` is -1 (left) or +1 (right).
#[derive(Message, Debug, Clone, Copy)]
pub struct MoveEvent { pub direction: i32 }

#[derive(Message, Debug, Clone, Copy)]
pub struct SonicDropEvent { pub direction: i32 }

/// Versus: local player gives up (Escape during an online match).
#[derive(Message, Debug, Clone, Copy)] pub struct ForfeitEvent;

/// Versus: local player pressed the rematch key on the game-over screen.
#[derive(Message, Debug, Clone, Copy)] pub struct RematchPressedEvent;

/// Versus: garbage owed to the opponent, computed at piece lock after the
/// offset rule (own clears cancel pending incoming garbage first).
#[derive(Message, Debug, Clone, Copy)] pub struct OutgoingGarbageEvent { pub lines: u8 }
