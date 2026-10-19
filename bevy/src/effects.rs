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

#[derive(Resource, Default)]
pub struct TemporaryEffectPool {
    pub available: Vec<Entity>,
}

/// Spawns a bundle, reusing a previously recycled entity when available.
/// Shared between `TemporaryEffectPool` and `LandedBlockPool`.
pub fn spawn_pooled<B: Bundle>(
    commands: &mut Commands,
    pool: &mut Vec<Entity>,
    bundle: B,
) -> Entity {
    if let Some(entity) = pool.pop() {
        commands.entity(entity).insert(Visibility::Visible).insert(bundle);
        entity
    } else {
        commands.spawn(bundle).id()
    }
}

/// Parks an entity in a pool: hidden, with its role marker removed. Since
/// Bevy 0.20 a `Sprite` drags in mesh/material components, so stripping
/// `Sprite` alone would leave the old quad rendered.
pub fn recycle_pooled<M: Component>(commands: &mut Commands, pool: &mut Vec<Entity>, entity: Entity) {
    commands.entity(entity).remove::<M>().insert(Visibility::Hidden);
    pool.push(entity);
}

#[allow(clippy::type_complexity)]
pub fn manage_temporary_effects_system(
    mut commands: Commands,
    mut pool: ResMut<TemporaryEffectPool>,
    time: Res<Time>,
    mut query: Query<(
        Entity,
        &mut TemporaryEffect,
        Option<&mut Sprite>,
        Option<&mut Transform>,
        Option<&mut Text2d>,
        Option<&mut TextColor>,
    )>,
) {
    /// Multiply `color`'s alpha by `progress` (1.0 -> initial, 0.0 -> fully
    /// transparent), caching the original alpha into `initial`.
    fn fade(color: &mut Color, initial: &mut Option<f32>, progress: f32) {
        let a0 = *initial.get_or_insert_with(|| color.to_srgba().alpha);
        let mut s = color.to_srgba();
        s.alpha = a0 * progress;
        *color = Color::Srgba(s);
    }

    for (entity, mut effect, sprite, transform, text2d, text_color) in query.iter_mut() {
        effect.timer.tick(time.delta());
        let remaining = 1.0 - effect.timer.fraction();
        // Line-clear popups are the only effect using Text2d; remember it
        // for both fade-out routing and cleanup routing below, since the
        // Option gets consumed by the `if let Some(...)` patterns.
        let is_text_effect = text2d.is_some();

        if effect.fade_out {
            if let Some(mut sprite) = sprite {
                fade(&mut sprite.color, &mut effect.initial_alpha, remaining);
            } else if is_text_effect
                && let Some(mut tc) = text_color
            {
                fade(&mut tc.0, &mut effect.initial_alpha, remaining);
            }
        }

        if let Some(mut transform) = transform {
            if effect.shrink {
                transform.scale = Vec3::splat(remaining);
            }
            if let Some(vel) = effect.initial_velocity {
                transform.translation += vel.extend(0.0) * time.delta().as_secs_f32();
            }
        }

        if effect.timer.is_finished() {
            if is_text_effect {
                // `Text2d` pulls in ~10 required components (TextLayout,
                // TextFont, TextBounds, LineHeight, Visibility,
                // FontHinting, etc.) that cannot be cleanly stripped via
                // `remove::<(...)>`. Recycling the entity through the
                // sprite pool leaves a ghost "DOUBLE!"/"TETRIS!" label
                // rendered on top of the next dust particle that pops it.
                // Text popups are rare (one per line clear), so just
                // despawn rather than recycle.
                commands.entity(entity).despawn();
            } else {
                recycle_pooled::<TemporaryEffect>(&mut commands, &mut pool.available, entity);
            }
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
    mut events: MessageReader<crate::score::LinesClearedEvent>,
    mut commands: Commands,
    camera_query: Query<Entity, With<MainCamera>>,
) {
    for event in events.read() {
        if event.lines == 4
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
        app.init_resource::<TemporaryEffectPool>().add_systems(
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
