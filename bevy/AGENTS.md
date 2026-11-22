# Agent guide for Bevy Tetris

This file covers the Rust + Bevy implementation under `bevy/`. Run Cargo
commands from this directory, not from the repository root.

This file is the contract between human contributors / coding agents and the
codebase. Keep it short and accurate. If you change the project's structure
or conventions, update this file in the same change.

## Stack

- Rust 2024 edition, stable toolchain (MSRV 1.97.1, required by Bevy 0.20).
- Bevy 0.20 (`default-features = false`, see `Cargo.toml` for the selected
  feature set: `bevy_winit`, `bevy_render`, `bevy_sprite`, `bevy_ui`,
  `bevy_ui_render`, `bevy_text`, `bevy_asset`, `bevy_core_pipeline`,
  `bevy_log`, `bevy_state`, `serialize`, `keyboard`, `x11`, `wayland`).
  Buffered events are `Message`s since 0.18 (`#[derive(Message)]`,
  `MessageReader` / `MessageWriter`, `app.add_message::<_>()`); `Event` is
  reserved for observer events. Since 0.19: `TextFont { font:
  handle.into(), font_size: FontSize::Px(x) }`, `TextLayout::justify`,
  and `#[derive(Resource)]` also implements `Component`. Since 0.20 a
  `Sprite` renders through required mesh/material components: despawn
  sprites, never strip `Sprite` to reuse an entity.
- `bevy::state::prelude::*` for the `AppState` machine (no separate
  `bevy_state` crate).
- `serde_json` + `directories` 6 for the save file (see Persistence).
- `rand` 0.9 (frontend effects and seeds only). `tetris_core` has no
  dependencies.
- Online versus uses plain `std::net` TCP + threads; `socket2` only for
  `SO_REUSEADDR` on the host listener (re-hosting vs TIME_WAIT).

## Workspace layout

The workspace has two crates:

```
.                       Bevy frontend crate (`bevy_tetris`)
+-- src/
|   +-- lib.rs          App builder; wires plugins, events, schedule.
|   +-- main.rs         Thin binary entry point.
|   +-- state.rs        `AppState` enum.
|   +-- game_config.rs  Bevy-side config: window/cell/board pixel sizes,
|                       UI colours, `grid_to_world`, keybindings,
|                       colour bridge.
|   +-- events.rs       Inter-system ECS event types.
|   +-- board.rs        Bevy `Playfield` resource wrapper, `LandedBlock`.
|   +-- input.rs        Screen/state keys (pause, menu, start, rematch).
|   +-- game.rs         Engine bridge: `Engine` resource, fixed 60 Hz
|                       stepping from sampled keys, `EngineEvent`s, ECS
|                       mirror sync.
|   +-- piece.rs        Active / ghost piece entities, held mirror,
|                       engine-event effects, playfield render.
|   +-- score.rs        Score/level mirrors, `RunStats`, `Records`
|                       (solo records), `finish_run` -> `RunSummary`.
|   +-- effects.rs      Timed particle effects, screen shake.
|   +-- menu.rs         Main menu plugin.
|   +-- options_menu.rs Rebindable-key options screen.
|   +-- pause.rs        Pause overlay plugin + `PausedOverlay` marker.
|   +-- game_over.rs    Game-over screen: outcome, run stats vs records
|                       (solo), rematch hints (versus).
|   +-- setup.rs        One-time scene setup (`setup_scene`), run
|                       start/teardown (`start_run`, `teardown_run`)
|                       + `InputHintText` marker.
|   +-- ui.rs           Next/hold preview rendering.
|   +-- ui_styles.rs    Shared text styles, UI colours, `screen_root`.
|   +-- save.rs         JSON save file: key bindings + `Records`.
|   +-- net.rs          Online versus `NetPlugin`: ECS bridge, match
|                       lifecycle, garbage/rematch/forfeit handling.
|   +-- net/transport.rs  Bevy-free TCP threads, keepalive, timeout.
|   +-- versus_lobby.rs Host/join lobby screen (`AppState::VersusLobby`).
|   +-- versus_ui.rs    In-game opponent mirror board + score.
+-- tetris_core/        Pure-Rust crate (no Bevy). Holds the rules engine
                        (`engine`), playfield, 7-bag queue, SplitMix64
                        `rng`, palette, versus wire protocol (`net`).
                        `tests/`: board, piece queue, pinned replay
                        (`replay_seed.json`, shared with ports).
+-- tests/              Integration tests: TCP transport (loopback),
                        versus app, engine bridge replay (`engine_app.rs`);
                        `common/` holds the shared test peer.
+-- assets/             Fonts only.
```

