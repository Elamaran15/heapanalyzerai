//! Per-file declaration extraction. Binary names follow javac's numbering so they match dump class names.

use std::collections::HashMap;
use tree_sitter::{Node, Parser};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TypeKind {
    Class,
    Interface,
    Enum,
    Record,
    Annotation,
    Anonymous,
    Local,
}

/// What a subclass can inherit (JLS 8.2): private never, package-private only within the package.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Access {
    Private,
    Package,
    Inherited, // public or protected, or a member of an interface/annotation (implicitly public)
}

#[derive(Debug, Clone)]
pub(crate) struct TypeDecl {
    pub binary: String,
    pub kind: TypeKind,
    pub line: u32,
    pub extends: Option<String>,
    pub fields: Vec<(String, u32, Access)>,
    pub methods: Vec<(String, u32, u8)>,
    /// Byte offset where the declaration (or the anonymous `new`) starts.
    pub start: u32,
    /// Local classes: byte range of the enclosing block, which bounds their scope.
    pub scope: Option<(u32, u32)>,
    pub access: Access,
    /// Raw `implements` names (classes, enums, records) or `extends` names (interfaces).
    pub interfaces: Vec<String>,
}

#[derive(Debug, Default)]
pub(crate) struct FileDecls {
    pub package: String,
    pub imports: Vec<String>,
    pub wildcards: Vec<String>,
    pub types: Vec<TypeDecl>,
    pub idents: Vec<Box<str>>,
}

struct Cx<'a> {
    src: &'a [u8],
    out: FileDecls,
    // Parallel to out.types: javac's anonymous counter and per-name local counters.
    counters: Vec<(u32, HashMap<String, u32>)>,
    /// Bytes of type names so far; see MAX_NAME_BYTES.
    name_bytes: usize,
}

// Explicit stack, not recursion: deep expressions must neither overflow nor drop subtrees (that shifts `$N`).
enum Item<'t> {
    Visit(Node<'t>, Option<usize>),
    // An anonymous body: (body, enclosing type, the `new`/constant node, supertype); numbered when popped,
    // in textual order.
    Anon(Node<'t>, usize, Node<'t>, Option<String>),
}

pub(crate) fn parse_file(text: &str) -> FileDecls {
    let mut parser = Parser::new();
    if parser
        .set_language(&tree_sitter_java::LANGUAGE.into())
        .is_err()
    {
        return FileDecls::default();
    }
    let Some(tree) = parser.parse(text, None) else {
        return FileDecls::default();
    };
    let mut cx = Cx {
        src: text.as_bytes(),
        out: FileDecls::default(),
        counters: vec![],
        name_bytes: 0,
    };
    let mut stack = vec![Item::Visit(tree.root_node(), None)];
    while let Some(item) = stack.pop() {
        match item {
            Item::Visit(n, cur) => visit(&mut cx, n, cur, &mut stack),
            Item::Anon(body, p, owner, extends) => {
                let k = {
                    let e = &mut cx.counters[p].0;
                    *e += 1;
                    *e
                };
                let binary = format!("{}${k}", cx.out.types[p].binary);
                let idx = push_type(
                    &mut cx,
                    binary,
                    TypeKind::Anonymous,
                    line(owner),
                    extends,
                    owner.start_byte() as u32,
                    None,
                );
                stack.push(Item::Visit(body, Some(idx)));
            }
        }
    }
    cx.out.idents.sort();
    cx.out.idents.dedup();
    cx.out
}

fn txt(cx: &Cx, n: Node) -> String {
    n.utf8_text(cx.src).unwrap_or("").to_string()
}

