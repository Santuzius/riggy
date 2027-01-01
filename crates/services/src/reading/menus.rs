//! Menus on a page as compact tables in the Markdown.

use std::collections::HashSet;
use std::sync::LazyLock;

use regex::Regex;
use riggy_domain::reading::{Entry, Menus};

const MENU_COLUMNS: usize = 8;
const MENU_MAX: usize = 48;

static NAV_TOKEN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"RPNAV(\d+)").unwrap());

/// The text with its menus as tables: the bar at the top in front of it if `with_top`, every other menu in place of its mark.
pub fn with_menus(body: &str, menus: &Menus, with_top: bool, notes: &mut Vec<String>) -> String {
    let mut seen: HashSet<Vec<String>> = HashSet::new();
    let mut targets: HashSet<String> = HashSet::new();
    let mut out = String::with_capacity(body.len());
    let mut cursor = 0;
    for captures in NAV_TOKEN.captures_iter(body) {
        let Some(whole) = captures.get(0) else {
            continue;
        };
        out.push_str(&body[cursor..whole.start()]);
        let number = captures
            .get(1)
            .and_then(|group| group.as_str().parse::<usize>().ok());
        let replacement = nav(number, menus, &mut seen, &mut targets, notes);
        out.push_str(&replacement);
        cursor = whole.end();
    }
    out.push_str(&body[cursor..]);
    if !with_top {
        return out;
    }
    let table = menu_table(&menus.top, "Top bar", notes);
    if table.is_empty() {
        out
    } else {
        format!("## Top bar\n\n{table}\n\n{out}")
    }
}

/// Replaces one `RPNAV` token, unless its menu repeats an earlier one.
fn nav(
    number: Option<usize>,
    menus: &Menus,
    seen: &mut HashSet<Vec<String>>,
    targets: &mut HashSet<String>,
    notes: &mut Vec<String>,
) -> String {
    let Some(number) = number else {
        return String::new();
    };
    let Some(menu) = menus.others.get(number) else {
        return String::new();
    };
    let texts: Vec<String> = menu
        .entries
        .iter()
        .map(|entry| entry.text.clone())
        .collect();
    let addresses: HashSet<String> = menu
        .entries
        .iter()
        .filter_map(|entry| {
            entry
                .address
                .as_deref()
                .filter(|address| !address.is_empty())
                .map(str::to_owned)
        })
        .collect();
    if seen.contains(&texts) || (!addresses.is_empty() && addresses.is_subset(targets)) {
        return String::new();
    }
    seen.insert(texts);
    targets.extend(addresses);
    let table = menu_table(&menu.entries, &menu.label, notes);
    if menu.label.is_empty() {
        table
    } else {
        format!("**{}:**\n\n{table}", menu.label)
    }
}

