use bevy::state::prelude::State;
use bevy_tetris::{build_app, state::AppState};

#[test]
#[ignore]
fn build_headless_app() {
    let mut app = build_app(true);
    app.update();
    let state = app.world().resource::<State<AppState>>();
    assert_eq!(state.get(), &AppState::MainMenu);
}
