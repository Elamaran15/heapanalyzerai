//! Ordered list of source indexes; for every lookup the first source that answers wins.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use code_index::{CodeAnchor, Target, Unresolved};
use heap_core::code::LineFact;
use heap_core::search::{Scope, SearchHit};
use heap_ingest::sources::Source;

use crate::sources::{LineAnnotation, SourceFile, SourceIndex, SourceTreeNode};

#[derive(serde::Serialize, Debug)]
pub struct Coverage {
    pub class: String,
    pub path: Option<String>,
    pub reason: Option<String>,
}

pub struct SourceSet {
    pub items: Vec<(Source, Arc<SourceIndex>)>,
}

/// Keychain key of a git URL: its authority without userinfo, as in the source label.
pub fn host_of(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    authority.rsplit('@').next().unwrap_or("").to_owned()
}

impl SourceSet {
    /// Every package your connected sources declare: what counts as "your code" when you have not set it.
    pub fn packages(&self) -> std::collections::BTreeSet<String> {
        self.indexes().flat_map(SourceIndex::packages).collect()
    }

    fn indexes(&self) -> impl Iterator<Item = &SourceIndex> {
        self.items.iter().map(|(_, ix)| ix.as_ref())
    }

    /// For each class: the file that holds it, or why none does, so no class of yours is silently missing.
    pub fn coverage(&self, classes: &[String]) -> Vec<Coverage> {
        classes
            .iter()
            .map(|c| match self.anchor(c, None) {
                Ok(a) => Coverage {
                    class: c.clone(),
                    path: Some(a.path),
                    reason: None,
                },
                Err(u) => {
                    let simple = c
                        .split('$')
                        .next()
                        .unwrap_or(c)
                        .rsplit('.')
                        .next()
                        .unwrap_or(c);
                    let reason = if u.reason.starts_with("no source") {
                        self.why_missing(c).unwrap_or_else(|| {
                            format!("No file named {simple}.java in your source folders.")
                        })
                    } else {
                        u.reason
                    };
                    Coverage {
                        class: c.clone(),
                        path: None,
                        reason: Some(reason),
                    }
                }
            })
            .collect()
    }

    pub fn why_missing(&self, class_name: &str) -> Option<String> {
        self.indexes().find_map(|ix| ix.why_missing(class_name))
    }

    pub fn read_for_class(&self, class_name: &str) -> Option<SourceFile> {
        self.indexes().find_map(|ix| ix.read_for_class(class_name))
    }

    /// The file on disk behind a relative source path, from the first source that has it.
    pub fn file_path(&self, rel: &str) -> Option<std::path::PathBuf> {
        self.indexes()
            .map(|ix| ix.root().join(rel))
            .find(|p| p.is_file())
    }

    pub fn read_path(&self, rel: &str) -> Option<SourceFile> {
        self.indexes().find_map(|ix| ix.read_path(rel))
    }

    pub fn anchor(&self, class: &str, member: Option<&str>) -> Result<CodeAnchor, Unresolved> {
        let mut first_err = None;
        for ix in self.indexes() {
            match ix.anchor(class, member) {
                Ok(a) => return Ok(a),
                Err(e) => {
                    first_err.get_or_insert(e);
                }
            }
        }
        Err(first_err.unwrap_or(Unresolved {
            reason: "no source folder chosen".into(),
        }))
    }

    pub fn definition(&self, path: &str, line: u32, col: u32) -> Vec<Target> {
        let mut all = self.indexes().map(|ix| ix.definition(path, line, col));
        all.find(|t| !t.is_empty()).unwrap_or_default()
    }

    pub fn references(&self, path: &str, line: u32, col: u32) -> Vec<Target> {
        let mut all = self.indexes().map(|ix| ix.references(path, line, col));
        all.find(|t| !t.is_empty()).unwrap_or_default()
    }

    pub fn annotations(&self, path: &str, facts: &[LineFact]) -> Option<Vec<LineAnnotation>> {
        self.indexes().find_map(|ix| ix.annotations(path, facts))
    }

    pub fn search(&self, needle: &str, scopes: &[Scope]) -> Vec<SearchHit> {
        self.indexes()
            .flat_map(|ix| ix.search(needle, scopes))
            .collect()
    }

    /// Union by relative path; a path two sources share shows the first source's numbers.
    pub fn tree(
        &self,
        facts: &[LineFact],
        fields: &HashMap<String, u64>,
        kept: &dyn Fn(&[u64]) -> Option<u64>,
        hot_only: bool,
    ) -> Vec<SourceTreeNode> {
        let mut merged = BTreeMap::new();
        for node in self
            .indexes()
            .flat_map(|ix| ix.tree(facts, fields, kept, hot_only))
        {
            merged.entry(node.path.clone()).or_insert(node);
        }
        merged.into_values().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use heap_ingest::sources::SourceSpec;
    use std::fs;
    use std::path::PathBuf;

    fn item(tag: &str, body: &str) -> (PathBuf, (Source, Arc<SourceIndex>)) {
        let root = std::env::temp_dir().join(format!("heapai-set-{}-{tag}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let file = root.join("com/x/A.java");
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, format!("package com.x; class A {{ /* {body} */ }}")).unwrap();
        let path = root.display().to_string();
        let ix = Arc::new(SourceIndex::build(&path).unwrap());
        let src = Source {
            id: tag.into(),
            spec: SourceSpec::Folder { path: path.clone() },
            dir: root.clone(),
            label: path,
            skipped: 0,
        };
        (root, (src, ix))
    }

    #[test]
    fn first_source_wins_and_reorder_flips_it() {
        let (r1, a) = item("a", "first");
        let (r2, b) = item("b", "second");
        let mut set = SourceSet { items: vec![a, b] };
        assert!(
            set.read_for_class("com.x.A")
                .unwrap()
                .text
                .contains("first")
        );
        set.items.reverse();
        assert!(
            set.read_for_class("com.x.A")
                .unwrap()
                .text
                .contains("second")
        );
        let tree = set.tree(&[], &HashMap::new(), &|_| None, false);
        let files: Vec<_> = tree.iter().filter(|n| !n.dir).collect();
        assert_eq!(files.len(), 1);
        assert_eq!(set.items.iter().map(|(_, ix)| ix.len()).sum::<usize>(), 2);
        let _ = (fs::remove_dir_all(r1), fs::remove_dir_all(r2));
    }

    #[test]
    fn host_drops_userinfo_and_path() {
        assert_eq!(
            host_of("https://tok@git.example.com:8443/a/b.git?x"),
            "git.example.com:8443"
        );
    }
}
