//! Integration test: real TCP loopback exchange through the versus
//! transport, covering the full match message flow without a Bevy app.

use bevy_tetris::net::transport::{
    Session, TransportConfig, TransportEvent, start_client, start_host,
};
use std::collections::VecDeque;
use std::time::{Duration, Instant};
use tetris_core::net::{BOARD_CELL_COUNT, PROTOCOL_VERSION, WireMsg};

const TIMEOUT: Duration = Duration::from_secs(5);

fn cfg() -> TransportConfig {
    TransportConfig::default()
}

/// Short keepalive/timeout so timeout behaviour is testable quickly.
fn fast_cfg() -> TransportConfig {
    TransportConfig { keepalive: Duration::from_millis(50), timeout: Duration::from_millis(400) }
}

/// Wraps a session with an ordered event buffer so back-to-back messages
/// are never dropped between assertions.
struct Peer {
    session: Session,
    buffer: VecDeque<TransportEvent>,
}

impl Peer {
    fn new(session: Session) -> Self {
        Self { session, buffer: VecDeque::new() }
    }

    fn send(&self, msg: WireMsg) {
        self.session.send(msg);
    }

    fn next_event(&mut self, what: &str) -> TransportEvent {
        let deadline = Instant::now() + TIMEOUT;
        while Instant::now() < deadline {
            self.buffer.extend(self.session.drain_events());
            if let Some(event) = self.buffer.pop_front() {
                return event;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("timed out waiting for {what}");
    }

    fn expect_connected(&mut self, what: &str) {
        match self.next_event(what) {
            TransportEvent::Connected => {}
            other => panic!("expected Connected ({what}), got {other:?}"),
        }
    }

    fn expect_message(&mut self, what: &str) -> WireMsg {
        match self.next_event(what) {
            TransportEvent::Message(msg) => msg,
            other => panic!("expected message ({what}), got {other:?}"),
        }
    }

    fn expect_disconnected(&mut self, what: &str) -> String {
        match self.next_event(what) {
            TransportEvent::Disconnected(reason) => reason,
            other => panic!("expected Disconnected ({what}), got {other:?}"),
        }
    }
}

fn connected_pair_with(config: TransportConfig) -> (Peer, Peer) {
    // Port 0: the OS picks a free port; the bind happens synchronously so
    // the returned address is immediately connectable.
    let (host, addr) = start_host(0, config).expect("bind failed");
    let client = start_client(&format!("127.0.0.1:{}", addr.port()), 0, config);
    let mut host = Peer::new(host);
    let mut client = Peer::new(client);
    client.expect_connected("client connect");
    host.expect_connected("host accept");
    (host, client)
}

fn connected_pair() -> (Peer, Peer) {
    connected_pair_with(cfg())
}

#[test]
fn full_match_message_flow_over_loopback() {
    let (mut host, mut client) = connected_pair();
    assert!(host.session.is_host);
    assert!(!client.session.is_host);

    // Handshake.
    host.send(WireMsg::Hello { version: PROTOCOL_VERSION });
    client.send(WireMsg::Hello { version: PROTOCOL_VERSION });
    assert_eq!(client.expect_message("hello"), WireMsg::Hello { version: PROTOCOL_VERSION });
    assert_eq!(host.expect_message("hello"), WireMsg::Hello { version: PROTOCOL_VERSION });

    // Match start.
    host.send(WireMsg::Start { seed: 1234 });
    assert_eq!(client.expect_message("start"), WireMsg::Start { seed: 1234 });

    // Gameplay traffic: ordering within one direction must hold.
    let cells: Vec<u8> = (0..BOARD_CELL_COUNT).map(|i| (i % 9) as u8).collect();
    client.send(WireMsg::Board { cells: cells.clone() });
    client.send(WireMsg::Active { piece: 2, rotation: 1, x: 4, y: 18 });
    client.send(WireMsg::Score { points: 700, level: 1 });
    assert_eq!(host.expect_message("board"), WireMsg::Board { cells });
    assert_eq!(
        host.expect_message("active"),
        WireMsg::Active { piece: 2, rotation: 1, x: 4, y: 18 }
    );
    assert_eq!(host.expect_message("score"), WireMsg::Score { points: 700, level: 1 });

    host.send(WireMsg::Garbage { lines: 4 });
    assert_eq!(client.expect_message("garbage"), WireMsg::Garbage { lines: 4 });

    // Game end + rematch handshake.
    client.send(WireMsg::TopOut);
    assert_eq!(host.expect_message("topout"), WireMsg::TopOut);
    host.send(WireMsg::RematchReady);
    client.send(WireMsg::RematchReady);
    assert_eq!(client.expect_message("rematch"), WireMsg::RematchReady);
    assert_eq!(host.expect_message("rematch"), WireMsg::RematchReady);
}

#[test]
fn peer_drop_is_reported_as_disconnect() {
    let (mut host, client) = connected_pair();
    drop(client);
    host.expect_disconnected("peer drop");
}

#[test]
fn keepalive_pings_prevent_idle_timeout() {
    let (mut host, mut client) = connected_pair_with(fast_cfg());
    // Idle for several multiples of the timeout: only pings flow.
    std::thread::sleep(Duration::from_millis(1500));
    // Both directions must still work.
    host.send(WireMsg::Garbage { lines: 1 });
    assert_eq!(client.expect_message("garbage after idle"), WireMsg::Garbage { lines: 1 });
    client.send(WireMsg::TopOut);
    assert_eq!(host.expect_message("topout after idle"), WireMsg::TopOut);
}

#[test]
fn silent_peer_times_out() {
    // A raw socket that never sends anything (no Session => no pings):
    // simulates a peer that connects and goes silent, or a port scanner.
    let (host, addr) = start_host(0, fast_cfg()).expect("bind failed");
    let mut host = Peer::new(host);
    let _silent = std::net::TcpStream::connect(addr).expect("connect failed");
    host.expect_connected("host accept");
    let reason = host.expect_disconnected("silent peer timeout");
    assert!(reason.contains("timed out"), "unexpected reason: {reason}");
}

#[test]
fn peer_that_speaks_then_goes_silent_times_out() {
    // Half-open emulation: a raw socket (no Session => no pings) delivers
    // one valid frame and then nothing. The host must deliver the message
    // first and only then time out -- proving the deadline tracks last
    // activity, not connection time.
    use std::io::Write;
    let (host, addr) = start_host(0, fast_cfg()).expect("bind failed");
    let mut host = Peer::new(host);
    let mut raw = std::net::TcpStream::connect(addr).expect("connect failed");
    host.expect_connected("host accept");

    std::thread::sleep(Duration::from_millis(200)); // over half the timeout
    raw.write_all(&tetris_core::net::encode_frame(&WireMsg::Garbage { lines: 2 })).unwrap();
    raw.flush().unwrap();
    assert_eq!(host.expect_message("pre-silence message"), WireMsg::Garbage { lines: 2 });

    let silence_started = Instant::now();
    let reason = host.expect_disconnected("half-open timeout");
    assert!(reason.contains("timed out"), "unexpected reason: {reason}");
    // The timeout must be measured from the last frame, not from connect.
    assert!(
        silence_started.elapsed() >= Duration::from_millis(300),
        "timed out too early: {:?}",
        silence_started.elapsed()
    );
}

#[test]
fn cancelled_connect_does_not_complete_later() {
    // Reserve a port with no listener: the client enters its refusal-retry
    // loop. Cancel it, then start listening; the cancelled attempt must not
    // come through.
    let probe = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = probe.local_addr().unwrap().port();
    drop(probe);

    let client = start_client(&format!("127.0.0.1:{port}"), 0, cfg());
    std::thread::sleep(Duration::from_millis(100));
    client.close();

    let listener = std::net::TcpListener::bind(("127.0.0.1", port)).unwrap();
    listener.set_nonblocking(true).unwrap();
    // Wait past at least two retry intervals.
    std::thread::sleep(Duration::from_millis(1000));
    match listener.accept() {
        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {} // good: nobody connected
        Ok(_) => panic!("cancelled client still connected"),
        Err(e) => panic!("unexpected accept error: {e}"),
    }
}

#[test]
fn connect_to_dead_port_reports_error() {
    // Bind-then-drop guarantees the port exists but nobody listens.
    let port = {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        listener.local_addr().unwrap().port()
    };
    let mut client = Peer::new(start_client(&format!("127.0.0.1:{port}"), 0, cfg()));
    client.expect_disconnected("connect failure");
}

#[test]
fn bad_address_reports_error_not_hang() {
    let mut client = Peer::new(start_client("definitely-not-a-host.invalid:1", 0, cfg()));
    client.expect_disconnected("resolve failure");
}

#[test]
fn host_close_unblocks_cleanly_before_any_peer() {
    let (host, _addr) = start_host(0, cfg()).expect("bind failed");
    host.close();
    // No event required; the accept thread must just exit. Give it a beat
    // and ensure no spurious Connected arrives.
    std::thread::sleep(Duration::from_millis(120));
    for event in host.drain_events() {
        assert!(
            !matches!(event, TransportEvent::Connected),
            "no peer ever connected, got {event:?}"
        );
    }
}
