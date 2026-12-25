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

## Time

Decided by the owner on 24 December 2026: 1:1 time, "no sneaky trickery", as a trial.

There is one clock, in real units. A game second is a second for a train, a crew, a
works and the bank alike; nothing runs on a second clock and no day, month or trip is
shortened. The player changes how fast the one clock runs and nothing else. What this
needs, in the owner's words and order:

1. **Realistic train speeds**, including acceleration and deceleration.
2. **A daily and weekly schedule** for services, chosen by trip length and how often a
   service is wanted. This works up to a line diagram (distance against time of day)
   on which sections of track are booked for a particular time, so that deliveries can
   be planned free of conflicts.
3. **Construction with a basis in reality**: work done only during a shift, and where
   there are several crews, a schedule for them whose result can be watched.
4. **Seasons and cyclical weather**, snow in particular for latitudes that have it. The
   map should be huge enough that only parts of it, by latitude or elevation or both,
   are affected.

Performance is not to be worried about at the start: if the game can only run at 100
times real time and not 3,600, so be it. Faster ways of running the clock come later.

## The country

Decided by the owner on 25 December 2026.

1. **The map is opened up significantly**: 1,024 km or more along each edge, roughly
   square, "not long strips".
2. **The game starts in January by default.** The year from January is the fiscal year.
3. **More trains do not necessarily mean more traffic, but can unlock more economic
   output.** Industries are to be modelled so that this is true.
4. **A launcher** in the manner of Transport Tycoon Deluxe: new game, continue, load a
   saved game; a new game shows map seeds that can be cycled through.
5. **Dirt roads and trails connect the towns**, plausibly: they follow the terrain and
   must deal with obstacles. A river with no bridge may be impassable, which means huge
   detours, or small towns that spring up only to serve the traffic across it.
6. **Towns spawn in logical places.** Something like a tensor describes how viable a
   town is at each location, and towns are more likely where it is high. "Nobody is
   settling a large town in the middle of a desert, it just won't survive."
7. **Water is a resource** that people and industry need. It is drawn from a body of
   water or a river, and rivers may be seasonal.
8. **The interface, the reports and the fit and finish keep growing.** What people need
   to run a transport business is well known from the games that came before; "be
   creative and dig deep".
9. **In wild, largely unregulated country roads go where they want to go**, "akin to
   slime molds finding their way". A road runs in a straight line on level ground only
   if the settlements are themselves laid out on a grid.
10. **Land claims change that.** When claims start to appear, roads must veer round
   things that are not obstacles. The map itself can be carved into arbitrary ownership
   polygons. Where a model is followed it may be the Quebec style (thin strips running
   back from a river) or the block and grid style of the Midwest, "or both".
11. **There are governing bodies above the towns**, akin to states or provinces, and they
   may have different strategies for allocating land.

## Charting a line

Decided by the owner on 25 December 2026. When the player is charting out a path, they
are to see what it would cost, in these terms:

1. **Terrain modification**, "including but not limited to blasting, tunnelling,
   requirements for fill or other shoring, think civil engineering here, bridges are
   just one component".
2. **Land acquisition or rights costs**, "presented with options for both should the
   owner be willing to negotiate. We may need to simulate owners and how that property
   passes down through inheritance, transfer/sale, bankruptcy, etc."
3. **Presumed risks** "due to weather patterns, hazards like landslides or avalanches,
   where these should be advised and can be remediated by adjusting the path or adding
   additional structures (at additional cost)".
4. **Operating and maintenance costs**, "where some options may require significant
   upkeep (e.g. fancy bridge) versus an alternative like just filling in a gorge or
   valley which could have higher up-front costs".
5. **Construction time**, approximated "in some kind of unit like 'experienced crew
   days', where 'crew' is some kind of unit like 100 people. As technology improves, a
   team of 10 people might do 20 units of work per day, as they have heavy equipment and
   such. It's just a baseline."

## Landscape and planned construction

Decided by the owner on 24 December 2026.

1. **The landscape approaches a model railroad**: "a ton of detail worked into make
   things visually interesting".
2. **What is demolished shows it.** Things that have to be cleared, like rocks or trees,
   have versions for each state of their destruction: "Trees need to be cut down, rocks
   drilled and blown up".
