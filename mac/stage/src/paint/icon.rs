//! The app's icon, for picture files: a tile of dark glass, and the dart in it
//! with the light that it leaves behind.

use freefall_system::{Point, Rect};
use objc2::rc::Retained;
use objc2_core_foundation::CFRetained;
use objc2_core_graphics::CGPath;
use objc2_quartz_core::{CAGradientLayer, CALayer};

use super::canvas::{Canvas, cut, shade};
use super::outline::Outline;
use super::place::{laid, point, rect, turned};
use crate::brand::LIGHT;
use crate::colour::Colour;
use crate::dart::{SIDE, dart, mark, needle};
use crate::geometry::{Size, moved};
use crate::theme::{BLACK, Glow, WHITE};

/// As Apple's template has it: a tile, with room for its shadow.
pub(crate) const ICON: Size = Size::new(1024.0, 1024.0);
const TILE: Rect = Rect::new(100.0, 100.0, 824.0, 824.0);
const ROUND: f64 = 185.4;
/// The square that the dart is drawn in, on the tile: a small icon has more of
/// it. What is in the middle of the tile, in the dart's own square.
const DART: f64 = 640.0;
const SMALL_DART: f64 = 740.0;
const HEART: Point = Point::new(14.3, 14.3);

/// `is_small`: there are so few pixels that only what matters most is drawn.
pub(crate) fn icon(canvas: Canvas, is_small: bool) -> Retained<CALayer> {
    // A picture counts from its bottom.
    let (whole, icon) = (sheet(canvas), sheet(canvas));
    icon.setGeometryFlipped(true);
    whole.addSublayer(&icon);

    let shape = tile(TILE);
    let ground = canvas.fill(&shape, Colour::hex(0x0B0D1A));
    shade(&ground, Glow::new(BLACK.faded(0.34), 14.0, 12.0));
    icon.addSublayer(&ground);
    let glass = sheet(canvas);
    cut(&glass, &canvas.fill(&shape, WHITE));
    for light in sky(canvas) {
        glass.addSublayer(&light);
    }
    if is_small {
        icon.addSublayer(&glass);
        icon.addSublayer(&small_figure(canvas));
        return whole;
    }
    glass.addSublayer(&trail(canvas));
    icon.addSublayer(&glass);
    icon.addSublayer(&figure(canvas));
    // The light on its edge comes from above.
    let shares = [0.60, 0.14, 0.05, 0.24].map(|share| WHITE.faded(share));
    let rim = canvas.gradient(TILE, &shares, (0.5, 0.0), (0.5, 1.0));
    let line = tile(moved(TILE, -TILE.x, -TILE.y).grown(-2.5));
    cut(&rim, &canvas.stroke(&line, WHITE, 5.0));
    icon.addSublayer(&rim);
    whole
}

fn sheet(canvas: Canvas) -> Retained<CALayer> {
    let sheet = canvas.group();
    sheet.setFrame(rect(ICON.at(0.0, 0.0)));
    sheet
}

/// Night, with the light of the dart in it.
fn sky(canvas: Canvas) -> Vec<Retained<CAGradientLayer>> {
    let night = [0x20245C, 0x12143A, 0x06070F].map(Colour::hex);
    let glow = |(x, y): (f64, f64), wide: f64, ink: u32, share: f64| {
        let fades = [1.0, 0.62, 0.2, 0.0].map(|part| Colour::hex(ink).faded(share * part));
        let middle = TILE.center().moved(x, y);
        canvas.radial(Size::new(wide, wide).around(middle), &fades)
    };
    vec![
        canvas.gradient(TILE, &night, (0.5, 0.0), (0.5, 1.0)),
        glow((330.0, 330.0), 900.0, 0xE04FC0, 0.62),
        glow((150.0, 170.0), 1050.0, 0x5B2BFF, 0.80),
        glow((-90.0, -80.0), 900.0, 0x2F62FF, 0.75),
        glow((-215.0, -215.0), 480.0, 0x35C8FF, 0.50),
    ]
}

/// The dart's own places on the tile.
struct Placed {
    scale: f64,
    square: Rect,
}

impl Placed {
    fn new(side: f64) -> Placed {
        let scale = side / SIDE;
        let at = TILE.center().moved(-HEART.x * scale, -HEART.y * scale);
        Placed {
            scale,
            square: Rect::new(at.x, at.y, side, side),
        }
    }

    fn place(&self, path: &CGPath) -> CFRetained<CGPath> {
        let at = Point::new(self.square.x, self.square.y);
        laid(path, Point::default(), at, 0.0, self.scale)
    }

    fn along(&self, canvas: Canvas, colours: &[Colour]) -> Retained<CAGradientLayer> {
        canvas.gradient(self.square, colours, (0.1, 0.1), (0.85, 0.85))
    }
}

