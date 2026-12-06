//! Minimal source-folder index: maps a Java class name to its `.java` file by
//! package path. Read-only; nothing in the folder is ever executed.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

use code_index::{CodeAnchor, Confidence, Entry, Target, Unresolved};
use heap_core::code::{FactKind, LineFact, thread_serials};
use heap_core::search::{NavTarget, Scope, SearchHit, score};
use serde::Serialize;

const SKIP_DIRS: &[&str] = &[
    ".git",
    ".svn",
    "target",
    "build",
    "node_modules",
    ".gradle",
    ".idea",
    "out",
];
const MAX_FILES: usize = 200_000;
const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024;
const MAX_NODES: usize = 5_000;
const MAX_ANNOTATIONS: usize = 2_000;

pub struct SourceIndex {
    root: PathBuf,
    /// Forward-slash relative paths, e.g. `src/main/java/com/acme/Foo.java`.
    files: Vec<(String, PathBuf)>,
    code: code_index::Index,
}

#[derive(Serialize)]
pub struct SourceFile {
    pub path: String,
    pub text: String,
    pub anchor: CodeAnchor,
}

#[derive(Serialize, Debug)]
pub struct SourceTreeNode {
    pub path: String,
    pub dir: bool,
    pub bytes_held: Option<u64>,
    pub thread_count: usize,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct LineAnnotation {
    pub line: u32,
    pub kind: &'static str,
    pub threads: Vec<u32>,
    pub bytes: Option<u64>,
    pub label: String,
    pub confidence: &'static str,
    pub object_id: Option<u64>,
    pub variable: Option<String>,
}

/// Facts grouped by outer class, so `Foo$Bar` lines land in `Foo.java`.
fn by_class(facts: &[LineFact]) -> HashMap<&str, Vec<&LineFact>> {
    let mut m: HashMap<&str, Vec<&LineFact>> = HashMap::new();
    for f in facts {
        m.entry(f.class_name.split('$').next().unwrap_or(&f.class_name))
            .or_default()
            .push(f);
    }
    m
}

/// The class a file declares: the longest dotted tail of its path that some fact names, so a
/// default-package `Foo` never claims `com/acme/Foo.java`.
fn class_entry<'a, K, V>(rel: &str, m: &'a HashMap<K, V>) -> Option<&'a V>
where
    K: std::borrow::Borrow<str> + std::hash::Hash + Eq,
{
    let segs: Vec<&str> = rel
        .strip_suffix(".java")
        .unwrap_or(rel)
        .split('/')
        .collect();
    (0..segs.len()).find_map(|i| m.get(segs[i..].join(".").as_str()))
}

/// Source text even when it is not UTF-8 (a Windows-1252 comment): the code still indexes and shows.
fn read_text(path: &Path) -> Option<String> {
    // shortcut: not UTF-8 is read as Latin-1, right for most Windows-1252 text; upgrade if other encodings show up.
    fs::read(path).ok().map(|b| {
        String::from_utf8(b).unwrap_or_else(|e| e.into_bytes().iter().map(|&c| c as char).collect())
    })
}

impl SourceIndex {
    /// The package of every indexed `.java` file; files in the default package have none.
    pub fn packages(&self) -> std::collections::BTreeSet<String> {
        self.files
            .iter()
            .filter(|(rel, _)| rel.ends_with(".java"))
            .filter_map(|(rel, _)| {
                self.class_of(rel)
                    .rsplit_once('.')
                    .map(|(p, _)| p.to_owned())
            })
            .collect()
    }

