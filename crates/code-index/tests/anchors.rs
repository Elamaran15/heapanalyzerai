mod common;

use code_index::{CodeAnchor, Confidence, Unresolved};
use common::{files, fixture_index, mem, rel, root};
use std::time::{Duration, Instant};

fn err(r: Result<CodeAnchor, Unresolved>) -> String {
    match r {
        Ok(a) => panic!("expected unresolved, got {a:?}"),
        Err(u) => u.reason,
    }
}

const LEAKS: &str = "com.example.leaks.";

// Every anonymous class in the fixtures and the line of its `new X() {` (or enum constant).
const ANON_LINES: &[(&str, u32)] = &[
    ("LeakLab$1", 231),
    ("repo.PriceRuleRepository$1", 31),
    ("nest.Nesting$1", 5),
    ("nest.Nesting$StaticInner$1", 12),
    ("nest.Nesting$2", 25),
    ("nest.Nesting$Mode$1", 30),
    ("nest.Nesting$3", 37),
    ("nest.Nesting$3$1", 39),
    ("nest.Nesting$4", 44),
];

#[test]
fn every_compiled_class_anchors() {
    let idx = fixture_index();
    let root = root();
    let croot = root.join("classes");
    let mut class = vec![];
    files(&croot, "class", &mut class);
    assert!(class.len() > 20);
    for c in class {
        let r = rel(&c.with_extension(""), &croot);
        let name = r.replace('/', ".");
        let a = idx
            .code_anchor(&name, None)
            .unwrap_or_else(|u| panic!("{name}: {}", u.reason));
        let outer = r.split('$').next().unwrap();
        assert!(
            a.path.ends_with(&format!("{outer}.java")),
            "{name}: {}",
            a.path
        );
        assert_eq!(a.class_name, name);
        assert_eq!(a.source, "repo");
        let text = std::fs::read_to_string(root.join(&a.path)).unwrap();
        let ln = text.lines().nth(a.line as usize - 1).unwrap();
        let last = name.rsplit('$').next().unwrap();
        let numbered = name
            .split('$')
            .skip(1)
            .any(|s| s.starts_with(|c: char| c.is_ascii_digit()));
        if numbered {
            assert_eq!(a.confidence, Confidence::Likely, "{name}");
        } else {
            assert_eq!(a.confidence, Confidence::Exact, "{name}");
        }
        let simple = last.trim_start_matches(|c: char| c.is_ascii_digit());
        if simple.is_empty() {
            let want = ANON_LINES
                .iter()
                .find(|(n, _)| format!("{LEAKS}{n}") == name)
                .unwrap_or_else(|| panic!("{name}: add its line to ANON_LINES"));
            assert_eq!(a.line, want.1, "{name}");
        } else {
            let simple = simple.rsplit('.').next().unwrap();
            assert!(ln.contains(simple), "{name}: line {} is {ln}", a.line);
        }
    }
}

#[test]
fn def_001_superclass_field() {
    let a = fixture_index()
        .code_anchor(&format!("{LEAKS}repo.PriceRuleRepository"), Some("ownerId"))
        .unwrap();
    assert!(a.path.ends_with("repo/Repository.java"), "{}", a.path);
    assert_eq!(a.line, 5);
    assert_eq!(a.class_name, format!("{LEAKS}repo.Repository"));
    assert_eq!(a.confidence, Confidence::Exact);
}

#[test]
fn own_field_and_method() {
    let idx = fixture_index();
    let c = format!("{LEAKS}repo.PriceRuleRepository");
    let a = idx.code_anchor(&c, Some("snapshot")).unwrap();
    assert_eq!((a.line, a.confidence), (18, Confidence::Exact));
    assert_eq!(a.class_name, c);
    let a = idx.code_anchor(&c, Some("lookup")).unwrap();
    assert_eq!(a.line, 39);
}

#[test]
fn anonymous_inherits_outer_nothing() {
    let idx = fixture_index();
    let c = format!("{LEAKS}repo.PriceRuleRepository$1");
    err(idx.code_anchor(&c, Some("rules")));
    let a = idx.code_anchor(&c, Some("run")).unwrap();
    assert_eq!((a.line, a.confidence), (33, Confidence::Likely));
}

#[test]
fn missing_member_unresolved() {
    let r =
        err(fixture_index().code_anchor(&format!("{LEAKS}repo.PriceRuleRepository"), Some("nope")));
    assert!(r.contains("nope"), "{r}");
}

