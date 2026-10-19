use bevy::prelude::Resource;
use bevy::state::prelude::States;

#[derive(States, Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AppState {
    #[default]
    MainMenu,
    Playing,
    Paused,
    GameOver,
    OptionsMenu,
    /// Online versus: host/join screen before a match starts.
    VersusLobby,
}

/// Whether the current/next match is local solo play or an online versus
/// match. Orthogonal to `AppState::Playing`, which both modes share.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GameMode {
    #[default]
    Solo,
    Versus,
}
