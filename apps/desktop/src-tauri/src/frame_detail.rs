//! One stack frame joined with your source: names for the objects it holds and the code around its line.
//! A heap dump records which objects a frame holds, never their variable names; the names here are
//! matched by type against what the method's source declares at that line.

use std::path::Path;

use code_index::{MethodScope, vars_at};
use heap_core::HeapDump;
use serde::Serialize;

use crate::source_set::SourceSet;

pub const NOT_IN_FOLDER: &str =
    "Not in your source folder: a library, or code generated at build time.";
pub const JDK_CLASS: &str = "Part of the Java runtime, so it is not in your source folder.";

/// Why a frame's class has no code, by where the class comes from.
fn not_in_folder(class: &str) -> &'static str {
    if heap_core::is_jdk_class(class) {
        JDK_CLASS
    } else {
        NOT_IN_FOLDER
    }
}
pub const NO_FOLDER: &str = "No source folder connected.";
const CONTEXT: u32 = 3;

#[derive(Debug, Serialize)]
pub struct CodeSnippet {
    pub path: String,
    pub first_line: u32,
    pub lines: Vec<String>,
    /// The line this frame stopped on.
    pub at: u32,
    /// The file changed after the dump was written, so lines may have moved.
    pub stale: bool,
}

#[derive(Debug, Serialize)]
pub struct FrameDetail {
    /// One per `FrameView.locals_detail` entry, in order.
    pub names: Vec<Option<String>>,
    pub is_static: Option<bool>,
    pub code: Option<CodeSnippet>,
    pub no_source: Option<String>,
}

/// `a.b.Outer$Inner` -> `Inner`; `java.lang.Object[]` -> `Object[]`.
fn simple(class: &str) -> &str {
    let s = class.rsplit('.').next().unwrap_or(class);
    s.rsplit('$').next().unwrap_or(s)
}

/// Interfaces a dump cannot show (HPROF records superclasses only) for the common JDK classes.
fn jdk_interfaces(simple_name: &str) -> &'static [&'static str] {
    match simple_name {
        "HashMap" | "LinkedHashMap" | "TreeMap" | "ConcurrentHashMap" | "Hashtable"
        | "WeakHashMap" => &["Map"],
        "ArrayList" | "LinkedList" | "CopyOnWriteArrayList" => &["List", "Collection", "Iterable"],
        "HashSet" | "LinkedHashSet" | "TreeSet" => &["Set", "Collection", "Iterable"],
        "ArrayDeque" => &["Deque", "Queue", "Collection", "Iterable"],
        "String" => &["CharSequence"],
        _ => &[],
    }
}

/// The object's class and superclasses, most specific first, as simple names, plus JDK interfaces and `Object`.
fn chain(dump: &HeapDump, id: u64) -> Vec<String> {
    let mut out = Vec::new();
    let Some(e) = dump.index.find(id) else {
        return out;
    };
    if e.class >= heap_core::index::PRIM_BASE {
        return vec![dump.class_name_of(e).to_string(), "Object".into()];
    }
    let mut cid = dump.index.classes.get(e.class as usize).map(|c| c.id);
    for _ in 0..64 {
        let Some(c) = cid.and_then(|i| dump.index.class(i)) else {
            break;
        };
        let s = simple(&c.name);
        out.push(s.to_string());
        out.extend(jdk_interfaces(s).iter().map(|i| i.to_string()));
        cid = (c.super_id != 0).then_some(c.super_id);
    }
    if !out.iter().any(|s| s == "Object") {
        out.push("Object".into());
    }
    out
}

