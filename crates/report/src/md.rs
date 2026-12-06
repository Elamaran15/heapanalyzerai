//! Ticket text (FR-RPT-02): GitHub / Azure DevOps (GFM), Linear (GFM without tables) and Jira wiki markup.

use crate::Block;

/// Escapes `specials` with a backslash; control characters (newlines too) become spaces so a
/// dump string can never start a new line, heading or table row.
fn esc(s: &str, special: impl Fn(char) -> bool) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        let c = if c.is_control() { ' ' } else { c };
        if special(c) {
            o.push('\\');
        }
        o.push(c);
    }
    o
}

/// GFM: every ASCII punctuation character, which stops HTML, links, bare-URL and `www.` autolinks,
/// images, emphasis, code spans, math, table cells and mentions.
pub(crate) fn gfm_esc(s: &str) -> String {
    esc(s, |c| c.is_ascii_punctuation())
}

/// Jira wiki: links `[..]`, images `!..!`, macros `{..}`, tables `|`, mentions `[~..]`, text
/// effects, and `:` so `scheme://` cannot autolink.
pub(crate) fn jira_esc(s: &str) -> String {
    esc(s, |c| "\\*_-+^~?[]{}|!#@:".contains(c))
}

/// A fence longer than any backtick run inside `code`.
fn fence(code: &str) -> String {
    let longest = code.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    "`".repeat(longest.max(2) + 1)
}

pub(crate) fn gfm(blocks: &[Block], tables: bool) -> String {
    let mut o = String::new();
    for b in blocks {
        match b {
            Block::H(n, t) => {
                o.push_str(&format!("{} {}\n\n", "#".repeat(*n as usize), gfm_esc(t)))
            }
            Block::P(t) => o.push_str(&format!("{}\n\n", gfm_esc(t))),
            Block::List(ordered, items) => {
                for (i, it) in items.iter().enumerate() {
                    let mark = if *ordered {
                        format!("{}.", i + 1)
                    } else {
                        "-".into()
                    };
                    o.push_str(&format!("{mark} {}\n", gfm_esc(it)));
                }
                o.push('\n');
            }
            Block::Table(head, rows) if tables => {
                let row = |r: &[String]| {
                    let cells: Vec<String> = r.iter().map(|c| gfm_esc(c)).collect();
                    format!("| {} |\n", cells.join(" | "))
                };
                o.push_str(&row(head));
                o.push_str(&format!("|{}\n", " --- |".repeat(head.len())));
                for r in rows {
                    o.push_str(&row(r));
                }
                o.push('\n');
            }
            Block::Table(head, rows) => {
                for r in rows {
                    let cells: Vec<String> = head
                        .iter()
                        .zip(r)
                        .map(|(h, c)| format!("{}: {}", gfm_esc(h), gfm_esc(c)))
                        .collect();
                    o.push_str(&format!("- {}\n", cells.join(" · ")));
                }
                o.push('\n');
            }
            Block::Code(c) => {
                let f = fence(c);
                o.push_str(&format!("{f}java\n{c}\n{f}\n\n"));
            }
        }
    }
    o
}

pub(crate) fn jira(blocks: &[Block]) -> String {
    let mut o = String::new();
    for b in blocks {
        match b {
            Block::H(n, t) => o.push_str(&format!("h{n}. {}\n\n", jira_esc(t))),
            Block::P(t) => o.push_str(&format!("{}\n\n", jira_esc(t))),
            Block::List(ordered, items) => {
                let mark = if *ordered { "#" } else { "*" };
                for it in items {
                    o.push_str(&format!("{mark} {}\n", jira_esc(it)));
                }
                o.push('\n');
            }
            Block::Table(head, rows) => {
                let cells = |r: &[String]| r.iter().map(|c| jira_esc(c)).collect::<Vec<_>>();
                o.push_str(&format!("||{}||\n", cells(head).join("||")));
                for r in rows {
                    o.push_str(&format!("|{}|\n", cells(r).join("|")));
                }
                o.push('\n');
            }
            // Our own static examples (`&'static str`), which never contain `{code}`.
            Block::Code(c) => o.push_str(&format!("{{code:java}}\n{c}\n{{code}}\n\n")),
        }
    }
    o
}
