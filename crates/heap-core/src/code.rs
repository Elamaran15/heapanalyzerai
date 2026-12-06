//! Per-line facts about source classes taken from the dump's stacks: the crash line, frame lines and
//! the objects frames hold. The desktop app maps them onto the user's source files.

use std::collections::BTreeSet;

use crate::HeapDump;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FactKind {
    Crash,
    Frame,
    Local,
}

#[derive(Debug, Clone)]
pub struct LineFact {
    /// As the frame reports it, so nested classes keep their `$`.
    pub class_name: String,
    pub line: u32,
    pub kind: FactKind,
    pub thread: u32,
    pub object_id: Option<u64>,
    pub bytes: Option<u64>,
    /// Method name for crash/frame facts, the object's class for locals. Heap text: untrusted.
    pub label: String,
}

impl HeapDump {
    /// One fact per frame with a known line, plus one per local that frame holds. Every line comes
    /// straight from a stack frame, so none is a guess. Computed once per size model.
    pub fn line_facts(&self) -> &[LineFact] {
        self.line_facts_cache.get_or_init(|| {
            let threads = self.threads();
            let crash = self.crash_site().map(|c| (c.thread_serial, c.frame_index));
            let mut out = Vec::new();
            for t in threads {
                for (i, f) in t.frames.iter().enumerate() {
                    let Some(line) = f.line else { continue };
                    let kind = if crash == Some((t.serial, i)) {
                        FactKind::Crash
                    } else {
                        FactKind::Frame
                    };
                    out.push(LineFact {
                        class_name: f.class_name.clone(),
                        line,
                        kind,
                        thread: t.serial,
                        object_id: None,
                        bytes: None,
                        label: f.method.clone(),
                    });
                    for &id in &f.locals {
                        // Size and class only: no String preview is decoded for a fact nobody shows.
                        let (label, bytes) =
                            self.index.find(id).map_or(("?".to_string(), 0), |e| {
                                (self.class_name_of(e).to_string(), self.shallow_size(e))
                            });
                        out.push(LineFact {
                            class_name: f.class_name.clone(),
                            line,
                            kind: FactKind::Local,
                            thread: t.serial,
                            object_id: Some(id),
                            bytes: Some(bytes),
                            label,
                        });
                    }
                }
            }
            out
        })
    }
}

/// Distinct thread serials among `facts`, ascending.
pub fn thread_serials<'a>(facts: impl IntoIterator<Item = &'a LineFact>) -> Vec<u32> {
    facts
        .into_iter()
        .map(|f| f.thread)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}
