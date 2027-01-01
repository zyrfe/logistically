//! The country at large: its rivers, settlements, provinces, holdings and roads, founded
//! from the seed, and the questions a railway asks of it when it draws a line.
//!
//! A game is one of two kinds, fixed when it is made. A bare game ([`Simulation::new`]) has
//! no country: its land has the old home in the middle, and it makes up its own few towns.
//! A game in a country ([`Simulation::in_country`]) is played on the open land a country was
//! founded on, and its towns are the country's settlements. For tests, a bare game can have
//! a country laid over it ([`Simulation::lay_country_over`]).
//!
//! A [`Country`] is worked out and never saved. It takes many seconds to found, so it can be
//! done on another thread: a [`Commission`] is everything that takes. What has happened to
//! the country since is kept in a [`CountryRecord`], which is saved. A loaded game has the
//! record and not yet the country: [`Simulation::commission_country`] and
//! [`Simulation::adopt_country`], or [`Simulation::survey_country`] here and now, bring it
//! back as it was. A game played in the country waits for it; one with a country laid over
//! it goes on without.
//!
//! - `home`: where a company begins in a country.
//! - `settle`: a game in a country: its towns, prospects and first track.
//! - `names`: what the settlements are called.
//! - `views`: the country as plain data for a map.
//! - `land`: who holds the land along a line, and what they would take for it.
//! - `hazards`: what the weather and the ground may do to a line.
//! - `project`: all of it at once for a planned project, with what it takes to build.
//! - `strikes`: what they do to the open line, and putting it right.
//! - `dealings`: asking the owners for the land, or having it taken by law.
//! - `possession`: what ground the gangs may work on.
//! - `charters`: what the governments give, charge and forbid.
//! - `waters`: the surveyed rivers and lakes handed over to be cut into the ground, and
//!   asked about as they lie there.
//! - `water`: who draws water, from where, and what going short means.
//! - `woods`: who cuts the forest, what is kept open, and what is left.
//! - `words`: laws, titles and tempers in words.
mod charters;
mod dealings;
mod hazards;
mod home;
mod land;
mod names;
mod possession;
mod project;
mod settle;
pub(crate) mod strikes;
mod views;
mod water;
mod waters;
mod woods;
mod words;

pub use charters::{CharterView, GrantsView};
pub(crate) use dealings::Dealings;
pub use dealings::{CharterWanted, DealingView, LandState, LineDealt, LotStateView, ProjectLandView, RightHeldView};
pub use hazards::{HazardView, HazardsView, RemedyView};
pub use home::HomeChoice;
pub use land::{ClaimView, HolderKind, LineLandView, LineProvinceView, LotLandView, RightView};
pub use project::{ProjectAnswer, ProjectLine};
pub use settle::HomeView;
pub use strikes::{ClosureCause, ClosureView, GuardOffer, HazardRecordLine, HazardRecordView, StrikeEvent};
pub(crate) use strikes::{Reach, Strikes, time_words};
pub use views::{
    BorderView, CoastView, CountryView, LakeView, ProvinceView, RiverView, RoadCrossingView, RoadView, SettledLandView, WaterMonths,
    SettlementView,
};

pub(crate) use water::Water;
pub use water::{WaterNeed, WaterSourceKind, WaterSourceView, WaterUseView, WaterUser, WaterView};
pub use waters::surveyed_water;
pub(crate) use woods::Woods;
pub use woods::{Feller, Felling, Growth, LineWoodsView, WoodsKindView, WoodsPlaceView, WoodsStretchView, WoodsView, WoodsYearView};

