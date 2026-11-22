use bevy::prelude::*;

use crate::game_config::KeyBindings;
use crate::setup::{despawn_all, format_key};
use crate::state::AppState;
use crate::ui_styles::*;

#[derive(SystemSet, Debug, Hash, PartialEq, Eq, Clone)]
pub enum OptionsMenuSystemSets {
    Input,
    UpdateText,
}

#[derive(Component)]
pub struct OptionsMenuUi;

/// Index into `BINDINGS`.
#[derive(Component, Clone, Copy, PartialEq, Eq)]
pub struct BindingText(usize);

type Getter = fn(&KeyBindings) -> KeyCode;
type Setter = fn(&mut KeyBindings, KeyCode);

/// Rebindable `KeyBindings` fields, in on-screen order.
const BINDINGS: &[(&str, Getter, Setter)] = &[
    ("Move Left", |b| b.move_left, |b, k| b.move_left = k),
    ("Move Right", |b| b.move_right, |b, k| b.move_right = k),
    ("Soft Drop", |b| b.soft_drop, |b, k| b.soft_drop = k),
    ("Rotate CW", |b| b.rotate, |b, k| b.rotate = k),
    ("Rotate CCW", |b| b.rotate_ccw, |b, k| b.rotate_ccw = k),
    ("Rotate 180", |b| b.rotate_180, |b, k| b.rotate_180 = k),
    ("Hard Drop", |b| b.hard_drop, |b, k| b.hard_drop = k),
    ("Hold", |b| b.hold, |b, k| b.hold = k),
    ("Pause", |b| b.pause, |b, k| b.pause = k),
    ("Back to Menu", |b| b.back_to_menu, |b, k| b.back_to_menu = k),
    ("Start Game", |b| b.start, |b, k| b.start = k),
    ("Restart Game", |b| b.restart, |b, k| b.restart = k),
    ("Open Options", |b| b.options, |b, k| b.options = k),
    ("Versus Lobby", |b| b.versus, |b, k| b.versus = k),
];

fn binding_line(i: usize, bindings: &KeyBindings) -> String {
    let (label, get, _) = BINDINGS[i];
    format!("{label}: {}", format_key(get(bindings)))
}

#[derive(Resource, Default)]
pub struct OptionsMenuState {
    pub selected: usize,
    pub awaiting: bool,
}

pub fn setup_options_menu(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    bindings: Res<KeyBindings>,
) {
    commands.insert_resource(OptionsMenuState::default());

    commands.spawn((screen_root(12.0), OptionsMenuUi)).with_children(|parent| {
        parent.spawn((Text::new("Options"), heading_style(&asset_server)));

        parent
            .spawn(Node {
                flex_direction: FlexDirection::Column,
                padding: UiRect::all(Val::Px(12.0)),
                width: Val::Percent(40.0),
                row_gap: Val::Px(4.0),
                ..default()
            })
            .with_children(|options_parent| {
                for i in 0..BINDINGS.len() {
                    options_parent.spawn((
                        Text(binding_line(i, &bindings)),
                        body_style(&asset_server),
                        Node { width: Val::Percent(100.0), height: Val::Px(32.0), ..default() },
                        BindingText(i),
                    ));
                }
            });

        parent.spawn((Text::new("Enter to rebind, Esc to return"), caption_style(&asset_server)));
    });
}

pub fn teardown_options_menu(mut commands: Commands) {
    commands.remove_resource::<OptionsMenuState>();
}

pub fn options_menu_input(
    mut state: ResMut<OptionsMenuState>,
    keys: Res<ButtonInput<KeyCode>>,
    mut bindings: ResMut<KeyBindings>,
    mut next_state: ResMut<NextState<AppState>>,
    mut query: Query<(&BindingText, &mut TextColor)>,
) {
    if keys.just_pressed(KeyCode::Escape) {
        next_state.set(AppState::MainMenu);
        return;
    }

    if state.awaiting {
        if let Some(key) = keys.get_just_pressed().next().copied() {
            (BINDINGS[state.selected].2)(&mut bindings, key);
            state.awaiting = false;
        }
    } else {
        if keys.just_pressed(KeyCode::ArrowDown) {
            state.selected = (state.selected + 1) % BINDINGS.len();
        }
        if keys.just_pressed(KeyCode::ArrowUp) {
            state.selected = state.selected.checked_sub(1).unwrap_or(BINDINGS.len() - 1);
        }
        if keys.just_pressed(KeyCode::Enter) {
            state.awaiting = true;
        }
    }

    for (binding, mut color) in &mut query {
        color.0 = if binding.0 == state.selected {
            if state.awaiting { Color::srgb(1.0, 0.4, 0.0) } else { Color::srgb(1.0, 1.0, 0.0) }
        } else {
            Color::WHITE
        };
    }
}

pub fn update_binding_texts(
    bindings: Res<KeyBindings>,
    mut query: Query<(&BindingText, &mut Text)>,
) {
    for (binding, mut text) in &mut query {
        **text = binding_line(binding.0, &bindings);
    }
}

pub struct OptionsMenuPlugin;

impl Plugin for OptionsMenuPlugin {
    fn build(&self, app: &mut App) {
        app.configure_sets(
            Update,
            (OptionsMenuSystemSets::Input, OptionsMenuSystemSets::UpdateText)
                .chain()
                .run_if(in_state(AppState::OptionsMenu)),
        )
        .add_systems(OnEnter(AppState::OptionsMenu), setup_options_menu)
        .add_systems(Update, options_menu_input.in_set(OptionsMenuSystemSets::Input))
        .add_systems(
            Update,
            update_binding_texts
                .run_if(resource_changed::<KeyBindings>)
                .in_set(OptionsMenuSystemSets::UpdateText),
        )
        .add_systems(
            OnExit(AppState::OptionsMenu),
            (despawn_all::<OptionsMenuUi>, teardown_options_menu),
        );
    }
}