#[test]
fn jdk_unresolved() {
    let idx = fixture_index();
    assert_eq!(
        err(idx.code_anchor("java.util.HashMap", None)),
        "no source for java.util.HashMap"
    );
    let r = err(idx.code_anchor(&format!("{LEAKS}healthy.BoundedLru"), Some("size")));
    assert!(r.contains("java.util.LinkedHashMap"), "{r}");
}

#[test]
fn enum_constant_is_field() {
    let idx = fixture_index();
    let a = idx
        .code_anchor(&format!("{LEAKS}nest.Nesting$Mode"), Some("CUSTOM"))
        .unwrap();
    assert_eq!(a.line, 30);
}

#[test]
fn duplicates() {
    let idx = mem(&[
        (1, "b/p/A.java", "package p; class A {}"),
        (0, "a/p/A.java", "package p;\n\nclass A {}"),
    ]);
    let a = idx.code_anchor("p.A", None).unwrap();
    assert_eq!(
        (a.path.as_str(), a.line, a.confidence),
        ("a/p/A.java", 3, Confidence::Exact)
    );

    let idx = mem(&[
        (0, "m/src/test/java/p/A.java", "package p; class A {}"),
        (0, "m/src/main/java/p/A.java", "package p; class A {}"),
    ]);
    let a = idx.code_anchor("p.A", None).unwrap();
    assert_eq!(a.path, "m/src/main/java/p/A.java");
    assert_eq!(a.confidence, Confidence::Likely);

    let idx = mem(&[
        (0, "x/p/A.java", "package p; class A {}"),
        (0, "y/p/A.java", "package p; class A {}"),
    ]);
    assert_eq!(err(idx.code_anchor("p.A", None)), "2 declarations found");
}

#[test]
fn overloads() {
    let idx = mem(&[(0, "A.java", "class A { void f(){} void f(int x){} }")]);
    assert_eq!(err(idx.code_anchor("A", Some("f"))), "2 overloads");
}

#[test]
fn cyclic_extends_stops() {
    let idx = mem(&[
        (0, "A.java", "class A extends B {}"),
        (0, "B.java", "class B extends A {}"),
    ]);
    let t = Instant::now();
    err(idx.code_anchor("A", Some("x")));
    assert!(t.elapsed() < Duration::from_secs(1));
}

#[test]
fn generic_and_qualified_extends() {
    let idx = mem(&[
        (
            0,
            "q/Base.java",
            "package q;\npublic class Base<T> {\n int k; }",
        ),
        (
            0,
            "r/Sub.java",
            "package r; class Sub extends q.Base<String> {}",
        ),
        (
            0,
            "r/Sub2.java",
            "package r; import q.*; class Sub2 extends Base<String> {}",
        ),
    ]);
    for c in ["r.Sub", "r.Sub2"] {
        let a = idx.code_anchor(c, Some("k")).unwrap();
        assert_eq!(
            (a.path.as_str(), a.line, a.confidence),
            ("q/Base.java", 3, Confidence::Exact),
            "{c}"
        );
        assert_eq!(a.class_name, "q.Base");
    }
}

#[test]
fn nested_supertype_resolves() {
    let idx = mem(&[
        (
            0,
            "p/O.java",
            "package p; class O { static class B { int k; } static class S extends B {} }",
        ),
        (0, "p/T.java", "package p; class T extends O.B {}"),
    ]);
    assert_eq!(
        idx.code_anchor("p.O$S", Some("k")).unwrap().class_name,
        "p.O$B"
    );
    assert_eq!(
        idx.code_anchor("p.T", Some("k")).unwrap().class_name,
        "p.O$B"
    );
}

#[test]
fn wildcard_ambiguity() {
    let idx = mem(&[
        (0, "a/X.java", "package a; public class X { int m; }"),
        (0, "b/X.java", "package b; public class X { int m; }"),
        (
            0,
            "s/S.java",
            "package s; import a.*; import b.*; class S extends X { }",
        ),
    ]);
    let r = err(idx.code_anchor("s.S", Some("m")));
    assert!(r.contains("ambiguous supertype X"), "{r}");
}

#[test]
fn top_level_class_uses_package() {
    let idx = mem(&[(0, "weird/place/A.java", "package p; class A {}")]);
    assert_eq!(
        idx.top_level_class("weird/place/A.java").as_deref(),
        Some("p.A")
    );
    assert_eq!(idx.top_level_class("nope.java"), None);
    assert_eq!(idx.len(), 1);
}