// "a.B<C<D>>.E<F>" -> "a.B.E"
pub(crate) fn strip_args(s: &str) -> String {
    let (mut out, mut depth) = (String::new(), 0usize);
    for c in s.chars() {
        match c {
            '<' => depth += 1,
            '>' => depth = depth.saturating_sub(1),
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out.trim().to_string()
}

/// Deepest type nesting indexed; real code stays in single digits.
const MAX_NESTING: usize = 64;
/// Total bytes of type names per file. A source file is at most a few MiB; real names total far less.
const MAX_NAME_BYTES: usize = 4 << 20;

/// Nesting depth of a binary name: one per `$`.
fn depth(binary: &str) -> usize {
    binary.bytes().filter(|&b| b == b'$').count()
}

fn line(n: Node) -> u32 {
    n.start_position().row as u32 + 1
}

fn visit<'t>(cx: &mut Cx, n: Node<'t>, cur: Option<usize>, stack: &mut Vec<Item<'t>>) {
    let kind = n.kind();
    let mut inner = cur;
    let mut anon_extends = None;
    let tkind = match kind {
        "class_declaration" => Some(TypeKind::Class),
        "interface_declaration" => Some(TypeKind::Interface),
        "enum_declaration" => Some(TypeKind::Enum),
        "record_declaration" => Some(TypeKind::Record),
        "annotation_type_declaration" => Some(TypeKind::Annotation),
        _ => None,
    };
    // Each nested type's name repeats its parent's, so unbounded nesting costs quadratic memory
    // (and `parent()` below is O(depth)). Deeper types are skipped; their members join the parent.
    let too_deep = cur.is_some_and(|c| depth(&cx.out.types[c].binary) >= MAX_NESTING)
        || cx.name_bytes >= MAX_NAME_BYTES;
    if let (Some(k), Some(nm), false) = (tkind, n.child_by_field_name("name"), too_deep) {
        let name = txt(cx, nm);
        let member = n.parent().map(|p| p.kind());
        let (binary, kind) = match (cur, member) {
            (None, _) => (join(&cx.out.package, '.', &name), k),
            (
                Some(c),
                Some(
                    "class_body"
                    | "interface_body"
                    | "enum_body_declarations"
                    | "annotation_type_body",
                ),
            ) => (format!("{}${name}", cx.out.types[c].binary), k),
            (Some(c), _) => {
                let n = cx.counters[c].1.entry(name.clone()).or_insert(0);
                *n += 1;
                (
                    format!("{}${}{name}", cx.out.types[c].binary, n),
                    TypeKind::Local,
                )
            }
        };
        let extends = n
            .child_by_field_name("superclass")
            .and_then(|s| s.named_child(0))
            .map(|t| strip_args(&txt(cx, t)));
        let scope = (kind == TypeKind::Local)
            .then(|| {
                n.parent()
                    .map(|p| (p.start_byte() as u32, p.end_byte() as u32))
            })
            .flatten();
        cx.name_bytes += binary.len();
        let idx = push_type(
            cx,
            binary,
            kind,
            line(nm),
            extends,
            n.start_byte() as u32,
            scope,
        );
        cx.out.types[idx].access = access(
            n,
            matches!(member, Some("interface_body" | "annotation_type_body")),
        );
        for c in n.children(&mut n.walk()) {
            if matches!(c.kind(), "super_interfaces" | "extends_interfaces")
                && let Some(list) = c.named_child(0)
            {
                for t in list.named_children(&mut list.walk()) {
                    let i = strip_args(&txt(cx, t));
                    cx.out.types[idx].interfaces.push(i);
                }
            }
        }
        // Record components are (private) fields in the heap.
        if let Some(ps) = n.child_by_field_name("parameters") {
            for p in ps.named_children(&mut ps.walk()) {
                if let Some(pn) = p.child_by_field_name("name") {
                    let f = (txt(cx, pn), line(pn), Access::Private);
                    cx.out.types[idx].fields.push(f);
                }
            }
        }
        inner = Some(idx);
    } else {
        match kind {
            "package_declaration" => {
                if let Some(c) = n
                    .named_children(&mut n.walk())
                    .find(|c| c.kind().ends_with("identifier"))
                {
                    cx.out.package = txt(cx, c);
                }
            }
            "import_declaration" => import(cx, n),
            "field_declaration" | "constant_declaration" => {
                if let Some(c) = cur {
                    let k = cx.out.types[c].kind;
                    let a = access(n, matches!(k, TypeKind::Interface | TypeKind::Annotation));
                    for d in n.children_by_field_name("declarator", &mut n.walk()) {
                        if let Some(nm) = d.child_by_field_name("name") {
                            let f = (txt(cx, nm), line(nm), a);
                            cx.out.types[c].fields.push(f);
                        }
                    }
                }
            }
            "method_declaration" | "constructor_declaration" => {
                if let (Some(c), Some(nm)) = (cur, n.child_by_field_name("name")) {
                    let params = n.child_by_field_name("parameters").map_or(0, |p| {
                        p.named_children(&mut p.walk())
                            .filter(|x| matches!(x.kind(), "formal_parameter" | "spread_parameter"))
                            .count()
                    });
                    let m = (txt(cx, nm), line(nm), params.min(255) as u8);
                    cx.out.types[c].methods.push(m);
                }
            }
            "identifier" | "type_identifier" => cx.out.idents.push(txt(cx, n).into()),
            "object_creation_expression" => {
                anon_extends = n
                    .child_by_field_name("type")
                    .map(|t| strip_args(&txt(cx, t)));
            }
            "enum_constant" => {
                // Enum constants are fields in the heap.
                if let (Some(c), Some(nm)) = (cur, n.child_by_field_name("name")) {
                    let f = (txt(cx, nm), line(nm), Access::Inherited);
                    cx.out.types[c].fields.push(f);
                }
                // A constant's body subclasses its enum (a binary name, which resolution accepts as written).
                anon_extends = cur.map(|c| cx.out.types[c].binary.clone());
            }
            _ => {}
        }
    }
    let anon_owner = matches!(kind, "object_creation_expression" | "enum_constant");
    let kids: Vec<Node<'t>> = n.children(&mut n.walk()).collect();
    for c in kids.into_iter().rev() {
        if anon_owner && c.kind() == "class_body" && !too_deep {
            if let Some(p) = cur {
                stack.push(Item::Anon(c, p, n, anon_extends.clone()));
            }
        } else {
            stack.push(Item::Visit(c, inner));
        }
    }
}

/// A member declaration's access from its modifiers; interface/annotation members are public.
fn access(n: Node, in_interface: bool) -> Access {
    let has = |kw: &str| {
        n.children(&mut n.walk())
            .filter(|c| c.kind() == "modifiers")
            .any(|m| m.children(&mut m.walk()).any(|c| c.kind() == kw))
    };
    if in_interface || has("public") || has("protected") {
        Access::Inherited
    } else if has("private") {
        Access::Private
    } else {
        Access::Package
    }
}

fn join(pkg: &str, sep: char, name: &str) -> String {
    if pkg.is_empty() {
        name.to_string()
    } else {
        format!("{pkg}{sep}{name}")
    }
}

fn push_type(
    cx: &mut Cx,
    binary: String,
    kind: TypeKind,
    line: u32,
    extends: Option<String>,
    start: u32,
    scope: Option<(u32, u32)>,
) -> usize {
    cx.out.types.push(TypeDecl {
        binary,
        kind,
        line,
        extends,
        fields: vec![],
        methods: vec![],
        start,
        scope,
        access: Access::Private,
        interfaces: vec![],
    });
    cx.counters.push((0, HashMap::new()));
    cx.out.types.len() - 1
}

fn import(cx: &mut Cx, n: Node) {
    let mut w = n.walk();
    let kids: Vec<Node> = n.children(&mut w).collect();
    if kids.iter().any(|c| c.kind() == "static") {
        return;
    }
    let Some(name) = kids
        .iter()
        .find(|c| c.kind().ends_with("identifier"))
        .map(|c| txt(cx, *c))
    else {
        return;
    };
    if kids.iter().any(|c| c.kind() == "asterisk") {
        cx.out.wildcards.push(name);
    } else {
        cx.out.imports.push(name);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    use std::path::{Path, PathBuf};

    fn fixtures() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testing/fixtures/java")
    }

    fn src(rel: &str) -> String {
        std::fs::read_to_string(fixtures().join("src/main/java/com/example/leaks").join(rel))
            .unwrap()
    }

    fn find<'a>(d: &'a FileDecls, bin: &str) -> &'a TypeDecl {
        d.types
            .iter()
            .find(|t| t.binary == bin)
            .unwrap_or_else(|| panic!("no {bin}"))
    }

    #[test]
    fn binary_names_match_javac() {
        let d = parse_file(&src("nest/Nesting.java"));
        let p = "com.example.leaks.nest.";
        let want = [
            ("Nesting", TypeKind::Class),
            ("Nesting$1", TypeKind::Anonymous),
            ("Nesting$StaticInner", TypeKind::Class),
            ("Nesting$StaticInner$1", TypeKind::Anonymous),
            ("Nesting$Inner", TypeKind::Class),
            ("Nesting$1Local", TypeKind::Local),
            ("Nesting$2", TypeKind::Anonymous),
            ("Nesting$Mode", TypeKind::Enum),
            ("Nesting$Mode$1", TypeKind::Anonymous),
            ("Nesting$3", TypeKind::Anonymous),
            ("Nesting$3$1", TypeKind::Anonymous),
            ("Nesting$4", TypeKind::Anonymous),
            ("Nesting$2Local", TypeKind::Local),
        ];
        let got: BTreeSet<_> = d.types.iter().map(|t| t.binary.clone()).collect();
        let exp: BTreeSet<_> = want.iter().map(|(n, _)| format!("{p}{n}")).collect();
        assert_eq!(got, exp);
        assert_eq!(d.types.len(), want.len());
        for (n, k) in want {
            assert_eq!(find(&d, &format!("{p}{n}")).kind, k, "{n}");
        }
        assert_eq!(find(&d, &format!("{p}Nesting$1")).line, 5);
        assert_eq!(
            find(&d, &format!("{p}Nesting$1")).extends.as_deref(),
            Some("Runnable")
        );
    }

    fn walk(dir: &Path, ext: &str, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                walk(&p, ext, out);
            } else if p.extension().is_some_and(|x| x == ext) {
                out.push(p);
            }
        }
    }

    #[test]
    fn fixture_corpus_matches_compiled_classes() {
        let root = fixtures();
        let (sroot, croot) = (root.join("src/main/java"), root.join("classes"));
        let (mut java, mut class) = (vec![], vec![]);
        walk(&sroot, "java", &mut java);
        walk(&croot, "class", &mut class);
        let mut parsed = BTreeSet::new();
        for f in java {
            for t in parse_file(&std::fs::read_to_string(f).unwrap()).types {
                parsed.insert(t.binary);
            }
        }
        let compiled: BTreeSet<_> = class
            .iter()
            .map(|p| {
                let r = p.strip_prefix(&croot).unwrap().with_extension("");
                r.components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join(".")
            })
            .collect();
        assert_eq!(parsed, compiled);
    }

    #[test]
    fn fields_and_extends() {
        let d = parse_file(&src("repo/Repository.java"));
        assert!(
            find(&d, "com.example.leaks.repo.Repository")
                .fields
                .contains(&("ownerId".into(), 5, Access::Inherited))
        );

        let d = parse_file(&src("repo/PriceRuleRepository.java"));
        let t = find(&d, "com.example.leaks.repo.PriceRuleRepository");
        assert_eq!(t.extends.as_deref(), Some("Repository"));
        for f in ["ALL", "LISTENERS", "rules", "snapshot"] {
            assert!(t.fields.iter().any(|(n, ..)| n == f), "{f}");
        }
        assert!(t.methods.iter().any(|(n, _, c)| n == "lookup" && *c == 2));

        let d = parse_file(&src("healthy/BoundedLru.java"));
        let t = find(&d, "com.example.leaks.healthy.BoundedLru");
        assert_eq!(t.extends.as_deref(), Some("LinkedHashMap"));
    }

    #[test]
    fn imports_split() {
        let d = parse_file(&src("LeakLab.java"));
        assert!(
            d.imports
                .contains(&"com.example.leaks.repo.PriceRuleRepository".to_string())
        );
        assert!(d.wildcards.is_empty());
        let d = parse_file("package a; import b.*; import static c.D.e; class X {}");
        assert_eq!(d.wildcards, ["b"]);
        assert!(d.imports.is_empty());
    }

    #[test]
    fn crlf_lines_match_lf() {
        let lf = src("repo/Repository.java");
        let crlf = lf.replace('\n', "\r\n");
        let (a, b) = (parse_file(&lf), parse_file(&crlf));
        assert_eq!(a.types[0].fields, b.types[0].fields);
        assert_eq!(a.types[0].methods, b.types[0].methods);
        assert_eq!(a.types[0].line, b.types[0].line);
    }

    #[test]
    fn nested_type_names_have_a_total_byte_budget() {
        // Each member type copies its parent's full name: a 100 KB name with 2000 empty members would be 200 MB.
        let long = "L".repeat(100_000);
        let text = format!(
            "package p; class {long} {{ {} }}",
            "class a{} ".repeat(2000)
        );
        let d = parse_file(&text);
        let bytes: usize = d.types.iter().map(|t| t.binary.len()).sum();
        assert!(bytes <= MAX_NAME_BYTES + 200_000, "{bytes} bytes of names");
        assert!(d.types.len() > 1, "types under the budget are still kept");
    }

    #[test]
    fn deep_nesting_is_capped() {
        let n = 2000;
        let text = format!("package p; {}{}", "class A{".repeat(n), "}".repeat(n));
        let d = parse_file(&text);
        assert_eq!(d.types.len(), MAX_NESTING + 1);
        assert!(d.types.iter().all(|t| depth(&t.binary) <= MAX_NESTING));
    }

    #[test]
    fn malformed_keeps_partial() {
        let d = parse_file("package p; class A { int x; } class B extends {");
        let a = find(&d, "p.A");
        assert!(a.fields.iter().any(|(n, ..)| n == "x"));
        assert!(parse_file("").types.is_empty());
        assert!(parse_file("\u{0}\u{ffff}").types.is_empty());
        let deep = "class A { int x = ".to_string() + &"(".repeat(50_000);
        // 1 MB stack: the walk itself must not recurse.
        let t = std::thread::Builder::new().stack_size(1 << 20);
        t.spawn(move || parse_file(&deep)).unwrap().join().unwrap();
    }

    #[test]
    fn deep_expression_keeps_numbering() {
        // Left-associative `+` puts the first term 300 levels deep.
        let terms = " + \"a\"".repeat(300);
        let text = format!(
            "package p; class A {{ void m() {{\n String s = new Object() {{}}.toString(){terms};\n Object o = new Object() {{}};\n }} }}"
        );
        let d = parse_file(&text);
        assert_eq!(find(&d, "p.A$1").line, 2);
        assert_eq!(find(&d, "p.A$2").line, 3);
    }

    #[test]
    fn components_and_constants_are_fields() {
        let d = parse_file("package p; record R(int a,\n String b) {}\nenum E { X,\n Y { } }");
        assert_eq!(
            find(&d, "p.R").fields,
            [
                ("a".into(), 1, Access::Private),
                ("b".into(), 2, Access::Private)
            ]
        );
        assert_eq!(
            find(&d, "p.E").fields,
            [
                ("X".into(), 3, Access::Inherited),
                ("Y".into(), 4, Access::Inherited)
            ]
        );
        assert_eq!(find(&d, "p.E$1").kind, TypeKind::Anonymous);
        // A constant's body subclasses its enum.
        assert_eq!(find(&d, "p.E$1").extends.as_deref(), Some("p.E"));
    }

    #[test]
    fn lines_are_name_lines() {
        let d = parse_file(
            "package p;\n@Deprecated\npublic class B {\n  @Override\n  public\n  String toString() { return \"\"; }\n}",
        );
        assert_eq!(find(&d, "p.B").line, 3);
        assert_eq!(find(&d, "p.B").methods[0].1, 6);
    }
}
