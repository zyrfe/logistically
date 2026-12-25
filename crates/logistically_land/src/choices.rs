//! The different ways of carrying a line over a valley, through a ridge, across a stream or
//! along a hillside, and which was chosen.
//!
//! When track is planned in a project that gangs will work, the survey picks out its
//! [`Site`]s: places where there is more than one way to build. At each it lists the ways
//! that are possible there and in that year, and why the others are not, and takes the one
//! it reckons cheapest to build. The player may take another ([`World::choose`]); that is
//! kept when the line is moved, as long as it stays possible. What each would cost to
//! build, to keep and in time is worked out by [`World::appraise`].
//!
//! The reckoning here is quick: it prices a bank with all its fill dug from beside the line
//! and takes no account of spoil that would be at hand. The appraisal works the whole
//! project through each way, and says so where that comes out otherwise.
//!
//! Rivers and lakes cut into the ground are found where they are, and a hollow that would
//! gather water is given a culvert. Whoever knows of other streams, or of wet ground, says
//! so with [`World::set_country`].
//! A site that runs across a joint between pieces is carried the same way on both sides.
//!
//! Works against snow, rock and water are the player's to add: see [`World::protect`].
use crate::{
    alignment::{Segment, direction},
    clearing::Clearing,
    cover::Work,
    linework::{LineWork, WorkKind},
    practice::Bill,
    project::ProjectId,
    structure::{self, Design, Look, Structure, StructureKind},
    track::{Edge, EdgeId, EdgeState, End, TrackGraph},
    world::{Problem, World},
};
use glam::DVec2;
use logistically_core::Money;
use serde::{Deserialize, Serialize};

const EPS: f64 = 1e-6;

/// Metres between the places along a line where its side slopes are looked at, and how far
/// to each side the ground is looked at.
const LOOK_EVERY: f64 = 10.0;
const ASIDE: f64 = 15.0;

/// Water that lies across a piece of track.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Crossing {
    /// Metres from the A end of the piece to the middle of the water. For one that lies
    /// across a joint, say it to both pieces: it may be beyond the end of either.
    pub at: f64,
    /// Metres of water along the line, and its depth, as it usually is.
    pub width: f64,
    pub depth: f32,
    /// The height of its surface above the sea, as it usually is, and how much higher the
    /// flood comes that the line should stand.
    pub surface: f32,
    pub flood_rise: f32,
}

/// What is known of the ground along a piece of track that the land itself does not know.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Country {
    /// The streams and rivers across it that are known of. They are added to the rivers cut
    /// into the ground, which the land finds by itself ([`crate::Terrain::waters_across`]),
    /// and to the hollows that would gather a stream.
    pub crossings: Vec<Crossing>,
    /// Stretches of wet ground, in metres from the A end.
    pub wet: Vec<(f64, f64)>,
}

impl Country {
    pub(crate) fn sliced(&self, a: f64, b: f64) -> Country {
        Country {
            crossings: self.crossings.iter().map(|c| Crossing { at: c.at - a, ..*c }).collect(),
            wet: self.wet.iter().filter(|w| w.1 > a && w.0 < b).map(|w| (w.0.max(a) - a, w.1.min(b) - a)).collect(),
        }
    }

    fn is_wet(&self, s: f64) -> bool {
        self.wet.iter().any(|w| s >= w.0 && s <= w.1)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum SiteKind {
    /// Low ground, to be banked across or bridged.
    Valley,
    /// The same, with water in it too wide for a culvert.
    River,
    /// High ground, to be cut through or tunnelled under.
    Ridge,
    /// A small stream under a bank.
    Stream,
    /// A cutting in earth that would not stand at the usual slope, being wet or on a steep
    /// hillside. It must be held one way or another.
    WeakCutting,
    /// A bank on a hillside that it would slide down.
    SideBank,
}

/// A way of carrying the line at a site.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Build {
    /// A bank across a valley, a cutting through a ridge.
    Ground,
    Bridge(Design),
    /// With so many working shafts.
    Tunnel { shafts: u8 },
    /// A culvert, or something to hold the ground.
    Work(WorkKind),
}

/// Why a way of building is not to be had at a site.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum WhyNot {
    /// Not before this year.
    NotYet(i32),
    /// The most there may be, in metres.
    TooHigh(f32),
    TooDeep(f32),
    TooLong(f64),
    /// Deep water wider than one span will cross, in metres.
    TooWide(f64),
    /// Water is never banked across.
    Water,
    /// There are points there, which must lie on the ground.
    Points,
    /// The track it joins there is already carried another way.
    Joined,
    /// The slope would never meet the hillside.
    NeverMeets,
}

impl WhyNot {
    pub fn words(&self) -> String {
        match self {
            WhyNot::NotYet(year) => format!("not to be had before {year}"),
            WhyNot::TooHigh(most) => format!("too high: {most:.0} m is the most"),
            WhyNot::TooDeep(most) => format!("too deep: {most:.0} m is the most"),
            WhyNot::TooLong(most) => format!("too long: {most:.0} m is the most"),
            WhyNot::TooWide(most) => format!("the water is deep, and one span crosses {most:.0} m at the most"),
            WhyNot::Water => "there is water in the way".into(),
            WhyNot::Points => "there are points there, which must lie on the ground".into(),
            WhyNot::Joined => "the track it joins is carried another way".into(),
            WhyNot::NeverMeets => "the hillside is too steep for the slope to meet it".into(),
        }
    }
}

/// A place on a piece of track where there is more than one way to build.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Site {
    pub kind: SiteKind,
    /// Metres from the A end of the piece.
    pub from: f64,
    pub to: f64,
    /// The highest the line stands above the ground there, or the deepest it lies below;
    /// for ground to be held, the height of the face or bank.
    pub height: f32,
    pub build: Build,
    /// Whether the player chose it. Otherwise it was reckoned the cheapest to build.
    pub picked: bool,
    /// Every way it could be built, the one chosen among them, and why not the others.
    pub options: Vec<Build>,
    pub refused: Vec<(Build, WhyNot)>,
}

