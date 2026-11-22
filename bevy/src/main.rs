#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use bevy::app::AppExit;
use bevy::prelude::App;

fn main() -> AppExit {
    let mut app: App = bevy_tetris::build_app();
    // `--host [port]` / `--join <addr>` jump straight into the versus lobby.
    app.insert_resource(bevy_tetris::net::parse_auto_connect(std::env::args().skip(1)));
    app.run()
}
