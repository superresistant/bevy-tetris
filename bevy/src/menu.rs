use bevy::prelude::*;

use crate::game_config::KeyBindings;
use crate::score::{Records, group_digits};
use crate::setup::{despawn_all, format_key};
use crate::state::AppState;
use crate::ui_styles::*;

/// Root node of the main menu.
#[derive(Component)]
pub struct MainMenuUi;

#[derive(Component)]
pub struct BlinkTimer(Timer);

pub fn setup_main_menu(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    records: Res<Records>,
    bindings: Res<KeyBindings>,
) {
    commands.spawn((screen_root(20.0), MainMenuUi)).with_children(|parent| {
        parent.spawn((Text::new("Bevy Tetris"), heading_style(&asset_server)));
        parent.spawn((
            Text(format!("Press {} to Start", format_key(bindings.start))),
            subtitle_style(&asset_server),
            BlinkTimer(Timer::from_seconds(0.2, TimerMode::Repeating)),
        ));
        parent.spawn((
            Text(format!("Press {} for Online Versus", format_key(bindings.versus))),
            body_style(&asset_server),
        ));
        parent.spawn((
            Text(format!("Press {} for Options", format_key(bindings.options))),
            body_style(&asset_server),
        ));

        let mut caption = format!("High Score: {}", group_digits(records.high_score));
        if records.best_chain >= 2 {
            caption.push_str(&format!("    Best Chain: x{}", records.best_chain));
        }
        parent.spawn((Text(caption), caption_style(&asset_server)));
    });
}

pub fn blink_start_text(time: Res<Time>, mut query: Query<(&mut Visibility, &mut BlinkTimer)>) {
    for (mut vis, mut timer) in &mut query {
        if timer.0.tick(time.delta()).just_finished() {
            *vis =
                if *vis == Visibility::Visible { Visibility::Hidden } else { Visibility::Visible };
        }
    }
}

pub struct MenuPlugin;

impl Plugin for MenuPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(AppState::MainMenu), setup_main_menu)
            .add_systems(Update, blink_start_text.run_if(in_state(AppState::MainMenu)))
            .add_systems(OnExit(AppState::MainMenu), despawn_all::<MainMenuUi>);
    }
}