impl Site {
    fn new(kind: SiteKind, (from, to): (f64, f64), height: f32) -> Site {
        let (options, refused) = (Vec::new(), Vec::new());
        Site { kind, from, to, height, build: Build::Ground, picked: false, options, refused }
    }

    pub fn length(&self) -> f64 {
        self.to - self.from
    }

    /// Whether it decides what the whole line rests on, and not something beside or under it.
    fn is_major(&self) -> bool {
        matches!(self.kind, SiteKind::Valley | SiteKind::River | SiteKind::Ridge)
    }

    pub fn name(&self) -> &'static str {
        match self.kind {
            SiteKind::Valley => "Valley",
            SiteKind::River => "River",
            SiteKind::Ridge => "Ridge",
            SiteKind::Stream => "Stream",
            SiteKind::WeakCutting => "Cutting that must be held",
            SiteKind::SideBank => "Bank on a hillside",
        }
    }

    /// What a way of building is called at this site.
    pub fn name_of(&self, build: Build) -> String {
        match build {
            Build::Ground if self.kind == SiteKind::Ridge => "Open cutting".into(),
            Build::Ground => "Embankment".into(),
            Build::Bridge(design) => design.name().into(),
            Build::Tunnel { shafts: 0 } => "Tunnel".into(),
            Build::Tunnel { shafts: 1 } => "Tunnel with a working shaft".into(),
            Build::Tunnel { shafts } => format!("Tunnel with {shafts} working shafts"),
            Build::Work(kind) => kind.name().into(),
        }
    }

    pub(crate) fn clipped(&self, a: f64, b: f64) -> Option<Site> {
        let (from, to) = (self.from.max(a), self.to.min(b));
        (to - from > EPS).then(|| Site { from: from - a, to: to - a, ..self.clone() })
    }

    fn touches(&self, end: End, length: f64) -> bool {
        match end {
            End::A => self.from <= EPS,
            End::B => self.to >= length - EPS,
        }
    }

    fn answers(&self, other: &Site) -> bool {
        let class = |s: &Site| match s.kind {
            SiteKind::Valley | SiteKind::River => 0,
            SiteKind::Ridge => 1,
            SiteKind::Stream => 2,
            SiteKind::WeakCutting => 3,
            SiteKind::SideBank => 4,
        };
        class(self) == class(other) && self.to.min(other.to) > self.from.max(other.from)
    }
}

/// Why a choice cannot be made. Nothing has changed.
#[derive(Clone, PartialEq, Debug)]
pub enum CannotChoose {
    /// The piece is not part of a project that is only planned, or work is not done by gangs.
    NotPlanned,
    /// There is no such site, stretch or work on it.
    NoSuchPlace,
    /// It cannot be built that way, for this reason if there is one to give.
    Impossible(Option<WhyNot>),
    /// The line would then have these things wrong with it.
    Problems(Vec<Problem>),
}

/// The slope of the ground across a line, as rise over run, and whether it rises on the
/// left.
fn cross_slope(world: &World, segment: &Segment, s: f64) -> (f64, bool) {
    let (p, forward) = (segment.point(s), direction(segment.heading_at(s)));
    let left = DVec2::new(-forward.y, forward.x) * ASIDE;
    let height = |p: DVec2| f64::from(world.terrain.height_at(p.x, p.y));
    let rise = height(p + left) - height(p - left);
    (rise.abs() / (2.0 * ASIDE), rise > 0.0)
}

/// The slopes that a work gives the ground.
fn run_of(world: &World, kind: WorkKind) -> f32 {
    match kind {
        WorkKind::FlatterSlopes => world.rules.practice.flat_run,
        WorkKind::RetainingWall | WorkKind::ToeWall => world.rules.practice.wall_run,
        _ => 0.0,
    }
}

/// Finding sites and settling them.
impl World {
    fn year(&self) -> i32 {
        self.calendar.date(self.now).year
    }

    /// Whether a piece is still only a plan of a project for gangs. One that is in the graph
    /// given and not in the world's own is being tried out, and is.
    fn may_engineer(&self, track: &TrackGraph, id: EdgeId) -> bool {
        self.rules.labour.is_some()
            && track.edge(id).is_some_and(|e| e.state == EdgeState::Planned)
            && (self.track.edge(id).is_none() || self.jobs.iter().any(|j| j.edge == id && j.held))
    }

    /// The valleys, rivers and ridges on an edge. `narrow` keeps to where the survey's own
    /// rules want a structure, and does not weigh lower banks and shallower cuttings.
    fn find_sites(&self, edge: &Edge, narrow: bool) -> Vec<Site> {
        let (p, rules) = (&self.rules.practice, &self.rules);
        let look = if narrow {
            Look { bank: rules.trestle_above, cutting: rules.tunnel_below, shortest: rules.min_structure }
        } else {
            Look { bank: p.weigh_bank, cutting: p.weigh_cutting, shortest: p.weigh_length }
        };
        let crossings = self.crossings(edge);
        let rivers: Vec<(f64, f64)> = crossings
            .iter()
            .filter(|c| c.width > p.culvert_widest)
            .map(|c| (c.at - 0.5 * c.width, c.at + 0.5 * c.width))
            .collect();
        structure::plan_for(&self.terrain, &edge.segment, rules, look, &rivers, true)
            .into_iter()
            .map(|st| {
                let kind = match st.kind {
                    StructureKind::Tunnel => SiteKind::Ridge,
                    StructureKind::Trestle if st.water => SiteKind::River,
                    StructureKind::Trestle => SiteKind::Valley,
                };
                Site::new(kind, (st.from, st.to), st.height)
            })
            .collect()
    }

