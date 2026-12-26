//! What shows over the picture: a warning, the limiter bar and the boot screen.

use crate::busy::Busy;
use crate::canvas::{Canvas, Picture};
use crate::geometry::{Point, Rect, Size};
use crate::text::{self, Face, TextStyle};
use crate::theme::Theme;
use crate::{KeyHint, Limiter, glyph, widgets};

#[derive(Debug, Clone, PartialEq)]
pub enum Notice {
    /// Something hurts the frame rate, and what helps.
    Warning { headline: String, detail: String, keys: Vec<KeyHint> },
    /// What limits the frame rate, on one line.
    Limiter(Limiter),
    /// The system coming up: its letter, "Booting Series S", what it is up to
    /// ([`crate::busy`]) and one bar.
    /// `first`: everything is being compiled for this card, which takes long; `left` of it is still to do.
    Boot { system: String, headline: String, busy: Busy, percent: u32, first: bool, left: u64 },
}

impl Notice {
    /// The size with room for a panel at most `most` wide. A warning that
    /// does not fit on its usual width wraps.
    pub fn size(&self, most: f32) -> Size {
        self.layout(most).size
    }

    pub fn draw(&self, theme: &Theme, scale: f32, most: f32) -> Picture {
        self.draw_with_opacity(theme, scale, most, 100)
    }

    pub fn draw_with_opacity(&self, theme: &Theme, scale: f32, most: f32, opacity: u32) -> Picture {
        if let Self::Boot { system, headline, busy, percent, first, left } = self {
            return boot(system, headline, *busy, *percent, *first, *left, theme, scale);
        }
        let layout = self.layout(most);
        let Size { width, height } = layout.size;
        let mut canvas = Canvas::panel(layout.size, scale, theme.bg, opacity);
        canvas.outline(Rect::new(0.0, 0.0, width, height), 10.0, 1.0, theme.line);
        if matches!(self, Self::Warning { .. }) {
            warning_icon(&mut canvas, theme, height);
        }
        for line in layout.lines {
            let colour = match line.tone {
                Tone::Normal => theme.fg,
                Tone::Muted => theme.muted,
                Tone::Warning => theme.warn,
            };
            canvas.text(line.at, &line.text, line.style, colour);
        }
        for (at, hint) in layout.hints {
            widgets::key_hint(&mut canvas, theme, at, hint);
        }
        // One line is a pill, a card has the radius of its icon.
        let corner = if height < 40.0 { height / 2.0 } else { 22.0 };
        canvas.outline(Rect::new(0.0, 0.0, width, height), corner, 1.0, theme.line);
        canvas.finish(corner)
    }

    fn layout(&self, most: f32) -> Layout<'_> {
        let most = most.max(1.0);
        match self {
            Self::Warning { headline, detail, keys } => warning(headline, detail, keys, most),
            Self::Limiter(limit) => limiter(limit, most),
            Self::Boot { .. } => Layout { size: BOOT, ..Layout::default() },
        }
    }
}

#[derive(Clone, Copy)]
enum Tone {
    Normal,
    Muted,
    Warning,
}

struct Line {
    at: Point,
    text: String,
    style: TextStyle,
    tone: Tone,
}

#[derive(Default)]
struct Layout<'a> {
    size: Size,
    lines: Vec<Line>,
    hints: Vec<(Point, &'a KeyHint)>,
}

impl Layout<'_> {
    fn line(&mut self, x: f32, middle: f32, text: String, style: TextStyle, tone: Tone) {
        let at = Point::new(x, text::baseline(middle, style));
        self.lines.push(Line { at, text, style, tone });
    }
}

const ICON_WIDTH: f32 = 58.0;
const BODY: TextStyle = TextStyle::new(Face::Regular, 14.5);

/// An eclipsed moon: a copper ring around a dark face with the mark on it.
fn warning_icon(canvas: &mut Canvas, theme: &Theme, height: f32) {
    let middle = Point::new(ICON_WIDTH / 2.0 + 3.0, height / 2.0);
    canvas.circle(middle, 20.0, theme.warn);
    canvas.circle(Point::new(middle.x - 1.5, middle.y), 16.5, theme.bg.mix(theme.warn, 0.12));
    let at = |y: f32| Point::new(middle.x - 1.5, middle.y + y);
    canvas.line(&[at(-8.0), at(2.0)], 3.0, theme.warn);
    canvas.circle(at(7.5), 1.9, theme.warn);
}

