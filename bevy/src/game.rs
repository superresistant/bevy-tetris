//! Bevy bridge to the `tetris_core` rules engine: samples keys into
//! `InputFrame`s, steps the engine at a fixed 60 Hz, republishes its
//! events as `EngineEvent` messages, and keeps the ECS mirrors
//! (`Playfield`, `Score`, `Level`, `LinesCleared`, `HeldPiece`) in sync.

use bevy::prelude::*;
use bevy::state::prelude::{NextState, OnEnter, in_state};
use tetris_core::engine::{Game, GameEvent, InputFrame, TICKS_PER_SECOND};

use crate::board::Playfield;
use crate::events::{EngineEvent, OutgoingGarbageEvent};
use crate::game_config::KeyBindings;
use crate::net::PendingGarbage;
use crate::piece::HeldPiece;
use crate::score::{Level, LinesCleared, Score};
use crate::state::AppState;

/// The authoritative local game.
#[derive(Resource, Deref, DerefMut)]
pub struct Engine(pub Game);

impl Default for Engine {
    fn default() -> Self {
        Self(Game::new(0))
    }
}

/// Fixed-step clock plus presses seen since the last tick, so a tap
/// shorter than one tick still reaches the engine.
#[derive(Resource, Default)]
pub struct TickClock {
    accumulator: f64,
    latched: u8,
}

/// Longest catch-up per frame; beyond that the game slows down instead of
/// spiralling.
const MAX_TICKS_PER_FRAME: u32 = 5;

#[derive(SystemSet, Debug, Hash, PartialEq, Eq, Clone)]
pub enum GameSystemSets {
    Step,
    Sync,
}

pub struct GamePlugin;

impl Plugin for GamePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Engine>()
            .init_resource::<TickClock>()
            .add_message::<EngineEvent>()
            .configure_sets(
                Update,
                (GameSystemSets::Step, GameSystemSets::Sync)
                    .chain()
                    .run_if(in_state(AppState::Playing)),
            )
            .add_systems(OnEnter(AppState::Playing), reset_clock)
            .add_systems(
                Update,
                (
                    step_engine.in_set(GameSystemSets::Step),
                    sync_mirrors.in_set(GameSystemSets::Sync),
                ),
            );
    }
}

fn reset_clock(mut clock: ResMut<TickClock>) {
    *clock = TickClock::default();
}

fn input_bits(
    keys: &ButtonInput<KeyCode>,
    b: &KeyBindings,
    active: impl Fn(&ButtonInput<KeyCode>, KeyCode) -> bool,
) -> u8 {
    [
        (b.move_left, InputFrame::LEFT),
        (b.move_right, InputFrame::RIGHT),
        (b.soft_drop, InputFrame::SOFT_DROP),
        (b.hard_drop, InputFrame::HARD_DROP),
        (b.rotate, InputFrame::ROTATE_CW),
        (b.rotate_ccw, InputFrame::ROTATE_CCW),
        (b.rotate_180, InputFrame::ROTATE_180),
        (b.hold, InputFrame::HOLD),
    ]
    .into_iter()
    .filter(|&(key, _)| active(keys, key))
    .fold(0, |mask, (_, bit)| mask | bit)
}

#[allow(clippy::too_many_arguments)]
pub fn step_engine(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    bindings: Res<KeyBindings>,
    mut engine: ResMut<Engine>,
    mut clock: ResMut<TickClock>,
    mut inbox: ResMut<PendingGarbage>,
    mut events_out: MessageWriter<EngineEvent>,
    mut garbage_out: MessageWriter<OutgoingGarbageEvent>,
    mut next_state: ResMut<NextState<AppState>>,
) {
    if inbox.0 > 0 {
        engine.queue_garbage(std::mem::take(&mut inbox.0));
    }
    clock.latched |= input_bits(&keys, &bindings, |k, key| k.just_pressed(key));
    let held = input_bits(&keys, &bindings, |k, key| k.pressed(key));

    let tick = 1.0 / TICKS_PER_SECOND as f64;
    clock.accumulator += time.delta_secs_f64();
    let mut ticks = 0;
    while clock.accumulator >= tick && ticks < MAX_TICKS_PER_FRAME {
        clock.accumulator -= tick;
        ticks += 1;
        let frame = InputFrame(held | std::mem::take(&mut clock.latched));
        for event in engine.step(frame) {
            match &event {
                GameEvent::Attack { lines } => {
                    garbage_out
                        .write(OutgoingGarbageEvent { lines: (*lines).min(u8::MAX as u32) as u8 });
                }
                GameEvent::GameOver { reason } => {
                    info!("Game over: {reason:?}");
                    next_state.set(AppState::GameOver);
                }
                _ => {}
            }
            events_out.write(EngineEvent(event));
        }
        if engine.is_game_over() {
            break;
        }
    }
    if ticks == MAX_TICKS_PER_FRAME {
        clock.accumulator = clock.accumulator.min(tick);
    }
}

/// Copies engine state into the ECS mirrors only when it differs, so
/// change detection (rendering, net snapshots) fires on real changes.
pub fn sync_mirrors(
    engine: Res<Engine>,
    mut playfield: ResMut<Playfield>,
    mut score: ResMut<Score>,
    mut level: ResMut<Level>,
    mut lines: ResMut<LinesCleared>,
    mut held: ResMut<HeldPiece>,
) {
    if playfield.cells != engine.board().cells {
        playfield.0 = engine.board().clone();
    }
    score.set_if_neq(Score {
        points: engine.score(),
        combo: engine.combo(),
        back_to_back: engine.back_to_back(),
    });
    level.set_if_neq(Level(engine.level()));
    lines.set_if_neq(LinesCleared(engine.lines()));
    held.set_if_neq(HeldPiece { piece_type: engine.hold_piece() });
}
