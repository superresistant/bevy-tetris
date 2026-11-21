//! Game-over screen: outcome, final score, this game's stats against the
//! solo records. Restart input lives in `input::handle_game_over_input`.

use bevy::prelude::*;
use bevy::state::prelude::{OnEnter, OnExit, in_state};

use crate::net::{VersusOutcome, VersusResult};
use crate::score::{Records, RunSummary, finish_run, group_digits};
use crate::setup::despawn_all;
use crate::state::{AppState, GameMode};
use crate::ui_styles::*;

#[derive(Component)]
pub struct GameOverUI;

/// Texts that can change after spawn (a loss upgraded to a draw when the
/// opponent's simultaneous top-out arrives, or a late disconnect).
#[derive(Component)]
pub struct GameOverHeadline;

#[derive(Component)]
pub struct GameOverDetail;

pub struct GameOverPlugin;

impl Plugin for GameOverPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(AppState::GameOver), (finish_run, setup_game_over).chain())
            .add_systems(Update, refresh_versus_outcome.run_if(in_state(AppState::GameOver)))
            .add_systems(OnExit(AppState::GameOver), despawn_all::<GameOverUI>);
    }
}

/// Headline, its colour and the detail line under it.
fn outcome_lines(
    mode: GameMode,
    result: &VersusResult,
    summary: &RunSummary,
) -> (&'static str, Color, String) {
    match (mode, &result.0) {
        (GameMode::Solo, _) => {
            let new_best =
                summary.previous.as_ref().is_some_and(|p| summary.run.high_score > p.high_score);
            let detail = if new_best { "NEW HIGH SCORE!" } else { "" };
            ("GAME OVER", COLOR_LOSE, detail.into())
        }
        (GameMode::Versus, Some(VersusOutcome::Win { reason })) => {
            ("YOU WIN!", COLOR_WIN, reason.clone())
        }
        (GameMode::Versus, Some(VersusOutcome::Draw)) => {
            ("DRAW", COLOR_DRAW, "Both players topped out".into())
        }
        (GameMode::Versus, _) => ("YOU LOSE", COLOR_LOSE, String::new()),
    }
}

struct StatRow {
    label: &'static str,
    value: String,
    /// Previous record, solo only.
    best: Option<String>,
    new_record: bool,
}

fn stat_rows(summary: &RunSummary) -> Vec<StatRow> {
    let run = &summary.run;
    let chain = |n: u32| if n >= 2 { format!("x{n}") } else { "-".into() };
    let row = |label, value: String, best: fn(&Records) -> u32, show: fn(u32) -> String| {
        let previous = summary.previous.as_ref().map(best);
        StatRow {
            label,
            value,
            best: previous.map(show),
            new_record: previous.is_some_and(|p| best(run) > p),
        }
    };
    vec![
        row("Score", group_digits(run.high_score), |r| r.high_score, group_digits),
        row(
            "Level",
            (run.highest_level + 1).to_string(),
            |r| r.highest_level,
            |l| (l + 1).to_string(),
        ),
        row("Tetrises", run.most_tetrises.to_string(), |r| r.most_tetrises, |n| n.to_string()),
        row("Tetris chain", chain(run.best_chain), |r| r.best_chain, chain),
        StatRow { label: "Lines", value: summary.lines.to_string(), best: None, new_record: false },
        StatRow {
            label: "Time",
            value: format!("{}:{:02}", summary.seconds / 60, summary.seconds % 60),
            best: None,
            new_record: false,
        },
    ]
}

fn refresh_versus_outcome(
    mode: Res<GameMode>,
    result: Res<VersusResult>,
    summary: Res<RunSummary>,
    mut headline: Query<
        (&mut Text, &mut TextColor),
        (With<GameOverHeadline>, Without<GameOverDetail>),
    >,
    mut detail: Query<&mut Text, (With<GameOverDetail>, Without<GameOverHeadline>)>,
) {
    if !result.is_changed() || result.is_added() || *mode != GameMode::Versus {
        return;
    }
    let (title, color, line) = outcome_lines(*mode, &result, &summary);
    for (mut text, mut text_color) in &mut headline {
        text.0 = title.into();
        text_color.0 = color;
    }
    for mut text in &mut detail {
        text.0 = line.clone();
    }
}

