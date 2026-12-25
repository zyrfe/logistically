//! What would lessen a hazard: moving the line, raising it, or building something.
use super::advice::compass;
use super::*;

/// A shift of the line that gets clear.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Move {
    /// Metres to the side.
    pub metres: f64,
    /// Where the middle of the stretch would lie.
    pub to: [f64; 2],
    /// Which way that is, by the compass.
    pub toward: String,
    /// What the move amounts to: "across the valley".
    pub how: String,
    /// What else would bear on the line there.
    pub meets: Vec<Kind>,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum Way {
    Move(Move),
    /// Lift the formation by so many metres, which also makes a cutting shallower.
    Raise(f64),
    /// Build something over a stretch, in metres from the start of the line.
    Build(Protected),
}

/// One thing the player might do about one hazard.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Remedy {
    pub way: Way,
    /// The share of the present strikes it would stop.
    pub removes: f64,
    /// Strikes a year that would be left.
    pub left: f64,
}

impl Remedy {
    pub fn words(&self) -> String {
        let what = match &self.way {
            Way::Move(m) => {
                let meets = if m.meets.is_empty() {
                    String::new()
                } else {
                    format!(" (but there it meets {})", m.meets.iter().map(|k| k.name()).collect::<Vec<_>>().join(", "))
                };
                format!("Move the line about {:.0} m {}, {}{meets}", m.metres, m.toward, m.how)
            }
            Way::Raise(metres) => format!("Raise the line by {metres} m"),
            Way::Build(p) => format!("Build {} over {:.0} m", p.kind.name(), p.to - p.from),
        };
        format!("{what}: stops {:.0}% of them", self.removes * 100.0)
    }
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Avalanche => "avalanches",
            Kind::Slide => "slides",
            Kind::Rockfall => "falling rock",
            Kind::CuttingSlip => "slips in the cutting",
            Kind::CuttingRockfall => "rock falling in the cutting",
            Kind::Flood => "floods",
            Kind::Scour => "scour at the bridge",
            Kind::Washout => "washouts",
            Kind::Drift => "snow drifts",
            Kind::SoftGround => "soft ground",
        }
    }
}

impl Protection {
    pub fn name(self) -> &'static str {
        match self {
            Protection::SnowShed => "a snow shed",
            Protection::Gallery => "a rock gallery",
            Protection::DeflectingWall => "a deflecting wall",
            Protection::RockCatch => "a catch ditch and fence",
            Protection::RetainingWall => "retaining walls",
            Protection::Drains => "stone drains",
            Protection::Riprap => "riprap on the bank",
            Protection::LargerWaterway => "a larger waterway",
            Protection::SnowFence => "snow fences",
            Protection::MattressAndDrains => "a brushwood mattress and drains",
        }
    }
}

/// Distances tried to either side, and heights.
const ASIDE: [f64; 10] = [50.0, 100.0, 150.0, 200.0, 300.0, 400.0, 600.0, 800.0, 1_200.0, 1_600.0];
const UP: [f64; 6] = [0.5, 1.0, 1.5, 2.0, 3.0, 4.0];
/// The share of the strikes that may be left for a move or a lift to count as clear.
const CLEAR: f64 = 0.1;

impl Survey {
    /// What would lessen one hazard of a line, the most effective first. Each move is
    /// tried on the ground: a few milliseconds once the neighbourhood has been read, and
    /// more where a move leads out of it, so ask for the hazard the player is looking at.
    pub fn remedies(&mut self, hazard: &Hazard, line: &Line, country: &Country) -> Vec<Remedy> {
        let (bare, now) = (hazard.bare_rate(), hazard.rate());
        let mut out = Vec::new();
        if bare <= 0.0 || now <= 0.0 {
            return out;
        }
        for kind in Protection::ALL {
            let removes = self.rules.removes(kind, hazard.kind);
            let stands = line.protections.iter().any(|p| p.kind == kind && p.from <= hazard.from && p.to >= hazard.to);
            if removes > 0.0 && !stands {
                let build = Protected { kind, from: hazard.from.max(0.0), to: hazard.to };
                let with: Vec<Protected> = line.protections.iter().copied().chain([build]).collect();
                let left = bare * assess::kept(hazard.kind, hazard.from, hazard.to, &with, &self.rules);
                if left < now {
                    out.push(Remedy { way: Way::Build(build), removes: 1.0 - left / now, left });
                }
            }
        }

        // The protections would have to go with it, so what is tried is the bare line
        // against the bare line.
        let part = part(line, hazard.from, hazard.to);
        let rate = |survey: &mut Survey, part: &Line| -> f64 {
            survey.hazards(part, country, Some(hazard.kind)).iter().map(Hazard::bare_rate).sum()
        };
        let raises = matches!(hazard.kind, Kind::Flood | Kind::Drift | Kind::CuttingSlip | Kind::CuttingRockfall);
        if raises {
            for up in UP {
                let left = rate(self, &raised(&part, up, country));
                if left <= bare * CLEAR {
                    out.push(Remedy { way: Way::Raise(up), removes: 1.0 - left / bare, left });
                    break;
                }
            }
        }
        let moves = matches!(hazard.kind, Kind::Avalanche | Kind::Slide | Kind::Rockfall | Kind::Flood | Kind::SoftGround);
        if moves && part.points.len() > 1 {
            let chord = DVec2::from(part.points[part.points.len() - 1]) - DVec2::from(part.points[0]);
            let aside = chord.perp().normalize_or(DVec2::X);
            for side in [aside, -aside] {
                for metres in ASIDE {
                    let moved = Line { points: part.points.iter().map(|p| (DVec2::from(*p) + side * metres).into()).collect(), ..Line::default() };
                    let left = rate(self, &moved);
                    if left > bare * CLEAR {
                        continue;
                    }
                    let mut meets: Vec<Kind> = self
                        .hazards(&moved, country, None)
                        .into_iter()
                        .filter(|h| h.kind != hazard.kind && h.bare_rate() > 0.02)
                        .map(|h| h.kind)
                        .collect();
                    meets.sort();
                    meets.dedup();
                    let (from, to) = (DVec2::from(hazard.at), DVec2::from(hazard.at) + side * metres);
                    let wet = country.waters.is_water(to) || country.ground.is_water(to.x, to.y);
                    if !wet {
                        let how = how(hazard, from, to, country);
                        let way = Way::Move(Move { metres, to: to.into(), toward: compass(from, to).into(), how, meets });
                        out.push(Remedy { way, removes: 1.0 - left / bare, left });
                        break;
                    }
                }
            }
        }
        out.sort_by(|a, b| b.removes.total_cmp(&a.removes));
        out
    }
}

