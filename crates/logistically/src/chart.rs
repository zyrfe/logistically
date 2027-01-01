//! Charts of the company's months: lines for how much there was, bars for how much came
//! and went. The plot is painted into a picture the size of its box, as the line diagram
//! is; the figures up the side, the months along the foot and the key are pieces of
//! interface round it. While the pointer is over a chart, its key gives the figures of the
//! month under it, and otherwise those of the latest.
use crate::{
    diagram::Canvas,
    palette, theme,
    ui::plain,
};
use bevy::{
    asset::RenderAssetUsages,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
    ui::{RelativeCursorPosition, UiSystems},
};

/// Room for the plot, for the figures beside it and for the months under it, in points.
const HIGH: f32 = 100.0;
const FIGURES: f32 = 64.0;
const MONTHS: f32 = 18.0;
/// The plot's ground is [`palette::WELL`]: darker than [`palette::CHART`], on which the
/// colours of the series were checked, so that each stands out from it a little more.
const GROUND: [f32; 3] = [0.035, 0.052, 0.045];
const GRID: [f32; 3] = [0.115, 0.150, 0.132];
const ZERO: [f32; 3] = [0.45, 0.48, 0.44];
const POINTED: [f32; 3] = [0.82, 0.68, 0.38];
/// The widest a bar gets, and the space between two that touch.
const BAR: f32 = 22.0;
const BETWEEN: f32 = 2.0;
/// Lines across the plot, about.
const LINES: f64 = 4.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Lines,
    Bars,
}

/// What a figure is of, for writing it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Of {
    Money,
    Tonnes,
    People,
}