    /// The structure that a way of building puts at a site, if any.
    fn structure_for(&self, edge: &Edge, site: &Site, build: Build) -> Option<Structure> {
        let stretch = (site.from, site.to);
        let water = site.kind == SiteKind::River;
        match build {
            Build::Bridge(design) => {
                let st = Structure { design, ..Structure::new(StructureKind::Trestle, stretch, water) };
                Some(structure::measure(&self.terrain, &edge.segment, st))
            }
            Build::Tunnel { shafts } => {
                let st = Structure { shafts, portals: true, ..Structure::new(StructureKind::Tunnel, stretch, false) };
                let mut st = structure::measure(&self.terrain, &edge.segment, st);
                st.soft = structure::soft_share(&self.terrain, self.cover.geology(), &edge.segment, &st);
                Some(st)
            }
            Build::Ground | Build::Work(_) => None,
        }
    }

    /// Dollars that building a site one way would take, quickly reckoned.
    fn quick_price(&self, edge: &Edge, site: &Site, build: Build) -> f64 {
        let rules = &self.rules;
        let Some(labour) = &rules.labour else { return 0.0 };
        if let Some(st) = self.structure_for(edge, site, build) {
            return structure::whole_bill(rules, labour, &st, edge.segment.length).dollars;
        }
        let steps = (site.length() / 4.0).ceil().max(1.0) as usize;
        let ds = site.length() / steps as f64;
        let rock = rules.earth_cost + labour.rock_extra(1.0, &Work::in_rock(1.0).toil(&self.cover.rules().clearing));
        let (half, cut_run, fill_run) = (rules.formation.half_width, rules.formation.cut_run, rules.formation.fill_run);
        let area = |h: f32, run: f32| f64::from(h * (2.0 * half + run * h));
        let mut strata = self.cover.geology().reader(&self.terrain);
        let mut dollars = 0.0;
        for i in 0..steps {
            let s = site.from + (i as f64 + 0.5) * ds;
            let at = edge.segment.point(s);
            let level = edge.segment.height_at(s);
            let (top, bedrock) = strata.surface(at.x, at.y);
            if top >= level {
                // The rock is the part of the section below the bedrock.
                let whole = area(top - level, cut_run);
                let hard = area((bedrock - level).clamp(0.0, top - level), cut_run);
                dollars += ds * ((whole - hard) * rules.earth_cost + hard * rock);
            } else {
                dollars += ds * area(level - top, fill_run) * (rules.earth_cost + rules.borrow_cost);
            }
        }
        dollars
    }

    /// Whether points lie on a stretch of an edge or too near it.
    fn points_near(&self, track: &TrackGraph, edge: &Edge, site: &Site) -> bool {
        let margin = self.rules.min_split;
        [(edge.a, 0.0), (edge.b, edge.segment.length)].into_iter().any(|(node, s)| {
            s > site.from - margin
                && s < site.to + margin
                && track.node(node).is_some_and(|n| n.forward.len() > 1 || n.back.len() > 1)
        })
    }

    /// Every way of building a valley, river or ridge that is possible for one member of
    /// a run of sites `whole` metres long together, and why the others are not.
    fn ways(&self, track: &TrackGraph, edge: &Edge, site: &Site, whole: f64) -> (Vec<Build>, Vec<(Build, WhyNot)>) {
        let (p, rules, year) = (&self.rules.practice, &self.rules, self.year());
        let (mut can, mut cannot) = (Vec::new(), Vec::new());
        let mut offer = |build: Build, why: Option<WhyNot>| match why {
            None => can.push(build),
            Some(why) => cannot.push((build, why)),
        };
        let points = self.points_near(track, edge, site).then_some(WhyNot::Points);
        if site.kind == SiteKind::Ridge {
            offer(Build::Ground, (site.height > rules.max_cut).then_some(WhyNot::TooDeep(rules.max_cut)));
            let long = (whole > rules.max_tunnel_length).then_some(WhyNot::TooLong(rules.max_tunnel_length));
            offer(Build::Tunnel { shafts: 0 }, points.or(long));
            if site.length() >= p.shafts_from && site.height <= p.shaft_deepest {
                let shafts = (site.length() / p.shaft_every).round().clamp(1.0, f64::from(p.shafts_most)) as u8;
                offer(Build::Tunnel { shafts }, points.or(long));
            }
            return (can, cannot);
        }
        let high = (site.height > rules.max_fill).then_some(WhyNot::TooHigh(rules.max_fill));
        offer(Build::Ground, (site.kind == SiteKind::River).then_some(WhyNot::Water).or(high));
        // Water too deep for piers has to be crossed at one leap.
        let widest = self
            .crossings(edge)
            .iter()
            .filter(|c| c.depth > p.pier_depth && c.at >= site.from && c.at <= site.to)
            .fold(0.0, |most: f64, c| most.max(c.width));
        for design in Design::ALL {
            let why = match rules.bridge_limit(design, year) {
                None => Some(WhyNot::NotYet(p.first_year(design).unwrap_or(year))),
                Some(l) => points
                    .or((site.height > l.height).then_some(WhyNot::TooHigh(l.height)))
                    .or((whole > l.length).then_some(WhyNot::TooLong(l.length)))
                    .or((widest > l.span).then_some(WhyNot::TooWide(l.span))),
            };
            offer(Build::Bridge(design), why);
        }
        (can, cannot)
    }

