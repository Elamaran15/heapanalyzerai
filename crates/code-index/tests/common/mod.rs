//! Shared test helpers: the fixture corpus and in-memory indexes.
#![allow(dead_code)]

use code_index::{Entry, Index, build};
use std::path::{Path, PathBuf};

pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testing/fixtures/java")
}

pub fn files(dir: &Path, ext: &str, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            files(&p, ext, out);
        } else if p.extension().is_some_and(|x| x == ext) {
            out.push(p);
        }
    }
}

pub fn rel(p: &Path, base: &Path) -> String {
    let r = p.strip_prefix(base).unwrap();
    r.components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

pub fn fixture_entries() -> Vec<Entry> {
    let root = root();
    let mut java = vec![];
    files(&root.join("src"), "java", &mut java);
    java.iter()
        .map(|p| Entry {
            source_id: 0,
            priority: 0,
            rel_path: rel(p, &root),
            text: std::fs::read_to_string(p).unwrap(),
        })
        .collect()
}

pub fn fixture_index() -> Index {
    build(fixture_entries())
}

pub fn mem(files: &[(u32, &str, &str)]) -> Index {
    build(
        files
            .iter()
            .map(|(prio, path, text)| Entry {
                source_id: 0,
                priority: *prio,
                rel_path: path.to_string(),
                text: text.to_string(),
            })
            .collect(),
    )
}
