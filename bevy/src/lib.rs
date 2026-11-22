pub mod board;
pub mod effects;
pub mod events;
pub mod game;
pub mod game_config;
pub mod game_over;
pub mod input;
pub mod menu;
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
use effects::EffectsPlugin;
use game::GamePlugin;
use game_config::KeyBindings;
use game_over::GameOverPlugin;
use input::InputPlugin;
use menu::MenuPlugin;
use net::NetPlugin;
use options_menu::OptionsMenuPlugin;
use pause::PausePlugin;
use piece::PiecePlugin;
use save::SaveFile;
use score::{RunStats, RunSummary, finish_run};
use state::AppState;
use ui::TetrisUiPlugin;
use versus_lobby::VersusLobbyPlugin;
use versus_ui::VersusUiPlugin;

pub fn build_app() -> App {
    let mut app = App::new();
    let window_plugin = WindowPlugin {
        primary_window: Some(Window {
            title: "Bevy Tetris".to_string(),
            resolution: (game_config::WINDOW_WIDTH, game_config::WINDOW_HEIGHT).into(),
            ..default()
        }),
        ..default()
    };
    app.add_plugins(DefaultPlugins.set(window_plugin)).init_state::<AppState>();

    // Loaded before the first `OnEnter(MainMenu)`, which shows the records.
    let save_file = SaveFile::default_location();
    let saved = save_file.load();
    app.insert_resource(saved.key_bindings)
        .insert_resource(saved.records)
        .init_resource::<RunStats>()
        .init_resource::<RunSummary>()
        .insert_resource(save_file);

    app.add_systems(Startup, (setup::setup_scene, setup::check_single_camera).chain());

    app.add_systems(
        OnEnter(AppState::Playing),
        (setup::despawn_all::<setup::InputHintText>, score::show_score_level_ui),
    )
    .add_systems(OnEnter(AppState::MainMenu), score::hide_score_level_ui)
    .add_systems(OnEnter(AppState::GameOver), (setup::teardown_run, score::hide_score_level_ui));
    for from in [AppState::GameOver, AppState::MainMenu, AppState::VersusLobby] {
        app.add_systems(
            OnTransition { exited: from, entered: AppState::Playing },
            setup::start_run,
        );
    }
    for from in [AppState::Playing, AppState::Paused] {
        app.add_systems(
            OnTransition { exited: from, entered: AppState::MainMenu },
            (setup::teardown_run, finish_run),
        );
    }

    app.add_systems(Update, persist_keybindings).add_systems(
        Update,
        (
            score::track_run_stats.after(game::GameSystemSets::Step),
            score::update_score_display.run_if(resource_changed::<score::Score>),
            score::update_level_display.run_if(resource_changed::<score::Level>),
        )
            .run_if(in_state(AppState::Playing)),
    );

    app.add_plugins((
        InputPlugin,
        GamePlugin,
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
