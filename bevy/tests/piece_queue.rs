use std::collections::HashSet;
use tetris_core::piece_queue::PieceQueue;

#[test]
fn piece_queue_produces_unique_bag() {
    let queue = PieceQueue::default();
    let mut seen = HashSet::new();
    for piece in queue.queue.iter() {
        seen.insert(*piece);
    }
    assert_eq!(seen.len(), 7);
}

#[test]
fn next_piece_refills_before_running_dry() {
    let mut queue = PieceQueue::default();
    // Drain enough pieces to force at least one refill (more than 7).
    for _ in 0..30 {
        let _ = queue.next_piece();
        // Preview must always have something to show.
        assert!(queue.peek().is_some(), "queue ran dry, preview would be empty");
    }
}

/// Over many bags every piece type appears, and the distribution stays
/// close to uniform. We do not assert exact equality because the queue
/// refills before fully draining (to keep previews populated), so bag
/// boundaries overlap across `next_piece` calls.
#[test]
fn many_bags_stay_roughly_balanced() {
    use tetris_core::game_config::PieceType;
    let mut queue = PieceQueue::default();
    let mut counts = std::collections::HashMap::new();
    const ROUNDS: u32 = 7 * 200;
    for _ in 0..ROUNDS {
        *counts.entry(queue.next_piece()).or_insert(0u32) += 1;
    }
    let expected = ROUNDS / 7;
    let tolerance = expected / 5; // 20%
    for kind in [
        PieceType::I,
        PieceType::J,
        PieceType::L,
        PieceType::O,
        PieceType::S,
        PieceType::T,
        PieceType::Z,
    ] {
        let c = counts.get(&kind).copied().unwrap_or(0);
        assert!(
            c.abs_diff(expected) <= tolerance,
            "piece {kind:?} count {c} is too far from expected {expected}"
        );
    }
}
