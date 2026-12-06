//! Palette search over the analysis: threads, frames and classes. File and symbol scopes need the
//! user's source folder, so the desktop app adds those hits and ranks them with the same scoring.

use serde::{Deserialize, Serialize};

use crate::HeapDump;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    Thread,
    Frame,
    Class,
    File,
    Symbol,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SearchQuery {
    pub text: String,
    pub scopes: Vec<Scope>,
    pub limit: usize,
}

/// Where a hit leads. Serialised without a tag, so the UI tells variants apart by their keys.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum NavTarget {
    Thread {
        thread: u32,
        #[serde(skip_serializing_if = "Option::is_none")]
        frame: Option<usize>,
    },
    File {
        file: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        line: Option<u32>,
    },
    Class {
        class_name: String,
    },
    Object {
        object: u64,
    },
}

#[derive(Debug, Clone, Serialize)]
pub struct SearchHit {
    pub kind: &'static str,
    pub label: String,
    pub detail: String,
    pub target: NavTarget,
    pub score: u32,
}

/// Raw matches kept per scope before ranking, so a one-letter query cannot build a huge list.
const MAX_RAW: usize = 10_000;

fn word_start(h: &[char], i: usize) -> bool {
    i == 0 || matches!(h[i - 1], '.' | '$' | '-' | '_' | ' ' | '/' | '#')
}

/// Case-insensitive match quality, `None` when `needle` is absent. Exact beats prefix beats
/// word-start beats substring; among equals the shorter text wins.
pub fn score(haystack: &str, needle: &str) -> Option<u32> {
    let h: Vec<char> = haystack.to_lowercase().chars().collect();
    let n: Vec<char> = needle.to_lowercase().chars().collect();
    if n.is_empty() || n.len() > h.len() {
        return None;
    }
    let tier = if h == n {
        4
    } else {
        let mut best = 0;
        for i in 0..=h.len() - n.len() {
            if h[i..i + n.len()] == n[..] {
                best = best.max(if i == 0 {
                    3
                } else if word_start(&h, i) {
                    2
                } else {
                    1
                });
            }
        }
        best
    };
    (tier > 0).then(|| tier * 1000 + 999u32.saturating_sub(h.len().min(999) as u32))
}

/// Best score first, ties by label, cut to `limit`.
pub fn rank(mut hits: Vec<SearchHit>, limit: usize) -> Vec<SearchHit> {
    hits.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.label.cmp(&b.label)));
    hits.truncate(limit);
    hits
}

fn simple(class: &str) -> &str {
    class.rsplit(['.', '$']).next().unwrap_or(class)
}

impl HeapDump {
    /// Thread, frame and class hits for `q`; the other scopes are ignored here.
    // shortcut: scans every thread and frame per call (~ms at 2,000x200); index names if typing lags.
    pub fn search(&self, q: &SearchQuery) -> Vec<SearchHit> {
        let needle = q.text.trim();
        let has = |s| q.scopes.contains(&s);
        let mut hits = Vec::new();
        if needle.is_empty() {
            return hits;
        }
        if has(Scope::Thread) || has(Scope::Frame) {
            let (mut nt, mut nf) = (0, 0);
            for t in self.threads() {
                if has(Scope::Thread)
                    && nt < MAX_RAW
                    && let Some(score) = score(&t.name, needle)
                {
                    nt += 1;
                    hits.push(SearchHit {
                        kind: "thread",
                        label: t.name.clone(),
                        detail: format!("Thread {}", t.serial),
                        target: NavTarget::Thread {
                            thread: t.serial,
                            frame: None,
                        },
                        score,
                    });
                }
                if !has(Scope::Frame) {
                    continue;
                }
                for (i, f) in t.frames.iter().enumerate() {
                    if nf >= MAX_RAW {
                        break;
                    }
                    let label = format!("{}.{}", f.class_name, f.method);
                    if let Some(score) = score(&label, needle) {
                        nf += 1;
                        hits.push(SearchHit {
                            kind: "frame",
                            label,
                            detail: format!(
                                "in {}{}",
                                t.name,
                                f.line.map_or(String::new(), |l| format!(", line {l}"))
                            ),
                            target: NavTarget::Thread {
                                thread: t.serial,
                                frame: Some(i),
                            },
                            score,
                        });
                    }
                }
            }
        }
        if has(Scope::Class) {
            let all = self.histogram_cache.get_or_init(|| self.histogram());
            hits.extend(
                all.iter()
                    .filter_map(|r| {
                        let s = score(simple(&r.class_name), needle)
                            .max(score(&r.class_name, needle))?;
                        Some(SearchHit {
                            kind: "class",
                            label: r.class_name.clone(),
                            detail: format!("{} objects", r.objects),
                            target: NavTarget::Class {
                                class_name: r.class_name.clone(),
                            },
                            score: s,
                        })
                    })
                    .take(MAX_RAW),
            );
        }
        rank(hits, q.limit)
    }
}
