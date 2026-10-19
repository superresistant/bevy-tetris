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
pub mod score;
pub mod setup;
pub mod state;
pub mod ui;
pub mod ui_styles;
pub mod versus_lobby;
pub mod versus_ui;

use bevy::prelude::*;
use bevy_pkv::PkvStore;
use bevy::state::app::AppExtStates;
use bevy::state::prelude::{OnEnter, OnTransition, in_state};
use board::Playfield;
use effects::EffectsPlugin;
use events::SoftDropEvent;
use game_config::GameSpeedSettings;
use game_config::{KeyBindings, PkvResource, pkv_get, pkv_get_opt, pkv_keys, pkv_set};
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
        .init_resource::<HighScore>()
        // Placeholder until `setup_config` loads the persisted bindings:
        // the initial `OnEnter(MainMenu)` reads `KeyBindings` before
        // Startup commands have applied.
        .init_resource::<KeyBindings>()
        .init_resource::<Level>()
        .init_resource::<LinesCleared>()
        .init_resource::<AchievementStats>();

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
            setup_config,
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

/// Held for the whole process lifetime by the first ("primary") instance.
static INSTANCE_LOCK: std::sync::OnceLock<std::fs::File> = std::sync::OnceLock::new();

/// `bevy_pkv`'s redb backend allows a single open handle per database and
/// panics (`DatabaseAlreadyOpen`) otherwise -- and the release profile uses
/// `panic = "abort"`, so the panic cannot be caught. Instead, instances
/// race for an exclusive lock on a sentinel file next to the store and the
/// winner keeps it locked until exit. Atomic (no probe-then-open window)
/// and independent of redb's internal locking.
fn acquire_primary_instance_lock() -> bool {
    // Same dir bevy_pkv uses: ProjectDirs("", org, app).data_dir().
    let Some(dirs) = directories::ProjectDirs::from("", "bevy_tetris", "config") else {
        return true; // no home dir: nothing to share, behave as primary
    };
    let dir = dirs.data_dir();
    if std::fs::create_dir_all(dir).is_err() {
        return true;
    }
    let Ok(file) = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(dir.join("instance.lock"))
    else {
        return true;
    };
    match file.try_lock() {
        Ok(()) => {
            // Keep the lock until the process exits (flock releases on
            // process death, so crashes cannot leave a stale lock).
            let _ = INSTANCE_LOCK.set(file);
            true
        }
        Err(_) => false,
    }
}

fn setup_config(mut commands: Commands) {
    // A second instance on the same machine (e.g. local versus testing)
    // falls back to a throwaway per-process store: that instance simply
    // does not share persistence.
    let store = if acquire_primary_instance_lock() {
        PkvStore::new("bevy_tetris", "config")
    } else {
        let dir =
            std::env::temp_dir().join(format!("bevy_tetris_instance_{}", std::process::id()));
        warn!(
            "primary config store is in use (another instance running?); \
             using throwaway store in {}",
            dir.display()
        );
        PkvStore::new_in_dir(dir)
    };
    let mut pkv = PkvResource(store);
    let bindings: KeyBindings = pkv_get(&mut pkv, pkv_keys::KEY_BINDINGS);
    let high_score = HighScore(pkv_get(&mut pkv, pkv_keys::HIGH_SCORE));
    let achievements = AchievementStats {
        highest_level: pkv_get(&mut pkv, pkv_keys::HIGHEST_LEVEL),
        most_tetrises: pkv_get(&mut pkv, pkv_keys::MOST_TETRISES),
        fastest_line_clear: pkv_get_opt(&mut pkv, pkv_keys::FASTEST_LINE_CLEAR),
        ..Default::default()
    };
    commands.insert_resource(pkv);
    commands.insert_resource(bindings);
    commands.insert_resource(high_score);
    commands.insert_resource(achievements);
}

fn persist_keybindings(mut pkv: ResMut<PkvResource>, bindings: Res<KeyBindings>) {
    if bindings.is_changed() {
        pkv_set(&mut pkv, pkv_keys::KEY_BINDINGS, &*bindings);
    }
}
