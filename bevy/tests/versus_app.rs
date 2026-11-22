//! Headless app with only `NetPlugin` against a raw loopback TCP peer:
//! handshake, gameplay traffic, garbage caps, top-out, draw, rematch,
//! forfeit, disconnect.

mod common;

use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy_tetris::board::Playfield;
use bevy_tetris::events::{Forfeit, OutgoingGarbage, RematchPressed};
use bevy_tetris::net::transport::{TransportConfig, TransportEvent, start_client, start_host};
use bevy_tetris::net::{
    NetPlugin, NetSession, OpponentBoard, PendingGarbage, VersusOutcome, VersusResult,
};
use bevy_tetris::score::{Level, Score};
use bevy_tetris::state::{AppState, GameMode};
use common::{Peer, TIMEOUT};
use std::time::{Duration, Instant};
use tetris_core::engine::MAX_PENDING_GARBAGE;
use tetris_core::net::{MAX_GARBAGE_PER_MESSAGE, PROTOCOL_VERSION, WireMsg};

fn test_app() -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .add_plugins(StatesPlugin)
        .init_state::<AppState>()
        .init_resource::<Playfield>()
        .init_resource::<Score>()
        .init_resource::<Level>()
        .add_plugins(NetPlugin);
    app.update(); // flush startup + initial state transitions
    app
}

impl Peer {
    /// Pumps the app until the peer receives a message; panics on timeout.
    fn expect_message(&mut self, app: &mut App, what: &str) -> WireMsg {
        loop {
            match self.next_event_with(what, || app.update()) {
                TransportEvent::Message(msg) => return msg,
                TransportEvent::Connected => {}
                other => panic!("expected message ({what}), got {other:?}"),
            }
        }
    }

    /// Reads messages until `wanted` accepts one, skipping the state stream
    /// (board, score, active piece) and rematch notices.
    fn expect_matching(
        &mut self,
        app: &mut App,
        what: &str,
        wanted: impl Fn(&WireMsg) -> bool,
    ) -> WireMsg {
        loop {
            let msg = self.expect_message(app, what);
            if wanted(&msg) {
                return msg;
            }
            match msg {
                WireMsg::Board { .. }
                | WireMsg::Score { .. }
                | WireMsg::Active { .. }
                | WireMsg::RematchReady => {}
                other => panic!("unexpected message waiting for {what}: {other:?}"),
            }
        }
    }
}

