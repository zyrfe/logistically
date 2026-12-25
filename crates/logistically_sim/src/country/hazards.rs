//! What the ground, the water and the weather may do to a line, and what would lessen it.
//! Questions only: what does befall it once it is open is in `strikes`.
//!
//! A line given as points on the map has nothing known of how it would be built,
//! so it is taken to lie on the ground with a bridge over each river, as
//! [`logistically_region::hazards::Line`] has it. It then has no cuttings to slip and no
//! banks to stand clear of a flood, and the advice says that it is unsure. A planned project
//! has its works known: see [`super::project`].
use super::Country;
use glam::DVec2;
use logistically_core::Money;
use logistically_region::hazards::{self, Assessment, Damage, Earth, Hazard, Kind, Line, Remedy, Sureness, Survey, Way};
use std::collections::BTreeSet;
use std::sync::PoisonError;

/// One hazard on one stretch of a line.
#[derive(Clone, PartialEq, Debug)]
pub struct HazardView {
    pub kind: Kind,
    /// "avalanches", "floods".
    pub name: &'static str,
    /// Metres from the start of the line.
    pub from: f64,
    pub to: f64,
    /// The middle of the stretch.
    pub at: DVec2,
    /// Where it comes from: the ground it starts on or floods, a closed ring or nothing;
    /// and the way it comes, start first, or nothing.
    pub outline: Vec<DVec2>,
    pub path: Vec<DVec2>,
    /// Strikes expected in each month, January first; in a year; and that in words.
    pub months: [f32; 12],
    pub a_year: f64,
    pub how_often: String,
    pub when: String,
    /// What it is, how often it comes, what it would do and how sure that is, in a few
    /// sentences.
    pub advice: String,
    /// What a usual strike does.
    pub damage: Damage,
    pub sure: Sureness,
}

/// The hazards along a line.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct HazardsView {
    /// Metres from end to end.
    pub length: f64,
    /// Hours a year the line may expect to be shut by them, at most, snow on the rails
    /// apart.
    pub shut_hours: f64,
    /// By where they begin.
    pub hazards: Vec<HazardView>,
}

/// Something that would lessen a hazard.
#[derive(Clone, PartialEq, Debug)]
pub struct RemedyView {
    /// "Move the line about 200 m west, out from the foot of the slope: stops 96% of them".
    pub words: String,
    /// The share of the present strikes it would stop, and strikes a year left.
    pub removes: f64,
    pub left: f64,
    /// Where the middle of the stretch would go, if it is to move the line.
    pub moves_to: Option<DVec2>,
    /// Metres to raise the line by, if it is that.
    pub raises: Option<f64>,
    /// What to build and over which metres of the line, if it is that.
    pub builds: Option<(hazards::Protection, f64, f64)>,
    /// What that would cost to build. Known only for a planned project, and not where the
    /// land crate finds nothing for it to do.
    pub price: Option<Money>,
    /// What to give [`logistically_land::World::protect`] to have it built: each piece of
    /// track, with what and between which metres from its A end. Only for a planned project.
    pub guards: Vec<(logistically_land::EdgeId, logistically_land::WorkKind, f64, f64)>,
}

/// The surveyor's desk: the ground already read, and the last line looked at.
#[derive(Default)]
pub(super) struct Desk {
    survey: Option<Survey>,
    /// Squares of country whose slopes have been read.
    read: BTreeSet<(i32, i32)>,
    last: Option<(Line, Assessment)>,
}

/// Metres across the squares counted in [`Desk::read`].
const SQUARE: f64 = 8_192.0;

impl Desk {
    fn survey(&mut self) -> &mut Survey {
        self.survey.get_or_insert_with(|| Survey::new(hazards::Rules::default()))
    }

    /// Clears the desk before it holds more than so many squares of country.
    fn make_room(&mut self, points: &[DVec2], most: usize) {
        let before = self.read.len();
        for leg in points.windows(2) {
            let steps = (leg[0].distance(leg[1]) / (0.5 * SQUARE)).ceil().max(1.0) as usize;
            self.read.extend((0..=steps).map(|k| {
                let at = leg[0].lerp(leg[1], k as f64 / steps as f64) / SQUARE;
                (at.x.floor() as i32, at.y.floor() as i32)
            }));
        }
        if before > 0 && self.read.len() > most {
            *self = Desk::default();
            self.make_room(points, most);
        }
    }

