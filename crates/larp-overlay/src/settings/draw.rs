use super::layout::*;
use super::{Control, Row, Setting, SettingsView, Target, SIZE};
use crate::text::{baseline, fit, measure, Face, TextStyle};
use crate::widgets::{self, ButtonLook, Stepper};
use crate::{glyph, Canvas, Picture, Point, Rect, Rgb, Theme, Vram};

pub(super) fn panel(view: &SettingsView, theme: &Theme, scale: f32, opacity: u32) -> Picture {
    let mut canvas = Canvas::panel(SIZE, scale, theme.bg, opacity);
    canvas.surface(ASIDE, 12.0, theme.panel);
    lead(&mut canvas, theme, view);
    list(&mut canvas, theme, view);
    if let Some(memory) = &view.vram {
        vram(&mut canvas, theme, memory);
    }
    if view.info != Default::default() {
        info(&mut canvas, theme, view);
    }
    footer(&mut canvas, theme, view);
    dock(&mut canvas, theme, view);
    canvas.outline(PANEL, 16.0, 1.0, theme.line);
    canvas.finish(16.0)
}

fn text(c: &mut Canvas, x: f32, y: f32, s: &str, style: TextStyle, colour: Rgb) -> f32 {
    c.text(Point::new(x, baseline(y, style)), s, style, colour)
}

fn centred(c: &mut Canvas, rect: Rect, s: &str, style: TextStyle, colour: Rgb) {
    let s = fit(s, style, rect.width);
    text(c, rect.center().x - measure(&s, style) / 2.0, rect.center().y, &s, style, colour);
}

/// The tabs. The one that is up stands higher and full.
fn dock(c: &mut Canvas, t: &Theme, view: &SettingsView) {
    for (i, rect) in tabs(view) {
        let chosen = i == view.tab;
        let hover = view.hover == Some(Target::Tab(i));
        let drop = if chosen { 0.0 } else if hover { LOWER - 5.0 } else { LOWER };
        let moon = Rect::new(rect.x, rect.y + drop, rect.width, rect.height - drop);
        glyph::rising(c, moon, if chosen { t.accent } else if hover { t.hover } else { t.surface });
        let ink = if chosen { t.on_accent } else if hover { t.fg } else { t.muted };
        let middle = moon.y + 31.0;
        centred(c, Rect::new(rect.x + 10.0, middle - 12.0, rect.width - 20.0, 24.0), &view.tabs[i], TAB, ink);
    }
}

/// The colours on the selected row, which is lit: ink and paper change places.
fn lit(t: &Theme) -> Theme {
    let on = |amount| t.accent.mix(t.on_accent, amount);
    Theme {
        bg: on(0.10), panel: t.accent, surface: on(0.10), hover: on(0.20), line: on(0.20), line_strong: on(0.36),
        fg: t.on_accent, muted: on(0.68), subtle: on(0.60), accent: t.on_accent, on_accent: t.accent, ok: t.on_accent, ..*t
    }
}

fn lead(c: &mut Canvas, t: &Theme, view: &SettingsView) {
    let hover = view.hover == Some(Target::Close);
    c.rounded(CLOSE, CLOSE.height / 2.0, if hover { t.hover } else { t.surface });
    let style = TextStyle::new(Face::SemiBold, 14.5);
    let y = CLOSE.center().y;
    let x = CLOSE.x + 14.0;
    let width = text(c, x, y, "Close", style, if hover { t.fg } else { t.muted });
    widgets::key_cap(c, t, Point::new(x + width + 8.0, y), "Esc");

    let middle = LEAD.center().y;
    glyph::glyph(c, &view.system, LOGO, t.fg);
    let name = TextStyle::new(Face::Display, 25.0);
    let after = LEAD.x + text(c, LEAD.x, middle, &view.system, name, t.fg) + 22.0;
    let mut right = LEAD.right();
    if let Some(fps) = view.fps.filter(|v| v.is_finite() && *v >= 0.0) {
        let unit = TextStyle::new(Face::Regular, 14.0);
        let y = baseline(middle, name);
        let unit_x = right - measure("FPS", unit);
        let digits = format!("{fps:.0}");
        right = unit_x - 6.0 - measure(&digits, name);
        c.text(Point::new(right, y), &digits, name, t.fg);
        c.text(Point::new(unit_x, y), "FPS", unit, t.muted);
    }
    // What holds the frame rate back, where there is something to change.
    if let Some(limit) = &view.limiter {
        let width = (right - 22.0 - after).max(0.0);
        let detail = limit.tip.as_deref().or(limit.figure.as_deref()).unwrap_or_default();
        let y = if detail.is_empty() { middle } else { middle - 9.0 };
        let strong = TextStyle::new(Face::SemiBold, 14.5);
        text(c, after, y, &fit(&limit.headline, strong, width), strong, if limit.urgent { t.warn } else { t.fg });
        text(c, after, middle + 10.0, &fit(detail, NOTE, width), NOTE, t.muted);
    }
}

