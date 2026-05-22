use crate::game_config::PieceType;
use rand::rng;
use rand::seq::SliceRandom;

const ALL_PIECES: [PieceType; 7] = [
    PieceType::I,
    PieceType::J,
    PieceType::L,
    PieceType::O,
    PieceType::S,
    PieceType::T,
    PieceType::Z,
];

fn shuffled_bag() -> [PieceType; 7] {
    let mut bag = ALL_PIECES;
    bag.shuffle(&mut rng());
    bag
}

#[derive(Debug)]
pub struct PieceQueue {
    pub queue: Vec<PieceType>,
}

impl Default for PieceQueue {
    fn default() -> Self {
        Self { queue: shuffled_bag().to_vec() }
    }
}

impl PieceQueue {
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
        self.queue.extend_from_slice(&shuffled_bag());
    }

    pub fn peek(&self) -> Option<&PieceType> {
        self.queue.last()
    }
}