    fn assess(&mut self, line: &Line, country: &hazards::Country) -> &(Line, Assessment) {
        if self.last.as_ref().is_none_or(|(last, _)| last != line) {
            let found = self.survey().assess(line, country);
            self.last = Some((line.clone(), found));
        }
        self.last.as_ref().expect("just put there")
    }
}

fn points(ring: &[[f64; 2]]) -> Vec<DVec2> {
    ring.iter().map(|p| DVec2::from_array(*p)).collect()
}

fn view(h: &Hazard) -> HazardView {
    HazardView {
        kind: h.kind,
        name: h.kind.name(),
        from: h.from,
        to: h.to,
        at: DVec2::from_array(h.at),
        outline: points(&h.origin.outline),
        path: points(&h.origin.path),
        months: h.months.0,
        a_year: h.rate(),
        how_often: hazards::how_often(h.rate(), h.wintry()),
        when: hazards::month_words(&h.months),
        advice: h.advice(),
        damage: h.damage,
        sure: h.sure,
    }
}

fn remedy_view(r: &Remedy) -> RemedyView {
    RemedyView {
        words: r.words(),
        removes: r.removes,
        left: r.left,
        moves_to: if let Way::Move(m) = &r.way { Some(DVec2::from_array(m.to)) } else { None },
        raises: if let Way::Raise(metres) = r.way { Some(metres) } else { None },
        builds: if let Way::Build(p) = r.way { Some((p.kind, p.from, p.to)) } else { None },
        price: None,
        guards: Vec::new(),
    }
}

/// An assessment as plain data.
pub(super) fn view_of(found: &Assessment) -> HazardsView {
    HazardsView {
        length: found.length,
        shut_hours: found.hours(),
        hazards: found.hazards.iter().map(view).collect(),
    }
}

impl Country {
    /// Looks at a line with the desk: what the last line's surveyors read is not read again.
    fn at_the_desk<T>(&self, line: &Line, ask: impl FnOnce(&mut Desk, &hazards::Country) -> T) -> T {
        let earth = |at: DVec2| self.earth(at);
        let water = self.water();
        let banks = |at: DVec2| water.bank(at);
        let country = hazards::Country {
            earth: Some(&earth),
            banks: Some(&banks),
            ..hazards::Country::new(&self.cut, &self.sky, &water)
        };
        // A desk left by a panic is only half-read work: begin again.
        let mut desk = self.desk.lock().unwrap_or_else(|broken| {
            self.desk.clear_poison();
            let mut desk = PoisonError::into_inner(broken);
            *desk = Desk::default();
            desk
        });
        desk.make_room(&points(&line.points), self.rules.hazard_squares);
        ask(&mut desk, &country)
    }

    /// The soil, the rock and the trees at a point, as nature left them: what the company
    /// has dug or felled is not seen.
    fn earth(&self, at: DVec2) -> Earth {
        let earth = self.cover.earth_at(&self.cut, at.x, at.y);
        Earth { soil: earth.soil_depth, rock: earth.bare_rock, wooded: earth.trees }
    }

    /// What may befall a line laid on the ground through these points. The first time in a
    /// neighbourhood the slopes for 2.5 km round are read; after that it is quick.
    pub fn hazards_along(&self, line: &[DVec2]) -> HazardsView {
        self.hazards_on(&Line::along(line))
    }

    /// What would lessen one of the hazards of a line, by its place in
    /// [`HazardsView::hazards`], the most effective first. Each is tried on the ground, so
    /// ask for the hazard being looked at and not for all of them at every move.
    pub fn remedies_along(&self, line: &[DVec2], hazard: usize) -> Vec<RemedyView> {
        self.remedies_on(&Line::along(line), hazard)
    }

    /// The same for a line whose works are known.
    pub(super) fn hazards_on(&self, line: &Line) -> HazardsView {
        self.at_the_desk(line, |desk, country| view_of(&desk.assess(line, country).1))
    }

    /// The whole assessment, to draw events from.
    pub(super) fn assessment_of(&self, line: &Line) -> Assessment {
        self.at_the_desk(line, |desk, country| desk.assess(line, country).1.clone())
    }

    pub(super) fn remedies_on(&self, line: &Line, hazard: usize) -> Vec<RemedyView> {
        self.at_the_desk(line, |desk, country| {
            let (line, found) = desk.assess(line, country).clone();
            let Some(hazard) = found.hazards.get(hazard) else { return Vec::new() };
            desk.survey().remedies(hazard, &line, country).iter().map(remedy_view).collect()
        })
    }
}
