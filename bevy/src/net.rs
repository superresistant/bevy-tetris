//! Online 2-player (versus) networking.
//!
//! Architecture: mirror-board versus. Each client simulates only its own
//! board; the wire (see `tetris_core::net`) carries the match seed, compact
//! board snapshots, garbage lines, score, and top-out. The opponent board is
//! render-only, so latency never affects local gameplay.
//!
//! `transport` is Bevy-free (std TCP + threads) and integration-tested over
//! loopback in `tests/net_transport.rs`. The ECS bridge pumps transport
//! events into Bevy messages (`NetConnected`, `WireIn`, `NetDisconnected`)
//! consumed by small focused systems; the bridge itself is integration-
//! tested in `tests/versus_app.rs` against a real loopback peer.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::state::prelude::{NextState, OnEnter, State, in_state};
use rand::Rng;

use crate::board::Playfield;
use crate::events::{ForfeitEvent, OutgoingGarbageEvent, RematchPressedEvent};
use crate::piece::ActivePiece;
use crate::score::{Level, Score};
use crate::state::{AppState, GameMode};
use tetris_core::net::{
    BOARD_CELL_COUNT, MAX_GARBAGE_PER_MESSAGE, MAX_PENDING_GARBAGE, PROTOCOL_VERSION, WireMsg,
};

pub const DEFAULT_PORT: u16 = 7878;

// ---------------------------------------------------------------------
// Transport: Bevy-free TCP threads
// ---------------------------------------------------------------------

pub mod transport {
    use std::io::Read;
    use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
    use std::sync::{Arc, Mutex};
    use std::thread;
    use std::time::{Duration, Instant};
    use tetris_core::net::{WireMsg, decode_frame, write_msg};

    const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
    const ACCEPT_POLL: Duration = Duration::from_millis(50);
    /// Refused connections retry briefly: covers joining a host that is
    /// still starting up (e.g. both instances launched simultaneously).
    const CONNECT_RETRIES: u32 = 8;
    const CONNECT_RETRY_DELAY: Duration = Duration::from_millis(400);

    /// Keepalive/timeout tuning. Defaults suit interactive play; tests use
    /// short values.
    #[derive(Debug, Clone, Copy)]
    pub struct TransportConfig {
        /// Writer sends a `Ping` after this long without outgoing traffic.
        pub keepalive: Duration,
        /// Reader reports `Disconnected` after this long without receiving
        /// anything (messages or pings). Detects half-open connections and
        /// peers that connect but never speak.
        pub timeout: Duration,
    }

    impl Default for TransportConfig {
        fn default() -> Self {
            Self { keepalive: Duration::from_secs(2), timeout: Duration::from_secs(10) }
        }
    }

    #[derive(Debug)]
    pub enum TransportEvent {
        /// Socket established (host: peer accepted; client: connect done).
        Connected,
        Message(WireMsg),
        /// Connection lost or never established. The session is dead.
        Disconnected(String),
    }

    /// Monotonic session generation: lets the ECS side ignore events that
    /// belong to an already-replaced session (e.g. a stale `Disconnected`
    /// arriving in the same frame the session was re-created).
    static NEXT_SESSION_ID: AtomicU64 = AtomicU64::new(1);

    fn next_session_id() -> u64 {
        NEXT_SESSION_ID.fetch_add(1, Ordering::Relaxed)
    }

    /// One peer-to-peer connection. Dropping the session closes the socket
    /// and ends the background threads.
    pub struct Session {
        /// Unique per session within the process. See `NEXT_SESSION_ID`.
        pub id: u64,
        pub is_host: bool,
        outgoing: Sender<WireMsg>,
        incoming: Mutex<Receiver<TransportEvent>>,
        cancel: Arc<AtomicBool>,
        stream: Arc<Mutex<Option<TcpStream>>>,
    }

    impl Session {
        /// Queues a message for the writer thread. Errors (peer gone) are
        /// ignored here; the reader thread reports `Disconnected`.
        pub fn send(&self, msg: WireMsg) {
            let _ = self.outgoing.send(msg);
        }

        /// Non-blocking drain of everything the background threads produced.
        pub fn drain_events(&self) -> Vec<TransportEvent> {
            match self.incoming.lock() {
                Ok(rx) => rx.try_iter().collect(),
                Err(_) => Vec::new(),
            }
        }

