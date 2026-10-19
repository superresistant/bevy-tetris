use crate::game_config::PieceType;
use crate::rng::{SplitMix64, entropy_seed};

const ALL_PIECES: [PieceType; 7] = [
    PieceType::I,
    PieceType::J,
    PieceType::L,
    PieceType::O,
    PieceType::S,
    PieceType::T,
    PieceType::Z,
];

/// 7-bag randomizer. The next piece is at the *end* of `queue`.
#[derive(Debug, Clone)]
pub struct PieceQueue {
    pub queue: Vec<PieceType>,
    rng: SplitMix64,
}

impl Default for PieceQueue {
    fn default() -> Self {
        Self::from_seed(entropy_seed())
    }
}

impl PieceQueue {
    /// Deterministic queue: two queues built from the same seed yield the
    /// same piece sequence (versus mode, replays, cross-port tests).
    pub fn from_seed(seed: u64) -> Self {
        let mut new = Self { queue: Vec::new(), rng: SplitMix64::new(seed) };
        new.refill_queue();
        new
    }

    pub fn next_piece(&mut self) -> PieceType {
        if self.queue.is_empty() {
            self.refill_queue();
        }
        let next = self.queue.pop().expect("queue empty after refill");
        // Keep a buffer for the preview (5 shown).
        if self.queue.len() < 6 {
            self.refill_queue();
        }
        next
    }

    /// Fisher-Yates shuffle of a fresh bag, inserted *behind* the pieces
    /// already queued (the queue pops from the end).
    fn refill_queue(&mut self) {
        let mut bag = ALL_PIECES;
        for i in (1..bag.len()).rev() {
            let j = self.rng.below(i as u32 + 1) as usize;
            bag.swap(i, j);
        }
        let mut refilled = bag.to_vec();
        refilled.extend_from_slice(&self.queue);
        self.queue = refilled;
    }

    pub fn peek(&self) -> Option<&PieceType> {
        self.queue.last()
    }

    /// Upcoming pieces, next first.
    pub fn upcoming(&self) -> impl Iterator<Item = PieceType> + '_ {
        self.queue.iter().rev().copied()
    }
}
