# Logistically design

Working title. A transport game about building a railway company across a vast, mostly
empty landscape: surveying and physically constructing the line, then making the
businesses along it thrive. The point is moving people and cargo; trains are the main
tool, not the only one.

This file records what the owner has decided. Sections marked **Open** are not decided;
do not treat a guess as settled.

## Goals

1. **Free-form building on deformable terrain.** Track can go anywhere. Land is carved
   out for cuttings and raised for embankments. No tile grid.
2. **Construction is physical.** It takes crews, equipment, material removal and
   construction supplies, and it needs access to the work site. Nothing is built by
   clicking alone.
3. **Spoil is managed.** What is dug out has to go somewhere; what is filled has to come
   from somewhere.
4. **Vast land, small towns.** The landscape is very large; buildings and cities are
   relatively small. Most of the challenge is first in running efficient lines across
   country, and only later in fitting things into towns. Cities build out around
   stations, and the game shows how plots of land are assigned and valued.
5. **An economy of needs, not distance.** No "deliver the maximum distance in minimum
   time" payout. Businesses have specific needs and offer a specific rate for cargo
   (possibly negotiable) based on those needs.
6. **Businesses are partners, not scenery.** There are no staffed coal mines waiting in
   the wilderness lacking only transport. The player enables businesses to start and
   thrive by working with them through proposals: cost splitting, revenue share and the
   like, loosely based on real historical arrangements.
7. **The player can own industry.** They can build or buy businesses and go full
   Rockefeller.
8. **Manpower is a resource.** If workers cannot be got to a place, or housed there
   (company towns), a venture may fail or be uncompetitive.

## Axioms

1. **Trains do not appear or disappear.** Every locomotive and wagon is a thing that
   exists somewhere on the network and has to be moved and managed. Nothing is spawned
   at a depot or deleted on arrival.
2. **Stations handle material.** Loading and unloading places work like their real
   counterparts. Cargo never vanishes into a spreadsheet: it sits in bins, silos, heaps,
   piles, sheds or yards as suits the cargo, and is moved by loaders and haulers. Not
   Factorio-level detail, but the material is always somewhere.
3. **Supply chains make real-world sense.** Not "iron -> iron plates -> cars". Iron
   first, then steel, then steel as rolls, bars or large ingots, each with its own uses.
   Mills can be upgraded for better capability and newer technology over time. Skip as
   few steps as practical. Some inputs may be hand-waved as made on site (pure oxygen,
   for example).
4. **Any transport is fair game.** Conveyors, gondolas and other means of moving people
   and cargo belong in the game.
5. **Scale.** The simulation must cope with hundreds of trains, thousands of wagons and
   a sprawling network.

**Containerisation is a technology.** Containers have to be manufactured and
distributed. Multi-modal flows follow from it.

## Technical direction

- Rust and Bevy (pinned in the root `Cargo.toml`).
- **Blender-made assets**, kept as `.blend` sources and exported for the game, so art
  can be iterated on and improved without touching game code.
- macOS first. Keep Windows working where that is simple.
- The simulation is headless: every rule lives in a crate with no engine dependency and
  is tested there. The game crate draws the simulation and takes orders.

## Crates

| Crate | Holds |
|---|---|
| `logistically_core` | Shared vocabulary: ids, game time and calendar, money, commodities and handling classes, cargo holds, the stock book, the `Ground` trait, seeded random numbers. |
| `logistically_land` | Procedural terrain with sparse edits, free-form track alignments, earthworks (cut and fill volumes), the track graph, construction jobs, crews and spoil. |
| `logistically_rail` | Vehicles and consists as persistent things, blocks and signals, routing, train movement, at scale. |
| `logistically_industry` | The commodity catalogue and recipes as data, works with tiers and upgrades, production. |
| `logistically_handling` | Stores (pile, silo, bin, tank, shed, yard), loading and unloading equipment, terminals, and fixed links such as conveyors and aerial ropeways. |
| `logistically_economy` | Businesses and their needs and rates, proposals and contracts, ownership, the ledger. |
| `logistically_towns` | Plots, land value, growth around stations, population, labour and company towns. |
| `logistically_sim` | The whole simulation in one headless value: owns one of each subsystem above, advances them together and carries goods, people and money between them. The only simulation crate that depends on the others. |
| `logistically_assets` | The Blender pipeline's game side: models loaded by name with stand-ins when missing. |
| `logistically` | The Bevy game: terrain and track drawing, camera, tools, HUD. |

Subsystem crates depend on `logistically_core` and not on each other unless this table is
changed first. Where two of them must meet, the meeting point is a type in `logistically_core`
(`Stocks`, `CargoHold`, `Catalog`, ids), and `logistically_sim` wires them together. The game
crate draws a `logistically_sim::Simulation` and gives it the player's orders; it holds no
rules of its own.

## Conventions in the simulation