fn list(c: &mut Canvas, t: &Theme, view: &SettingsView) {
    let list = List::new(view);
    c.clipped(LIST, |c| {
        for (i, rect, line) in list.visible_rows() {
            match &view.rows[i] {
                Row::Heading { title, major, .. } => {
                    let style = if *major { TITLE } else { TextStyle::new(Face::Regular, 14.5) };
                    // Wait until the heading clears the footer, including descenders.
                    let y = rect.y + line.title_middle;
                    if y + NOTE_HEIGHT / 2.0 > LIST.bottom() {
                        break;
                    }
                    let right = rect.right() - (LABEL_X - rect.x);
                    if *major {
                        c.fill(rule(LABEL_X, rect.y, right), t.line);
                    }
                    text(c, LABEL_X, y, &fit(title, style, right - LABEL_X), style, if *major { t.fg } else { t.muted });
                    let mut y = rect.y + line.note_top;
                    for note in &line.notes {
                        text(c, LABEL_X, y + NOTE_HEIGHT / 2.0, note, NOTE, t.muted);
                        y += NOTE_HEIGHT;
                    }
                }
                Row::Setting(setting) => row(c, t, view, i, rect, setting),
            }
        }
    });
    if let Some(thumb) = list.thumb() {
        let hover = matches!(view.hover, Some(Target::Scrollbar(_)));
        c.rounded(thumb, 2.0, if hover { t.muted } else { t.line_strong });
    }
}

fn row(c: &mut Canvas, t: &Theme, view: &SettingsView, i: usize, rect: Rect, setting: &Setting) {
    let selected = view.selected == i;
    let inverse = lit(t);
    let t = if selected {
        c.rounded(rect, 10.0, t.accent);
        &inverse
    } else {
        t
    };
    let y = rect.center().y;
    let control = control_rect(&setting.control, y);
    let label = label(setting, control);
    text(c, LABEL_X, y, &label.text, LABEL, t.fg);
    if let (Some(tag), Some(bounds)) = (&setting.tag, label.tag) {
        let (line, ink) = if tag.warn { (t.warn, t.warn) } else { (t.line_strong, t.muted) };
        c.outline(bounds, 5.0, 1.0, line);
        centred(c, bounds.inset(4.0), &tag.text, TAG, ink);
    }
    if let Some(dot) = label.dot {
        c.circle(dot, DOT_RADIUS, t.accent);
    }

    let hover = view.hover;
    let pressed = hover == Some(Target::Press(i));
    match &setting.control {
        Control::Stepper { value, index, count } => {
            let hover = match hover {
                Some(Target::Previous(n)) if n == i => -1,
                Some(Target::Next(n)) if n == i => 1,
                _ => 0,
            };
            let stepper = Stepper {
                value, pips: (*index, *count), previous: *index > 0, next: *index < count.saturating_sub(1),
                hover, selected,
            };
            widgets::stepper(c, t, control, &stepper);
        }
        Control::Switch(on) => {
            if hover == Some(Target::Switch(i)) {
                c.rounded(highlight(control), 16.0, t.hover);
            }
            widgets::switch(c, t, control, *on);
        }
        Control::Slider { value, fraction } => {
            if matches!(hover, Some(Target::Slider(n, _)) if n == i) {
                c.rounded(highlight(control), 7.0, t.hover);
            }
            widgets::slider(c, t, control, *fraction);
            let bounds = slider_value(control);
            let s = fit(value, VALUE, bounds.width);
            text(c, bounds.right() - measure(&s, VALUE), y, &s, VALUE, t.fg);
        }
        Control::Key { text, listening } => {
            let look = if *listening { ButtonLook::Listening } else { ButtonLook::Key };
            widgets::button(c, t, control, text, look, pressed, selected);
        }
        Control::Pad { buttons, look, listening } => {
            let text = pad_text(buttons, *listening);
            let look_of = if *listening { ButtonLook::Listening } else { ButtonLook::Key };
            widgets::button(c, t, control, text, look_of, pressed, selected);
            if text.is_empty() {
                let wide = crate::pad::row_width(buttons, *look, PAD_ICON, PAD_GAP);
                let x = control.center().x - wide / 2.0;
                crate::pad::draw_row(c, x, control.center().y, PAD_ICON, PAD_GAP, buttons, *look);
            }
        }
        Control::Button(text) => widgets::button(c, t, control, text, ButtonLook::Plain, pressed, selected),
        Control::Fixed(value) => centred(c, control, value, VALUE, t.muted),
    }
}

