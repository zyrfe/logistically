//! What the company earns, spends, owns and owes.
use super::{Ask, Key, List, Made, View, number, word};
use crate::{
    chart::{Chart, Kind, Of, Series},
    format::{count, quantity, share, sum},
    sheet::{Tone, Words},
    table::{Button, Cell, Column, Line, Look, Part, cell, toned},
    ui::{Act, Pick},
};
use logistically_core::Money;
use logistically_sim::{PeriodView, Reckoning, StatementLine, StatementView};

/// Letters given to what a line is called, and to each column of figures.
const LABEL: usize = 30;
const FIGURE: usize = 11;
/// Points a column of figures takes, with the room before it.
const COLUMN: f32 = FIGURE as f32 * 7.8 + 14.0;
/// Months a chart goes back at most.
const MONTHS: usize = 36;

/// A sum, coloured if it is a loss.
fn money(amount: Money) -> Cell {
    toned(sum(amount), if amount < Money::ZERO { Tone::Warn } else { Tone::Plain })
}

fn figures(heads: impl IntoIterator<Item = String>) -> Vec<Column> {
    let mut columns = vec![Column::rest("", LABEL)];
    columns.extend(heads.into_iter().map(|head| Column::figure(head, FIGURE)));
    columns
}

fn table(columns: Vec<Column>, lines: Vec<Line>) -> Part {
    Part::Table { columns, sorted: None, lines }
}

pub fn overview(view: &View) -> Vec<Part> {
    let sim = view.sim;
    let mut history = sim.history();
    history.drain(..history.len().saturating_sub(MONTHS));
    let credit = sim.credit();
    let sheet = sim.balance_sheet();
    let mut words = Words::new(format!("Cash {}", credit.cash))
        .then(format!("     Owes {}     Worth {}", credit.debt, sheet.worth), Tone::Plain)
        .then(format!("     The bank would lend {} more", credit.can_borrow), Tone::Quiet);
    if let Some(standing) = crate::inspect::standing_words(&credit.standing) {
        words = words.then(format!("\n{standing}"), Tone::Warn);
    }
    let mut parts = vec![Part::Text(words)];
    if history.iter().filter(|month| month.closed).count() == 0 {
        parts.push(Part::quiet("Charts of the company's months begin once the first has closed."));
        return parts;
    }
    let names: Vec<String> =
        history.iter().map(|m| if m.closed { m.name.clone() } else { format!("{} so far", m.name) }).collect();
    let series = |name, colour, of: &dyn Fn(&logistically_sim::MonthView) -> f64| Series {
        name,
        colour,
        values: history.iter().map(of).collect(),
    };
    let chart = |title, kind, of, series| Part::Chart(Chart { title, kind, of, names: names.clone(), series });
    parts.push(chart("Cash and worth", Kind::Lines, Of::Money, vec![
        series("Cash", 0, &|m| m.cash.as_dollars()),
        series("Worth without land", 1, &|m| m.worth.as_dollars()),
        series("Debt", 2, &|m| m.debt.as_dollars()),
    ]));
    parts.push(chart("Trading profit by month", Kind::Bars, Of::Money, vec![series("Profit", 0, &|m| m.profit.as_dollars())]));
    parts.push(chart("Earned and spent by month", Kind::Lines, Of::Money, vec![
        series("Earned", 0, &|m| m.earned.as_dollars()),
        series("Spent running it", 1, &|m| m.spent.as_dollars()),
    ]));
    parts.push(chart("Freight and mail delivered", Kind::Bars, Of::Tonnes, vec![series("Delivered", 2, &|m| m.tonnes)]));
    parts.push(chart("Passengers carried", Kind::Bars, Of::People, vec![series("Passengers", 0, &|m| m.passengers)]));
    parts.push(Part::quiet("Worth here is cash and what the line and its rolling stock cost, less debt. The balance sheet adds land."));
    parts
}

/// The buttons that choose how long a column covers, and the periods that fit.
fn periods(view: &View) -> (Part, Vec<PeriodView>) {
    let choices = [(Reckoning::Month, "Months"), (Reckoning::Quarter, "Quarters"), (Reckoning::Year, "Fiscal years")];
    let buttons = choices
        .map(|(by, label)| Button::new(label, Act::Report(Ask::Reckon(by))).chosen(by == view.desk.reckoning));
    let mut periods = view.sim.statements_by(view.desk.reckoning);
    // One column is kept for the whole time since the start.
    let fit = ((view.wide - LABEL as f32 * 7.8) / COLUMN) as usize;
    periods.drain(..periods.len().saturating_sub(fit.saturating_sub(1).max(1)));
    (Part::Buttons(buttons.to_vec()), periods)
}