/// A menu as a Markdown table, MENU_COLUMNS cells per row. Buttons without a link stay plain text.
fn menu_table(items: &[Entry], label: &str, notes: &mut Vec<String>) -> String {
    if items.is_empty() {
        return String::new();
    }
    let items = if items.len() > MENU_MAX {
        notes.push(format!(
            "The menu \"{label}\" has {} entries, of which the first {MENU_MAX} are here.",
            items.len()
        ));
        &items[..MENU_MAX]
    } else {
        items
    };
    let cells: Vec<String> = items
        .iter()
        .map(|entry| {
            let cell = match entry
                .address
                .as_deref()
                .filter(|address| !address.is_empty())
            {
                Some(address) => format!("[{}]({address})", entry.text),
                None => entry.text.clone(),
            };
            cell.replace('|', "\\|")
        })
        .collect();
    let mut lines: Vec<String> = Vec::new();
    let rows: Vec<&[String]> = cells.chunks(MENU_COLUMNS).collect();
    let width = rows.first().map_or(0, |row| row.len());
    for row in rows {
        let mut cells_in_row: Vec<&str> = row.iter().map(String::as_str).collect();
        while cells_in_row.len() < width {
            cells_in_row.push("");
        }
        lines.push(format!("| {} |", cells_in_row.join(" | ")));
    }
    if !lines.is_empty() {
        lines.insert(1, format!("|{}", "---|".repeat(width)));
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use riggy_domain::reading::Menu;

    use super::*;

    fn entry(text: &str, address: Option<&str>) -> Entry {
        Entry {
            text: text.into(),
            address: address.map(Into::into),
        }
    }

    #[test]
    fn a_menu_becomes_a_table_with_eight_columns() {
        let mut notes = Vec::new();
        let items = vec![
            entry("Home", Some("https://example.org/")),
            entry("About", None),
            entry("A|B", Some("https://example.org/a|b")),
            entry("E", Some("https://example.org/e")),
            entry("F", None),
            entry("G", None),
            entry("H", None),
            entry("I", None),
            entry("J", None),
        ];
        let table = menu_table(&items, "Top bar", &mut notes);
        let expected = "| [Home](https://example.org/) | About | [A\\|B](https://example.org/a\\|b) | [E](https://example.org/e) | F | G | H | I |\n|---|---|---|---|---|---|---|---|\n| J |  |  |  |  |  |  |  |";
        assert_eq!(table, expected);
        assert!(notes.is_empty());
    }

    #[test]
    fn more_than_48_entries_are_kept_to_48() {
        let mut notes = Vec::new();
        let items: Vec<Entry> = (0..50)
            .map(|index| entry(&format!("Item {index}"), Some("https://example.org/")))
            .collect();
        let table = menu_table(&items, "Top bar", &mut notes);
        assert_eq!(table.split('\n').count(), 7);
        assert!(table.contains("Item 47"));
        assert!(!table.contains("Item 48"));
        assert_eq!(
            notes,
            vec!["The menu \"Top bar\" has 50 entries, of which the first 48 are here."]
        );
    }

    #[test]
    fn the_top_bar_is_put_in_front_under_top_bar() {
        let menus = Menus {
            top: vec![
                entry("Home", Some("https://example.org/")),
                entry("About", None),
            ],
            others: Vec::new(),
        };
        let mut notes = Vec::new();
        let result = with_menus("body text", &menus, true, &mut notes);
        assert_eq!(
            result,
            "## Top bar\n\n| [Home](https://example.org/) | About |\n|---|---|\n\nbody text"
        );
        assert!(notes.is_empty());
        let without_top = with_menus("body text", &menus, false, &mut notes);
        assert_eq!(without_top, "body text");
    }

    #[test]
    fn nav_placeholders_become_labelled_tables() {
        let menus = Menus {
            top: Vec::new(),
            others: vec![
                Menu {
                    label: "Main".into(),
                    entries: vec![entry("A", Some("https://example.org/a")), entry("B", None)],
                },
                Menu {
                    label: "Copy".into(),
                    entries: vec![entry("A", Some("https://example.org/a")), entry("B", None)],
                },
                Menu {
                    label: "Sub".into(),
                    entries: vec![
                        entry("C", Some("https://example.org/a")),
                        entry("D", Some("https://example.org/d")),
                    ],
                },
            ],
        };
        let mut notes = Vec::new();
        let body = "start RPNAV0 middle RPNAV1 and RPNAV2 end RPNAV9";
        let result = with_menus(body, &menus, false, &mut notes);
        assert_eq!(
            result,
            "start **Main:**\n\n| [A](https://example.org/a) | B |\n|---|---| middle  and **Sub:**\n\n| [C](https://example.org/a) | [D](https://example.org/d) |\n|---|---| end "
        );
        assert!(notes.is_empty());
    }

    #[test]
    fn a_menu_without_a_label_is_a_table_alone() {
        let menus = Menus {
            top: Vec::new(),
            others: vec![Menu {
                label: String::new(),
                entries: vec![entry("A", Some("https://example.org/a"))],
            }],
        };
        let mut notes = Vec::new();
        let result = with_menus("RPNAV0", &menus, false, &mut notes);
        assert_eq!(result, "| [A](https://example.org/a) |\n|---|");
    }

    #[test]
    fn out_of_range_tokens_disappear() {
        let menus = Menus::default();
        let mut notes = Vec::new();
        assert_eq!(
            with_menus("a RPNAV0 b RPNAV99 c", &menus, false, &mut notes),
            "a  b  c"
        );
        assert_eq!(
            with_menus("RPNAV-1 and RPNAV", &menus, false, &mut notes),
            "RPNAV-1 and RPNAV"
        );
    }
}