        pub fn close(&self) {
            self.cancel.store(true, Ordering::SeqCst);
            if let Ok(guard) = self.stream.lock()
                && let Some(s) = guard.as_ref()
            {
                let _ = s.shutdown(Shutdown::Both);
            }
        }
    }

    impl Drop for Session {
        fn drop(&mut self) {
            self.close();
        }
    }

    struct Channels {
        outgoing_rx: Receiver<WireMsg>,
        events: Sender<TransportEvent>,
        stream_slot: Arc<Mutex<Option<TcpStream>>>,
        cancel: Arc<AtomicBool>,
        config: TransportConfig,
    }

    /// Spawns the reader/writer threads for an established stream and
    /// reports `Connected`. No-op if the session was cancelled while the
    /// connection was being established.
    fn run_connection(stream: TcpStream, ch: Channels) {
        if ch.cancel.load(Ordering::SeqCst) {
            let _ = stream.shutdown(Shutdown::Both);
            return;
        }
        let _ = stream.set_nodelay(true);
        let mut write_stream = match stream.try_clone() {
            Ok(s) => s,
            Err(e) => {
                let _ = ch.events.send(TransportEvent::Disconnected(format!(
                    "failed to clone stream: {e}"
                )));
                return;
            }
        };
        if let Ok(mut slot) = ch.stream_slot.lock() {
            *slot = stream.try_clone().ok();
        }
        let _ = ch.events.send(TransportEvent::Connected);

        // Writer: forwards queued messages; sends keepalive pings when idle.
        let keepalive = ch.config.keepalive;
        thread::spawn(move || {
            loop {
                match ch.outgoing_rx.recv_timeout(keepalive) {
                    Ok(msg) => {
                        if write_msg(&mut write_stream, &msg).is_err() {
                            break;
                        }
                    }
                    Err(RecvTimeoutError::Timeout) => {
                        if write_msg(&mut write_stream, &WireMsg::Ping).is_err() {
                            break;
                        }
                    }
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            }
            let _ = write_stream.shutdown(Shutdown::Both);
        });

        // Reader: buffered streaming decode. Plain `read` calls (not
        // `read_exact`) so a poll timeout never loses partial-frame bytes.
        let mut read_stream = stream;
        let events = ch.events;
        let timeout = ch.config.timeout;
        let poll = (timeout / 8).max(Duration::from_millis(50));
        thread::spawn(move || {
            let _ = read_stream.set_read_timeout(Some(poll));
            let mut buf: Vec<u8> = Vec::new();
            let mut chunk = [0u8; 4096];
            let mut last_rx = Instant::now();
            loop {
                match read_stream.read(&mut chunk) {
                    Ok(0) => {
                        let _ = events.send(TransportEvent::Disconnected(
                            "connection closed by peer".into(),
                        ));
                        return;
                    }
                    Ok(n) => {
                        last_rx = Instant::now();
                        buf.extend_from_slice(&chunk[..n]);
                        loop {
                            match decode_frame(&buf) {
                                Ok(Some((msg, consumed))) => {
                                    buf.drain(..consumed);
                                    // Pings only refresh `last_rx`.
                                    if msg != WireMsg::Ping
                                        && events.send(TransportEvent::Message(msg)).is_err()
                                    {
                                        return;
                                    }
                                }
                                Ok(None) => break,
                                Err(e) => {
                                    let _ = events.send(TransportEvent::Disconnected(format!(
                                        "protocol error: {e}"
                                    )));
                                    return;
                                }
                            }
                        }
                    }
                    Err(e)
                        if matches!(
                            e.kind(),
                            std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                        ) =>
                    {
                        if last_rx.elapsed() >= timeout {
                            let _ = events.send(TransportEvent::Disconnected(
                                "peer timed out (no traffic)".into(),
                            ));
                            return;
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                    Err(e) => {
                        let _ = events.send(TransportEvent::Disconnected(e.to_string()));
                        return;
                    }
                }
            }
        });
    }

    /// `TcpListener::bind` with `SO_REUSEADDR`: re-hosting the same port
    /// right after a failed peer must not trip over the dead connection's
    /// TIME_WAIT entry (std offers no way to set the option).
    fn bind_reusable(port: u16) -> std::io::Result<TcpListener> {
        let addr: SocketAddr = format!("0.0.0.0:{port}").parse().expect("static addr format");
        let socket = socket2::Socket::new(
            socket2::Domain::IPV4,
            socket2::Type::STREAM,
            Some(socket2::Protocol::TCP),
        )?;
        socket.set_reuse_address(true)?;
        socket.bind(&addr.into())?;
        socket.listen(1)?;
        Ok(socket.into())
    }

    /// Binds immediately (so the caller learns the real port) and accepts
    /// exactly one peer in the background.
    pub fn start_host(port: u16, config: TransportConfig) -> std::io::Result<(Session, SocketAddr)> {
        let listener = bind_reusable(port)?;
        let local_addr = listener.local_addr()?;
        listener.set_nonblocking(true)?;

        let (out_tx, out_rx) = channel();
        let (ev_tx, ev_rx) = channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let stream_slot = Arc::new(Mutex::new(None));

        let ch = Channels {
            outgoing_rx: out_rx,
            events: ev_tx,
            stream_slot: stream_slot.clone(),
            cancel: cancel.clone(),
            config,
        };
        thread::spawn(move || {
            loop {
                if ch.cancel.load(Ordering::SeqCst) {
                    return;
                }
                match listener.accept() {
                    Ok((stream, _peer)) => {
                        let _ = stream.set_nonblocking(false);
                        run_connection(stream, ch);
                        return;
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(ACCEPT_POLL);
                    }
                    Err(e) => {
                        let _ = ch
                            .events
                            .send(TransportEvent::Disconnected(format!("accept failed: {e}")));
                        return;
                    }
                }
            }
        });

        Ok((
            Session {
                id: next_session_id(),
                is_host: true,
                outgoing: out_tx,
                incoming: Mutex::new(ev_rx),
                cancel,
                stream: stream_slot,
            },
            local_addr,
        ))
    }

    /// Connects to `addr_text` ("host:port"; port defaults to
    /// `default_port`) in the background.
    pub fn start_client(addr_text: &str, default_port: u16, config: TransportConfig) -> Session {
        let (out_tx, out_rx) = channel();
        let (ev_tx, ev_rx) = channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let stream_slot = Arc::new(Mutex::new(None));

        let addr_text = if addr_text.contains(':') {
            addr_text.to_string()
        } else {
            format!("{addr_text}:{default_port}")
        };
        let ch = Channels {
            outgoing_rx: out_rx,
            events: ev_tx,
            stream_slot: stream_slot.clone(),
            cancel: cancel.clone(),
            config,
        };
        thread::spawn(move || {
            let resolved = match addr_text.to_socket_addrs() {
                Ok(mut addrs) => addrs.next(),
                Err(e) => {
                    let _ = ch
                        .events
                        .send(TransportEvent::Disconnected(format!("bad address: {e}")));
                    return;
                }
            };
            let Some(addr) = resolved else {
                let _ = ch.events.send(TransportEvent::Disconnected(format!(
                    "address resolved to nothing: {addr_text}"
                )));
                return;
            };
            let mut attempt = 0;
            loop {
                if ch.cancel.load(Ordering::SeqCst) {
                    return;
                }
                match TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT) {
                    Ok(stream) => {
                        run_connection(stream, ch);
                        return;
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::ConnectionRefused
                        && attempt < CONNECT_RETRIES =>
                    {
                        attempt += 1;
                        thread::sleep(CONNECT_RETRY_DELAY);
                    }
                    Err(e) => {
                        let _ = ch
                            .events
                            .send(TransportEvent::Disconnected(format!("connect failed: {e}")));
                        return;
                    }
                }
            }
        });

        Session {
            id: next_session_id(),
            is_host: false,
            outgoing: out_tx,
            incoming: Mutex::new(ev_rx),
            cancel,
            stream: stream_slot,
        }
    }
}

use transport::{Session, TransportConfig, TransportEvent};

// ---------------------------------------------------------------------
// Resources
// ---------------------------------------------------------------------

/// The live connection, if any. `None` outside versus flows.
#[derive(Resource, Default)]
pub struct NetSession(pub Option<Session>);

/// Connection lifecycle as shown in the lobby UI.
#[derive(Resource, Debug, Clone, PartialEq, Eq, Default)]
pub enum NetPhase {
    #[default]
    Idle,
    Listening {
        port: u16,
    },
    Connecting {
        addr: String,
    },
    Connected,
    Error(String),
}

/// Port last used to host; lets the lobby re-listen automatically after a
/// peer connects and dies before the match starts.
#[derive(Resource, Debug, Default, Clone, Copy)]
pub struct LastHostPort(pub Option<u16>);

/// Garbage lines received but not yet inserted; drained by
/// `piece::handle_piece_lock` when the current piece locks (own clears
/// cancel pending garbage first -- the offset rule).
#[derive(Resource, Debug, Default)]
pub struct PendingGarbage(pub u32);

/// Seed for the next `game_reset_and_setup`; `Some` only when a versus
/// match is starting so both players share a piece sequence.
#[derive(Resource, Debug, Default)]
pub struct NextQueueSeed(pub Option<u64>);

/// Render-only mirror of the opponent's game.
#[derive(Resource, Debug, Clone)]
pub struct OpponentBoard {
    pub cells: Vec<u8>,
    pub active: Option<OpponentActive>,
    pub points: u32,
    pub level: u32,
}

#[derive(Debug, Clone, Copy)]
pub struct OpponentActive {
    pub piece: u8,
    pub rotation: u8,
    pub x: i8,
    pub y: i8,
}

impl Default for OpponentBoard {
    fn default() -> Self {
        Self { cells: vec![0; BOARD_CELL_COUNT], active: None, points: 0, level: 0 }
    }
}

impl OpponentBoard {
    pub fn reset(&mut self) {
        self.cells.fill(0);
        self.active = None;
        self.points = 0;
        self.level = 0;
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VersusOutcome {
    Win { reason: String },
    Lose,
    /// Both players topped out within one round-trip of each other.
    Draw,
}

/// Match outcome shown on the game-over screen. `None` while undecided.
#[derive(Resource, Debug, Default, Clone, PartialEq, Eq)]
pub struct VersusResult(pub Option<VersusOutcome>);

#[derive(Resource, Debug, Default, Clone, Copy)]
pub struct RematchState {
    pub local_ready: bool,
    pub remote_ready: bool,
    pub peer_gone: bool,
}

/// CLI-driven auto host/join used for smoke testing and quick matches:
/// `bevy_tetris --host [port]` / `bevy_tetris --join <addr>`.
#[derive(Resource, Debug, Default, Clone, PartialEq, Eq)]
pub struct AutoConnect(pub Option<AutoConnectCmd>);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AutoConnectCmd {
    Host { port: u16 },
    Join { addr: String },
}

/// Parses CLI args into an `AutoConnect`. Unknown args are ignored.
pub fn parse_auto_connect<I: Iterator<Item = String>>(mut args: I) -> AutoConnect {
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--host" => {
                let port = args.next().and_then(|p| p.parse().ok()).unwrap_or(DEFAULT_PORT);
                return AutoConnect(Some(AutoConnectCmd::Host { port }));
            }
            "--join" => {
                if let Some(addr) = args.next() {
                    return AutoConnect(Some(AutoConnectCmd::Join { addr }));
                }
            }
            _ => {}
        }
    }
    AutoConnect(None)
}

/// Run condition: the current match is an online versus match.
pub fn in_versus(mode: Res<GameMode>) -> bool {
    *mode == GameMode::Versus
}

// ---------------------------------------------------------------------
// Bridge messages: transport thread -> ECS
// ---------------------------------------------------------------------

/// All bridge messages carry the id of the session they came from;
/// handlers drop messages whose session is no longer the current one.
#[derive(Message, Debug)]
pub struct NetConnected {
    pub session: u64,
}

#[derive(Message, Debug)]
pub struct WireIn {
    pub session: u64,
    pub msg: WireMsg,
}

#[derive(Message, Debug)]
pub struct NetDisconnected {
    pub session: u64,
    pub reason: String,
}

fn current_session_id(session: &NetSession) -> Option<u64> {
    session.0.as_ref().map(|s| s.id)
}

// ---------------------------------------------------------------------
// Plugin
// ---------------------------------------------------------------------

#[derive(SystemSet, Debug, Hash, PartialEq, Eq, Clone)]
pub enum NetSystemSets {
    /// Drains transport events into Bevy messages.
    Pump,
    /// Everything that consumes the pumped messages.
    Apply,
}

pub struct NetPlugin;

impl Plugin for NetPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<NetSession>()
            .init_resource::<NetPhase>()
            .init_resource::<GameMode>()
            .init_resource::<LastHostPort>()
            .init_resource::<PendingGarbage>()
            .init_resource::<NextQueueSeed>()
            .init_resource::<OpponentBoard>()
            .init_resource::<VersusResult>()
            .init_resource::<RematchState>()
            .init_resource::<AutoConnect>()
            .add_message::<ForfeitEvent>()
            .add_message::<RematchPressedEvent>()
            .add_message::<OutgoingGarbageEvent>()
            .add_message::<NetConnected>()
            .add_message::<WireIn>()
            .add_message::<NetDisconnected>()
            .configure_sets(Update, NetSystemSets::Apply.after(NetSystemSets::Pump))
            .add_systems(Update, pump_transport.in_set(NetSystemSets::Pump))
            .add_systems(
                Update,
                (
                    on_connected,
                    handle_handshake,
                    apply_gameplay_messages,
                    handle_top_out,
                    handle_disconnect,
                )
                    .in_set(NetSystemSets::Apply),
            )
            .add_systems(
                Update,
                (send_local_state, forward_outgoing_garbage, handle_forfeit)
                    .run_if(in_state(AppState::Playing))
                    .run_if(in_versus)
                    .in_set(NetSystemSets::Apply),
            )
            .add_systems(
                Update,
                handle_rematch
                    .run_if(in_state(AppState::GameOver))
                    .run_if(in_versus)
                    .in_set(NetSystemSets::Apply),
            )
            .add_systems(OnEnter(AppState::GameOver), announce_local_loss)
            .add_systems(OnEnter(AppState::MainMenu), teardown_net);
    }
}