    /// Finds the sites on planned pieces of track, settles how each is built, and surveys
    /// them again so. Takes in any other planned pieces that a site runs on into. Works on
    /// the graph it is given and not the world's own; returns the pieces looked at.
    pub(crate) fn engineer(&self, track: &mut TrackGraph, edges: &[EdgeId]) -> Vec<EdgeId> {
        // Pieces, whether each keeps to the survey's own rules, and the sites on it.
        let mut set: Vec<(EdgeId, bool, Vec<Site>)> = Vec::new();
        let mut next: Vec<EdgeId> = edges.iter().copied().filter(|e| self.may_engineer(track, *e)).collect();
        while let Some(id) = next.pop() {
            if set.iter().any(|m| m.0 == id) {
                continue;
            }
            let Some(edge) = track.edge(id) else { continue };
            let sites = self.find_sites(edge, false);
            for end in [End::A, End::B] {
                if sites.iter().any(|s| s.touches(end, edge.segment.length)) {
                    next.extend(others_at(track, edge, end, id).filter(|e| self.may_engineer(track, *e)));
                }
            }
            set.push((id, false, sites));
        }
        set.sort_by_key(|m| m.0);

        let groups = loop {
            let groups = self.group(track, &mut set);
            let mut changed = false;
            for group in &groups {
                let stuck = group.options.is_empty() || group.members.iter().any(|(m, _)| set[*m].1);
                for &(m, _) in &group.members {
                    if stuck && !set[m].1 {
                        set[m].1 = true;
                        changed = true;
                    }
                }
            }
            if !changed {
                break groups;
            }
            for (id, narrow, sites) in &mut set {
                if let Some(edge) = track.edge(*id) {
                    *sites = self.find_sites(edge, *narrow);
                }
            }
        };

        for group in groups {
            let old = |m: usize, s: usize| {
                let (id, _, sites) = &set[m];
                track.edge(*id)?.sites.iter().find(|o| o.picked && o.answers(&sites[s])).map(|o| o.build)
            };
            // The player's choice, if it is still possible. A tunnel moved to where it is
            // shorter or longer may want another number of shafts.
            let like = |a: Build, b: Build| match (a, b) {
                (Build::Tunnel { shafts: a }, Build::Tunnel { shafts: b }) => (a > 0) == (b > 0),
                _ => a == b,
            };
            let picked = group
                .members
                .iter()
                .filter_map(|&(m, s)| old(m, s))
                .find_map(|o| group.options.iter().copied().find(|b| like(*b, o)));
            let price = |build: Build| -> f64 {
                let of = |&(m, s): &(usize, usize)| {
                    track.edge(set[m].0).map_or(0.0, |edge| self.quick_price(edge, &set[m].2[s], build))
                };
                group.members.iter().map(of).sum()
            };
            let cheapest = || {
                let priced = group.options.iter().map(|b| (price(*b), *b));
                priced.min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, b)| b)
            };
            let build = picked.or_else(cheapest);
            for &(m, s) in &group.members {
                let site = &mut set[m].2[s];
                // With no way that is within the rules, what the survey first said stands,
                // and the plan is refused or was accepted on that.
                site.build = build.unwrap_or(match site.kind {
                    SiteKind::Ridge => Build::Tunnel { shafts: 0 },
                    _ => Build::Bridge(Design::Timber),
                });
                site.picked = picked.is_some();
                site.options = group.options.clone();
                site.refused = group.refused.clone();
            }
        }

        let done: Vec<EdgeId> = set.iter().map(|m| m.0).collect();
        for (id, _, sites) in set {
            self.fit(track, id, sites);
        }
        done
    }

    /// Joins the sites of a set of pieces into runs across the joints between them.
    fn group(&self, track: &TrackGraph, set: &mut [(EdgeId, bool, Vec<Site>)]) -> Vec<Group> {
        let mut groups: Vec<Group> = Vec::new();
        let mut taken: Vec<(usize, usize)> = Vec::new();
        for m in 0..set.len() {
            for s in 0..set[m].2.len() {
                if taken.contains(&(m, s)) {
                    continue;
                }
                let ridge = set[m].2[s].kind == SiteKind::Ridge;
                let mut members = vec![(m, s)];
                // What the track beside it that cannot be changed asks for: a structure, or
                // none; and how far a structure runs on there.
                let (mut asked, mut beyond) = (None, 0.0);
                let mut i = 0;
                while i < members.len() {
                    let (m, s) = members[i];
                    i += 1;
                    let Some(edge) = track.edge(set[m].0) else { continue };
                    for end in [End::A, End::B] {
                        if !set[m].2[s].touches(end, edge.segment.length) {
                            continue;
                        }
                        let node = edge.node(end);
                        for other in others_at(track, edge, end, set[m].0) {
                            let Some(there) = track.edge(other) else { continue };
                            let its_end = if there.a == node { End::A } else { End::B };
                            if let Some(n) = set.iter().position(|x| x.0 == other) {
                                let joined = set[n]
                                    .2
                                    .iter()
                                    .position(|x| (x.kind == SiteKind::Ridge) == ridge && x.touches(its_end, there.segment.length));
                                if let Some(t) = joined.filter(|t| !members.contains(&(n, *t))) {
                                    members.push((n, t));
                                }
                            } else {
                                let kind = if ridge { StructureKind::Tunnel } else { StructureKind::Trestle };
                                let carried = self.carried_on(node, kind, Some(set[m].0), 0);
                                asked = Some(there.structure_at_end(its_end, kind).is_some());
                                beyond += carried;
                            }
                        }
                    }
                }
                taken.extend(&members);
                let whole = beyond + members.iter().map(|&(m, s)| set[m].2[s].length()).sum::<f64>();
                let mut options: Option<Vec<Build>> = None;
                let mut refused: Vec<(Build, WhyNot)> = Vec::new();
                for &(m, s) in &members {
                    let Some(edge) = track.edge(set[m].0) else { continue };
                    let (mut can, cannot) = self.ways(track, edge, &set[m].2[s], whole);
                    for (build, why) in cannot {
                        if !refused.iter().any(|r| r.0 == build) {
                            refused.push((build, why));
                        }
                    }
                    if let Some(structure) = asked {
                        can.retain(|b| {
                            let fits = (*b != Build::Ground) == structure;
                            if !fits && !refused.iter().any(|r| r.0 == *b) {
                                refused.push((*b, WhyNot::Joined));
                            }
                            fits
                        });
                    }
                    options = Some(match options {
                        None => can,
                        // The shafts are each piece's own affair: keep the first's.
                        Some(known) => known.into_iter().filter(|b| can.contains(b)).collect(),
                    });
                }
                let options = options.unwrap_or_default();
                refused.retain(|r| !options.contains(&r.0));
                groups.push(Group { members, options, refused });
            }
        }
        groups
    }

    /// Gives a piece its settled sites, and works out what goes with them: structures,
    /// culverts, and whatever its slopes need to stand; then surveys it.
    fn fit(&self, track: &mut TrackGraph, id: EdgeId, mut sites: Vec<Site>) {
        let Some(edge) = track.edge(id) else { return };
        let segment = edge.segment;
        let length = segment.length;
        let structures: Vec<Structure> =
            sites.iter().filter_map(|site| self.structure_for(edge, site, site.build)).collect();
        let mut works = Vec::new();
        for mut site in self.streams(edge, &structures).into_iter().chain(self.weak_slopes(edge, &structures)) {
            let before = edge.sites.iter().find(|o| o.picked && o.answers(&site) && site.options.contains(&o.build));
            let price = |build: &Build| match build {
                Build::Work(kind) => self.price_of_work(edge, &site, *kind),
                _ => f64::INFINITY,
            };
            let cheapest = site.options.iter().copied().min_by(|a, b| price(a).total_cmp(&price(b)));
            let Some(build) = before.map(|o| o.build).or(cheapest) else { continue };
            (site.build, site.picked) = (build, before.is_some());
            if let Build::Work(kind) = build {
                works.push(self.work_at(&site, kind));
            }
            sites.push(site);
        }
        sites.sort_by(|a, b| a.from.total_cmp(&b.from));
        for work in edge.works.iter().filter(|w| w.asked && w.from < length) {
            works.push(self.measured(edge, LineWork { to: work.to.min(length), ..*work }));
        }

        let caps = open_ends(track, edge);
        let keep = self.formation_to_keep(None);
        let slopes = |works: &[LineWork]| -> Vec<(f64, f64, f32)> {
            works.iter().filter(|w| w.run > 0.0).map(|w| (w.from, w.to, w.run)).collect()
        };
        let same = edge.structures == structures && slopes(&edge.works) == slopes(&works);
        let clearing = (!same).then(|| {
            Clearing::survey(&self.cover, &self.terrain, &segment, &self.rules, &keep, &structures, &works)
        });
        let step = self.rules.plan_survey_step;
        let (survey, profile) = self.measure(&segment, caps, &keep, &structures, &works, step);
        if let Some(edge) = track.edge_mut(id) {
            (edge.survey, edge.profile) = (survey, profile);
            (edge.structures, edge.works, edge.sites) = (structures, works, sites);
            if let Some(clearing) = clearing {
                edge.clearing = clearing;
            }
        }
    }

    /// All the water known to lie across a piece: what it was told of, and the rivers and
    /// lakes in the ground that it was not told of.
    pub(crate) fn crossings(&self, edge: &Edge) -> Vec<Crossing> {
        let mut all = edge.country.as_ref().map_or_else(Vec::new, |c| c.crossings.clone());
        let told = all.len();
        for water in self.terrain.waters_across(&edge.segment) {
            let same = |c: &Crossing| (c.at - water.at).abs() < 0.5 * (c.width + water.width) + LOOK_EVERY;
            if !all[..told].iter().any(same) {
                all.push(water);
            }
        }
        all.sort_by(|a, b| a.at.total_cmp(&b.at));
        all
    }

    /// The small streams that a piece crosses on a bank: those that are known of, and the
    /// hollows that would gather water where no stream or river is known to run.
    fn streams(&self, edge: &Edge, structures: &[Structure]) -> Vec<Site> {
        let p = &self.rules.practice;
        let (segment, length) = (&edge.segment, edge.segment.length);
        let ground = |s: f64| {
            let at = segment.point(s);
            self.terrain.height_at(at.x, at.y)
        };
        let known = self.crossings(edge);
        let gullies: Vec<f64> = {
            let reach = (p.gully_reach / LOOK_EVERY) as usize;
            let count = (length / LOOK_EVERY) as usize;
            let heights: Vec<f32> = (0..=count).map(|i| ground(i as f64 * LOOK_EVERY)).collect();
            let lowest = |i: usize| {
                let (a, b) = (i.saturating_sub(reach), (i + reach).min(count));
                let highest = |range: &[f32]| range.iter().copied().fold(f32::NEG_INFINITY, f32::max);
                let here = heights[i];
                heights[a..i].iter().all(|h| *h > here)
                    && heights[i + 1..=b].iter().all(|h| *h >= here)
                    && highest(&heights[a..=i]) - here >= p.gully_depth
                    && highest(&heights[i..=b]) - here >= p.gully_depth
            };
            (1..count).filter(|i| lowest(*i)).map(|i| i as f64 * LOOK_EVERY).collect()
        };
        let far = |s: f64| known.iter().all(|c| (c.at - s).abs() > 0.5 * c.width + 0.5 * p.gully_reach);
        let gullies = gullies.into_iter().filter(|s| far(*s)).map(|s| (s, p.gully_width));
        let small = known.iter().filter(|c| c.width <= p.culvert_widest && c.at >= 0.0 && c.at < length);
        let mut found: Vec<(f64, f64)> = small.map(|c| (c.at, c.width)).chain(gullies).collect();
        found.sort_by(|a, b| a.0.total_cmp(&b.0));
        found
            .into_iter()
            .filter(|(s, _)| !structures.iter().any(|st| st.covers(*s, length)))
            .filter_map(|(s, width)| {
                let bank = segment.height_at(s) - ground(s);
                let half = 0.5 * width.max(1.0);
                let mut site = Site::new(SiteKind::Stream, ((s - half).max(0.0), (s + half).min(length)), bank);
                site.options = vec![Build::Work(WorkKind::TimberCulvert), Build::Work(WorkKind::StoneCulvert)];
                (bank > 0.5).then_some(site)
            })
            .collect()
    }

    /// Stretches of cutting and of bank that would not stand at the usual slopes.
    fn weak_slopes(&self, edge: &Edge, structures: &[Structure]) -> Vec<Site> {
        /// Shorter stretches than this, in metres, are left to look after themselves.
        const SHORTEST: f64 = 20.0;
        let p = &self.rules.practice;
        let (segment, length) = (&edge.segment, edge.segment.length);
        let mut strata = self.cover.geology().reader(&self.terrain);
        let count = (length / LOOK_EVERY).ceil().max(1.0) as usize;
        let step = length / count as f64;
        // Each run with the steepest hillside on it.
        let mut runs: Vec<(Site, f64)> = Vec::new();
        for i in 0..count {
            let (from, to) = (i as f64 * step, (i + 1) as f64 * step);
            let s = 0.5 * (from + to);
            if structures.iter().any(|st| st.overlap(from, to) > 0.0) {
                continue;
            }
            let level = segment.height_at(s);
            let (slope, left) = cross_slope(self, segment, s);
            let forward = direction(segment.heading_at(s));
            let side = DVec2::new(-forward.y, forward.x) * f64::from(self.rules.formation.half_width);
            let (up, down) = if left { (side, -side) } else { (-side, side) };
            let at = |p: DVec2| (p.x, p.y);
            let (ux, uz) = at(segment.point(s) + up);
            let (dx, dz) = at(segment.point(s) + down);
            let (top, bedrock) = strata.surface(ux, uz);
            let earth = top - bedrock.max(level);
            let below = level - strata.surface(dx, dz).0;
            let wet = edge.country.as_ref().is_some_and(|c| c.is_wet(s));
            let found = if earth >= p.weak_face && (wet || slope >= p.steep_cutting) {
                Some((SiteKind::WeakCutting, earth))
            } else if below >= 1.0 && slope >= p.bench_from {
                Some((SiteKind::SideBank, below))
            } else {
                None
            };
            let Some((kind, height)) = found else { continue };
            match runs.last_mut() {
                Some((run, steepest)) if run.kind == kind && from - run.to <= 2.0 * LOOK_EVERY => {
                    run.to = to;
                    run.height = run.height.max(height);
                    *steepest = steepest.max(slope);
                }
                _ => runs.push((Site::new(kind, (from, to), height), slope)),
            }
        }
        runs.retain(|(run, _)| run.length() >= SHORTEST);
        for (run, slope) in &mut runs {
            let mut offer = |kind: WorkKind, meets: bool| {
                if meets {
                    run.options.push(Build::Work(kind));
                } else {
                    run.refused.push((Build::Work(kind), WhyNot::NeverMeets));
                }
            };
            if run.kind == SiteKind::WeakCutting {
                offer(WorkKind::FlatterSlopes, *slope < 0.9 / f64::from(p.flat_run));
                offer(WorkKind::RetainingWall, true);
            } else {
                offer(WorkKind::Benching, *slope < p.toe_wall_from);
                offer(WorkKind::ToeWall, true);
            }
        }
        runs.into_iter().map(|(run, _)| run).collect()
    }

    fn work_at(&self, site: &Site, kind: WorkKind) -> LineWork {
        LineWork {
            height: site.height,
            width: if kind.is_single() { site.length() as f32 } else { 0.0 },
            run: run_of(self, kind),
            ..LineWork::new(kind, (site.from, site.to))
        }
    }

    /// Dollars of a work, with the digging that its slopes add to the earthwork or save.
    fn price_of_work(&self, edge: &Edge, site: &Site, kind: WorkKind) -> f64 {
        let rules = &self.rules;
        let Some(labour) = &rules.labour else { return 0.0 };
        let mut dollars = rules.work_bill(labour, &self.work_at(site, kind)).dollars;
        let run = run_of(self, kind);
        if run > 0.0 {
            let (usual, price) = if site.kind == SiteKind::WeakCutting {
                (rules.formation.cut_run, rules.earth_cost)
            } else {
                (rules.formation.fill_run, rules.earth_cost + rules.borrow_cost)
            };
            let steps = (site.length() / LOOK_EVERY).ceil().max(1.0) as usize;
            let ds = site.length() / steps as f64;
            for i in 0..steps {
                let s = site.from + (i as f64 + 0.5) * ds;
                let at = edge.segment.point(s);
                let h = f64::from((self.terrain.height_at(at.x, at.y) - edge.segment.height_at(s)).abs());
                dollars += ds * h * h * f64::from(run - usual) * price;
            }
        }
        dollars
    }

    /// A work that was asked for, with its height and width as the line now lies.
    fn measured(&self, edge: &Edge, mut work: LineWork) -> LineWork {
        let steps = (work.length() / LOOK_EVERY).ceil().max(1.0) as usize;
        let (mut cut, mut fill) = (0.0f32, 0.0f32);
        for i in 0..=steps {
            let s = work.from + work.length() * i as f64 / steps as f64;
            let at = edge.segment.point(s);
            // Under open track the ground has been dug or raised to the line already: what it
            // was says how high the bank or the cutting beside it is.
            let ground = if edge.is_open() {
                self.terrain.untouched_height_at(at.x, at.y)
            } else {
                self.terrain.height_at(at.x, at.y)
            };
            let over = ground - edge.segment.height_at(s);
            (cut, fill) = (cut.max(over), fill.max(-over));
        }
        work.height = if work.kind == WorkKind::RetainingWall { cut } else { fill };
        work.run = if work.kind == WorkKind::RetainingWall { run_of(self, work.kind) } else { 0.0 };
        if work.kind == WorkKind::LargerWaterway {
            let p = &self.rules.practice;
            let streams = edge.country.iter().flat_map(|c| &c.crossings);
            let near = streams.filter(|c| c.at >= work.from && c.at <= work.to && c.width <= p.culvert_widest);
            work.width = near.fold(p.gully_width, |most, c| most.max(c.width)) as f32;
        }
        work
    }
}