3. **Building is planned before it is begun.** Track is not built as soon as it is
   drawn. It is slated as a construction project, "where the user can add/remove/tweak
   what's in there, then get cost estimates, then schedule crews, then fire it off".
4. **Fill that has to be brought in is highlighted while planning.**
5. **The company starts with one in-house construction crew with basic equipment.**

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
| `logistically_core` | Shared vocabulary: ids, game time, the calendar, weekdays and clock times, money, commodities and handling classes, cargo holds, the stock book, the `Ground` and `Sky` traits, seeded random numbers. |
| `logistically_land` | Procedural terrain with sparse edits, the trees and rocks that stand on it and the earth over its bedrock, free-form track alignments, earthworks (cut and fill volumes), the track graph, construction projects and their estimates, jobs, gangs and spoil. |
| `logistically_rail` | Vehicles and consists as persistent things, blocks and signals, routing, train movement, at scale. |
| `logistically_industry` | The commodity catalogue and recipes as data, works with tiers and upgrades, production. |
| `logistically_handling` | Stores (pile, silo, bin, tank, shed, yard), loading and unloading equipment, terminals, and fixed links such as conveyors and aerial ropeways. |
| `logistically_economy` | Businesses and their needs and rates, proposals and contracts, ownership, the ledger. |
| `logistically_towns` | Plots, land value, growth around stations, population, labour and company towns. |
| `logistically_climate` | Seasons and weather as a function of place and time: temperature by latitude, elevation and day of the year, passing weather, snow lying and melting, sunrise and sunset. Answers the `Sky` question in `logistically_core`. |
| `logistically_region` | The country at large, at a coarse grain: rivers and lakes and how they run through the year, where water can be had, how well a town could live at each place, the provinces and how each surveys and grants its land, and the roads and trails between towns. Reads the ground and the sky through `logistically_core`. |
| `logistically_sim` | The whole simulation in one headless value: owns one of each subsystem above, advances them together and carries goods, people and money between them. The only simulation crate that depends on the others. |
| `logistically_assets` | The Blender pipeline's game side: models loaded by name with stand-ins when missing. |
| `logistically` | The Bevy game: terrain and track drawing, camera, tools, HUD. |

Subsystem crates depend on `logistically_core` and not on each other unless this table is
changed first. Where two of them must meet, the meeting point is a type in `logistically_core`
(`Stocks`, `CargoHold`, `Catalog`, `Sky`, ids), and `logistically_sim` wires them together. The game
crate draws a `logistically_sim::Simulation` and gives it the player's orders; it holds no
rules of its own.

## Conventions in the simulation

- Plan coordinates are metres, `x` east and `z` south, with the world centred on the
  origin. Heights are metres above sea level (`SEA_LEVEL` is zero).
- Time is `GameTime`, in game seconds, and a game second is a real one (see Time). A
  subsystem is told the current time and chooses its own step; nothing may assume it is
  called once per game second. `Calendar` gives the date, the weekday and the time of
  day; anything that happens by the clock or the week uses `TimeOfDay` and `Weekdays`.
- Weather is asked of a `Sky` (`logistically_core`), by place, elevation and time. A
  subsystem that weather affects takes a `&dyn Sky`; `Steady` stands in where there is
  no climate.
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
- Where on the map the company begins and how far north the map lies. The map is to be
  1,024 km or more square (see The country); at that size it spans about 9.4 degrees of
  latitude, 7 to 9 C from end to end. Home is at 43 N until the owner says otherwise.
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
- How service is rewarded. The owner has set the direction (see The country): more trains
  do not of themselves bring more traffic, but better service can unlock more output.
  A service can be given a timetable (see Trains by the clock), which cures a train
  shuttling empty; what a works or a town does with better service is being built and is
  Provisional until confirmed.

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
- **Scenery** (`logistically`): the trees and rocks drawn are the land's own (see What stands
  on the land), each in the model for its stage: standing, felled or a stump; whole,
  drilled or blasted. A tree in the way of planned track stands until a gang fells it.
  They are drawn within 1.6 to 2.8 km of where the camera looks and not at all from
  more than 7 km off. Grass, flowers, ferns, bushes, dead wood, reeds and loose stones
  are the game's own: they follow from the seed and the lie of the land, reach 480 m
  from the camera, and no rule knows of them. A buffer stop stands at each dead end and a
  stand beside each switch.