// ---------------------------------------------------------------------
// Match lifecycle
// ---------------------------------------------------------------------

/// Everything that resets when a versus match starts. Bundled as a
/// `SystemParam` so the handshake, rematch, and disconnect systems share
/// one `begin` implementation.
#[derive(SystemParam)]
pub struct MatchLifecycle<'w> {
    seed: ResMut<'w, NextQueueSeed>,
    mode: ResMut<'w, GameMode>,
    opponent: ResMut<'w, OpponentBoard>,
    garbage: ResMut<'w, PendingGarbage>,
    result: ResMut<'w, VersusResult>,
    rematch: ResMut<'w, RematchState>,
    next_state: ResMut<'w, NextState<AppState>>,
}

impl MatchLifecycle<'_> {
    fn begin(&mut self, seed: u64) {
        self.seed.0 = Some(seed);
        *self.mode = GameMode::Versus;
        self.opponent.reset();
        self.garbage.0 = 0;
        self.result.0 = None;
        *self.rematch = RematchState::default();
        self.next_state.set(AppState::Playing);
        info!("versus: starting match with seed {seed}");
    }
}

/// Re-listen after a pre-match peer failure so the host does not have to
/// navigate back and press H again.
fn try_rehost(session: &mut NetSession, phase: &mut NetPhase, last_port: &LastHostPort) -> bool {
    let Some(port) = last_port.0 else {
        return false;
    };
    match transport::start_host(port, TransportConfig::default()) {
        Ok((new_session, addr)) => {
            session.0 = Some(new_session);
            *phase = NetPhase::Listening { port: addr.port() };
            info!("versus: re-hosting on {addr}");
            true
        }
        Err(e) => {
            *phase = NetPhase::Error(format!("Cannot re-listen on port {port}: {e}"));
            false
        }
    }
}

