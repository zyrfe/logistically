//! Who holds the land along a line, what they would let a railway have, and what each
//! province a line crosses gives and charges. Questions only: nothing is bought here.
use super::{Country, words};
use glam::DVec2;
use logistically_core::{Money, PartyId};
use logistically_region::holdings::When;
use logistically_region::owners::{Claim, Disposition, Offer, Owner, Right};
use logistically_region::provinces::{RailwayAid, Standing};

/// A right to run a line over somebody's land, and what they would take for it.
#[derive(Clone, PartialEq, Debug)]
pub struct RightView {
    pub right: Right,
    /// "Buy the strip", "A right of way for ever".
    pub words: &'static str,
    /// The figure, which is for each year if `yearly`.
    pub figure: Money,
    pub yearly: bool,
    /// Days the dealing is likely to take.
    pub days: f64,
}

/// One owner along a line, and what the line means to them.
#[derive(Clone, PartialEq, Debug)]
pub struct ClaimView {
    /// The number of the lot or strip, the same in every game with this seed.
    pub lot: u64,
    /// "North-east quarter of section 9".
    pub holding: String,
    pub outline: Vec<DVec2>,
    pub province: u32,
    pub owner: String,
    /// More of who that is: "Aged 54, with a mortgage on the land".
    pub who: String,
    /// Whether it is public land.
    pub public: bool,
    /// Whether it is the company's already.
    pub ours: bool,
    pub disposition: Disposition,
    pub temper: &'static str,
    /// How they came by it, in a sentence.
    pub came_by: String,
    /// Metres along the line to where its strip first comes in, metres of line inside, and
    /// square metres wanted.
    pub from: f64,
    pub length: f64,
    pub area: f64,
    /// Square metres of each part left, the largest first: more than one is a holding cut
    /// in two.
    pub left: Vec<f64>,
    /// What the whole holding is worth, the strip wanted, and what the rest loses.
    pub worth: Money,
    pub strip_worth: Money,
    pub severance: Money,
    /// What they would let the railway have. Nothing if they will not deal.
    pub offers: Vec<RightView>,
    /// What arbitrators would award if the railway took the strip, where the law lets it.
    pub award: Option<RightView>,
}

impl ClaimView {
    /// The least this owner can be settled with once for all: the cheapest right on offer
    /// that is not by the year, or else the award.
    pub fn cheapest(&self) -> Option<&RightView> {
        let offers = self.offers.iter().filter(|o| !o.yearly).min_by_key(|o| o.figure);
        offers.or(self.award.as_ref())
    }

    /// Whether nothing is on offer here, for a price or by the year.
    pub fn will_not_deal(&self) -> bool {
        !self.ours && self.offers.is_empty()
    }
}

/// A province a line runs through, and what it would give and charge.
#[derive(Clone, PartialEq, Debug)]
pub struct LineProvinceView {
    pub id: u32,
    pub title: String,
    /// Metres of the line in it.
    pub length: f64,
    /// What it gives toward a railway, how it taxes one and how land may be taken there, a
    /// sentence each. In country that is not organised there is nobody to do any of it.
    pub aid: String,
    pub tax: String,
    pub taking: String,
    /// Money it would give for the line as drawn.
    pub cash: Money,
    /// About how many hectares of land it would give, by the share round the line that is
    /// not taken up.
    pub hectares: f64,
}

/// The land along a line.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct LineLandView {
    /// Metres from end to end, and across the strip wanted.
    pub length: f64,
    pub width: f64,
    /// In the order the line meets them.
    pub claims: Vec<ClaimView>,
    pub provinces: Vec<LineProvinceView>,
    /// Metres in country nobody has surveyed, and over water and strand. Both are public.
    pub unsurveyed: f64,
    pub water: f64,
    /// What the cheapest way through comes to, taking the strip by law from those who will
    /// not deal where the law allows, and the part of it that is such awards.
    pub cheapest: Money,
    pub awards: Money,
    /// Days until the slowest of those dealings is done, if all are begun at once.
    pub days: f64,
    /// Owners who offer nothing.
    pub unwilling: usize,
    /// Those of them from whom the land cannot be taken either: the line cannot pass.
    pub barred: usize,
}

