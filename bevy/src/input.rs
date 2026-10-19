//! Keyboard input + DAS (delayed auto-shift) handling.

use crate::events::{
    ForfeitEvent, HardDropEvent, HoldPieceEvent, MoveEvent, RematchPressedEvent, RotateEvent,
    SoftDropEvent, SonicDropEvent,
};
use crate::game_config::{DAS_INITIAL_DELAY, DAS_REPEAT_INTERVAL, KeyBindings};
use crate::state::{AppState, GameMode};
use bevy::prelude::*;
use bevy::state::prelude::{NextState, State};

/// DAS (delayed auto-shift) state. `direction` is `None` when no horizontal
/// key is held, otherwise `-1` (left) or `+1` (right).
#[derive(Resource, Debug, Default)]
pub struct DasState {
    pub timer: Timer,
    pub direction: Option<i32>,
    pub charging: bool,
}

impl DasState {
    pub fn new(initial_delay: f32) -> Self {
        Self {
            timer: Timer::from_seconds(initial_delay, TimerMode::Once),
            direction: None,
            charging: false,
        }
    }
}

pub struct InputPlugin;

impl Plugin for InputPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<DasState>()
            // `handle_keyboard_input` must run in every state because it
            // owns state-transition keys (pause/restart/etc); the gameplay
            // branch is gated internally by the `Playing` check.
            .add_systems(
                Update,
                handle_keyboard_input
                    .before(crate::movement::MovementSystemSets::ResetGravityParams),
            );
    }
}

#[allow(clippy::too_many_arguments)]
pub fn handle_keyboard_input(
    time: Res<Time>,
    keyboard_input: Res<ButtonInput<KeyCode>>,
    key_bindings: Res<KeyBindings>,
    mut das_state: ResMut<DasState>,
    mut ev_soft_drop: MessageWriter<SoftDropEvent>,
    mut ev_move: MessageWriter<MoveEvent>,
    mut ev_rotate: MessageWriter<RotateEvent>,
    mut ev_hard_drop: MessageWriter<HardDropEvent>,
    mut ev_hold_piece: MessageWriter<HoldPieceEvent>,
    mut ev_sonic_drop: MessageWriter<SonicDropEvent>,
    mut ev_forfeit: MessageWriter<ForfeitEvent>,
    state: Res<State<AppState>>,
    mut next_state: ResMut<NextState<AppState>>,
    mode: Res<GameMode>,
) {
    let current_state = state.get();
    let versus = *mode == GameMode::Versus;

    // No pausing an online match; the opponent's game keeps running.
    if keyboard_input.just_pressed(key_bindings.pause) && !versus {
        match current_state {
            AppState::Playing => next_state.set(AppState::Paused),
            AppState::Paused => next_state.set(AppState::Playing),
            _ => {}
        }
    }

    if keyboard_input.just_pressed(key_bindings.back_to_menu) {
        match current_state {
            // Versus: Escape mid-match is a forfeit, not a pause.
            AppState::Playing if versus => {
                ev_forfeit.write(ForfeitEvent);
            }
            AppState::Playing => next_state.set(AppState::Paused),
            AppState::Paused => next_state.set(AppState::Playing),
            AppState::GameOver | AppState::OptionsMenu => next_state.set(AppState::MainMenu),
            _ => {}
        }
    }

    if keyboard_input.just_pressed(key_bindings.options) && *current_state == AppState::MainMenu {
        next_state.set(AppState::OptionsMenu);
    }

    if keyboard_input.just_pressed(key_bindings.versus) && *current_state == AppState::MainMenu {
        next_state.set(AppState::VersusLobby);
    }

    // Enter starts a solo game; in versus the rematch handshake owns
    // restarts, so the key is inert on the versus game-over screen.
    if keyboard_input.just_pressed(key_bindings.start)
        && (*current_state == AppState::MainMenu
            || (*current_state == AppState::GameOver && !versus))
    {
        next_state.set(AppState::Playing);
    }

    if *current_state != AppState::Playing {
        return;
    }

    let dirs = [(-1i32, key_bindings.move_left), (1i32, key_bindings.move_right)];
    let key_for = |d: i32| if d < 0 { key_bindings.move_left } else { key_bindings.move_right };

    // Start a fresh DAS charge in the given direction.
    let start_das = |das: &mut DasState, dir: i32| {
        das.direction = Some(dir);
        das.timer = Timer::from_seconds(DAS_INITIAL_DELAY, TimerMode::Once);
        das.charging = true;
    };

    // Initial press: fire one shift and start charging DAS.
    for (dir, key) in dirs {
        if keyboard_input.just_pressed(key) {
            ev_move.write(MoveEvent { direction: dir });
            start_das(&mut das_state, dir);
            break;
        }
    }

    // On release of the charging direction, hand DAS over to the opposite
    // key if it is still held.
    for (dir, key) in dirs {
        if keyboard_input.just_released(key) && das_state.direction == Some(dir) {
            das_state.direction = None;
            das_state.charging = false;
            let other = -dir;
            if keyboard_input.pressed(key_for(other)) {
                ev_move.write(MoveEvent { direction: other });
                start_das(&mut das_state, other);
            }
        }
    }

    if let Some(current_dir) = das_state.direction
        && keyboard_input.pressed(key_for(current_dir))
    {
        das_state.timer.tick(time.delta());
        if das_state.timer.just_finished() {
            if das_state.charging {
                das_state.charging = false;
                if DAS_REPEAT_INTERVAL == 0.0 {
                    ev_sonic_drop.write(SonicDropEvent { direction: current_dir });
                    das_state.direction = None;
                } else {
                    ev_move.write(MoveEvent { direction: current_dir });
                    das_state.timer =
                        Timer::from_seconds(DAS_REPEAT_INTERVAL, TimerMode::Repeating);
                }
            } else {
                ev_move.write(MoveEvent { direction: current_dir });
            }
        }
    }

    if keyboard_input.just_pressed(key_bindings.soft_drop) {
        ev_soft_drop.write(SoftDropEvent { is_starting: true });
    }
    if keyboard_input.just_released(key_bindings.soft_drop) {
        ev_soft_drop.write(SoftDropEvent { is_starting: false });
    }
    if keyboard_input.just_pressed(key_bindings.rotate) {
        ev_rotate.write(RotateEvent);
    }
    if keyboard_input.just_pressed(key_bindings.hard_drop) {
        ev_hard_drop.write(HardDropEvent);
    }
    if keyboard_input.just_pressed(key_bindings.hold) {
        ev_hold_piece.write(HoldPieceEvent);
    }
}

pub fn handle_game_over_input(
    keyboard_input: Res<ButtonInput<KeyCode>>,
    key_bindings: Res<KeyBindings>,
    mut next_state: ResMut<NextState<AppState>>,
    mode: Res<GameMode>,
    mut ev_rematch: MessageWriter<RematchPressedEvent>,
) {
    if keyboard_input.just_pressed(key_bindings.restart) {
        match *mode {
            GameMode::Solo => next_state.set(AppState::Playing),
            // Versus restart goes through the rematch handshake in `net`.
            GameMode::Versus => {
                ev_rematch.write(RematchPressedEvent);
            }
        }
    }
}
