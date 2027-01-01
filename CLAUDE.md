# Logistically

A railway and transport game in Rust and Bevy. Read `docs/DESIGN.md` first: it holds
the goals and axioms the owner has set, the crate map, and the simulation's conventions.

## Rules

- Rules of the game live in the headless simulation crates (`logistically_core`,
  `logistically_land`, `logistically_rail`, `logistically_industry`,
  `logistically_handling`, `logistically_economy`, `logistically_towns`, `logistically_climate`, `logistically_region`, and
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
- A saved game is the simulation's state written as it stands (`logistically_sim/src/save.rs`).
  A new type that holds state derives `Serialize` and `Deserialize`; any change to the
  shape of what is saved needs `SAVE_VERSION` raised.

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
  `line-to:PLACE` and `finish` set a scene by building track at once, `joint:N:STEPS`
  raises or lowers a joint of the open plan, `cover:STAGE:RADIUS` fells trees or blasts
  rocks round the pointer to check how they are drawn, `notes` prints the company's log
  and the state of every works, train, project and gang, `survey:PLACE:2.5%` plans a line
  no steeper than that, `until:YYYY-MM-DD` runs the clock to a date, `clock:HH:MM` to a
  time of day, `press-last:WORDS` presses the last button so labelled, `loop:N:PLACE`
  plans a passing loop beside open track N metres from home toward a place); `--play FILE`
  reads the steps from a file. `plays/opening.txt` plays a sensible opening, to 12 May
  1870 with both lines open and two trains running (add `--do "until:1871-1-1,notes"` to
  run the year out); `plays/timetable.txt`, played after it, puts the camp train on a
  timetable and opens the line diagram; `plays/booking.txt`, also played after the
  opening, books two trains on one single track, meeting at a loop; `plays/reports.txt`,
  played after the opening, opens every report, the map, the keys and the menu;
  `plays/project.txt`
  is a construction project
  from survey to work under way. Use `--speed paused` with the plays so that the dates
  come out the same each time. `--view`, `--at`
  and `--speed` set the camera and clock, `--fps` logs the frame rate and
  `--without woods,groundcover,lineside,places,shadows` leaves parts out to find what is
  slow (see `main.rs`).
- `cargo run` opens at the title screen; a run with `--shot`, `--do` or `--play` goes
  straight into a game unless `--menu` is given. `--saves DIR` keeps saved games in DIR:
  test runs that save or load must use it, so that the player's own saves are never
  touched (a scripted run without it uses a temporary folder and does not autosave).
  `--size W,H` sets the window's size. A game with somebody at it fills the screen it was
  last played on (`screen.rs`); `--windowed` or `--size` keeps it in a window, and
  scripted runs always are.
- `swift tools/icon/make_icon.swift` makes `assets/icon.icns` from `tools/icon/artwork.png`.
- More script steps: `type:WORDS` types into the open field, `save:NAME` and `load:NAME`
  save and load without the menu (`load:autosave` for an autosave), `shot:NAME` takes a
  picture in mid-run beside the final one, and `key:` also takes `up`, `down`, `left` and
  `right`. `plays/launcher.txt` goes from the title screen through a new game, a save and
  Continue; give it `--menu` and an empty `--saves` folder.
- Whatever draws the world, or remembers something about it, must let go when the world
  is replaced: `app.add_systems(sim::Replaced, forget)`, or compare `Sim::generation()`
  in a `Local`. The log warns of anything left over.
- `hover:WORDS` rests the pointer on a button to show its tip (`hover:off` ends it), and
  `scroll:N` turns the wheel over the panel under the pointer.
- Keys: O Money, X Trains, H Stations (with Water), I Industry, P Towns, U Building, K Contracts,
  N News, M Map, V Diagram, C Company, ? Keys, Esc Menu.
