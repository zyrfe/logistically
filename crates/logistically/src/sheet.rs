//! What the panel of a project holds: a column of blocks. Most are the parts that reports
//! and cards are made of (`table.rs`); the rest are what a matter with stages, choices and
//! things that can go wrong needs besides: the course of it from first to last, a warning
//! boxed so that it cannot be missed, lists whose lines carry their own buttons, and what
//! is said of the line that is open, set in under it.
//!
//! A panel says afresh what it should hold several times a second. [`fill`] changes only
//! what is different, and never replaces a button that is still wanted: a press is lost
//! if its button goes away between the mouse going down and coming up.
use crate::{
    palette,
    table::{self, Button, Column, Part, Stack, Wide},
    theme,
    ui::plain,
};
use bevy::prelude::*;

const TEXT_SIZE: f32 = palette::SMALL;
/// Between blocks, between the columns of a list, and between buttons side by side.
const GAP: f32 = 7.0;
const BETWEEN: f32 = 9.0;
const BESIDE: f32 = 6.0;
/// How thick the bar over each stage of a course is, and the bar down the side of what is
/// set in under a line.
const STAGE: f32 = 3.0;
const INSET: f32 = 2.0;

/// How a run of words is coloured.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tone {
    Plain,
    /// Said, but not pressed on the reader.
    Quiet,
    Heading,
    Good,
    /// Something wrong, or that will be.
    Warn,
}

impl Tone {
    pub fn colour(self) -> Color {
        match self {
            Tone::Plain => palette::PAPER,
            Tone::Quiet => palette::QUIET,
            Tone::Heading => palette::BRASS_LIT,
            Tone::Good => palette::GOOD,
            Tone::Warn => palette::WARN,
        }
    }

    /// The face its words are set in: a heading stands out by weight as well as colour.
    pub fn face(self, size: f32) -> TextFont {
        match self {
            Tone::Heading => theme::strong(size),
            _ => theme::words(size),
        }
    }
}

/// Runs of words, one after another.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Words(pub Vec<(String, Tone)>);

impl Words {
    pub fn new(text: impl Into<String>) -> Words {
        Words::default().then(text, Tone::Plain)
    }

    pub fn toned(text: impl Into<String>, tone: Tone) -> Words {
        Words::default().then(text, tone)
    }

    pub fn then(mut self, text: impl Into<String>, tone: Tone) -> Words {
        self.0.push((plain(&text.into()), tone));
        self
    }

    #[cfg(test)]
    pub fn text(&self) -> String {
        self.0.iter().map(|(text, _)| text.as_str()).collect()
    }
}

/// A line of a [`Grid`]: a cell for each column, and buttons at its end.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Entry {
    /// What the line is of, when that is too long to stand in a column: it goes above them.
    over: Option<Words>,
    cells: Vec<Words>,
    buttons: Vec<Button>,
    /// Whether it is the sum of those above it.
    total: bool,
}

impl Entry {
    pub fn new(cells: Vec<Words>) -> Entry {
        Entry { cells, ..default() }
    }

    pub fn over(self, words: Words) -> Entry {
        Entry { over: Some(words), ..self }
    }

    pub fn buttons(self, buttons: Vec<Button>) -> Entry {
        Entry { buttons, ..self }
    }

    pub fn total(self) -> Entry {
        Entry { total: true, ..self }
    }
}

/// Lines in columns, with a rule between them if they have buttons.
#[derive(Clone, PartialEq, Debug)]
pub struct Grid {
    columns: Vec<Column>,
    /// Room kept at the end of each line for its buttons, so that the columns of a line
    /// without any still stand under those of the others.
    room: f32,
    entries: Vec<Entry>,
    /// Whether it goes on with the list above it, and so has no headings of its own.
    goes_on: bool,
}

impl Grid {
    fn is_ruled(&self) -> bool {
        self.goes_on || self.entries.iter().any(|entry| !entry.buttons.is_empty())
    }
}

#[derive(Clone, PartialEq, Debug)]
pub enum Block {
    /// Anything a report or a card could hold.
    Part(Part),
    /// The stages a thing goes through, and the one it is at.
    Course(Vec<&'static str>, usize),
    /// A headline and what it means, in a box of a colour nothing else has.
    Alarm(String, String),
    Grid(Grid),
    /// What there is to say of the line above it.
    Inset(Vec<Block>),
    /// Buttons at the start of a line, and others kept well away from them at its end.
    Ends(Vec<Button>, Vec<Button>),
}

impl Block {
    pub fn title(text: impl Into<String>, buttons: Vec<Button>) -> Block {
        Block::Part(Part::Title(text.into(), buttons))
    }

