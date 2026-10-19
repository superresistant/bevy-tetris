//! Wire protocol for the 2-player versus mode.
//!
//! Engine-agnostic: pure encode/decode over byte buffers plus blocking
//! `std::io` framing helpers. The transport (TCP threads) lives in the
//! frontend crate; this module owns the message catalogue and the binary
//! layout so it can be unit-tested without Bevy.
//!
//! Frame layout: `u16` little-endian body length, then the body. A body is
//! a 1-byte tag followed by a fixed-layout payload (little-endian integers).

use crate::game_config::{GRID_HEIGHT_CELLS, GRID_WIDTH_CELLS};
use std::io::{self, Read, Write};

/// Bump on any incompatible protocol change. Peers with mismatched
/// versions refuse to start a match.
/// History: 1 = initial; 2 = added keepalive `Ping`.
pub const PROTOCOL_VERSION: u16 = 2;

/// Number of cells in a full board snapshot (includes hidden rows).
pub const BOARD_CELL_COUNT: usize = (GRID_WIDTH_CELLS * GRID_HEIGHT_CELLS) as usize;

/// Largest legal frame body. Used to reject corrupt length prefixes early.
pub const MAX_BODY_LEN: usize = 1 + BOARD_CELL_COUNT;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WireMsg {
    /// Handshake; first message both peers send after connecting.
    Hello { version: u16 },
    /// Host -> client: start a match with this shared piece-queue seed.
    Start { seed: u64 },
    /// Full own-board snapshot (`BOARD_CELL_COUNT` bytes, 0 = empty).
    Board { cells: Vec<u8> },
    /// Own active piece: type discriminant, rotation state, anchor cell.
    Active { piece: u8, rotation: u8, x: i8, y: i8 },
    /// Garbage lines sent to the opponent.
    Garbage { lines: u8 },
    /// Own score/level for the opponent's HUD.
    Score { points: u32, level: u32 },
    /// Sender lost (topped out or forfeited).
    TopOut,
    /// Sender pressed rematch on the game-over screen.
    RematchReady,
    /// Keepalive; consumed by the transport, never forwarded to gameplay.
    Ping,
}

const TAG_HELLO: u8 = 1;
const TAG_START: u8 = 2;
const TAG_BOARD: u8 = 3;
const TAG_ACTIVE: u8 = 4;
const TAG_GARBAGE: u8 = 5;
const TAG_SCORE: u8 = 6;
const TAG_TOP_OUT: u8 = 7;
const TAG_REMATCH_READY: u8 = 8;
const TAG_PING: u8 = 9;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProtocolError {
    UnknownTag(u8),
    BadLength { tag: u8, len: usize },
    OversizedFrame(usize),
}

impl std::fmt::Display for ProtocolError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ProtocolError::UnknownTag(t) => write!(f, "unknown message tag {t}"),
            ProtocolError::BadLength { tag, len } => {
                write!(f, "bad body length {len} for tag {tag}")
            }
            ProtocolError::OversizedFrame(len) => write!(f, "oversized frame body ({len} bytes)"),
        }
    }
}

impl std::error::Error for ProtocolError {}

fn encode_body(msg: &WireMsg) -> Vec<u8> {
    match msg {
        WireMsg::Hello { version } => {
            let mut b = vec![TAG_HELLO];
            b.extend_from_slice(&version.to_le_bytes());
            b
        }
        WireMsg::Start { seed } => {
            let mut b = vec![TAG_START];
            b.extend_from_slice(&seed.to_le_bytes());
            b
        }
        WireMsg::Board { cells } => {
            debug_assert_eq!(cells.len(), BOARD_CELL_COUNT, "board snapshot size mismatch");
            let mut b = Vec::with_capacity(1 + cells.len());
            b.push(TAG_BOARD);
            b.extend_from_slice(cells);
            b
        }
        WireMsg::Active { piece, rotation, x, y } => {
            vec![TAG_ACTIVE, *piece, *rotation, *x as u8, *y as u8]
        }
        WireMsg::Garbage { lines } => vec![TAG_GARBAGE, *lines],
        WireMsg::Score { points, level } => {
            let mut b = vec![TAG_SCORE];
            b.extend_from_slice(&points.to_le_bytes());
            b.extend_from_slice(&level.to_le_bytes());
            b
        }
        WireMsg::TopOut => vec![TAG_TOP_OUT],
        WireMsg::RematchReady => vec![TAG_REMATCH_READY],
        WireMsg::Ping => vec![TAG_PING],
    }
}