- **The lineside** (`logistically`): drawn from the simulation and no part of its rules. Open
  track has telegraph poles every 50 m, a post each kilometre, culverts under banks
  that cross a hollow, fences beside town lots, crossings with whistle posts, and a
  section house every 8 km. Planned track is staked every 30 m. A railhead has its camp of
  tents, stacks of rail and sleepers and men at work, with a powder magazine where the
  cutting ahead is more than 6 m deep.
- **The ground** (`logistically`): coloured in the shader from the lie of the land and what has
  been done to it: grass, dry ground, the floor of a wood, rock where it is steep, fresh
  earth where it has been dug and filled. Snow lies above a line the climate gives for
  where the camera looks.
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
- **The clock in the game** (`logistically`): the one clock runs at eight speeds, on keys 1
  to 8 with - and = to step: real time, 10 seconds, 1 minute, 10 minutes, 1 hour,
  4 hours, 1 day and 5 days a second. The HUD shows the weekday and the time to the
  minute up to an hour a second, and to the hour beyond. A frame spends at most 24 ms
  running the simulation; when the speed asked for needs more, the clock runs as fast
  as that allows and the HUD says what pace it is keeping. The game still starts at
  4 hours a second.
- **Climate** (`logistically_climate`): the weather follows from a seed, the calendar and the
  latitude of the map's origin, and nothing of it is saved. The reference is the lowlands of
  eastern North America, a degree colder than today: at 45 N and sea level January averages
  about -6 C and July 22 C, with 920 mm of rain and snow a year. Air cools 6 C for each
  kilometre of height. Each winter's snow is reckoned from bare ground on 23 August, on a
  grid of points 32 km apart and 100 m of height; ground counts as snow-covered from 2.5 cm.
  The ground is too hard to dig after a run of hard frost, later under deep snow. Clocks
  keep local solar time over the whole map. A place's outlook is drawn from the 15 winters
  before the game begins. In the lowlands snow lies all winter from about 45 N and does not
  last south of about 41 N, so a map needs some 450 km from north to south for latitude
  alone to tell, and 1,100 km for its south to see almost none. Wind, drifting and rain
  shadow are left out. Forecasts are made under the usual sky (`Climate::usual`), which
  knows what past winters were like and nothing of the storms to come; it never rains
  under it, so a forecast counts no hours lost to wet weather.
- **Gangs and shifts** (`logistically_land`): with `Rules::labour` set, construction is worked
  by gangs of men, 40 unless hired otherwise, at man-hours taken from period practice: 0.65
  a cubic metre dug or placed, 1.5 a metre of track. The usual week is ten hours from seven,
  Monday to Saturday, by daylight; lamps and a second or third shift cost a premium, and a
  job may keep hours of its own. Frost stops digging, deep snow stops all work above ground,
  and hard rain slows it; boring a tunnel minds none of them. Each gang works down a queue
  of jobs, and one that roams then takes the oldest order that needs it. Several gangs may
  grade one job at once, 3 m of line to a man, but rails go down only at the railhead;
  ground may be graded up to 30 km ahead of open track. Contract prices already hold an
  ordinary day's wages, so only premiums, time lost to weather, board for gangs idle all
  day ($0.50 a man) and hiring ($5 a man) are charged on top. A forecast works a sketch of
  the company forward and says when each job will start and open. The simulation switches it on (see Building by gangs); the land
  crate's own default leaves it off.
- **Trains by the clock** (`logistically_sim`): a service may be given a timetable, a list of
  clock times each on a set of weekdays; without one it goes round as fast as it can. Each
  departure is one turn round the stops, and between turns the train stands at the first.
  The clock sends the train and not the load: it loads what comes until it is due out, and
  at any stop, once free to go, finishes loading what is there and waits neither for more
  goods nor for room in a full yard. It never leaves early; a late train leaves as soon as
  it can; a turn not begun when the next is due is dropped and logged. Within five minutes
  counts as on time. Departures can be worked out from "so many a day" or "a week": spread
  evenly over the hours trains run (06:00 to 20:00 unless changed), with a tenth added to
  the time a turn takes, which is the average of the last five; what one train cannot do
  is refused, saying what it could. Where every train was is kept for 15 days, for a graph
  of distance against time that shows booked turns beside what happened. Nothing yet
  checks one train's timetable against another's.
