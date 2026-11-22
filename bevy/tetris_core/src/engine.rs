//! Deterministic Tetris rules at a fixed 60 Hz tick.
//!
//! `Game::step(InputFrame)` advances exactly one tick; the same seed and the
//! same input frames always produce the same game, on any frame rate and in
//! any port. Frontends only draw `Game` state and react to `GameEvent`s.
//!
//! Coordinates: x = column (0 left), y = row (0 bottom, up is +y). A piece
//! is its SRS rotation box; `Active::x/y` is the box's bottom-left cell.

use crate::board::Playfield;
use crate::game_config::{
    GRID_HEIGHT_CELLS, GRID_WIDTH_CELLS, PieceType, VISIBLE_GRID_HEIGHT_CELLS,
};
use crate::piece_queue::PieceQueue;
use crate::rng::SplitMix64;

pub const TICKS_PER_SECOND: u32 = 60;
pub const LOCK_DELAY_TICKS: u32 = 30;
pub const MAX_LOCK_RESETS: u32 = 15;
pub const DAS_TICKS: u32 = 8;
pub const ARR_TICKS: u32 = 1;
/// Soft drop is fast far from the landing spot and slows down near it, so
/// the player can stop at a height and slide the piece sideways.
pub const SOFT_DROP_FAST_TICKS_PER_CELL: u32 = 1;
pub const SOFT_DROP_SLOW_TICKS_PER_CELL: u32 = 4;
/// Distance to the landing spot (cells) at or below which soft drop is slow.
pub const SOFT_DROP_SLOW_ZONE: u32 = 4;
pub const LINES_PER_LEVEL: u32 = 10;
/// Cap on queued incoming garbage; more than a board's height is lethal anyway.
pub const MAX_PENDING_GARBAGE: u32 = 40;
/// Garbage-hole RNG stream is derived from the game seed with this salt.
const GARBAGE_SEED_SALT: u64 = 0x6A09_E667_F3BC_C908;

/// Ticks between gravity steps: 60 at level 0, 3 fewer per level, floor 6
/// (= the old 1.0 s - 0.05 s/level, floor 0.1 s).
pub fn gravity_ticks(level: u32) -> u32 {
    60u32.saturating_sub(level.saturating_mul(3)).max(6)
}

/// Buttons held during one tick. Press-triggered actions (hard drop,
/// rotations, hold) fire on the tick their bit goes from 0 to 1.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct InputFrame(pub u8);

impl InputFrame {
    pub const LEFT: u8 = 1 << 0;
    pub const RIGHT: u8 = 1 << 1;
    pub const SOFT_DROP: u8 = 1 << 2;
    pub const HARD_DROP: u8 = 1 << 3;
    pub const ROTATE_CW: u8 = 1 << 4;
    pub const ROTATE_CCW: u8 = 1 << 5;
    pub const ROTATE_180: u8 = 1 << 6;
    pub const HOLD: u8 = 1 << 7;