    /// `m`'s entry for the class a file declares (its `package` line), else for its path: folders need
    /// not mirror the package.
    fn lookup<'a, K, V>(&self, rel: &str, m: &'a HashMap<K, V>) -> Option<&'a V>
    where
        K: std::borrow::Borrow<str> + std::hash::Hash + Eq,
    {
        m.get(self.class_of(rel).as_str())
            .or_else(|| class_entry(rel, m))
    }

    fn facts_for<'a>(
        &self,
        rel: &str,
        m: &'a HashMap<&str, Vec<&'a LineFact>>,
    ) -> &'a [&'a LineFact] {
        self.lookup(rel, m).map_or(&[], Vec::as_slice)
    }

    /// The declared top-level class; unparsable files fall back to the Maven/Gradle path rule.
    fn class_of(&self, rel: &str) -> String {
        self.code.top_level_class(rel).unwrap_or_else(|| {
            let rel = rel.strip_suffix(".java").unwrap_or(rel);
            let rel = rel.find("/java/").map_or(rel, |i| &rel[i + 6..]);
            rel.replace('/', ".")
        })
    }

    /// Text of an indexed file within the size cap; anything else is `None` (no path traversal).
    fn read_indexed(&self, rel: &str) -> Option<String> {
        let (_, path) = self.files.iter().find(|(r, _)| r == rel)?;
        if fs::metadata(path).ok()?.len() > MAX_FILE_BYTES {
            return None;
        }
        read_text(path)
    }

    /// Files (and the folders above them) that hold heap facts or a field a finding cites, or every
    /// file when `hot_only` is false. `fields` maps an outer class to the bytes its cited fields hold;
    /// `kept` gives what a set of locals keeps alive (as Threads shows it), `None` falls back to own sizes.
    // shortcut: at most 5,000 files, in path order; add paging when a tree view needs the rest.
    pub fn tree(
        &self,
        facts: &[LineFact],
        fields: &HashMap<String, u64>,
        kept: &dyn Fn(&[u64]) -> Option<u64>,
        hot_only: bool,
    ) -> Vec<SourceTreeNode> {
        let m = by_class(facts);
        let mut out = BTreeMap::new();
        let mut files: Vec<&String> = self.files.iter().map(|(rel, _)| rel).collect();
        files.sort();
        for rel in files {
            let fs = self.facts_for(rel, &m);
            let field = self.lookup(rel, fields).copied();
            if hot_only && fs.is_empty() && field.is_none() {
                continue;
            }
            // An object held on several lines or threads counts once.
            let mut seen = BTreeSet::new();
            let own: Vec<u64> = fs
                .iter()
                .filter(|f| f.kind == FactKind::Local && seen.insert(f.object_id))
                .filter_map(|f| f.bytes)
                .collect();
            let ids: Vec<u64> = seen.into_iter().flatten().collect();
            let locals = (!own.is_empty()).then(|| kept(&ids).unwrap_or(own.iter().sum()));
            let held: Vec<u64> = locals.into_iter().chain(field).collect();
            out.insert(
                rel.clone(),
                SourceTreeNode {
                    path: rel.clone(),
                    dir: false,
                    bytes_held: (!held.is_empty()).then(|| held.iter().sum()),
                    thread_count: thread_serials(fs.iter().copied()).len(),
                },
            );
            if out.len() >= MAX_NODES {
                break;
            }
        }
        let dirs: BTreeSet<String> = out
            .keys()
            .flat_map(|p| {
                p.match_indices('/')
                    .map(|(i, _)| p[..i].to_string())
                    .collect::<Vec<_>>()
            })
            .collect();
        for d in dirs {
            out.insert(
                d.clone(),
                SourceTreeNode {
                    path: d,
                    dir: true,
                    bytes_held: None,
                    thread_count: 0,
                },
            );
        }
        out.into_values().collect()
    }

    /// Annotations for one indexed file; `None` when `path` is not a file of this index.
    pub fn annotations(&self, path: &str, facts: &[LineFact]) -> Option<Vec<LineAnnotation>> {
        self.files.iter().find(|(rel, _)| rel == path)?;
        let m = by_class(facts);
        let fs = self.facts_for(path, &m);
        let mut out = Vec::new();
        for (kind, name) in [
            (FactKind::Crash, "crash"),
            (FactKind::Frame, "frame"),
            (FactKind::Local, "local"),
        ] {
            // One annotation per line (crash/frame) or per line and object (local), threads merged.
            let mut groups: BTreeMap<(u32, Option<u64>), Vec<&LineFact>> = BTreeMap::new();
            for f in fs.iter().filter(|f| f.kind == kind) {
                groups.entry((f.line, f.object_id)).or_default().push(f);
            }
            out.extend(
                groups
                    .into_iter()
                    .map(|((line, object_id), g)| LineAnnotation {
                        line,
                        kind: name,
                        threads: thread_serials(g.iter().copied()),
                        bytes: g[0].bytes,
                        label: g[0].label.clone(),
                        // Every line is a stack frame's own line number.
                        confidence: "exact",
                        object_id,
                        variable: None,
                    }),
            );
        }
        out.sort_by_key(|a| a.line);
        out.truncate(MAX_ANNOTATIONS);
        Some(out)
    }

    /// File hits match the path; symbol hits match the top-level class name (methods need a source parser).
    pub fn search(&self, needle: &str, scopes: &[Scope]) -> Vec<SearchHit> {
        let (file, symbol) = (
            scopes.contains(&Scope::File),
            scopes.contains(&Scope::Symbol),
        );
        self.files
            .iter()
            .filter_map(|(rel, _)| {
                let class = self.class_of(rel);
                let simple = class.rsplit('.').next().unwrap_or(&class).to_string();
                if file {
                    let name = rel.rsplit('/').next().unwrap_or(rel);
                    let s = score(name, needle).max(score(rel, needle))?;
                    Some(SearchHit {
                        kind: "file",
                        label: name.into(),
                        detail: rel.clone(),
                        target: NavTarget::File {
                            file: class,
                            line: None,
                        },
                        score: s,
                    })
                } else if symbol {
                    let s = score(&simple, needle)?;
                    Some(SearchHit {
                        kind: "symbol",
                        label: simple,
                        detail: class.clone(),
                        target: NavTarget::File {
                            file: class,
                            line: None,
                        },
                        score: s,
                    })
                } else {
                    None
                }
            })
            .collect()
    }

    pub fn build(root: &str) -> Result<Self, String> {
        let root = PathBuf::from(root);
        if !root.is_dir() {
            return Err(format!("{} is not a folder", root.display()));
        }
        let mut files = Vec::new();
        let mut stack = vec![root.clone()];
        'walk: while let Some(dir) = stack.pop() {
            let Ok(rd) = fs::read_dir(&dir) else { continue };
            for entry in rd.flatten() {
                let Ok(ft) = entry.file_type() else { continue };
                // Never follow symlinks out of the chosen folder.
                if ft.is_symlink() {
                    continue;
                }
                let path = entry.path();
                let name = entry.file_name().to_string_lossy().to_string();
                if ft.is_dir() {
                    if !SKIP_DIRS.contains(&name.as_str()) {
                        stack.push(path);
                    } else if name == "target" || name == "build" {
                        // Build output stays out, except code generated at build time (openapi, protobuf, ...).
                        for g in ["generated-sources", "generated"] {
                            if path.join(g).is_dir() {
                                stack.push(path.join(g));
                            }
                        }
                    }
                } else if name.ends_with(".java") {
                    let rel = path
                        .strip_prefix(&root)
                        .unwrap_or(&path)
                        .to_string_lossy()
                        .replace('\\', "/");
                    files.push((rel, path));
                    if files.len() >= MAX_FILES {
                        break 'walk;
                    }
                }
            }
        }
        let entries = files
            .iter()
            .filter(|(_, p)| fs::metadata(p).is_ok_and(|m| m.len() <= MAX_FILE_BYTES))
            .filter_map(|(rel, p)| {
                Some(Entry {
                    source_id: 0,
                    priority: 0,
                    rel_path: rel.clone(),
                    text: read_text(p)?,
                })
            })
            .collect();
        let code = code_index::build(entries);
        Ok(SourceIndex { root, files, code })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn len(&self) -> usize {
        self.files.len()
    }

    pub fn anchor(&self, class: &str, member: Option<&str>) -> Result<CodeAnchor, Unresolved> {
        self.code.code_anchor(class, member)
    }

    /// Why a class has no source when a file of its name is in the folder: the reader could not take
    /// that class from it (another package line, or syntax it does not know). `None` when no such file.
    pub fn why_missing(&self, class_name: &str) -> Option<String> {
        let outer = class_name.split('$').next().unwrap_or(class_name);
        let simple = outer.rsplit('.').next().unwrap_or(outer);
        let want = format!("{simple}.java");
        let (rel, _) = self
            .files
            .iter()
            .find(|(rel, _)| rel.rsplit('/').next() == Some(want.as_str()))?;
        Some(format!(
            "{rel} is in your source folder, but {outer} could not be read from it: its package line may name another package, or it uses syntax the reader does not know yet."
        ))
    }

    /// `com.acme.Foo$Bar` -> the file declaring it, with how sure the match is.
    pub fn read_for_class(&self, class_name: &str) -> Option<SourceFile> {
        let anchor = self.anchor(class_name, None).ok()?;
        let text = self.read_indexed(&anchor.path)?;
        Some(SourceFile {
            path: anchor.path.clone(),
            text,
            anchor,
        })
    }

    /// An indexed file by its relative path (navigation hits name files; the class rule may pick
    /// another file for the same class). Anchored at its top-level class when the class rule picks
    /// this file, else `possible` at line 1. Any other path is `None`.
    pub fn read_path(&self, rel: &str) -> Option<SourceFile> {
        let text = self.read_indexed(rel)?;
        let class_name = self.class_of(rel);
        let anchor = self
            .anchor(&class_name, None)
            .ok()
            .filter(|a| a.path == rel)
            .unwrap_or(CodeAnchor {
                path: rel.to_string(),
                line: 1,
                confidence: Confidence::Possible,
                source: "repo",
                class_name,
            });
        Some(SourceFile {
            path: rel.to_string(),
            text,
            anchor,
        })
    }

    pub fn definition(&self, path: &str, line: u32, col: u32) -> Vec<Target> {
        match self.read_indexed(path) {
            Some(text) => self.code.definition(path, &text, line, col),
            None => vec![],
        }
    }

    pub fn references(&self, path: &str, line: u32, col: u32) -> Vec<Target> {
        match self.read_indexed(path) {
            Some(text) => self
                .code
                .references(path, &text, line, col, &|p| self.read_indexed(p)),
            None => vec![],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fact(
        class: &str,
        line: u32,
        kind: FactKind,
        thread: u32,
        object: Option<u64>,
        bytes: Option<u64>,
        label: &str,
    ) -> LineFact {
        LineFact {
            class_name: class.into(),
            line,
            kind,
            thread,
            object_id: object,
            bytes,
            label: label.into(),
        }
    }

    fn tmp_sources(tag: &str) -> (PathBuf, SourceIndex) {
        let root = std::env::temp_dir().join(format!("heapai-src-{}-{tag}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for f in [
            "src/main/java/com/acme/Foo.java",
            "src/main/java/com/acme/Bar.java",
            "src/main/java/Foo.java",
            "build/Gen.java",
        ] {
            fs::create_dir_all(root.join(f).parent().unwrap()).unwrap();
            let name = f.rsplit('/').next().unwrap().trim_end_matches(".java");
            let pkg = if f.contains("com/acme") {
                "package com.acme;"
            } else {
                ""
            };
            fs::write(root.join(f), format!("{pkg} class {name} {{}}")).unwrap();
        }
        let ix = SourceIndex::build(root.to_str().unwrap()).unwrap();
        (root, ix)
    }

    fn facts() -> Vec<LineFact> {
        vec![
            fact("com.acme.Foo", 10, FactKind::Crash, 1, None, None, "run"),
            fact(
                "com.acme.Foo$Inner",
                20,
                FactKind::Frame,
                1,
                None,
                None,
                "go",
            ),
            fact(
                "com.acme.Foo$Inner",
                20,
                FactKind::Frame,
                2,
                None,
                None,
                "go",
            ),
            fact(
                "com.acme.Foo",
                10,
                FactKind::Local,
                1,
                Some(7),
                Some(100),
                "byte[]",
            ),
            fact(
                "com.acme.Foo",
                20,
                FactKind::Local,
                1,
                Some(7),
                Some(100),
                "byte[]",
            ),
            fact(
                "com.acme.Foo",
                20,
                FactKind::Local,
                2,
                Some(8),
                Some(50),
                "java.lang.String",
            ),
        ]
    }

    #[test]
    fn tree_lists_hot_files_with_folders_bytes_and_threads() {
        let (root, ix) = tmp_sources("tree");
        let hot = ix.tree(&facts(), &HashMap::new(), &|_| None, true);
        let paths: Vec<_> = hot.iter().map(|n| (n.path.as_str(), n.dir)).collect();
        // The default-package Foo.java is not com.acme.Foo, and build/ is never indexed.
        assert_eq!(
            paths,
            [
                ("src", true),
                ("src/main", true),
                ("src/main/java", true),
                ("src/main/java/com", true),
                ("src/main/java/com/acme", true),
                ("src/main/java/com/acme/Foo.java", false)
            ]
        );
        // Object 7 is held on two lines but counted once.
        let foo = hot.last().unwrap();
        assert_eq!((foo.bytes_held, foo.thread_count), (Some(150), 2));
        let all = ix.tree(&facts(), &HashMap::new(), &|_| None, false);
        let bar = all.iter().find(|n| n.path.ends_with("Bar.java")).unwrap();
        assert_eq!((bar.bytes_held, bar.thread_count), (None, 0));
        assert!(all.iter().any(|n| n.path == "src/main/java/Foo.java"));
        assert!(ix.tree(&[], &HashMap::new(), &|_| None, true).is_empty());
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn non_utf8_files_and_folders_that_do_not_mirror_the_package_still_match() {
        let root = std::env::temp_dir().join(format!("heapai-src-{}-real", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let latin = root.join("src/main/java/com/acme/Latin.java");
        let flat = root.join("modules/ml-app/Flat.java");
        for p in [&latin, &flat] {
            fs::create_dir_all(p.parent().unwrap()).unwrap();
        }
        // Windows-1252: 0xE9 is "é", not valid UTF-8.
        fs::write(&latin, b"package com.acme; // caf\xE9\nclass Latin {}").unwrap();
        fs::write(&flat, "package com.acme.apps.ml;\nclass Flat {}").unwrap();
        let ix = SourceIndex::build(root.to_str().unwrap()).unwrap();
        let l = ix
            .read_for_class("com.acme.Latin")
            .expect("a Windows-1252 file is still found");
        assert!(
            l.text.contains("class Latin") && l.text.contains("caf\u{e9}"),
            "{}",
            l.text
        );
        assert_eq!(
            ix.read_for_class("com.acme.apps.ml.Flat").map(|f| f.path),
            Some("modules/ml-app/Flat.java".into())
        );
        let facts = vec![
            fact("com.acme.Latin", 2, FactKind::Frame, 1, None, None, "run"),
            fact(
                "com.acme.apps.ml.Flat",
                2,
                FactKind::Local,
                1,
                Some(9),
                Some(48),
                "S3",
            ),
        ];
        let hot: Vec<_> = ix
            .tree(&facts, &HashMap::new(), &|_| None, true)
            .into_iter()
            .filter(|n| !n.dir)
            .map(|n| (n.path, n.bytes_held))
            .collect();
        assert_eq!(
            hot,
            [
                ("modules/ml-app/Flat.java".to_string(), Some(48)),
                ("src/main/java/com/acme/Latin.java".to_string(), None)
            ]
        );
        assert!(
            ix.annotations("modules/ml-app/Flat.java", &facts)
                .is_some_and(|a| !a.is_empty())
        );
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn generated_sources_under_target_and_build_are_found_but_other_output_is_not() {
        let root = std::env::temp_dir().join(format!("heapai-src-{}-gen", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for (f, pkg) in [
            (
                "target/generated-sources/openapi/src/main/java/com/acme/Model.java",
                "com.acme",
            ),
            (
                "mod/build/generated/sources/x/com/acme/Dto.java",
                "com.acme",
            ),
            ("target/classes/com/acme/Copy.java", "com.acme"),
            ("build/Gen.java", ""),
        ] {
            let p = root.join(f);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            let name = f.rsplit('/').next().unwrap().trim_end_matches(".java");
            let decl = if pkg.is_empty() {
                String::new()
            } else {
                format!("package {pkg};")
            };
            fs::write(p, format!("{decl} class {name} {{}}")).unwrap();
        }
        let ix = SourceIndex::build(root.to_str().unwrap()).unwrap();
        assert!(
            ix.read_for_class("com.acme.Model").is_some(),
            "openapi output in target/generated-sources"
        );
        assert!(
            ix.read_for_class("com.acme.Dto").is_some(),
            "Gradle build/generated"
        );
        assert!(
            ix.read_for_class("com.acme.Copy").is_none(),
            "other build output stays out"
        );
        assert_eq!(ix.len(), 2);
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn a_class_not_found_names_a_file_of_the_same_name() {
        let root = std::env::temp_dir().join(format!("heapai-src-{}-why", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let p = root.join("app/src/Calc.java");
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        // Declares another package than the dump's class.
        fs::write(&p, "package com.other;\nclass Calc {}").unwrap();
        let ix = SourceIndex::build(root.to_str().unwrap()).unwrap();
        let why = ix.why_missing("com.acme.Calc$1").unwrap();
        assert!(
            why.contains("app/src/Calc.java") && why.contains("com.acme.Calc"),
            "{why}"
        );
        assert_eq!(ix.why_missing("com.acme.Nowhere"), None);
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn a_file_whose_field_a_finding_cites_is_hot_with_its_bytes() {
        let (root, ix) = tmp_sources("fields");
        // A static map in Bar holds 14 MB; no thread frame touches Bar.
        let fields = HashMap::from([("com.acme.Bar".to_string(), 14_000_000)]);
        let hot = ix.tree(&facts(), &fields, &|_| None, true);
        let bar = hot
            .iter()
            .find(|n| n.path.ends_with("com/acme/Bar.java"))
            .unwrap();
        assert_eq!((bar.bytes_held, bar.thread_count), (Some(14_000_000), 0));
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn a_file_counts_what_its_locals_keep_alive_when_known() {
        let (root, ix) = tmp_sources("kept");
        // Objects 7 and 8 keep 9,000 bytes alive together, though their own sizes are 150.
        let kept = |ids: &[u64]| (ids == [7, 8]).then_some(9_000);
        let hot = ix.tree(&facts(), &HashMap::new(), &kept, true);
        assert_eq!(hot.last().unwrap().bytes_held, Some(9_000));
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn annotations_merge_threads_and_mark_lines_exact() {
        let (root, ix) = tmp_sources("ann");
        let a = ix
            .annotations("src/main/java/com/acme/Foo.java", &facts())
            .unwrap();
        let shape: Vec<_> = a
            .iter()
            .map(|x| (x.line, x.kind, x.threads.clone(), x.bytes, x.object_id))
            .collect();
        assert_eq!(
            shape,
            [
                (10, "crash", vec![1], None, None),
                (10, "local", vec![1], Some(100), Some(7)),
                (20, "frame", vec![1, 2], None, None),
                (20, "local", vec![1], Some(100), Some(7)),
                (20, "local", vec![2], Some(50), Some(8)),
            ]
        );
        assert!(
            a.iter()
                .all(|x| x.confidence == "exact" && x.variable.is_none())
        );
        assert_eq!(a[0].label, "run");
        assert!(
            ix.annotations("src/main/java/com/acme/Bar.java", &facts())
                .unwrap()
                .is_empty()
        );
        assert!(
            ix.annotations("../../etc/passwd", &facts()).is_none(),
            "only indexed files"
        );
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn search_finds_files_and_symbols_without_duplicating() {
        let (root, ix) = tmp_sources("search");
        let f = ix.search("bar", &[Scope::File, Scope::Symbol]);
        assert_eq!(
            (f.len(), f[0].kind, f[0].label.as_str()),
            (1, "file", "Bar.java")
        );
        assert_eq!(
            f[0].target,
            NavTarget::File {
                file: "com.acme.Bar".into(),
                line: None
            }
        );
        let s = ix.search("bar", &[Scope::Symbol]);
        assert_eq!(
            (s[0].kind, s[0].detail.as_str()),
            ("symbol", "com.acme.Bar")
        );
        assert!(ix.search("bar", &[Scope::Class]).is_empty());
        fs::remove_dir_all(root).ok();
    }

    fn fixtures() -> SourceIndex {
        let root = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../testing/fixtures/java"
        );
        SourceIndex::build(root).unwrap()
    }

    #[test]
    fn read_for_class_uses_anchor() {
        let f = fixtures()
            .read_for_class("com.example.leaks.repo.PriceRuleRepository$1")
            .unwrap();
        assert!(f.path.ends_with("PriceRuleRepository.java"));
        assert_eq!(f.anchor.confidence, code_index::Confidence::Likely);
    }

    #[test]
    fn read_path_only_indexed_files() {
        let ix = fixtures();
        let rel = "src/main/java/com/example/leaks/repo/PriceRuleRepository.java";
        let f = ix.read_path(rel).unwrap();
        assert_eq!((f.path.as_str(), f.anchor.path.as_str()), (rel, rel));
        assert_eq!(
            f.anchor.class_name,
            "com.example.leaks.repo.PriceRuleRepository"
        );
        assert!(ix.read_path("../../Cargo.toml").is_none());
        assert!(ix.read_path("src/main/java/Nope.java").is_none());
    }

    #[test]
    fn read_for_class_jdk_none() {
        assert!(fixtures().read_for_class("java.util.HashMap").is_none());
    }

    #[test]
    fn package_beats_path() {
        let root = std::env::temp_dir().join(format!("heapai-src-{}-pkg", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("odd")).unwrap();
        fs::write(
            root.join("odd/Foo.java"),
            "package com.acme;
class Foo {}",
        )
        .unwrap();
        let ix = SourceIndex::build(root.to_str().unwrap()).unwrap();
        let hits = ix.search("foo", &[Scope::Symbol]);
        assert_eq!(
            hits[0].target,
            NavTarget::File {
                file: "com.acme.Foo".into(),
                line: None
            }
        );
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn definition_rejects_unindexed_path() {
        let ix = fixtures();
        assert!(ix.definition("../../etc/passwd", 1, 1).is_empty());
        assert!(ix.references("../../etc/passwd", 1, 1).is_empty());
    }
}
