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
        // The border goes on for one column before the title.
        .title(Line::from(vec![
            Span::styled(if double { "═" } else { "─" }, border),
            Span::styled(format!(" {title} "), name),
        ]))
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

/// `s` at the right end of `w` columns: the times in a list stand under each other.
pub fn right(s: &str, w: usize) -> String {
    format!("{}{s}", " ".repeat(w.saturating_sub(width(s))))
}

/// `s` with a capital at the start.
pub fn capital(s: &str) -> String {
    let mut chars = s.chars();
    chars.next().map_or_else(String::new, |c| c.to_uppercase().chain(chars).collect())
}

/// These in one line of `w` columns, and "+2 more" for those that don't fit: nothing goes
/// missing without a sign. The first is always there, cut if it has to be.
pub fn as_many_as_fit(items: &[String], between: &str, w: usize) -> String {
    let mut n = items.len();
    loop {
        let more = items.len() - n;
        let tail = if more > 0 { format!("  +{more} more") } else { String::new() };
        let text = items[..n].join(between);
        if n <= 1 || width(&text) + tail.len() <= w {
            return cut(&text, w.saturating_sub(tail.len())) + &tail;
        }
        n -= 1;
    }
}

/// What a list doesn't show: `3 more below`, `2 more above`, or both; `None` when it shows all.
pub fn hidden(above: usize, below: usize) -> Option<String> {
    match (above, below) {
        (0, 0) => None,
        (0, n) => Some(format!("{n} more below")),
        (n, 0) => Some(format!("{n} more above")),
        (a, b) => Some(format!("{a} more above, {b} more below")),
    }
}

/// `text` in lines of at most `w` columns, broken between words where it can be, and of at most
/// `rows` lines; the last ends in `…` when something is left out.
pub fn wrap(text: &str, w: usize, rows: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut rest = text.trim();
    while !rest.is_empty() && w > 0 {
        if width(rest) <= w || lines.len() + 1 >= rows {
            lines.push(cut(rest, w));
            break;
        }
        // As much as fits, at least one character; then back to the last space in it.
        let mut end = 0;
        for (i, c) in rest.char_indices() {
            let next = i + c.len_utf8();
            if end > 0 && width(&rest[..next]) > w {
                break;
            }
            end = next;
        }
        if !rest[end..].starts_with(' ') {
            end = rest[..end].rfind(' ').filter(|&at| at > 0).unwrap_or(end);
        }
        lines.push(rest[..end].trim_end().to_string());
        rest = rest[end..].trim_start();
    }
    lines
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
    fn text_is_broken_between_words() {
        let four = |text, rows| wrap(text, 4, rows);
        assert_eq!(four("ab cd ef", 9), ["ab", "cd", "ef"]);
        assert_eq!(four("abcd ef", 9), ["abcd", "ef"], "one that just fits");
        assert_eq!(four("abcdefghi j", 9), ["abcd", "efgh", "i j"], "a word that is too long");
        assert_eq!(four("ab cd ef", 2), ["ab", "cd …"], "and a sign when the rows are full");
        assert_eq!(four("日本語 x", 9), ["日本", "語 x"], "two columns each");
        assert!(four("  ", 9).is_empty() && wrap("ab", 0, 9).is_empty());
    }

    #[test]
    fn what_does_not_fit_is_counted() {
        let ips = ["10.0.0.1", "10.0.0.2", "10.0.0.3"].map(String::from);
        assert_eq!(as_many_as_fit(&ips, "  ", 28), "10.0.0.1  10.0.0.2  10.0.0.3");
        assert_eq!(as_many_as_fit(&ips, "  ", 27), "10.0.0.1  10.0.0.2  +1 more");
        assert_eq!(as_many_as_fit(&ips, "  ", 26), "10.0.0.1  +2 more");
        assert_eq!(as_many_as_fit(&ips, "  ", 14), "10.0…  +2 more", "the first, whatever happens");
        assert_eq!(
            [hidden(0, 0), hidden(0, 3), hidden(2, 0)].map(Option::unwrap_or_default),
            ["", "3 more below", "2 more above"]
        );
        assert_eq!(hidden(2, 3).unwrap(), "2 more above, 3 more below");
        assert_eq!((capital("could"), capital(""), right("ab", 4)), ("Could".into(), "".into(), "  ab".into()));
    }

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