    pub fn has(self, bit: u8) -> bool {
        self.0 & bit != 0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spin {
    None,
    Mini,
    Full,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClearInfo {
    pub lines: u32,
    /// Board rows (pre-clear indices) that were removed.
    pub rows: Vec<i32>,
    pub spin: Spin,
    /// Back-to-back bonus applied to this clear.
    pub b2b: bool,
    /// Consecutive difficult clears (tetris / T-spin) including this one;
    /// 0 when this clear is not difficult.
    pub streak: u32,
    /// Consecutive clears minus one (0 = first clear of a chain).
    pub combo: u32,
    pub perfect: bool,
    pub points: u32,
    /// Ticks between the piece's spawn and its lock.
    pub piece_ticks: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TopOut {
    /// A new piece overlaps the stack.
    BlockOut,
    /// A piece locked entirely above the visible board.
    LockOut,
    /// Incoming garbage pushed blocks off the top.
    GarbageOut,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GameEvent {
    Spawned {
        kind: PieceType,
    },
    Shifted,
    Rotated,
    /// Gravity or soft drop moved the piece down `cells` rows from `from_y`.
    Fell {
        from_y: i32,
        cells: u32,
    },
    HardDropped {
        from_y: i32,
        cells: u32,
    },
    Held,
    Locked {
        kind: PieceType,
        cells: [(i32, i32); 4],
    },
    /// Line clear, or a T-spin without lines.
    Cleared(ClearInfo),
    LevelUp {
        level: u32,
    },
    /// Garbage owed to the opponent after offsetting pending garbage.
    Attack {
        lines: u32,
    },
    GarbageInserted {
        lines: u32,
    },
    GameOver {
        reason: TopOut,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Active {
    pub kind: PieceType,
    /// 0 = spawn, 1 = R, 2 = 180, 3 = L.
    pub rot: u8,
    pub x: i32,
    pub y: i32,
    lowest_y: i32,
    lock_ticks: u32,
    resets: u32,
    /// `Some(tst_kick)` when the last successful action was a rotation;
    /// `true` when it used the fifth SRS kick (upgrades mini to full).
    last_rotation: Option<bool>,
    spawn_tick: u64,
}

impl Active {
    pub fn cells(&self) -> [(i32, i32); 4] {
        shape(self.kind, self.rot).map(|(cx, cy)| (self.x + cx, self.y + cy))
    }
}

/// Rotation-box size and spawn-state cells (box-local, y up).
fn spawn_shape(kind: PieceType) -> (i32, [(i32, i32); 4]) {
    use PieceType::*;
    match kind {
        I => (4, [(0, 2), (1, 2), (2, 2), (3, 2)]),
        J => (3, [(0, 2), (0, 1), (1, 1), (2, 1)]),
        L => (3, [(2, 2), (0, 1), (1, 1), (2, 1)]),
        O => (2, [(0, 0), (1, 0), (0, 1), (1, 1)]),
        S => (3, [(1, 2), (2, 2), (0, 1), (1, 1)]),
        T => (3, [(1, 2), (0, 1), (1, 1), (2, 1)]),
        Z => (3, [(0, 2), (1, 2), (1, 1), (2, 1)]),
    }
}

/// Box-local cells of `kind` in rotation state `rot` (clockwise turns).
pub fn shape(kind: PieceType, rot: u8) -> [(i32, i32); 4] {
    let (n, mut cells) = spawn_shape(kind);
    for _ in 0..rot % 4 {
        for c in cells.iter_mut() {
            *c = (c.1, n - 1 - c.0);
        }
    }
    cells
}

/// Spawn box origin: pieces appear in the top two visible rows, columns 3-5
/// (I: 3-6, O: 4-5).
pub fn spawn_origin(kind: PieceType) -> (i32, i32) {
    let top = VISIBLE_GRID_HEIGHT_CELLS - 1;
    match kind {
        PieceType::O => (4, top - 1),
        _ => (3, top - 2),
    }
}

type Kicks = [(i32, i32); 5];

/// JLSTZ per-state offsets; kick = offset[from] - offset[to] (SRS).
const JLSTZ_OFFSETS: [Kicks; 4] = [
    [(0, 0); 5],
    [(0, 0), (1, 0), (1, -1), (0, 2), (1, 2)],
    [(0, 0); 5],
    [(0, 0), (-1, 0), (-1, -1), (0, 2), (-1, 2)],
];

fn i_kicks(from: u8, to: u8) -> Kicks {
    match (from, to) {
        (0, 1) | (3, 2) => [(0, 0), (-2, 0), (1, 0), (-2, -1), (1, 2)],
        (1, 0) | (2, 3) => [(0, 0), (2, 0), (-1, 0), (2, 1), (-1, -2)],
        (1, 2) | (0, 3) => [(0, 0), (-1, 0), (2, 0), (-1, 2), (2, -1)],
        (2, 1) | (3, 0) => [(0, 0), (1, 0), (-2, 0), (1, -2), (-2, 1)],
        _ => [(0, 0); 5],
    }
}

/// 180-degree kicks: not part of SRS; a small symmetric table.
const KICKS_180: Kicks = [(0, 0), (0, 1), (1, 0), (-1, 0), (0, -1)];

fn kicks(kind: PieceType, from: u8, to: u8) -> Kicks {
    if (to + 4 - from) % 4 == 2 {
        return KICKS_180;
    }
    if kind == PieceType::I {
        return i_kicks(from, to);
    }
    let (a, b) = (JLSTZ_OFFSETS[from as usize], JLSTZ_OFFSETS[to as usize]);
    std::array::from_fn(|i| (a[i].0 - b[i].0, a[i].1 - b[i].1))
}

/// Back-to-back score multiplier in halves: x1, then +0.5 per consecutive
/// difficult clear (x1.5, x2, x2.5 ...), capped at x4.
pub fn b2b_multiplier_halves(streak: u32) -> u32 {
    2 + streak.saturating_sub(1).min(6)
}

/// Guideline combo garbage, indexed by combo count (capped at the end).
const COMBO_GARBAGE: [u32; 12] = [0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 4, 5];

#[derive(Debug, Clone)]
pub struct Game {
    board: Playfield,
    queue: PieceQueue,
    garbage_rng: SplitMix64,
    active: Option<Active>,
    hold: Option<PieceType>,
    can_hold: bool,
    prev_input: InputFrame,
    /// Auto-shift direction and ticks it has been held.
    das: Option<(i32, u32)>,
    gravity_counter: u32,
    score: u32,
    lines: u32,
    level: u32,
    /// -1 when no chain is running.
    combo: i32,
    b2b_streak: u32,
    pending_garbage: u32,
    tick: u64,
    pieces: u32,
    game_over: bool,
}

impl Game {
    pub fn new(seed: u64) -> Self {
        let mut game = Self {
            board: Playfield::default(),
            queue: PieceQueue::from_seed(seed),
            garbage_rng: SplitMix64::new(seed ^ GARBAGE_SEED_SALT),
            active: None,
            hold: None,
            can_hold: true,
            prev_input: InputFrame::default(),
            das: None,
            gravity_counter: 0,
            score: 0,
            lines: 0,
            level: 0,
            combo: -1,
            b2b_streak: 0,
            pending_garbage: 0,
            tick: 0,
            pieces: 0,
            game_over: false,
        };
        let first = game.queue.next_piece();
        game.spawn(first, &mut Vec::new());
        game
    }

    pub fn board(&self) -> &Playfield {
        &self.board
    }
    pub fn active(&self) -> Option<&Active> {
        self.active.as_ref()
    }
    pub fn hold_piece(&self) -> Option<PieceType> {
        self.hold
    }
    pub fn can_hold(&self) -> bool {
        self.can_hold
    }
    pub fn upcoming(&self) -> impl Iterator<Item = PieceType> + '_ {
        self.queue.upcoming()
    }
    pub fn score(&self) -> u32 {
        self.score
    }
    pub fn lines(&self) -> u32 {
        self.lines
    }
    /// 0-based; displayed as `level + 1`.
    pub fn level(&self) -> u32 {
        self.level
    }
    /// Current chain length minus one, `None` outside a chain.
    pub fn combo(&self) -> Option<u32> {
        u32::try_from(self.combo).ok()
    }
    pub fn back_to_back(&self) -> bool {
        self.b2b_streak > 0
    }
    pub fn pending_garbage(&self) -> u32 {
        self.pending_garbage
    }
    pub fn tick(&self) -> u64 {
        self.tick
    }
    /// Pieces locked so far.
    pub fn pieces(&self) -> u32 {
        self.pieces
    }
    pub fn is_game_over(&self) -> bool {
        self.game_over
    }

    /// Row where the active piece would land (box origin y).
    pub fn ghost_y(&self) -> Option<i32> {
        let a = self.active?;
        Some(a.y - self.drop_distance(&a) as i32)
    }

    /// Queues incoming versus garbage; it enters on the next lock that
    /// clears no lines, after own clears have offset it.
    pub fn queue_garbage(&mut self, lines: u32) {
        self.pending_garbage = (self.pending_garbage + lines).min(MAX_PENDING_GARBAGE);
    }

    pub fn step(&mut self, input: InputFrame) -> Vec<GameEvent> {
        let mut events = Vec::new();
        if self.game_over {
            return events;
        }
        self.tick += 1;
        let pressed = InputFrame(input.0 & !self.prev_input.0);
        self.prev_input = input;

        if pressed.has(InputFrame::HOLD) {
            self.try_hold(&mut events);
            if self.game_over {
                return events;
            }
        }
        for (bit, turn) in
            [(InputFrame::ROTATE_CW, 1), (InputFrame::ROTATE_CCW, 3), (InputFrame::ROTATE_180, 2)]
        {
            if pressed.has(bit) {
                self.rotate(turn, &mut events);
            }
        }
        self.auto_shift(input, pressed, &mut events);

        if pressed.has(InputFrame::HARD_DROP) {
            self.hard_drop(&mut events);
            return events;
        }
        self.fall(input.has(InputFrame::SOFT_DROP), &mut events);

        let Some(a) = self.active else { return events };
        if self.fits(a.kind, a.rot, a.x, a.y - 1) {
            return events;
        }
        let a = self.active.as_mut().expect("active piece");
        a.lock_ticks += 1;
        if a.lock_ticks >= LOCK_DELAY_TICKS {
            self.lock(&mut events);
        }
        events
    }

    fn fits(&self, kind: PieceType, rot: u8, x: i32, y: i32) -> bool {
        shape(kind, rot).iter().all(|&(cx, cy)| {
            let (px, py) = (x + cx, y + cy);
            (0..GRID_WIDTH_CELLS).contains(&px)
                && (0..GRID_HEIGHT_CELLS).contains(&py)
                && !self.board.is_cell_occupied(px, py)
        })
    }

    fn drop_distance(&self, a: &Active) -> u32 {
        let mut d = 0;
        while self.fits(a.kind, a.rot, a.x, a.y - d as i32 - 1) {
            d += 1;
        }
        d
    }

    fn spawn(&mut self, kind: PieceType, events: &mut Vec<GameEvent>) {
        let (x, y) = spawn_origin(kind);
        self.gravity_counter = 0;
        if !self.fits(kind, 0, x, y) {
            self.active = None;
            self.top_out(TopOut::BlockOut, events);
            return;
        }
        self.active = Some(Active {
            kind,
            rot: 0,
            x,
            y,
            lowest_y: y,
            lock_ticks: 0,
            resets: 0,
            last_rotation: None,
            spawn_tick: self.tick,
        });
        events.push(GameEvent::Spawned { kind });
    }

    fn top_out(&mut self, reason: TopOut, events: &mut Vec<GameEvent>) {
        self.game_over = true;
        events.push(GameEvent::GameOver { reason });
    }

    fn try_hold(&mut self, events: &mut Vec<GameEvent>) {
        let Some(a) = self.active else { return };
        if !self.can_hold {
            return;
        }
        let next = self.hold.replace(a.kind).unwrap_or_else(|| self.queue.next_piece());
        self.can_hold = false;
        events.push(GameEvent::Held);
        self.spawn(next, events);
    }

    /// Successful shift or rotation while grounded resets the lock timer,
    /// at most `MAX_LOCK_RESETS` times per lowest row reached.
    fn after_move(&mut self, was_grounded: bool) {
        let a = self.active.as_mut().expect("active piece");
        if was_grounded && a.resets < MAX_LOCK_RESETS {
            a.lock_ticks = 0;
            a.resets += 1;
        }
    }

    fn grounded(&self, a: &Active) -> bool {
        !self.fits(a.kind, a.rot, a.x, a.y - 1)
    }

    fn rotate(&mut self, turn: u8, events: &mut Vec<GameEvent>) {
        let Some(a) = self.active else { return };
        if a.kind == PieceType::O {
            return;
        }
        let to = (a.rot + turn) % 4;
        let was_grounded = self.grounded(&a);
        for (i, (dx, dy)) in kicks(a.kind, a.rot, to).into_iter().enumerate() {
            if self.fits(a.kind, to, a.x + dx, a.y + dy) {
                let p = self.active.as_mut().expect("active piece");
                p.rot = to;
                p.x += dx;
                p.y += dy;
                p.last_rotation = Some(turn != 2 && i == 4);
                self.after_move(was_grounded);
                events.push(GameEvent::Rotated);
                return;
            }
        }
    }

    fn shift(&mut self, dir: i32, events: &mut Vec<GameEvent>) {
        let Some(a) = self.active else { return };
        if !self.fits(a.kind, a.rot, a.x + dir, a.y) {
            return;
        }
        let was_grounded = self.grounded(&a);
        let p = self.active.as_mut().expect("active piece");
        p.x += dir;
        p.last_rotation = None;
        self.after_move(was_grounded);
        events.push(GameEvent::Shifted);
    }

    /// DAS: a new press shifts once and starts charging; after `DAS_TICKS`
    /// the piece repeats every `ARR_TICKS`. The most recent direction wins;
    /// releasing it hands over to the other key if still held.
    fn auto_shift(&mut self, input: InputFrame, pressed: InputFrame, events: &mut Vec<GameEvent>) {
        let held = |d: i32| input.has(if d < 0 { InputFrame::LEFT } else { InputFrame::RIGHT });
        let new_dir = if pressed.has(InputFrame::LEFT) {
            Some(-1)
        } else if pressed.has(InputFrame::RIGHT) {
            Some(1)
        } else {
            None
        };
        if let Some(d) = new_dir {
            self.das = Some((d, 0));
            self.shift(d, events);
            return;
        }
        match self.das {
            Some((d, ticks)) if held(d) => {
                let ticks = ticks + 1;
                self.das = Some((d, ticks));
                if ticks >= DAS_TICKS && (ticks - DAS_TICKS).is_multiple_of(ARR_TICKS) {
                    self.shift(d, events);
                }
            }
            Some((d, _)) if held(-d) => {
                self.das = Some((-d, 0));
                self.shift(-d, events);
            }
            _ => self.das = None,
        }
    }

    fn move_down(&mut self, max: u32) -> u32 {
        let Some(a) = self.active else { return 0 };
        let cells = self.drop_distance(&a).min(max);
        if cells > 0 {
            let p = self.active.as_mut().expect("active piece");
            p.y -= cells as i32;
            p.last_rotation = None;
            if p.y < p.lowest_y {
                p.lowest_y = p.y;
                p.resets = 0;
                p.lock_ticks = 0;
            }
        }
        cells
    }

    fn fall(&mut self, soft: bool, events: &mut Vec<GameEvent>) {
        let Some(a) = self.active else { return };
        let period = if soft {
            let soft_period = if self.drop_distance(&a) > SOFT_DROP_SLOW_ZONE {
                SOFT_DROP_FAST_TICKS_PER_CELL
            } else {
                SOFT_DROP_SLOW_TICKS_PER_CELL
            };
            gravity_ticks(self.level).min(soft_period)
        } else {
            gravity_ticks(self.level)
        };
        self.gravity_counter += 1;
        if self.gravity_counter < period {
            return;
        }
        self.gravity_counter = 0;
        let cells = self.move_down(1);
        if soft {
            self.score += cells;
        }
        if cells > 0 {
            events.push(GameEvent::Fell { from_y: a.y, cells });
        }
    }

    fn hard_drop(&mut self, events: &mut Vec<GameEvent>) {
        let Some(a) = self.active else { return };
        let cells = self.move_down(u32::MAX);
        self.score += 2 * cells;
        events.push(GameEvent::HardDropped { from_y: a.y, cells });
        self.lock(events);
    }

    fn corner_occupied(&self, x: i32, y: i32) -> bool {
        !(0..GRID_WIDTH_CELLS).contains(&x) || y < 0 || self.board.is_cell_occupied(x, y)
    }

    /// 3-corner rule; mini unless both front corners are filled or the
    /// rotation used the fifth SRS kick.
    fn spin(&self, a: &Active) -> Spin {
        let (PieceType::T, Some(tst_kick)) = (a.kind, a.last_rotation) else {
            return Spin::None;
        };
        let occ = |(cx, cy): (i32, i32)| self.corner_occupied(a.x + cx, a.y + cy);
        let corners = [(0, 0), (2, 0), (0, 2), (2, 2)];
        if corners.into_iter().filter(|&c| occ(c)).count() < 3 {
            return Spin::None;
        }
        let front = match a.rot {
            0 => [(0, 2), (2, 2)],
            1 => [(2, 2), (2, 0)],
            2 => [(0, 0), (2, 0)],
            _ => [(0, 0), (0, 2)],
        };
        if tst_kick || front.into_iter().all(occ) { Spin::Full } else { Spin::Mini }
    }

    fn lock(&mut self, events: &mut Vec<GameEvent>) {
        let Some(a) = self.active.take() else { return };
        let spin = self.spin(&a);
        let cells = a.cells();
        for &(x, y) in &cells {
            self.board.set_cell(x, y, a.kind.palette_index());
        }
        self.pieces += 1;
        events.push(GameEvent::Locked { kind: a.kind, cells });
        let lock_out = cells.iter().all(|&(_, y)| y >= VISIBLE_GRID_HEIGHT_CELLS);

        let (n, rows) = self.board.check_and_clear_lines_with_indices();
        let rows: Vec<i32> = rows.into_iter().map(|r| r as i32).collect();
        let perfect = n > 0 && self.board.cells.iter().all(Option::is_none);
        let level_mult = self.level + 1;

        let base = match (spin, n) {
            (Spin::None, 1) => 100,
            (Spin::None, 2) => 300,
            (Spin::None, 3) => 500,
            (Spin::None, 4) => 800,
            (Spin::Mini, 0) => 100,
            (Spin::Mini, 1) => 200,
            (Spin::Mini, 2) => 400,
            (Spin::Full, 0) => 400,
            (Spin::Full, 1) => 800,
            (Spin::Full, 2) => 1200,
            (Spin::Full, 3) => 1600,
            _ => 0,
        };
        let difficult = n == 4 || (n > 0 && spin != Spin::None);
        if n > 0 {
            self.b2b_streak = if difficult { self.b2b_streak + 1 } else { 0 };
            self.combo += 1;
        } else {
            self.combo = -1;
        }
        let combo = self.combo.max(0) as u32;
        let streak = if n > 0 && difficult { self.b2b_streak } else { 0 };
        let b2b = streak >= 2;
        let mut points = base * b2b_multiplier_halves(streak) / 2;
        if n > 0 {
            points += 50 * combo;
        }
        if perfect {
            points += match n {
                1 => 800,
                2 => 1200,
                3 => 1800,
                _ if b2b => 3200,
                _ => 2000,
            };
        }
        let points = points * level_mult;
        self.score += points;

        if n > 0 || spin != Spin::None {
            events.push(GameEvent::Cleared(ClearInfo {
                lines: n,
                rows,
                spin,
                b2b,
                streak,
                combo,
                perfect,
                points,
                piece_ticks: (self.tick - a.spawn_tick) as u32,
            }));
        }

        if n > 0 {
            let attack = match (spin, n) {
                (Spin::None, 2) | (Spin::Mini, 2) => 1,
                (Spin::None, 3) | (Spin::Full, 1) => 2,
                (Spin::None, 4) | (Spin::Full, 2) => 4,
                (Spin::Full, 3) => 6,
                _ => 0,
            } + u32::from(b2b)
                + COMBO_GARBAGE[(combo as usize).min(COMBO_GARBAGE.len() - 1)]
                + if perfect { 10 } else { 0 };
            let cancelled = attack.min(self.pending_garbage);
            self.pending_garbage -= cancelled;
            if attack > cancelled {
                events.push(GameEvent::Attack { lines: attack - cancelled });
            }
            self.lines += n;
            let level = self.lines / LINES_PER_LEVEL;
            if level > self.level {
                self.level = level;
                events.push(GameEvent::LevelUp { level });
            }
        } else if self.pending_garbage > 0 {
            let count = std::mem::take(&mut self.pending_garbage);
            let w = GRID_WIDTH_CELLS as usize;
            let overflow_rows = (count as usize).min(GRID_HEIGHT_CELLS as usize);
            let top_start = self.board.cells.len() - overflow_rows * w;
            let overflow = self.board.cells[top_start..].iter().any(Option::is_some);
            let hole = self.garbage_rng.below(GRID_WIDTH_CELLS as u32) as i32;
            self.board.insert_garbage_rows(count, hole);
            events.push(GameEvent::GarbageInserted { lines: count });
            if overflow {
                self.top_out(TopOut::GarbageOut, events);
                return;
            }
        }

        if lock_out {
            self.top_out(TopOut::LockOut, events);
            return;
        }
        self.can_hold = true;
        let next = self.queue.next_piece();
        self.spawn(next, events);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use PieceType::*;

    const IDLE: InputFrame = InputFrame(0);

    fn tap(game: &mut Game, bit: u8) -> Vec<GameEvent> {
        let mut ev = game.step(InputFrame(bit));
        ev.extend(game.step(IDLE));
        ev
    }

    /// Game whose active piece is replaced by `kind` at spawn.
    fn with_piece(kind: PieceType) -> Game {
        let mut g = Game::new(1);
        g.set_active(kind);
        g
    }

    impl Game {
        fn set_active(&mut self, kind: PieceType) {
            let (x, y) = spawn_origin(kind);
            let a = self.active.as_mut().unwrap();
            a.kind = kind;
            a.rot = 0;
            a.x = x;
            a.y = y;
            a.lowest_y = y;
        }
        fn place(&mut self, x: i32, y: i32, rot: u8) {
            let a = self.active.as_mut().unwrap();
            a.x = x;
            a.y = y;
            a.rot = rot;
            a.lowest_y = y;
        }
        fn fill(&mut self, rows: &[&str]) {
            // rows[0] is the bottom row; '#' = filled.
            for (y, row) in rows.iter().enumerate() {
                for (x, ch) in row.chars().enumerate() {
                    if ch == '#' {
                        self.board.set_cell(x as i32, y as i32, 8);
                    }
                }
            }
        }
    }

    fn cleared(events: &[GameEvent]) -> Option<ClearInfo> {
        events.iter().find_map(|e| match e {
            GameEvent::Cleared(c) => Some(c.clone()),
            _ => None,
        })
    }

    #[test]
    fn shapes_rotate_in_their_box() {
        assert_eq!(shape(T, 1), [(2, 1), (1, 2), (1, 1), (1, 0)]);
        assert_eq!(shape(I, 1), [(2, 3), (2, 2), (2, 1), (2, 0)]);
        assert_eq!(shape(I, 2), [(3, 1), (2, 1), (1, 1), (0, 1)]);
        let sorted = |mut c: [(i32, i32); 4]| {
            c.sort();
            c
        };
        assert_eq!(sorted(shape(O, 3)), sorted(shape(O, 0)));
    }

    #[test]
    fn spawn_is_in_top_visible_rows_centered() {
        for kind in [I, J, L, O, S, T, Z] {
            let g = with_piece(kind);
            let cells = g.active().unwrap().cells();
            let top = cells.iter().map(|c| c.1).max().unwrap();
            assert_eq!(top, VISIBLE_GRID_HEIGHT_CELLS - 1, "{kind:?}");
            let xs: Vec<i32> = cells.iter().map(|c| c.0).collect();
            assert!(xs.iter().all(|&x| (3..=6).contains(&x)), "{kind:?} {xs:?}");
        }
    }

    #[test]
    fn same_seed_same_game() {
        let mut a = Game::new(7);
        let mut b = Game::new(7);
        for t in 0..2000u32 {
            let input = InputFrame((t.wrapping_mul(2654435761) >> 24) as u8 & 0b0011_1011);
            assert_eq!(a.step(input), b.step(input));
        }
        assert_eq!(a.board().cells, b.board().cells);
        assert_eq!(a.score(), b.score());
    }

    #[test]
    fn gravity_curve_matches_old_timing() {
        assert_eq!(gravity_ticks(0), 60);
        assert_eq!(gravity_ticks(1), 57);
        assert_eq!(gravity_ticks(18), 6);
        assert_eq!(gravity_ticks(100), 6);
        let mut g = with_piece(T);
        let y0 = g.active().unwrap().y;
        for _ in 0..59 {
            g.step(IDLE);
        }
        assert_eq!(g.active().unwrap().y, y0);
        g.step(IDLE);
        assert_eq!(g.active().unwrap().y, y0 - 1);
    }

    #[test]
    fn das_and_arr() {
        let mut g = with_piece(T);
        let x0 = g.active().unwrap().x;
        g.step(InputFrame(InputFrame::LEFT));
        assert_eq!(g.active().unwrap().x, x0 - 1, "initial press shifts once");
        for _ in 0..DAS_TICKS - 1 {
            g.step(InputFrame(InputFrame::LEFT));
        }
        assert_eq!(g.active().unwrap().x, x0 - 1, "no repeat before DAS");
        g.step(InputFrame(InputFrame::LEFT));
        assert_eq!(g.active().unwrap().x, x0 - 2, "repeat at DAS");
        g.step(InputFrame(InputFrame::LEFT));
        assert_eq!(g.active().unwrap().x, x0 - 3, "ARR 1");
        for _ in 0..10 {
            g.step(InputFrame(InputFrame::LEFT));
        }
        assert_eq!(g.active().unwrap().x, 0, "stops at wall");
    }

    #[test]
    fn das_hands_over_to_other_held_direction() {
        let mut g = with_piece(T);
        let x0 = g.active().unwrap().x;
        g.step(InputFrame(InputFrame::LEFT));
        g.step(InputFrame(InputFrame::LEFT | InputFrame::RIGHT));
        assert_eq!(g.active().unwrap().x, x0, "newest press wins");
        g.step(InputFrame(InputFrame::LEFT));
        assert_eq!(g.active().unwrap().x, x0 - 1, "release hands over and shifts");
    }

    #[test]
    fn srs_kicks_match_reference_table() {
        assert_eq!(kicks(T, 0, 1), [(0, 0), (-1, 0), (-1, 1), (0, -2), (-1, -2)]);
        assert_eq!(kicks(T, 1, 0), [(0, 0), (1, 0), (1, -1), (0, 2), (1, 2)]);
        assert_eq!(kicks(J, 2, 3), [(0, 0), (1, 0), (1, 1), (0, -2), (1, -2)]);
        assert_eq!(kicks(Z, 3, 0), [(0, 0), (-1, 0), (-1, -1), (0, 2), (-1, 2)]);
        assert_eq!(kicks(I, 0, 1), [(0, 0), (-2, 0), (1, 0), (-2, -1), (1, 2)]);
        assert_eq!(kicks(I, 0, 2), KICKS_180);
    }

    #[test]
    fn rotation_kicks_off_wall() {
        let mut g = with_piece(I);
        g.place(-2, 10, 1); // vertical I hugging the left wall (column 0)
        tap(&mut g, InputFrame::ROTATE_CCW);
        let a = g.active().unwrap();
        assert_eq!(a.rot, 0);
        assert!(a.cells().iter().all(|c| c.0 >= 0));
    }

    #[test]
    fn cw_ccw_180_round_trip() {
        let mut g = with_piece(T);
        g.place(3, 10, 0);
        tap(&mut g, InputFrame::ROTATE_CW);
        assert_eq!(g.active().unwrap().rot, 1);
        tap(&mut g, InputFrame::ROTATE_180);
        assert_eq!(g.active().unwrap().rot, 3);
        tap(&mut g, InputFrame::ROTATE_CCW);
        assert_eq!(g.active().unwrap().rot, 2);
        assert_eq!((g.active().unwrap().x, g.active().unwrap().y), (3, 10));
    }

    #[test]
    fn held_rotate_does_not_repeat() {
        let mut g = with_piece(T);
        g.step(InputFrame(InputFrame::ROTATE_CW));
        g.step(InputFrame(InputFrame::ROTATE_CW));
        assert_eq!(g.active().unwrap().rot, 1);
    }

    #[test]
    fn lock_delay_and_reset_cap() {
        let mut g = with_piece(T);
        g.place(3, 0, 2);
        assert!(g.grounded(g.active().unwrap()));
        for _ in 0..LOCK_DELAY_TICKS - 1 {
            g.step(IDLE);
        }
        assert_eq!(g.pieces(), 0, "not locked before delay");
        g.step(IDLE);
        assert_eq!(g.pieces(), 1, "locked at delay");

        // Shuffling left/right on the floor: at most 15 resets.
        let mut g = with_piece(T);
        g.place(3, 0, 2);
        let mut ticks = 0;
        while g.pieces() == 0 {
            let bit = if ticks % 4 < 2 { InputFrame::LEFT } else { InputFrame::RIGHT };
            g.step(InputFrame(if ticks % 2 == 0 { bit } else { 0 }));
            ticks += 1;
            assert!(ticks < 1000, "infinite stall");
        }
        assert!(ticks <= (MAX_LOCK_RESETS + 1) * LOCK_DELAY_TICKS);
        assert!(ticks > LOCK_DELAY_TICKS);
    }

    #[test]
    fn hard_drop_scores_two_per_cell_and_locks() {
        let mut g = with_piece(O);
        let y = g.active().unwrap().y;
        let ev = g.step(InputFrame(InputFrame::HARD_DROP));
        assert!(ev.contains(&GameEvent::HardDropped { from_y: y, cells: y as u32 }));
        assert_eq!(g.score(), 2 * y as u32);
        assert!(g.board().is_cell_occupied(4, 0));
        assert_eq!(g.pieces(), 1);
    }

    #[test]
    fn soft_drop_is_fast_far_from_landing_and_slow_near_it() {
        let mut g = with_piece(O);
        let soft = InputFrame(InputFrame::SOFT_DROP);
        let landing = g.ghost_y().unwrap();
        let far = g.active().unwrap().y - landing;
        assert!(far > SOFT_DROP_SLOW_ZONE as i32 + 2);
        for _ in 0..far - SOFT_DROP_SLOW_ZONE as i32 {
            g.step(soft);
        }
        assert_eq!(
            g.active().unwrap().y - landing,
            SOFT_DROP_SLOW_ZONE as i32,
            "one cell per tick while far"
        );
        for _ in 0..SOFT_DROP_SLOW_TICKS_PER_CELL - 1 {
            g.step(soft);
        }
        assert_eq!(
            g.active().unwrap().y - landing,
            SOFT_DROP_SLOW_ZONE as i32,
            "slow near landing"
        );
        g.step(soft);
        assert_eq!(g.active().unwrap().y - landing, SOFT_DROP_SLOW_ZONE as i32 - 1);
        assert_eq!(g.score(), (far - SOFT_DROP_SLOW_ZONE as i32 + 1) as u32);
    }

    #[test]
    fn hold_swaps_once_per_piece() {
        let mut g = with_piece(T);
        let next = g.upcoming().next().unwrap();
        tap(&mut g, InputFrame::HOLD);
        assert_eq!(g.hold_piece(), Some(T));
        assert_eq!(g.active().unwrap().kind, next);
        tap(&mut g, InputFrame::HOLD);
        assert_eq!(g.active().unwrap().kind, next, "second hold ignored");
        g.step(InputFrame(InputFrame::HARD_DROP));
        g.step(IDLE);
        tap(&mut g, InputFrame::HOLD);
        assert_eq!(g.active().unwrap().kind, T, "hold available after lock");
    }

    #[test]
    fn line_clear_scoring_b2b_and_combo() {
        let mut g = with_piece(I);
        g.fill(&["######....", "######....", "######....", "######...."]);
        // Vertical I in column 9 -> not yet a tetris (cols 6-8 empty).
        g.fill(&["......###.", "......###.", "......###.", "......###."]);
        g.place(7, 0, 1); // vertical I occupies column 9 (box x 7 + 2)
        let c = cleared(&g.step(InputFrame(InputFrame::HARD_DROP))).unwrap();
        assert_eq!((c.lines, c.spin, c.b2b, c.combo, c.perfect), (4, Spin::None, false, 0, true));
        assert_eq!(c.points, 800 + 2000);
        assert!(g.back_to_back());

        // Second tetris: B2B x1.5 and combo 1.
        g.step(IDLE);
        g.fill(&["#########.", "#########.", "#########.", "#########."]);
        g.set_active(I);
        g.place(7, 0, 1);
        let c = cleared(&g.step(InputFrame(InputFrame::HARD_DROP))).unwrap();
        assert!(c.b2b);
        assert_eq!(c.combo, 1);
        assert_eq!(c.points, 1200 + 50 + 3200);

        // Third tetris in a row: x2, combo 2.
        g.step(IDLE);
        g.fill(&["#########.", "#########.", "#########.", "#########."]);
        g.set_active(I);
        g.place(7, 0, 1);
        let c = cleared(&g.step(InputFrame(InputFrame::HARD_DROP))).unwrap();
        assert_eq!((c.streak, c.combo), (3, 2));
        assert_eq!(c.points, 1600 + 100 + 3200);
        assert_eq!(b2b_multiplier_halves(20), 8, "capped at x4");
    }

    #[test]
    fn single_breaks_b2b_and_no_clear_breaks_combo() {
        let mut g = with_piece(I);
        g.b2b_streak = 1;
        g.combo = 3;
        g.fill(&["######....", "#........."]);
        g.place(6, -2, 0); // horizontal I fills cols 6-9 of row 0
        let c = cleared(&g.step(InputFrame(InputFrame::HARD_DROP))).unwrap();
        assert_eq!((c.lines, c.b2b, c.combo), (1, false, 4));
        assert_eq!(c.points, 100 + 200);
        assert!(!g.back_to_back());
        g.step(IDLE);
        g.step(InputFrame(InputFrame::HARD_DROP));
        assert_eq!(g.combo(), None);
    }

    /// T-spin double setup: T rotated into a slot with 3 corners filled.
    fn tsd_board(g: &mut Game) {
        g.fill(&[
            "####.#####", // row 0: hole at x=4
            "###...####", // row 1: slot x=3..5
            "##........", // row 2: overhang at x=2? corner (3,2) filled below
        ]);
        g.board.set_cell(3, 2, 8);
    }

    #[test]
    fn t_spin_double_full() {
        let mut g = with_piece(T);
        tsd_board(&mut g);
        // T pointing right in the slot, rotated CW to point down into the hole.
        g.place(3, 0, 1);
        let ev = tap(&mut g, InputFrame::ROTATE_CW);
        assert!(ev.contains(&GameEvent::Rotated));
        let a = *g.active().unwrap();
        assert_eq!((a.rot, a.x, a.y), (2, 3, 0));
        assert_eq!(g.spin(&a), Spin::Full);
        let c = cleared(&g.step(InputFrame(InputFrame::HARD_DROP))).unwrap();
        assert_eq!((c.lines, c.spin), (2, Spin::Full));
        assert_eq!(c.points, 1200);
    }

    #[test]
    fn t_spin_mini_full_and_none() {
        let mut g = with_piece(T);
        // T pointing right against the left wall: both back corners are wall.
        g.place(-1, 0, 1);
        g.board.set_cell(1, 0, 8);
        g.active.as_mut().unwrap().last_rotation = Some(false);
        assert_eq!(g.spin(g.active().unwrap()), Spin::Mini, "one front corner");
        g.active.as_mut().unwrap().last_rotation = Some(true);
        assert_eq!(g.spin(g.active().unwrap()), Spin::Full, "fifth kick upgrades");
        g.active.as_mut().unwrap().last_rotation = Some(false);
        g.board.set_cell(1, 2, 8);
        assert_eq!(g.spin(g.active().unwrap()), Spin::Full, "both front corners");
        g.active.as_mut().unwrap().last_rotation = None;
        assert_eq!(g.spin(g.active().unwrap()), Spin::None, "last action not a rotation");
    }

    #[test]
    fn versus_garbage_offset_and_insertion() {
        let mut g = with_piece(I);
        g.queue_garbage(3);
        g.fill(&["######....", "######....", "######....", "######...."]);
        g.fill(&["......###.", "......###.", "......###.", "......###."]);
        g.fill(&["", "", "", "", "#........."]);
        // Tetris (4) + leftover row: attack 4, offsets 3 pending, sends 1.
        g.place(7, 0, 1);
        let ev = g.step(InputFrame(InputFrame::HARD_DROP));
        assert!(ev.contains(&GameEvent::Attack { lines: 1 }));
        assert_eq!(g.pending_garbage(), 0);

        g.queue_garbage(2);
        g.step(IDLE);
        let ev = g.step(InputFrame(InputFrame::HARD_DROP));
        assert!(ev.contains(&GameEvent::GarbageInserted { lines: 2 }));
        for y in 0..2 {
            let filled =
                (0..GRID_WIDTH_CELLS).filter(|&x| g.board().is_cell_occupied(x, y)).count();
            assert_eq!(filled, 9, "garbage row {y} has one hole");
        }
        g.queue_garbage(1000);
        assert_eq!(g.pending_garbage(), MAX_PENDING_GARBAGE);
    }

    #[test]
    fn block_out_and_garbage_out() {
        let mut g = with_piece(O);
        for y in 18..20 {
            for x in 3..7 {
                g.board.set_cell(x, y, 8);
            }
        }
        g.place(0, 0, 0);
        let ev = g.step(InputFrame(InputFrame::HARD_DROP));
        assert!(ev.contains(&GameEvent::GameOver { reason: TopOut::BlockOut }));
        assert!(g.is_game_over());
        assert!(g.step(IDLE).is_empty(), "no steps after game over");

        let mut g = with_piece(O);
        g.fill(&["#........."; 21]);
        g.queue_garbage(2);
        let ev = g.step(InputFrame(InputFrame::HARD_DROP));
        assert!(ev.contains(&GameEvent::GameOver { reason: TopOut::GarbageOut }));
    }

    #[test]
    fn lock_out_above_visible_board() {
        let mut g = with_piece(O);
        g.place(0, VISIBLE_GRID_HEIGHT_CELLS, 0);
        let mut ev = Vec::new();
        g.lock(&mut ev);
        assert!(ev.contains(&GameEvent::GameOver { reason: TopOut::LockOut }));
    }

    #[test]
    fn level_up_every_ten_lines() {
        let mut g = with_piece(I);
        g.lines = 9;
        g.fill(&["######...."]);
        g.place(6, -2, 0);
        let ev = g.step(InputFrame(InputFrame::HARD_DROP));
        assert!(ev.contains(&GameEvent::LevelUp { level: 1 }));
        assert_eq!(g.level(), 1);
    }
}
