//! Lists of what the company runs, serves and builds.
use super::{Ask, Key, List, Made, View, note, number, word};
use crate::{
    format::{change, count, day, load, quantity, share, worth_telling},
    projects,
    sheet::{Tone, Words},
    shell::Filling,
    table::{Button, Cell, Column, Line, Part, cell, toned},
    ui::{Act, Pick},
};
use logistically_core::Money;
use logistically_land::ProjectState;
use logistically_rail::TrainStatus;
use logistically_sim::{AidState, Limit, SiteId, SiteRole, WaterUser};

fn text(words: impl Into<String>) -> (Key, Cell) {
    let words = words.into();
    (word(&words), cell(words))
}

fn figure(value: f64, words: impl Into<String>) -> (Key, Cell) {
    (number(value), cell(words))
}

fn nothing() -> (Key, Cell) {
    (Key::None, toned("-", Tone::Quiet))
}

/// What holds a works back, in a word or two: amber where the railway can mend it.
pub fn held_by(limit: Limit) -> (&'static str, Tone) {
    match limit {
        Limit::Plant => ("nothing", Tone::Good),
        Limit::Hands => ("hands", Tone::Plain),
        Limit::Inputs => ("supplies", Tone::Warn),
        Limit::Transport => ("transport", Tone::Warn),
        Limit::Customers => ("customers", Tone::Plain),
        Limit::Deposit => ("its deposit", Tone::Plain),
        Limit::Water => ("water", Tone::Warn),
    }
}

pub fn trains(view: &View) -> Made {
    let sim = view.sim;
    let trains = sim.trains();
    if trains.is_empty() {
        return (vec![Part::quiet("No trains yet. Order an engine, its tender and wagons from the company's card (C).")], None);
    }
    let mut list = List::new(
        vec![
            Column::words("Train", 12),
            Column::rest("Doing", 24),
            Column::rest("Carrying", 24),
            Column::figure("On time", 8).tip("Of its last booked turns, those that left on time. Only a train with a timetable has any"),
            Column::figure("Net, 12 mo", 12).tip("Earned less spent in the last twelve months"),
            Column::figure("Can load", 9).tip("What its locomotives can take besides the wagons over the hardest part of its route"),
        ],
        (0, false),
    );
    let terminals = sim.terminals();
    for train in trains {
        let pick = Pick::Train(train.id);
        let here = terminals.iter().find(|t| t.trains_here.contains(&train.id)).map(|t| t.name.as_str());
        let bound = train.next_stop.and_then(|i| train.stops.get(i)).map(|stop| stop.name.as_str());
        let state = sim.line.railway.train_status(train.id);
        let doing = match (here, bound) {
            (Some(here), _) => format!("{} at {here}", train.status),
            (None, Some(bound)) => format!("{}, for {bound}", train.status),
            (None, None) if train.stops.is_empty() => format!("{}, no route set", train.status),
            _ => train.status.clone(),
        };
        let wrong = matches!(state, Some(TrainStatus::Stalled | TrainStatus::NoRoute)) || train.stops.is_empty();
        let mut loads: Vec<(String, &str, f64)> = Vec::new();
        for load in train.vehicles.iter().flat_map(|v| &v.load) {
            match loads.iter_mut().find(|(name, ..)| *name == load.name) {
                Some((.., n)) => *n += load.quantity,
                None => loads.push((load.name.clone(), load.unit, load.quantity)),
            }
        }
        let carrying: Vec<String> =
            loads.iter().filter(|(_, unit, n)| worth_telling(*n, unit)).map(|(name, unit, n)| load(*n, unit, name)).collect();
        let kept = sim.service_view(train.id).and_then(|s| s.punctuality).filter(|p| p.booked > 0);
        let can_load = train.rating.as_ref().and_then(|r| r.legs.iter().map(|leg| leg.payload).reduce(f64::min));
        let net = sim.train_account(train.id).map(|a| a.net_last_year);
        list.row(
            vec![
                text(train.name.clone()),
                (word(&doing), toned(doing, if wrong { Tone::Warn } else { Tone::Plain })),
                if carrying.is_empty() { (Key::None, toned("empty", Tone::Quiet)) } else { text(carrying.join(", ")) },
                kept.map_or_else(nothing, |p| {
                    let part = p.on_time as f64 / p.booked as f64;
                    (number(part), toned(share(part), if part < 0.75 { Tone::Warn } else { Tone::Plain }))
                }),
                net.map_or_else(nothing, |net| {
                    (number(net.as_dollars()), toned(net.to_string(), if net < Money::ZERO { Tone::Warn } else { Tone::Plain }))
                }),
                can_load.map_or_else(nothing, |tonnes| {
                    let tone = if tonnes < 1.0 { Tone::Warn } else { Tone::Plain };
                    (number(tonnes), toned(quantity(tonnes.max(0.0), " t"), tone))
                }),
            ],
            Some(Act::GoTo(pick)),
            view.selection.pick == Some(pick),
        );
    }
    let (mut parts, sorted) = list.done(view);
    parts.insert(0, note("Press a line to go to a train, and a heading to sort by it."));
    (parts, sorted)
}

