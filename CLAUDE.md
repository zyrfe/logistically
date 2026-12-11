# TTUDX

A railway and transport game in Rust and Bevy. Read `docs/DESIGN.md` first: it holds
the goals and axioms the owner has set, the crate map, and the simulation's conventions.

## Rules

- Rules of the game live in the headless simulation crates (`ttudx_core`, `ttudx_land`,
  `ttudx_rail`, `ttudx_industry`, `ttudx_handling`, `ttudx_economy`, `ttudx_towns`),
  each with tests. Only `ttudx` and `ttudx_assets` may depend on Bevy.
- Simulation crates depend on `ttudx_core`, not on each other, unless the crate table in
  `docs/DESIGN.md` is changed first.
- Bevy is pinned to the version in the root `Cargo.toml`. Do not upgrade it in passing.
- macOS is the first target. Avoid anything that would stop a Windows build where that
  is simple.
- Models are made in Blender and exported; the game loads them by name and must run with
  any of them missing.
- Tunable numbers (rates, costs, limits) go in one clearly named place per subsystem,
  not scattered through the logic.

## Commands

- `cargo run` runs the game.
- `cargo test --workspace --exclude ttudx --exclude ttudx_assets` tests the simulation
  without building the engine.
- `cargo run -- --shot shots/name.png` starts the game, saves a screenshot and quits.
