//! What reports and cards are made of: a column of parts, each a heading, some words, a
//! row of buttons, a table or a chart. A panel says afresh what it should hold whenever it
//! looks at the simulation, and [`fill`] changes only what is different, in place, so that
//! nothing goes away under the pointer and nothing jumps.
//!
//! Tables have columns of a set width, in letters, as every letter of the typeface is as
//! wide as the next; one column may take what room is left, and its words then run on to
//! more lines rather than be cut. A heading that can be pressed sorts by its column, and a
//! line that can be pressed goes to what it is about.
use crate::{
    chart::{self, Chart},
    palette,
    sheet::{Tone, Words},
    theme,
    ui::{Act, Knob, Off, Press, Rest, Tip, plain},
};
use bevy::{picking::hover::Hovered, prelude::*};

/// Between parts, and between columns of a table.
const GAP: f32 = 8.0;
const BETWEEN: f32 = 14.0;
/// Between columns of parts side by side, and the least such a column may be wide.
const APART: f32 = 26.0;
const SIDE: f32 = 340.0;
/// Room for the keys before what they do.
const CAPS: f32 = 106.0;

/// A button in a panel.
#[derive(Clone, PartialEq, Debug)]
pub struct Button {
    pub label: String,
    pub act: Act,
    pub chosen: bool,
    /// Whether it is the one thing its panel is there to do, and drawn in brass.
    pub lead: bool,
    /// Why it can do nothing just now, if it cannot.
    pub off: Option<String>,
    pub tip: Option<String>,
}

impl Button {
    pub fn new(label: impl Into<String>, act: Act) -> Button {
        Button { label: label.into(), act, chosen: false, lead: false, off: None, tip: None }
    }

    /// The one a panel leads with. A panel has one at most.
    pub fn lead(self) -> Button {
        Button { lead: true, ..self }
    }

    pub fn chosen(self, chosen: bool) -> Button {
        Button { chosen, ..self }
    }

    /// Greyed, with the reason, unless `can`.
    pub fn only_if(self, can: bool, why: impl Into<String>) -> Button {
        Button { off: (!can).then(|| why.into()), ..self }
    }

    pub fn tip(self, tip: impl Into<String>) -> Button {
        Button { tip: Some(tip.into()), ..self }
    }
}

/// How wide a column is.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Wide {
    /// So many letters.
    Letters(usize),
    /// Whatever is left, and at least so many letters.
    Rest(usize),
}

#[derive(Clone, PartialEq, Debug)]
pub struct Column {
    pub head: String,
    pub wide: Wide,
    /// Figures are set to the right, so that they line up.
    pub right: bool,
    pub tip: &'static str,
}

impl Column {
    pub fn words(head: impl Into<String>, letters: usize) -> Column {
        Column { head: head.into(), wide: Wide::Letters(letters), right: false, tip: "" }
    }

    pub fn rest(head: impl Into<String>, least: usize) -> Column {
        Column { head: head.into(), wide: Wide::Rest(least), right: false, tip: "" }
    }

    pub fn figure(head: impl Into<String>, letters: usize) -> Column {
        Column { head: head.into(), wide: Wide::Letters(letters), right: true, tip: "" }
    }