/// Every line any of the statements has, in the order first met, with what each has of it.
fn section(columns: &[&StatementView], pick: fn(&StatementView) -> &Vec<StatementLine>) -> Vec<Line> {
    let mut labels: Vec<&str> = Vec::new();
    for line in columns.iter().flat_map(|statement| pick(statement)) {
        if !labels.contains(&line.label.as_str()) {
            labels.push(&line.label);
        }
    }
    let amount = |statement: &StatementView, label: &str| {
        pick(statement).iter().filter(|line| line.label == label).map(|line| line.amount).sum::<Money>()
    };
    labels
        .into_iter()
        .map(|label| {
            let mut cells = vec![cell(format!("  {label}"))];
            // Costs are plain figures: that they are paid out is what the heading says.
            cells.extend(columns.iter().map(|statement| cell(sum(amount(statement, label)))));
            Line::new(cells)
        })
        .collect()
}

fn total(name: &str, columns: &[&StatementView], of: impl Fn(&StatementView) -> Money) -> Line {
    let mut cells = vec![cell(name)];
    cells.extend(columns.iter().map(|statement| money(of(statement))));
    Line::new(cells).look(Look::Total)
}

fn group(name: &str, columns: usize) -> Line {
    let mut cells = vec![toned(name, Tone::Heading)];
    cells.resize(columns + 1, cell(""));
    Line::new(cells).look(Look::Group)
}

fn added(lines: &[StatementLine]) -> Money {
    lines.iter().map(|line| line.amount).sum()
}

fn heads(periods: &[PeriodView]) -> Vec<String> {
    let mut heads: Vec<String> = periods
        .iter()
        .map(|p| if p.closed { p.statement.period.clone() } else { format!("{} so far", p.statement.period) })
        .collect();
    heads.push("Since start".into());
    heads
}

pub fn income(view: &View) -> Vec<Part> {
    let (buttons, periods) = periods(view);
    let whole = view.sim.statement_since_start();
    let columns: Vec<&StatementView> = periods.iter().map(|p| &p.statement).chain([&whole]).collect();
    let n = columns.len();
    let mut lines = vec![group("Earned by its trade", n)];
    lines.extend(section(&columns, |s| &s.earnings));
    lines.push(total("All earnings", &columns, |s| added(&s.earnings)));
    lines.push(group("Spent running it", n));
    lines.extend(section(&columns, |s| &s.costs));
    let mut costs = total("All running costs", &columns, |s| added(&s.costs));
    // They are always below nothing, which is no cause for alarm.
    costs.cells.iter_mut().for_each(|cell| cell.tone = Tone::Plain);
    lines.push(costs);
    lines.push(total("Trading profit", &columns, |s| s.trading_profit));
    vec![
        buttons,
        table(figures(heads(&periods)), lines),
        Part::quiet("The fiscal year runs from 1 January. Building, land and borrowing are not income: see the cash flow."),
    ]
}

pub fn cash(view: &View) -> Vec<Part> {
    let (buttons, periods) = periods(view);
    let whole = view.sim.statement_since_start();
    let columns: Vec<&StatementView> = periods.iter().map(|p| &p.statement).chain([&whole]).collect();
    let mut lines = vec![total("Cash at the start", &columns, |s| s.opening_cash).look(Look::Plain)];
    lines.push(group("From its trade", columns.len()));
    lines.push(total("  Trading profit", &columns, |s| s.trading_profit).look(Look::Plain));
    lines.push(group("Building, land and finance", columns.len()));
    lines.extend(section(&columns, |s| &s.capital));
    lines.push(total("Change in cash", &columns, |s| s.net_change));
    lines.push(total("Cash at the end", &columns, |s| s.closing_cash));
    vec![buttons, table(figures(heads(&periods)), lines)]
}

pub fn balance(view: &View) -> Vec<Part> {
    let b = view.sim.balance_sheet();
    let line = |name: &str, amount: Money| Line::new(vec![cell(format!("  {name}")), money(amount)]);
    let sum = |name: &str, amount: Money| Line::new(vec![cell(name), money(amount)]).look(Look::Total);
    let lines = vec![
        group("What it owns", 1),
        line("Cash", b.cash),
        line("Track, stations and works, at cost", b.track_and_works),
        line("Locomotives and wagons, at cost", b.rolling_stock),
        line("Land it could sell, as assessed", b.land),
        line("Shares in businesses", b.businesses),
        sum("Assets", b.assets),
        group("What it owes", 1),
        line("Bank loans", b.loans),
        line("Bonds", b.bonds),
        sum("Debts", b.loans + b.bonds),
        sum("The company's worth", b.worth),
        group("Where its worth came from", 1),
        line("Paid in by its founders", b.paid_in),
        line("Aid from towns", b.aid),
        line("Trading profits kept", b.profits),
        line("Land sold and held, less land bought", b.from_land),
        line("Everything else", b.other),
        sum("The company's worth", b.worth),
    ];
    vec![
        Part::quiet(format!("As it stands on {}.", view.sim.calendar().date(view.sim.now()))),
        table(vec![Column::words("", 44), Column::figure("", 14)], lines),
        Part::quiet("Nothing is written down for age: track and rolling stock stand at what they cost."),
    ]
}

