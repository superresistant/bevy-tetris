use crate::game_config::PieceType;
use rand::rngs::StdRng;
use rand::seq::SliceRandom;
use rand::{Rng, SeedableRng};

const ALL_PIECES: [PieceType; 7] = [
    PieceType::I,
    PieceType::J,
    PieceType::L,
    PieceType::O,
    PieceType::S,
    PieceType::T,
    PieceType::Z,
];

#[derive(Debug)]
pub struct PieceQueue {
    pub queue: Vec<PieceType>,
    rng: StdRng,
}

impl Default for PieceQueue {
    fn default() -> Self {
        Self::from_seed(rand::rng().random())
    }
}

impl PieceQueue {
    /// Deterministic queue: two queues built from the same seed yield the
    /// same piece sequence. Versus mode uses this so both players face the
    /// same pieces.
    pub fn from_seed(seed: u64) -> Self {
        let mut new = Self {
            queue: Vec::new(),
            rng: StdRng::seed_from_u64(seed),
        };
        new.refill_queue();
        new
    }

    pub fn next_piece(&mut self) -> PieceType {
        if self.queue.is_empty() {
            self.refill_queue();
        }
        let next = self.queue.pop().expect("queue empty after refill");
        // Keep buffer for UI preview (3 shown + 2 extra).
        if self.queue.len() < 5 {
            self.refill_queue();
        }
        next
    }

    fn refill_queue(&mut self) {
        let mut bag = ALL_PIECES;
        bag.shuffle(&mut self.rng);
        self.queue.extend_from_slice(&bag);
    }

    pub fn peek(&self) -> Option<&PieceType> {
        self.queue.last()
    }
}
