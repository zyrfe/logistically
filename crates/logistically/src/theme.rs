//! How the interface is dressed: its typefaces, and the look of the things every panel is
//! made of, in one place so that all of them are cut from the same cloth.
//!
//! The office of a railway company in 1870 is the model: bottle-green panels edged in
//! brass, names set in a Clarendon as on a timetable, and figures in a plain face that
//! lines them up. Colours and sizes are in `palette.rs`; this says where they go.
//!
//! The typefaces are built into the program, so that it cannot be found without them.
//! Words that say nothing of their face are set in [`WORDS`], which takes the place of
//! the engine's own.
use crate::palette;
use bevy::{
    image::{ImageSampler, ImageSamplerDescriptor},
    prelude::*,
    text::{FontStyle, FontWeight, LetterSpacing},
};

/// The face of names and headings: Besley, a Clarendon. Everything read at length, and
/// every figure, is in Source Sans 3, which stands in for the engine's own face and so
/// needs no naming.
pub const DISPLAY: &str = "Besley";

const FACES: [&[u8]; 3] = [
    include_bytes!("../../../assets/fonts/SourceSans3.ttf"),
    include_bytes!("../../../assets/fonts/Besley.ttf"),
    include_bytes!("../../../assets/fonts/Besley-Italic.ttf"),
];

/// How round the corners of a panel and of a button are, and how wide their edges.
pub const PANEL_CORNER: f32 = 5.0;
pub const CORNER: f32 = 3.0;
pub const EDGE: f32 = 1.0;

/// The pictures the interface is drawn with, where they are to be had: a strip of
/// pictograms for the toolbar and the emblem over the game's name. They are read from
/// the assets folder, and the game runs as well without them, in words alone.
#[derive(Resource, Default)]
pub struct Art {
    pictograms: Option<Handle<Image>>,
    emblem: Option<Handle<Image>>,
}

/// Where the pictures are, in the assets folder, and how they are made up: the strip is
/// one row of squares of [`CELL`] points, in the order of [`Glyph`]
/// (`tools/ui/slice_icons.py` cuts it); the emblem is so many times as wide as high.
const PICTOGRAMS: &str = "ui/icons.png";
const EMBLEM: &str = "ui/emblem.png";
const CELL: f32 = 64.0;
const EMBLEM_SHAPE: f32 = 1532.0 / 456.0;

/// A pictogram, by its place in the strip.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Glyph {
    Track,
    Station,
    Tip,
    Works,
    Engine,
    Platform,
    Chart,
    Bank,
    Coins,
    Scroll,
    Paper,
    Factory,
    Town,
    Plot,
    Map,
    Key,
    Cog,
    #[expect(dead_code, reason = "in the strip, and waiting for a button")]
    Signal,
}

impl Art {
    /// A pictogram so many points square, in a colour, or nothing if there is no strip.
    pub fn pictogram(&self, glyph: Glyph, size: f32, colour: Color) -> Option<impl Bundle + use<>> {
        let image = self.pictograms.clone()?;
        let left = glyph as u8 as f32 * CELL;
        Some((
            ImageNode { image, color: colour, rect: Some(Rect::new(left, 0.0, left + CELL, CELL)), ..default() },
            Node { width: px(size), height: px(size), flex_shrink: 0.0, ..default() },
            Pickable::IGNORE,
        ))
    }

    /// The emblem so many points wide, or nothing if there is none.
    pub fn emblem(&self, width: f32) -> Option<impl Bundle + use<>> {
        let image = self.emblem.clone()?;
        Some((
            ImageNode::new(image),
            Node { width: px(width), height: px((width / EMBLEM_SHAPE).round()), flex_shrink: 0.0, ..default() },
            Pickable::IGNORE,
        ))
    }
}

