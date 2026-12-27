//! Drawing helpers. Widths are columns on the screen, as ratatui measures them.

use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType};

use super::look::{self, Depth};

/// A bordered pane. The one in use has the accent colour, and a double border where there are
/// no colours.
pub fn pane(title: &str, in_use: bool, depth: Depth) -> Block<'static> {
    let double = in_use && depth == Depth::NoColour;
    let (border, name) = if in_use { (look::accent(), look::accent()) } else { (look::line(), look::quiet()) };
    Block::bordered()
        .border_type(if double { BorderType::Double } else { BorderType::Rounded })
        .border_style(border)
        .title(Span::styled(format!(" {title} "), name))
}

/// Keys and what they do, for the last line of a screen.
pub type Keys = &'static [(&'static str, &'static str)];

pub fn keys_line(keys: Keys) -> Line<'static> {
    let mut spans = Vec::new();
    for (i, (key, does)) in keys.iter().enumerate() {
        spans.push(Span::styled(if i == 0 { " " } else { " · " }, look::quiet()));
        spans.push(Span::styled(*key, look::strong()));
        spans.push(Span::styled(format!(" {does}"), look::quiet()));
    }
    Line::from(spans)
}

/// How many columns `s` takes.
pub fn width(s: &str) -> usize {
    Span::raw(s).width()
}

/// A `w`×`h` rectangle in the middle of `area` (clipped to it).
pub fn centered(area: Rect, w: u16, h: u16) -> Rect {
    let w = w.min(area.width);
    let h = h.min(area.height);
    Rect { x: area.x + (area.width - w) / 2, y: area.y + (area.height - h) / 2, width: w, height: h }
}

/// `s` cut to `w` columns, ending in `…` when cut.
pub fn cut(s: &str, w: usize) -> String {
    if width(s) <= w {
        return s.to_string();
    }
    let mut t = String::new();
    for c in s.chars() {
        t.push(c);
        if width(&t) >= w {
            t.pop();
            break;
        }
    }
    t.push('…');
    t
}

/// `s` cut or padded with spaces to exactly `w` columns.
pub fn fit(s: &str, w: usize) -> String {
    let c = cut(s, w);
    let n = width(&c);
    c + &" ".repeat(w.saturating_sub(n))
}

/// `line` cut to `w` columns, each part in its own style.
pub fn cut_line(line: Line<'static>, w: usize) -> Line<'static> {
    let mut left = if line.width() <= w { return line } else { w };
    let mut spans = Vec::new();
    for s in line.spans {
        if s.width() >= left {
            // Something was cut, so there has to be a sign, also when this part just fits.
            spans.push(Span::styled(cut(&format!("{}…", s.content), left), s.style));
            break;
        }
        left -= s.width();
        spans.push(s);
    }
    Line::from(spans)
}

/// Lines for a pane `w` columns wide inside: none is longer, and one that was shows it.
pub fn cut_lines(lines: impl IntoIterator<Item = Line<'static>>, w: usize) -> Vec<Line<'static>> {
    lines.into_iter().map(|l| cut_line(l, w)).collect()
}

/// The first row to show so that row `sel` is visible in a window of `rows`.
pub fn top_for(sel: usize, rows: usize) -> usize {
    if rows == 0 {
        0
    } else {
        sel.saturating_sub(rows - 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cut_fit_and_scroll() {
        assert_eq!(cut("abcdef", 4), "abc…");
        assert_eq!(cut("abc", 4), "abc");
        assert_eq!(fit("ab", 4), "ab  ");
        assert_eq!(fit("abcdef", 4), "abc…");
        assert_eq!((cut("日本語", 5), fit("日本語", 5)), ("日本…".into(), "日本…".into()), "two columns each");
        assert_eq!((fit("日本語", 4), fit("日本", 5)), ("日… ".into(), "日本 ".into()));
        let line = Line::from(vec![Span::raw("ab"), Span::raw("cd"), Span::raw("ef")]);
        let cut_to = |w| cut_line(line.clone(), w).to_string();
        assert_eq!([cut_to(6), cut_to(5), cut_to(4), cut_to(3)], ["abcdef", "abcd…", "abc…", "ab…"]);
        assert_eq!(top_for(0, 5), 0);
        assert_eq!(top_for(4, 5), 0);
        assert_eq!(top_for(7, 5), 3);
        assert_eq!(top_for(3, 0), 0);
        let r = centered(Rect::new(0, 0, 40, 10), 100, 4);
        assert_eq!((r.x, r.width, r.y, r.height), (0, 40, 3, 4));
    }
}