fn warning<'a>(headline: &str, detail: &str, keys: &'a [KeyHint], most: f32) -> Layout<'a> {
    const TITLE: TextStyle = TextStyle::new(Face::Heading, 18.0);
    const LEFT: f32 = ICON_WIDTH + 15.0;
    const GAP: f32 = 15.0;
    let mut layout = Layout::default();
    let text_width = text::measure(headline, TITLE).max(text::measure(detail, BODY));
    let hints_width = keys.iter().map(|key| GAP + widgets::key_hint_width(key)).sum::<f32>();
    let extra = if keys.is_empty() { 0.0 } else { 12.0 + hints_width };
    let width = LEFT + text_width + extra + 18.0;
    let right = width.min(most) - 18.0;
    let available = (right - LEFT).max(0.0);
    let below = width > most;
    let lines = text::wrap(detail, BODY, available, 3);
    let mut height = 54.0 + 20.0 * lines.len() as f32;
    layout.line(LEFT, 27.0, text::fit(headline, TITLE, available), TITLE, Tone::Normal);
    for (i, line) in lines.into_iter().enumerate() {
        layout.line(LEFT, 49.0 + 20.0 * i as f32, line, BODY, Tone::Muted);
    }
    let (mut x, mut y) = (LEFT + text_width + GAP + 12.0, height / 2.0);
    if below && !keys.is_empty() {
        x = LEFT;
        height += 28.0;
        y = height - 25.0;
    }
    for key in keys {
        let w = widgets::key_hint_width(key);
        if below && x > LEFT && x + w > right {
            x = LEFT;
            y += 26.0;
            height += 26.0;
        }
        layout.hints.push((Point::new(x, y), key));
        x += w + GAP;
    }
    layout.size = Size::new(width.min(most), height);
    layout
}

fn limiter(limit: &Limiter, most: f32) -> Layout<'_> {
    let mut layout = Layout::default();
    let mut x = 16.0;
    let title = if limit.urgent { Tone::Warning } else { Tone::Normal };
    for (part, style, tone) in [
        (Some(limit.headline.as_str()), TextStyle::new(Face::Bold, 14.5), title),
        (limit.figure.as_deref(), BODY, Tone::Muted),
        (limit.tip.as_deref(), BODY, Tone::Muted),
    ] {
        let Some(part) = part.filter(|s| !s.is_empty()) else { continue };
        if !layout.lines.is_empty() {
            x += 11.0;
        }
        let fitted = text::fit(part, style, (most - 16.0 - x).max(0.0));
        let cut = fitted != part;
        let width = text::measure(&fitted, style);
        layout.line(x, 19.0, fitted, style, tone);
        x += width;
        if cut {
            break;
        }
    }
    layout.size = Size::new((x + 16.0).min(most), 38.0);
    layout
}

const BOOT: Size = Size::new(560.0, 330.0);