    pub fn head(text: impl Into<String>) -> Block {
        Block::Part(Part::Head(text.into()))
    }

    pub fn text(words: Words) -> Block {
        Block::Part(Part::Small(words))
    }

    pub fn quiet(text: impl Into<String>) -> Block {
        Block::text(Words::toned(text, Tone::Quiet))
    }

    pub fn warn(text: impl Into<String>) -> Block {
        Block::text(Words::toned(text, Tone::Warn))
    }

    /// Names and what each comes to, as in a ledger.
    pub fn facts(facts: Vec<(&str, Words)>) -> Block {
        Block::Part(Part::Facts(facts.into_iter().map(|(name, value)| (name.to_string(), value)).collect()))
    }

    /// The few figures that matter most, large and side by side.
    pub fn figures(figures: Vec<(&str, Words)>) -> Block {
        Block::Part(Part::Figures(figures.into_iter().map(|(name, value)| (name.to_string(), value)).collect()))
    }

    /// Words with buttons at the end of the line.
    pub fn row(words: Words, buttons: Vec<Button>) -> Block {
        Block::Part(Part::Row(words, buttons))
    }

    pub fn buttons(buttons: Vec<Button>) -> Block {
        Block::Part(Part::Buttons(buttons))
    }

    /// Settings of one thing, side by side in a bed.
    pub fn choices(buttons: Vec<Button>) -> Block {
        Block::Part(Part::Choices(buttons))
    }

