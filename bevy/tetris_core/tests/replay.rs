//! Pinned fixed-seed replay: `replay_seed.json` holds a seed, run-length
//! encoded per-tick inputs, timed incoming garbage, and the expected final
//! state. Any rules change that alters it is a behaviour change; other
//! ports replay the same file to prove they match this engine.
//!
//! Regenerate (only for intended rule changes):
//! `cargo test -p tetris_core --test replay -- --ignored regenerate`

use serde_json::{Value, json};
use tetris_core::engine::{Game, InputFrame};
use tetris_core::game_config::{GRID_HEIGHT_CELLS, GRID_WIDTH_CELLS};

const FIXTURE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/replay_seed.json");
const SEED: u64 = 20_261_019;
const PIECES: u32 = 160;

fn board_rows(game: &Game) -> Vec<String> {
    (0..GRID_HEIGHT_CELLS)
        .rev()
        .map(|y| {
            (0..GRID_WIDTH_CELLS)
                .map(|x| match game.board().cells[(y * GRID_WIDTH_CELLS + x) as usize] {
                    None => '.',
                    Some(i) => char::from(b'0' + i),
                })
                .collect()
        })
        .collect()
}

fn summary(game: &Game) -> Value {
    json!({
        "ticks": game.tick(),
        "pieces": game.pieces(),
        "score": game.score(),
        "lines": game.lines(),
        "level": game.level(),
        "game_over": game.is_game_over(),
        "board_top_down": board_rows(game),
    })
}

#[test]
fn pinned_replay_matches() {
    let fixture: Value =
        serde_json::from_str(&std::fs::read_to_string(FIXTURE).expect("fixture")).unwrap();
    let mut game = Game::new(fixture["seed"].as_u64().unwrap());
    let mut garbage = fixture["garbage"].as_array().unwrap().iter().peekable();
    for run in fixture["inputs"].as_array().unwrap() {
        let (count, mask) = (run[0].as_u64().unwrap(), run[1].as_u64().unwrap() as u8);
        for _ in 0..count {
            while let Some(g) = garbage.peek() {
                if g[0].as_u64().unwrap() != game.tick() {
                    break;
                }
                game.queue_garbage(g[1].as_u64().unwrap() as u32);
                garbage.next();
            }
            game.step(InputFrame(mask));
        }
    }
    assert_eq!(summary(&game), fixture["expected"]);
}

/// Greedy placement bot: tries every hold/rotation/column plan on a clone,
/// keeps the best board, and records the exact frames it pressed.
struct Recorder {
    game: Game,
    frames: Vec<u8>,
    garbage: Vec<(u64, u32)>,
}

impl Recorder {
    fn press(&mut self, mask: u8) {
        self.game.step(InputFrame(mask));
        self.frames.push(mask);
    }

    fn tap(&mut self, mask: u8) {
        self.press(mask);
        self.press(0);
    }

    fn run_plan(&mut self, hold: bool, rot: u8, target_x: i32, soft_ticks: u32) {
        let pieces = self.game.pieces();
        if hold {
            self.tap(InputFrame::HOLD);
        }
        match rot {
            1 => self.tap(InputFrame::ROTATE_CW),
            2 => self.tap(InputFrame::ROTATE_180),
            3 => self.tap(InputFrame::ROTATE_CCW),
            _ => {}
        }
        let Some(x) = self.game.active().map(|a| a.x) else { return };
        let dx = target_x - x;
        let bit = if dx < 0 { InputFrame::LEFT } else { InputFrame::RIGHT };
        if dx.abs() >= 3 {
            // Hold the key: one shift, DAS charge, then ARR repeats.
            let mut guard = 0;
            while self.game.active().is_some_and(|a| a.x != target_x) && guard < 40 {
                self.press(bit);
                guard += 1;
            }
            self.press(0);
        } else {
            for _ in 0..dx.abs() {
                self.tap(bit);
            }
        }
        for _ in 0..soft_ticks {
            if self.game.pieces() != pieces || self.game.is_game_over() {
                return;
            }
            self.press(InputFrame::SOFT_DROP);
        }
        if self.game.pieces() == pieces && !self.game.is_game_over() {
            self.tap(InputFrame::HARD_DROP);
        }
    }
}