pub fn by_train(view: &View) -> Made {
    let sim = view.sim;
    let mut list = List::new(
        vec![
            Column::rest("Train", 16),
            Column::figure("Earned", FIGURE).tip("In the last twelve months"),
            Column::figure("Cost to run", FIGURE).tip("In the last twelve months"),
            Column::figure("Net, 12 mo", FIGURE).tip("In the last twelve months"),
            Column::figure("Net, ever", FIGURE).tip("Since it was bought"),
            Column::figure("Cost new", FIGURE).tip("What the locomotives and wagons in it now cost to buy"),
            Column::figure("Return", 7).tip("Its net in the last twelve months as a share of what it cost new"),
        ],
        (3, true),
    );
    for train in sim.trains() {
        let Some(account) = sim.train_account(train.id) else { continue };
        let earned: Money = account.earns.iter().map(|line| line.last_year).sum();
        let spent: Money = account.costs.iter().map(|line| line.last_year).sum();
        // The ledger buys vehicles, not trains: a train is worth what it is made up of now.
        let kinds = train.vehicles.iter().filter_map(|v| sim.rules.stock_kind(&v.kind));
        let cost: f64 = kinds.map(|kind| kind.price).sum();
        let back = (cost > 0.0).then(|| account.net_last_year.as_dollars() / cost);
        let of = |amount: Money| (number(amount.as_dollars()), money(amount));
        list.row(
            vec![
                (word(&train.name), cell(train.name.clone())),
                of(earned),
                of(spent),
                of(account.net_last_year),
                of(account.net_total),
                (number(cost), cell(crate::format::money(cost))),
                (back.map_or(Key::None, number), cell(back.map_or("-".into(), share))),
            ],
            Some(Act::GoTo(Pick::Train(train.id))),
            view.selection.pick == Some(Pick::Train(train.id)),
        );
    }
    if list.rows.is_empty() {
        return (vec![Part::quiet("No train belongs to the company yet. Order one from the company's card (C).")], None);
    }
    let (mut parts, sorted) = list.done(view);
    let line = sim.line_account();
    parts.push(Part::quiet(format!(
        "The line itself has cost {} to build. Upkeep of the track is not shared out among the trains.",
        line.built_for
    )));
    (parts, sorted)
}

pub fn by_route(view: &View) -> Made {
    let mut list = List::new(
        vec![
            Column::rest("From and to", 24),
            Column::words("Goods", 12),
            Column::figure("This month", 10),
            Column::figure("Last month", 10),
            Column::figure("Paid, last", 10).tip("What the railway was paid for it last month"),
            Column::figure("Paid, year", 11).tip("What the railway has been paid for it this fiscal year"),
            Column::figure("Paid, ever", 11),
        ],
        (5, true),
    );
    for flow in view.sim.traffic() {
        let route = format!("{} to {}", flow.from_name, flow.to_name);
        let paid = |amount: Money| (number(amount.as_dollars()), money(amount));
        let much = |q: f64| (number(q), cell(if q > 0.0 { quantity(q, flow.unit) } else { "-".into() }));
        list.row(
            vec![
                (word(&route), cell(route)),
                (word(&flow.name), cell(flow.name.clone())),
                much(flow.this_month.quantity),
                much(flow.last_month.quantity),
                paid(flow.last_month.paid),
                paid(flow.this_year.paid),
                paid(flow.ever.paid),
            ],
            Some(Act::GoTo(Pick::Site(flow.from))),
            view.selection.pick == Some(Pick::Site(flow.from)),
        );
    }
    if list.rows.is_empty() {
        return (
            vec![Part::quiet("Nothing has been delivered yet. A train with a route between two stations carries what one end sends and the other wants.")],
            None,
        );
    }
    let routes = count(list.rows.len() as f64);
    let (mut parts, sorted) = list.done(view);
    parts.insert(0, Part::quiet(format!("What has been carried, on {routes} routes. Press a line to go to where it comes from.")));
    (parts, sorted)
}
