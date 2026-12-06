mod common;

use code_index::{Confidence, Entry, Index, Target, build};
use common::{fixture_entries, fixture_index, mem, root};

const LEAKS: &str = "src/main/java/com/example/leaks/";

fn src(rel: &str) -> String {
    std::fs::read_to_string(root().join(LEAKS).join(rel)).unwrap()
}

/// 1-based (line, UTF-16 column) of `needle`'s first occurrence plus `skip` bytes into it.
fn cursor(text: &str, needle: &str, skip: usize) -> (u32, u32) {
    let at = text.find(needle).unwrap_or_else(|| panic!("no {needle}")) + skip;
    let start = text[..at].rfind('\n').map_or(0, |i| i + 1);
    let line = text[..at].matches('\n').count() as u32 + 1;
    (line, text[start..at].encode_utf16().count() as u32 + 1)
}

fn def(idx: &Index, rel: &str, needle: &str, skip: usize) -> Vec<Target> {
    let text = src(rel);
    let (l, c) = cursor(&text, needle, skip);
    idx.definition(&format!("{LEAKS}{rel}"), &text, l, c)
}

fn one(t: Vec<Target>) -> Target {
    assert_eq!(t.len(), 1, "{t:?}");
    t.into_iter().next().unwrap()
}

#[test]
fn type_identifier() {
    let t = one(def(
        &fixture_index(),
        "LeakLab.java",
        "import com.example.leaks.repo.PriceRuleRepository;",
        30,
    ));
    assert!(t.path.ends_with("repo/PriceRuleRepository.java"), "{t:?}");
    assert_eq!((t.line, t.confidence), (13, Confidence::Exact));
    assert_eq!(t.label, "PriceRuleRepository");
    assert_eq!(t.class_name, "com.example.leaks.repo.PriceRuleRepository");
}

#[test]
fn superclass_field_from_subclass() {
    let rel = "repo/PriceRuleRepository.java";
    let t = one(def(&fixture_index(), rel, "return ownerId;", 7));
    assert!(t.path.ends_with("repo/Repository.java"), "{t:?}");
    assert_eq!((t.line, t.confidence), (5, Confidence::Exact));
    assert_eq!(t.label, "Repository.ownerId");
}

#[test]
fn this_field() {
    let rel = "repo/PriceRuleRepository.java";
    let t = one(def(&fixture_index(), rel, "this.snapshot = ", 5));
    assert_eq!((t.line, t.confidence), (18, Confidence::Exact));
    assert_eq!(t.label, "PriceRuleRepository.snapshot");
}

#[test]
fn local_variable() {
    let rel = "repo/PriceRuleRepository.java";
    let t = one(def(&fixture_index(), rel, "r.register();", 0));
    assert!(t.path.ends_with(rel));
    assert_eq!((t.line, t.confidence), (40, Confidence::Exact));
    assert_eq!(t.label, "local r");
}

#[test]
fn receiver_method() {
    let rel = "repo/PriceRuleRepository.java";
    let t = one(def(&fixture_index(), rel, "r.register();", 2));
    assert_eq!((t.line, t.confidence), (30, Confidence::Likely));
    assert_eq!(t.label, "PriceRuleRepository.register");
}

#[test]
fn unknown_receiver_lists_candidates() {
    let text = "class Z { void g(Object o) { o.run(); } }";
    let mut e = fixture_entries();
    e.push(Entry {
        source_id: 0,
        priority: 0,
        rel_path: "z/Z.java".into(),
        text: text.into(),
    });
    let idx = build(e);
    let (l, c) = cursor(text, "run", 0);
    let t = idx.definition("z/Z.java", text, l, c);
    assert!(
        t.iter().all(|t| t.confidence == Confidence::Possible),
        "{t:?}"
    );
    assert!(t.iter().all(|t| t.label.ends_with(".run")), "{t:?}");
    let nest = t
        .iter()
        .filter(|t| t.path.ends_with("Nesting.java"))
        .count();
    assert!(nest >= 2, "{t:?}");
    assert!(
        t.iter()
            .any(|t| t.path.ends_with("PriceRuleRepository.java") && t.line == 33)
    );
}