#[test]
fn anchor_serializes_lowercase() {
    let a = mem(&[(0, "A.java", "class A {}")])
        .code_anchor("A", None)
        .unwrap();
    let j = serde_json::to_string(&a).unwrap();
    assert!(j.contains("\"confidence\":\"exact\""), "{j}");
}

#[test]
fn enum_constant_body_inherits_enum_fields() {
    let a = fixture_index()
        .code_anchor(&format!("{LEAKS}nest.Nesting$Mode$1"), Some("weight"))
        .unwrap();
    assert_eq!(a.line, 34);
    assert_eq!(a.class_name, format!("{LEAKS}nest.Nesting$Mode"));
    assert_eq!(a.confidence, Confidence::Likely);
}

#[test]
fn sibling_nested_type_not_in_scope() {
    // javac resolves B's supertype to p.X: O$A$X is not in scope inside O.
    let idx = mem(&[
        (
            0,
            "p/O.java",
            "package p; class O { static class A { static class X { int k; } } static class B extends X {} }",
        ),
        (0, "p/X.java", "package p; class X { int k; }"),
    ]);
    assert_eq!(
        idx.code_anchor("p.O$B", Some("k")).unwrap().class_name,
        "p.X"
    );
}

#[test]
fn local_class_does_not_hide_package_type() {
    let idx = mem(&[
        (
            0,
            "p/U.java",
            "package p; class U { void m() { class Helper {} } static class V extends Helper {} }",
        ),
        (0, "p/Helper.java", "package p; class Helper { int h; }"),
    ]);
    assert_eq!(
        idx.code_anchor("p.U$V", Some("h")).unwrap().class_name,
        "p.Helper"
    );
}

#[test]
fn top_level_class_normalises_backslashes() {
    let idx = mem(&[(0, "weird/place/A.java", "package p; class A {}")]);
    assert_eq!(
        idx.top_level_class(r"weird\place\A.java").as_deref(),
        Some("p.A")
    );
}

const P_HELPER: (u32, &str, &str) = (0, "p/Helper.java", "package p; class Helper { int h; }");

#[test]
fn local_extends_local_in_same_method() {
    let idx = mem(&[
        (
            0,
            "p/U.java",
            "package p; class U { void m() { class Helper { int h; } class W extends Helper {} } }",
        ),
        P_HELPER,
    ]);
    let a = idx.code_anchor("p.U$1W", Some("h")).unwrap();
    assert_eq!(
        (a.class_name.as_str(), a.confidence),
        ("p.U$1Helper", Confidence::Likely)
    );
}

#[test]
fn anonymous_of_local_in_same_method() {
    let idx = mem(&[
        (
            0,
            "p/U.java",
            "package p; class U { void m() { class Helper { int h; } Object o = new Helper() {}; } }",
        ),
        P_HELPER,
    ]);
    let a = idx.code_anchor("p.U$1", Some("h")).unwrap();
    assert_eq!(a.class_name, "p.U$1Helper");
}

#[test]
fn local_declared_later_is_not_in_scope() {
    let idx = mem(&[
        (
            0,
            "p/U.java",
            "package p; class U { void m() { Object o = new Helper() {}; class Helper { int h; } } }",
        ),
        P_HELPER,
    ]);
    assert_eq!(
        idx.code_anchor("p.U$1", Some("h")).unwrap().class_name,
        "p.Helper"
    );
}

#[test]
fn inherited_member_type_shadows_package() {
    let idx = mem(&[
        (
            0,
            "p/Base.java",
            "package p; class Base { static class X { int k; } }",
        ),
        (0, "p/X.java", "package p; class X { int k; }"),
        (
            0,
            "p/V.java",
            "package p; class V extends Base { static class W extends X {} }",
        ),
    ]);
    assert_eq!(
        idx.code_anchor("p.V$W", Some("k")).unwrap().class_name,
        "p.Base$X"
    );
}

#[test]
fn unresolved_supertype_cannot_rule_out_inherited_member() {
    // Thread may declare a member X (we have no JDK source), so p.X is only possible.
    let idx = mem(&[
        (0, "p/X.java", "package p; class X { int k; }"),
        (
            0,
            "p/V.java",
            "package p; class V extends Thread { static class W extends X {} }",
        ),
    ]);
    let r = err(idx.code_anchor("p.V$W", Some("k")));
    assert!(r.contains("ambiguous supertype X"), "{r}");
}