- **Period running** (`logistically_rail`): `Rules::period()` with `rolling_stock_period.ron`
  runs trains as about 1870: plain-bearing resistance of 8 lb a ton, pull limited by the
  weight on the drivers (a quarter of it on a dry rail, a third with sand at starting),
  hand brakes on freight cars of which a crew can work five in a stop, air brakes on
  coaches, freight at 20 mph and passengers at 35. A 4-4-0 keeps about 295 t moving behind
  its tender up 1%, 150 t up 2% and 90 t up 3%. No train runs faster than it can stop in
  600 m, so trains creep downhill. A stalled train stands on its brakes until it is
  lightened or the rail improves. Snow, ice and closures are set edge by edge
  (`EdgeCondition`); a train with a closed edge ahead goes another way or stops short of
  it, unless it is too close to stop. `plan_run` works out a run in advance to within
  about a second of what a lone train does. The simulation runs on these rules; the rail crate's default
  rules keep the first version's running.
- **Timetables and the line diagram in the game** (`logistically`): a train's card has a page
  for its timetable, asked for as so many turns a day or a week (48 at most), on working
  days or every day, in the usual hours or day and night. The times are shown before they
  are set, and what one train cannot do is refused in the simulation's words. V, or a
  button on the card, opens the line diagram of the train's run: stations down the side by
  distance, a day from midnight or a week from Monday across, what ran in solid lines, what
  is booked in dashes, and turns that did not run in red with crosses. The hours outside
  those trains usually run are darker. It follows the clock until the player steps to
  another day, looks at the simulation once a second and is painted again only when
  something has changed. The train it was opened for is blue, the next two orange and
  green, and any more grey. Rectangles of distance by time can be painted under the lines,
  ready for booked sections of track; nothing books any yet.
- **What stands on the land** (`logistically_land`): trees and rocks follow from the seed and
  the untouched ground, a 240 m square at a time (about 137 trees to a square of thick
  wood), and nothing is kept for those nobody has touched. A tree is standing, then
  felled, then a stump, then gone; a rock is whole, then drilled, then blasted, then
  gone; neither ever goes back. Earth lies over bedrock, deep in the lowlands and valley
  bottoms, thin on steep and high ground and absent where rock shows, so a cutting is
  part earth and part rock. Rock takes about 4 man-hours a cubic metre to drill by hand,
  fire and muck out, with 0.4 kg of black powder, against 0.65 for earth. The figures for
  felling, hauling and grubbing are judgements of what men did with the hand tools of
  about 1870.
- **Clearing the line** (`logistically_land`): whatever stands where ground is dug, filled or
  levelled is taken out altogether. Within 13 m of the centreline the other trees are
  felled and hauled off and their stumps left, under a trestle too; other rocks are left
  alone, and nothing is touched over a tunnel. Trees are felled and rocks drilled 120 m
  ahead of the grading face, and trunks hauled and rocks blasted 40 m ahead. The crews of
  the first version (no `Rules::labour`) clear as they go and take the same hours and
  money as before.
- **Construction projects** (`logistically_land`, `logistically`): track drawn with the track tool
  joins a project as a plan. It is in the track graph, so more can be surveyed from its
  ends, but nobody works on it. While it is a plan, or has a day set to start, pieces can
  be taken out and the line raised or lowered where two pieces meet, which trades cut
  against fill. An estimate works the project forward on a sketch of the company, after
  everything else on order and by the rules that will build it, and gives the cost by
  heading, when it would start and finish, and the balance of earth: what is cut, what is
  filled from the project's own cuts and from spoil on hand, and what must be brought in
  and at what price. It warns of no gang, no way to reach the work, too little money, too
  much spoil and a finish too far off. A project is started at once or on a day; the
  estimate made then is kept and what it takes is counted beside it. Where work is done
  by gangs, a project with no gang assigned does not start. In steady weather the
  estimate for the opening line was within 0.1% of what building it took. The estimate
  knows the fill brought in for each piece, not where along the piece it goes.
- **The company's gangs and hired ones** (`logistically_land`): not set by the owner. The gang
  the company starts with is its own. A gang hired later is a contractor's: $5 a man to
  bring to the work, and a quarter more than the wage for each hour it works. Neither a
  gang nor an outfit can be bought with money the company has not in hand.