- `country` founds the country and waits for it, `country:preview` a coarse one in
  seconds, `country:begin` starts it and goes on; scripted runs found none unless asked.
  `deal` asks every owner along the open project, `charter` or `charter:PROVINCE` asks
  for a charter, and `finish` says who is waited for when land holds work up.
  `press:WORDS` also presses a table's line by its first column. `plays/ways.txt` weighs
  ways to build; `plays/country.txt` (with `--seed 1880`) deals for land and builds on
  it; `plays/founding.txt` founds the full country and shows the map layers;
  `plays/hazards.txt`, played after the opening, shows a flood, a guard ordered and a
  renewal.
- `look:at:E:S` puts the camera E metres east and S south of home (`look:at:E:S:NAME`
  takes a picture in that very frame), `view:D:YAW:PITCH` sets its distance and angles,
  `jitter:N` logs how far a fixed point on the ground jumps on the screen while the
  camera creeps.
- `--country full|preview` plays a scripted run in a country and waits for it; preview is
  founded sooner and is another country. Without it a `--do`, `--play` or `--shot` run is
  a bare game. `plays/first-year.txt` plays a new country game from the title screen to
  1 January 1871; give it `--menu` and an empty `--saves` folder. `law` puts the land of
  owners who refused, or whom `deal` left unasked, to the arbitrators; `business:N` is
  the Nth nearest business selling in the home town (a place for `survey:`, `look:` and
  the like); `look:lake:N`, `look:mouth:N` and `look:dry:N` go to water. Name no town of
  a country in a play or test: names move when the country does.
- `press-line:PLACE` presses the line of a table that has a place's name in its first
  column. `plays/water.txt` (with `--country full`) shows a terminal's tank, a town's
  water, the Water report (a tab under Stations) and the map's lines to each source.
- In the game crate nothing is given a raw `Transform` from a world position: spawn with
  a `Pose` and draw lines with a `Pencil` (`origin.rs`), so the floating origin can move
  them. The log warns of a root model or mesh spawned without a `Pose`.
- `zoom:D:FRAMES` moves the camera's distance to D metres over that many frames and then
  logs how long the frames took, the slowest of them and what each was spent on
  (`pace.rs`; `crate::pace::Timed::new("name")` at the top of a system puts it in that
  account). `--do "wait:120,zoom:400000:300,zoom:1400:300"` with `--speed paused` is the
  usual measure of a zoom out and back. A hidden run draws as fast as it can, so its
  times are the work done, not the display's rate; measure on a quiet machine.
- Every panel takes its look from `theme.rs` (typefaces, panels, rules, captions, key
  caps, the pictograms and emblem) and `palette.rs` (colours and sizes); a button is a
  `ui::Knob`, which says whether it is chosen, leads or is off. A panel picks no colour,
  typeface or size of its own, and describes itself in `table::Part`s or `sheet::Block`s
  where it can. `docs/DESIGN.md` says what brass is kept for. The label of a button is
  its first child `Text`: `press:WORDS` finds it that way, so pictures and key caps go
  beside it, not before it as text.
- `python3 tools/ui/slice_icons.py SHEET.png assets/ui/icons.png PREVIEW.png` cuts a
  sheet of 18 pictograms (6 by 3, transparent ground) into the strip the toolbar draws
  from, in the order of `theme::Glyph`; it needs pillow, numpy and scipy.
- A country has forest (`logistically_land/src/forest.rs`); a bare game keeps the old
  scattered woods. `look:biome:NAME` goes to the place nearest home of a kind of country
  (`northern`, `boreal`, `muskeg`, `marsh`, `southern`, `cypressswamp`, `tallconifer`,
  `savanna`, `prairie`, `riverside`, `chaparral`, `juniper`), `fell:HECTARES` fells that
  much forest round the pointer at once, and `pan:E:S:FRAMES` moves the camera over that
  many frames and logs how long they took, as `zoom:` does. The Forest tab of the Industry
  report (`key:I,press:Forest`) says what has been cut and by whom.