fn vram_suffix(target: Option<u64>, budget: u64) -> String {
    let (limit, label) = match target {
        Some(n) if n > 0 => (n, "target"),
        _ if budget > 0 => (budget, "budget"),
        _ => return " GiB".into(),
    };
    format!(" / {:.1} GiB {label}", limit as f64 / 1_073_741_824.0)
}

#[test]
fn vram_label_distinguishes_target_from_budget_and_fits_the_card() {
    let gib = 1u64 << 30;
    assert_eq!(vram_suffix(Some(12 * gib), 16 * gib), " / 12.0 GiB target");
    assert_eq!(vram_suffix(None, 16 * gib), " / 16.0 GiB budget");
    assert_eq!(vram_suffix(Some(0), 16 * gib), " / 16.0 GiB budget");
    assert_eq!(vram_suffix(Some(0), 0), " GiB");
    let bold = TextStyle::new(Face::Bold, BODY.size);
    for target in [None, Some(128 * gib)] {
        let suffix = vram_suffix(target, 128 * gib);
        let width = measure("VRAM used", bold) + measure("128.0", bold) + measure(&suffix, BODY);
        assert!(width + 8.0 <= BAR.width, "VRAM row needs {width} pixels");
    }
}

fn vram(c: &mut Canvas, t: &Theme, memory: &Vram) {
    let y = VRAM.y + 24.0;
    let bold = TextStyle::new(Face::Bold, BODY.size);
    text(c, BAR.x, y, "VRAM used", bold, t.fg);
    let gb = |bytes: u64| bytes as f64 / 1_073_741_824.0;
    let suffix = vram_suffix(memory.target, memory.budget);
    let x = BAR.right() - measure(&suffix, BODY);
    let used = format!("{:.1}", gb(memory.used));
    text(c, x - measure(&used, bold), y, &used, bold, t.fg);
    text(c, x, y, &suffix, BODY, t.muted);
    widgets::vram_bar(c, t, BAR, memory);
}

fn info(c: &mut Canvas, t: &Theme, view: &SettingsView) {
    let layout = InfoCard::new(view);
    let x = layout.rect.x + INSET;
    let mut y = layout.title_y + TITLE_HEIGHT / 2.0;
    for title in &layout.title {
        text(c, x, y, title, TITLE, t.fg);
        y += TITLE_HEIGHT;
    }
    y = layout.notice_y + NOTE_HEIGHT / 2.0;
    for line in &layout.notice {
        text(c, x, y, line, BODY, t.warn);
        y += NOTE_HEIGHT;
    }
    y = layout.about_y + NOTE_HEIGHT / 2.0;
    for line in &layout.about {
        text(c, x, y, line, BODY, t.muted);
        y += NOTE_HEIGHT;
    }
    y = layout.facts_y + NOTE_HEIGHT / 2.0;
    for (label, value) in view.info.facts.iter().take(layout.fact_count) {
        let label = fit(label, BODY, INNER / 2.0);
        let width = text(c, x, y, &label, BODY, t.muted);
        let style = TextStyle::new(Face::SemiBold, BODY.size);
        let value = fit(value, style, INNER - width - 14.0);
        text(c, x + INNER - measure(&value, style), y, &value, style, t.fg);
        y += FACT_HEIGHT;
    }
    if let Some(rect) = layout.reset {
        widgets::button(c, t, rect, RESET, ButtonLook::Plain, view.hover == Some(Target::Reset), false);
    }
}

fn footer(c: &mut Canvas, t: &Theme, view: &SettingsView) {
    let style = TextStyle::new(Face::SemiBold, 14.0);
    let y = FOOT.center().y;
    let left = LABEL_X;
    let mut x = FOOT.right() - EDGE;
    for hint in view.hints.iter().rev() {
        let start = x - widgets::key_hint_width(hint);
        if start < left {
            break;
        }
        widgets::key_hint(c, t, Point::new(start, y), hint);
        x = start - 15.0;
    }
    if let Some(status) = &view.status {
        let s = fit(&status.text, style, (x - left - 7.0).max(0.0));
        text(c, left, y, &s, style, if status.problem { t.danger } else { t.fg });
    }
}
