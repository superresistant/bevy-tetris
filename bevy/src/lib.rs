pub mod board;
pub mod effects;
pub mod events;
pub mod game_config;
pub mod game_over;
pub mod input;
pub mod menu;
pub mod movement;
pub mod net;
pub mod options_menu;
pub mod pause;
pub mod piece;
pub mod save;
pub mod score;
pub mod setup;
pub mod state;
pub mod ui;
pub mod ui_styles;
pub mod versus_lobby;
pub mod versus_ui;

use bevy::prelude::*;
use bevy::state::app::AppExtStates;
use bevy::state::prelude::{OnEnter, OnTransition, in_state};
use board::Playfield;
use effects::EffectsPlugin;
use events::SoftDropEvent;
use game_config::GameSpeedSettings;
use game_config::KeyBindings;
use save::SaveFile;
use game_over::GameOverPlugin;
use input::{DasState, InputPlugin};
use menu::MenuPlugin;
use movement::MovementPlugin;
use net::NetPlugin;
use options_menu::OptionsMenuPlugin;
use pause::PausePlugin;
use piece::{CanHold, HeldPiece, PieceQueue, PiecePlugin};
use score::{
    AchievementStats, HighScore, Level, LinesCleared, LinesClearedEvent, Score,
    update_achievement_records, update_high_score,
};
use state::AppState;
use ui::TetrisUiPlugin;
use versus_lobby::VersusLobbyPlugin;
use versus_ui::VersusUiPlugin;

/// Builds the Bevy `App` instance. When `headless` is true, no window is created.
pub fn build_app(headless: bool) -> App {
    let mut app = App::new();
    let window_plugin = WindowPlugin {
        primary_window: if headless {
            None
        } else {
            Some(Window {
                title: "Bevy Tetris".to_string(),
                // Bevy 0.17+: WindowResolution::new takes u32.
                resolution: (game_config::WINDOW_WIDTH as u32, game_config::WINDOW_HEIGHT as u32)
                    .into(),
                ..default()
            })
        },
        ..default()
    };

    // Bevy 0.18: `StatesPlugin` is part of `DefaultPlugins`; adding it
    // explicitly panics with "plugin was already added in application".
    app.add_plugins(DefaultPlugins.set(window_plugin))
        .init_state::<AppState>()
        .insert_resource(GameSpeedSettings::default())
        .insert_resource(DasState::new(game_config::DAS_INITIAL_DELAY))
        .init_resource::<HeldPiece>()
        .init_resource::<CanHold>()
        .init_resource::<Playfield>()
        .init_resource::<PieceQueue>()
        .init_resource::<Score>()
        .init_resource::<Level>()
        .init_resource::<LinesCleared>();

    // Persisted data is loaded synchronously so even the initial
    // `OnEnter(MainMenu)` sees the real bindings and high score.
    let save_file = SaveFile::default_location();
    let saved = save_file.load();
    app.insert_resource(saved.key_bindings)
        .insert_resource(HighScore(saved.high_score))
        .insert_resource(AchievementStats {
            highest_level: saved.highest_level,
            most_tetrises: saved.most_tetrises,
            fastest_line_clear: saved.fastest_line_clear,
            ..Default::default()
        })
        .insert_resource(save_file);

    app.add_message::<SoftDropEvent>()
        .add_message::<LinesClearedEvent>()
        .add_message::<events::PieceMovedDownEvent>()
        .add_message::<events::PieceCollisionEvent>()
        .add_message::<events::LockPieceEvent>()
        .add_message::<events::SpawnTrailEvent>()
        .add_message::<events::MoveEvent>()
        .add_message::<events::RotateEvent>()
        .add_message::<events::HardDropEvent>()
        .add_message::<events::HoldPieceEvent>()
        .add_message::<events::SonicDropEvent>();

    app.add_systems(
        Startup,
        (
            setup::setup_game,
            setup::check_single_camera,
        )
            .chain(),
    );

    app.add_systems(
        OnEnter(AppState::Playing),
        (
            setup::despawn_all::<setup::InputHintText>,
            score::show_score_level_ui,
        ),
    )
        .add_systems(OnEnter(AppState::MainMenu), score::hide_score_level_ui)
        .add_systems(
            OnEnter(AppState::GameOver),
            (setup::teardown_game, score::hide_score_level_ui),
        )
        .add_systems(
            OnTransition { exited: AppState::GameOver, entered: AppState::Playing },
            setup::game_reset_and_setup,
        )
        .add_systems(
            OnTransition { exited: AppState::MainMenu, entered: AppState::Playing },
            setup::game_reset_and_setup,
        )
        .add_systems(
            OnTransition { exited: AppState::VersusLobby, entered: AppState::Playing },
            setup::game_reset_and_setup,
        )
        .add_systems(
            OnTransition { exited: AppState::Playing, entered: AppState::MainMenu },
            (setup::teardown_game, update_high_score, update_achievement_records),
        )
        .add_systems(
            OnTransition { exited: AppState::Paused, entered: AppState::MainMenu },
            (setup::teardown_game, update_high_score, update_achievement_records),
        );

    app.add_systems(Update, persist_keybindings)
        .add_systems(
            Update,
            input::handle_game_over_input.run_if(in_state(AppState::GameOver)),
        )
        .add_systems(
            Update,
            (
                score::update_score,
                score::update_level,
                score::update_score_display,
                score::update_level_display,
            )
                .run_if(in_state(AppState::Playing)),
        );

    app.add_plugins((
        InputPlugin,
        MovementPlugin,
        PiecePlugin,
        EffectsPlugin,
        MenuPlugin,
        OptionsMenuPlugin,
        TetrisUiPlugin,
        PausePlugin,
        GameOverPlugin,
        NetPlugin,
        VersusLobbyPlugin,
        VersusUiPlugin,
    ));

    app
}

fn persist_keybindings(save: Res<SaveFile>, bindings: Res<KeyBindings>) {
    if bindings.is_changed() && !bindings.is_added() {
        let bindings = bindings.clone();
        save.update(|data| data.key_bindings = bindings);
    }
}