use crate::rules::CountryRules;
use crate::{Outcome, Refusal, Simulation};
use glam::DVec2;
use logistically_climate::Climate;
use logistically_core::TownId;
use logistically_land::{Cover, Forest, Terrain, Watercourses, WORLD_HALF};
use logistically_region::holdings::{self, Draw, Holdings};
use logistically_region::viability::{self, Attraction, Rank, Settlement, Viability};
use logistically_region::{Courses, Hydrology, Place, Provinces, Roads, hydrology, provinces, roads};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// How closely the country is looked at. Another grain gives other rivers and so another
/// country: a game keeps the one it was founded with.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Grain {
    /// A coarse survey, for tests and trials that want a country in a few seconds. It is not
    /// the country of a game at the full grain: to show a seed, use [`preview_country`].
    Preview,
    /// For play.
    Full,
}

/// The steps of founding a country, in the order they are taken.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum FoundingStage {
    Rivers,
    Prospects,
    Settlements,
    Provinces,
    Holdings,
    Roads,
}

impl FoundingStage {
    pub const ALL: [FoundingStage; 6] = [
        FoundingStage::Rivers,
        FoundingStage::Prospects,
        FoundingStage::Settlements,
        FoundingStage::Provinces,
        FoundingStage::Holdings,
        FoundingStage::Roads,
    ];

    /// What to show while it goes on.
    pub fn words(self) -> &'static str {
        match self {
            FoundingStage::Rivers => "Surveying the rivers",
            FoundingStage::Prospects => "Looking for places to live",
            FoundingStage::Settlements => "Settling the towns",
            FoundingStage::Provinces => "Drawing the provinces",
            FoundingStage::Holdings => "Parcelling out the land",
            FoundingStage::Roads => "Wearing in the roads",
        }
    }
}

/// One of a bare game's own towns, as the country laid over it was told of it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct HomeTown {
    pub town: TownId,
    pub name: String,
    pub at: DVec2,
    pub people: f64,
}

/// What a saved game keeps of its country: how to found it again, and what has happened to
/// it since.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub(crate) struct CountryRecord {
    pub grain: Grain,
    /// The towns of the bare game it was laid over. None in a game played in the country.
    pub homes: Vec<HomeTown>,
    pub holdings: holdings::Record,
    pub roads: roads::Record,
}

/// Everything needed to found a country, apart from the simulation, so that it can be done
/// on another thread.
#[derive(Clone)]
pub struct Commission {
    seed: u32,
    /// The year the game began, in which the country is as it was settled.
    begins: i32,
    /// The year to carry it forward to.
    year: i32,
    grain: Grain,
    /// Whether it is founded on the open land, and not on a bare game's.
    open: bool,
    climate: Climate,
    homes: Vec<HomeTown>,
    rules: CountryRules,
    record: Option<CountryRecord>,
}

/// A place where people live, the country's own or one of the simulation's towns.
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct CountryPlace {
    pub id: TownId,
    pub name: String,
    pub settlement: Settlement,
    /// Whether it is one of the simulation's own towns.
    pub home: bool,
}

/// A country half founded: the lie of it, with the people and the governments, before the
/// land is parcelled out and the roads are worn in. It can be shown, and carried on with on
/// any thread.
pub struct Groundwork {
    seed: u32,
    begins: i32,
    year: i32,
    grain: Grain,
    rules: CountryRules,
    record: Option<CountryRecord>,
    /// The ground the survey was made on, with no river cut into it, and the same with the
    /// rivers cut, which is what a game is played on. A bare game's land is never cut, and
    /// then the two are alike.
    ground: Terrain,
    cut: Terrain,
    sky: Climate,
    waters: Hydrology,
    courses: Courses,
    viability: Viability,
    homes: Vec<HomeTown>,
    places: Vec<CountryPlace>,
    provinces: Provinces,
    timings: Vec<(FoundingStage, f64)>,
}

