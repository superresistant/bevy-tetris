//! Drives the Bevy engine bridge (`GamePlugin`, piece rendering, effects,
//! score tracking) headlessly through the pinned `tetris_core` replay: real
//! key presses in, one 60 Hz tick per frame, and the ECS mirrors must end
//! exactly where the pure engine does.

use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::state::prelude::{NextState, OnTransition};
use bevy::time::TimeUpdateStrategy;
use bevy_tetris::board::Playfield;
use bevy_tetris::effects::EffectsPlugin;
use bevy_tetris::events::OutgoingGarbageEvent;
use bevy_tetris::game::{Engine, GamePlugin};
use bevy_tetris::game_config::KeyBindings;
use bevy_tetris::net::{NextQueueSeed, PendingGarbage};
use bevy_tetris::piece::{ActivePiece, HeldPiece, PiecePlugin};
use bevy_tetris::score::{self, AchievementStats, Level, LinesCleared, LinesClearedEvent, Score};
use bevy_tetris::setup::game_reset_and_setup;
use bevy_tetris::state::AppState;
use serde_json::Value;
use std::time::Duration;
use tetris_core::engine::InputFrame;

const FIXTURE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tetris_core/tests/replay_seed.json");

#[derive(Resource, Default)]
struct ClearCount(u32);

fn count_clears(mut events: MessageReader<LinesClearedEvent>, mut count: ResMut<ClearCount>) {
    count.0 += events.read().map(|e| e.lines).sum::<u32>();
}

fn test_app(seed: u64) -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, StatesPlugin, AssetPlugin::default()))
        // A hair over 1/60 s so float rounding never skips a tick.
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_nanos(16_666_667)))
        .init_asset::<bevy::text::Font>()
        .init_state::<AppState>()
        .init_resource::<ButtonInput<KeyCode>>()
        .insert_resource(KeyBindings::default())
        .insert_resource(NextQueueSeed(Some(seed)))
        .init_resource::<PendingGarbage>()
        .init_resource::<Playfield>()
        .init_resource::<Score>()
        .init_resource::<Level>()
        .init_resource::<LinesCleared>()
        .init_resource::<HeldPiece>()
        .init_resource::<AchievementStats>()
        .init_resource::<ClearCount>()
        .add_message::<LinesClearedEvent>()
        .add_message::<OutgoingGarbageEvent>()
        .add_plugins((GamePlugin, PiecePlugin, EffectsPlugin))
        .add_systems(
            OnTransition { exited: AppState::MainMenu, entered: AppState::Playing },
            game_reset_and_setup,
        )
        .add_systems(
            Update,
            (score::track_clears.after(bevy_tetris::game::GameSystemSets::Step), count_clears)
                .chain(),
        );
    for _ in 0..3 {
        app.update();
    }
    app
}

fn set_keys(app: &mut App, mask: u8) {
    let b = app.world().resource::<KeyBindings>().clone();
    let keys = [
        (b.move_left, InputFrame::LEFT),
        (b.move_right, InputFrame::RIGHT),
        (b.soft_drop, InputFrame::SOFT_DROP),
        (b.hard_drop, InputFrame::HARD_DROP),
        (b.rotate, InputFrame::ROTATE_CW),
        (b.rotate_ccw, InputFrame::ROTATE_CCW),
        (b.rotate_180, InputFrame::ROTATE_180),
        (b.hold, InputFrame::HOLD),
    ];
    let mut input = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
    input.clear();
    for (key, bit) in keys {
        if mask & bit != 0 {
            input.press(key);
        } else {
            input.release(key);
        }
    }
}

#[test]
fn bevy_bridge_reproduces_pinned_replay() {
    let fixture: Value = serde_json::from_str(&std::fs::read_to_string(FIXTURE).unwrap()).unwrap();
    let mut app = test_app(fixture["seed"].as_u64().unwrap());
    app.world_mut().resource_mut::<NextState<AppState>>().set(AppState::Playing);

    let mut garbage = fixture["garbage"].as_array().unwrap().iter().peekable();
    let mut tick = 0u64;
    for run in fixture["inputs"].as_array().unwrap() {
        let (count, mask) = (run[0].as_u64().unwrap(), run[1].as_u64().unwrap() as u8);
        for _ in 0..count {
            if let Some(g) = garbage.peek()
                && g[0].as_u64().unwrap() == tick
            {
                app.world_mut().resource_mut::<PendingGarbage>().0 += g[1].as_u64().unwrap() as u32;
                garbage.next();
            }
            set_keys(&mut app, mask);
            app.update();
            tick += 1;
            assert_eq!(app.world().resource::<Engine>().tick(), tick, "one tick per frame");
        }
    }

    let expected = &fixture["expected"];
    let world = app.world();
    assert_eq!(world.resource::<Score>().points as u64, expected["score"].as_u64().unwrap());
    assert_eq!(world.resource::<LinesCleared>().0 as u64, expected["lines"].as_u64().unwrap());
    assert_eq!(world.resource::<Level>().0 as u64, expected["level"].as_u64().unwrap());
    assert_eq!(world.resource::<ClearCount>().0 as u64, expected["lines"].as_u64().unwrap());
    assert_eq!(
        world.resource::<AchievementStats>().highest_level as u64,
        expected["level"].as_u64().unwrap()
    );
    assert_eq!(world.resource::<Playfield>().cells, world.resource::<Engine>().board().cells);
    assert_eq!(*app.world().resource::<State<AppState>>().get(), AppState::Playing);

    let engine_active = *app.world().resource::<Engine>().active().unwrap();
    let mut q = app.world_mut().query::<&ActivePiece>();
    let active = q.single(app.world()).unwrap();
    assert_eq!(active.grid_pos, IVec2::new(engine_active.x, engine_active.y));
    assert_eq!(active.piece_type, engine_active.kind);
}