// ---------------------------------------------------------------------
// Systems: transport pump + message handlers
// ---------------------------------------------------------------------

fn pump_transport(
    session: Res<NetSession>,
    mut connected: MessageWriter<NetConnected>,
    mut wire_in: MessageWriter<WireIn>,
    mut disconnected: MessageWriter<NetDisconnected>,
) {
    let Some(session) = session.0.as_ref() else {
        return;
    };
    let id = session.id;
    for event in session.drain_events() {
        match event {
            TransportEvent::Connected => {
                connected.write(NetConnected { session: id });
            }
            TransportEvent::Message(msg) => {
                wire_in.write(WireIn { session: id, msg });
            }
            TransportEvent::Disconnected(reason) => {
                disconnected.write(NetDisconnected { session: id, reason });
            }
        }
    }
}

/// Both peers introduce themselves as soon as the socket is up.
fn on_connected(
    mut connected: MessageReader<NetConnected>,
    session_res: Res<NetSession>,
    mut phase: ResMut<NetPhase>,
) {
    let current = current_session_id(&session_res);
    for event in connected.read() {
        if Some(event.session) != current {
            continue;
        }
        let Some(session) = session_res.0.as_ref() else {
            continue;
        };
        info!("versus: connected (host = {})", session.is_host);
        *phase = NetPhase::Connected;
        session.send(WireMsg::Hello { version: PROTOCOL_VERSION });
    }
}

