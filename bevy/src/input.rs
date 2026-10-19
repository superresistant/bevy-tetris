//! Screen and state keys. Gameplay keys are sampled into engine input
//! frames by `game::step_engine` (DAS lives in the engine).

use crate::events::{ForfeitEvent, RematchPressedEvent};
use crate::game_config::KeyBindings;
use crate::state::{AppState, GameMode};
use bevy::prelude::*;
use bevy::state::prelude::{NextState, State};

pub struct InputPlugin;

impl Plugin for InputPlugin {
    fn build(&self, app: &mut App) {
        // Runs in every state: it owns the state-transition keys.
        app.add_systems(Update, handle_keyboard_input);
    }
}

pub fn handle_keyboard_input(
    keyboard_input: Res<ButtonInput<KeyCode>>,
    key_bindings: Res<KeyBindings>,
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