/// Sites that are one run across joints, by place in the set and among its sites.
struct Group {
    members: Vec<(usize, usize)>,
    options: Vec<Build>,
    refused: Vec<(Build, WhyNot)>,
}

fn others_at(track: &TrackGraph, edge: &Edge, end: End, id: EdgeId) -> impl Iterator<Item = EdgeId> + use<> {
    let node = track.node(edge.node(end));
    let found: Vec<EdgeId> =
        node.into_iter().flat_map(|n| n.forward.iter().chain(&n.back).copied()).filter(|e| *e != id).collect();
    found.into_iter()
}

/// Which ends of an edge finish in open ground, with no other track there.
pub(crate) fn open_ends(track: &TrackGraph, edge: &Edge) -> crate::earthworks::Caps {
    let open = |end: End| track.node(edge.node(end)).is_some_and(|n| n.edge_count() == 1);
    crate::earthworks::Caps { start: open(End::A), end: open(End::B) }
}

/// What can be built along a stretch to guard it, and what it would take.
#[derive(Clone, PartialEq, Debug)]
pub struct Offer {
    pub kind: WorkKind,
    /// As it would be built, with its height and width measured.
    pub work: LineWork,
    pub cost: Money,
    pub cost_per_metre: Money,
    /// Quantities and man-hours.
    pub bill: Bill,
}