/// What sort of holder has a piece of land, for colouring a map.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum HolderKind {
    Public,
    Person,
    /// Somebody who has died, until the executors are done.
    Estate,
    Bank,
    LandCompany,
    Reserve,
    /// The player's company, and anybody else the simulation knows.
    Ours,
    Party,
}

impl HolderKind {
    fn of(owner: &Owner) -> HolderKind {
        match owner {
            Owner::Crown => HolderKind::Public,
            Owner::Person(_) => HolderKind::Person,
            Owner::Estate { .. } => HolderKind::Estate,
            Owner::Bank(_) => HolderKind::Bank,
            Owner::LandCompany(_) => HolderKind::LandCompany,
            Owner::Reserve(_) => HolderKind::Reserve,
            Owner::Party(party) if *party == crate::PLAYER => HolderKind::Ours,
            Owner::Party(_) => HolderKind::Party,
        }
    }
}

/// A piece of land and who has it, for a map seen from near.
#[derive(Clone, PartialEq, Debug)]
pub struct LotLandView {
    pub lot: u64,
    pub holding: String,
    pub outline: Vec<DVec2>,
    pub province: u32,
    pub owner: String,
    pub who: String,
    pub holder: HolderKind,
    pub public: bool,
    /// The year it left the public domain.
    pub taken: Option<i32>,
    pub came_by: String,
}

pub(super) fn right_view(offer: &Offer) -> RightView {
    RightView {
        right: offer.right,
        words: words::right(offer.right),
        figure: offer.figure,
        yearly: offer.right == Right::Lease,
        days: offer.days,
    }
}

impl Country {
    /// Everybody along a line on a day, for a strip so many metres wide. `ours` is the
    /// company, and `party` names whoever else the simulation knows.
    pub(crate) fn land_along(
        &self,
        line: &[DVec2],
        width: f64,
        on: When,
        ours: PartyId,
        party: &dyn Fn(PartyId) -> String,
    ) -> LineLandView {
        let found = self.holdings.claims(line, width, on, &self.owners);
        let claim = |c: &Claim| {
            let (owner, who) = words::owner(&c.owner, on, party);
            ClaimView {
                lot: c.holding.id.0,
                holding: words::lot(&c.holding),
                outline: c.holding.outline.clone(),
                province: c.holding.province.0,
                owner,
                who,
                public: c.owner == Owner::Crown,
                ours: c.owner == Owner::Party(ours),
                disposition: c.disposition,
                temper: words::disposition(c.disposition),
                came_by: words::came_by(c.how, c.since),
                from: c.first,
                length: c.length,
                area: c.area,
                left: c.left.clone(),
                worth: c.worth,
                strip_worth: c.strip_worth,
                severance: c.severance,
                offers: c.offers.iter().map(right_view).collect(),
                award: c.compelled.as_ref().map(right_view),
            }
        };
        let mut view = LineLandView {
            length: found.length(),
            width,
            claims: found.claims.iter().map(claim).collect(),
            provinces: self.provinces_along(line),
            unsurveyed: found.unsurveyed,
            water: found.water,
            ..LineLandView::default()
        };
        for claim in view.claims.iter().filter(|c| !c.ours) {
            view.unwilling += usize::from(claim.will_not_deal());
            let Some(way) = claim.cheapest() else {
                view.barred += 1;
                continue;
            };
            view.cheapest += way.figure;
            view.awards += if claim.will_not_deal() { way.figure } else { Money::ZERO };
            view.days = view.days.max(way.days);
        }
        view
    }