pub fn stations(view: &View) -> Made {
    let sim = view.sim;
    let terminals = sim.terminals();
    if terminals.is_empty() {
        return (vec![Part::quiet("No stations yet. Take up the Terminal tool (B) and click open track near a town or a works.")], None);
    }
    let mut list = List::new(
        vec![
            Column::words("Station", 16),
            Column::rest("Waiting there", 24).tip("What its stores hold now"),
            Column::rest("Serves", 20),
            Column::figure("Has waited", 10).tip("The longest any goods stood lately before a train took them, on average"),
            Column::figure("Calls a week", 12),
            Column::figure("Paid, last", 10).tip("What the railway was paid last month for goods sent from here and brought here"),
        ],
        (5, true),
    );
    let flows = sim.traffic();
    for terminal in terminals {
        let pick = Pick::Site(terminal.site);
        let waiting: Vec<String> = terminal
            .stores
            .iter()
            .filter(|s| s.held.quantity >= 0.5)
            .map(|s| load(s.held.quantity, s.held.unit, &s.held.name))
            .collect();
        // Any store nearly full is worth a look before it stops a works.
        let full = terminal.stores.iter().any(|s| s.held.capacity.is_some_and(|most| most > 0.0 && s.held.quantity > 0.9 * most));
        let services: Vec<_> = terminal.serves.iter().filter_map(|site| view.served.place(sim, *site)).collect();
        let waited = services.iter().flat_map(|s| &s.goods).filter_map(|g| g.waited_days).reduce(f64::max);
        let calls = services.iter().map(|s| s.calls_a_week).reduce(f64::max);
        let ours = |site: SiteId| site == terminal.site || terminal.serves.contains(&site);
        let paid: Money = flows.iter().filter(|f| ours(f.from) || ours(f.to)).map(|f| f.last_month.paid).sum();
        let serves: Vec<String> = terminal.serves.iter().filter_map(|s| sim.site_view(*s)).map(|s| s.name).collect();
        list.row(
            vec![
                text(terminal.name.clone()),
                match waiting.is_empty() {
                    true => (Key::None, toned("nothing", Tone::Quiet)),
                    false => {
                        let held = terminal.stores.iter().map(|s| s.held.quantity).sum();
                        (number(held), toned(waiting.join(", "), if full { Tone::Warn } else { Tone::Plain }))
                    }
                },
                if serves.is_empty() { (Key::None, toned("nothing in reach", Tone::Warn)) } else { text(serves.join(", ")) },
                waited.map_or_else(nothing, |days| figure(days, format!("{days:.1} days"))),
                calls.map_or_else(nothing, |calls| figure(calls, format!("{calls:.0}"))),
                figure(paid.as_dollars(), crate::format::sum(paid)),
            ],
            Some(Act::GoTo(pick)),
            view.selection.pick == Some(pick),
        );
    }
    let (mut parts, sorted) = list.done(view);
    parts.insert(0, note("Press a line to go to a station, and a heading to sort by it."));
    parts.push(note("Goods in amber have nearly filled their store: what is brought to a full store is turned away."));
    (parts, sorted)
}

