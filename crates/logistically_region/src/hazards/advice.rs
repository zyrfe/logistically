//! What a strike usually does, and the words a surveyor would put it all in.
use super::*;

/// What a usual strike does, for something so many metres wide on a stretch so many
/// metres long. Judgement: a gang of the period with shovels, and material at hand.
pub(super) fn damage(kind: Kind, width: f64, length: f64) -> Damage {
    let none = Damage::default();
    match kind {
        // Snow 3 m deep over a formation 8 m wide.
        Kind::Avalanche => Damage { hours: 12.0 + width / 5.0, metres: width, clear: width * 24.0, ..none },
        Kind::Slide => Damage { hours: 60.0, metres: width, clear: width * 16.0, fill: width * 4.0, ..none },
        Kind::Rockfall => Damage { hours: 8.0, metres: 10.0, clear: 25.0, ..none },
        Kind::CuttingSlip => Damage { hours: 30.0, metres: 25.0, clear: 250.0, ..none },
        Kind::CuttingRockfall => Damage { hours: 6.0, metres: 10.0, clear: 20.0, ..none },
        Kind::Flood => {
            let metres = (length * 0.25).clamp(30.0, 400.0);
            Damage { hours: 48.0 + metres * 0.4, metres, fill: metres * 6.0, ..none }
        }
        // A bent or two gone: three weeks, more for a wide river.
        Kind::Scour => Damage { hours: 336.0 + 6.0 * width.min(100.0), metres: width.min(40.0), bridge: true, ..none },
        Kind::Washout => Damage { hours: 96.0, metres: 15.0, fill: 200.0, bridge: true, ..none },
        Kind::Drift => Damage { metres: length.min(400.0), snow: 1.0, ..none },
        Kind::SoftGround => Damage { hours: 24.0, metres: 40.0, fill: 150.0, ..none },
    }
}

fn number(n: f64) -> String {
    const WORDS: [&str; 13] =
        ["no", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve"];
    let n = if n > 12.0 { (n / 5.0).round() * 5.0 } else { n.round() };
    WORDS.get(n as usize).map_or_else(|| format!("{n:.0}"), |w| w.to_string())
}

/// A rate a year in words: "about once in eight winters".
pub fn how_often(rate: f64, winters: bool) -> String {
    let (one, many) = if winters { ("winter", "winters") } else { ("year", "years") };
    if rate <= 0.0 {
        "never".into()
    } else if rate >= 1.5 {
        format!("about {} times a {one}", number(rate)).replace("two times", "twice")
    } else if rate >= 0.75 {
        format!("about once a {one}")
    } else {
        format!("about once in {} {many}", number(1.0 / rate))
    }
}

/// The months in which something may happen: "December to April". Runs round the end of
/// the year are joined.
pub fn month_words(months: &ByMonth) -> String {
    const NAMES: [&str; 12] =
        ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    let on = |m: usize| months.0[m % 12] > 0.0;
    if (0..12).all(on) {
        return "at any time of year".into();
    }
    let runs: Vec<String> = (0..12)
        .filter(|m| on(*m) && !on(m + 11))
        .map(|from| {
            let to = (from..).find(|m| !on(m + 1)).unwrap_or(from) % 12;
            if to == from { NAMES[from].to_string() } else { format!("{} to {}", NAMES[from], NAMES[to]) }
        })
        .collect();
    runs.join(" and ")
}

/// The point of the compass one place lies toward from another; `y` is south.
pub(super) fn compass(from: DVec2, to: DVec2) -> &'static str {
    const WAYS: [&str; 8] = ["east", "south-east", "south", "south-west", "west", "north-west", "north", "north-east"];
    let way = to - from;
    WAYS[(way.y.atan2(way.x) / std::f64::consts::FRAC_PI_4).round().rem_euclid(8.0) as usize]
}

fn time(hours: f64) -> String {
    if hours < 20.0 {
        format!("{} hours", number(hours))
    } else if hours < 36.0 {
        "about a day".into()
    } else if hours < 24.0 * 14.0 {
        format!("about {} days", number(hours / 24.0))
    } else {
        format!("about {} weeks", number(hours / 168.0))
    }
}

impl Hazard {
    /// Whether it belongs to the winter, for counting in winters.
    pub fn wintry(&self) -> bool {
        matches!(self.kind, Kind::Avalanche | Kind::Drift)
    }

    /// The hazard, its cause, how often, when, what it would do and how sure that is, in a
    /// few sentences.
    pub fn advice(&self) -> String {
        let at = DVec2::from(self.at);
        let origin = DVec2::new(self.origin.at[0], self.origin.at[1]);
        let way = compass(at, origin);
        let away = ((origin.distance(at) / 50.0).round() * 50.0).max(50.0);
        let cause = match self.kind {
            Kind::Avalanche => format!("Snow avalanches from the open slope {away:.0} m to the {way}"),
            Kind::Slide => format!("Slides of earth from the hillside {away:.0} m to the {way}"),
            Kind::Rockfall => format!("Rock falling from the crags {away:.0} m to the {way}"),
            Kind::CuttingSlip => "Slips from the earth sides of the cutting".into(),
            Kind::CuttingRockfall => "Rock falling from the sides of the cutting".into(),
            Kind::Flood => format!("The river {away:.0} m to the {way} floods over the line"),
            Kind::Scour => "A great flood would undermine the bridge".into(),
            Kind::Washout => "A cloudburst up this hollow would carry away the culvert and the bank".into(),
            Kind::Drift => "Snow drifts across the line much deeper than it falls".into(),
            Kind::SoftGround => "Marsh here lets the bank sink".into(),
        };
        let d = &self.damage;
        let mut does = Vec::new();
        if d.hours > 0.0 {
            does.push(format!("shut the line {}", time(d.hours)));
        }
        if d.snow > 0.0 {
            does.push(format!("put a further {:.0} m of snow on {:.0} m of track", d.snow, d.metres));
        } else if d.bridge {
            does.push("mean rebuilding the crossing".into());
        } else {
            does.push(format!("leave {:.0} m of track to put right", d.metres));
        }
        let often = how_often(self.rate(), self.wintry());
        let guarded = if self.rate() < 0.99 * self.bare_rate() {
            format!(" ({} without its protection)", how_often(self.bare_rate(), self.wintry()).trim_start_matches("about "))
        } else {
            String::new()
        };
        let sure = match self.sure {
            Sureness::Good => "",
            Sureness::Rough => " This is a rough estimate.",
            Sureness::Guess => " This is no more than a guess until the ground is examined.",
        };
        let months = month_words(&self.months);
        format!("{cause}: {often}{guarded}, {months}. Each would {}.{sure}", does.join(" and "))
    }
}
