//! Text helpers: durations, token counts, truncation that respects width.

use chrono::{DateTime, Utc};

/// `42s`, `4m12s`, `2h05m`, `3d`.
pub fn duration(secs: i64) -> String {
    let s = secs.max(0);
    match s {
        0..=59 => format!("{s}s"),
        60..=3599 => format!("{}m{:02}s", s / 60, s % 60),
        3600..=86_399 => format!("{}h{:02}m", s / 3600, (s % 3600) / 60),
        _ => format!("{}d", s / 86_400),
    }
}

pub fn since(t: Option<DateTime<Utc>>, now: DateTime<Utc>) -> Option<String> {
    t.map(|t| duration((now - t).num_seconds()))
}

pub fn between(a: Option<DateTime<Utc>>, b: Option<DateTime<Utc>>) -> Option<String> {
    Some(duration((b? - a?).num_seconds()))
}

/// `950`, `12.3k`, `1.2M`.
pub fn tokens(n: u64) -> String {
    match n {
        0..=999 => n.to_string(),
        1_000..=999_999 => trim(format!("{:.1}", n as f64 / 1e3)) + "k",
        _ => trim(format!("{:.1}", n as f64 / 1e6)) + "M",
    }
}

fn trim(s: String) -> String {
    s.strip_suffix(".0").map(String::from).unwrap_or(s)
}

/// Cut to `width` display columns with a trailing `…`.
pub fn fit(s: &str, width: usize) -> String {
    use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};
    if s.width() <= width {
        return s.to_string();
    }
    if width == 0 {
        return String::new();
    }
    let mut out = String::new();
    let mut w = 0;
    for c in s.chars() {
        let cw = c.width().unwrap_or(0);
        if w + cw + 1 > width {
            break;
        }
        out.push(c);
        w += cw;
    }
    out.push('…');
    out
}

/// Word-wrap to `width` columns. Keeps blank lines; breaks overlong words.
pub fn wrap(text: &str, width: usize) -> Vec<String> {
    use unicode_width::UnicodeWidthChar;
    let width = width.max(1);
    let mut out = Vec::new();
    for para in text.lines() {
        let mut line = String::new();
        let mut w = 0;
        for word in para.split(' ') {
            let ww: usize = word.chars().map(|c| c.width().unwrap_or(0)).sum();
            let gap = usize::from(!line.is_empty());
            if w + gap + ww <= width {
                if gap == 1 {
                    line.push(' ');
                }
                line.push_str(word);
                w += gap + ww;
                continue;
            }
            if !line.is_empty() {
                out.push(std::mem::take(&mut line));
                w = 0;
            }
            for c in word.chars() {
                let cw = c.width().unwrap_or(0);
                if w + cw > width {
                    out.push(std::mem::take(&mut line));
                    w = 0;
                }
                line.push(c);
                w += cw;
            }
        }
        out.push(line);
    }
    out
}

/// Shorten a path from the middle: `~/src/…/auth.rs`.
pub fn path(p: &str, width: usize) -> String {
    let home = std::env::var("HOME").unwrap_or_default();
    let p = match p.strip_prefix(&home) {
        Some(rest) if !home.is_empty() => format!("~{rest}"),
        _ => p.to_string(),
    };
    if p.chars().count() <= width {
        return p;
    }
    let file = p.rsplit('/').next().unwrap_or(&p);
    let head: String = p
        .chars()
        .take(width.saturating_sub(file.chars().count() + 2))
        .collect();
    if head.is_empty() {
        fit(file, width)
    } else {
        fit(&format!("{head}…/{file}"), width)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations() {
        assert_eq!(duration(5), "5s");
        assert_eq!(duration(252), "4m12s");
        assert_eq!(duration(7500), "2h05m");
        assert_eq!(duration(-3), "0s");
    }

    #[test]
    fn token_counts() {
        assert_eq!(tokens(950), "950");
        assert_eq!(tokens(12_345), "12.3k");
        assert_eq!(tokens(2_000), "2k");
        assert_eq!(tokens(1_250_000), "1.2M");
    }

    #[test]
    fn fitting() {
        assert_eq!(fit("hello", 10), "hello");
        assert_eq!(fit("hello world", 6), "hello…");
        assert_eq!(fit("abc", 0), "");
        assert_eq!(fit("日本語テキスト", 5), "日本…");
    }

    #[test]
    fn middle_truncated_paths() {
        assert_eq!(path("/a/b/c/d/e/file.rs", 12), "/a/…/file.rs");
        assert_eq!(path("/short", 20), "/short");
    }

    #[test]
    fn wrap_breaks_on_words_and_long_runs() {
        assert_eq!(wrap("one two three", 7), vec!["one two", "three"]);
        assert_eq!(wrap("abcdefghij", 4), vec!["abcd", "efgh", "ij"]);
        assert_eq!(wrap("a\n\nb", 10), vec!["a", "", "b"]);
        for l in wrap("x".repeat(50).as_str(), 7) {
            assert!(l.len() <= 7);
        }
    }
}