/// The player's choices.
impl World {
    /// The track graph with a site built another way, and the pieces that changes.
    pub(crate) fn with_choice(
        &self,
        edge: EdgeId,
        site: usize,
        build: Build,
    ) -> Result<(TrackGraph, Vec<EdgeId>), CannotChoose> {
        self.with_choice_on(self.track.clone(), edge, site, build)
    }

    /// The same for a graph that more may have been planned in.
    pub(crate) fn with_choice_on(
        &self,
        mut track: TrackGraph,
        edge: EdgeId,
        site: usize,
        build: Build,
    ) -> Result<(TrackGraph, Vec<EdgeId>), CannotChoose> {
        if !self.may_engineer(&track, edge) {
            return Err(CannotChoose::NotPlanned);
        }
        let here = track.edge(edge).and_then(|e| e.sites.get(site)).cloned().ok_or(CannotChoose::NoSuchPlace)?;
        if !here.options.contains(&build) {
            return Err(CannotChoose::Impossible(here.refused.iter().find(|r| r.0 == build).map(|r| r.1)));
        }
        // A site that runs on into other pieces is chosen for all of them.
        for (id, at) in self.run_of_sites(&track, edge, site) {
            if let Some(site) = track.edge_mut(id).and_then(|e| e.sites.get_mut(at)) {
                (site.build, site.picked) = (build, true);
            }
        }
        let changed = self.engineer(&mut track, &[edge]);
        Ok((track, changed))
    }

