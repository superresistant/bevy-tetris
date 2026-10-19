# Agent guide for Bevy Tetris

This file covers the Rust + Bevy implementation under `bevy/`. Run Cargo
commands from this directory, not from the repository root.

This file is the contract between human contributors / coding agents and the
codebase. Keep it short and accurate. If you change the project's structure
or conventions, update this file in the same change.

## Stack

- Rust 2024 edition, stable toolchain (MSRV 1.89.0).
- Bevy 0.18 (`default-features = false`, see `Cargo.toml` for the selected
  feature set: `bevy_winit`, `bevy_render`, `bevy_sprite`, `bevy_ui`,
  `bevy_ui_render`, `bevy_text`, `bevy_asset`, `bevy_core_pipeline`,
  `bevy_log`, `bevy_state`, `serialize`, `keyboard`, `x11`, `wayland`).
  Buffered events are `Message`s in 0.18 (`#[derive(Message)]`,
  `MessageReader` / `MessageWriter`, `app.add_message::<_>()`); `Event` is
  reserved for observer events.
- `bevy::state::prelude::*` for the `AppState` machine (no separate
  `bevy_state` crate).
- `bevy_pkv` 0.15 (redb backend) for persisting keybindings, high score,
  and achievement stats. This dep blocks upgrading to Bevy 0.19 until
  `bevy_pkv` ships a 0.19-compatible release.
- `directories` 6 (same version `bevy_pkv` uses) to locate the data dir
  for the single-instance lock sentinel; a second running instance falls
  back to a throwaway store instead of panicking (`panic = "abort"` in
  release makes the bevy_pkv panic fatal).
- `rand` 0.9, `glam` 0.30 (must match Bevy's transitive glam version).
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
|   +-- game_config.rs  Bevy-side config: window size, keybindings,
|                       gravity tuning, PKV resource, color bridge.
|   +-- events.rs       Inter-system ECS event types.
|   +-- board.rs        Bevy `Playfield` resource wrapper, landed-block
|                       entity pool.
|   +-- input.rs        Keyboard input + DAS plugin.
|   +-- movement.rs     Gravity, horizontal, rotation, collision, lock delay.
|   +-- piece.rs        Active / ghost / held / queue components and systems,
|                       piece lock, line clear, hold, trail, playfield render.
|   +-- score.rs        Score, level, high score, achievement stats.
|   +-- effects.rs      Pooled particle effects, screen shake.
|   +-- menu.rs         Main menu plugin.
|   +-- options_menu.rs Rebindable-key options screen.
|   +-- pause.rs        Pause overlay plugin + `PausedOverlay` marker.
|   +-- game_over.rs    Game-over overlay plugin + `GameOverUI` marker;
|                       shows win/lose + rematch hints in versus.
|   +-- setup.rs        One-time scene setup + game reset/teardown
|                       + `InputHintText` marker.
|   +-- ui.rs           Next/hold preview rendering.
|   +-- ui_styles.rs    Shared text styles, UI colours, layout thresholds.
|   +-- net.rs          Online versus: TCP transport threads (`transport`
|                       submodule, Bevy-free) + `NetPlugin` ECS bridge,
|                       match lifecycle, garbage/rematch/forfeit handling.
|   +-- versus_lobby.rs Host/join lobby screen (`AppState::VersusLobby`).
|   +-- versus_ui.rs    In-game opponent mirror board + score.
+-- tetris_core/        Pure-Rust crate (no Bevy). Holds playfield,
                        7-bag piece queue (seedable), piece shapes,
                        palette, and the versus wire protocol (`net`).
                        Fast to compile; gets the unit tests.
+-- tests/              Integration tests against `tetris_core` and the
                        TCP transport (`net_transport.rs`, loopback).
+-- assets/             Fonts only.
```

When adding code, place it in the module whose responsibility it matches.
New gameplay events go in `events.rs`. New persistent state goes through
`game_config.rs` (PKV load/save). New screens are plugins under their own
module file (`menu.rs`, `pause.rs`, `game_over.rs`, etc).

## Conventions

- Each screen/feature is a Bevy `Plugin`. Plugins are added in `lib.rs` once,
  near the end of `build_app`.
- ECS systems are grouped into `SystemSet`s (see `MovementSystemSets`,
  `PieceSystemSets`, `OptionsMenuSystemSet`). Ordering is configured via
  `configure_sets` on the set, not on individual systems.
- Gameplay systems are gated behind `run_if(in_state(AppState::Playing))`
  either at the set level or per-system.
- Use `bevy::prelude::*` for system files. Re-import only what's not in the
  prelude (e.g. `bevy::sprite::Anchor`, `bevy::text::*`, `bevy_state::...`).
- Camera invariant: exactly one `Camera2d`. `setup::check_single_camera`
  asserts this in `Startup`. Do not spawn additional cameras.
- Spawn entities as tuples of components, not bundles. Required components
  (e.g. `Transform`, `Visibility`) are inserted automatically by Bevy 0.18.
- Pooled effects: temporary particles go through `spawn_pooled` /
  `TemporaryEffectPool`, landed-block sprites through `spawn_block_from_pool`
  / `LandedBlockPool`. Do not spawn ad-hoc throwaway entities; the recycler
  expects them in the pool.
- Colour bridge: `tetris_core` uses its own Bevy-free `Color` type. Convert
  to `bevy::Color` with `game_config::to_bevy_color`. Keep `tetris_core`
  Bevy-free.
- Versus mode is mirror-board: each client simulates only its own board and
  streams snapshots/garbage/top-out over TCP (`tetris_core::net` protocol,
  version-gated handshake, keepalive pings + idle timeout in the
  transport). `GameMode` (Solo/Versus, in `state.rs`) gates behaviour
  inside shared states; versus-only systems use the `net::in_versus` run
  condition. Received garbage accumulates in `net::PendingGarbage`
  (capped) and is inserted by `piece::handle_piece_lock` between lock and
  next spawn; own clears cancel pending garbage first (offset rule) and
  the remainder ships via `OutgoingGarbageEvent`. Match seeds travel via
  `net::NextQueueSeed` and are consumed by `setup::game_reset_and_setup`.
- Net bridge messages (`NetConnected`/`WireIn`/`NetDisconnected`) carry a
  session generation id; handlers must ignore messages whose id is not the
  current `NetSession`'s, or stale events can kill a re-created session.
- Versus matches do not write the solo high score or achievements.
- CLI: `--host [port]` / `--join <addr>` auto-enter the versus lobby
  (used by the two-instance smoke test).

## Build, test, lint

```bash
cargo run                    # debug, native window
cargo run --release          # release
cargo run --features dynamic # link against bevy_dylib (faster incremental)

cargo test                   # all tests (tests/ + tetris_core)
cargo clippy --all-targets   # warnings-free
```

Build prerequisites on Linux: `libasound2-dev`, `libudev-dev`,
`libwayland-dev`, `libxkbcommon-dev`, `libgl-dev`, plus a working
`pkg-config` and the usual `build-essential` toolchain.

## Persistence

`bevy_pkv` writes to the platform-standard config dir under
`bevy_tetris/config`. Load and save helpers live in `game_config.rs`.
Resources currently persisted:

- `KeyBindings` (auto-saves on change in `persist_keybindings`).
- `HighScore`, `highest_level`, `most_tetrises`, `fastest_line_clear`
  (saved on transition out of `Playing` and into `GameOver` or `MainMenu`).

If you add a persisted field, follow the same load-on-startup,
save-on-transition pattern; do not save on every frame.
