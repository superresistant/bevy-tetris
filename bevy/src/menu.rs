use bevy::prelude::*;
use bevy::state::prelude::{OnEnter, OnExit, in_state};

use crate::game_config::KeyBindings;
use crate::score::{Records, group_digits};
use crate::setup::{despawn_all, format_key};
use crate::state::AppState;
use crate::ui_styles::*;

/// Root node of the main menu. Used for both teardown and layout queries.
#[derive(Component)]
pub struct MainMenuUI;

#[derive(Component)]
pub struct BlinkTimer(Timer);

pub fn setup_main_menu(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    records: Res<Records>,
    bindings: Res<KeyBindings>,
) {
    commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                row_gap: Val::Px(20.0),
                ..default()
            },
            MainMenuUI,
        ))
        .with_children(|parent| {
            let (font, color) = heading_style(&asset_server);
            parent.spawn((Text("Bevy Tetris".into()), font, color));

            let (font, color) = subtitle_style(&asset_server);
            parent.spawn((
                Text("Press Enter to Start".into()),
                font,
                color,
                BlinkTimer(Timer::from_seconds(0.2, TimerMode::Repeating)),
            ));

            let (font, color) = body_style(&asset_server);
            parent.spawn((
                Text(format!("Press {} for Online Versus", format_key(bindings.versus))),
                font.clone(),
                color,
            ));
            parent.spawn((
                Text(format!("Press {} for Options", format_key(bindings.options))),
                font,
                color,
            ));

            let (font, color) = caption_style(&asset_server);
            let mut caption = format!("High Score: {}", group_digits(records.high_score));
            if records.best_chain >= 2 {
                caption.push_str(&format!("    Best Chain: x{}", records.best_chain));
            }
            parent.spawn((Text(caption), font, color));
        });
}

pub fn blink_start_text(time: Res<Time>, mut query: Query<(&mut Visibility, &mut BlinkTimer)>) {
    for (mut vis, mut timer) in &mut query {
        if timer.0.tick(time.delta()).is_finished() {
            *vis =
                if *vis == Visibility::Visible { Visibility::Hidden } else { Visibility::Visible };
            timer.0.reset();
        }
    }
}

pub struct MenuPlugin;

impl Plugin for MenuPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(AppState::MainMenu), setup_main_menu)
            .add_systems(Update, blink_start_text.run_if(in_state(AppState::MainMenu)))
            .add_systems(OnExit(AppState::MainMenu), despawn_all::<MainMenuUI>);
    }
}
