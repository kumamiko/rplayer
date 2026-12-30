use std::time::Duration;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

/// Format duration as "M:SS" (statusbar style)
pub fn format_duration_compact(d: Duration) -> String {
    let total_secs = d.as_secs();
    let mins = total_secs / 60;
    let secs = total_secs % 60;
    format!("{:02}:{:02}", mins, secs)
}

/// Fit text to terminal cells without splitting grapheme clusters.
pub fn truncate_to_width(s: &str, max_width: usize) -> String {
    fit(s, max_width, false)
}

pub fn shorten_path(s: &str, max_width: usize) -> String {
    fit(s, max_width, true)
}

fn fit(s: &str, max_width: usize, tail: bool) -> String {
    if max_width == 0 {
        return String::new();
    }
    if s.width() <= max_width {
        return s.to_owned();
    }
    let mut left = max_width - 1;
    let mut at = if tail { s.len() } else { 0 };
    let mut it = s.grapheme_indices(true);
    while let Some((i, g)) = if tail { it.next_back() } else { it.next() } {
        let w = g.width();
        if w > left {
            break;
        }
        left -= w;
        at = if tail { i } else { i + g.len() };
    }
    if tail {
        format!("…{}", &s[at..])
    } else {
        format!("{}…", &s[..at])
    }
}
