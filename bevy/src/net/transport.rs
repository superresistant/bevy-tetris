//! Bevy-free TCP transport: one reader and one writer thread per
//! connection, keepalive pings and an idle timeout.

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
            let _ = ch
                .events
                .send(TransportEvent::Disconnected(format!("failed to clone stream: {e}")));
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
                    let _ = events
                        .send(TransportEvent::Disconnected("connection closed by peer".into()));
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
                    let _ =
                        ch.events.send(TransportEvent::Disconnected(format!("accept failed: {e}")));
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
                let _ = ch.events.send(TransportEvent::Disconnected(format!("bad address: {e}")));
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
                Err(e)
                    if e.kind() == std::io::ErrorKind::ConnectionRefused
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
