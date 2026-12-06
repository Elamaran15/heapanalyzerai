//! The in-memory index: parsed declarations per file, looked up by binary name.

use crate::parse::{FileDecls, parse_file};
use rayon::prelude::*;
use serde::Serialize;
use std::collections::HashMap;

/// One source file handed in by the caller. Lower `priority` number wins on duplicate declarations.
pub struct Entry {
    pub source_id: u32,
    pub priority: u32,
    pub rel_path: String,
    pub text: String,
}

/// Ordered weakest first, so a chain's confidence is the `min` of its links.
#[derive(Serialize, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Confidence {
    Possible,
    Likely,
    Exact,
}

#[derive(Serialize, Clone, PartialEq, Debug)]
pub struct CodeAnchor {
    pub path: String,
    pub line: u32,
    pub confidence: Confidence,
    pub source: &'static str,
    /// Binary name of the declaring type (a superclass for an inherited field).
    pub class_name: String,
}

#[derive(Serialize, Clone, PartialEq, Debug)]
pub struct Unresolved {
    pub reason: String,
}

pub(crate) struct File {
    pub priority: u32,
    pub rel_path: String,
    pub decls: FileDecls,
}

/// (file, type, line, is_method)
pub(crate) type MemberDecl = (usize, usize, u32, bool);

pub struct Index {
    pub(crate) files: Vec<File>,
    /// Binary name -> (file, type) for every declaration of it.
    pub(crate) by_binary: HashMap<String, Vec<(usize, usize)>>,
    /// rel_path -> file; the first entry wins if a path repeats.
    pub(crate) by_path: HashMap<String, usize>,
    /// Field or method name -> (file, type, line, is_method) for every declaration of it.
    pub(crate) by_member: HashMap<Box<str>, Vec<MemberDecl>>,
}

/// Parses every entry in parallel; the texts are dropped once parsed.
pub fn build(entries: Vec<Entry>) -> Index {
    let files: Vec<File> = entries
        .into_par_iter()
        .map(|e| File {
            priority: e.priority,
            rel_path: e.rel_path.replace('\\', "/"),
            decls: parse_file(&e.text),
        })
        .collect();
    let mut by_binary: HashMap<String, Vec<(usize, usize)>> = HashMap::new();
    let mut by_path = HashMap::new();
    let mut by_member: HashMap<Box<str>, Vec<_>> = HashMap::new();
    for (f, file) in files.iter().enumerate() {
        by_path.entry(file.rel_path.clone()).or_insert(f);
        for (t, ty) in file.decls.types.iter().enumerate() {
            by_binary.entry(ty.binary.clone()).or_default().push((f, t));
            let fields = ty.fields.iter().map(|(n, l, _)| (n, *l, false));
            for (n, l, m) in fields.chain(ty.methods.iter().map(|(n, l, _)| (n, *l, true))) {
                by_member
                    .entry(n.as_str().into())
                    .or_default()
                    .push((f, t, l, m));
            }
        }
    }
    Index {
        files,
        by_binary,
        by_path,
        by_member,
    }
}

impl Index {
    /// Number of indexed files.
    pub fn len(&self) -> usize {
        self.files.len()
    }

    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    /// The top-level class a file declares by name: its parsed package plus the file stem.
    pub fn top_level_class(&self, path: &str) -> Option<String> {
        let f = &self.files[*self.by_path.get(&path.replace('\\', "/"))?];
        let name = f.rel_path.rsplit('/').next()?.strip_suffix(".java")?;
        let pkg = &f.decls.package;
        Some(if pkg.is_empty() {
            name.to_string()
        } else {
            format!("{pkg}.{name}")
        })
    }
}