/// Names each distinct local by type: any variable whose declared type is the object's class, a supertype or an
/// interface (a bare `Object` variable matches only an exact `Object`). One candidate gives its name; several give
/// "one of: a, b"; none gives `None`. A candidate set claimed by more locals than it has names gets `None` for all
/// of them, since at least one would be wrong (temporaries on the expression stack share declared types).
/// `this` is a candidate for an instance of the frame's own class in a non-static method.
pub fn name_locals(
    scope: &MethodScope,
    frame_class: &str,
    locals: &[Vec<String>],
) -> Vec<Option<String>> {
    let own = simple(frame_class);
    let cands: Vec<Vec<&str>> = locals
        .iter()
        .map(|ch| {
            let Some(first) = ch.first() else {
                return vec![];
            };
            let mut c: Vec<&str> = scope
                .vars
                .iter()
                .filter(|v| {
                    v.ty != "var" && (v.ty != "Object" || first == "Object") && ch.contains(&v.ty)
                })
                .map(|v| v.name.as_str())
                .collect();
            if !scope.is_static && first == own {
                c.insert(0, "this");
            }
            c
        })
        .collect();
    // Counted once up front: a crafted frame can have very many locals, and pairwise counting is quadratic.
    let mut claims: std::collections::HashMap<&Vec<&str>, usize> = Default::default();
    for c in &cands {
        *claims.entry(c).or_default() += 1;
    }
    cands
        .iter()
        .map(|c| {
            let claimed = claims[c];
            match c[..] {
                [] => None,
                _ if claimed > c.len() => None,
                [one] => Some(one.to_string()),
                ref many => Some(format!("one of: {}", many.join(", "))),
            }
        })
        .collect()
}