/// `Hello` / `Start`: version gate and match start. The host picks the
/// seed on receiving a valid `Hello`; the client starts on `Start`.
fn handle_handshake(
    mut wire_in: MessageReader<WireIn>,
    mut session_res: ResMut<NetSession>,
    mut phase: ResMut<NetPhase>,
    last_port: Res<LastHostPort>,
    state: Res<State<AppState>>,
    mut lifecycle: MatchLifecycle,
) {
    for event in wire_in.read() {
        if Some(event.session) != current_session_id(&session_res) {
            continue; // stale message from a replaced session
        }
        match event.msg {
            WireMsg::Hello { version } => {
                if session_res.0.is_none() {
                    continue;
                }
                if version != PROTOCOL_VERSION {
                    warn!("versus: protocol mismatch (peer {version}, us {PROTOCOL_VERSION})");
                    if let Some(s) = session_res.0.take() {
                        s.close();
                    }
                    *phase = NetPhase::Error(format!(
                        "Version mismatch (peer {version}, us {PROTOCOL_VERSION})"
                    ));
                    // Host: go straight back to listening for a valid peer.
                    if matches!(state.get(), AppState::VersusLobby) {
                        try_rehost(&mut session_res, &mut phase, &last_port);
                    }
                    continue;
                }
                let Some(session) = session_res.0.as_ref() else {
                    continue;
                };
                // MainMenu included: with --host auto-connect the lobby
                // transition may not have applied yet when a localhost
                // peer's Hello arrives.
                if session.is_host
                    && matches!(state.get(), AppState::VersusLobby | AppState::MainMenu)
                {
                    let seed: u64 = rand::rng().random();
                    session.send(WireMsg::Start { seed });
                    lifecycle.begin(seed);
                }
            }
            WireMsg::Start { seed } => {
                let Some(session) = session_res.0.as_ref() else {
                    continue;
                };
                if !session.is_host
                    && matches!(
                        state.get(),
                        AppState::VersusLobby | AppState::GameOver | AppState::MainMenu
                    )
                {
                    lifecycle.begin(seed);
                }
            }
            _ => {}
        }
    }
}

