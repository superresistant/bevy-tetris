use crate::events::EngineEvent;
use crate::save::SaveFile;
use crate::state::GameMode;
use bevy::prelude::*;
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

#[derive(Resource, Default)]
pub struct HighScore(pub u32);

#[derive(Resource, Default, PartialEq)]
pub struct LinesCleared(pub u32);

/// Tracks additional achievement-style statistics across runs.
#[derive(Resource, Debug, Default)]
pub struct AchievementStats {
    /// Highest level ever reached.
    pub highest_level: u32,
    /// Most tetrises cleared in a single run.
    pub most_tetrises: u32,
    /// Fastest spawn-to-clear time of a line-clearing piece, in seconds
    /// (engine ticks / 60 since the rules engine; wall-clock before).
    pub fastest_line_clear: Option<f32>,
    /// Tetrises cleared in the current run.
    pub current_tetrises: u32,
}

/// One line clear; `clear_time` is the clearing piece's spawn-to-lock time.
#[derive(Message)]
pub struct LinesClearedEvent {
    pub lines: u32,
    pub clear_time: f32,
}

#[derive(Component)]
pub struct ScoreText;

#[derive(Component)]
pub struct LevelText;

#[derive(Component)]
pub struct ScoreLevelUI;
/// Turns engine clears into `LinesClearedEvent`s and achievement stats.
pub fn track_clears(
    mut engine_events: MessageReader<EngineEvent>,
    mut lines_cleared_events: MessageWriter<LinesClearedEvent>,
    mut achievements: ResMut<AchievementStats>,
) {
    for EngineEvent(event) in engine_events.read() {
        match event {
            GameEvent::Cleared(info) if info.lines > 0 => {
                let clear_time = info.piece_ticks as f32 / TICKS_PER_SECOND as f32;
                lines_cleared_events.write(LinesClearedEvent { lines: info.lines, clear_time });
                if info.lines >= 4 {
                    achievements.current_tetrises += 1;
                }
                if achievements.fastest_line_clear.is_none_or(|t| clear_time < t) {
                    achievements.fastest_line_clear = Some(clear_time);
                }
            }
            GameEvent::LevelUp { level } => {
                achievements.highest_level = achievements.highest_level.max(*level);
            }
            _ => {}
        }
    }
}

pub fn update_score_display(score: Res<Score>, mut query: Query<&mut Text, With<ScoreText>>) {
    if !score.is_changed() {
        return;
    }
    for mut text in query.iter_mut() {
        text.0 = if let Some(combo @ 1..) = score.combo {
            format!("Score: {} (Combo {combo}!)", score.points)
        } else {
            format!("Score: {}", score.points)
        };
    }
}

pub fn update_level_display(level: Res<Level>, mut query: Query<&mut Text, With<LevelText>>) {
    if level.is_changed() {
        for mut text in query.iter_mut() {
            text.0 = format!("Level: {}", level.0 + 1);
        }
    }
}

pub fn show_score_level_ui(mut q: Query<&mut Visibility, With<ScoreLevelUI>>) {
    for mut v in q.iter_mut() {
        *v = Visibility::Visible;
    }
}

pub fn hide_score_level_ui(mut q: Query<&mut Visibility, With<ScoreLevelUI>>) {
    for mut v in q.iter_mut() {
        *v = Visibility::Hidden;
    }
}

pub fn update_high_score(
    mut high_score: ResMut<HighScore>,
    score: Res<Score>,
    save: Res<SaveFile>,
    mode: Res<GameMode>,
) {
    // Versus scores are garbage-assisted; keep solo records clean.
    if *mode == GameMode::Versus {
        return;
    }
    if score.points > high_score.0 {
        high_score.0 = score.points;
        let points = high_score.0;
        save.update(|data| data.high_score = data.high_score.max(points));
        info!("New high score: {}", high_score.0);
    }
}

pub fn update_achievement_records(
    mut achievements: ResMut<AchievementStats>,
    save: Res<SaveFile>,
    mode: Res<GameMode>,
) {
    if *mode == GameMode::Versus {
        achievements.current_tetrises = 0;
        return;
    }
    achievements.most_tetrises = achievements.most_tetrises.max(achievements.current_tetrises);
    let (level, tetrises, fastest) = (
        achievements.highest_level,
        achievements.current_tetrises,
        achievements.fastest_line_clear,
    );
    save.update(|data| {
        data.highest_level = data.highest_level.max(level);
        data.most_tetrises = data.most_tetrises.max(tetrises);
        if let Some(time) = fastest {
            data.fastest_line_clear =
                Some(data.fastest_line_clear.map_or(time, |old| old.min(time)));
        }
    });
    achievements.current_tetrises = 0;
}