- **Outfits** (`logistically_land`): not set by the owner beyond the first. Every gang comes with
  the basic outfit: picks, shovels, barrows and carts, axes and saws, hand drills and
  black powder. Three better ones can be bought for a gang, and the old one is worth
  nothing after: horse scrapers ($4,000, earth 1.8 times as fast), a steam shovel ($9,000,
  earth 2.5 times, loading blasted rock 3 times) and steam drills with dynamite ($5,000,
  drilling 4 times, mucking 1.3 times). Their prices and paces are judgements. They make
  no difference yet to trestles or tunnels.
- **Tonnage rating** (`logistically_sim`): an engine is rated for each leg of its service by
  the hardest grade and curve on it: what it can keep moving at 8 mph with four-fifths of
  dry adhesion and 1.4 times the usual rolling resistance. Loading stops at the rating,
  with people's places kept first. A service whose empty wagons are too heavy even on dry
  rail is refused; one over its winter rating is warned. The land's 3% limit stands:
  steepness is paid for in tonnage. Speed and margins are judgements.
- **Weather on the line** (`logistically_sim`): each hour every stretch of track gains or
  loses snow with the weather there, up to three times as deep in cuttings. From 5 cm
  trains slow, and at 35 cm the line shuts until section men dig it out at the company's
  cost or it melts. Passing trains keep it clear. Wet, frost and ice cut adhesion, so a
  train within its rating can still stall on ice, and the log says so. There is no wind
  yet. Depths, rates and adhesion are judgements. Home lies at 43 N until the owner says
  otherwise.
- **The April start** (`logistically_sim`): the game begins on 1 April 1870, so a new company
  has a full season before frost. The first yearly statement covers nine months.
- **Building by gangs** (`logistically_sim`): the company begins with one gang of forty,
  working ten hours by daylight, Monday to Saturday; frost stops digging and deep snow
  stops work. The opening line takes about 74 days. More gangs can be hired. A gang with
  nothing to build must still be fed, which is a running cost and not property, and
  receivership pays all gangs off. Yards and town plots are kept clear of trees.
  Forecasts and estimates use the usual weather for the season, never the actual days to
  come. Period running, gangs, the climate and timetables on planned runs are all
  switched on in the simulation as of this entry.
- **Booking the line** (`logistically_sim`): the track is cut into sections that one train
  at a time may have: single track between passing places, each road of a loop, and each
  platform. A timetable books every section for every departure on the days it runs, with
  two minutes kept clear either side. Trains booked earlier have first claim and are never
  retimed for later ones; a later train is fitted round them by taking the other road,
  waiting in loops or at stops for up to an hour, or, in a proposal, leaving up to two
  hours earlier or later. A timetable that still conflicts is refused with the reason, and
  may be set only by insisting, which is a separate order; its conflicts are kept and
  shown. On the day a booked train keeps its place for ten minutes. After that, like a
  train with no timetable, it leaves a stop only if it can clear the line, or reach a loop
  and stand there, before the next booked train. The simulation does this by deciding when
  trains leave stops and loops; the rail crate's dispatcher is unchanged and still settles
  whatever is left. The margin, the grace and the limits on waiting and moving are
  judgement, and are in `logistically_sim`'s `rules.rs`. A departure is moved only to a
  time that is clear; otherwise it stays, and the player is told why and how many turns
  would fit. Waits count toward the time a turn takes. A train rests at its first stop
  between turns and has that platform booked all the while, so two trains that begin at a
  one-platform terminal shut each other out; the refusal says so. The line diagram shows
  the past as it was booked at the time. Timetables are checked against the bookings in
  force, not against a fresh guess at them, and a train that runs clear keeps its times:
  a proposal changes them only to save more than ten minutes a departure. Bookings are
  drawn again only for a train running more than five minutes behind them. Not done:
  trains are not planned jointly, so the first booked may make a later one wait more than
  it need; a train that grows quicker keeps its old, longer bookings until its timetable
  is set again; and the first bookings of a new timetable use all-day averages of how
  long stops take, so quoted waits can shift in its first week or two.