#[test]
fn member_type_shadows_single_import() {
    let idx = mem(&[
        (0, "q/X.java", "package q; public class X { int k; }"),
        (
            0,
            "p/O.java",
            "package p; import q.X; class O { static class X { int k; } static class B extends X {} }",
        ),
    ]);
    assert_eq!(
        idx.code_anchor("p.O$B", Some("k")).unwrap().class_name,
        "p.O$X"
    );
}

const P_X: (u32, &str, &str) = (0, "p/X.java", "package p; class X { int k; }");
const P_VW: (u32, &str, &str) = (
    0,
    "p/V.java",
    "package p; class V extends q.Base { static class W extends X {} }",
);

#[test]
fn inaccessible_member_types_are_not_inherited() {
    for (decl, want) in [
        ("private static class X", "p.X"),
        ("static class X", "p.X"), // package-private, Base is in another package
        ("protected static class X", "q.Base$X"),
    ] {
        let base = format!("package q; public class Base {{ {decl} {{ int k; }} }}");
        let idx = mem(&[(0, "q/Base.java", &base), P_X, P_VW]);
        assert_eq!(
            idx.code_anchor("p.V$W", Some("k")).unwrap().class_name,
            want,
            "{decl}"
        );
    }
}

#[test]
fn interface_member_types_are_in_scope() {
    let idx = mem(&[
        (
            0,
            "p/Consts.java",
            "package p; interface Consts { class X { int k; } }",
        ),
        P_X,
        (
            0,
            "p/V.java",
            "package p; class V implements Consts { static class W extends X {} }",
        ),
        (
            0,
            "p/J.java",
            "package p; interface J extends Consts { class W extends X {} }",
        ),
    ]);
    assert_eq!(
        idx.code_anchor("p.V$W", Some("k")).unwrap().class_name,
        "p.Consts$X"
    );
    assert_eq!(
        idx.code_anchor("p.J$W", Some("k")).unwrap().class_name,
        "p.Consts$X"
    );
}

#[test]
fn unresolved_interface_cannot_rule_out_member() {
    let idx = mem(&[
        P_X,
        (
            0,
            "p/V.java",
            "package p; class V implements java.util.Map { static class W extends X {} }",
        ),
    ]);
    let r = err(idx.code_anchor("p.V$W", Some("k")));
    assert!(r.contains("ambiguous supertype X"), "{r}");
}

#[test]
fn memberless_jdk_interface_keeps_nested_anchor() {
    let idx = mem(&[
        P_X,
        (
            0,
            "p/V.java",
            "package p; class V implements Runnable { static class W extends X {} }",
        ),
    ]);
    let a = idx.code_anchor("p.V$W", Some("k")).unwrap();
    assert_eq!(
        (a.class_name.as_str(), a.confidence),
        ("p.X", Confidence::Exact)
    );
}

#[test]
fn overloads_across_the_chain_unresolved() {
    let idx = mem(&[(
        0,
        "p/A.java",
        "package p; class A { void m(String s) {} } class B extends A { void m(int i) {} }",
    )]);
    assert_eq!(err(idx.code_anchor("p.B", Some("m"))), "2 overloads");
}

#[test]
fn hidden_field_unresolved() {
    let idx = mem(&[(
        0,
        "p/A.java",
        "package p; class A { int count; } class B extends A { int count; }",
    )]);
    let r = err(idx.code_anchor("p.B", Some("count")));
    assert!(r.contains("2 classes"), "{r}");
    assert!(idx.code_anchor("p.A", Some("count")).is_ok());
}

#[test]
fn extends_member_of_generic_outer() {
    let idx = mem(&[(
        0,
        "p/Outer.java",
        "package p; class Outer<T> { class Inner { int k; } } class Sub extends Outer<String>.Inner {}",
    )]);
    let a = idx.code_anchor("p.Sub", Some("k")).unwrap();
    assert_eq!(a.class_name, "p.Outer$Inner");
}

#[test]
fn own_member_type_not_in_extends_scope() {
    let idx = mem(&[(
        0,
        "p/X.java",
        "package p; class Base { int k; } class X extends Base { static class Base {} }",
    )]);
    let a = idx.code_anchor("p.X", Some("k")).unwrap();
    assert_eq!(
        (a.class_name.as_str(), a.confidence),
        ("p.Base", Confidence::Exact)
    );
}