- Plan coordinates are metres, `x` east and `z` south, with the world centred on the
  origin. Heights are metres above sea level (`SEA_LEVEL` is zero).
- Time is `GameTime`, in game seconds. A subsystem is told the current time and chooses
  its own step; nothing may assume it is called once per game second.
- Money is `Money`, in exact cents.
- Quantities are `f64` in the commodity's own unit.
- Anything random takes a seed.

## Open

- The era a game starts in, and how far it runs. `Calendar` takes the start year as a
  parameter; 1870 is a placeholder, not a decision.
- How construction access and supply are modelled in detail (decided as: "work it out
  as we go").
- Whether rates are negotiable, and how.
- The shape of proposals between the player and businesses.
- Time scale. Everything runs on one clock in real units, so a crew takes weeks to
  build a kilometre while a train covers it in a minute: at a speed where building is
  watchable, trains are a blur. Either the calendar runs faster than motion (as most
  transport games do) or the player moves between speeds. Not decided.
- Whether a town the railway has not reached should already hold station ground and
  trackside lots in the railway's name. `logistically_towns` plats every town round a station
  point and keeps those lots for the railway from the start; the game shows them as
  "kept for the railway" and they cannot be sold until a terminal opens there.
- How busy a single line can get. The dispatcher (see Provisional) keeps two to four
  trains moving over loops in every seeded run tried; with five, about one run in ten
  still ends in a jam, which is reported but not untangled.
- What stands in the way of track. Nothing stops a line being laid through a house,
  a works or the company's own offices, and nothing is paid for doing it: a loop laid
  beside the home terminal runs through the offices. The game moves a terminal's
  platform and shed to the clear side of its track; that is all. Railways bought and
  cleared what lay in their way, at a price; whether the player does, or is refused,
  is not decided.
- Whether the dispatcher's cost is acceptable: it added about a third to the rail
  crate's benchmark (`examples/scale.rs`), and understanding block signals and keeping
  refuges added 5 to 10% more (about 36 ms a game hour against a 24 ms target), on a
  machine that was not idle either time.
- How often trains run. A train goes round its calls as fast as it can, standing ten
  minutes at each: a short passenger train on the 13 km opening line makes some 37
  calls a day and loses about $2,500 a month in fuel and repairs carrying almost
  nobody. Nothing lets the player say "four trains a day".

## Provisional

Choices made while building the first version of each subsystem. None was set by the
owner; each stands until confirmed or changed.

- **Construction** (`logistically_land`): a planned segment is worked only once open track
  reaches one end; one crew per segment; cut adds to a spoil pool, fill draws from it,
  any shortfall is bought as borrow; digging stops at 40,000 m3 of spoil on hand.
- **Economy** (`logistically_economy`): accounts settle monthly; a business with no rival
  carrier accepts up to a 25% markup; a prospect posts what it would pay before any
  track reaches it.
- **Towns** (`logistically_towns`): towns step every 30 days; prices are 1870s dollars; people
  can leave by road without a railway; unrest in a company town can end in a strike.
- **Industry** (`logistically_industry`): made on site and not carried: oxygen, electricity,
  sulphuric acid, sulphur, charcoal, glycerine. An upgrade costs 70% of the new tier.
  Iron rail and steel rail are separate goods.
- **Rail** (`logistically_rail`): a standing train may reverse anywhere; mid-route only on
  track marked for it and long enough. Standing wagons block their stretch of track. A
  moving train reserves about its braking distance plus 300 m plus two minutes' running
  ahead. Vehicles cannot be scrapped. Signals show clear or danger only.
- **Trains in the game** (`logistically`): the company starts with one works train, which
  shuttles between home and the far end of open track. Speed limit on a curve is set by
  0.65 m/s2 of sideways acceleration, up to 72 km/h.
- **Handling** (`logistically_handling`): fixed 120 s step; one machine serves one vehicle at
  a time; containers exist from 1956; the contents of a container do not yet count
  toward the wagon's load.
- **Models** (`logistically_assets`): front is Blender +Y, which is Bevy -Z; a vehicle's
  origin is at the top of the rail, midway between its couplers.
- **Junctions** (`logistically_land`, `logistically_rail`): track may leave from, or join, any point
  along other track; the edge is split there and a turnout charged ($1,800, 48 crew
  hours) when the crew arrives. A switch has at most two roads on each side. Splits
  nearer than 5 m to an end are refused, and new track must draw 3.5 m clear of the
  track it leaves within 200 m. Withdrawing an order takes back only the last new
  piece, not the split it made.
- **The whole game** (`logistically_sim`): bought rolling stock is delivered to an exchange
  siding on the starting track. A terminal takes 160 m of open track, costs $2,500, and
  serves towns and works within 1.5 km; goods go between a works and its terminal by
  cart, at the works' cost. A terminal gets a store for each thing the first train to
  call there handles. Passenger fares are booked with freight. Nothing moves between
  sites except by the player's railway: no wagon roads, no rival lines.
- **The game's panels** (`logistically`): a rate agreed from a works' panel runs 36 months; the
  panel can also ask 15% more. A company town ordered from the panel is 20 houses. A
  route is set by clicking terminals in order; what the train loads at each is worked
  out from who along the route wants what (`Simulation::plan_service`).
- **Trestles and tunnels** (`logistically_land`): track is carried on a timber trestle where
  the formation would stand more than 15 m above the ground, or over water, and goes
  into a tunnel where it would lie more than 24 m below; both are below the old limits
  on earthworks, so a line that was allowed before is still allowed. A trestle may be
  40 m high and 450 m long, a tunnel 1,200 m. Bents stand every 10 m. Fill is never
  tipped into water. A cutting ends 12 m short of a tunnel in an upright face, and an
  embankment 12 m short of a trestle. New track may end on a trestle or in a tunnel but
  may not branch there.
- **Construction supplies** (`logistically_land`): a job can be made to wait for rail, sleepers
  and timber delivered to its railhead, each job keeping its own stock. This is switched
  off until a train carries them there.
- **Scenery** (`logistically`): trees are drawn within about 2.8 km of where the camera looks,
  and not at all from far above; they are felled where ground is cleared for track, works
  or building plots. A buffer stop stands at each dead end and a stand beside each switch.
- **Money** (`logistically_sim`, `logistically_economy`): the company starts with $250,000. One bank
  lends at 8% over ten years, up to half of what the line and its equipment cost, and
  after 18 months no more than six times a year's earnings before interest. Bonds are
  sold only to towns, as part of their aid. A company overdrawn at three month ends
  running goes into receivership, which ends the game: there is no rescue.
- **Aid from towns** (`logistically_sim`): every town but the home town offers a gift ($4,000
  and $120 a household), to buy bonds if it has 80 households or more ($150 a household
  at 5% over 20 years), and half its unsold lots (60 at most), all if a terminal opens
  there by a date: 12 months and a month more for each kilometre from home. It must be
  accepted before the line arrives; a late line gets nothing.
- **Company land** (`logistically_sim`, `logistically_towns`): deeded lots are the company's, at the
  town's assessment. It may put them on sale for settlers to buy, auction them at a
  reserve of 90%, or buy lots from a town's proprietors. Lots sell only in towns the
  line serves.
- **Running costs** (`logistically_sim`): a train's crew costs $250 a month; fuel is $0.12 a
  train-kilometre; repairs $0.06 a locomotive-kilometre and $0.008 a wagon-kilometre;
  track upkeep $35 a kilometre a month. The works train's running counts as
  construction. What a train is said to earn is approximate: freight is credited to the
  train that carried it when it is settled.
- **Signals and dispatching** (`logistically_rail`, `logistically_sim`): the railway signals its own
  junctions. Each track that meets another at a switch gets a path signal facing the
  switch, standing where the tracks are 4.6 m apart (far enough that a train held there
  is clear of the other track, with room for the mast between), and never nearer than
  15 m; the single track on the other side gets none. A track not yet built that far
  gets its signal when it is. Before a train is let up to a signal, the dispatcher
  checks that it would not leave trains waiting on each other; the train that has
  waited longest gets first claim on freed track; a jam still standing after ten
  minutes is untangled by sending one train to a refuge, or reported. A train that
  gives way waits at its refuge until the trains it gave way to have gone by, and is
  not sent to give way to them again until one of them has got somewhere. The
  dispatcher counts the whole block beyond a block signal as part of a leg, and keeps
  refuges clear of block signals that cannot clear. The signals either side of the
  exchange siding at home are path signals, like those at junctions, so that a loop
  laid round the home terminal works; they were block signals, which let a train on to
  the platform only when half the line was empty. A moving train given new orders
  brakes and re-plans. Signals can be placed under standing trains.
- **Timetables** (`logistically_sim`): a train stands at least ten minutes at each call of its
  service. A call that loads freight waits for a full load of it: as long as it takes
  for a train of freight alone, and no more than 12 hours for one that also carries
  people or mail, who never keep a train waiting themselves.
- **Platforms** (`logistically_sim`): people and mail waiting to leave fill a platform or mail
  room to three quarters and no further. Those arriving are set down in the same place
  on their way into town, and a platform crowded to its edge kept them on the train
  for ever.
- **The game's map** (`logistically`): the game lays out its towns and works from the same
  seed as its land, so `--seed 1870` (the default) is the map the simulation's tests
  play.
- **Runs with nobody watching** (`logistically`): a `--shot` run draws to a picture instead of
  a window, keeps the window hidden and does not take the keyboard; `--show` opens the
  window as usual. The `notes` step of `--do` prints the company's whole log and the
  state of every works and train, which a picture cannot show.
