//! Score mirrors, per-run statistics and all-time solo records.

use crate::events::EngineEvent;
use crate::game::Engine;
use crate::save::SaveFile;
use crate::state::GameMode;
use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use tetris_core::engine::{GameEvent, TICKS_PER_SECOND};

/// Mirror of the engine's score state (see `game::sync_mirrors`).
#[derive(Resource, Debug, Default, PartialEq)]
pub struct Score {
    pub points: u32,
    /// Running chain length minus one; `None` outside a chain.
    pub combo: Option<u32>,
    pub back_to_back: bool,
}

#[derive(Resource, Default, PartialEq)]
pub struct Level(pub u32);

#[derive(Resource, Default, PartialEq)]
pub struct LinesCleared(pub u32);

/// All-time solo records; persisted flattened into `SaveData`.
#[derive(Resource, Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
#[serde(default)]
pub struct Records {
    pub high_score: u32,
    /// 0-based, like `Level`.
    pub highest_level: u32,
    /// Most tetrises in one game.
    pub most_tetrises: u32,
    /// Longest back-to-back chain of tetrises / T-spins in one game.
    pub best_chain: u32,
    /// Fastest spawn-to-lock time of a line-clearing piece, in seconds
    /// (engine ticks / 60; wall-clock before the rules engine).
    pub fastest_line_clear: Option<f32>,
}

impl Records {
    /// Keeps the better value of every record.
    pub fn merge(&mut self, other: &Records) {
        self.high_score = self.high_score.max(other.high_score);
        self.highest_level = self.highest_level.max(other.highest_level);
        self.most_tetrises = self.most_tetrises.max(other.most_tetrises);
        self.best_chain = self.best_chain.max(other.best_chain);
        self.fastest_line_clear = match (self.fastest_line_clear, other.fastest_line_clear) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
    }
}

/// Statistics of the current game, collected from engine events.
#[derive(Resource, Debug, Clone, Default, PartialEq)]
pub struct RunStats {
    pub tetrises: u32,
    /// Longest back-to-back chain this game (see `ClearInfo::streak`).
    pub best_chain: u32,
    pub fastest_line_clear: Option<f32>,
}

/// Final numbers of the last finished game, for the game-over screen.
#[derive(Resource, Debug, Clone, Default)]
pub struct RunSummary {
    /// This game's values, in record form.
    pub run: Records,
    pub lines: u32,
    pub seconds: u32,
    /// Records before this game; `None` in versus (records untouched).
    pub previous: Option<Records>,
}

#[derive(Component)]
pub struct ScoreText;

#[derive(Component)]
pub struct LevelText;

#[derive(Component)]
pub struct ScoreLevelUI;

pub fn track_run_stats(mut engine_events: MessageReader<EngineEvent>, mut stats: ResMut<RunStats>) {
    for EngineEvent(event) in engine_events.read() {
        if let GameEvent::Cleared(info) = event
            && info.lines > 0
        {
            if info.lines == 4 {
                stats.tetrises += 1;
            }
            stats.best_chain = stats.best_chain.max(info.streak);
            let time = info.piece_ticks as f32 / TICKS_PER_SECOND as f32;
            if stats.fastest_line_clear.is_none_or(|t| time < t) {
                stats.fastest_line_clear = Some(time);
            }
        }
    }
}

/// Ends the current game: fills `RunSummary` and, in solo, merges the run
/// into `Records` and the save file. Versus games never touch records.
pub fn finish_run(
    engine: Res<Engine>,
    stats: Res<RunStats>,
    mode: Res<GameMode>,
    save: Res<SaveFile>,
    mut records: ResMut<Records>,
    mut summary: ResMut<RunSummary>,
) {
    let run = Records {
        high_score: engine.score(),
        highest_level: engine.level(),
        most_tetrises: stats.tetrises,
        best_chain: stats.best_chain,
        fastest_line_clear: stats.fastest_line_clear,
    };
    let previous = (*mode == GameMode::Solo).then(|| records.clone());
    if previous.is_some() {
        records.merge(&run);
        save.update(|data| data.records.merge(&run));
    }
    *summary = RunSummary {
        lines: engine.lines(),
        seconds: (engine.tick() / TICKS_PER_SECOND as u64) as u32,
        run,
        previous,
    };
}

pub fn update_score_display(score: Res<Score>, mut query: Query<&mut Text, With<ScoreText>>) {
    if !score.is_changed() {
        return;
    }
    for mut text in &mut query {
        text.0 = match score.combo {
            Some(combo @ 1..) => format!("Score: {} (Combo {combo}!)", score.points),
            _ => format!("Score: {}", score.points),
        };
    }
}

pub fn update_level_display(level: Res<Level>, mut query: Query<&mut Text, With<LevelText>>) {
    if level.is_changed() {
        for mut text in &mut query {
            text.0 = format!("Level: {}", level.0 + 1);
        }
    }
}

pub fn show_score_level_ui(mut q: Query<&mut Visibility, With<ScoreLevelUI>>) {
    for mut v in &mut q {
        *v = Visibility::Visible;
    }
}

pub fn hide_score_level_ui(mut q: Query<&mut Visibility, With<ScoreLevelUI>>) {
    for mut v in &mut q {
        *v = Visibility::Hidden;
    }
}

/// `1621100` -> `1 621 100`.
pub fn group_digits(n: u32) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merge_keeps_best_of_each_record() {
        let mut a =
            Records { high_score: 10, best_chain: 3, fastest_line_clear: None, ..default() };
        a.merge(&Records {
            high_score: 5,
            best_chain: 4,
            fastest_line_clear: Some(0.5),
            ..default()
        });
        assert_eq!((a.high_score, a.best_chain, a.fastest_line_clear), (10, 4, Some(0.5)));
        a.merge(&Records { fastest_line_clear: Some(0.7), ..default() });
        assert_eq!(a.fastest_line_clear, Some(0.5));
    }

    #[test]
    fn digits_are_grouped_by_thousands() {
        assert_eq!(group_digits(0), "0");
        assert_eq!(group_digits(999), "999");
        assert_eq!(group_digits(1000), "1 000");
        assert_eq!(group_digits(1_621_100), "1 621 100");
    }
}