/// Board / active piece / score / garbage updates from the peer.
fn apply_gameplay_messages(
    mut wire_in: MessageReader<WireIn>,
    session_res: Res<NetSession>,
    mut opponent: ResMut<OpponentBoard>,
    mut garbage: ResMut<PendingGarbage>,
    mut rematch: ResMut<RematchState>,
) {
    let current = current_session_id(&session_res);
    for event in wire_in.read() {
        if Some(event.session) != current {
            continue;
        }
        match &event.msg {
            WireMsg::Board { cells } => opponent.cells.clone_from(cells),
            WireMsg::Active { piece, rotation, x, y } => {
                opponent.active =
                    Some(OpponentActive { piece: *piece, rotation: *rotation, x: *x, y: *y });
            }
            WireMsg::Score { points, level } => {
                opponent.points = *points;
                opponent.level = *level;
            }
            WireMsg::Garbage { lines } => {
                // Sanity caps: bounds hostile or buggy peers.
                let lines = (*lines).min(MAX_GARBAGE_PER_MESSAGE) as u32;
                garbage.0 = (garbage.0 + lines).min(MAX_PENDING_GARBAGE);
                info!("versus: incoming garbage x{lines} (pending {})", garbage.0);
            }
            WireMsg::RematchReady => rematch.remote_ready = true,
            _ => {}
        }
    }
}

