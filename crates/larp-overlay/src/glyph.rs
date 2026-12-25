//! Moonshine's own letters for the systems it plays as, cut from half moons.
//! The same shapes as the launcher's `glyphs.ts`, on a 120 unit square.

use crate::canvas::Canvas;
use crate::geometry::{Point, Rect};
use crate::theme::Rgb;

/// Which quarter turns an arc takes: a half circle that bulges this way.
#[derive(Clone, Copy)]
enum Bulge {
    Up,
    Left,
    Right,
}

enum Step {
    To(f32, f32),
    /// Half a circle around a point.
    Half(f32, f32, f32, Bulge),
}

use Bulge::{Left, Right, Up};
use Step::{Half, To};

const MOON: &[Step] = &[Half(93.0, 27.0, 19.0, Right), Half(93.0, 27.0, 19.0, Left)];

fn five(x: f32) -> [Vec<Step>; 2] {
    [
        vec![To(x, 8.0), To(x + 58.0, 8.0), To(x + 58.0, 30.0), To(x + 22.0, 30.0), To(x + 22.0, 50.0), To(x, 50.0)],
        vec![To(x, 54.0), Half(x + 29.0, 83.0, 29.0, Right), To(x, 112.0)],
    ]
}

fn dome(x: f32) -> Vec<Step> {
    vec![To(x, 104.0), Half(x + 26.0, 58.0, 26.0, Up), To(x + 52.0, 104.0)]
}

/// The letter of `system` in `rect`. PC, and anything unknown, is the mark.
pub fn glyph(canvas: &mut Canvas, system: &str, rect: Rect, colour: Rgb) {
    let shapes: Vec<Vec<Step>> = match system {
        "Series S" => vec![
            vec![To(88.0, 60.0), To(60.0, 60.0), Half(60.0, 34.0, 26.0, Left), To(88.0, 8.0)],
            vec![To(32.0, 60.0), Half(60.0, 86.0, 26.0, Right), To(32.0, 112.0)],
        ],
        "Series X" => vec![vec![Half(8.0, 60.0, 52.0, Right)], vec![Half(112.0, 60.0, 52.0, Left)]],
        "PS5" => five(30.0).into(),
        "PS5 Pro" => {
            let mut shapes: Vec<_> = five(14.0).into();
            shapes.push(MOON.iter().map(|s| match *s { To(x, y) => To(x, y), Half(x, y, r, b) => Half(x, y, r, b) }).collect());
            shapes
        }
        _ => vec![dome(6.0), dome(62.0)],
    };
    let scale = rect.width.min(rect.height) / 120.0;
    let left = rect.center().x - 60.0 * scale;
    let top = rect.center().y - 60.0 * scale;
    for shape in shapes {
        let mut points = Vec::new();
        for step in shape {
            match step {
                To(x, y) => points.push((x, y)),
                Half(x, y, r, bulge) => half(&mut points, x, y, r, bulge),
            }
        }
        let points: Vec<_> = points.into_iter().map(|(x, y)| Point::new(left + x * scale, top + y * scale)).collect();
        canvas.polygon(&points, colour);
    }
}

fn half(points: &mut Vec<(f32, f32)>, x: f32, y: f32, r: f32, bulge: Bulge) {
    const STEPS: usize = 32;
    // Right runs from the top down, left from the bottom up, up from left to right.
    let from = match bulge { Right => -90.0f32, Left => 90.0, Up => 180.0 };
    for i in 0..=STEPS {
        let angle = (from + 180.0 * i as f32 / STEPS as f32).to_radians();
        points.push((x + r * angle.cos(), y + r * angle.sin()));
    }
}

/// A half moon that rises from the foot of `rect`: a tab of the menu's dock.
pub fn rising(canvas: &mut Canvas, rect: Rect, colour: Rgb) {
    let r = (rect.width / 2.0).min(rect.height);
    // Flattened, so that a wide tab still reads as one.
    let rise = r.min(rect.height * 0.62);
    const STEPS: usize = 48;
    let mut points = vec![Point::new(rect.x, rect.bottom())];
    for i in 0..=STEPS {
        let angle = std::f32::consts::PI * i as f32 / STEPS as f32;
        // Between a circle and a square, for room at the sides.
        let bend = |v: f32| v.signum() * v.abs().powf(0.62);
        points.push(Point::new(
            rect.center().x - rect.width / 2.0 * bend(angle.cos()),
            rect.y + rise - rise * bend(angle.sin()),
        ));
    }
    points.push(Point::new(rect.right(), rect.bottom()));
    canvas.polygon(&points, colour);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Size, Theme};

    #[test]
    fn every_system_has_its_own_letter_inside_its_square() {
        let theme = Theme::EMBER;
        let mut seen = Vec::new();
        for system in ["Series S", "Series X", "PS5", "PS5 Pro", "PC"] {
            let mut canvas = Canvas::new(Size::new(80.0, 80.0), 1.0, theme.bg);
            glyph(&mut canvas, system, Rect::new(10.0, 10.0, 60.0, 60.0), theme.fg);
            let picture = canvas.finish(0.0);
            for (i, pixel) in picture.pixels.iter().enumerate() {
                let (x, y) = (i % 80, i / 80);
                assert!((10..70).contains(&x) && (10..70).contains(&y) || *pixel == theme.bg.0, "{system} {x} {y}");
            }
            assert!(!seen.contains(&picture.pixels), "{system}");
            seen.push(picture.pixels);
        }
    }
}
