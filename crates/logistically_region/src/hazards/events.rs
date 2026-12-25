//! What a month of real weather does to a line that has been assessed.
use super::assess::kept_at;
use super::*;
use logistically_core::Rng;

/// Something that struck, or would have.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Event {
    pub kind: Kind,
    /// Its place in [`Assessment::hazards`].
    pub hazard: usize,
    /// Metres from the start of the line, and the place.
    pub along: f64,
    /// How far through the month it comes, from 0 to 1. [`Event::on_its_day`] moves it to
    /// a day whose weather explains it.
    pub when: f64,
    /// How great it is against the usual, which is 1. The damage has it counted in.
    pub size: f64,
    pub damage: Damage,
}

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Befallen {
    /// What struck the line.
    pub struck: Vec<Event>,
    /// What a protection kept off it: worth telling the player, and costs nothing.
    pub held: Vec<Event>,
}

/// What a month (1 to 12) brings to an assessed line. `weather` answers for a spot and so
/// many months before this one, 0 being this month itself; the twelve months to this one
/// are asked for, at each [`Watch::spot`]. The same line, weather and seed always get the
/// same answer. In made-up weather with the place's usual spread the strikes average to
/// [`Hazard::rate`].
///
/// The protections are those the assessment was made with: assess again when one is built.
/// The bare strikes do not change with that, so a shed holds what would have struck.
pub fn befalls(
    assessment: &Assessment,
    year: i32,
    month: u32,
    weather: &dyn Fn(Spot, u32) -> MonthWeather,
    seed: u64,
    rules: &Rules,
) -> Befallen {
    let m = (month.clamp(1, 12) - 1) as usize;
    let mut out = Befallen::default();
    for (i, hazard) in assessment.hazards.iter().enumerate() {
        let usual = hazard.bare.0[m] as f64;
        if usual <= 0.0 {
            continue;
        }
        let strength = hazard.watch.strength(hazard.kind, m, &|ago| weather(hazard.watch.spot, ago), rules);
        let name = |at: [f64; 2], size: f64| ((at[0] / size).floor() as i64 as u64) << 32 ^ (at[1] / size).floor() as i64 as u32 as u64;
        let when = (year as i64 as u64) << 8 ^ m as u64;
        let mut rng = Rng::new(seed).fork(when).fork(hazard.kind as u64).fork(name(hazard.at, 50.0));
        let mut crest = None;
        let strikes = if hazard.watch.river.is_some() {
            // One flood serves a whole neighbourhood: the higher places go under only when
            // the lower ones do. The waters do not say which river is which, so a
            // neighbourhood is a square of 32 km.
            let spot = hazard.watch.spot;
            let mut water = Rng::new(seed).fork(when).fork(0xF100D).fork(name([spot.x, spot.z], 32_000.0));
            let strikes = u32::from(water.chance(strength));
            crest = Some(water.unit());
            strikes
        } else {
            poisson(usual * strength, &mut rng)
        };
        for _ in 0..strikes {
            let along = rng.range(hazard.from, hazard.to);
            let size = (0.5 * (rng.unit() + rng.unit() + rng.unit() + rng.unit() - 2.0) * 1.7 - 0.12).exp();
            let d = hazard.damage;
            let event = Event {
                kind: hazard.kind,
                hazard: i,
                along,
                when: crest.unwrap_or_else(|| rng.unit()),
                size,
                damage: Damage {
                    hours: d.hours * size,
                    metres: d.metres * size,
                    clear: d.clear * size,
                    fill: d.fill * size,
                    snow: d.snow * size,
                    bridge: d.bridge,
                },
            };
            if rng.chance(kept_at(hazard.kind, along, &assessment.protections, rules)) {
                out.struck.push(event);
            } else {
                out.held.push(event);
            }
        }
    }
    out.struck.sort_by(|a, b| a.when.total_cmp(&b.when));
    out.held.sort_by(|a, b| a.when.total_cmp(&b.when));
    out
}

impl Event {
    /// Moves it to a day of the month that would bring it, given the weather of each day
    /// at the hazard's spot: new snow or thaw for an avalanche, rain for a slide or a
    /// flood, a night of frost for rock.
    pub fn on_its_day(&mut self, days: &[MonthWeather]) {
        let weight = |i: usize| {
            let day = days[i];
            let (rain, snow) = if day.temperature > 0.5 { (day.precipitation, 0.0) } else { (0.0, day.precipitation) };
            match self.kind {
                Kind::Avalanche => snow + 3.0 * day.temperature.max(0.0),
                Kind::Drift => snow,
                Kind::Rockfall | Kind::CuttingRockfall => (-(day.temperature / 3.0).powi(2)).exp() + rain / 20.0,
                _ => (rain + 2.0 * day.temperature.max(0.0) * f64::from(rain > 0.0)).powi(2),
            }
        };
        let total: f64 = (0..days.len()).map(weight).sum();
        if total <= 0.0 {
            return;
        }
        let mut left = self.when * total;
        for i in 0..days.len() {
            let w = weight(i);
            if left < w {
                self.when = (i as f64 + left / w) / days.len() as f64;
                return;
            }
            left -= w;
        }
    }
}

fn poisson(mean: f64, rng: &mut Rng) -> u32 {
    let stop = (-mean.min(50.0)).exp();
    let (mut n, mut left) = (0, rng.unit());
    while left > stop {
        n += 1;
        left *= rng.unit();
    }
    n
}