/// How many there are, and the buttons that leave out what the railway does not serve.
fn served(view: &View, words: String) -> Part {
    Part::Bar(Words::toned(words, Tone::Quiet), vec![vec![
        Button::new("All", Act::Report(Ask::Served(false))).chosen(!view.desk.served),
        Button::new("On the line", Act::Report(Ask::Served(true))).chosen(view.desk.served),
    ]])
}

fn away(view: &View, at: bevy::math::DVec2) -> (Key, Cell) {
    let metres = at.distance(view.sim.land.home);
    figure(metres, crate::format::distance(metres))
}

pub fn industry(view: &View) -> Made {
    let sim = view.sim;
    let mut list = List::new(
        vec![
            Column::words("Business", 25),
            Column::words("Kind", 14),
            Column::words("Held back by", 12).tip("What cost it most last month. Amber is what trains can mend"),
            Column::rest("How it stands", 22),
            Column::words("Terms", 12),
            Column::figure("Ran at", 7).tip("Share of its plant's full output, last month"),
            Column::figure("Carried", 8).tip("Share of what it needs moved that the railway moves"),
            Column::figure("Away", 8).tip("From where the company began"),
        ],
        (7, false),
    );
    let works: Vec<_> = sim.sites().into_iter().filter(|s| s.role == SiteRole::Works).collect();
    let reached = works.iter().filter(|site| site.served_by.is_some()).count();
    let known = if works.len() == 1 { "1 business".to_string() } else { format!("{} businesses", works.len()) };
    let head = served(view, format!("{known}, {reached} on the line. Press a line to go to one."));
    for site in works {
        if view.desk.served && site.served_by.is_none() {
            continue;
        }
        let pick = Pick::Site(site.id);
        let record = sim.works_record(site.id);
        // The month now running says little in its first days.
        let month = record.iter().rev().find(|m| m.days >= 20.0).or(record.last());
        let held = match (month, site.why.first()) {
            (_, Some(why)) => why.clone(),
            (Some(month), None) => match month.lost.first() {
                Some(lost) if lost.share >= 0.05 => format!("{} {} of the time", lost.what, share(lost.share)),
                _ => String::new(),
            },
            (None, None) => String::new(),
        };
        let held = if held.is_empty() { site.state.clone() } else { format!("{}: {held}", site.state) };
        let carried = sim.share_carried(site.id);
        let open = sim.proposals().iter().any(|p| p.business == Some(site.id));
        let terms = match () {
            () if site.owned_by_player => ("our own", Tone::Good),
            () if open => ("it proposes", Tone::Warn),
            () if site.needs.iter().any(|n| n.contract.is_some()) => ("contract", Tone::Plain),
            () if site.needs.iter().any(|n| n.offer.is_some()) => ("rate offered", Tone::Plain),
            () => ("none", Tone::Quiet),
        };
        list.row(
            vec![
                text(site.name.clone()),
                text(site.what.clone()),
                month.map_or_else(nothing, |m| {
                    let (what, tone) = held_by(m.limit);
                    (word(what), toned(what, tone))
                }),
                text(held),
                (word(terms.0), toned(terms.0, terms.1)),
                month.map_or_else(nothing, |m| figure(m.ran, share(m.ran))),
                carried.map_or_else(nothing, |part| figure(part, share(part.min(1.0)))),
                away(view, site.at),
            ],
            Some(Act::GoTo(pick)),
            view.selection.pick == Some(pick),
        );
    }
    if list.rows.is_empty() {
        let words = "No business is within reach of a station yet. Build a terminal (B) near one.";
        return (vec![head, Part::quiet(words)], None);
    }
    let (mut parts, sorted) = list.done(view);
    parts.insert(0, head);
    (parts, sorted)
}