    /// A site and those it runs on into, as pieces and places in their lists.
    pub(crate) fn run_of_sites(&self, track: &TrackGraph, edge: EdgeId, site: usize) -> Vec<(EdgeId, usize)> {
        let mut run = vec![(edge, site)];
        let mut i = 0;
        while i < run.len() {
            let (id, at) = run[i];
            i += 1;
            let Some(e) = track.edge(id) else { continue };
            let Some(here) = e.sites.get(at).filter(|s| s.is_major()) else { continue };
            for end in [End::A, End::B] {
                if !here.touches(end, e.segment.length) {
                    continue;
                }
                for other in others_at(track, e, end, id).filter(|o| self.may_engineer(track, *o)) {
                    let Some(there) = track.edge(other) else { continue };
                    let its_end = if there.a == e.node(end) { End::A } else { End::B };
                    let joined = there.sites.iter().position(|s| {
                        s.is_major()
                            && (s.kind == SiteKind::Ridge) == (here.kind == SiteKind::Ridge)
                            && s.touches(its_end, there.segment.length)
                    });
                    if let Some(at) = joined.filter(|at| !run.contains(&(other, *at))) {
                        run.push((other, at));
                    }
                }
            }
        }
        run
    }

    /// Chooses how a site is built: `site` is its place in [`Edge::sites`], and `build` one
    /// of its options. The pieces it is on are surveyed again. Other sites on them may move
    /// a little in the list, so look again after.
    pub fn choose(&mut self, edge: EdgeId, site: usize, build: Build) -> Result<(), CannotChoose> {
        let (track, changed) = self.with_choice(edge, site, build)?;
        self.take_up(track, &changed)
    }

    /// Leaves a site to be built the way reckoned cheapest again.
    pub fn unchoose(&mut self, edge: EdgeId, site: usize) -> Result<(), CannotChoose> {
        let mut track = self.track.clone();
        if !self.may_engineer(&track, edge) {
            return Err(CannotChoose::NotPlanned);
        }
        if track.edge(edge).is_none_or(|e| e.sites.get(site).is_none()) {
            return Err(CannotChoose::NoSuchPlace);
        }
        for (id, at) in self.run_of_sites(&track, edge, site) {
            if let Some(site) = track.edge_mut(id).and_then(|e| e.sites.get_mut(at)) {
                site.picked = false;
            }
        }
        let changed = self.engineer(&mut track, &[edge]);
        self.take_up(track, &changed)
    }

    /// Takes a changed plan for the company's own, unless something is wrong with it.
    fn take_up(&mut self, track: TrackGraph, changed: &[EdgeId]) -> Result<(), CannotChoose> {
        let before = std::mem::replace(&mut self.track, track);
        let mut problems: Vec<Problem> = Vec::new();
        for &id in changed {
            for problem in self.profile_problems(id) {
                if !problems.contains(&problem) {
                    problems.push(problem);
                }
            }
        }
        if problems.is_empty() {
            return Ok(());
        }
        self.track = before;
        Err(CannotChoose::Problems(problems))
    }

