# Bevy Tetris

Modern-guideline Tetris in Rust with [Bevy](https://bevy.org), with online 1v1 versus.

![Gameplay](bevy/docs/screenshot.png)

- SRS rotation with 180° spins, hold, ghost piece, 3-piece preview
- T-spins, combos, perfect clears, back-to-back chains that keep multiplying
- Online versus over TCP: garbage, rematch, same piece sequence for both players
- Rebindable keys, local records

## Download

Linux and Windows builds are on the [Releases](../../releases) page. Unpack and run `bevy_tetris`; the `assets` folder must stay next to it.

## Controls

| Key | Action |
| --- | --- |
| Left / Right | Move |
| Down | Soft drop (fast, slows near the stack) |
| Space | Hard drop |
| Up / Z / A | Rotate clockwise / counter-clockwise / 180° |
| C | Hold |
| P | Pause |
| Enter | Start |
| O | Options (rebind keys) |
| V | Versus lobby |
| R / Esc | Play again / menu (game over) |

Letter keys are physical QWERTY positions (on AZERTY, Z is the W key). All keys can be rebound in Options.

## Versus

One player presses V then H to host on TCP port 7878. The other presses V, then J, clears the prefilled address with Backspace, types the host's IP (`192.168.1.20` or `192.168.1.20:7878`) and presses Enter. From the command line: `bevy_tetris --host [port]` and `bevy_tetris --join <host:port>` (hostnames allowed).

## Build

```bash
cd bevy
cargo run --release
cargo test --workspace
```

Linux needs `pkg-config libwayland-dev libxkbcommon-dev`.

## License

Code: MIT ([LICENSE](LICENSE)). Fira Sans fonts: SIL Open Font License ([bevy/assets/fonts/OFL.txt](bevy/assets/fonts/OFL.txt)).

`odin/` and `zig/` are placeholders for planned ports.