    pub fn tip(self, tip: &'static str) -> Column {
        Column { tip, ..self }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Cell {
    pub text: String,
    pub tone: Tone,
}

pub fn cell(text: impl Into<String>) -> Cell {
    Cell { text: text.into(), tone: Tone::Plain }
}

pub fn toned(text: impl Into<String>, tone: Tone) -> Cell {
    Cell { text: text.into(), tone }
}

/// How a line of a table looks.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Look {
    #[default]
    Plain,
    /// A sum, with a rule over it.
    Total,
    /// Names the lines below it.
    Group,
    /// What the whole of a statement comes to: ruled off above and below.
    Last,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Line {
    pub cells: Vec<Cell>,
    pub act: Option<Act>,
    pub look: Look,
    /// Whether it is what is selected now.
    pub picked: bool,
}

impl Line {
    pub fn new(cells: Vec<Cell>) -> Line {
        Line { cells, act: None, look: Look::Plain, picked: false }
    }

    pub fn act(self, act: Act) -> Line {
        Line { act: Some(act), ..self }
    }

    pub fn look(self, look: Look) -> Line {
        Line { look, ..self }
    }

    pub fn picked(self, picked: bool) -> Line {
        Line { picked, ..self }
    }
}

/// Which column a table is sorted by, whether downward, and what pressing a heading asks.
#[derive(Clone, Copy, Debug)]
pub struct Sorted {
    pub by: usize,
    pub down: bool,
    pub ask: fn(usize) -> Act,
}

/// What it asks is the same for every table there is; only the order can differ.
impl PartialEq for Sorted {
    fn eq(&self, other: &Sorted) -> bool {
        (self.by, self.down) == (other.by, other.down)
    }
}

#[derive(Clone, PartialEq, Debug)]
pub enum Part {
    /// The name of the panel, with buttons at the end of its line and a rule under it.
    /// Buttons of which one is chosen are its pages, and lie side by side in a bed; one
    /// after them stands apart.
    Title(String, Vec<Button>),
    /// The name of a matter within a panel, in small capitals with a rule after it.
    Head(String),
    Text(Words),
    /// The same in the size of a table's letters, for a narrow panel.
    Small(Words),
    /// Words in a box edged in amber: something wrong that must not be read past.
    Warning(Words),
    /// What a thing is called on the left and what it comes to on the right, line by line,
    /// as in a ledger.
    Facts(Vec<(String, Words)>),
    /// Words with the buttons that act on them at the end of the line.
    Row(Words, Vec<Button>),
    Buttons(Vec<Button>),
    /// Buttons that are settings of one thing, side by side in a bed.
    Choices(Vec<Button>),
    /// Words at the start of a line and at its end beds of buttons, each the settings of
    /// one thing.
    Bar(Words, Vec<Vec<Button>>),
    /// Figures that sum a matter up, side by side: what each is called over what it is.
    Figures(Vec<(String, Words)>),
    /// What keys do: the keys of each line as they are named, in capitals or one by one,
    /// and what they are for.
    Keys(Vec<(String, String)>),
    /// Columns of parts side by side, or one under another where there is no room.
    Beside(Vec<Vec<Part>>),
    /// Room between one matter and the next.
    Gap,
    Table { columns: Vec<Column>, sorted: Option<Sorted>, lines: Vec<Line> },
    Chart(Chart),
}

impl Part {
    pub fn quiet(words: impl Into<String>) -> Part {
        Part::Text(Words::toned(words, Tone::Quiet))
    }
}

struct DrawnLine {
    entity: Entity,
    texts: Vec<Entity>,
}

struct Drawn {
    part: Part,
    entity: Entity,
    lines: Vec<DrawnLine>,
    /// The columns of parts within it, if it is made of them.
    within: Vec<(Entity, Stack)>,
}

/// Put this on a column `Node`, and give it what it should hold with [`fill`].
#[derive(Component, Default)]
pub struct Stack(Vec<Drawn>);

pub fn column() -> Node {
    Node { flex_direction: FlexDirection::Column, row_gap: px(GAP), width: percent(100), flex_shrink: 0.0, ..default() }
}

/// Makes a stack hold exactly these parts, leaving alone what it already does.
pub fn fill(commands: &mut Commands, stack: Entity, held: &mut Stack, wanted: Vec<Part>) {
    let kept = held.0.iter().zip(&wanted).take_while(|(drawn, part)| alike(&drawn.part, part)).count();
    for drawn in held.0.drain(kept..) {
        commands.entity(drawn.entity).despawn();
    }
    for (i, part) in wanted.into_iter().enumerate() {
        match held.0.get_mut(i) {
            Some(drawn) => {
                if drawn.part != part {
                    amend(commands, drawn, part);
                }
            }
            None => held.0.push(draw(commands, stack, part)),
        }
    }
}

/// Whether one part can be made into the other by changing what is written in it.
fn alike(a: &Part, b: &Part) -> bool {
    match (a, b) {
        (Part::Table { columns: a, sorted: s, .. }, Part::Table { columns: b, sorted: t, .. }) => {
            a == b && s == t
        }
        (Part::Beside(a), Part::Beside(b)) => a.len() == b.len(),
        _ => std::mem::discriminant(a) == std::mem::discriminant(b),
    }
}

fn draw(commands: &mut Commands, stack: Entity, part: Part) -> Drawn {
    let entity = commands.spawn(ChildOf(stack)).id();
    let mut lines = Vec::new();
    let mut within = Vec::new();
    match &part {
        Part::Title(text, buttons) => title(commands, entity, text, buttons),
        Part::Head(text) => head(commands, entity, text),
        Part::Text(words) => write(commands, entity, words, palette::BODY),
        Part::Small(words) => write(commands, entity, words, palette::SMALL),
        Part::Warning(words) => {
            commands.entity(entity).insert((
                Node {
                    width: percent(100),
                    padding: UiRect::axes(px(10), px(6)),
                    border: UiRect::all(px(theme::EDGE)).with_left(px(3)),
                    border_radius: BorderRadius::all(px(theme::CORNER)),
                    flex_shrink: 0.0,
                    ..default()
                },
                BackgroundColor(palette::WELL),
                BorderColor::all(palette::WARN),
            ));
            write(commands, entity, words, palette::SMALL);
        }
        Part::Facts(facts) => self::facts(commands, entity, facts),
        // Drawn below, where what it is made of is kept.
        Part::Row(..) | Part::Bar(..) => {}
        Part::Figures(figures) => self::figures(commands, entity, figures),
        Part::Keys(keys) => self::keys(commands, entity, keys),
        Part::Beside(sides) => {
            commands.entity(entity).insert(Node {
                width: percent(100),
                column_gap: px(APART),
                row_gap: px(GAP),
                flex_wrap: FlexWrap::Wrap,
                flex_shrink: 0.0,
                ..default()
            });
            for parts in sides {
                let node = Node { flex_grow: 1.0, flex_basis: px(0), min_width: px(SIDE), ..column() };
                let side = commands.spawn((node, ChildOf(entity))).id();
                let mut held = Stack::default();
                fill(commands, side, &mut held, parts.clone());
                within.push((side, held));
            }
        }
        Part::Gap => {
            commands.entity(entity).insert(Node { height: px(2), ..default() });
        }
        Part::Buttons(buttons) => {
            commands.entity(entity).insert(Node {
                column_gap: px(6),
                row_gap: px(6),
                flex_wrap: FlexWrap::Wrap,
                ..default()
            });
            for button in buttons {
                spawn_button(commands, entity, button);
            }
        }
        Part::Choices(buttons) => {
            commands.entity(entity).insert(Node { align_items: AlignItems::FlexStart, ..default() });
            let bed = commands.spawn((theme::bed(), ChildOf(entity))).id();
            for button in buttons {
                spawn_button(commands, bed, button);
            }
        }
        Part::Table { columns, sorted, lines: rows } => {
            commands.entity(entity).insert(Node {
                flex_direction: FlexDirection::Column,
                width: percent(100),
                flex_shrink: 0.0,
                ..default()
            });
            if columns.iter().any(|c| !c.head.is_empty()) {
                headings(commands, entity, columns, *sorted);
            }
            for (i, row) in rows.iter().enumerate() {
                lines.push(draw_line(commands, entity, columns, i, row));
            }
        }
        Part::Chart(chart) => chart::spawn(commands, entity, chart),
    }
    if let Part::Row(words, buttons) = &part {
        lines.push(row(commands, entity, words, buttons));
    }
    if let Part::Bar(words, beds) = &part {
        lines.push(bar(commands, entity, words, beds));
    }
    Drawn { part, entity, lines, within }
}

fn amend(commands: &mut Commands, drawn: &mut Drawn, part: Part) {
    match (&drawn.part, &part) {
        (_, Part::Title(text, buttons)) => title(commands, drawn.entity, text, buttons),
        (_, Part::Head(text)) => head(commands, drawn.entity, text),
        (_, Part::Text(words)) => write(commands, drawn.entity, words, palette::BODY),
        (_, Part::Small(words) | Part::Warning(words)) => write(commands, drawn.entity, words, palette::SMALL),
        (_, Part::Facts(facts)) => self::facts(commands, drawn.entity, facts),
        (Part::Row(was, old), Part::Row(words, buttons)) => {
            // The buttons stay while only the words change: a press is lost if its button
            // goes away between the mouse going down and coming up.
            if old == buttons {
                if was != words
                    && let Some(text) = drawn.lines.first().and_then(|line| line.texts.first())
                {
                    write(commands, *text, words, palette::SMALL);
                }
            } else {
                drawn.lines = vec![row(commands, drawn.entity, words, buttons)];
            }
        }
        (Part::Bar(was, old), Part::Bar(words, beds)) => {
            if old != beds {
                drawn.lines = vec![bar(commands, drawn.entity, words, beds)];
            } else if was != words
                && let Some(text) = drawn.lines.first().and_then(|line| line.texts.first())
            {
                write(commands, *text, words, palette::SMALL);
            }
        }
        (_, Part::Figures(figures)) => self::figures(commands, drawn.entity, figures),
        (_, Part::Keys(keys)) => self::keys(commands, drawn.entity, keys),
        (_, Part::Beside(sides)) => {
            for ((side, held), parts) in drawn.within.iter_mut().zip(sides) {
                fill(commands, *side, held, parts.clone());
            }
        }
        (_, Part::Choices(buttons)) => {
            commands.entity(drawn.entity).despawn_children();
            let bed = commands.spawn((theme::bed(), ChildOf(drawn.entity))).id();
            for button in buttons {
                spawn_button(commands, bed, button);
            }
        }
        (_, Part::Chart(chart)) => {
            commands.entity(drawn.entity).insert(chart.clone());
        }
        (_, Part::Buttons(buttons)) => {
            commands.entity(drawn.entity).despawn_children();
            for button in buttons {
                spawn_button(commands, drawn.entity, button);
            }
        }
        (Part::Table { lines: old, .. }, Part::Table { columns, lines: new, .. }) => {
            for line in drawn.lines.drain(new.len().min(old.len())..) {
                commands.entity(line.entity).despawn();
            }
            for (i, line) in new.iter().enumerate() {
                match (drawn.lines.get(i), old.get(i)) {
                    (Some(_), Some(was)) if was == line => {}
                    (Some(there), Some(was)) if was.cells.len() == line.cells.len() && was.look == line.look => {
                        for ((text, cell), was) in there.texts.iter().zip(&line.cells).zip(&was.cells) {
                            if cell != was {
                                commands.entity(*text).insert((Text::new(plain(&cell.text)), TextColor(cell.tone.colour())));
                            }
                        }
                        dress(commands, there.entity, i, line);
                    }
                    (Some(there), _) => {
                        // A line of another make: its cells are drawn again in its place.
                        commands.entity(there.entity).despawn_children().insert(line_box(line.look));
                        let texts = draw_cells(commands, there.entity, columns, line);
                        dress(commands, there.entity, i, line);
                        drawn.lines[i].texts = texts;
                    }
                    (None, _) => {
                        let fresh = draw_line(commands, drawn.entity, columns, i, line);
                        drawn.lines.push(fresh);
                    }
                }
            }
        }
        _ => {}
    }
    drawn.part = part;
}

fn title(commands: &mut Commands, entity: Entity, text: &str, buttons: &[Button]) {
    commands.entity(entity).despawn_children().insert(Node {
        width: percent(100),
        flex_direction: FlexDirection::Column,
        row_gap: px(7),
        flex_shrink: 0.0,
        ..default()
    });
    let line = commands
        .spawn((
            Node {
                width: percent(100),
                column_gap: px(6),
                row_gap: px(6),
                flex_wrap: FlexWrap::Wrap,
                align_items: AlignItems::Center,
                ..default()
            },
            ChildOf(entity),
        ))
        .id();
    commands.spawn((
        Node { flex_grow: 1.0, margin: UiRect::right(px(10)), ..default() },
        Text::new(plain(text)),
        theme::display(palette::TITLE),
        TextColor(palette::PAPER),
        TextLayout::no_wrap(),
        Pickable::IGNORE,
        ChildOf(line),
    ));
    // Pages lie in a bed; what comes after them, to close the panel, stands apart.
    let pages = match buttons.iter().rposition(|button| button.chosen) {
        Some(last) if last + 1 == buttons.len() => buttons.len(),
        Some(_) => buttons.len() - 1,
        None => 0,
    };
    if pages > 0 {
        let bed = commands.spawn((theme::bed(), ChildOf(line))).id();
        for button in &buttons[..pages] {
            spawn_button(commands, bed, button);
        }
    }
    for button in &buttons[pages..] {
        spawn_button(commands, line, button);
    }
    commands.spawn((theme::double_rule(), ChildOf(entity)));
}

fn head(commands: &mut Commands, entity: Entity, text: &str) {
    commands.entity(entity).despawn_children().insert(Node {
        width: percent(100),
        margin: UiRect::top(px(GAP)),
        column_gap: px(10),
        align_items: AlignItems::Center,
        flex_shrink: 0.0,
        ..default()
    });
    commands.spawn((theme::caption(&plain(text)), ChildOf(entity)));
    commands.spawn((theme::hairline(), ChildOf(entity)));
}

fn facts(commands: &mut Commands, entity: Entity, facts: &[(String, Words)]) {
    commands.entity(entity).despawn_children().insert(Node {
        width: percent(100),
        flex_direction: FlexDirection::Column,
        row_gap: px(2),
        flex_shrink: 0.0,
        ..default()
    });
    for (name, value) in facts {
        let line = commands
            .spawn((
                Node {
                    width: percent(100),
                    column_gap: px(BETWEEN),
                    justify_content: JustifyContent::SpaceBetween,
                    align_items: AlignItems::FlexStart,
                    ..default()
                },
                ChildOf(entity),
            ))
            .id();
        commands.spawn((
            Text::new(plain(name)),
            theme::words(palette::SMALL),
            TextColor(palette::QUIET),
            Node { flex_shrink: 0.0, ..default() },
            Pickable::IGNORE,
            ChildOf(line),
        ));
        let figure = commands
            .spawn((TextLayout::justify(Justify::Right), Node { flex_shrink: 1.0, ..default() }, ChildOf(line)))
            .id();
        write(commands, figure, value, palette::SMALL);
    }
}

/// Words, and the buttons that act on them at the end of the line.
fn row(commands: &mut Commands, entity: Entity, words: &Words, buttons: &[Button]) -> DrawnLine {
    commands.entity(entity).despawn_children().insert(Node {
        width: percent(100),
        column_gap: px(BETWEEN),
        justify_content: JustifyContent::SpaceBetween,
        align_items: AlignItems::Center,
        flex_shrink: 0.0,
        ..default()
    });
    let text = commands.spawn((Node { flex_shrink: 1.0, ..default() }, ChildOf(entity))).id();
    write(commands, text, words, palette::SMALL);
    let end = commands
        .spawn((Node { column_gap: px(6), flex_shrink: 0.0, align_items: AlignItems::Center, ..default() }, ChildOf(entity)))
        .id();
    for button in buttons {
        spawn_button(commands, end, button);
    }
    DrawnLine { entity: end, texts: vec![text] }
}

/// Words, and beds of buttons at the end of the line.
fn bar(commands: &mut Commands, entity: Entity, words: &Words, beds: &[Vec<Button>]) -> DrawnLine {
    commands.entity(entity).despawn_children().insert(Node {
        width: percent(100),
        column_gap: px(BETWEEN),
        row_gap: px(6),
        flex_wrap: FlexWrap::Wrap,
        align_items: AlignItems::Center,
        flex_shrink: 0.0,
        ..default()
    });
    let text = commands.spawn((Node { flex_grow: 1.0, flex_basis: px(0), min_width: px(SIDE / 2.0), ..default() }, ChildOf(entity))).id();
    write(commands, text, words, palette::SMALL);
    for buttons in beds {
        let bed = commands.spawn((theme::bed(), ChildOf(entity))).id();
        for button in buttons {
            spawn_button(commands, bed, button);
        }
    }
    DrawnLine { entity, texts: vec![text] }
}

fn figures(commands: &mut Commands, entity: Entity, figures: &[(String, Words)]) {
    commands.entity(entity).despawn_children().insert((
        Node {
            width: percent(100),
            padding: UiRect::axes(px(12), px(7)),
            column_gap: px(BETWEEN),
            row_gap: px(6),
            flex_wrap: FlexWrap::Wrap,
            border: UiRect::all(px(theme::EDGE)),
            border_radius: BorderRadius::all(px(theme::CORNER)),
            flex_shrink: 0.0,
            ..default()
        },
        BackgroundColor(palette::WELL),
        BorderColor::all(palette::RULE),
    ));
    for (i, (name, value)) in figures.iter().enumerate() {
        if i > 0 {
            commands.spawn((theme::divider(), ChildOf(entity)));
        }
        let one = commands
            .spawn((Node { flex_direction: FlexDirection::Column, flex_grow: 1.0, flex_basis: px(0), ..default() }, ChildOf(entity)))
            .id();
        commands.spawn((
            Text::new(plain(name)),
            theme::words(palette::TINY),
            TextColor(palette::QUIET),
            TextLayout::no_wrap(),
            Pickable::IGNORE,
            ChildOf(one),
        ));
        // Every run of it is strong, whatever its tone.
        let text = value.0.iter().map(|(text, _)| plain(text)).collect::<String>();
        let tone = value.0.first().map_or(Tone::Plain, |(_, tone)| *tone);
        commands.spawn((
            Text::new(text),
            theme::strong(palette::TITLE),
            TextColor(tone.colour()),
            TextLayout::no_wrap(),
            Pickable::IGNORE,
            ChildOf(one),
        ));
    }
}

fn keys(commands: &mut Commands, entity: Entity, keys: &[(String, String)]) {
    commands.entity(entity).despawn_children().insert(Node {
        width: percent(100),
        flex_direction: FlexDirection::Column,
        row_gap: px(5),
        flex_shrink: 0.0,
        ..default()
    });
    for (names, does) in keys {
        // The keys stay beside the first line of what they do, however many it runs to.
        let node = Node { column_gap: px(BETWEEN), align_items: AlignItems::FlexStart, ..default() };
        let line = commands.spawn((node, ChildOf(entity))).id();
        let caps = commands
            .spawn((Node { width: px(CAPS), column_gap: px(4), align_items: AlignItems::Center, flex_shrink: 0.0, ..default() }, ChildOf(line)))
            .id();
        for name in names.split(' ') {
            // "1 to 8", "Middle drag": a small word is not a key.
            if name.starts_with(|c: char| c.is_lowercase()) {
                commands.spawn((Text::new(name), theme::words(palette::SMALL), TextColor(palette::QUIET), ChildOf(caps)));
            } else {
                commands.spawn((theme::keycap(name), ChildOf(caps)));
            }
        }
        commands.spawn((
            Text::new(plain(does)),
            theme::words(palette::SMALL),
            TextColor(palette::PAPER),
            Node { flex_shrink: 1.0, ..default() },
            Pickable::IGNORE,
            ChildOf(line),
        ));
    }
}

/// The first run is the text itself; the rest are spans under it.
fn write(commands: &mut Commands, entity: Entity, words: &Words, size: f32) {
    let mut runs = words.0.iter();
    let (first, tone) = runs.next().cloned().unwrap_or((String::new(), Tone::Plain));
    commands.entity(entity).despawn_children().insert((
        Text::new(plain(&first)),
        tone.face(size),
        TextColor(tone.colour()),
        Pickable::IGNORE,
    ));
    for (text, tone) in runs {
        commands.spawn((TextSpan::new(plain(text)), tone.face(size), TextColor(tone.colour()), ChildOf(entity)));
    }
}

pub fn spawn_button(commands: &mut Commands, parent: Entity, button: &Button) -> Entity {
    let off = button.off.is_some();
    let knob = Knob { chosen: button.chosen, lead: button.lead };
    let face = if button.lead { theme::strong(palette::SMALL) } else { theme::words(palette::SMALL) };
    let mut made = commands.spawn((
        theme::button_node(10.0, 3.0),
        knob.dress(off),
        Press(button.act),
        ChildOf(parent),
        children![(Text::new(plain(&button.label)), face, TextColor(knob.ink(off)), TextLayout::no_wrap(), Pickable::IGNORE)],
    ));
    if let Some(why) = &button.off {
        made.insert((Off(plain(why)), Tip(plain(why))));
    } else if let Some(tip) = &button.tip {
        made.insert(Tip(plain(tip)));
    }
    made.id()
}

/// The box a cell of a column is drawn in.
fn frame(column: &Column) -> Node {
    let letters = |n: usize| ((n as f32 + 0.5) * palette::SMALL * palette::LETTER).ceil();
    let justify_content = if column.right { JustifyContent::FlexEnd } else { JustifyContent::FlexStart };
    match column.wide {
        Wide::Letters(n) => Node { width: px(letters(n)), flex_shrink: 0.0, justify_content, ..default() },
        Wide::Rest(least) => {
            Node { flex_grow: 1.0, flex_basis: px(0), min_width: px(letters(least)), justify_content, ..default() }
        }
    }
}

fn row_node() -> Node {
    Node {
        width: percent(100),
        column_gap: px(BETWEEN),
        padding: UiRect::axes(px(8), px(4)),
        align_items: AlignItems::FlexStart,
        flex_shrink: 0.0,
        ..default()
    }
}

fn headings(commands: &mut Commands, table: Entity, columns: &[Column], sorted: Option<Sorted>) {
    let row = commands
        .spawn((
            Node { border: UiRect::bottom(px(1)), align_items: AlignItems::FlexEnd, ..row_node() },
            BorderColor::all(palette::EDGE),
            ChildOf(table),
        ))
        .id();
    for (i, column) in columns.iter().enumerate() {
        let by = sorted.filter(|s| s.by == i);
        let mark = by.map_or("", |s| if s.down { " \u{25bc}" } else { " \u{25b2}" });
        let mut made = commands.spawn((
            frame(column),
            ChildOf(row),
            children![(
                Text::new(format!("{}{mark}", plain(&column.head))),
                theme::strong(palette::TINY),
                TextColor(if by.is_some() { palette::BRASS_LIT } else { palette::QUIET }),
                TextLayout::justify(if column.right { Justify::Right } else { Justify::Left }),
                Pickable::IGNORE,
            )],
        ));
        if let Some(sorted) = sorted.filter(|_| !column.head.is_empty()) {
            made.insert((Press((sorted.ask)(i)), BackgroundColor(Color::NONE), Rest(Color::NONE)));
        }
        if !column.tip.is_empty() || sorted.is_some() {
            made.insert(Hovered::default());
        }
        if !column.tip.is_empty() {
            made.insert(Tip(column.tip.into()));
        }
    }
}

fn draw_line(commands: &mut Commands, table: Entity, columns: &[Column], at: usize, line: &Line) -> DrawnLine {
    let entity = commands.spawn((Hovered::default(), ChildOf(table))).id();
    commands.entity(entity).insert(line_box(line.look));
    let texts = draw_cells(commands, entity, columns, line);
    dress(commands, entity, at, line);
    DrawnLine { entity, texts }
}

/// The box of a line, with the rules that go with how it looks.
fn line_box(look: Look) -> impl Bundle {
    let mut node = row_node();
    match look {
        Look::Plain => {}
        Look::Total => node.border = UiRect::top(px(1)),
        Look::Group => node.padding.top = px(10),
        Look::Last => node.border = UiRect::vertical(px(1)).with_bottom(px(2)),
    }
    let rule = if look == Look::Last { palette::EDGE } else { palette::BUTTON_EDGE };
    (node, BorderColor::all(rule))
}

fn draw_cells(commands: &mut Commands, row: Entity, columns: &[Column], line: &Line) -> Vec<Entity> {
    let mut texts = Vec::new();
    let summed = matches!(line.look, Look::Total | Look::Last);
    for (column, cell) in columns.iter().zip(&line.cells) {
        let space = commands.spawn((frame(column), Pickable::IGNORE, ChildOf(row))).id();
        // A long name goes on to a second line; a figure is never broken.
        let layout = match column.right {
            false => TextLayout::default(),
            true => TextLayout::no_wrap(),
        };
        texts.push(
            commands
                .spawn((
                    Text::new(plain(&cell.text)),
                    if summed { theme::strong(palette::SMALL) } else { cell.tone.face(palette::SMALL) },
                    TextColor(cell.tone.colour()),
                    layout,
                    Pickable::IGNORE,
                    ChildOf(space),
                ))
                .id(),
        );
    }
    texts
}

/// The colour behind a line and what pressing it does.
fn dress(commands: &mut Commands, entity: Entity, at: usize, line: &Line) {
    let rest = match (line.picked, line.look) {
        (true, _) => palette::PICKED,
        (false, Look::Plain) if at % 2 == 1 => palette::STRIPE,
        (false, Look::Last) => palette::WELL,
        _ => Color::NONE,
    };
    let mut entity = commands.entity(entity);
    entity.insert((BackgroundColor(rest), Rest(rest)));
    match line.act {
        Some(act) => entity.insert(Press(act)),
        None => entity.remove::<Press>(),
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plainly(words: &str) -> Part {
        Part::Text(Words::new(words))
    }

    fn table(head: &str, down: bool, lines: usize) -> Part {
        Part::Table {
            columns: vec![Column::words(head, 10)],
            sorted: Some(Sorted { by: 0, down, ask: |_| Act::Plots }),
            lines: (0..lines).map(|i| Line::new(vec![cell(i.to_string())])).collect(),
        }
    }

    #[test]
    fn a_table_is_drawn_again_only_when_its_headings_change() {
        assert!(alike(&table("a", true, 3), &table("a", true, 9)));
        assert!(!alike(&table("a", true, 3), &table("a", false, 3)));
        assert!(!alike(&table("a", true, 3), &table("b", true, 3)));
        assert!(alike(&plainly("a"), &Part::quiet("b")) && !alike(&plainly("a"), &Part::Head("a".into())));
    }

    /// Filled three times over, a stack holds what was last asked for, and keeps the
    /// entities that are still wanted.
    #[test]
    fn filling_keeps_what_is_still_wanted() {
        let mut world = World::new();
        let stack = world.spawn_empty().id();
        let mut held = Stack::default();
        let mut now = |world: &mut World, parts: Vec<Part>| -> Vec<Entity> {
            let mut queue = bevy::ecs::world::CommandQueue::default();
            fill(&mut Commands::new(&mut queue, world), stack, &mut held, parts);
            queue.apply(world);
            held.0.iter().map(|d| d.entity).chain(held.0.iter().flat_map(|d| d.lines.iter().map(|l| l.entity))).collect()
        };
        let first = now(&mut world, vec![plainly("a"), table("t", true, 3)]);
        assert_eq!(first.len(), 5);
        let more = now(&mut world, vec![plainly("b"), table("t", true, 5)]);
        assert_eq!((&more[..5], more.len()), (&first[..], 7));
        let fewer = now(&mut world, vec![plainly("b"), table("t", true, 1)]);
        assert_eq!(fewer, first[..3]);
        assert!(world.get_entity(more[6]).is_err(), "lines no longer wanted are gone");
        assert_eq!(now(&mut world, Vec::new()).len(), 0);
    }
}