    fn provinces_along(&self, line: &[DVec2]) -> Vec<LineProvinceView> {
        let governments = self.holdings.provinces();
        let mut lengths: Vec<(logistically_region::ProvinceId, f64)> = Vec::new();
        for (id, length) in governments.along(line) {
            match lengths.iter_mut().find(|l| l.0 == id) {
                Some(met) => met.1 += length,
                None => lengths.push((id, length)),
            }
        }
        lengths
            .into_iter()
            .filter_map(|(id, length)| {
                let province = governments.get(id)?;
                let mut view = LineProvinceView {
                    id: id.0,
                    title: words::title(province),
                    length,
                    aid: String::new(),
                    tax: String::new(),
                    taking: String::new(),
                    cash: Money::ZERO,
                    hectares: 0.0,
                };
                if province.standing != Standing::Unorganised {
                    let laws = &province.policies;
                    view.aid = words::aid(&laws.aid);
                    view.tax = words::tax(&laws.tax);
                    view.taking = words::compulsion(laws.compulsion.as_ref());
                    match laws.aid {
                        RailwayAid::Nothing => {}
                        RailwayAid::Cash { per_kilometre } => view.cash = per_kilometre.scaled(length / 1_000.0),
                        RailwayAid::AlternateSections { each_side } => {
                            view.hectares = 0.5 * 1e-4 * self.public_beside(line, each_side, id);
                        }
                    }
                }
                Some(view)
            })
            .collect()
    }

    /// About how many square metres of land not taken up lie within so many metres of a
    /// line in one province, by looking at squares of the coarse field.
    fn public_beside(&self, line: &[DVec2], each_side: f64, province: logistically_region::ProvinceId) -> f64 {
        let step = self.rules.grant_look;
        let near = |at: DVec2| {
            line.windows(2).any(|leg| {
                let along = leg[1] - leg[0];
                let t = ((at - leg[0]).dot(along) / along.length_squared().max(1e-9)).clamp(0.0, 1.0);
                at.distance(leg[0] + along * t) <= each_side
            })
        };
        let low = line.iter().fold(DVec2::INFINITY, |a, b| a.min(*b)) - each_side;
        let high = line.iter().fold(DVec2::NEG_INFINITY, |a, b| a.max(*b)) + each_side;
        let (across, down) = (((high - low) / step).x.ceil() as usize, ((high - low) / step).y.ceil() as usize);
        let mut area = 0.0;
        for i in 0..across * down {
            let at = low + DVec2::new((i % across) as f64 + 0.5, (i / across) as f64 + 0.5) * step;
            if !near(at) {
                continue;
            }
            // Water can never be taken up, and is no land to give.
            if let Some(c) = self.holdings.coarse(at).filter(|c| c.province == Some(province) && c.most > 0.0) {
                area += step * step * f64::from(1.0 - c.taken);
            }
        }
        area
    }

    /// Every lot that meets a rectangle on a day, whole, with its owner. `None` for a
    /// rectangle more than `CountryRules::nearest_map` metres along a side, which would hold
    /// too many: draw [`Country::settled_land`] there instead.
    pub(crate) fn lots_within(&self, low: DVec2, high: DVec2, on: When, party: &dyn Fn(PartyId) -> String) -> Option<Vec<LotLandView>> {
        let size = high - low;
        if !(size.min_element() >= 0.0 && size.max_element() <= self.rules.nearest_map) {
            return None;
        }
        let lots = self.holdings.owned_within(low, high, on, &self.owners);
        Some(
            lots.iter()
                .map(|(holding, title)| {
                    let last = title.steps.last();
                    let current = title.owner();
                    let (owner, who) = words::owner(&current, on, party);
                    LotLandView {
                        lot: holding.id.0,
                        holding: words::lot(holding),
                        outline: holding.outline.clone(),
                        province: holding.province.0,
                        owner,
                        who,
                        holder: HolderKind::of(&current),
                        public: current == Owner::Crown,
                        taken: holding.taken,
                        came_by: words::came_by(last.map(|s| s.how), last.map(|s| s.on)),
                    }
                })
                .collect(),
        )
    }
}