fn decode_body(body: &[u8]) -> Result<WireMsg, ProtocolError> {
    let (&tag, payload) = body.split_first().ok_or(ProtocolError::BadLength { tag: 0, len: 0 })?;
    let bad = |tag| ProtocolError::BadLength { tag, len: payload.len() };
    match tag {
        TAG_HELLO => {
            let bytes: [u8; 2] = payload.try_into().map_err(|_| bad(tag))?;
            Ok(WireMsg::Hello { version: u16::from_le_bytes(bytes) })
        }
        TAG_START => {
            let bytes: [u8; 8] = payload.try_into().map_err(|_| bad(tag))?;
            Ok(WireMsg::Start { seed: u64::from_le_bytes(bytes) })
        }
        TAG_BOARD => {
            if payload.len() != BOARD_CELL_COUNT {
                return Err(bad(tag));
            }
            Ok(WireMsg::Board { cells: payload.to_vec() })
        }
        TAG_ACTIVE => {
            let bytes: [u8; 4] = payload.try_into().map_err(|_| bad(tag))?;
            Ok(WireMsg::Active {
                piece: bytes[0],
                rotation: bytes[1],
                x: bytes[2] as i8,
                y: bytes[3] as i8,
            })
        }
        TAG_GARBAGE => {
            let bytes: [u8; 1] = payload.try_into().map_err(|_| bad(tag))?;
            Ok(WireMsg::Garbage { lines: bytes[0] })
        }
        TAG_SCORE => {
            let bytes: [u8; 8] = payload.try_into().map_err(|_| bad(tag))?;
            Ok(WireMsg::Score {
                points: u32::from_le_bytes(bytes[0..4].try_into().unwrap()),
                level: u32::from_le_bytes(bytes[4..8].try_into().unwrap()),
            })
        }
        TAG_TOP_OUT => {
            if !payload.is_empty() {
                return Err(bad(tag));
            }
            Ok(WireMsg::TopOut)
        }
        TAG_REMATCH_READY => {
            if !payload.is_empty() {
                return Err(bad(tag));
            }
            Ok(WireMsg::RematchReady)
        }
        TAG_PING => {
            if !payload.is_empty() {
                return Err(bad(tag));
            }
            Ok(WireMsg::Ping)
        }
        other => Err(ProtocolError::UnknownTag(other)),
    }
}

/// Encodes `msg` as a length-prefixed frame ready to write to a socket.
pub fn encode_frame(msg: &WireMsg) -> Vec<u8> {
    let body = encode_body(msg);
    debug_assert!(body.len() <= MAX_BODY_LEN);
    let mut frame = Vec::with_capacity(2 + body.len());
    frame.extend_from_slice(&(body.len() as u16).to_le_bytes());
    frame.extend_from_slice(&body);
    frame
}

/// Streaming decoder: returns `Ok(Some((msg, consumed)))` when `buf` starts
/// with a complete frame, `Ok(None)` when more bytes are needed, and an
/// error for malformed frames.
pub fn decode_frame(buf: &[u8]) -> Result<Option<(WireMsg, usize)>, ProtocolError> {
    if buf.len() < 2 {
        return Ok(None);
    }
    let body_len = u16::from_le_bytes([buf[0], buf[1]]) as usize;
    if body_len > MAX_BODY_LEN {
        return Err(ProtocolError::OversizedFrame(body_len));
    }
    if buf.len() < 2 + body_len {
        return Ok(None);
    }
    let msg = decode_body(&buf[2..2 + body_len])?;
    Ok(Some((msg, 2 + body_len)))
}

/// Classic versus garbage table: double = 1, triple = 2, tetris = 4.
/// Garbage rules live here, next to the protocol, so both sides of the
/// wire agree by construction.
pub fn garbage_for_clear(lines: u32) -> u8 {
    match lines {
        2 => 1,
        3 => 2,
        l if l >= 4 => 4,
        _ => 0,
    }
}

/// Sanity bound applied to received garbage: a legitimate client never
/// sends more than a tetris's worth in one message.
pub const MAX_GARBAGE_PER_MESSAGE: u8 = 4;
/// Cap on accumulated unapplied garbage; bounds hostile or buggy peers.
pub const MAX_PENDING_GARBAGE: u32 = 20;

/// Blocking framed write.
pub fn write_msg<W: Write>(writer: &mut W, msg: &WireMsg) -> io::Result<()> {
    writer.write_all(&encode_frame(msg))?;
    writer.flush()
}