/// `None` for an unknown thread or frame.
pub fn frame_detail(
    dump: &HeapDump,
    dump_path: Option<&Path>,
    sources: Option<&SourceSet>,
    serial: u32,
    frame: usize,
) -> Option<FrameDetail> {
    let st = dump.thread_stack(serial)?;
    let f = st.frames.get(frame)?;
    let n = f.locals_detail.len();
    let without = |why: &str| FrameDetail {
        names: vec![None; n],
        is_static: None,
        code: None,
        no_source: Some(why.into()),
    };
    let Some(set) = sources else {
        return Some(without(NO_FOLDER));
    };
    let Some(file) = set.read_for_class(&f.frame.class_name) else {
        return Some(without(not_in_folder(&f.frame.class_name)));
    };
    let Some(line) = f.frame.line.filter(|&l| l > 0) else {
        return Some(FrameDetail {
            no_source: None,
            ..without("")
        });
    };
    let scope = vars_at(&file.text, line);
    // One object held twice by a frame is one local for naming.
    let mut ids: Vec<u64> = f.locals_detail.iter().map(|l| l.object_id).collect();
    ids.sort_unstable();
    ids.dedup();
    let chains: Vec<Vec<String>> = ids.iter().map(|&id| chain(dump, id)).collect();
    let names = scope.as_ref().map_or_else(
        || vec![None; n],
        |s| {
            let named = name_locals(s, &f.frame.class_name, &chains);
            f.locals_detail
                .iter()
                .map(|l| {
                    ids.binary_search(&l.object_id)
                        .ok()
                        .and_then(|i| named[i].clone())
                })
                .collect()
        },
    );
    let first_line = line.saturating_sub(CONTEXT).max(1);
    let lines = file
        .text
        .lines()
        .skip(first_line as usize - 1)
        .take((line + CONTEXT + 1 - first_line) as usize)
        .map(str::to_string)
        .collect();
    let modified = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    let stale = match (
        set.file_path(&file.path).as_deref().and_then(modified),
        dump_path.and_then(modified),
    ) {
        (Some(src), Some(dump)) => src > dump,
        _ => false,
    };
    Some(FrameDetail {
        names,
        is_static: scope.map(|s| s.is_static),
        code: Some(CodeSnippet {
            path: file.path,
            first_line,
            lines,
            at: line,
            stale,
        }),
        no_source: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use code_index::Var;

    fn scope(is_static: bool, vars: &[(&str, &str)]) -> MethodScope {
        MethodScope {
            is_static,
            vars: vars
                .iter()
                .map(|(n, t)| Var {
                    name: (*n).into(),
                    ty: (*t).into(),
                    line: 1,
                })
                .collect(),
        }
    }
    fn ch(names: &[&str]) -> Vec<String> {
        names.iter().map(|s| (*s).into()).collect()
    }

    #[test]
    fn a_jdk_class_is_part_of_the_runtime_not_generated_code() {
        assert_eq!(not_in_folder("java.lang.Thread"), JDK_CLASS);
        assert_eq!(not_in_folder("com.acme.Record$Builder"), NOT_IN_FOLDER);
    }

    #[test]
    fn exact_type_names_local() {
        let s = scope(false, &[("account", "String"), ("asset", "Asset")]);
        assert_eq!(
            name_locals(&s, "p.Helper", &[ch(&["Asset", "Object"])]),
            vec![Some("asset".into())]
        );
    }

    #[test]
    fn interface_type_names_local() {
        let s = scope(false, &[("assets", "Map"), ("page", "List")]);
        let got = name_locals(
            &s,
            "p.Helper",
            &[
                ch(&["HashMap", "Map", "AbstractMap", "Object"]),
                ch(&["ArrayList", "List", "Collection", "Iterable", "Object"]),
            ],
        );
        assert_eq!(got, vec![Some("assets".into()), Some("page".into())]);
    }

    #[test]
    fn ambiguous_types_name_both() {
        let s = scope(false, &[("a", "Asset"), ("b", "Asset")]);
        assert_eq!(
            name_locals(&s, "p.Helper", &[ch(&["Asset", "Object"])]),
            vec![Some("one of: a, b".into())]
        );
    }

    #[test]
    fn two_locals_for_one_name_name_neither() {
        // A temporary on the expression stack has the same type as the declared variable.
        let s = scope(false, &[("name", "String")]);
        let str_ch = ch(&["String", "CharSequence", "Object"]);
        assert_eq!(
            name_locals(&s, "p.Helper", &[str_ch.clone(), str_ch]),
            vec![None, None]
        );
    }

    #[test]
    fn object_variable_does_not_name_everything() {
        let s = scope(false, &[("o", "Object")]);
        assert_eq!(
            name_locals(&s, "p.Helper", &[ch(&["Widget", "Object"])]),
            vec![None]
        );
    }

    #[test]
    fn exact_and_supertype_match_are_both_offered() {
        let s = scope(false, &[("cache", "HashMap"), ("result", "Map")]);
        assert_eq!(
            name_locals(&s, "p.Helper", &[ch(&["HashMap", "Map", "Object"])]),
            vec![Some("one of: cache, result".into())]
        );
    }

    #[test]
    fn unmatched_local_has_no_name() {
        let s = scope(false, &[("n", "int"), ("x", "var")]);
        assert_eq!(
            name_locals(&s, "p.Helper", &[ch(&["Widget", "Object"])]),
            vec![None]
        );
    }

    #[test]
    fn this_for_instance_method() {
        let s = scope(false, &[]);
        assert_eq!(
            name_locals(&s, "p.Outer$Helper", &[ch(&["Helper", "Object"])]),
            vec![Some("this".into())]
        );
        assert_eq!(
            name_locals(
                &scope(true, &[]),
                "p.Outer$Helper",
                &[ch(&["Helper", "Object"])]
            ),
            vec![None]
        );
    }

    #[test]
    fn a_primitive_array_is_named_by_its_type() {
        use heap_core::retention::testdump::DumpBuilder;
        let mut b = DumpBuilder::new(8);
        let buf = b.prim_array(8, 16);
        let d = b.open();
        assert_eq!(chain(&d, buf), vec!["byte[]".to_string(), "Object".into()]);
    }

    #[test]
    fn simple_names_drop_package_and_outer() {
        assert_eq!(simple("a.b.Outer$Inner"), "Inner");
        assert_eq!(simple("java.lang.Object[]"), "Object[]");
    }
}