/// The country, founded.
pub struct Country {
    seed: u32,
    begins: i32,
    grain: Grain,
    rules: CountryRules,
    /// The untouched ground as it was surveyed, and with the rivers cut into it: what the
    /// company digs changes nothing here.
    ground: Terrain,
    cut: Terrain,
    /// What grew on it before anybody felled any.
    cover: Cover,
    /// What of that farmers must clear, for each cell of the holdings.
    wild: Vec<woods::Wild>,
    sky: Climate,
    waters: Hydrology,
    viability: Viability,
    homes: Vec<HomeTown>,
    /// The country's settlements, the largest first, and then the simulation's towns.
    places: Vec<CountryPlace>,
    holdings: Holdings,
    roads: Roads,
    owners: logistically_region::owners::Rules,
    desk: Mutex<hazards::Desk>,
    timings: Vec<(FoundingStage, f64)>,
}

/// The ground a country is founded on, and a game in one is played on.
fn open_ground(seed: u32) -> Terrain {
    Terrain::open(seed)
}

impl Commission {
    /// The country of a new game with this seed, as it is on the game's first day.
    pub fn of(seed: u32, start_year: i32, grain: Grain) -> Commission {
        Commission {
            seed,
            begins: start_year,
            year: start_year,
            grain,
            open: true,
            climate: home::opening_sky(seed, start_year),
            homes: Vec::new(),
            rules: CountryRules::default(),
            record: None,
        }
    }

    pub fn grain(&self) -> Grain {
        self.grain
    }

    /// Founds the country. `begun` is told of each stage as it begins.
    pub fn found(self, begun: &mut dyn FnMut(FoundingStage)) -> Country {
        self.groundwork(begun).finish(begun)
    }

    /// Founds as much of the country as a map of it at the start of a game needs: the rivers,
    /// the settlements and the provinces. [`Groundwork::finish`] does the rest.
    pub fn groundwork(self, begun: &mut dyn FnMut(FoundingStage)) -> Groundwork {
        let Commission { seed, begins, year, grain, open, climate: sky, homes, rules, record } = self;
        let wide = u64::from(seed);
        let ground = if open { open_ground(seed) } else { Terrain::new(seed) };
        let mut clock = Clock { begun, timings: Vec::new() };

        let (courses, waters, cut) = clock.time(FoundingStage::Rivers, || {
            let rules = match grain {
                Grain::Preview => hydrology::Rules::preview(),
                Grain::Full => hydrology::Rules::default(),
            };
            let mut waters = Hydrology::survey(&ground, &sky, WORLD_HALF, &rules);
            let cut = if open {
                let (rivers, lakes) = surveyed_water(&waters);
                let fit = Watercourses::fit(seed, WORLD_HALF, &rivers, &lakes);
                let refused = waters.refit(&waters::fitted(&fit));
                debug_assert!(refused.is_empty(), "rivers that could not be moved: {refused:?}");
                let lakes = waters::filled(&fit);
                let cut = Terrain::carved(Arc::new(fit));
                let refused = waters.refit_lakes(&lakes, &cut);
                debug_assert!(refused.is_empty(), "lakes that could not be moved: {refused:?}");
                cut
            } else {
                ground.untouched()
            };
            // Taken of the rivers and lakes where they now lie, for it is a copy.
            (Courses::of(&waters), waters, cut)
        });
        let living = viability::Rules::default();
        let mut viability =
            clock.time(FoundingStage::Prospects, || Viability::survey(&ground, &sky, &waters, WORLD_HALF, &living));
        let places = clock.time(FoundingStage::Settlements, || {
            // Settled first and told of the simulation's towns after, or the pull of those
            // would raise other towns on the same ground.
            let settlements = viability::settle(wide, &viability, &living);
            let near = |home: &HomeTown| Attraction {
                at: home.at,
                pull: (home.people / living.attraction_people).clamp(0.0, 1.0),
                radius: rules.home_radius,
                words: home.name.clone(),
            };
            viability.set_attractions(&homes.iter().map(near).collect::<Vec<_>>());
            gather(wide, settlements, &homes, &living, &rules)
        });
        let settlements: Vec<Settlement> = places.iter().map(|p| p.settlement.clone()).collect();
        let provinces = clock.time(FoundingStage::Provinces, || {
            Provinces::found(wide, &ground, &waters, &courses, &settlements, WORLD_HALF, &provinces::Rules::default())
        });
        let timings = clock.timings;
        Groundwork {
            seed, begins, year, grain, rules, record, ground, cut, sky, waters, courses, viability, homes, places, provinces, timings,
        }
    }
}