/// What a move amounts to on the ground.
fn how(hazard: &Hazard, from: DVec2, to: DVec2, country: &Country) -> String {
    let height = |p: DVec2| country.ground.height(p.x, p.y) as f64;
    let (a, b) = (height(from), height(to));
    let lowest = (1..20).map(|k| height(from.lerp(to, k as f64 / 20.0))).fold(f64::MAX, f64::min);
    let origin = DVec2::new(hazard.origin.at[0], hazard.origin.at[1]);
    let farther = to.distance(origin) > from.distance(origin);
    let words = if farther && lowest < a.min(b) - 3.0 {
        "across the valley"
    } else if farther && !country.waters.crossings(from, to).is_empty() {
        "across the river"
    } else if hazard.kind == Kind::Flood && farther && b > a {
        "back from the river and higher"
    } else if hazard.kind == Kind::Flood && farther {
        "back from the river"
    } else if b > a + 5.0 {
        "higher up the slope"
    } else if farther {
        "out from the foot of the slope"
    } else {
        "to better ground"
    };
    words.into()
}

/// The stretch of a line between two distances, with its sections and no protections.
fn part(line: &Line, from: f64, to: f64) -> Line {
    let mut points: Vec<[f64; 2]> = Vec::new();
    let mut start = 0.0;
    for leg in line.points.windows(2) {
        let (a, b) = (DVec2::from(leg[0]), DVec2::from(leg[1]));
        let length = a.distance(b);
        let (low, high) = (from.max(start), to.min(start + length));
        if high > low && length > 0.0 {
            if points.is_empty() {
                points.push(a.lerp(b, (low - start) / length).into());
            }
            points.push(a.lerp(b, (high - start) / length).into());
        }
        start += length;
    }
    let begin = from.max(0.0);
    let sections = line
        .sections
        .iter()
        .filter(|s| s.to > from && s.from < to)
        .map(|s| Section { from: s.from - begin, to: s.to - begin, ..*s })
        .collect();
    Line { points, sections, protections: Vec::new() }
}

/// The same stretch so many metres higher.
fn raised(part: &Line, up: f64, country: &Country) -> Line {
    let mut out = part.clone();
    let up = up as f32;
    if out.sections.is_empty() {
        // On the ground: a bank that follows it, in pieces no longer than a station.
        let mut start = 0.0;
        for leg in part.points.windows(2) {
            let (a, b) = (DVec2::from(leg[0]), DVec2::from(leg[1]));
            let length = a.distance(b);
            let pieces = (length / 50.0).ceil().max(1.0) as usize;
            for k in 0..pieces {
                let level = |k: usize| {
                    let p = a.lerp(b, k as f64 / pieces as f64);
                    country.ground.height(p.x, p.y) + up
                };
                out.sections.push(Section {
                    from: start + length * k as f64 / pieces as f64,
                    to: start + length * (k + 1) as f64 / pieces as f64,
                    level: [level(k), level(k + 1)],
                    cut: 0.0,
                    rock: None,
                    carried: None,
                });
            }
            start += length;
        }
    } else {
        for s in &mut out.sections {
            s.level = s.level.map(|l| l + up);
            s.cut = (s.cut - up).max(0.0);
        }
    }
    out
}