    /// Says what streams, rivers and wet ground lie along a planned piece, in place of
    /// anything said before; or with none, that nobody knows. The survey then looks at it
    /// again: culverts and bridges go where they are needed.
    pub fn set_country(&mut self, edge: EdgeId, country: Option<Country>) -> Result<(), CannotChoose> {
        let mut track = self.track.clone();
        if !self.may_engineer(&track, edge) {
            return Err(CannotChoose::NotPlanned);
        }
        if let Some(e) = track.edge_mut(edge) {
            e.country = country;
        }
        let changed = self.engineer(&mut track, &[edge]);
        self.take_up(track, &changed)
    }

    /// Everything that can be built to guard a stretch of a piece, given in metres from
    /// its A end, with what each would take there. Match it to a hazard with
    /// [`WorkKind::good_against`]. The other way to be out of reach of a river is to raise
    /// the line: see [`World::set_height`].
    pub fn protections(&self, edge: EdgeId, from: f64, to: f64) -> Vec<Offer> {
        let Some(labour) = &self.rules.labour else { return Vec::new() };
        WorkKind::PROTECTION
            .into_iter()
            .filter_map(|kind| {
                let work = self.guard(edge, kind, from, to)?;
                let bill = self.rules.work_bill(labour, &work);
                Some(Offer {
                    kind,
                    work,
                    cost: Money::dollars(bill.dollars),
                    cost_per_metre: Money::dollars(bill.dollars / work.length()),
                    bill,
                })
            })
            .collect()
    }

    /// A protection as it would be built, or None where there is nothing for it to do: a
    /// wall or a catch wants a cutting, riprap and a waterway a bank.
    fn guard(&self, edge: EdgeId, kind: WorkKind, from: f64, to: f64) -> Option<LineWork> {
        let e = self.track.edge(edge)?;
        let (from, to) = (from.max(0.0), to.min(e.segment.length));
        if to - from < 1.0 || !WorkKind::PROTECTION.contains(&kind) || (e.is_open() && !kind.fits_open_track()) {
            return None;
        }
        let work = self.measured(e, LineWork { asked: true, ..LineWork::new(kind, (from, to)) });
        let wants_ground = matches!(kind, WorkKind::RetainingWall | WorkKind::Riprap | WorkKind::LargerWaterway);
        (!wants_ground || work.height > 0.5).then_some(work)
    }

    /// Adds a protection to a stretch of a planned piece.
    pub fn protect(&mut self, edge: EdgeId, kind: WorkKind, from: f64, to: f64) -> Result<(), CannotChoose> {
        let mut track = self.track.clone();
        if !self.may_engineer(&track, edge) {
            return Err(CannotChoose::NotPlanned);
        }
        let work = self.guard(edge, kind, from, to).ok_or(CannotChoose::NoSuchPlace)?;
        if let Some(e) = track.edge_mut(edge) {
            // One of a kind over another is the same one, longer.
            let (mut from, mut to) = (work.from, work.to);
            e.works.retain(|w| {
                let joins = w.asked && w.kind == kind && w.to > from && w.from < to;
                if joins {
                    (from, to) = (from.min(w.from), to.max(w.to));
                }
                !joins
            });
            e.works.push(LineWork { from, to, ..work });
        }
        let changed = self.engineer(&mut track, &[edge]);
        self.take_up(track, &changed)
    }

    /// Adds a protection to a stretch of open track, as if in no time, and returns what it
    /// costs, which is not taken from the company's funds: as [`World::renew`] does. Not
    /// where there is one of the same kind already.
    pub fn protect_open(&mut self, edge: EdgeId, kind: WorkKind, from: f64, to: f64) -> Result<Money, CannotChoose> {
        let labour = self.rules.labour.as_ref().ok_or(CannotChoose::NotPlanned)?;
        let open = self.track.edge(edge).filter(|e| e.is_open()).ok_or(CannotChoose::NoSuchPlace)?;
        if open.works.iter().any(|w| w.kind == kind && w.to > from && w.from < to) {
            return Err(CannotChoose::NoSuchPlace);
        }
        let work = self.guard(edge, kind, from, to).ok_or(CannotChoose::Impossible(None))?;
        let cost = Money::dollars(self.rules.work_bill(labour, &work).dollars);
        let built = Some(self.now);
        if let Some(e) = self.track.edge_mut(edge) {
            e.works.push(LineWork { built, ..work });
        }
        Ok(cost)
    }

    /// Takes away the protections of a kind that reach into a stretch of a planned piece.
    pub fn unprotect(&mut self, edge: EdgeId, kind: WorkKind, from: f64, to: f64) -> Result<(), CannotChoose> {
        let mut track = self.track.clone();
        if !self.may_engineer(&track, edge) {
            return Err(CannotChoose::NotPlanned);
        }
        let Some(e) = track.edge_mut(edge) else { return Err(CannotChoose::NotPlanned) };
        let before = e.works.len();
        e.works.retain(|w| !(w.asked && w.kind == kind && w.to > from && w.from < to));
        if e.works.len() == before {
            return Err(CannotChoose::NoSuchPlace);
        }
        let changed = self.engineer(&mut track, &[edge]);
        self.take_up(track, &changed)
    }

    /// The sites on every piece of a project, as the piece and the place in its list. One
    /// that runs over several pieces is given once.
    pub fn sites(&self, project: ProjectId) -> Vec<(EdgeId, usize)> {
        let mut found: Vec<(EdgeId, usize)> = Vec::new();
        let mut seen: Vec<(EdgeId, usize)> = Vec::new();
        for &id in self.project(project).map_or(&[][..], |p| p.pieces()) {
            let count = self.track.edge(id).map_or(0, |e| e.sites.len());
            for at in 0..count {
                if !seen.contains(&(id, at)) {
                    seen.extend(self.run_of_sites(&self.track, id, at));
                    found.push((id, at));
                }
            }
        }
        found
    }
}
