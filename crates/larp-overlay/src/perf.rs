//! The F9 counter: the frame rate and its 1% low, on one line. Each figure
//! has the room its widest value needs, so nothing shifts as it moves.

use crate::canvas::{Canvas, Picture};
use crate::geometry::{Point, Rect, Size};
use crate::text::{self, Face, TextStyle, measure};
use crate::theme::Theme;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct PerfView {
    /// Frames a second on the screen, over the last second.
    pub fps: Option<f32>,
    /// The last minute's slowest hundredth, as a frame time.
    pub low_ms: Option<f32>,
}

const HEIGHT: f32 = 34.0;
const PAD: f32 = 16.0;
const GAP: f32 = 16.0;
const RATE: TextStyle = TextStyle::new(Face::Display, 23.0);
const LOW: TextStyle = TextStyle::new(Face::Display, 18.0);
const UNIT: TextStyle = TextStyle::new(Face::Regular, 13.0);

fn digits(value: Option<f32>) -> String {
    value.filter(|v| v.is_finite()).map_or("-".into(), |v| format!("{:.0}", v.clamp(0.0, 9999.0)))
}

fn room(text: &str, style: TextStyle) -> f32 {
    measure(text, style).max(measure("00", style))
}

impl PerfView {
    fn figures(&self) -> [(String, TextStyle, &'static str); 2] {
        let low = self.low_ms.filter(|ms| *ms > 0.0).map(|ms| 1000.0 / ms);
        [(digits(self.fps), RATE, "FPS"), (digits(low), LOW, "1%")]
    }

    pub fn size(&self) -> Size {
        let width: f32 = self.figures().iter().map(|(value, style, unit)| room(value, *style) + 5.0 + measure(unit, UNIT)).sum();
        Size::new((width + GAP + 2.0 * PAD).ceil(), HEIGHT)
    }

    pub fn draw(&self, theme: &Theme, scale: f32) -> Picture {
        self.draw_with_opacity(theme, scale, 100)
    }

    pub fn draw_with_opacity(&self, t: &Theme, scale: f32, opacity: u32) -> Picture {
        let size = self.size();
        let mut c = Canvas::panel(size, scale, t.bg, opacity);
        let middle = HEIGHT / 2.0;
        let mut x = PAD;
        for (i, (value, style, unit)) in self.figures().into_iter().enumerate() {
            if i > 0 {
                c.fill(Rect::new(x - GAP / 2.0, middle - 7.0, 1.0, 14.0), t.line_strong);
            }
            let end = x + room(&value, style);
            // Both figures and both units stand on one line.
            let y = text::baseline(middle, RATE);
            c.text(Point::new(end - measure(&value, style), y), &value, style, t.fg);
            x = end + 5.0;
            x += c.text(Point::new(x, y), unit, UNIT, t.muted) + GAP;
        }
        c.finish(HEIGHT / 2.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_counter_keeps_its_width_while_figures_change() {
        let size = |fps, low_ms| PerfView { fps, low_ms }.size();
        let base = size(None, None);
        assert_eq!(size(Some(45.0), Some(26.0)), base);
        assert_eq!(size(Some(99.0), Some(11.0)), base);
        assert!(base.width < 200.0);
        for (fps, low) in [(Some(f32::NAN), Some(0.0)), (Some(f32::MAX), Some(f32::INFINITY)), (Some(-1.0), Some(f32::NAN))] {
            let view = PerfView { fps, low_ms: low };
            let picture = view.draw(&Theme::EMBER, 1.3);
            assert_eq!(picture.width, (view.size().width * 1.3).round() as u32);
        }
    }
}
