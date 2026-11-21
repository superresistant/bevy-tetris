use crate::state::AppState;
use bevy::prelude::*;
use bevy::state::prelude::in_state;
use rand::Rng;
use rand::rng;

#[derive(Component)]
pub struct TemporaryEffect {
    pub timer: Timer,
    pub initial_velocity: Option<Vec2>,
    pub fade_out: bool,
    pub shrink: bool,
    pub initial_alpha: Option<f32>,
}

impl Default for TemporaryEffect {
    fn default() -> Self {
        Self {
            timer: Timer::from_seconds(1.0, TimerMode::Once),
            initial_velocity: None,
            fade_out: false,
            shrink: false,
            initial_alpha: None,
        }
    }
}

#[derive(Component)]
pub struct ScreenShake {
    pub timer: Timer,
    pub amplitude: f32,
}

#[derive(Component)]
pub struct MainCamera;

pub fn manage_temporary_effects_system(
    mut commands: Commands,
    time: Res<Time>,
    mut query: Query<(
        Entity,
        &mut TemporaryEffect,
        &mut Transform,
        Option<&mut Sprite>,
        Option<&mut TextColor>,
    )>,
) {
    /// Scales `color`'s original alpha (cached in `initial`) by `progress`.
    fn fade(color: &mut Color, initial: &mut Option<f32>, progress: f32) {
        let a0 = *initial.get_or_insert_with(|| color.alpha());
        color.set_alpha(a0 * progress);
    }

    for (entity, mut effect, mut transform, sprite, text_color) in &mut query {
        effect.timer.tick(time.delta());
        let remaining = 1.0 - effect.timer.fraction();
        if effect.fade_out {
            let effect = &mut *effect;
            if let Some(mut sprite) = sprite {
                fade(&mut sprite.color, &mut effect.initial_alpha, remaining);
            } else if let Some(mut text) = text_color {
                fade(&mut text.0, &mut effect.initial_alpha, remaining);
            }
        }
        if effect.shrink {
            transform.scale = Vec3::splat(remaining);
        }
        if let Some(vel) = effect.initial_velocity {
            transform.translation += vel.extend(0.0) * time.delta_secs();
        }
        if effect.timer.is_finished() {
            commands.entity(entity).despawn();
        }
    }
}

pub fn apply_screen_shake(
    mut commands: Commands,
    time: Res<Time>,
    mut query: Query<(Entity, &mut Transform, &mut ScreenShake)>,
) {
    let mut rng = rng();
    for (entity, mut transform, mut shake) in query.iter_mut() {
        shake.timer.tick(time.delta());
        if !shake.timer.is_finished() {
            transform.translation.x = rng.random_range(-shake.amplitude..shake.amplitude);
            transform.translation.y = rng.random_range(-shake.amplitude..shake.amplitude);
        } else {
            transform.translation.x = 0.0;
            transform.translation.y = 0.0;
            commands.entity(entity).remove::<ScreenShake>();
        }
    }
}

pub fn trigger_screen_shake_on_lines_cleared(
    mut events: MessageReader<crate::events::EngineEvent>,
    mut commands: Commands,
    camera_query: Query<Entity, With<MainCamera>>,
) {
    for crate::events::EngineEvent(event) in events.read() {
        if let tetris_core::engine::GameEvent::Cleared(info) = event
            && info.lines == 4
            && let Ok(camera_entity) = camera_query.single()
        {
            commands.entity(camera_entity).insert(ScreenShake {
                timer: Timer::from_seconds(0.05, TimerMode::Once),
                amplitude: 5.0,
            });
        }
    }
}

pub struct EffectsPlugin;

impl Plugin for EffectsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (
                manage_temporary_effects_system,
                apply_screen_shake,
                trigger_screen_shake_on_lines_cleared,
            )
                .run_if(in_state(AppState::Playing)),
        );
    }
}
