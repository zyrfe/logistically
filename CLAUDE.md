# Logistically

A railway and transport game in Rust and Bevy. Read `docs/DESIGN.md` first: it holds
the goals and axioms the owner has set, the crate map, and the simulation's conventions.

## Rules

- Rules of the game live in the headless simulation crates (`logistically_core`,
  `logistically_land`, `logistically_rail`, `logistically_industry`,
  `logistically_handling`, `logistically_economy`, `logistically_towns`, and
  `logistically_sim`, which joins them), each with tests. Only `logistically` and
  `logistically_assets` may depend on Bevy.
- Subsystem crates depend on `logistically_core`, not on each other, unless the crate table in
  `docs/DESIGN.md` is changed first. Only `logistically_sim` depends on all of them.
- The game crate draws a `logistically_sim::Simulation` and passes it the player's orders. If
  something should happen whether or not a window is open, it belongs in `logistically_sim`.
- Bevy is pinned to the version in the root `Cargo.toml`. Do not upgrade it in passing.
- macOS is the first target. Avoid anything that would stop a Windows build where that
  is simple.
- Models are made in Blender and exported; the game loads them by name and must run with
  any of them missing.
- Tunable numbers (rates, costs, limits) go in one clearly named place per subsystem,
  not scattered through the logic.

## Commands

- `cargo run` runs the game.
- `cargo test --workspace --exclude logistically --exclude logistically_assets` tests the simulation
  without building the engine.
- `cargo run -- --shot shots/name.png` starts the game, saves a screenshot and quits.
  A `--shot` run keeps its window hidden and does not take the keyboard; add `--show`
  to watch it. Test runs should always be made this way.
- `cargo run -- --do "key:T,point:0:0,click,point:600:80,click,days:12" --shot shots/x.png`
  plays the game through its real inputs before the screenshot: the way to check a tool
  or panel with nobody at the mouse. Steps are listed in `crates/logistically/src/script.rs`
  (`press:WORDS` presses a button by its label, `select:PLACE` picks a place,
  `line-to:PLACE` and `finish` set a scene by building track at once, `notes` prints
  the company's log and the state of every works and train); `--play FILE` reads the
  steps from a file, and `plays/opening.txt` is a first year played that way; `--view`, `--at`
  and `--speed` set the camera and clock, `--fps` logs the frame rate and
  `--without woods,places,shadows` leaves parts out to find what is slow (see `main.rs`).
