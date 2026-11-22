//! Test-side transport peer shared by the loopback tests.

use bevy_tetris::net::transport::{Session, TransportEvent};
use std::collections::VecDeque;
use std::time::{Duration, Instant};
use tetris_core::net::WireMsg;

/// Covers the client's 3 s refusal-retry window plus a slow refusal on Windows.
pub const TIMEOUT: Duration = Duration::from_secs(10);

/// Wraps a session with an ordered event buffer so back-to-back messages
/// are never dropped between assertions.
pub struct Peer {
    pub session: Session,
    buffer: VecDeque<TransportEvent>,
}

impl Peer {
    pub fn new(session: Session) -> Self {
        Self { session, buffer: VecDeque::new() }
    }

    pub fn send(&self, msg: WireMsg) {
        self.session.send(msg);
    }

    /// Next transport event, calling `pump` before each poll; panics after
    /// `TIMEOUT`.
    pub fn next_event_with(&mut self, what: &str, mut pump: impl FnMut()) -> TransportEvent {
        let deadline = Instant::now() + TIMEOUT;
        while Instant::now() < deadline {
            pump();
            self.buffer.extend(self.session.drain_events());
            if let Some(event) = self.buffer.pop_front() {
                return event;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("timed out waiting for {what}");
    }
}
