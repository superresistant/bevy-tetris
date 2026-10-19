//! Versus lobby: host / join screen for the online 2-player mode.
//!
//! Reached from the main menu with V (or via `--host` / `--join` CLI args).
//! Hosting binds a TCP listener; joining connects to a typed address. Once
//! the sockets shake hands, `net::drain_network` starts the match and moves
//! both peers to `AppState::Playing`.

use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::prelude::*;
use bevy::state::prelude::{NextState, OnEnter, OnExit, in_state};

use crate::net::{
    AutoConnect, AutoConnectCmd, DEFAULT_PORT, LastHostPort, NetPhase, NetSession, transport,
};
use transport::TransportConfig;
use crate::setup::despawn_all;
use crate::state::AppState;
use crate::ui_styles::*;

#[derive(Component)]
pub struct VersusLobbyUI;

#[derive(Component)]
struct LobbyStatusText;

#[derive(Component)]
struct LobbyAddressText;

/// Whether keystrokes currently edit the join address.
#[derive(Resource, Debug, Default, PartialEq, Eq)]
enum LobbyFocus {
    #[default]
    Choosing,
    EditingAddress,
}

/// Join target, kept across lobby visits within one app run.
#[derive(Resource, Debug)]
pub struct JoinAddress(pub String);

impl Default for JoinAddress {
    fn default() -> Self {
        Self(format!("127.0.0.1:{DEFAULT_PORT}"))
    }
}

pub struct VersusLobbyPlugin;

impl Plugin for VersusLobbyPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<LobbyFocus>()
            .init_resource::<JoinAddress>()
            .add_systems(OnEnter(AppState::VersusLobby), setup_lobby)
            .add_systems(
                Update,
                (handle_lobby_input, edit_join_address, update_status_text, update_address_text)
                    .chain()
                    .run_if(in_state(AppState::VersusLobby)),
            )
            .add_systems(
                Update,
                apply_auto_connect.run_if(in_state(AppState::MainMenu)),
            )
            .add_systems(OnExit(AppState::VersusLobby), despawn_all::<VersusLobbyUI>);
    }
}

fn setup_lobby(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    mut focus: ResMut<LobbyFocus>,
) {
    *focus = LobbyFocus::Choosing;
    commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                row_gap: Val::Px(18.0),
                ..default()
            },
            VersusLobbyUI,
        ))
        .with_children(|parent| {
            let (font, color) = heading_style(&asset_server);
            parent.spawn((Text("Versus".into()), font, color));

            let (font, color) = body_style(&asset_server);
            parent.spawn((
                Text(format!("Press H to host on port {DEFAULT_PORT}")),
                font.clone(),
                color,
            ));
            parent.spawn((Text("Press J to edit the address, Enter to join".into()), font, color));

            let (font, color) = subtitle_style(&asset_server);
            parent.spawn((Text(String::new()), font, color, LobbyAddressText));

            let (font, color) = body_style(&asset_server);
            parent.spawn((Text(String::new()), font, color, LobbyStatusText));

            let (font, color) = caption_style(&asset_server);
            parent.spawn((Text("Esc: back".into()), font, color));
        });
}

fn start_hosting(
    session: &mut NetSession,
    phase: &mut NetPhase,
    last_port: &mut LastHostPort,
    port: u16,
) {
    match transport::start_host(port, TransportConfig::default()) {
        Ok((new_session, addr)) => {
            session.0 = Some(new_session);
            *phase = NetPhase::Listening { port: addr.port() };
            last_port.0 = Some(addr.port());
            info!("versus: hosting on {addr}");
        }
        Err(e) => *phase = NetPhase::Error(format!("Cannot listen on port {port}: {e}")),
    }
}

fn start_joining(session: &mut NetSession, phase: &mut NetPhase, addr: &str) {
    session.0 = Some(transport::start_client(addr, DEFAULT_PORT, TransportConfig::default()));
    *phase = NetPhase::Connecting { addr: addr.to_string() };
    info!("versus: connecting to {addr}");
}

