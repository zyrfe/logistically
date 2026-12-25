//! What an easier ruling grade costs on the opening lines, with a surveyor that will move
//! more earth to get it, built by four gangs in fair weather: `cargo run --release -p logistically_sim --example grades`.
#[path = "../tests/common/mod.rs"]
mod common;
use common::*;
use logistically_sim::*;

fn main() {
    for limit in [0.03, 0.0275, 0.025, 0.0225, 0.02, 0.015, 0.0125] {
        for both in [false, true] {
            let sim = new_game();
            let camp = site_at(&sim, sim.works_sites("logging_camp")[0]);
            let mill = sim.works_sites("sawmill")[0];
            let market = sim.site_view(mill).unwrap().needs.iter().find(|n| !n.inbound).unwrap().other_end;
            let market = site_at(&sim, market);
            let mut land = sim.land;
            let ok = survey_line(&mut land, camp, limit) && (!both || survey_line(&mut land, market, limit));
            let (mut up, mut down, mut metres, mut curve) = (0.0f64, 0.0f64, 0.0, f64::INFINITY);
            for (_, e) in land.track.edges() {
                up = up.max(e.segment.grade());
                down = down.min(e.segment.grade());
                metres += e.segment.length;
                curve = curve.min(e.segment.radius().unwrap_or(f64::INFINITY));
            }
            // Built on credit: only the bill is wanted.
            let funds = Money::dollars(5_000_000.0);
            land.company.funds = funds;
            for _ in 0..3 {
                land.hire_gang(40);
            }
            let mut hours = 0;
            while land.track.edges().any(|(_, e)| !e.is_open()) && hours < 24 * 900 {
                hours += 1;
                land.advance(GameTime(hours * 3600));
                if land.company.spoil > land.rules.spoil_limit / 2.0 {
                    let n = hours % 200;
                    let side = land.home + glam::DVec2::new(900.0 + 40.0 * (n % 20) as f64, 40.0 * (n / 20) as f64);
                    land.tip_spoil(side);
                }
            }
            println!(
                "{:.2}%  {}{}: {:.1} km, grades {:.2}% to {:.2}%, tightest curve {curve:.0} m, cost {}, {:.0} days",
                limit * 100.0,
                if both { "camp and town" } else { "camp" },
                if ok { "" } else { " (NOT FINISHED)" },
                metres / 1000.0, down * 100.0, up * 100.0, funds - land.company.funds, hours as f64 / 24.0
            );
        }
    }
}