- **Where towns are** (`logistically_region`): the whole map is surveyed once in cells of
  about 4 km. Each cell has five layers from 0 to 1: fresh water through the driest
  months, land that feeds people, ground to build on, ways of getting about before the
  railway, and a climate people will bear. Want of water, of building ground or of a
  bearable climate is fatal; land, ways and plentiful water make up for one another. Rain
  stands in for wells and small brooks, at no more than 0.6 of a river. Each cell also has
  a carrying capacity: about a quarter of the people the country round could feed (14 to
  the square kilometre on the best ploughland), more where boats, a harbour or a pass
  bring in trade, and never more than the water allows. Towns are drawn from a seed,
  likelier where viability is high; size is the capacity times luck, cut down by the
  trade that larger neighbours take. A test country of 1,048 km gives about 500 to 600
  towns, a dozen or so of them over 10,000 people and the largest 65,000 to 80,000, which
  may be too large for "vast land, small towns". Mines, junctions and ferries are added
  as attractions or proposals and are supplied from outside, so a camp can stand in a
  desert. All the numbers are judgement or recalled figures, in `viability::Rules`. Not
  yet joined to the simulation, and not yet tried on the game's own terrain and climate.
- **Regions of climate** (`logistically_climate`): the country runs from desert to wet.
  Every seed has a dry quarter and a wet one, 350 to 410 km from home on different sides
  of it, and a direction in which rain goes over from winter to summer, all bent by
  seeded noise. In the three seeds measured, 8 to 12% of the map at sea level has under
  250 mm a year, 10 to 14% has 250 to 500, and 5 to 12% has over 1,400. Within 48 km of
  the origin the weather is exactly the reference climate; the regions have full play
  from 160 km. Dry country has fewer and lighter falls, clearer skies, summers up to 3 C
  hotter and a wider daily swing. Rain increases with height to 2,500 m and lessens
  above, most steeply in dry country, so mountains in a desert are far wetter than the
  plain. `Sky::normals` gives each month's mean temperature and water directly, and the
  weather averages to it within 3% and 0.3 C over 800 years. `Kind::of` and `describe`
  turn normals into a name and a sentence. The climate does not see the terrain, so there
  is no rain shadow and deserts do not line up with mountains. The usual sky still never
  rains; at home that makes forecasts of earthwork at most 1% too hopeful in any month.
- **Roads** (`logistically_region`): roads are found over a 1,024 m grid by least hours
  for a loaded wagon, the largest places first, and a road already made counts for 0.6 of
  new ground, so trunks form. Every place that can be reached is joined; a further road
  is made where trade repays it or the way round costs four times the direct way. A river
  is forded up to 0.75 m deep and 1.5 m/s, and ferried up to 1,000 m wide and 2 m/s where
  it can be forded in fewer than eight months; otherwise there is no way over. Lakes and
  the sea are never crossed and no bridge exists at the start; a bridge can be added and
  the routes it changes are found again. Traffic is people times people over the square
  of the hours between them; 5 wagons a day make a wagon road and a quarter of one a cart
  track, and less is a pack trail, as is ground too steep for wheels. A ford or ferry
  with 5 wagons a day and no place within 8 km calls for a settlement. A team hauls 1
  tonne on a wagon road at 4 km/h and 0.75 on a cart track at 3.2, and comes home empty.
  A ford a little too deep is simply shut and wagons go the long way round; mud, snow and
  ice do not yet affect the roads. Not yet joined to the simulation; trade strength and
  the class thresholds were set on made-up towns.
- **Water** (`logistically_region`): rivers and lakes are worked out from the ground and
  the climate's monthly normals on cells of about 1 km (4 km for a preview), the same
  every year. Snow lies until the thaw; some rain sinks and comes out later as springs,
  a tenth of it evenly all year. A stream is a river from a mean of 1 m3/s and is dry in
  a month below 0.07. A hollow 30 m deep and 12 km2 wide is a lake if its climate can
  fill it, and otherwise a salt lake, a seasonal lake or a pan; shallower ones are taken
  as cut through. Rivers are narrower and deeper where hills shut them in, fords are at
  riffles, and ice bears a wagon at 25 cm. Up to 30% of a river's flow may be taken at
  any place, half of a lake's outflow, and half of what sinks into 3 km2 round a well.
  Upstream takes first; at one place people come first, then locomotives, then works.
  Salt water supplies nothing, and wells do not lower rivers. A town uses 25 litres a
  head a day without mains and 200 with them. There are no drought or flood years. Not
  yet joined to the simulation, and the rivers are not yet carved into the fine ground.
