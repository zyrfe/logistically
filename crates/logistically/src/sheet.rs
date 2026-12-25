//! What a panel holds when a run of plain words is not enough: a column of blocks, some of
//! them words in several colours, one kind boxed so that it cannot be missed, and rows
//! that carry their own buttons beside what the buttons act on.
//!
//! A panel says afresh what it should hold several times a second. [`fill`] changes only
//! what is different, and never replaces a button that is still wanted: a press is lost
//! if its button goes away between the mouse going down and coming up.
use crate::{
    palette,
    ui::{Act, Press, plain},
};
use bevy::{picking::hover::Hovered, prelude::*};

const TITLE_SIZE: f32 = 18.0;
const TEXT_SIZE: f32 = 13.0;
/// Between blocks, and between buttons side by side.
const GAP: f32 = 5.0;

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
            Tone::Heading => palette::DRAFT,
            Tone::Good => palette::LEVEL,
            Tone::Warn => palette::WARN,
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

/// A button, and whether what it stands for is what is chosen now.
#[derive(Clone, PartialEq, Debug)]
pub struct Choice {
    label: String,
    act: Act,
    chosen: bool,
}

impl Choice {
    pub fn new(label: impl Into<String>, act: Act) -> Choice {
        Choice { label: label.into(), act, chosen: false }
    }

    pub fn chosen(self, chosen: bool) -> Choice {
        Choice { chosen, ..self }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub enum Block {
    Title(String),
    Text(Words),
    /// A headline and what it means, in a box of a colour nothing else has.
    Alarm(String, String),
    /// Words with buttons at the end of the line.
    Row(Words, Vec<Choice>),
    Buttons(Vec<Choice>),
}

impl Block {
    fn same_kind(&self, other: &Block) -> bool {
        std::mem::discriminant(self) == std::mem::discriminant(other)
    }

    /// Its words as runs of text with sizes and colours.
    fn runs(&self) -> Vec<(String, f32, Color)> {
        match self {
            Block::Title(text) => vec![(plain(text), TITLE_SIZE, palette::PAPER)],
            Block::Alarm(head, rest) => vec![
                (plain(head), TEXT_SIZE + 2.0, palette::ON_BROUGHT),
                (format!("\n{}", plain(rest)), TEXT_SIZE, palette::ON_BROUGHT),
            ],
            Block::Text(words) | Block::Row(words, _) => {
                words.0.iter().map(|(text, tone)| (text.clone(), TEXT_SIZE, tone.colour())).collect()
            }
            Block::Buttons(_) => Vec::new(),
        }
    }

    fn choices(&self) -> &[Choice] {
        match self {
            Block::Row(_, choices) | Block::Buttons(choices) => choices,
            _ => &[],
        }
    }
}

struct Drawn {
    block: Block,
    entity: Entity,
    text: Entity,
    row: Entity,
}

/// Put this on a column `Node`, and give it what it should hold with [`fill`].
#[derive(Component, Default)]
pub struct Sheet(Vec<Drawn>);

/// The column a sheet needs.
pub fn column() -> Node {
    Node { flex_direction: FlexDirection::Column, row_gap: px(GAP), width: percent(100), ..default() }
}

/// Makes a sheet hold exactly these blocks, leaving alone what it already does.
pub fn fill(commands: &mut Commands, sheet: Entity, held: &mut Sheet, wanted: Vec<Block>) {
    let kept = held.0.iter().zip(&wanted).take_while(|(drawn, block)| drawn.block.same_kind(block)).count();
    for drawn in held.0.drain(kept..) {
        commands.entity(drawn.entity).despawn();
    }
    for (i, block) in wanted.into_iter().enumerate() {
        match held.0.get_mut(i) {
            Some(drawn) => {
                if drawn.block.runs() != block.runs() {
                    write(commands, drawn.text, &block);
                }
                if drawn.block.choices() != block.choices() {
                    offer(commands, drawn.row, block.choices());
                }
                drawn.block = block;
            }
            None => held.0.push(draw(commands, sheet, block)),
        }
    }
}

fn draw(commands: &mut Commands, sheet: Entity, block: Block) -> Drawn {
    let alarm = matches!(block, Block::Alarm(..));
    let words = !matches!(block, Block::Buttons(_));
    let entity = commands
        .spawn((
            Node {
                column_gap: px(GAP),
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Center,
                padding: if alarm { UiRect::axes(px(10), px(6)) } else { UiRect::ZERO },
                border_radius: BorderRadius::all(px(4)),
                ..default()
            },
            BackgroundColor(if alarm { palette::BROUGHT } else { Color::NONE }),
            ChildOf(sheet),
        ))
        .id();
    let shown = |yes: bool| if yes { Display::Flex } else { Display::None };
    let text = commands
        .spawn((
            Text::default(),
            Node { flex_shrink: 1.0, display: shown(words), ..default() },
            Pickable::IGNORE,
            ChildOf(entity),
        ))
        .id();
    let buttons = matches!(block, Block::Row(..) | Block::Buttons(_));
    let row = commands
        .spawn((
            Node {
                column_gap: px(GAP + 2.0),
                row_gap: px(GAP),
                flex_wrap: if words { FlexWrap::NoWrap } else { FlexWrap::Wrap },
                flex_shrink: if words { 0.0 } else { 1.0 },
                display: shown(buttons),
                ..default()
            },
            ChildOf(entity),
        ))
        .id();
    write(commands, text, &block);
    offer(commands, row, block.choices());
    Drawn { block, entity, text, row }
}

/// The first run is the text itself; the rest are spans under it.
fn write(commands: &mut Commands, text: Entity, block: &Block) {
    let mut runs = block.runs().into_iter();
    let (first, size, colour) = runs.next().unwrap_or((String::new(), TEXT_SIZE, palette::PAPER));
    commands
        .entity(text)
        .despawn_children()
        .insert((Text::new(first), TextFont::from_font_size(size), TextColor(colour)));
    for (words, size, colour) in runs {
        commands.spawn((TextSpan::new(words), TextFont::from_font_size(size), TextColor(colour), ChildOf(text)));
    }
}

fn offer(commands: &mut Commands, row: Entity, choices: &[Choice]) {
    commands.entity(row).despawn_children();
    for choice in choices {
        commands.spawn((
            Node {
                padding: UiRect::axes(px(8), px(3)),
                border_radius: BorderRadius::all(px(4)),
                ..default()
            },
            BackgroundColor(palette::BUTTON),
            Outline::new(px(1.5), px(0), if choice.chosen { palette::LEVEL } else { Color::NONE }),
            Hovered::default(),
            Press(choice.act),
            ChildOf(row),
            children![(
                Text::new(plain(&choice.label)),
                TextFont::from_font_size(TEXT_SIZE),
                TextColor(palette::PAPER),
                TextLayout::no_wrap(),
                Pickable::IGNORE,
            )],
        ));
    }
}