#[test]
fn jdk_type_empty() {
    let rel = "repo/PriceRuleRepository.java";
    assert_eq!(def(&fixture_index(), rel, "new HashMap<>()", 4), []);
}

#[test]
fn unicode_column() {
    let text = "class U { String s = \"éé\"; int k; int m = k; }";
    let idx = mem(&[(0, "U.java", text)]);
    let at = text.rfind('k').unwrap();
    let col = text[..at].encode_utf16().count() as u32 + 1;
    let t = one(idx.definition("U.java", text, 1, col));
    assert_eq!((t.line, t.label.as_str()), (1, "U.k"));
    // The same on a later CRLF line, so the column is per line.
    let text = "class U {\r\n int k;\r\n String s = \"éé\"; int m = k; }";
    let idx = mem(&[(0, "U.java", text)]);
    let (l, c) = cursor(text, "k; }", 0);
    assert_eq!(one(idx.definition("U.java", text, l, c)).line, 2);
}

#[test]
fn non_identifier_empty() {
    let text = "class N {\n  // see k here\n  String s = \"k\";\n  int k;\n}";
    let idx = mem(&[(0, "N.java", text)]);
    for (needle, skip) in [("class N", 5), ("see k", 4), ("\"k\"", 1)] {
        let (l, c) = cursor(text, needle, skip);
        assert_eq!(idx.definition("N.java", text, l, c), [], "{needle}");
    }
    // Past the line end and past the last line.
    assert_eq!(idx.definition("N.java", text, 1, 99), []);
    assert_eq!(idx.definition("N.java", text, 99, 1), []);
}

#[test]
fn unknown_path_empty() {
    let idx = mem(&[(0, "A.java", "class A{}")]);
    assert_eq!(idx.definition("../../etc/passwd", "class A{}", 1, 7), []);
}

#[test]
fn scopes_and_receivers() {
    let text = "package p;\nclass S {\n  R f;\n  void m(R a) {\n    for (R e : rs) { e.go(); }\n    f.go(); a.go(); this.f.go();\n    java.util.function.Consumer<R> c = x -> x.go();\n  }\n}\nclass R { void go() {} }";
    let idx = mem(&[(0, "p/S.java", text)]);
    let at = |needle: &str, skip: usize| {
        let (l, c) = cursor(text, needle, skip);
        idx.definition("p/S.java", text, l, c)
    };
    let lc = |t: Vec<Target>| {
        let t = one(t);
        (t.line, t.confidence)
    };
    assert_eq!(lc(at("e.go", 0)), (5, Confidence::Exact)); // enhanced-for variable
    assert_eq!(lc(at("e.go", 2)), (10, Confidence::Likely));
    assert_eq!(lc(at("f.go", 0)), (3, Confidence::Exact));
    assert_eq!(lc(at("f.go", 2)), (10, Confidence::Likely)); // receiver typed by a field
    assert_eq!(lc(at("a.go", 2)), (10, Confidence::Likely)); // receiver typed by a parameter
    assert_eq!(lc(at("x.go", 0)), (7, Confidence::Exact)); // lambda parameter
    assert_eq!(lc(at("x.go", 2)), (10, Confidence::Possible)); // untyped: any `go`
    assert_eq!(lc(at("this.f.go", 7)), (10, Confidence::Possible)); // receiver not a name
}

/// The targets for the cursor at `needle` + `skip` in a one-file index of `text`.
fn at1(text: &str, needle: &str, skip: usize) -> Vec<Target> {
    let idx = mem(&[(0, "p/T.java", text)]);
    let (l, c) = cursor(text, needle, skip);
    idx.definition("p/T.java", text, l, c)
}

fn lcl(t: Vec<Target>) -> (u32, Confidence, String) {
    let t = one(t);
    (t.line, t.confidence, t.label)
}