impl Groundwork {
    pub fn grain(&self) -> Grain {
        self.grain
    }

    /// The forest that grows in this country's climate.
    pub fn forest(&self) -> Arc<Forest> {
        Arc::new(Forest::new(self.seed, &self.sky))
    }

    /// The seconds each stage took.
    pub fn timings(&self) -> &[(FoundingStage, f64)] {
        &self.timings
    }

    /// Founds the holdings and the roads, and with them the whole country: the same one that
    /// [`Commission::found`] gives.
    pub fn finish(self, begun: &mut dyn FnMut(FoundingStage)) -> Country {
        let Groundwork {
            seed, begins, year, grain, rules, record, ground, cut, sky, waters, courses, viability, homes, places, provinces, timings,
        } = self;
        let wide = u64::from(seed);
        let settlements: Vec<Settlement> = places.iter().map(|p| p.settlement.clone()).collect();
        let mut clock = Clock { begun, timings };
        let holdings = clock.time(FoundingStage::Holdings, || {
            let mut held = holdings::Rules { settled_year: begins, ..holdings::Rules::default() };
            if grain == Grain::Preview {
                held.cell = rules.preview_holdings_cell;
            }
            let mut holdings =
                Holdings::found(wide, &ground, &waters, &courses, &viability, &settlements, provinces, &held);
            if let Some(record) = &record {
                holdings = holdings.replay(&record.holdings);
            }
            holdings.advance(year);
            holdings
        });
        let roads = clock.time(FoundingStage::Roads, || {
            let mut ways = roads::Rules::default();
            if grain == Grain::Preview {
                ways.cell = rules.preview_roads_cell;
            }
            if let Some(record) = &record {
                return Roads::restore(&record.roads, &ground, &waters, &holdings, WORLD_HALF, &ways);
            }
            let ends: Vec<Place> =
                places.iter().map(|p| Place { id: p.id, at: p.settlement.at, people: p.settlement.people }).collect();
            Roads::lay(&ends, &ground, &waters, &holdings, WORLD_HALF, &ways)
        });
        let timings = clock.timings;
        // A country laid over a bare game has that game's old woods, not a forest.
        let cover = Cover::new(seed);
        let cover = if ground.is_open() { cover.with_forest(Arc::new(Forest::new(seed, &sky))) } else { cover };
        let mut country = Country {
            cover,
            wild: Vec::new(),
            seed,
            begins,
            grain,
            rules,
            ground,
            cut,
            sky,
            waters,
            viability,
            homes,
            places,
            holdings,
            roads,
            owners: logistically_region::owners::Rules::default(),
            desk: Mutex::default(),
            timings,
        };
        country.wild = country.look_at_the_wild();
        country
    }
}

/// Times the stages of a founding and tells of each as it begins.
struct Clock<'a> {
    begun: &'a mut dyn FnMut(FoundingStage),
    timings: Vec<(FoundingStage, f64)>,
}

impl Clock<'_> {
    fn time<T>(&mut self, stage: FoundingStage, work: impl FnOnce() -> T) -> T {
        (self.begun)(stage);
        let start = Instant::now();
        let done = work();
        self.timings.push((stage, start.elapsed().as_secs_f64()));
        done
    }
}