fn evaluate(game: &Game, lines_before: u32) -> f64 {
    if game.is_game_over() {
        return f64::NEG_INFINITY;
    }
    let mut heights = [0i32; GRID_WIDTH_CELLS as usize];
    let mut holes = 0;
    for x in 0..GRID_WIDTH_CELLS {
        let mut seen = false;
        for y in (0..GRID_HEIGHT_CELLS).rev() {
            let filled = game.board().is_cell_occupied(x, y);
            if filled && !seen {
                heights[x as usize] = y + 1;
                seen = true;
            } else if !filled && seen {
                holes += 1;
            }
        }
    }
    let aggregate: i32 = heights.iter().sum();
    let bumpiness: i32 = heights.windows(2).map(|w| (w[0] - w[1]).abs()).sum();
    let lines = (game.lines() - lines_before) as f64;
    -0.51 * aggregate as f64 + 0.76 * lines - 0.36 * holes as f64 - 0.18 * bumpiness as f64
}

#[test]
#[ignore]
fn regenerate() {
    let mut rec = Recorder { game: Game::new(SEED), frames: Vec::new(), garbage: Vec::new() };
    while rec.game.pieces() < PIECES && !rec.game.is_game_over() {
        let n = rec.game.pieces();
        if n % 11 == 5 {
            let lines = 1 + n % 4;
            rec.garbage.push((rec.game.tick(), lines));
            rec.game.queue_garbage(lines);
        }
        let mut best = None;
        for hold in [false, true] {
            for rot in 0..4 {
                for x in -2..GRID_WIDTH_CELLS {
                    let soft = (n % 3) * 2;
                    let mut trial = Recorder {
                        game: rec.game.clone(),
                        frames: Vec::new(),
                        garbage: Vec::new(),
                    };
                    trial.run_plan(hold, rot, x, soft);
                    if trial.game.active().is_some_and(|_| trial.game.pieces() == n) {
                        continue;
                    }
                    let score = evaluate(&trial.game, rec.game.lines());
                    if best.as_ref().is_none_or(|(s, _)| score > *s) {
                        best = Some((score, (hold, rot, x, soft)));
                    }
                }
            }
        }
        let (_, (hold, rot, x, soft)) = best.expect("some plan");
        rec.run_plan(hold, rot, x, soft);
    }

    let mut runs: Vec<(u64, u8)> = Vec::new();
    for &f in &rec.frames {
        match runs.last_mut() {
            Some((count, mask)) if *mask == f => *count += 1,
            _ => runs.push((1, f)),
        }
    }
    let fixture = json!({
        "format": "seed: Game::new seed. inputs: [count, mask] runs, one mask per tick, \
                   bits 0 left, 1 right, 2 soft drop, 3 hard drop, 4 rotate cw, 5 rotate ccw, \
                   6 rotate 180, 7 hold. garbage: [tick, lines], queued when tick() equals tick, \
                   before that step. expected: final state; board rows top first, '.' empty, \
                   digit = palette index (1-7 I J L O S T Z, 8 garbage).",
        "seed": SEED,
        "inputs": runs.iter().map(|(c, m)| json!([c, m])).collect::<Vec<_>>(),
        "garbage": rec.garbage.iter().map(|(t, l)| json!([t, l])).collect::<Vec<_>>(),
        "expected": summary(&rec.game),
    });
    std::fs::write(FIXTURE, serde_json::to_string_pretty(&fixture).unwrap() + "\n").unwrap();
    println!("{}", serde_json::to_string_pretty(&fixture["expected"]).unwrap());
}