fn cell(
    text: impl Into<String>,
    style: (TextFont, TextColor),
    width: f32,
    justify: JustifyContent,
) -> impl Bundle {
    (
        Node { width: Val::Px(width), justify_content: justify, ..default() },
        children![(Text(text.into()), style)],
    )
}

fn setup_game_over(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    mode: Res<GameMode>,
    result: Res<VersusResult>,
    summary: Res<RunSummary>,
) {
    // In versus, `announce_local_loss` (net.rs) may fill the result later in
    // this frame; an unset result reads as a loss and
    // `refresh_versus_outcome` corrects it.
    let (title, title_color, detail) = outcome_lines(*mode, &result, &summary);
    let hint = match *mode {
        GameMode::Solo => "R: Play again    Esc: Menu",
        GameMode::Versus => "R: Rematch    Esc: Menu",
    };
    let style = |size, color| text_style(&asset_server, size, color);
    let rows = stat_rows(&summary);
    let solo = summary.previous.is_some();

    commands
        .spawn((
            Node {
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                row_gap: Val::Px(14.0),
                ..default()
            },
            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.6)),
            GlobalZIndex(10),
            GameOverUI,
        ))
        .with_children(|root| {
            root.spawn((Text(title.into()), style(72.0, title_color), GameOverHeadline));
            root.spawn((Text(detail), style(26.0, COLOR_GOLD), GameOverDetail));
            let table = (
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(8.0),
                    padding: UiRect::axes(Val::Px(28.0), Val::Px(20.0)),
                    border_radius: BorderRadius::all(Val::Px(10.0)),
                    ..default()
                },
                BackgroundColor(Color::srgb(0.13, 0.13, 0.17)),
            );
            root.spawn(table).with_children(|table| {
                if solo {
                    table.spawn(Node::default()).with_children(|r| {
                        r.spawn(cell(
                            "",
                            style(16.0, COLOR_TEXT_SECONDARY),
                            170.0,
                            JustifyContent::Start,
                        ));
                        r.spawn(cell(
                            "THIS GAME",
                            style(16.0, COLOR_TEXT_SECONDARY),
                            140.0,
                            JustifyContent::End,
                        ));
                        r.spawn(cell(
                            "BEST",
                            style(16.0, COLOR_TEXT_SECONDARY),
                            140.0,
                            JustifyContent::End,
                        ));
                        r.spawn(cell("", style(16.0, COLOR_GOLD), 70.0, JustifyContent::End));
                    });
                }
                for row in rows {
                    let value_color = if row.new_record { COLOR_GOLD } else { COLOR_TEXT_PRIMARY };
                    table
                        .spawn(Node { align_items: AlignItems::Center, ..default() })
                        .with_children(|r| {
                            r.spawn(cell(
                                row.label,
                                style(24.0, COLOR_TEXT_SECONDARY),
                                170.0,
                                JustifyContent::Start,
                            ));
                            r.spawn(cell(
                                row.value,
                                style(26.0, value_color),
                                140.0,
                                JustifyContent::End,
                            ));
                            if solo {
                                let best = row.best.unwrap_or_default();
                                r.spawn(cell(
                                    best,
                                    style(22.0, COLOR_TEXT_SECONDARY),
                                    140.0,
                                    JustifyContent::End,
                                ));
                                let badge = if row.new_record { "NEW!" } else { "" };
                                r.spawn(cell(
                                    badge,
                                    style(18.0, COLOR_GOLD),
                                    70.0,
                                    JustifyContent::End,
                                ));
                            }
                        });
                }
            });
            root.spawn((Text(hint.into()), style(22.0, COLOR_TEXT_SECONDARY)));
        });
}