/// Solid at any opacity: it stands for the machine, not over the game.
#[allow(clippy::too_many_arguments)]
fn boot(system: &str, headline: &str, busy: Busy, percent: u32, first: bool, left: u64, t: &Theme, scale: f32) -> Picture {
    const TITLE: TextStyle = TextStyle::new(Face::Display, 27.0);
    const BUSY: TextStyle = TextStyle::new(Face::Regular, 11.0);
    const FIGURE: TextStyle = TextStyle::new(Face::Regular, 15.0);
    const BAR: Rect = Rect::new(60.0, 262.0, BOOT.width - 120.0, 6.0);
    let percent = percent.min(100);
    let mut c = Canvas::panel(BOOT, scale, t.bg, 100);
    glyph::glyph(&mut c, system, Rect::new((BOOT.width - 116.0) / 2.0, 42.0, 116.0, 116.0), t.fg);
    let mut centred = |text: &str, middle: f32, style: TextStyle, colour| {
        let text = text::fit(text, style, BAR.width);
        c.text(Point::new((BOOT.width - text::measure(&text, style)) / 2.0, text::baseline(middle, style)), &text, style, colour);
    };
    centred(headline, 200.0, TITLE, t.fg);
    if first {
        // (No jokes for half an hour.)
        const NEWS: TextStyle = TextStyle::new(Face::Regular, 14.0);
        centred("Building shaders for your graphics card", 226.0, NEWS, t.fg);
        centred("The first starts can take 30 minutes or more. After that it's quick.", 246.0, BUSY, t.muted);
    } else {
        centred(busy.line, 231.0, BUSY, t.bg.mix(t.muted, busy.shade));
    }
    // (The number moves when the percent does not.)
    let figure = if first && left > 0 { format!("{percent}%, {left} left") } else { format!("{percent}%") };
    centred(&figure, 292.0, FIGURE, t.muted);
    c.rounded(BAR, BAR.height / 2.0, t.hover);
    if percent > 0 {
        let width = (BAR.width * percent as f32 / 100.0).max(BAR.height);
        c.rounded(Rect { width, ..BAR }, BAR.height / 2.0, t.accent);
    }
    c.finish(14.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check_picture(notice: &Notice, most: f32) {
        let size = notice.size(most);
        for scale in [0.82, 1.0, 1.375] {
            let picture = notice.draw(&Theme::EMBER, scale, most);
            assert_eq!(picture.width, (size.width * scale).round().max(1.0) as u32);
            assert_eq!(picture.height, (size.height * scale).round().max(1.0) as u32);
        }
    }

    #[test]
    fn warning_moves_hints_below_wrapped_text() {
        let notice = Notice::Warning {
            headline: "VRAM nearly full".into(),
            detail: "FPS drops, stutters and blurry textures are likely. Lower the texture quality.".into(),
            keys: vec![
                KeyHint { keys: vec!["F10".into()], action: "Settings".into() },
                KeyHint { keys: vec!["F11".into()], action: "Dismiss".into() },
            ],
        };
        let wide = notice.layout(1280.0);
        assert_eq!(wide.lines.len(), 2);
        assert!(wide.hints[0].0.x > wide.lines[1].at.x + text::measure(&wide.lines[1].text, BODY));
        for most in [320.0, 200.0] {
            let narrow = notice.layout(most);
            assert!(narrow.size.width <= most && narrow.size.height > wide.size.height);
            assert!((3..=4).contains(&narrow.lines.len()));
            assert_eq!(narrow.hints.len(), 2);
            for (at, hint) in narrow.hints {
                assert!(at.y > narrow.lines.last().unwrap().at.y);
                assert!(at.x + widgets::key_hint_width(hint) <= most);
            }
            check_picture(&notice, most);
        }
        check_picture(&notice, 1280.0);
    }

    #[test]
    fn limiter_keeps_the_figure_and_cuts_the_tip_on_one_line() {
        let notice = Notice::Limiter(Limiter {
            headline: "GPU is the limit".into(),
            figure: Some("97% busy".into()),
            tip: Some("Turn on frame generation or lower the upscaling mode".into()),
            urgent: false,
        });
        let narrow = notice.layout(300.0);
        assert_eq!(narrow.size.height, notice.size(1280.0).height);
        assert_eq!(narrow.lines[1].text, "97% busy");
        assert!(narrow.lines[2].text.ends_with('…'));
        assert!(narrow.size.width <= 300.0);
        check_picture(&notice, 300.0);
    }

    #[test]
    fn boot_keeps_its_size_and_fills_the_bar() {
        let lit = |percent| {
            let notice = Notice::Boot { system: "Series S".into(), headline: "Booting Series S".into(), busy: Busy::default(), percent, first: false, left: 0 };
            check_picture(&notice, 320.0);
            let picture = notice.draw(&Theme::EMBER, 1.0, 320.0);
            let row = 265 * picture.width as usize;
            picture.pixels[row..row + picture.width as usize].iter().filter(|&&p| p == Theme::EMBER.accent.0).count()
        };
        assert_eq!(lit(0), 0);
        assert!(lit(50).abs_diff(220) <= 6);
        assert!(lit(100) >= 434);
        assert_eq!(lit(900), lit(100));
    }
}