pub fn towns(view: &View) -> Made {
    let sim = view.sim;
    let mut list = List::new(
        vec![
            Column::words("Town", 16),
            Column::rest("What it lacks", 24),
            Column::words("Water", 14).tip("How it stands for water. Its Water page is under Stations (H)"),
            Column::figure("People", 8),
            Column::figure("Month", 7).tip("People more than at the last month's end"),
            Column::figure("Year", 8).tip("People more than a year ago, or than when the count began"),
            Column::figure("No work", 8).tip("Share of its hands without work"),
            Column::figure("Away", 8).tip("From where the company began"),
        ],
        (7, false),
    );
    let aid = sim.aid_offers();
    let water = sim.water();
    let towns = sim.towns();
    let people: f64 = towns.iter().map(|town| town.population).sum();
    let reached = towns.iter().filter(|town| town.station.is_some()).count();
    let known = projects::plural(towns.len(), "town");
    let head = served(view, format!("{known}, {} people in all, {reached} with a station. Press a line to go to one.", count(people)));
    for town in towns {
        if view.desk.served && town.station.is_none() {
            continue;
        }
        let pick = Pick::Site(sim.market(town.id));
        let growth = sim.town_growth(town.id);
        let mut lacks: Vec<String> = Vec::new();
        if town.station.is_none() {
            let aided = aid.iter().any(|offer| offer.town == town.id && offer.state == AidState::Open);
            lacks.push(if aided { "a station, and offers aid for one" } else { "a station" }.into());
        }
        if town.wanted >= 1.0 {
            lacks.push(format!("room or work for {} who would come", count(town.wanted)));
        }
        if town.unemployment > 0.1 {
            lacks.push("work".into());
        }
        let drawn = water.towns.iter().find(|one| one.user == WaterUser::Town(town.id));
        if let Some(most) = drawn.and_then(|one| one.supports).filter(|most| town.population > 0.95 * most) {
            lacks.push(format!("water for more than {} people", count(most)));
        }
        let grown = |by: f64| {
            let tone = if by.round() < 0.0 { Tone::Warn } else { Tone::Plain };
            (number(by), toned(change(by), tone))
        };
        list.row(
            vec![
                text(town.name.clone()),
                if lacks.is_empty() { (Key::None, toned("nothing", Tone::Quiet)) } else { text(lacks.join("; ")) },
                drawn.map_or_else(nothing, |one| {
                    let stands = super::water::standing(sim, &water, one);
                    (word(&stands.words()), toned(stands.words(), stands.tone()))
                }),
                figure(town.population, count(town.population)),
                growth.map_or_else(nothing, |g| grown(g.since_last_month)),
                growth.map_or_else(nothing, |g| grown(g.over_year)),
                figure(town.unemployment, share(town.unemployment)),
                away(view, town.at),
            ],
            Some(Act::GoTo(pick)),
            view.selection.pick == Some(pick),
        );
    }
    if list.rows.is_empty() {
        return (vec![head, Part::quiet("No town has a station yet. Build a terminal (B) on track near one.")], None);
    }
    let (mut parts, sorted) = list.done(view);
    parts.insert(0, head);
    (parts, sorted)
}

