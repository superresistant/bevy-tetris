use bevy::prelude::*;
use bevy::state::prelude::{NextState, OnEnter, OnExit, in_state};

use crate::game_config::KeyBindings;
use crate::setup::despawn_all;
use crate::state::AppState;
use crate::ui_styles::*;

#[derive(SystemSet, Debug, Hash, PartialEq, Eq, Clone)]
pub enum OptionsMenuSystemSet {
    Input,
    UpdateText,
}

#[derive(Component)]
pub struct OptionsMenuUI;

#[derive(Component, Clone, Copy, PartialEq, Eq)]
pub struct BindingText(pub BindingAction);

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct BindingAction(usize);

type Getter = fn(&KeyBindings) -> KeyCode;
type Setter = fn(&mut KeyBindings, KeyCode);

/// Single source of truth for which `KeyBindings` fields the options menu
/// exposes, in the order they are listed on screen. Adding a row here is
/// the only edit needed beyond adding the matching field to `KeyBindings`.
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

impl BindingAction {
    fn label(&self) -> &'static str {
        BINDINGS[self.0].0
    }
    fn get_key(&self, bindings: &KeyBindings) -> KeyCode {
        (BINDINGS[self.0].1)(bindings)
    }
    fn set_key(&self, bindings: &mut KeyBindings, key: KeyCode) {
        (BINDINGS[self.0].2)(bindings, key);
    }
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

    commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                row_gap: Val::Px(12.0),
                ..default()
            },
            OptionsMenuUI,
        ))
        .with_children(|parent| {
            let (title_font, title_color) = heading_style(&asset_server);
            parent.spawn((Text("Options".into()), title_font, title_color));

            parent
                .spawn((Node {
                    flex_direction: FlexDirection::Column,
                    padding: UiRect::all(Val::Px(12.0)),
                    width: Val::Percent(40.0),
                    row_gap: Val::Px(4.0),
                    ..default()
                },))
                .with_children(|options_parent| {
                    let (body_font, body_color) = body_style(&asset_server);
                    for idx in 0..BINDINGS.len() {
                        let action = BindingAction(idx);
                        options_parent.spawn((
                            Text(format!("{}: {:?}", action.label(), action.get_key(&bindings))),
                            body_font.clone(),
                            body_color,
                            Node {
                                width: Val::Percent(100.0),
                                height: Val::Px(32.0),
                                justify_content: JustifyContent::SpaceBetween,
                                align_items: AlignItems::Center,
                                ..default()
                            },
                            BindingText(action),
                        ));
                    }
                });

            let (caption_font, caption_color) = caption_style(&asset_server);
            parent.spawn((
                Text("Enter to rebind, Esc to return".into()),
                caption_font,
                caption_color,
            ));
        });
}

pub fn teardown_options_menu(mut commands: Commands) {
    commands.remove_resource::<OptionsMenuState>();
}

pub fn options_menu_input(
    mut state: ResMut<OptionsMenuState>,
    keyboard_input: Res<ButtonInput<KeyCode>>,
    mut bindings: ResMut<KeyBindings>,
    mut next_state: ResMut<NextState<AppState>>,
    mut query: Query<(&BindingText, &mut TextColor)>,
) {
    if keyboard_input.just_pressed(KeyCode::Escape) {
        next_state.set(AppState::MainMenu);
        return;
    }

    if state.awaiting {
        if let Some(key) = keyboard_input.get_just_pressed().next().copied() {
            BindingAction(state.selected).set_key(&mut bindings, key);
            state.awaiting = false;
        }
    } else {
        if keyboard_input.just_pressed(KeyCode::ArrowDown) {
            state.selected = (state.selected + 1) % BINDINGS.len();
        }
        if keyboard_input.just_pressed(KeyCode::ArrowUp) {
            state.selected = state.selected.checked_sub(1).unwrap_or(BINDINGS.len() - 1);
        }
        if keyboard_input.just_pressed(KeyCode::Enter) {
            state.awaiting = true;
        }
    }

    for (binding, mut color) in &mut query {
        color.0 = if binding.0.0 == state.selected {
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
    if !bindings.is_changed() {
        return;
    }
    for (binding, mut text) in &mut query {
        **text = format!("{}: {:?}", binding.0.label(), binding.0.get_key(&bindings));
    }
}

pub struct OptionsMenuPlugin;

impl Plugin for OptionsMenuPlugin {
    fn build(&self, app: &mut App) {
        app.configure_sets(
            Update,
            (OptionsMenuSystemSet::Input, OptionsMenuSystemSet::UpdateText)
                .chain()
                .run_if(in_state(AppState::OptionsMenu)),
        )
        .add_systems(OnEnter(AppState::OptionsMenu), setup_options_menu)
        .add_systems(Update, options_menu_input.in_set(OptionsMenuSystemSet::Input))
        .add_systems(Update, update_binding_texts.in_set(OptionsMenuSystemSet::UpdateText))
        .add_systems(
            OnExit(AppState::OptionsMenu),
            (despawn_all::<OptionsMenuUI>, teardown_options_menu),
        );
    }
}