    /// A table of figures.
    pub fn table(columns: Vec<Column>, entries: Vec<Entry>) -> Block {
        Block::Grid(Grid { columns, room: 0.0, entries, goes_on: false })
    }
}

/// A list of which some lines are open: each with what is to be said under it, if anything.
/// `room` is what the buttons of the widest line take, in points.
pub fn list(columns: Vec<Column>, room: f32, lines: Vec<(Entry, Vec<Block>)>) -> Vec<Block> {
    let mut out = Vec::new();
    let mut entries = Vec::new();
    let grid = |entries: Vec<Entry>, goes_on: bool| Block::Grid(Grid { columns: columns.clone(), room, entries, goes_on });
    for (entry, under) in lines {
        entries.push(entry);
        if !under.is_empty() {
            let goes_on = !out.is_empty();
            out.push(grid(std::mem::take(&mut entries), goes_on));
            out.push(Block::Inset(under));
        }
    }
    if !entries.is_empty() {
        let goes_on = !out.is_empty();
        out.push(grid(entries, goes_on));
    }
    out
}

/// How many buttons the lists among some blocks have.
#[cfg(test)]
pub fn buttons_in(blocks: &[Block]) -> usize {
    let of = |block: &Block| match block {
        Block::Grid(grid) => grid.entries.iter().map(|entry| entry.buttons.len()).sum(),
        _ => 0,
    };
    blocks.iter().map(of).sum()
}

/// What a block is made of on the screen, as far as it can be changed in place.
enum Made {
    Part(Stack),
    Grid(Vec<DrawnEntry>),
    Inset(Sheet),
    /// Drawn again whenever it changes.
    Whole,
}

struct DrawnEntry {
    entity: Entity,
    over: Option<Entity>,
    cells: Vec<Entity>,
    end: Entity,
}

struct Drawn {
    block: Block,
    entity: Entity,
    made: Made,
}

/// Put this on a column `Node`, and give it what it should hold with [`fill`].
#[derive(Component, Default)]
pub struct Sheet(Vec<Drawn>);

/// The column a sheet needs.
pub fn column() -> Node {
    Node { flex_direction: FlexDirection::Column, row_gap: px(GAP), width: percent(100), flex_shrink: 0.0, ..default() }
}

/// Makes a sheet hold exactly these blocks, leaving alone what it already does.
pub fn fill(commands: &mut Commands, sheet: Entity, held: &mut Sheet, wanted: Vec<Block>) {
    for drawn in held.0.drain(wanted.len().min(held.0.len())..) {
        commands.entity(drawn.entity).despawn();
    }
    for (i, block) in wanted.into_iter().enumerate() {
        match held.0.get_mut(i) {
            Some(drawn) if drawn.block == block => {}
            Some(drawn) => {
                if !amend(commands, drawn, &block) {
                    commands.entity(drawn.entity).despawn_children();
                    drawn.made = draw(commands, drawn.entity, &block);
                }
                drawn.block = block;
            }
            None => {
                let entity = commands.spawn(ChildOf(sheet)).id();
                let made = draw(commands, entity, &block);
                held.0.push(Drawn { block, entity, made });
            }
        }
    }
}

/// Changes what is drawn into the block wanted, if it can be without starting afresh.
fn amend(commands: &mut Commands, drawn: &mut Drawn, wanted: &Block) -> bool {
    match (&mut drawn.made, &drawn.block, wanted) {
        (Made::Part(stack), _, Block::Part(part)) => table::fill(commands, drawn.entity, stack, vec![part.clone()]),
        (Made::Inset(sheet), _, Block::Inset(blocks)) => fill(commands, drawn.entity, sheet, blocks.clone()),
        (Made::Grid(there), Block::Grid(old), Block::Grid(new)) => {
            if (&old.columns, old.room, old.goes_on, old.is_ruled()) != (&new.columns, new.room, new.goes_on, new.is_ruled()) {
                return false;
            }
            for gone in there.drain(new.entries.len().min(there.len())..) {
                commands.entity(gone.entity).despawn();
            }
            for (i, entry) in new.entries.iter().enumerate() {
                match (there.get(i), old.entries.get(i)) {
                    (Some(line), Some(was)) => {
                        if was.over.is_some() != entry.over.is_some() || was.total != entry.total || was.cells.len() != entry.cells.len() {
                            return false;
                        }
                        let texts = line.over.iter().chain(&line.cells);
                        let words = |e: &Entry| e.over.iter().chain(&e.cells).cloned().collect::<Vec<_>>();
                        for ((text, now), before) in texts.zip(words(entry)).zip(words(was)) {
                            if now != before {
                                write(commands, *text, &now, entry.total);
                            }
                        }
                        if was.buttons != entry.buttons {
                            offer(commands, line.end, &entry.buttons);
                        }
                    }
                    _ => there.push(draw_entry(commands, drawn.entity, new, i)),
                }
            }
        }
        _ => return false,
    }
    true
}

/// Draws a block in a box that is kept for whatever stands at that place in the sheet.
fn draw(commands: &mut Commands, entity: Entity, block: &Block) -> Made {
    match block {
        Block::Part(part) => {
            commands.entity(entity).insert(column());
            let mut stack = Stack::default();
            table::fill(commands, entity, &mut stack, vec![part.clone()]);
            return Made::Part(stack);
        }
        Block::Grid(grid) => {
            commands.entity(entity).insert(Node { row_gap: px(0), ..column() });
            if !grid.goes_on && grid.columns.iter().any(|c| !c.head.is_empty()) {
                headings(commands, entity, grid);
            }
            return Made::Grid((0..grid.entries.len()).map(|i| draw_entry(commands, entity, grid, i)).collect());
        }
        Block::Inset(blocks) => {
            commands.entity(entity).insert((
                Node {
                    border: UiRect::left(px(INSET)),
                    padding: UiRect::new(px(11), px(0), px(2), px(4)),
                    margin: UiRect::bottom(px(4)),
                    ..column()
                },
                BorderColor::all(palette::EDGE),
            ));
            let mut sheet = Sheet::default();
            fill(commands, entity, &mut sheet, blocks.clone());
            return Made::Inset(sheet);
        }
        Block::Course(stages, at) => {
            commands.entity(entity).insert(Node { width: percent(100), column_gap: px(4), flex_shrink: 0.0, ..default() });
            for (i, stage) in stages.iter().enumerate() {
                draw_stage(commands, entity, stage, i.cmp(at));
            }
        }
        Block::Alarm(head, rest) => {
            commands.entity(entity).insert(column());
            alarm(commands, entity, head, rest);
        }
        Block::Ends(first, last) => {
            commands.entity(entity).insert(Node {
                width: percent(100),
                justify_content: JustifyContent::SpaceBetween,
                column_gap: px(BETWEEN),
                flex_shrink: 0.0,
                ..default()
            });
            for buttons in [first, last] {
                let end = commands.spawn((Node { column_gap: px(BESIDE), ..default() }, ChildOf(entity))).id();
                offer(commands, end, buttons);
            }
        }
    }
    Made::Whole
}

/// A bar for each stage, dull for those past, bright for the one it is at.
fn draw_stage(commands: &mut Commands, course: Entity, name: &str, place: std::cmp::Ordering) {
    let (bar, face, ink) = match place {
        std::cmp::Ordering::Less => (palette::EDGE, theme::words(palette::TINY), palette::QUIET),
        std::cmp::Ordering::Equal => (palette::BRASS, theme::strong(palette::TINY), palette::BRASS_LIT),
        std::cmp::Ordering::Greater => (palette::RULE, theme::words(palette::TINY), palette::FAINT),
    };
    commands.spawn((
        Node { flex_direction: FlexDirection::Column, row_gap: px(2), flex_grow: 1.0, flex_basis: px(0), ..default() },
        ChildOf(course),
        children![
            (Node { height: px(STAGE), width: percent(100), ..default() }, BackgroundColor(bar)),
            (Text::new(plain(name)), face, TextColor(ink), TextLayout::no_wrap(), Pickable::IGNORE),
        ],
    ));
}

/// The headline is a band of the colour itself, and the box under it is edged with it.
fn alarm(commands: &mut Commands, entity: Entity, head: &str, rest: &str) {
    let corner = px(theme::CORNER);
    commands.spawn((
        Node {
            flex_direction: FlexDirection::Column,
            border: UiRect::all(px(theme::EDGE)),
            border_radius: BorderRadius::all(corner),
            ..default()
        },
        BackgroundColor(palette::WELL),
        BorderColor::all(palette::BROUGHT),
        ChildOf(entity),
        children![
            (
                Node { padding: UiRect::axes(px(10), px(3)), ..default() },
                BackgroundColor(palette::BROUGHT),
                children![(Text::new(plain(head)), theme::strong(palette::BODY), TextColor(palette::ON_BROUGHT), Pickable::IGNORE)],
            ),
            (
                Node { padding: UiRect::axes(px(10), px(6)), ..default() },
                children![(Text::new(plain(rest)), theme::words(TEXT_SIZE), TextColor(palette::PAPER), Pickable::IGNORE)],
            ),
        ],
    ));
}

/// The box a cell of a column is drawn in.
fn frame(column: &Column) -> Node {
    let letters = |n: usize| ((n as f32 + 0.5) * TEXT_SIZE * palette::LETTER).ceil();
    let justify_content = if column.right { JustifyContent::FlexEnd } else { JustifyContent::FlexStart };
    match column.wide {
        Wide::Letters(n) => Node { width: px(letters(n)), flex_shrink: 0.0, justify_content, ..default() },
        Wide::Rest(least) => {
            Node { flex_grow: 1.0, flex_basis: px(0), min_width: px(letters(least)), justify_content, ..default() }
        }
    }
}

/// The parts of a line: a column for its words and figures, in which the cells lie in a row,
/// and the room at its end.
fn line(commands: &mut Commands, grid: Entity, room: f32, edge: UiRect, colour: Color) -> (Entity, Entity, Entity) {
    let entity = commands
        .spawn((
            Node {
                width: percent(100),
                column_gap: px(if room > 0.0 { BETWEEN } else { 0.0 }),
                padding: UiRect::vertical(px(if room > 0.0 { 3.0 } else { 1.0 })),
                border: edge,
                align_items: AlignItems::Center,
                flex_shrink: 0.0,
                ..default()
            },
            BorderColor::all(colour),
            ChildOf(grid),
        ))
        .id();
    let words = commands
        .spawn((
            Node { flex_direction: FlexDirection::Column, row_gap: px(1), flex_grow: 1.0, flex_basis: px(0), min_width: px(0), ..default() },
            ChildOf(entity),
        ))
        .id();
    let end = commands
        .spawn((
            Node { min_width: px(room), column_gap: px(BESIDE), justify_content: JustifyContent::FlexEnd, flex_shrink: 0.0, ..default() },
            ChildOf(entity),
        ))
        .id();
    (entity, words, end)
}

fn cells_row(commands: &mut Commands, words: Entity) -> Entity {
    commands.spawn((Node { width: percent(100), column_gap: px(BETWEEN), ..default() }, ChildOf(words))).id()
}

fn headings(commands: &mut Commands, entity: Entity, grid: &Grid) {
    let (_, words, _) = line(commands, entity, grid.room, UiRect::bottom(px(theme::EDGE)), palette::EDGE);
    let row = cells_row(commands, words);
    for column in &grid.columns {
        commands.spawn((
            frame(column),
            ChildOf(row),
            children![(
                Text::new(plain(&column.head)),
                theme::strong(palette::TINY),
                TextColor(palette::QUIET),
                TextLayout::no_wrap(),
                Pickable::IGNORE,
            )],
        ));
    }
}

fn draw_entry(commands: &mut Commands, entity: Entity, grid: &Grid, at: usize) -> DrawnEntry {
    let entry = &grid.entries[at];
    // The first line has the headings' rule over it, or the caption's.
    let ruled = entry.total || (grid.is_ruled() && (at > 0 || grid.goes_on));
    let edge = UiRect::top(px(if ruled { theme::EDGE } else { 0.0 }));
    let (entity, words, end) = line(commands, entity, grid.room, edge, if entry.total { palette::EDGE } else { palette::RULE });
    let over = entry.over.as_ref().map(|over| {
        let text = commands.spawn(ChildOf(words)).id();
        write(commands, text, over, entry.total);
        text
    });
    let row = cells_row(commands, words);
    let mut cells = Vec::new();
    for (column, cell) in grid.columns.iter().zip(&entry.cells) {
        let space = commands.spawn((frame(column), ChildOf(row))).id();
        // Words run on to another line; a figure is never broken.
        let layout = if column.right { TextLayout::no_wrap() } else { TextLayout::default() };
        let text = commands.spawn((layout, ChildOf(space))).id();
        write(commands, text, cell, entry.total);
        cells.push(text);
    }
    offer(commands, end, &entry.buttons);
    DrawnEntry { entity, over, cells, end }
}

/// The first run is the text itself; the rest are spans under it. A sum stands out from
/// what it is the sum of.
fn write(commands: &mut Commands, text: Entity, words: &Words, total: bool) {
    let face = |tone: Tone| if total { theme::strong(TEXT_SIZE) } else { tone.face(TEXT_SIZE) };
    let mut runs = words.0.iter();
    let (first, tone) = runs.next().cloned().unwrap_or((String::new(), Tone::Plain));
    commands.entity(text).despawn_children().insert((
        Text::new(first),
        face(tone),
        TextColor(tone.colour()),
        Pickable::IGNORE,
    ));
    for (words, tone) in runs {
        commands.spawn((TextSpan::new(words.clone()), face(*tone), TextColor(tone.colour()), ChildOf(text)));
    }
}

fn offer(commands: &mut Commands, end: Entity, buttons: &[Button]) {
    commands.entity(end).despawn_children();
    for button in buttons {
        table::spawn_button(commands, end, button);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::{Act, Press};

    /// While the words of a list change round them, and lines open and shut, the buttons
    /// that are still wanted are the very ones that were there.
    #[test]
    fn a_button_that_is_still_wanted_is_never_replaced() {
        let mut world = World::new();
        let sheet = world.spawn_empty().id();
        let mut held = Sheet::default();
        let mut now = |world: &mut World, blocks: Vec<Block>| -> Vec<Entity> {
            let mut queue = bevy::ecs::world::CommandQueue::default();
            fill(&mut Commands::new(&mut queue, world), sheet, &mut held, blocks);
            queue.apply(world);
            let mut buttons: Vec<Entity> = world.query_filtered::<Entity, With<Press>>().iter(world).collect();
            buttons.sort();
            buttons
        };
        let button = |label: &str| Button::new(label, Act::Plots);
        let entry = |words: &str| Entry::new(vec![Words::new(words)]).buttons(vec![button("Weigh")]);
        let blocks = |words: &str, lines: usize| {
            let lines = (0..lines).map(|_| (entry(words), Vec::new())).collect();
            let mut out = vec![Block::quiet(words)];
            out.extend(list(vec![Column::rest("", 4)], 60.0, lines));
            out.push(Block::Ends(vec![button("Start")], vec![button("Discard")]));
            out
        };
        let first = now(&mut world, blocks("a", 2));
        assert_eq!(first.len(), 4);
        assert_eq!(now(&mut world, blocks("b", 2)), first, "only the words changed");
        let more = now(&mut world, blocks("b", 3));
        assert!(more.len() == 5 && first.iter().all(|b| more.contains(b)), "a line more leaves the rest alone");
        // A warning in place of a quiet word, one block for another of a different make.
        let mut alarmed = blocks("b", 3);
        alarmed[0] = Block::Alarm("c".into(), "d".into());
        assert_eq!(now(&mut world, alarmed), more);
        assert_eq!(now(&mut world, Vec::new()).len(), 0);
    }

    #[test]
    fn what_is_said_of_a_line_goes_straight_under_it() {
        let entry = || Entry::new(vec![Words::new("a")]);
        let blocks = list(Vec::new(), 0.0, vec![(entry(), Vec::new()), (entry(), vec![Block::quiet("b")]), (entry(), Vec::new())]);
        let [Block::Grid(above), Block::Inset(_), Block::Grid(below)] = &blocks[..] else { panic!("{blocks:?}") };
        assert_eq!((above.entries.len(), above.goes_on, below.entries.len(), below.goes_on), (2, false, 1, true));
    }
}