pub fn building(view: &View) -> Vec<Part> {
    let (sim, land) = (view.sim, &view.sim.land);
    let calendar = sim.calendar();
    let (planned, going, open) = land.lengths_ordered();
    let far = crate::format::distance;
    let company = &land.company;
    let spoil = company.spoil / land.rules.spoil_limit.max(1.0);
    let mut parts = vec![
        Part::Figures(vec![
            ("Track open".into(), Words::new(far(open))),
            ("Building".into(), Words::new(far(going))),
            ("On order".into(), Words::new(far(planned))),
            ("Spoil on hand".into(), Words::toned(format!("{} m³", count(company.spoil)), if spoil > 0.8 { Tone::Warn } else { Tone::Plain })),
        ]),
        Part::Small(
            Words::toned(
                format!("Earth: {} m³ cut, {} m³ filled, {} m³ brought in. ", count(company.cut), count(company.fill), count(company.borrowed)),
                Tone::Quiet,
            )
            .then(
                format!("Digging stops when the spoil on hand comes to {} m³.", count(land.rules.spoil_limit)),
                if spoil > 0.8 { Tone::Warn } else { Tone::Quiet },
            ),
        ),
        Part::Head("Projects".into()),
    ];
    let mut projects: Vec<_> = land.projects.iter().filter(|p| !p.pieces().is_empty()).collect();
    projects.sort_by_key(|p| projects::state_order(p.state()));
    let all = projects.len();
    let lines: Vec<Line> = projects
        .iter()
        .take(view.desk.lines)
        .map(|project| {
            let estimate = project.estimated();
            let spent = land.project_tally(project.id()).map(|t| t.costs.total()).unwrap_or(Money::ZERO);
            let cost = estimate.map(|e| e.cost());
            let over = cost.is_some_and(|cost| spent > cost);
            let due = match project.state() {
                ProjectState::Finished => project.finished(),
                _ => estimate.and_then(|e| e.finishes),
            };
            Line::new(vec![
                cell(project.name()),
                cell(projects::progress_words(sim, project)),
                cell(cost.map_or("-".into(), |c| c.to_string())),
                toned(crate::format::sum(spent), if over { Tone::Warn } else { Tone::Plain }),
                cell(due.map_or("-".into(), |at| day(&calendar, at))),
            ])
            .act(Act::GoTo(Pick::Project(project.id())))
            .picked(view.selection.pick == Some(Pick::Project(project.id())))
        })
        .collect();
    let shown = lines.len();
    if lines.is_empty() {
        parts.push(Part::quiet("Nothing is planned. Take up the Track tool (T) and click where a line should start."));
    } else {
        parts.push(Part::Table {
            columns: vec![
                Column::words("Project", 20),
                Column::rest("Where it stands", 26),
                Column::figure("Expected", 10).tip("What it was expected to cost when work began"),
                Column::figure("Spent", 10),
                Column::figure("Done", 11).tip("When it was finished, or was expected to be"),
            ],
            sorted: None,
            lines,
        });
        parts.extend(super::more(shown, all));
    }
    parts.push(Part::Head("Gangs".into()));
    match &land.rules.labour {
        Some(labour) if !land.gangs().is_empty() => {
            let lines = land
                .gangs()
                .iter()
                .map(|gang| {
                    let tone = if gang.status().working() { Tone::Plain } else { Tone::Quiet };
                    Line::new(vec![
                        cell(gang.name()),
                        cell(projects::gang_words(labour, gang)),
                        toned(projects::gang_doing(sim, gang), tone),
                    ])
                })
                .collect();
            let columns = vec![Column::words("Gang", 14), Column::words("Men and tools", 34), Column::rest("Doing", 20)];
            parts.push(Part::Table { columns, sorted: None, lines });
        }
        _ => parts.push(Part::quiet("The company has no gangs in its pay.")),
    }
    parts.push(Part::Buttons(vec![
        Button::new("Hire, equip and disband gangs", Act::Project(projects::Ask::All)),
        Button::new("Plan a new line", Act::Project(projects::Ask::New)).lead(),
    ]));
    parts
}

