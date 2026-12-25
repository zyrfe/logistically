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
    ui::{Act, Off, Press, Rest, Tip, plain},
};
use bevy::{picking::hover::Hovered, prelude::*};

/// Between parts, and between columns of a table.
const GAP: f32 = 8.0;
const BETWEEN: f32 = 14.0;

/// A button in a panel.
#[derive(Clone, PartialEq, Debug)]
pub struct Button {
    pub label: String,
    pub act: Act,
    pub chosen: bool,
    /// Why it can do nothing just now, if it cannot.
    pub off: Option<String>,
    pub tip: Option<String>,
}

impl Button {
    pub fn new(label: impl Into<String>, act: Act) -> Button {
        Button { label: label.into(), act, chosen: false, off: None, tip: None }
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
    /// The name of the panel, with buttons at the end of its line.
    Title(String, Vec<Button>),
    Head(String),
    Text(Words),
    /// The same in the size of a table's letters, for a narrow panel.
    Small(Words),
    Buttons(Vec<Button>),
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
        _ => std::mem::discriminant(a) == std::mem::discriminant(b),
    }
}

fn draw(commands: &mut Commands, stack: Entity, part: Part) -> Drawn {
    let entity = commands.spawn(ChildOf(stack)).id();
    let mut lines = Vec::new();
    match &part {
        Part::Title(text, buttons) => title(commands, entity, text, buttons),
        Part::Head(text) => {
            commands.entity(entity).insert(Node { margin: UiRect::top(px(GAP)), ..default() });
            write(commands, entity, &Words::toned(text, Tone::Heading), palette::HEAD);
        }
        Part::Text(words) => write(commands, entity, words, palette::BODY),
        Part::Small(words) => write(commands, entity, words, palette::SMALL),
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
    Drawn { part, entity, lines }
}

fn amend(commands: &mut Commands, drawn: &mut Drawn, part: Part) {
    match (&drawn.part, &part) {
        (_, Part::Title(text, buttons)) => title(commands, drawn.entity, text, buttons),
        (_, Part::Head(text)) => write(commands, drawn.entity, &Words::toned(text, Tone::Heading), palette::HEAD),
        (_, Part::Text(words)) => write(commands, drawn.entity, words, palette::BODY),
        (_, Part::Small(words)) => write(commands, drawn.entity, words, palette::SMALL),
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
                        commands.entity(there.entity).despawn_children();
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
        column_gap: px(6),
        row_gap: px(6),
        flex_wrap: FlexWrap::Wrap,
        align_items: AlignItems::Center,
        ..default()
    });
    let name = commands.spawn((Node { flex_grow: 1.0, ..default() }, ChildOf(entity))).id();
    write(commands, name, &Words::new(text), palette::TITLE);
    for button in buttons {
        spawn_button(commands, entity, button);
    }
}

/// The first run is the text itself; the rest are spans under it.
fn write(commands: &mut Commands, entity: Entity, words: &Words, size: f32) {
    let mut runs = words.0.iter();
    let (first, tone) = runs.next().cloned().unwrap_or((String::new(), Tone::Plain));
    commands.entity(entity).despawn_children().insert((
        Text::new(plain(&first)),
        TextFont::from_font_size(size),
        TextColor(tone.colour()),
        Pickable::IGNORE,
    ));
    for (text, tone) in runs {
        commands.spawn((TextSpan::new(plain(text)), TextFont::from_font_size(size), TextColor(tone.colour()), ChildOf(entity)));
    }
}

pub fn spawn_button(commands: &mut Commands, parent: Entity, button: &Button) -> Entity {
    let rest = if button.off.is_some() { palette::BUTTON_OFF } else { palette::BUTTON };
    let ink = if button.off.is_some() { palette::FAINT } else { palette::PAPER };
    let mut made = commands.spawn((
        Node { padding: UiRect::axes(px(10), px(4)), border_radius: BorderRadius::all(px(4)), flex_shrink: 0.0, ..default() },
        BackgroundColor(rest),
        Rest(rest),
        Outline::new(px(1.5), px(0), if button.chosen { palette::LEVEL } else { Color::NONE }),
        Hovered::default(),
        Press(button.act),
        ChildOf(parent),
        children![(
            Text::new(plain(&button.label)),
            TextFont::from_font_size(palette::SMALL),
            TextColor(ink),
            TextLayout::no_wrap(),
            Pickable::IGNORE,
        )],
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
            BorderColor::all(palette::RULE),
            ChildOf(table),
        ))
        .id();
    for (i, column) in columns.iter().enumerate() {
        let by = sorted.filter(|s| s.by == i);
        // The typeface has no arrows small enough to read, so letters stand in for them.
        let mark = by.map_or("", |s| if s.down { " v" } else { " ^" });
        let mut made = commands.spawn((
            frame(column),
            ChildOf(row),
            children![(
                Text::new(format!("{}{mark}", plain(&column.head))),
                TextFont::from_font_size(palette::SMALL),
                TextColor(if by.is_some() { palette::PAPER } else { palette::QUIET }),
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
    let mut node = row_node();
    match line.look {
        Look::Plain => {}
        Look::Total => node.border = UiRect::top(px(1)),
        Look::Group => node.padding.top = px(10),
    }
    commands.entity(entity).insert((node, BorderColor::all(palette::RULE)));
    let texts = draw_cells(commands, entity, columns, line);
    dress(commands, entity, at, line);
    DrawnLine { entity, texts }
}

fn draw_cells(commands: &mut Commands, row: Entity, columns: &[Column], line: &Line) -> Vec<Entity> {
    let mut texts = Vec::new();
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
                    TextFont::from_font_size(palette::SMALL),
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