/// Keeps the typefaces for as long as the program runs.
#[derive(Resource)]
struct Faces(#[expect(dead_code, reason = "held so that the faces are not let go")] Vec<Handle<Font>>);

/// Puts the typefaces where words can be set in them.
pub fn plugin(app: &mut App) {
    let mut fonts = app.world_mut().resource_mut::<Assets<Font>>();
    let mut faces = FACES.iter().map(|bytes| Font::from_bytes(bytes.to_vec()));
    // The first stands in for the engine's own face, which every word is set in unless
    // it says otherwise.
    if let Some(words) = faces.next() {
        let _ = fonts.insert(AssetId::default(), words);
    }
    let kept = faces.map(|face| fonts.add(face)).collect();
    app.insert_resource(Faces(kept));
    // A picture that is not there is not asked for, so that nothing complains of it.
    let folder = logistically_assets::assets_dir();
    let server = app.world().resource::<AssetServer>();
    let had = |path: &'static str| folder.join(path).is_file().then(|| server.load(path));
    let art = Art { pictograms: had(PICTOGRAMS), emblem: had(EMBLEM) };
    app.insert_resource(art);
    app.add_systems(Update, soften);
}

/// How many times each picture is halved. A pictogram is drawn at about a quarter of its
/// size and the emblem at a fifth or less, and either is ragged if only some of its
/// points are looked at.
const HALVINGS: u32 = 3;

/// Gives the pictures smaller copies of themselves, once they are there, for the
/// graphics card to draw from.
fn soften(mut events: MessageReader<AssetEvent<Image>>, art: Res<Art>, mut images: ResMut<Assets<Image>>) {
    for event in events.read() {
        let AssetEvent::Added { id } = event else { continue };
        let ours = [&art.pictograms, &art.emblem].into_iter().flatten().any(|picture| picture.id() == *id);
        if let Some(mut image) = images.get_mut(*id).filter(|_| ours) {
            halve(&mut image, HALVINGS);
        }
    }
}

/// Adds so many smaller copies to a picture of four bytes a point. Colour is weighed by
/// how solid each point is, so that the clear ground round a shape does not darken its rim.
fn halve(image: &mut Image, times: u32) {
    let (wide, high) = (image.width() as usize, image.height() as usize);
    let Some(data) = image.data.as_mut().filter(|data| data.len() == wide * high * 4) else { return };
    let (mut from, mut wide, mut high) = (0, wide, high);
    for _ in 0..times {
        let next = data.len();
        for y in 0..high / 2 {
            for x in 0..wide / 2 {
                let at = |x: usize, y: usize, channel: usize| u32::from(data[from + (y * wide + x) * 4 + channel]);
                let four = [(2 * x, 2 * y), (2 * x + 1, 2 * y), (2 * x, 2 * y + 1), (2 * x + 1, 2 * y + 1)];
                let solid: u32 = four.iter().map(|&(x, y)| at(x, y, 3)).sum();
                let mut point = [0; 4];
                for (channel, value) in point.iter_mut().enumerate().take(3) {
                    let weighed: u32 = four.iter().map(|&(x, y)| at(x, y, channel) * at(x, y, 3)).sum();
                    let plain: u32 = four.iter().map(|&(x, y)| at(x, y, channel)).sum();
                    *value = if solid > 0 { (weighed / solid) as u8 } else { (plain / 4) as u8 };
                }
                point[3] = (solid / 4) as u8;
                data.extend_from_slice(&point);
            }
        }
        (from, wide, high) = (next, wide / 2, high / 2);
    }
    image.texture_descriptor.mip_level_count = times + 1;
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor::linear());
}

/// Plain words of a size.
pub fn words(size: f32) -> TextFont {
    TextFont::from_font_size(size)
}

/// Words that should stand out from those beside them.
pub fn strong(size: f32) -> TextFont {
    TextFont::from_font_size(size).with_font_weight(FontWeight::SEMIBOLD)
}

/// The name of a panel, a place or a thing.
pub fn display(size: f32) -> TextFont {
    TextFont::from_font_size(size).with_family(DISPLAY).with_font_weight(FontWeight::SEMIBOLD)
}

/// The game's own name, and little else.
pub fn poster(size: f32) -> TextFont {
    TextFont::from_font_size(size).with_family(DISPLAY).with_font_weight(FontWeight::EXTRA_BOLD)
}

/// Said aside, under a name.
pub fn aside(size: f32) -> TextFont {
    TextFont { style: FontStyle::Italic, ..TextFont::from_font_size(size).with_family(DISPLAY) }
}

