//! Cutting a text into parts and keeping only the lines that match.

use std::ops::Range;

use regex::RegexBuilder;

const PAGE_MARKER: &str = "## Page ";
const FRAME_MARKER: &str = "## Frame ";

/// Byte ranges of the parts; `size` counts characters, not bytes.
pub fn parts(body: &str, size: usize) -> Vec<Range<usize>> {
    let mut byte_offsets: Vec<usize> = body.char_indices().map(|(index, _)| index).collect();
    byte_offsets.push(body.len());
    let count = byte_offsets.len() - 1;
    let range = |start: usize, end: usize| byte_offsets[start]..byte_offsets[end];
    if size == 0 || count <= size {
        return vec![range(0, count)];
    }
    let characters: Vec<char> = body.chars().collect();
    let mut ranges = Vec::new();
    let mut position = 0;
    while position < count {
        let mut end = position.saturating_add(size).min(count);
        if end < count {
            let half = position.saturating_add(size / 2);
            let cut = last_break(&characters, &['\n', '\n'], half, end)
                .or_else(|| last_break(&characters, &['\n'], half, end));
            if let Some(cut) = cut
                && cut > 0
            {
                end = cut;
            }
        }
        ranges.push(range(position, end));
        position = end;
        while position < count && characters[position] == '\n' {
            position += 1;
        }
    }
    ranges
}

/// The last place between `start` and `end` where `break_chars` begins.
fn last_break(chars: &[char], break_chars: &[char], start: usize, end: usize) -> Option<usize> {
    let length = break_chars.len();
    if start >= end || end < length || end - length < start {
        return None;
    }
    for place in (start..=end - length).rev() {
        if chars[place..place + length] == *break_chars {
            return Some(place);
        }
    }
    None
}

/// Whether a page of a PDF file or a frame begins here.
fn is_marker(line: &str) -> bool {
    line.starts_with(PAGE_MARKER) || line.starts_with(FRAME_MARKER)
}

/// The lines that match, each with the heading above it, the page of a PDF file or the frame it is in and, in a table, with the names of the columns. An invalid pattern is an error that names it.
pub fn matching_lines(body: &str, pattern: &str, context: usize) -> Result<String, String> {
    if pattern.is_empty() {
        return Ok(body.to_owned());
    }
    let expression = RegexBuilder::new(pattern)
        .case_insensitive(true)
        .build()
        .map_err(|error| {
            format!("{pattern:?} is no valid search pattern to keep lines by: {error}")
        })?;
    let lines: Vec<&str> = body.split('\n').collect();
    let mut keep = vec![false; lines.len()];
    for (index, line) in lines.iter().enumerate() {
        if !is_marker(line) && expression.is_match(line) {
            let start = index.saturating_sub(context);
            let end = index
                .saturating_add(context)
                .saturating_add(1)
                .min(lines.len());
            for kept in &mut keep[start..end] {
                *kept = true;
            }
            let is_row = |index: &usize| lines[*index].starts_with('|');
            if let Some(first) = (0..=index).rev().take_while(is_row).last()
                && lines
                    .get(first + 1)
                    .is_some_and(|line| line.starts_with("|--"))
            {
                keep[first] = true;
                keep[first + 1] = true;
            }
            let above = |fits: fn(&str) -> bool| (0..index).rev().find(|line| fits(lines[*line]));
            let headings = [above(|line| line.starts_with('#')), above(is_marker)];
            for heading in headings.into_iter().flatten() {
                keep[heading] = true;
            }
        }
    }
    let mut out: Vec<&str> = Vec::new();
    let mut previous: i64 = -2;
    for (index, &kept) in keep.iter().enumerate() {
        if !kept {
            continue;
        }
        let current = i64::try_from(index).unwrap_or(i64::MAX);
        if current != previous + 1 && !out.is_empty() {
            out.push("…");
        }
        out.push(lines[index]);
        previous = current;
    }
    Ok(out.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_comes_with_the_names_of_its_columns() {
        let table =
            "## Lamps\n\n| Name | Price |\n|---|---|\n| One | 1 |\n| Two | 2 |\n| Three | 3 |";
        assert_eq!(
            matching_lines(table, "two|three", 0).unwrap(),
            "## Lamps\n…\n| Name | Price |\n|---|---|\n…\n| Two | 2 |\n| Three | 3 |"
        );
    }

    #[test]
    fn a_short_text_is_one_part() {
        assert_eq!(parts("hello", 5), vec![0..5]);
        assert_eq!(parts("hello", 0), vec![0..5]);
        assert_eq!(parts("", 3), vec![0..0]);
        let text = "Grüße 🌍";
        assert_eq!(parts(text, 100), vec![0..text.len()]);
    }

    #[test]
    fn parts_cut_at_a_break_in_the_second_half() {
        let body = "aa bb\n\ncc dd ee\nff gg";
        let ranges = parts(body, 12);
        let pieces: Vec<&str> = ranges.iter().map(|range| &body[range.clone()]).collect();
        assert_eq!(pieces, vec!["aa bb\n", "cc dd ee", "ff gg"]);
        for range in &ranges {
            assert!(body[range.clone()].chars().count() <= 12);
        }
    }

    #[test]
    fn parts_count_characters_not_bytes() {
        let body = "Grüße\n\n🌍🌍🌍\nöö";
        let ranges = parts(body, 8);
        let pieces: Vec<&str> = ranges.iter().map(|range| &body[range.clone()]).collect();
        assert_eq!(pieces, vec!["Grüße", "🌍🌍🌍\nöö"]);
        assert_eq!(ranges[0], 0..7);
        for range in &ranges {
            assert!(body[range.clone()].chars().count() <= 8);
        }
    }

    #[test]
    fn a_part_does_not_start_with_a_line_break() {
        let body = "one\n\ntwo\n\nthree";
        let ranges = parts(body, 5);
        let pieces: Vec<&str> = ranges.iter().map(|range| &body[range.clone()]).collect();
        assert_eq!(pieces, vec!["one", "two", "three"]);
        for range in &ranges {
            assert!(!body[range.clone()].starts_with('\n'));
        }
    }

    #[test]
    fn matching_lines_keeps_context_and_the_heading_above() {
        let body = "# Section\nfirst\nsecond\nthird\nfourth\n\n# Other\nfifth";
        let kept = matching_lines(body, "SECOND", 1).unwrap();
        assert_eq!(kept, "# Section\nfirst\nsecond\nthird");
        // The heading is kept even when it is outside the context.
        let kept = matching_lines(body, "fourth", 0).unwrap();
        assert_eq!(kept, "# Section\n…\nfourth");
        let kept = matching_lines(body, "second|fifth", 0).unwrap();
        assert_eq!(kept, "# Section\n…\nsecond\n…\n# Other\nfifth");
    }

    #[test]
    fn a_line_comes_with_its_page_or_frame_and_no_others() {
        let body = "text\n## Page 2\n### Part\nmore\n## Page 3\nnone\n## Frame x\nlast";
        let kept = matching_lines(body, "more|last", 0).unwrap();
        assert_eq!(kept, "## Page 2\n### Part\nmore\n…\n## Frame x\nlast");
        assert_eq!(matching_lines(body, "nowhere", 0).unwrap(), "");
    }

    #[test]
    fn an_empty_pattern_returns_everything() {
        let body = "a\nb";
        assert_eq!(matching_lines(body, "", 0).unwrap(), body);
    }

    #[test]
    fn an_invalid_pattern_names_the_pattern() {
        let error = matching_lines("text", "(open", 0).unwrap_err();
        assert!(error.contains("(open"), "{error}");
    }
}