#[test]
fn inherited_method_outside_index_is_possible() {
    // javac binds Inner's own Object.toString, not Outer's.
    let text = "package p;\nclass Outer {\n  public String toString() { return \"\"; }\n  class Inner { void f() { toString(); } }\n}";
    assert_eq!(
        lcl(at1(text, "toString();", 0)),
        (3, Confidence::Possible, "Outer.toString".into())
    );
    // Thread declares run(); its source is not indexed.
    let text = "package p;\nclass Outer {\n  void run() {}\n  class Inner extends Thread { void f() { run(); } }\n}";
    assert_eq!(lcl(at1(text, "run();", 0)).1, Confidence::Possible);
    // An interface may supply a default method.
    let text = "package p;\ninterface J { default void go() {} }\nclass Outer {\n  void go() {}\n  class Inner implements J { void f() { go(); } }\n}";
    assert_eq!(lcl(at1(text, "go(); }", 0)).1, Confidence::Possible);
    // Nothing unseen in between: exact.
    let text = "package p;\nclass Outer {\n  void go() {}\n  class Inner { void f() { go(); } }\n}";
    assert_eq!(
        lcl(at1(text, "go(); }", 0)),
        (3, Confidence::Exact, "Outer.go".into())
    );
}

#[test]
fn interface_constant_may_shadow_outer_field() {
    let text = "package p;\ninterface K { int v = 1; }\nclass Outer {\n  int v;\n  class Inner implements K { int g() { return v; } }\n}";
    assert_eq!(lcl(at1(text, "return v", 7)).1, Confidence::Possible);
}

#[test]
fn declaration_names_are_themselves() {
    let text = "package p;\nclass D {\n  int size;\n  int size() { return size; }\n}";
    assert_eq!(
        lcl(at1(text, "size() {", 0)),
        (4, Confidence::Exact, "D.size".into())
    );
    assert_eq!(
        lcl(at1(text, "size;", 0)),
        (3, Confidence::Exact, "D.size".into())
    );
    assert_eq!(
        lcl(at1(text, "class D", 6)),
        (2, Confidence::Exact, "D".into())
    );
}

#[test]
fn method_reference() {
    let text = "package p;\nclass M {\n  static void go() {}\n  Runnable r = M::go;\n  Runnable s = q()::go;\n  M q() { return this; }\n}";
    assert_eq!(
        lcl(at1(text, "M::go", 3)),
        (3, Confidence::Likely, "M.go".into())
    );
    // Left side not a name: every `go`.
    assert_eq!(lcl(at1(text, "q()::go", 5)).1, Confidence::Possible);
}

#[test]
fn labels_and_annotation_keys_empty() {
    let text = "package p;\n@SuppressWarnings(value = \"x\")\nclass L {\n  int out, value;\n  void f() { out: for (;;) { break out; } }\n}";
    assert_eq!(at1(text, "value =", 0), []);
    assert_eq!(at1(text, "out: for", 0), []);
    assert_eq!(at1(text, "break out", 6), []);
}

#[test]
fn pattern_variables_are_locals() {
    let text = "package p;\nclass P {\n  void g() {}\n  void f(Object o) {\n    if (o instanceof P a) { a.g(); }\n    switch (o) { case P b -> b.g(); default -> {} }\n  }\n}";
    assert_eq!(
        lcl(at1(text, "a.g()", 0)),
        (5, Confidence::Likely, "local a".into())
    );
    assert_eq!(
        lcl(at1(text, "a.g()", 2)),
        (3, Confidence::Likely, "P.g".into())
    );
    assert_eq!(
        lcl(at1(text, "b.g()", 0)),
        (6, Confidence::Likely, "local b".into())
    );
    assert_eq!(
        lcl(at1(text, "P a)", 2)),
        (5, Confidence::Exact, "local a".into())
    );
}