pub fn contracts(view: &View) -> Vec<Part> {
    let sim = view.sim;
    let calendar = sim.calendar();
    let aid = sim.aid_offers();
    let mut parts = vec![Part::Head("Waiting for an answer".into())];
    // Offers of aid are listed by themselves.
    let asks: Vec<_> = sim.asks().into_iter().filter(|a| !aid.iter().any(|offer| offer.proposal == a.id)).collect();
    if asks.is_empty() {
        parts.push(Part::quiet("Nobody has put terms to the company. Businesses near a station offer rates on their own cards (I lists them)."));
    }
    for ask in asks {
        let until = ask.expires.map_or(String::new(), |at| format!(", open until {}", day(&calendar, at)));
        let mut words = Words::toned(ask.from.clone(), Tone::Heading)
            .then(format!("\n{}", ask.terms), Tone::Plain)
            .then(format!("\nPut on {}{until}", day(&calendar, ask.made)), Tone::Quiet);
        if !ask.reasons.is_empty() {
            words = words.then(format!(". {}", ask.reasons.join("; ")), Tone::Quiet);
        }
        let mut buttons = vec![Button::new(format!("Sign with {}", ask.from), Act::Accept(ask.id))];
        buttons.extend(ask.site.map(|site| Button::new("See it", Act::GoTo(Pick::Site(site)))));
        parts.push(Part::Row(words, buttons));
        parts.push(Part::Gap);
    }
    parts.push(Part::Head("Aid from towns".into()));
    let mut offers: Vec<_> = aid.iter().filter(|o| matches!(o.state, AidState::Open | AidState::Promised)).collect();
    offers.sort_by_key(|offer| (offer.state == AidState::Open, offer.by));
    if offers.is_empty() {
        parts.push(Part::quiet("No town is offering anything for the railway to reach it."));
    } else {
        let lines = offers
            .iter()
            .take(view.desk.lines)
            .map(|offer| {
                let (state, tone) = match offer.state {
                    AidState::Promised => ("accepted", Tone::Good),
                    _ => ("on offer", Tone::Plain),
                };
                Line::new(vec![
                    cell(offer.town_name.clone()),
                    cell(crate::inspect::aid_terms(offer)),
                    toned(state, tone),
                    cell(day(&calendar, offer.by)),
                    cell(crate::format::distance(offer.distance_km * 1000.0)),
                ])
                .act(Act::GoTo(Pick::Site(offer.site)))
                .picked(view.selection.pick == Some(Pick::Site(offer.site)))
            })
            .collect();
        let columns = vec![
            Column::words("Town", 16),
            Column::rest("What it gives", 28),
            Column::words("State", 9),
            Column::figure("Line there by", 13),
            Column::figure("Away", 8),
        ];
        parts.push(Part::Table { columns, sorted: None, lines });
        parts.push(note("Press a town to go to it; its card has the button that accepts."));
    }
    parts.push(Part::Head("Contracts".into()));
    let signed = sim.contracts();
    if signed.is_empty() {
        parts.push(Part::quiet("None signed yet."));
    } else {
        let lines = signed
            .iter()
            .rev()
            .take(view.desk.lines)
            .map(|deal| {
                let line = Line::new(vec![
                    cell(deal.with.clone()),
                    cell(deal.terms.clone()),
                    toned(deal.state, if deal.ends.is_some() { Tone::Good } else { Tone::Quiet }),
                    cell(day(&calendar, deal.signed)),
                    cell(deal.ends.map_or("-".into(), |at| day(&calendar, at))),
                ]);
                match deal.site {
                    Some(site) => line.act(Act::GoTo(Pick::Site(site))),
                    None => line,
                }
            })
            .collect();
        let columns = vec![
            Column::words("With", 18),
            Column::rest("Terms", 26),
            Column::words("State", 12),
            Column::figure("Signed", 11),
            Column::figure("Ends", 11),
        ];
        parts.push(Part::Table { columns, sorted: None, lines });
    }
    parts.push(Part::Head("The mail".into()));
    let mail = sim.mail_view().map_or_else(|| Words::toned("The railway carries no mail yet.", Tone::Quiet), |mail| Words::new(mail.words));
    parts.push(Part::Row(mail, vec![
        Button::new("Offer to carry the mail", Act::MailContract)
            .only_if(sim.mail_view().is_none(), "The railway carries the mail under contract already"),
    ]));
    parts
}

/// What is being built, for the corner of the screen: nothing when nothing is.
pub fn at_work(sim: &crate::sim::Sim) -> Vec<Part> {
    let act = Act::Open(Filling::Report(super::Report::Building));
    let mut lines: Vec<Line> = super::line::shut_now(sim);
    lines.extend(projects::order_lines(sim).into_iter().map(|line| Line::new(vec![cell(line)]).act(act)));
    if let Some(words) = sim.line.summary() {
        let line = Line::new(vec![cell(words)]);
        lines.push(match sim.line.works_train {
            Some(train) => line.act(Act::GoTo(Pick::Train(train))),
            None => line,
        });
    }
    let (spoil, most) = (sim.land.company.spoil, sim.land.rules.spoil_limit);
    if spoil > 0.8 * most {
        let words = format!("Spoil on hand {} m³: digging stops at {}. Tip some (G)", count(spoil), count(most));
        lines.push(Line::new(vec![toned(words, Tone::Warn)]).act(Act::Take(crate::tool::Mode::Tip)));
    }
    if lines.is_empty() {
        return Vec::new();
    }
    vec![Part::Table { columns: vec![Column::rest("", 20)], sorted: None, lines }]
}

