use std::collections::HashSet;
use tetris_core::piece_queue::PieceQueue;

#[test]
fn next_piece_refills_before_running_dry() {
    let mut queue = PieceQueue::from_seed(1);
    for _ in 0..30 {
        queue.next_piece();
        assert!(queue.upcoming().count() >= 6);
    }
}

/// Every 7 consecutive pieces from the start form one complete bag.
#[test]
fn every_seven_pieces_form_a_bag() {
    let mut queue = PieceQueue::from_seed(7);
    for _ in 0..200 {
        let bag: HashSet<_> = (0..7).map(|_| queue.next_piece()).collect();
        assert_eq!(bag.len(), 7);
    }
}

#[test]
fn seeded_queues_are_deterministic() {
    let mut a = PieceQueue::from_seed(42);
    let mut b = PieceQueue::from_seed(42);
    let mut c = PieceQueue::from_seed(43);
    let seq_a: Vec<_> = (0..70).map(|_| a.next_piece()).collect();
    let seq_b: Vec<_> = (0..70).map(|_| b.next_piece()).collect();
    let seq_c: Vec<_> = (0..70).map(|_| c.next_piece()).collect();
    assert_eq!(seq_a, seq_b, "same seed must give the same piece sequence");
    assert_ne!(seq_a, seq_c, "different seeds should diverge");
}