#[test]
fn cursor_at_word_end() {
    let rel = "repo/PriceRuleRepository.java";
    let t = one(def(&fixture_index(), rel, "return ownerId;", 14));
    assert_eq!(t.label, "Repository.ownerId");
}

#[test]
fn receiver_type_resolved_at_its_declaration() {
    // `a` is declared before the local class R, so its type is the top-level R.
    let text = "package p;\nclass S {\n  void m() {\n    R a = null;\n    class R { void go() {} }\n    a.go();\n  }\n}\nclass R { void go() {} }";
    assert_eq!(lcl(at1(text, "a.go", 2)).0, 9);
}

/// A `read` over the given entries' texts, keyed by rel_path.
fn reader(e: &[Entry]) -> impl Fn(&str) -> Option<String> + use<> {
    let m: std::collections::HashMap<String, String> = e
        .iter()
        .map(|e| (e.rel_path.clone(), e.text.clone()))
        .collect();
    move |p: &str| m.get(p).cloned()
}

fn refs(
    idx: &Index,
    rel: &str,
    needle: &str,
    skip: usize,
    read: &dyn Fn(&str) -> Option<String>,
) -> Vec<Target> {
    let text = src(rel);
    let (l, c) = cursor(&text, needle, skip);
    idx.references(&format!("{LEAKS}{rel}"), &text, l, c, read)
}

fn has(t: &[Target], file: &str, label: &str) -> Option<Confidence> {
    t.iter()
        .find(|t| t.path.ends_with(file) && t.label == label)
        .map(|t| t.confidence)
}

#[test]
fn field_references_across_files() {
    let e = fixture_entries();
    let read = reader(&e);
    let idx = build(e);
    let t = refs(&idx, "repo/Repository.java", "String ownerId;", 7, &read);
    let exact = Some(Confidence::Exact);
    assert_eq!(
        has(&t, "repo/Repository.java", "this.ownerId = ownerId;"),
        exact,
        "{t:?}"
    );
    assert_eq!(
        has(&t, "repo/PriceRuleRepository.java", "return ownerId;"),
        exact,
        "{t:?}"
    );
    // The declaration itself; other classes' own `ownerId`s and parameters are not hits.
    assert_eq!(
        has(
            &t,
            "repo/Repository.java",
            "protected final String ownerId;"
        ),
        exact
    );
    assert!(
        !t.iter()
            .any(|t| t.path.ends_with("CatalogEntry.java") || t.path.ends_with("BatchWorker.java")),
        "{t:?}"
    );
    assert!(!t.iter().any(|t| t.label.starts_with("super(")), "{t:?}");
    let r = t.iter().find(|t| t.label == "return ownerId;").unwrap();
    assert_eq!(r.class_name, "com.example.leaks.repo.PriceRuleRepository");
    // Sorted by path, then line.
    let keys: Vec<_> = t.iter().map(|t| (t.path.clone(), t.line)).collect();
    let mut sorted = keys.clone();
    sorted.sort();
    assert_eq!(keys, sorted);
}

#[test]
fn type_references() {
    let e = fixture_entries();
    let read = reader(&e);
    let idx = build(e);
    let t = refs(
        &idx,
        "repo/PriceRuleRepository.java",
        "class PriceRuleRepository",
        6,
        &read,
    );
    let imp = "import com.example.leaks.repo.PriceRuleRepository;";
    assert_eq!(
        has(&t, "LeakLab.java", imp),
        Some(Confidence::Exact),
        "{t:?}"
    );
    assert!(
        t.iter()
            .any(|t| t.path.ends_with("LeakLab.java") && t.line == 118),
        "{t:?}"
    );
    assert!(
        t.iter()
            .any(|t| t.path.ends_with("PriceRuleRepository.java") && t.line == 14)
    );
}