/// Peer lost. While playing that is a win; if we already lost in the same
/// instant (both toppped out within one round-trip), it is a draw.
fn handle_top_out(
    mut wire_in: MessageReader<WireIn>,
    session_res: Res<NetSession>,
    mode: Res<GameMode>,
    state: Res<State<AppState>>,
    mut result: ResMut<VersusResult>,
    mut next_state: ResMut<NextState<AppState>>,
) {
    let current = current_session_id(&session_res);
    for event in wire_in.read() {
        if Some(event.session) != current
            || !matches!(event.msg, WireMsg::TopOut)
            || *mode != GameMode::Versus
        {
            continue;
        }
        match (state.get(), &result.0) {
            (AppState::Playing, _) => {
                info!("versus: opponent topped out, local player wins");
                result.0 = Some(VersusOutcome::Win { reason: "Opponent topped out".into() });
                next_state.set(AppState::GameOver);
            }
            (AppState::GameOver, Some(VersusOutcome::Lose)) => {
                info!("versus: both players topped out, draw");
                result.0 = Some(VersusOutcome::Draw);
            }
            _ => {}
        }
    }
}

/// Connection lost: dispose of the session, then decide what it means for
/// the current screen.
#[allow(clippy::too_many_arguments)]
fn handle_disconnect(
    mut disconnected: MessageReader<NetDisconnected>,
    mut session_res: ResMut<NetSession>,
    mut phase: ResMut<NetPhase>,
    last_port: Res<LastHostPort>,
    mode: Res<GameMode>,
    state: Res<State<AppState>>,
    mut result: ResMut<VersusResult>,
    mut rematch: ResMut<RematchState>,
    mut next_state: ResMut<NextState<AppState>>,
) {
    let current = current_session_id(&session_res);
    let Some(event) = disconnected.read().find(|e| Some(e.session) == current) else {
        return;
    };
    let reason = event.reason.clone();
    disconnected.clear();
    info!("versus: disconnected: {reason}");

    let was_host = session_res.0.as_ref().is_some_and(|s| s.is_host);
    if let Some(s) = session_res.0.take() {
        s.close();
    }
    rematch.peer_gone = true;

    match state.get() {
        AppState::Playing if *mode == GameMode::Versus => {
            result.0 = Some(VersusOutcome::Win { reason: "Opponent disconnected".into() });
            next_state.set(AppState::GameOver);
            *phase = NetPhase::Idle;
        }
        // Pre-match failure while hosting: just listen again.
        AppState::VersusLobby if was_host => {
            if !try_rehost(&mut session_res, &mut phase, &last_port) {
                *phase = NetPhase::Error(reason);
            } else {
                rematch.peer_gone = false;
            }
        }
        _ => *phase = NetPhase::Error(reason),
    }
}

// ---------------------------------------------------------------------
// Systems: outgoing traffic
// ---------------------------------------------------------------------

/// Mirrors local state to the peer whenever it changes. Change detection
/// keeps this to a handful of tiny frames per piece.
fn send_local_state(
    session: Res<NetSession>,
    playfield: Res<Playfield>,
    active: Query<&ActivePiece, Changed<ActivePiece>>,
    score: Res<Score>,
    level: Res<Level>,
) {
    let Some(session) = session.0.as_ref() else {
        return;
    };
    if playfield.is_changed() {
        session.send(WireMsg::Board { cells: playfield.snapshot() });
    }
    if let Ok(piece) = active.single() {
        session.send(WireMsg::Active {
            piece: piece.piece_type as u8,
            rotation: piece.rotation_state,
            x: piece.grid_pos.x as i8,
            y: piece.grid_pos.y as i8,
        });
    }
    if score.is_changed() || level.is_changed() {
        session.send(WireMsg::Score { points: score.points, level: level.0 });
    }
}