impl Of {
    fn write(self, value: f64) -> String {
        match self {
            Of::Money => crate::format::money(value),
            Of::Tonnes => format!("{} t", crate::format::count(value)),
            Of::People => crate::format::count(value),
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Series {
    pub name: &'static str,
    /// Its place in [`palette::SERIES`], the same wherever it is drawn.
    pub colour: usize,
    pub values: Vec<f64>,
}

#[derive(Component, Clone, PartialEq, Debug)]
pub struct Chart {
    pub title: &'static str,
    pub kind: Kind,
    pub of: Of,
    /// The name of each month, or whatever the values go along.
    pub names: Vec<String>,
    pub series: Vec<Series>,
}

#[derive(Component)]
struct Parts {
    picture: Entity,
    labels: Entity,
    key: Entity,
}

/// What a chart was last painted from: the size, and the place pointed at.
#[derive(Component, Default)]
struct Painted {
    size: Vec2,
    pointed: Option<usize>,
}

pub struct ChartPlugin;

impl Plugin for ChartPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(PostUpdate, paint.after(UiSystems::Layout));
    }
}

/// Makes a chart's pieces in an entity that has none.
pub fn spawn(commands: &mut Commands, entity: Entity, chart: &Chart) {
    commands.entity(entity).insert((
        chart.clone(),
        Painted::default(),
        Node { flex_direction: FlexDirection::Column, row_gap: px(5), width: percent(100), flex_shrink: 0.0, ..default() },
    ));
    let top = commands
        .spawn((
            Node {
                width: percent(100),
                margin: UiRect::top(px(6)),
                column_gap: px(10),
                align_items: AlignItems::Center,
                ..default()
            },
            ChildOf(entity),
        ))
        .id();
    commands.spawn((theme::caption(chart.title), ChildOf(top)));
    commands.spawn((theme::hairline(), ChildOf(top)));
    let key = commands
        .spawn((
            Node {
                column_gap: px(16),
                row_gap: px(2),
                flex_wrap: FlexWrap::Wrap,
                align_items: AlignItems::Center,
                margin: UiRect::left(px(FIGURES)),
                ..default()
            },
            ChildOf(entity),
        ))
        .id();
    let plot = commands
        .spawn((
            Node {
                height: px(HIGH),
                margin: UiRect::new(px(FIGURES), px(8), px(4), px(MONTHS)),
                flex_shrink: 0.0,
                ..default()
            },
            ChildOf(entity),
        ))
        .id();
    let whole = || Node { position_type: PositionType::Absolute, width: percent(100), height: percent(100), ..default() };
    let picture =
        commands.spawn((ImageNode::default(), RelativeCursorPosition::default(), whole(), ChildOf(plot))).id();
    let labels = commands.spawn((whole(), Pickable::IGNORE, ChildOf(plot))).id();
    commands.entity(entity).insert(Parts { picture, labels, key });
}

/// A round step that goes about `lines` times into a range.
fn step_for(range: f64) -> f64 {
    let rough = (range / LINES).max(1e-9);
    let ten = 10f64.powf(rough.log10().floor());
    let step = [1.0, 2.0, 2.5, 5.0, 10.0].into_iter().find(|m| m * ten >= rough * 0.999).unwrap_or(10.0) * ten;
    step.max(1.0)
}

/// The least and most the plot shows, both on a line, with nothing always in sight.
fn range_of(chart: &Chart) -> (f64, f64, f64) {
    let all = || chart.series.iter().flat_map(|s| s.values.iter().copied());
    let (least, most) = (all().fold(0.0, f64::min), all().fold(0.0, f64::max));
    let step = step_for((most - least).max(1.0));
    let (from, to) = ((least / step).floor() * step, (most / step).ceil() * step);
    (from, if to > from { to } else { from + step }, step)
}

fn paint(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    mut charts: Query<(Ref<Chart>, &Parts, &mut Painted)>,
    mut pictures: Query<(&mut ImageNode, &ComputedNode, &RelativeCursorPosition)>,
) {
    for (chart, parts, mut painted) in &mut charts {
        let Ok((mut picture, node, cursor)) = pictures.get_mut(parts.picture) else { continue };
        let count = chart.names.len();
        if node.size.min_element() < 2.0 || count == 0 {
            continue;
        }
        let pointed = cursor
            .normalized
            .filter(|_| cursor.cursor_over)
            .map(|at| (((at.x + 0.5) * count as f32) as usize).min(count - 1));
        if !chart.is_changed() && painted.size == node.size && painted.pointed == pointed {
            continue;
        }
        let first = painted.size == Vec2::ZERO;
        *painted = Painted { size: node.size, pointed };
        let scale = 1.0 / node.inverse_scale_factor.max(0.01);
        let canvas = plot(&chart, node.size, scale, pointed);
        let size = Extent3d { width: canvas.width as u32, height: canvas.height as u32, depth_or_array_layers: 1 };
        let fresh = Image::new(
            size,
            TextureDimension::D2,
            canvas.pixels,
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::RENDER_WORLD | RenderAssetUsages::MAIN_WORLD,
        );
        if first {
            picture.image = images.add(fresh);
        } else if let Some(mut old) = images.get_mut(&picture.image) {
            *old = fresh;
        }
        write(&mut commands, &chart, parts, node.size.x / scale, pointed);
    }
}

/// Where the middle of a month falls, and how much room each has.
fn slot(count: usize, wide: f32, at: usize) -> (f32, f32) {
    let each = wide / count as f32;
    ((at as f32 + 0.5) * each, each)
}

fn plot(chart: &Chart, size: Vec2, scale: f32, pointed: Option<usize>) -> Canvas {
    let mut canvas = Canvas::new(size.x.round() as usize, size.y.round() as usize, GROUND);
    canvas.scale = scale;
    let (from, to, step) = range_of(chart);
    let y = |value: f64| ((to - value) / (to - from)) as f32 * (size.y - scale);
    let hair = scale.max(1.0);
    let mut line = from;
    while line <= to + step * 0.01 {
        canvas.block(Vec2::new(0.0, y(line)), Vec2::new(size.x, y(line) + hair), GRID, 1.0);
        line += step;
    }
    // Bars stand on the line for nothing, and lines run over it.
    let zero = |canvas: &mut Canvas| canvas.block(Vec2::new(0.0, y(0.0)), Vec2::new(size.x, y(0.0) + hair), ZERO, 1.0);
    if chart.kind == Kind::Lines {
        zero(&mut canvas);
    }
    let count = chart.names.len();
    if let Some(at) = pointed {
        let (x, _) = slot(count, size.x, at);
        canvas.block(Vec2::new(x, 0.0), Vec2::new(x + hair, size.y), POINTED, 1.0);
    }
    for (i, series) in chart.series.iter().enumerate() {
        let colour = palette::SERIES[series.colour % palette::SERIES.len()];
        match chart.kind {
            Kind::Bars => {
                let n = chart.series.len() as f32;
                for (at, value) in series.values.iter().enumerate() {
                    let (middle, each) = slot(count, size.x, at);
                    let wide = (each * 0.75 / n).min(BAR * scale).max(1.0);
                    let left = middle + (i as f32 - n / 2.0) * wide;
                    let (top, bottom) = (y(value.max(0.0)), y(value.min(0.0)));
                    canvas.block(Vec2::new(left, top), Vec2::new(left + wide - BETWEEN * scale, bottom), colour, 1.0);
                }
            }
            Kind::Lines => {
                let points: Vec<Vec2> =
                    series.values.iter().enumerate().map(|(at, v)| Vec2::new(slot(count, size.x, at).0, y(*v))).collect();
                canvas.path(&points, 2.0 * scale, colour, None);
                // A mark on each month while there is room, and always on the last.
                let every = slot(count, size.x, 0).1 > 18.0 * scale;
                for point in points.iter().enumerate().filter(|(i, _)| every || i + 1 == points.len()).map(|(_, p)| *p) {
                    let half = Vec2::splat(3.0 * scale);
                    canvas.path(&[point - half * 0.01, point + half * 0.01], 6.0 * scale, colour, None);
                }
            }
        }
    }
    if chart.kind == Kind::Bars {
        zero(&mut canvas);
    }
    canvas
}

fn write(commands: &mut Commands, chart: &Chart, parts: &Parts, wide: f32, pointed: Option<usize>) {
    let label = |text: String, colour: Color| {
        (
            Text::new(plain(&text)),
            // What is read off a chart stands out from what names it.
            if colour == palette::PAPER { theme::strong(palette::TINY) } else { theme::words(palette::TINY) },
            TextColor(colour),
            TextLayout::no_wrap(),
            Pickable::IGNORE,
        )
    };
    commands.entity(parts.labels).despawn_children();
    commands.entity(parts.key).despawn_children();
    let (from, to, step) = range_of(chart);
    let mut line = from;
    while line <= to + step * 0.01 {
        commands.spawn((
            Node {
                position_type: PositionType::Absolute,
                right: percent(100),
                top: percent(100.0 * ((to - line) / (to - from)) as f32),
                height: px(0),
                align_items: AlignItems::Center,
                padding: UiRect::right(px(8)),
                ..default()
            },
            Pickable::IGNORE,
            ChildOf(parts.labels),
            children![label(chart.of.write(line), palette::QUIET)],
        ));
        line += step;
    }
    let count = chart.names.len();
    let each = slot(count, wide, 0).1;
    // The last may be "Apr 1873 so far", which would run off the end.
    let short = |name: &String| name.trim_end_matches(" so far").to_string();
    let longest = chart.names.iter().map(|n| short(n).chars().count()).max().unwrap_or(1) as f32;
    let every = ((longest + 2.0) * palette::TINY * palette::LETTER / each).ceil().max(1.0) as usize;
    // Counted back from the latest, which is the one most looked at.
    for (at, name) in chart.names.iter().enumerate().filter(|(at, _)| (count - 1 - at).is_multiple_of(every)) {
        commands.spawn((
            Node {
                position_type: PositionType::Absolute,
                left: px(slot(count, wide, at).0),
                top: percent(100),
                width: px(0),
                justify_content: JustifyContent::Center,
                padding: UiRect::top(px(4)),
                ..default()
            },
            Pickable::IGNORE,
            ChildOf(parts.labels),
            children![label(short(name), palette::QUIET)],
        ));
    }
    let at = pointed.unwrap_or(count - 1);
    commands.spawn((label(chart.names[at].clone(), palette::QUIET), ChildOf(parts.key)));
    for series in &chart.series {
        let entry = commands
            .spawn((Node { column_gap: px(6), align_items: AlignItems::Center, ..default() }, ChildOf(parts.key)))
            .id();
        let [r, g, b] = palette::SERIES[series.colour % palette::SERIES.len()];
        commands.spawn((
            Node { width: px(12), height: px(if chart.kind == Kind::Lines { 3 } else { 10 }), ..default() },
            BackgroundColor(Color::srgb(r, g, b)),
            ChildOf(entry),
        ));
        let value = series.values.get(at).copied().unwrap_or(0.0);
        commands.spawn((label(series.name.to_string(), palette::QUIET), ChildOf(entry)));
        commands.spawn((label(chart.of.write(value), palette::PAPER), ChildOf(entry)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chart(values: Vec<f64>) -> Chart {
        Chart {
            title: "Cash",
            kind: Kind::Bars,
            of: Of::Money,
            names: values.iter().map(|v| v.to_string()).collect(),
            series: vec![Series { name: "Cash", colour: 0, values }],
        }
    }

    #[test]
    fn the_lines_across_a_chart_are_at_round_figures_and_take_in_everything() {
        assert_eq!(range_of(&chart(vec![12.0, 87.0])), (0.0, 100.0, 25.0));
        let (from, to, step) = range_of(&chart(vec![-3_100.0, 9_000.0]));
        assert!(from <= -3_100.0 && to >= 9_000.0 && (from / step).fract() == 0.0, "{from} {to} {step}");
        let (from, to, _) = range_of(&chart(vec![0.0]));
        assert!(to > from, "a chart of nothing still has a height");
    }

    #[test]
    fn a_bar_stands_on_nothing_and_a_loss_hangs_from_it() {
        let canvas = plot(&chart(vec![100.0, -100.0]), Vec2::new(200.0, 101.0), 1.0, None);
        let blue = |x: usize, y: usize| canvas.pixels[(y * canvas.width + x) * 4 + 2] > 150;
        assert!(blue(50, 25) && !blue(50, 75), "the first is above the line");
        assert!(!blue(150, 25) && blue(150, 75), "the second below it");
    }
}