/// Pumps the app until `predicate` holds; panics on timeout.
fn pump_until(app: &mut App, what: &str, mut predicate: impl FnMut(&mut App) -> bool) {
    let deadline = Instant::now() + TIMEOUT;
    while Instant::now() < deadline {
        app.update();
        if predicate(app) {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("timed out waiting for {what}");
}

fn app_state(app: &App) -> AppState {
    *app.world().resource::<State<AppState>>().get()
}

fn set_state(app: &mut App, state: AppState) {
    app.world_mut().resource_mut::<NextState<AppState>>().set(state);
    app.update();
    app.update();
}

/// App hosts; the test connects as the raw client and completes the
/// handshake so the match starts.
fn start_hosted_match() -> (App, Peer) {
    let mut app = test_app();
    let (session, addr) = start_host(0, TransportConfig::default()).expect("bind failed");
    app.world_mut().resource_mut::<NetSession>().0 = Some(session);
    set_state(&mut app, AppState::VersusLobby);

    let mut peer = Peer::new(start_client(
        &format!("127.0.0.1:{}", addr.port()),
        0,
        TransportConfig::default(),
    ));
    // App sends Hello on connect.
    assert_eq!(
        peer.expect_message(&mut app, "app hello"),
        WireMsg::Hello { version: PROTOCOL_VERSION }
    );
    // Our Hello makes the host pick a seed and start.
    peer.send(WireMsg::Hello { version: PROTOCOL_VERSION });
    let start = peer.expect_message(&mut app, "start");
    assert!(matches!(start, WireMsg::Start { .. }), "expected Start, got {start:?}");
    pump_until(&mut app, "app entering Playing", |app| app_state(app) == AppState::Playing);
    assert_eq!(*app.world().resource::<GameMode>(), GameMode::Versus);
    (app, peer)
}

#[test]
fn host_app_full_match_lifecycle() {
    let (mut app, mut peer) = start_hosted_match();

    // The app streams its (empty) board to the peer once Playing starts.
    let board =
        peer.expect_matching(&mut app, "board snapshot", |m| matches!(m, WireMsg::Board { .. }));
    let WireMsg::Board { cells } = board else { unreachable!() };
    assert!(cells.iter().all(|&c| c == 0), "fresh board should be empty");

    // Incoming garbage accumulates with sanity caps.
    peer.send(WireMsg::Garbage { lines: 3 });
    pump_until(&mut app, "garbage applied", |app| app.world().resource::<PendingGarbage>().0 == 3);
    peer.send(WireMsg::Garbage { lines: 200 }); // hostile: clamped per message
    pump_until(&mut app, "garbage clamped", |app| {
        app.world().resource::<PendingGarbage>().0 == 3 + MAX_GARBAGE_PER_MESSAGE as u32
    });
    for _ in 0..3 {
        peer.send(WireMsg::Garbage { lines: MAX_GARBAGE_PER_MESSAGE });
    }
    pump_until(&mut app, "garbage capped", |app| {
        app.world().resource::<PendingGarbage>().0 == MAX_PENDING_GARBAGE
    });

    // Opponent board mirror updates.
    peer.send(WireMsg::Active { kind: 3, rot: 0, x: 4, y: 19 });
    peer.send(WireMsg::Score { points: 1200, level: 2 });
    pump_until(&mut app, "opponent mirror", |app| {
        let opp = app.world().resource::<OpponentBoard>();
        opp.points == 1200 && opp.active.is_some()
    });

    // Peer tops out: the app wins.
    peer.send(WireMsg::TopOut);
    pump_until(&mut app, "win + game over", |app| {
        app_state(app) == AppState::GameOver
            && matches!(app.world().resource::<VersusResult>().0, Some(VersusOutcome::Win { .. }))
    });

    // Rematch handshake: local R + remote ready -> host sends fresh Start.
    peer.send(WireMsg::RematchReady);
    app.world_mut().write_message(RematchPressed);
    peer.expect_matching(&mut app, "rematch start", |m| matches!(m, WireMsg::Start { .. }));
    pump_until(&mut app, "rematch playing", |app| app_state(app) == AppState::Playing);
    assert_eq!(app.world().resource::<PendingGarbage>().0, 0, "garbage resets on rematch");
}

#[test]
fn forfeit_sends_top_out_and_double_top_out_is_a_draw() {
    let (mut app, mut peer) = start_hosted_match();

    // Local forfeit: app loses and tells the peer.
    app.world_mut().write_message(Forfeit);
    peer.expect_matching(&mut app, "forfeit topout", |m| *m == WireMsg::TopOut);
    pump_until(&mut app, "local loss", |app| {
        app_state(app) == AppState::GameOver
            && app.world().resource::<VersusResult>().0 == Some(VersusOutcome::Lose)
    });

    // Peer's own simultaneous top-out arrives: loss upgrades to a draw.
    peer.send(WireMsg::TopOut);
    pump_until(&mut app, "draw upgrade", |app| {
        app.world().resource::<VersusResult>().0 == Some(VersusOutcome::Draw)
    });
}

#[test]
fn outgoing_garbage_event_reaches_peer() {
    let (mut app, mut peer) = start_hosted_match();
    app.world_mut().write_message(OutgoingGarbage { lines: 2 });
    let msg = peer
        .expect_matching(&mut app, "outgoing garbage", |m| matches!(m, WireMsg::Garbage { .. }));
    assert_eq!(msg, WireMsg::Garbage { lines: 2 });
}

#[test]
fn disconnect_mid_match_is_a_win() {
    let (mut app, peer) = start_hosted_match();
    drop(peer);
    pump_until(&mut app, "disconnect win", |app| {
        app_state(app) == AppState::GameOver
            && matches!(app.world().resource::<VersusResult>().0, Some(VersusOutcome::Win { .. }))
    });
    assert!(app.world().resource::<NetSession>().0.is_none(), "session disposed");
}

#[test]
fn version_mismatch_is_rejected_and_host_relistens() {
    let mut app = test_app();
    let (session, addr) = start_host(0, TransportConfig::default()).expect("bind failed");
    let port = addr.port();
    app.world_mut().resource_mut::<NetSession>().0 = Some(session);
    app.world_mut().resource_mut::<bevy_tetris::net::LastHostPort>().0 = Some(port);
    set_state(&mut app, AppState::VersusLobby);

    let initial_id = app.world().resource::<NetSession>().0.as_ref().map(|s| s.id);

    // Old-version peer is refused...
    let mut bad_peer =
        Peer::new(start_client(&format!("127.0.0.1:{port}"), 0, TransportConfig::default()));
    let _ = bad_peer.expect_message(&mut app, "hello to bad peer");
    bad_peer.send(WireMsg::Hello { version: PROTOCOL_VERSION - 1 });

    // ...and the host re-listens (a fresh session generation), so a good
    // peer can still start a match. The bad peer is dropped mid-flight to
    // also exercise the stale-Disconnected path.
    pump_until(&mut app, "rehosted session", |app| {
        let id = app.world().resource::<NetSession>().0.as_ref().map(|s| s.id);
        id.is_some() && id != initial_id
    });
    drop(bad_peer);
    assert_eq!(app_state(&app), AppState::VersusLobby);
    // Give the stale disconnect a few frames to be (correctly) ignored.
    for _ in 0..10 {
        app.update();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(app.world().resource::<NetSession>().0.is_some(), "rehosted session survived");
    let mut good_peer =
        Peer::new(start_client(&format!("127.0.0.1:{port}"), 0, TransportConfig::default()));
    assert_eq!(
        good_peer.expect_message(&mut app, "hello to good peer"),
        WireMsg::Hello { version: PROTOCOL_VERSION }
    );
    good_peer.send(WireMsg::Hello { version: PROTOCOL_VERSION });
    let start = good_peer.expect_message(&mut app, "start after rehost");
    assert!(matches!(start, WireMsg::Start { .. }));
    pump_until(&mut app, "match after rehost", |app| app_state(app) == AppState::Playing);
}