/// The country's settlements with their names, and the simulation's towns after them.
fn gather(seed: u64, settlements: Vec<Settlement>, homes: &[HomeTown], living: &viability::Rules, rules: &CountryRules) -> Vec<CountryPlace> {
    let taken: Vec<&str> = homes.iter().map(|h| h.name.as_str()).collect();
    let names = names::names(seed, settlements.len(), &taken);
    let own = (rules.first_settlement..).zip(names).zip(settlements).map(|((id, name), settlement)| CountryPlace {
        id: TownId(id),
        name,
        settlement,
        home: false,
    });
    let homes = homes.iter().map(|h| CountryPlace {
        id: h.town,
        name: h.name.clone(),
        settlement: Settlement {
            at: h.at,
            people: h.people,
            rank: Rank::of(h.people, living),
            reasons: vec!["The company's own district".into()],
        },
        home: true,
    });
    own.chain(homes).collect()
}

/// Founds the country of a new game with this seed, with no simulation at hand.
pub fn found_country(seed: u32, start_year: i32, grain: Grain, begun: &mut dyn FnMut(FoundingStage)) -> Country {
    Commission::of(seed, start_year, grain).found(begun)
}

/// The first half of the country of a new game with this seed, at the full grain. A screen
/// for choosing a seed keeps it, shows its [`Groundwork::view`] and its [`Groundwork::home`],
/// and makes the game of it with [`Simulation::in_country`].
pub fn prepare_country(seed: u32, start_year: i32, begun: &mut dyn FnMut(FoundingStage)) -> Groundwork {
    Commission::of(seed, start_year, Grain::Full).groundwork(begun)
}

/// The country a new game with this seed will have, as [`prepare_country`] finds it: its
/// rivers, settlements and provinces are the ones the player will get. It has no roads,
/// and [`CountryView::whole`] says so.
pub fn preview_country(seed: u32, start_year: i32) -> CountryView {
    prepare_country(seed, start_year, &mut |_| {}).view()
}

impl Country {
    pub fn seed(&self) -> u32 {
        self.seed
    }

    pub fn grain(&self) -> Grain {
        self.grain
    }

    /// The year on whose first day the holdings stand.
    pub fn year(&self) -> i32 {
        self.holdings.year()
    }

    /// The seconds each stage of founding took.
    pub fn timings(&self) -> &[(FoundingStage, f64)] {
        &self.timings
    }

    /// Why a town could live well or poorly at a place before the railway, one line for each
    /// thing worth saying, the weightiest first. `None` off the map.
    pub fn living_at(&self, at: DVec2) -> Option<Vec<String>> {
        self.viability.explain(at).map(|e| e.words)
    }

    fn record(&self) -> CountryRecord {
        CountryRecord {
            grain: self.grain,
            homes: self.homes.clone(),
            holdings: self.holdings.record().clone(),
            roads: self.roads.record(),
        }
    }

    /// Does what a record has that this country has not lived through yet: what went on
    /// while it was being founded.
    fn catch_up(&mut self, record: &holdings::Record) {
        let known = self.holdings.record().draws.len();
        for draw in record.draws.get(known..).unwrap_or_default() {
            self.holdings.advance(draw.year);
            self.holdings.attract(&attraction(draw));
        }
        self.holdings.advance(record.year);
    }
}

fn attraction(draw: &Draw) -> Attraction {
    Attraction { at: DVec2::from_array(draw.at), pull: draw.pull, radius: draw.radius, words: "Railway station".into() }
}

impl Simulation {
    /// The country, if it has been surveyed.
    pub fn country(&self) -> Option<&Country> {
        self.country.as_deref()
    }