fn handle_lobby_input(
    keyboard: Res<ButtonInput<KeyCode>>,
    mut focus: ResMut<LobbyFocus>,
    mut session: ResMut<NetSession>,
    mut phase: ResMut<NetPhase>,
    mut last_port: ResMut<LastHostPort>,
    address: Res<JoinAddress>,
    mut next_state: ResMut<NextState<AppState>>,
) {
    if keyboard.just_pressed(KeyCode::Escape) {
        match *focus {
            LobbyFocus::EditingAddress => *focus = LobbyFocus::Choosing,
            LobbyFocus::Choosing => {
                // Cancel any pending listen/connect and leave.
                if let Some(s) = session.0.take() {
                    s.close();
                }
                *phase = NetPhase::Idle;
                next_state.set(AppState::MainMenu);
            }
        }
        return;
    }
    if *focus == LobbyFocus::EditingAddress {
        // Enter is consumed by `edit_join_address`; H/J must not trigger
        // while typing an address.
        return;
    }
    let busy = matches!(*phase, NetPhase::Listening { .. } | NetPhase::Connecting { .. });
    if keyboard.just_pressed(KeyCode::KeyH) && !busy {
        start_hosting(&mut session, &mut phase, &mut last_port, DEFAULT_PORT);
    }
    if keyboard.just_pressed(KeyCode::KeyJ) && !busy {
        *focus = LobbyFocus::EditingAddress;
    }
    if keyboard.just_pressed(KeyCode::Enter) && !busy {
        start_joining(&mut session, &mut phase, &address.0);
    }
}

/// Address editing: digits, dots, and colon, plus Backspace/Enter.
fn edit_join_address(
    mut keys: MessageReader<KeyboardInput>,
    mut focus: ResMut<LobbyFocus>,
    mut address: ResMut<JoinAddress>,
    mut session: ResMut<NetSession>,
    mut phase: ResMut<NetPhase>,
) {
    if *focus != LobbyFocus::EditingAddress {
        keys.clear();
        return;
    }
    for input in keys.read() {
        if input.state != ButtonState::Pressed {
            continue;
        }
        match &input.logical_key {
            Key::Character(text) => {
                for c in text.chars() {
                    if (c.is_ascii_digit() || c == '.' || c == ':') && address.0.len() < 64 {
                        address.0.push(c);
                    }
                }
            }
            Key::Backspace => {
                address.0.pop();
            }
            Key::Enter if !address.0.is_empty() => {
                start_joining(&mut session, &mut phase, &address.0.clone());
                *focus = LobbyFocus::Choosing;
            }
            _ => {}
        }
    }
}

fn update_status_text(
    phase: Res<NetPhase>,
    mut query: Query<&mut Text, With<LobbyStatusText>>,
) {
    if !phase.is_changed() {
        return;
    }
    let status = match &*phase {
        NetPhase::Idle => String::new(),
        NetPhase::Listening { port } => format!("Waiting for an opponent on port {port}..."),
        NetPhase::Connecting { addr } => format!("Connecting to {addr}..."),
        NetPhase::Connected => "Connected! Starting...".to_string(),
        NetPhase::Error(e) => format!("Error: {e}"),
    };
    for mut text in query.iter_mut() {
        text.0 = status.clone();
    }
}

fn update_address_text(
    address: Res<JoinAddress>,
    focus: Res<LobbyFocus>,
    mut query: Query<&mut Text, With<LobbyAddressText>>,
) {
    if !address.is_changed() && !focus.is_changed() {
        return;
    }
    let cursor = if *focus == LobbyFocus::EditingAddress { "_" } else { "" };
    for mut text in query.iter_mut() {
        text.0 = format!("Address: {}{}", address.0, cursor);
    }
}

/// Applies `--host` / `--join` CLI args once, from the main menu.
fn apply_auto_connect(
    mut auto: ResMut<AutoConnect>,
    mut session: ResMut<NetSession>,
    mut phase: ResMut<NetPhase>,
    mut last_port: ResMut<LastHostPort>,
    mut address: ResMut<JoinAddress>,
    mut next_state: ResMut<NextState<AppState>>,
) {
    let Some(cmd) = auto.0.take() else {
        return;
    };
    match cmd {
        AutoConnectCmd::Host { port } => {
            start_hosting(&mut session, &mut phase, &mut last_port, port)
        }
        AutoConnectCmd::Join { addr } => {
            address.0 = addr.clone();
            start_joining(&mut session, &mut phase, &addr);
        }
    }
    next_state.set(AppState::VersusLobby);
}