When adding code, place it in the module whose responsibility it matches.
New gameplay events go in `events.rs`. New persistent state goes through
`save.rs` (`SaveData`). New screens are plugins under their own
module file (`menu.rs`, `pause.rs`, `game_over.rs`, etc).

## Conventions

- Game rules live only in `tetris_core::engine` (`Game::step(InputFrame)`
  at 60 Hz: SRS + 180 kicks, lock delay 30 ticks / 15 resets, T-spin
  3-corner, guideline scoring, B2B, combo, perfect clear, garbage offset,
  DAS 8 / ARR 1). It must stay deterministic: no wall clock, no `rand`,
  same seed + inputs = same game. Bevy samples keys, steps it
  (`game::step_engine`), draws it, and reacts to `EngineEvent`s.
  `Playfield`, `Score`, `Level`, `HeldPiece` (initialised by
  `GamePlugin`) and the `ActivePiece` entity are mirrors, written only
  when values change.
- Any intended rule change regenerates the pinned replay
  (`cargo test -p tetris_core --test replay -- --ignored regenerate`) and
  says so in the commit; an unintended diff there is a regression.

- Each screen/feature is a Bevy `Plugin`. Plugins are added in `lib.rs` once,
  near the end of `build_app`.
- ECS systems are grouped into `SystemSet`s (see `GameSystemSets`,
  `PieceSystemSets`, `OptionsMenuSystemSets`). Ordering is configured via
  `configure_sets` on the set, not on individual systems.
- Gameplay systems are gated behind `run_if(in_state(AppState::Playing))`
  either at the set level or per-system.
- Use `bevy::prelude::*` for system files (it covers states, text and UI
  types). Re-import only what's not in the prelude (e.g.
  `bevy::input::keyboard::KeyboardInput`).
- Camera invariant: exactly one `Camera2d`. `setup::check_single_camera`
  asserts this in `Startup`. Do not spawn additional cameras.
- Spawn entities as tuples of components, not bundles. Required components
  (e.g. `Transform`, `Visibility`) are inserted automatically.
- Temporary visuals carry `TemporaryEffect` (despawned when its timer
  ends). Entities of one game run are listed in `setup::RunEntities`;
  `teardown_run` despawns them, so a new run-scoped kind goes there.
- Colour bridge: `tetris_core` uses its own Bevy-free `Color` type. Convert
  to `bevy::Color` with `game_config::to_bevy_color`. Keep `tetris_core`
  Bevy-free.
- Versus mode is mirror-board: each client simulates only its own board and
  streams snapshots/garbage/top-out over TCP (`tetris_core::net` protocol,
  version-gated handshake, keepalive pings + idle timeout in the
  transport). `GameMode` (Solo/Versus, in `state.rs`) gates behaviour
  inside shared states; versus-only systems use the `net::in_versus` run
  condition. Received garbage lands in the `net::PendingGarbage` inbox
  (capped) and `step_engine` hands it to the engine, which offsets it
  with own clears and inserts the rest on the next non-clearing lock;
  engine `Attack` events ship via the `OutgoingGarbage` message. Match seeds
  travel via `net::NextQueueSeed` and seed `Game::new` in
  `setup::start_run`.
- Net bridge messages (`NetConnected`/`WireIn`/`NetDisconnected`) carry a
  session generation id; handlers must ignore messages whose id is not the
  current `NetSession`'s, or stale events can kill a re-created session.
- Versus matches do not write solo `Records` (`score::finish_run`).
- CLI: `--host [port]` / `--join <addr>` auto-enter the versus lobby
  (used by the two-instance smoke test).

## Build, test, lint

```bash
cargo run                    # debug, native window
cargo run --release          # release
cargo run --features dynamic # link against bevy_dylib (faster incremental)

cargo test                   # all tests (tests/ + tetris_core)
cargo clippy --all-targets   # warnings-free
cargo fmt --all              # rustfmt.toml: use_small_heuristics = Max
```

Build prerequisites on Linux: `libasound2-dev`, `libudev-dev`,
`libwayland-dev`, `libxkbcommon-dev`, `libgl-dev`, plus a working
`pkg-config` and the usual `build-essential` toolchain.

## Persistence

`src/save.rs`: one JSON file at `<config dir>/bevy_tetris/save.json`
(`~/.config/bevy_tetris/save.json` on Linux) with key bindings and solo
records. Loaded synchronously in `build_app`. Every write is
`SaveFile::update`: re-read, modify, atomic rename, so concurrent instances
merge records (`max`/`min`) instead of clobbering. A corrupt file is moved
to `save.json.corrupt`, never overwritten. Saved on rebind and on leaving
`Playing`; never per frame. `Records` is `#[serde(flatten)]`ed into
`SaveData`, so record keys stay top-level in the JSON. New fields need `#[serde(default)]` semantics
(the struct has `#[serde(default)]`) so old files keep loading.