/// A caption in small capitals of brass, spaced out: what names a matter or a group of
/// buttons. Give it words already in capitals ([`capitals`]).
pub fn caption(words: &str) -> impl Bundle {
    (
        Text::new(capitals(words)),
        strong(palette::HEAD),
        LetterSpacing::Px(1.2),
        TextColor(palette::BRASS),
        TextLayout::no_wrap(),
        Pickable::IGNORE,
    )
}

pub fn capitals(words: &str) -> String {
    words.to_uppercase()
}

/// The look of a panel: put it on a `Node` made with [`panel_node`].
pub fn panel() -> impl Bundle {
    (
        BackgroundColor(palette::SOLID),
        BorderColor::all(palette::EDGE),
        BoxShadow::new(Color::srgba(0.0, 0.0, 0.0, 0.45), px(0), px(3), px(0), px(10)),
    )
}

/// The padding, edge and corners panels share.
pub fn panel_node(extra: Node) -> Node {
    Node {
        padding: UiRect::axes(px(14), px(11)),
        border: UiRect::all(px(EDGE)),
        border_radius: BorderRadius::all(px(PANEL_CORNER)),
        ..extra
    }
}

/// The box of a button, with so much room round its words.
pub fn button_node(across: f32, down: f32) -> Node {
    Node {
        padding: UiRect::axes(px(across), px(down)),
        border: UiRect::all(px(EDGE)),
        border_radius: BorderRadius::all(px(CORNER)),
        align_items: AlignItems::Center,
        justify_content: JustifyContent::Center,
        flex_shrink: 0.0,
        ..default()
    }
}

/// A bed that buttons of one kind lie in side by side, so that they read as one thing
/// with several settings.
pub fn bed() -> impl Bundle {
    (
        Node {
            padding: UiRect::all(px(2)),
            column_gap: px(2),
            row_gap: px(2),
            flex_wrap: FlexWrap::Wrap,
            align_items: AlignItems::Center,
            border: UiRect::all(px(EDGE)),
            border_radius: BorderRadius::all(px(CORNER + 2.0)),
            ..default()
        },
        BackgroundColor(palette::WELL),
        BorderColor::all(palette::RULE),
    )
}

/// A key of the keyboard, as it is drawn beside what it does.
pub fn keycap(key: &str) -> impl Bundle {
    (
        Node {
            padding: UiRect::axes(px(5), px(0)),
            min_width: px(18),
            justify_content: JustifyContent::Center,
            border: UiRect::new(px(1), px(1), px(1), px(2)),
            border_radius: BorderRadius::all(px(CORNER)),
            flex_shrink: 0.0,
            ..default()
        },
        BackgroundColor(palette::WELL),
        BorderColor::all(palette::BUTTON_EDGE),
        Pickable::IGNORE,
        children![(
            Text::new(key),
            strong(palette::TINY),
            TextColor(palette::QUIET),
            TextLayout::no_wrap(),
            Pickable::IGNORE,
        )],
    )
}

/// A rule across a panel, under its name: a thick line of brass and a thin one, as in a
/// ledger.
pub fn double_rule() -> impl Bundle {
    (
        Node {
            width: percent(100),
            height: px(5),
            border: UiRect::vertical(px(1)).with_top(px(2)),
            flex_shrink: 0.0,
            ..default()
        },
        BorderColor::all(palette::EDGE),
        Pickable::IGNORE,
    )
}

/// A hairline that takes what room is left on its line. It is drawn as an edge: a box one
/// point high is rounded away to nothing when the interface is drawn small.
pub fn hairline() -> impl Bundle {
    (
        Node {
            flex_grow: 1.0,
            flex_basis: px(0),
            min_width: px(8),
            height: px(2),
            border: UiRect::top(px(EDGE)),
            ..default()
        },
        BorderColor::all(palette::RULE),
        Pickable::IGNORE,
    )
}

/// A rule down between two groups in a bar.
pub fn divider() -> impl Bundle {
    (
        Node {
            width: px(2),
            border: UiRect::left(px(EDGE)),
            align_self: AlignSelf::Stretch,
            margin: UiRect::horizontal(px(4)).with_right(px(3)),
            flex_shrink: 0.0,
            ..default()
        },
        BorderColor::all(palette::RULE),
        Pickable::IGNORE,
    )
}