#[test]
fn only_matching_files_read() {
    let e = fixture_entries();
    let inner = reader(&e);
    let idx = build(e);
    let seen = std::cell::RefCell::new(vec![]);
    let read = |p: &str| {
        seen.borrow_mut().push(p.to_string());
        inner(p)
    };
    let t = refs(&idx, "repo/Repository.java", "String ownerId;", 7, &read);
    assert!(!t.is_empty());
    let seen = seen.into_inner();
    assert!(!seen.is_empty());
    for p in &seen {
        assert!(inner(p).unwrap().contains("ownerId"), "{p}");
        assert!(!p.ends_with("repo/Repository.java"), "open file read: {p}");
    }
}

#[test]
fn unprovable_is_possible() {
    let text = "class Z { void g(Object o) { o.run(); } }";
    let mut e = fixture_entries();
    e.push(Entry {
        source_id: 0,
        priority: 0,
        rel_path: "z/Z.java".into(),
        text: text.into(),
    });
    let read = reader(&e);
    let idx = build(e);
    let t = refs(&idx, "nest/Nesting.java", "void run()", 5, &read);
    assert_eq!(
        has(&t, "z/Z.java", text),
        Some(Confidence::Possible),
        "{t:?}"
    );
}

#[test]
fn capped() {
    let mut e = vec![Entry {
        source_id: 0,
        priority: 0,
        rel_path: "T.java".into(),
        text: "class T { static int v; }".into(),
    }];
    e.extend((0..1200).map(|i| Entry {
        source_id: 0,
        priority: 0,
        rel_path: format!("c/C{i}.java"),
        text: format!("class C{i} {{ int g() {{ return T.v; }} }}"),
    }));
    let read = reader(&e);
    let idx = build(e);
    let text = "class T { static int v; }";
    let (l, c) = cursor(text, "v;", 0);
    let t = idx.references("T.java", text, l, c, &read);
    assert_eq!(t.len(), code_index::MAX_REFERENCES);
}

#[test]
fn read_failure_skips() {
    let e = fixture_entries();
    let inner = reader(&e);
    let idx = build(e);
    let read = |p: &str| {
        (!p.ends_with("PriceRuleRepository.java"))
            .then(|| inner(p))
            .flatten()
    };
    let t = refs(&idx, "repo/Repository.java", "String ownerId;", 7, &read);
    assert!(!t.is_empty());
    assert!(
        !t.iter()
            .any(|t| t.path.ends_with("PriceRuleRepository.java")),
        "{t:?}"
    );
    // Bad positions and unknown paths are empty.
    let text = src("repo/Repository.java");
    assert_eq!(
        idx.references(&format!("{LEAKS}repo/Repository.java"), &text, 99, 1, &read),
        []
    );
    assert_eq!(idx.references("nope.java", &text, 5, 28, &read), []);
}

#[test]
fn overloads_across_the_chain_are_possible() {
    // javac picks A.m(String) for m("x"); by name alone neither overload is certain.
    let text = "package p;\nclass A { void m(String s) {} }\nclass B extends A { void m(int i) {} void k() { m(\"x\"); } }";
    let t = at1(text, "m(\"x\")", 0);
    assert_eq!(t.len(), 2, "{t:?}");
    assert!(
        t.iter().all(|t| t.confidence == Confidence::Possible),
        "{t:?}"
    );
}

#[test]
fn private_super_field_does_not_shadow_outer() {
    let text = "package p;\nclass Base { private int log; }\nclass O {\n  int log;\n  class B extends Base { void k() { log = 1; } }\n}";
    assert_eq!(
        lcl(at1(text, "log = 1", 0)),
        (4, Confidence::Exact, "O.log".into())
    );
}

#[test]
fn cyclic_nested_extends_finishes_fast() {
    let text = "package p;\nclass A extends A.B implements X { static class B extends A implements X, Y { X x; } }";
    let t = std::time::Instant::now();
    for (needle, skip) in [("X {", 0), ("X, Y", 0), ("X x", 0)] {
        at1(text, needle, skip);
    }
    assert!(
        t.elapsed() < std::time::Duration::from_secs(5),
        "{:?}",
        t.elapsed()
    );
}
