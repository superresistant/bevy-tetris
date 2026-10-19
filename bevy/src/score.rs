use crate::game_config::{
    BASE_GRAVITY_INTERVAL, GameSpeedSettings, PkvResource, pkv_get, pkv_get_opt, pkv_keys, pkv_set,
};
use crate::movement::{CurrentGravityParameters, GravityTimer};
use crate::state::GameMode;
use bevy::prelude::*;
use std::time::Duration;

#[derive(Resource, Debug, Default)]
pub struct Score {
    pub points: u32,
    pub combo: u32,
    pub last_clear_was_tetris: bool,
}

#[derive(Resource, Default)]
pub struct Level(pub u32);

#[derive(Resource, Default)]
pub struct HighScore(pub u32);

#[derive(Resource, Default)]
pub struct LinesCleared(pub u32);

/// Tracks additional achievement-style statistics across runs.
#[derive(Resource, Debug, Default)]
pub struct AchievementStats {
    /// Highest level ever reached.
    pub highest_level: u32,
    /// Most tetrises cleared in a single run.
    pub most_tetrises: u32,
    /// Fastest time to clear any line in seconds.
    pub fastest_line_clear: Option<f32>,
    /// Tetrises cleared in the current run.
    pub current_tetrises: u32,
    /// Time since the current piece spawned.
    pub last_piece_spawn_time: f64,
}

// `clear_time` is the elapsed time since the piece that just locked was
// spawned, computed at lock time so it isn't clobbered by the next piece's
// spawn (which happens in the same frame inside `handle_piece_lock`).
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
pub fn update_score(
    mut score: ResMut<Score>,
    level: Res<Level>,
    mut lines_cleared_events: MessageReader<LinesClearedEvent>,
    mut achievements: ResMut<AchievementStats>,
) {
    // Points for 0..=4 lines cleared. Index 0 is the "combo broken" sentinel.
    const LINE_POINTS: [u32; 5] = [0, 100, 300, 500, 800];
    for event in lines_cleared_events.read() {
        if event.lines == 0 {
            score.combo = 0;
            score.last_clear_was_tetris = false;
            continue;
        }
        score.combo += 1;
        let mut points = LINE_POINTS.get(event.lines as usize).copied().unwrap_or(0);
        // Back-to-back tetris bonus, then linear combo bonus.
        if event.lines == 4 && score.last_clear_was_tetris {
            points += 400;
        }
        points += (score.combo - 1) * 50;
        score.points += points * (level.0 + 1);
        score.last_clear_was_tetris = event.lines == 4;

        if event.lines >= 4 {
            achievements.current_tetrises += 1;
        }
        if achievements.fastest_line_clear.is_none_or(|t| event.clear_time < t) {
            achievements.fastest_line_clear = Some(event.clear_time);
        }
    }
}

/// Level up every 10 lines cleared; speed gravity up by 0.05s per level
/// down to a 0.1s floor. Soft-drop owns its own interval and is not touched.
pub fn update_level(
    mut level: ResMut<Level>,
    mut lines_cleared: ResMut<LinesCleared>,
    mut lines_cleared_events: MessageReader<LinesClearedEvent>,
    mut game_speed_settings: ResMut<GameSpeedSettings>,
    mut current_gravity_params: ResMut<CurrentGravityParameters>,
    mut gravity_timer: ResMut<GravityTimer>,
    mut achievements: ResMut<AchievementStats>,
) {
    let total: u32 = lines_cleared_events.read().map(|e| e.lines).sum();
    lines_cleared.0 += total;

    let new_level = lines_cleared.0 / 10;
    if new_level <= level.0 {
        return;
    }
    level.0 = new_level;
    achievements.highest_level = achievements.highest_level.max(level.0);
    println!("Leveled up to level: {}", level.0);

    let new_interval = (BASE_GRAVITY_INTERVAL - level.0 as f32 * 0.05).max(0.1);
    game_speed_settings.base_gravity.interval_seconds = new_interval;
    // Only re-arm the live gravity timer when the player is not soft-dropping;
    // the soft-drop system manages its own override.
    if current_gravity_params.interval_seconds == game_speed_settings.base_gravity.interval_seconds
    {
        current_gravity_params.interval_seconds = new_interval;
        gravity_timer.0.set_duration(Duration::from_secs_f32(new_interval));
        gravity_timer.0.reset();
    }
}

pub fn update_score_display(score: Res<Score>, mut query: Query<&mut Text, With<ScoreText>>) {
    if !score.is_changed() {
        return;
    }
    for mut text in query.iter_mut() {
        text.0 = if score.combo > 1 {
            format!("Score: {} (Combo {}!)", score.points, score.combo)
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
    for mut v in q.iter_mut() { *v = Visibility::Visible; }
}

pub fn hide_score_level_ui(mut q: Query<&mut Visibility, With<ScoreLevelUI>>) {
    for mut v in q.iter_mut() { *v = Visibility::Hidden; }
}


pub fn update_high_score(
    mut high_score: ResMut<HighScore>,
    score: Res<Score>,
    mut pkv: ResMut<PkvResource>,
    mode: Res<GameMode>,
) {
    // Versus scores are garbage-assisted; keep solo records clean.
    if *mode == GameMode::Versus {
        return;
    }
    if score.points > high_score.0 {
        high_score.0 = score.points;
        pkv_set(&mut pkv, pkv_keys::HIGH_SCORE, &high_score.0);
        info!("New high score: {}", high_score.0);
    }
}

pub fn update_achievement_records(
    mut achievements: ResMut<AchievementStats>,
    mut pkv: ResMut<PkvResource>,
    mode: Res<GameMode>,
) {
    if *mode == GameMode::Versus {
        achievements.current_tetrises = 0;
        return;
    }
    if achievements.highest_level > pkv_get::<u32>(&mut pkv, pkv_keys::HIGHEST_LEVEL) {
        pkv_set(&mut pkv, pkv_keys::HIGHEST_LEVEL, &achievements.highest_level);
    }
    if achievements.current_tetrises > pkv_get::<u32>(&mut pkv, pkv_keys::MOST_TETRISES) {
        pkv_set(&mut pkv, pkv_keys::MOST_TETRISES, &achievements.current_tetrises);
        achievements.most_tetrises = achievements.current_tetrises;
    }
    if let Some(time) = achievements.fastest_line_clear
        && pkv_get_opt::<f32>(&mut pkv, pkv_keys::FASTEST_LINE_CLEAR).is_none_or(|old| time < old)
    {
        pkv_set(&mut pkv, pkv_keys::FASTEST_LINE_CLEAR, &time);
    }
    achievements.current_tetrises = 0;
}