    /// The country to be changed. An inquiry on another thread may still be reading it (see
    /// [`Simulation::inquire_project`]): then this waits the second or two it takes, so that
    /// what changes and when never hangs on how fast the machine is. It is asked for once a
    /// year, when a terminal opens and when land is conveyed.
    fn country_mut(&mut self) -> Option<&mut Country> {
        let country = self.country.as_mut()?;
        while Arc::get_mut(country).is_none() {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        Arc::get_mut(country)
    }

    /// Whether this game has a country that must be founded again: it was loaded from a
    /// file, which keeps only what has happened to it.
    pub fn country_is_due(&self) -> bool {
        self.country.is_none() && self.country_record.is_some()
    }

    /// What it takes to found this game's country again, to be done anywhere. Refused in a
    /// bare game, which never had one.
    pub fn commission_country(&self) -> Outcome<Commission> {
        match &self.country_record {
            Some(record) => Ok(self.commission(record.grain)),
            None => Err(Refusal::new("This game has no country round it, and cannot be given one: begin a new game in a country.")),
        }
    }

    /// What it takes to found a country to be laid over a bare game, for tests: see
    /// [`Simulation::lay_country_over`]. A game that has its country already, or had one
    /// before it was saved, gets the same one again whatever grain is asked for.
    pub fn commission_overlay(&self, grain: Grain) -> Commission {
        self.commission(grain)
    }

    fn commission(&self, grain: Grain) -> Commission {
        let record = self.country_record.clone();
        let homes = match &record {
            Some(record) => record.homes.clone(),
            None => self
                .towns
                .towns()
                .map(|t| HomeTown {
                    town: t.id,
                    name: t.name.clone(),
                    at: DVec2::new(t.centre().x, t.centre().z),
                    people: t.population(),
                })
                .collect(),
        };
        Commission {
            seed: self.land.terrain.seed(),
            begins: self.first_year(),
            year: self.calendar().date(self.now()).year,
            grain: record.as_ref().map_or(grain, |r| r.grain),
            open: self.is_in_country(),
            climate: self.climate.clone(),
            homes,
            rules: self.rules.country.clone(),
            record,
        }
    }

    fn first_year(&self) -> i32 {
        self.calendar().date(logistically_core::GameTime(0)).year
    }

    /// Takes in a country founded from this game's commission, bringing it up to today.
    pub fn adopt_country(&mut self, mut country: Country) -> Outcome<()> {
        if country.seed != self.land.terrain.seed() || country.begins != self.first_year() {
            return Err(Refusal::new("That is the country of another game."));
        }
        if country.ground.is_open() != self.is_in_country() {
            return Err(Refusal::new("That country lies on other ground than this game's: begin a new game in it."));
        }
        if self.country.is_some() {
            return Err(Refusal::new("The country has been surveyed already."));
        }
        let rivers = country.watercourses().cloned();
        match &self.country_record {
            Some(record) => {
                if record.grain != country.grain || record.homes != country.homes {
                    return Err(Refusal::new("That is not the country this game was played in."));
                }
                country.catch_up(&record.holdings);
                self.country = Some(Arc::new(country));
            }
            None => {
                country.holdings.advance(self.calendar().date(self.now()).year);
                self.country_record = Some(country.record());
                self.country = Some(Arc::new(country));
                // Stations already there have drawn nobody yet.
                for at in self.stations.iter().map(|s| s.at).collect::<Vec<_>>() {
                    self.country_draws_to(at);
                }
                self.charter_what_stands();
                self.strikes.line_changed();
            }
        }
        // Nor is the forest saved: only what has been felled in it.
        if self.is_in_country() && self.land.cover.forest().is_none() {
            let forest = self.country.as_ref().and_then(|c| c.cover.forest().cloned());
            self.land.cover.set_forest(forest);
        }
        // A saved game's own ground has no rivers in it until now.
        if let Some(rivers) = rivers {
            self.land.terrain.set_watercourses(rivers);
        }
        self.open_settled_land();
        self.settle_water();
        self.look_over_line();
        Ok(())
    }

    /// Founds a loaded game's country again here and now, which takes many seconds at the full
    /// grain. `begun` is told of each stage as it begins. Refused in a bare game.
    pub fn survey_country(&mut self, begun: &mut dyn FnMut(FoundingStage)) -> Outcome<()> {
        if self.country.is_some() {
            return Err(Refusal::new("The country has been surveyed already."));
        }
        let country = self.commission_country()?.found(begun);
        self.adopt_country(country)
    }

    /// Lays a country over a bare game, here and now: a quick way for tests and scripted
    /// plays to have owners, governments and hazards beside the towns and track they know.
    /// It is no country to play in. It is founded on the bare game's own land, the old home
    /// and all, and the two disagree about the middle of the map: a lake or a river of the
    /// country may lie where the game has dry ground and a town, and the country's
    /// settlements stand beside the game's own towns without the game knowing of them.
    pub fn lay_country_over(&mut self, grain: Grain, begun: &mut dyn FnMut(FoundingStage)) -> Outcome<()> {
        if self.country.is_some() {
            return Err(Refusal::new("The country has been surveyed already."));
        }
        let country = self.commission_overlay(grain).found(begun);
        self.adopt_country(country)
    }

    /// Carries the holdings on to a new year. The record is kept even while the country
    /// is still to be founded again, so that it comes back as it would have been.
    pub(crate) fn country_new_year(&mut self, year: i32) {
        let Some(record) = &mut self.country_record else { return };
        record.holdings.year = record.holdings.year.max(year);
        let before = self.country().filter(|_| self.is_in_country()).map(Country::cleared);
        if let Some(country) = self.country_mut() {
            country.holdings.advance(year);
        }
        if let Some(before) = before {
            self.woods_new_year(year, &before);
        }
    }

    /// Settlers are drawn to a place from now on: a terminal has opened there.
    pub(crate) fn country_draws_to(&mut self, at: DVec2) {
        let Some(record) = &mut self.country_record else { return };
        let rules = &self.rules.country;
        let draw = Draw { at: at.to_array(), pull: rules.station_pull, radius: rules.station_radius, year: record.holdings.year };
        record.holdings.draws.push(draw);
        if let Some(country) = self.country_mut() {
            country.holdings.attract(&attraction(&draw));
        }
    }
}

/// Asking about the country, which answers nothing until it has been surveyed.
impl Simulation {
    /// The whole country for a map: see [`Country::view`]. In a game played in the country the
    /// settlements that are simulated towns are marked as the simulation's own.
    pub fn country_view(&self) -> Option<CountryView> {
        let mut view = self.country()?.view();
        if self.is_in_country() {
            for place in &mut view.settlements {
                place.own = self.towns.town(place.id).is_some();
            }
        }
        Some(view)
    }