/// It is folded along its light: the wing above gets more of it.
fn figure(canvas: Canvas) -> Retained<CALayer> {
    let placed = Placed::new(DART);
    let (dart, needle) = (placed.place(&dart()), placed.place(&needle()));
    let light = LIGHT.map(Colour::hex);
    let within = |path: &CGPath, parts: &[&CALayer]| {
        let group = sheet(canvas);
        for part in parts {
            group.addSublayer(part);
        }
        cut(&group, &canvas.fill(path, WHITE));
        group
    };
    let figure = canvas.group();
    for glow in [
        Glow::new(BLACK.faded(0.42), 26.0, 24.0),
        Glow::new(Colour::hex(0x3FA2FF).faded(0.75), 50.0, 0.0),
    ] {
        let cast = canvas.fill(&dart, light[2]);
        shade(&cast, glow);
        figure.addSublayer(&cast);
    }
    let Rect { x, y, w, .. } = placed.square;
    let corner = |x_: f64, y_: f64| Point::new(x + x_ * w, y + y_ * w);
    let below = Outline::new()
        .start(corner(0.0, 0.0))
        .line(corner(0.0, 1.0))
        .line(corner(1.0, 1.0))
        .close();
    let fold = canvas.fill(below.path(), Colour::hex(0x1A12A0).faded(0.20));
    // Half of this line is outside, and not seen.
    let rim = canvas.gradient(
        placed.square,
        &[WHITE.faded(0.95), WHITE.faded(0.10)],
        (0.5, 0.0),
        (0.5, 1.0),
    );
    let line = laid(
        &crate::dart::dart(),
        Point::default(),
        Point::default(),
        0.0,
        placed.scale,
    );
    cut(&rim, &canvas.stroke(&line, WHITE, placed.scale * 0.62));
    figure.addSublayer(&within(&dart, &[&placed.along(canvas, &light), &fold, &rim]));

    let ray = placed.along(canvas, &[WHITE, WHITE, WHITE, WHITE, light[4].faded(0.85)]);
    let shines = canvas.group();
    shade(&shines, Glow::new(WHITE.faded(0.80), 18.0, 0.0));
    shines.addSublayer(&within(&needle, &[&ray]));
    figure.addSublayer(&shines);
    figure
}

fn small_figure(canvas: Canvas) -> Retained<CALayer> {
    let placed = Placed::new(SMALL_DART);
    let bright = [0xFFFFFF, 0xDDF7FF, 0x9FD9FF, 0xA79BFF].map(Colour::hex);
    let figure = placed.along(canvas, &bright);
    let mark = laid(&mark(), Point::default(), Point::default(), 0.0, placed.scale);
    cut(&figure, &canvas.fill(&mark, WHITE));
    figure.into_super()
}

/// Where it comes from.
fn trail(canvas: Canvas) -> Retained<CALayer> {
    let long = Size::new(660.0, 120.0);
    let shares = [
        (0xFFFFFF, 0.0),
        (0xFFFFFF, 0.70),
        (0x9FC4FF, 0.55),
        (0xB08CFF, 0.34),
        (0xF07BD6, 0.0),
    ];
    let colours = shares.map(|(ink, share)| Colour::hex(ink).faded(share));
    let streak = canvas.gradient(long.at(0.0, 0.0), &colours, (0.0, 0.5), (1.0, 0.5));
    let soft = [0.0, 0.06, 0.26, 1.0, 0.26, 0.06, 0.0].map(|share| WHITE.faded(share));
    cut(
        &streak,
        &canvas.gradient(long.at(0.0, 0.0), &soft, (0.5, 0.0), (0.5, 1.0)),
    );
    streak.setPosition(point(TILE.center().moved(265.0, 265.0)));
    streak.setAffineTransform(turned(45.0));
    streak.into_super()
}

/// A square whose corners begin softly, as those of Apple's icons do.
fn tile(area: Rect) -> CFRetained<CGPath> {
    const CORNER: [[(f64, f64); 3]; 3] = [
        [(1.0885, 0.0), (0.8684, 0.0), (0.6315, 0.0749)],
        [(0.3728, 0.1691), (0.1691, 0.3728), (0.0749, 0.6315)],
        [(0.0, 0.8684), (0.0, 1.0885), (0.0, 1.5287)],
    ];
    const BEGINS: (f64, f64) = (1.5287, 0.0);
    // From the top right one on, each a quarter of a turn farther.
    let place = |quarter: usize, (x, y): (f64, f64)| {
        let (x, y) = (area.w / 2.0 - x * ROUND, y * ROUND - area.w / 2.0);
        let (x, y) = [(x, y), (-y, x), (-x, -y), (y, -x)][quarter];
        area.center().moved(x, y)
    };
    let start = Outline::new().start(place(0, BEGINS));
    let all = (0..4).fold(start, |line, quarter| {
        let line = line.line(place(quarter, BEGINS));
        CORNER
            .iter()
            .fold(line, |line, piece| line.curve(piece.map(|at| place(quarter, at))))
    });
    CGPath::new_copy(Some(all.close().path())).expect("a path can be copied")
}