/// Blocking framed read. Malformed frames surface as `InvalidData`.
pub fn read_msg<R: Read>(reader: &mut R) -> io::Result<WireMsg> {
    let mut len_bytes = [0u8; 2];
    reader.read_exact(&mut len_bytes)?;
    let body_len = u16::from_le_bytes(len_bytes) as usize;
    if body_len > MAX_BODY_LEN {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            ProtocolError::OversizedFrame(body_len).to_string(),
        ));
    }
    let mut body = vec![0u8; body_len];
    reader.read_exact(&mut body)?;
    decode_body(&body).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all_messages() -> Vec<WireMsg> {
        vec![
            WireMsg::Hello { version: PROTOCOL_VERSION },
            WireMsg::Start { seed: 0xDEAD_BEEF_CAFE_F00D },
            WireMsg::Board { cells: (0..BOARD_CELL_COUNT).map(|i| (i % 9) as u8).collect() },
            WireMsg::Active { piece: 6, rotation: 3, x: -1, y: 21 },
            WireMsg::Garbage { lines: 4 },
            WireMsg::Score { points: 123_456, level: 9 },
            WireMsg::TopOut,
            WireMsg::RematchReady,
            WireMsg::Ping,
        ]
    }

    #[test]
    fn garbage_table_matches_classic_rules() {
        assert_eq!(garbage_for_clear(0), 0);
        assert_eq!(garbage_for_clear(1), 0);
        assert_eq!(garbage_for_clear(2), 1);
        assert_eq!(garbage_for_clear(3), 2);
        assert_eq!(garbage_for_clear(4), 4);
        assert_eq!(garbage_for_clear(5), 4);
    }

    #[test]
    fn frame_roundtrip_all_messages() {
        for msg in all_messages() {
            let frame = encode_frame(&msg);
            let (decoded, consumed) = decode_frame(&frame).unwrap().unwrap();
            assert_eq!(decoded, msg);
            assert_eq!(consumed, frame.len());
        }
    }

    #[test]
    fn decode_handles_partial_and_concatenated_frames() {
        let a = encode_frame(&WireMsg::Garbage { lines: 2 });
        let b = encode_frame(&WireMsg::TopOut);
        let mut stream: Vec<u8> = Vec::new();
        stream.extend_from_slice(&a);
        stream.extend_from_slice(&b);

        // Partial prefix: not enough for the first frame.
        for cut in 0..a.len() {
            assert_eq!(decode_frame(&stream[..cut]).unwrap(), None, "cut at {cut}");
        }
        // Exactly one frame consumed, second left intact.
        let (msg, consumed) = decode_frame(&stream).unwrap().unwrap();
        assert_eq!(msg, WireMsg::Garbage { lines: 2 });
        let (msg2, consumed2) = decode_frame(&stream[consumed..]).unwrap().unwrap();
        assert_eq!(msg2, WireMsg::TopOut);
        assert_eq!(consumed + consumed2, stream.len());
    }

    #[test]
    fn decode_rejects_unknown_tag_and_bad_lengths() {
        // Unknown tag.
        let frame = [1u8, 0, 99];
        assert_eq!(decode_frame(&frame), Err(ProtocolError::UnknownTag(99)));
        // Hello with truncated payload.
        let frame = [2u8, 0, super::TAG_HELLO, 1];
        assert!(matches!(decode_frame(&frame), Err(ProtocolError::BadLength { .. })));
        // Board with wrong cell count.
        let mut frame = vec![3u8, 0, super::TAG_BOARD, 1, 1];
        frame[0] = 3; // body = tag + 2 cells
        assert!(matches!(decode_frame(&frame), Err(ProtocolError::BadLength { .. })));
        // Oversized length prefix.
        let frame = (u16::MAX).to_le_bytes();
        assert!(matches!(decode_frame(&frame), Err(ProtocolError::OversizedFrame(_))));
    }

    #[test]
    fn io_helpers_roundtrip_over_a_buffer() {
        let mut buf: Vec<u8> = Vec::new();
        for msg in all_messages() {
            write_msg(&mut buf, &msg).unwrap();
        }
        let mut cursor = std::io::Cursor::new(buf);
        for expected in all_messages() {
            assert_eq!(read_msg(&mut cursor).unwrap(), expected);
        }
        // Stream exhausted -> UnexpectedEof.
        assert_eq!(
            read_msg(&mut cursor).unwrap_err().kind(),
            std::io::ErrorKind::UnexpectedEof
        );
    }
}
