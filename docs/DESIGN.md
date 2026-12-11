# TTUDX design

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
| `ttudx_core` | Shared vocabulary: ids, game time and calendar, money, commodities and handling classes, cargo holds, the stock book, the `Ground` trait, seeded random numbers. |
| `ttudx_land` | Procedural terrain with sparse edits, free-form track alignments, earthworks (cut and fill volumes), the track graph, construction jobs, crews and spoil. |
| `ttudx_rail` | Vehicles and consists as persistent things, blocks and signals, routing, train movement, at scale. |
| `ttudx_industry` | The commodity catalogue and recipes as data, works with tiers and upgrades, production. |
| `ttudx_handling` | Stores (pile, silo, bin, tank, shed, yard), loading and unloading equipment, terminals, and fixed links such as conveyors and aerial ropeways. |
| `ttudx_economy` | Businesses and their needs and rates, proposals and contracts, ownership, the ledger. |
| `ttudx_towns` | Plots, land value, growth around stations, population, labour and company towns. |
| `ttudx_assets` | The Blender pipeline's game side: models loaded by name with stand-ins when missing. |
| `ttudx` | The Bevy game: terrain and track drawing, camera, tools, HUD. |

Simulation crates depend on `ttudx_core` and not on each other unless this table is
changed first. Where two of them must meet, the meeting point is a type in `ttudx_core`
(`Stocks`, `CargoHold`, `Catalog`, ids) or the game crate wires them together.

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
- How new rolling stock reaches the railway (axiom 1): the first train is simply there
  at the start; nothing can be bought yet.
- Who resolves gridlock on single track: the rail simulation keeps trains apart and
  reports who blocks whom, but has no dispatcher to untangle a jam.

## Provisional

Choices made while building the first version of each subsystem. None was set by the
owner; each stands until confirmed or changed.

- **Construction** (`ttudx_land`): a planned segment is worked only once open track
  reaches one end; one crew per segment; cut adds to a spoil pool, fill draws from it,
  any shortfall is bought as borrow; digging stops at 40,000 m3 of spoil on hand.
- **Economy** (`ttudx_economy`): accounts settle monthly; a business with no rival
  carrier accepts up to a 25% markup; a prospect posts what it would pay before any
  track reaches it.
- **Towns** (`ttudx_towns`): towns step every 30 days; prices are 1870s dollars; people
  can leave by road without a railway; unrest in a company town can end in a strike.
- **Industry** (`ttudx_industry`): made on site and not carried: oxygen, electricity,
  sulphuric acid, sulphur, charcoal, glycerine. An upgrade costs 70% of the new tier.
  Iron rail and steel rail are separate goods.
- **Rail** (`ttudx_rail`): a standing train may reverse anywhere; mid-route only on
  track marked for it and long enough. Standing wagons block their stretch of track. A
  moving train reserves about its braking distance plus 300 m plus two minutes' running
  ahead. Vehicles cannot be scrapped. Signals show clear or danger only.
- **Trains in the game** (`ttudx`): the company starts with one works train, which
  shuttles between home and the far end of open track. Speed limit on a curve is set by
  0.65 m/s2 of sideways acceleration, up to 72 km/h.
- **Handling** (`ttudx_handling`): fixed 120 s step; one machine serves one vehicle at
  a time; containers exist from 1956; the contents of a container do not yet count
  toward the wagon's load.
- **Models** (`ttudx_assets`): front is Blender +Y, which is Bevy -Z; a vehicle's
  origin is at the top of the rail, midway between its couplers.