/// Forwards garbage computed at lock time (after the offset rule) to the
/// peer. The amount is decided in `piece::handle_piece_lock`.
fn forward_outgoing_garbage(
    session: Res<NetSession>,
    mut outgoing: MessageReader<OutgoingGarbageEvent>,
) {
    let Some(session) = session.0.as_ref() else {
        return;
    };
    for event in outgoing.read() {
        if event.lines > 0 {
            session.send(WireMsg::Garbage { lines: event.lines });
            info!("versus: sent garbage x{}", event.lines);
        }
    }
}

fn handle_forfeit(
    mut forfeit: MessageReader<ForfeitEvent>,
    session: Res<NetSession>,
    mut result: ResMut<VersusResult>,
    mut next_state: ResMut<NextState<AppState>>,
) {
    if forfeit.is_empty() {
        return;
    }
    forfeit.clear();
    if let Some(session) = session.0.as_ref() {
        session.send(WireMsg::TopOut);
    }
    result.0 = Some(VersusOutcome::Lose);
    next_state.set(AppState::GameOver);
}

/// On entering game over in a versus match with no decided result, the
/// local player topped out: tell the peer and record the loss.
fn announce_local_loss(
    mode: Res<GameMode>,
    session: Res<NetSession>,
    mut result: ResMut<VersusResult>,
) {
    if *mode != GameMode::Versus || result.0.is_some() {
        return;
    }
    if let Some(session) = session.0.as_ref() {
        session.send(WireMsg::TopOut);
    }
    info!("versus: local top-out, loss sent to opponent");
    result.0 = Some(VersusOutcome::Lose);
}

/// Rematch handshake: both peers press R; once both are ready the host
/// picks a new seed and sends `Start`, the client starts on receipt.
fn handle_rematch(
    mut pressed: MessageReader<RematchPressedEvent>,
    session_res: Res<NetSession>,
    // RematchState is accessed through `lifecycle` -- adding a separate
    // `ResMut<RematchState>` here is a B0002 conflict.
    mut lifecycle: MatchLifecycle,
) {
    let Some(session) = session_res.0.as_ref() else {
        return;
    };
    let pressed_now = !pressed.is_empty();
    pressed.clear();
    if lifecycle.rematch.peer_gone {
        return;
    }
    if pressed_now && !lifecycle.rematch.local_ready {
        lifecycle.rematch.local_ready = true;
        session.send(WireMsg::RematchReady);
        info!("versus: rematch requested locally");
    }
    if session.is_host && lifecycle.rematch.local_ready && lifecycle.rematch.remote_ready {
        let seed: u64 = rand::rng().random();
        session.send(WireMsg::Start { seed });
        lifecycle.begin(seed);
    }
}

/// Returning to the main menu always ends the online session.
#[allow(clippy::too_many_arguments)]
fn teardown_net(
    mut session: ResMut<NetSession>,
    mut phase: ResMut<NetPhase>,
    mut mode: ResMut<GameMode>,
    mut opponent: ResMut<OpponentBoard>,
    mut garbage: ResMut<PendingGarbage>,
    mut seed: ResMut<NextQueueSeed>,
    mut result: ResMut<VersusResult>,
    mut rematch: ResMut<RematchState>,
) {
    if let Some(s) = session.0.take() {
        s.close();
    }
    *phase = NetPhase::Idle;
    *mode = GameMode::Solo;
    opponent.reset();
    garbage.0 = 0;
    seed.0 = None;
    result.0 = None;
    *rematch = RematchState::default();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_connect_parsing() {
        let parse = |args: &[&str]| parse_auto_connect(args.iter().map(|s| s.to_string()));
        assert_eq!(parse(&[]), AutoConnect(None));
        assert_eq!(
            parse(&["--host"]),
            AutoConnect(Some(AutoConnectCmd::Host { port: DEFAULT_PORT }))
        );
        assert_eq!(
            parse(&["--host", "9000"]),
            AutoConnect(Some(AutoConnectCmd::Host { port: 9000 }))
        );
        assert_eq!(
            parse(&["--join", "10.0.0.2:7878"]),
            AutoConnect(Some(AutoConnectCmd::Join { addr: "10.0.0.2:7878".into() }))
        );
        assert_eq!(parse(&["--join"]), AutoConnect(None));
    }
}