    /// Who holds the land along a line, what each would let the company have, and what the
    /// provinces it crosses give and charge. `width` is that of the strip wanted, or the
    /// usual right of way if none is given.
    pub fn land_along(&self, line: &[DVec2], width: Option<f64>) -> Option<LineLandView> {
        let width = width.unwrap_or(self.rules.country.right_of_way);
        let on = (&self.calendar().date(self.now())).into();
        Some(self.country()?.land_along(line, width, on, crate::PLAYER, &|party| self.land_owner_name(party)))
    }

    /// The lots that meet a rectangle, with their owners. None without a country, or for a
    /// rectangle too large to show lot by lot.
    pub fn lots_within(&self, low: DVec2, high: DVec2) -> Option<Vec<LotLandView>> {
        let on = (&self.calendar().date(self.now())).into();
        self.country()?.lots_within(low, high, on, &|party| self.land_owner_name(party))
    }

    /// What the ground, the water and the weather may do to a line: see
    /// [`Country::hazards_along`].
    pub fn hazards_along(&self, line: &[DVec2]) -> Option<HazardsView> {
        Some(self.country()?.hazards_along(line))
    }

    /// What would lessen one of those hazards: see [`Country::remedies_along`].
    pub fn remedies_along(&self, line: &[DVec2], hazard: usize) -> Option<Vec<RemedyView>> {
        Some(self.country()?.remedies_along(line, hazard))
    }

    fn land_owner_name(&self, party: logistically_core::PartyId) -> String {
        if party == crate::PLAYER { "The company".into() } else { self.party_name(party) }
    }
}
