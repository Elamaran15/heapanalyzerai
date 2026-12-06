//! Variables in scope at a source line: the method's parameters and the locals declared so far.
//! A heap dump records which objects a frame holds but not their names; these are the candidates.

use tree_sitter::{Node, Parser, Point};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Var {
    pub name: String,
    /// Declared simple type, generics stripped: `Map<String, List<A>>` -> `Map`; `var` when not knowable.
    pub ty: String,
    pub line: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MethodScope {
    pub is_static: bool,
    pub vars: Vec<Var>,
}

/// The variables in scope at 1-based `line`; `None` when the line is not inside a method or constructor.
/// Same bound as nav's: each `parent()` re-walks from the root, so the climb must stay short.
const MAX_DEPTH: usize = 256;

pub fn vars_at(text: &str, line: u32) -> Option<MethodScope> {
    let mut parser = Parser::new();
    parser
        .set_language(&tree_sitter_java::LANGUAGE.into())
        .ok()?;
    let tree = parser.parse(text, None)?;
    let row = line.checked_sub(1)? as usize;
    let col = text
        .lines()
        .nth(row)?
        .find(|c: char| !c.is_whitespace())
        .unwrap_or(0);
    let at = Point { row, column: col };
    let src = text.as_bytes();
    let mut vars = Vec::new();
    let mut node = tree.root_node().descendant_for_point_range(at, at)?;
    for _ in 0..MAX_DEPTH {
        match node.kind() {
            "method_declaration" | "constructor_declaration" => {
                if let Some(ps) = node.child_by_field_name("parameters") {
                    for p in children(ps) {
                        if matches!(p.kind(), "formal_parameter" | "spread_parameter") {
                            push_typed(&mut vars, p, src);
                        }
                    }
                }
                let is_static = children(node)
                    .find(|c| c.kind() == "modifiers")
                    .is_some_and(|m| text_of(m, src).split_whitespace().any(|w| w == "static"));
                vars.reverse();
                return Some(MethodScope { is_static, vars });
            }
            "block" | "switch_block_statement_group" | "constructor_body" => {
                for s in children(node).filter(|s| s.start_position().row <= row) {
                    if s.kind() == "local_variable_declaration" {
                        push_decl(&mut vars, s, src);
                    }
                }
            }
            "for_statement" => {
                for s in children(node).filter(|s| s.kind() == "local_variable_declaration") {
                    push_decl(&mut vars, s, src);
                }
            }
            "enhanced_for_statement" | "catch_formal_parameter" | "resource" => {
                push_typed(&mut vars, node, src)
            }
            "catch_clause" => {
                if let Some(p) = children(node).find(|c| c.kind() == "catch_formal_parameter") {
                    push_typed(&mut vars, p, src);
                }
            }
            "lambda_expression" => {
                if let Some(ps) = node.child_by_field_name("parameters") {
                    if ps.kind() == "identifier" {
                        vars.push(var(text_of(ps, src), "var".into(), ps));
                    } else {
                        for p in children(ps) {
                            match p.kind() {
                                "identifier" => vars.push(var(text_of(p, src), "var".into(), p)),
                                "formal_parameter" => push_typed(&mut vars, p, src),
                                _ => {}
                            }
                        }
                    }
                }
            }
            _ => {}
        }
        node = node.parent()?;
    }
    None
}

fn children<'t>(n: Node<'t>) -> impl Iterator<Item = Node<'t>> {
    (0..n.named_child_count()).filter_map(move |i| n.named_child(i as u32))
}

fn text_of(n: Node, src: &[u8]) -> String {
    n.utf8_text(src).unwrap_or("").to_string()
}

fn var(name: String, ty: String, at: Node) -> Var {
    Var {
        name,
        ty,
        line: at.start_position().row as u32 + 1,
    }
}

/// `List<a.B>` -> `List`, `a.b.C[]` -> `C[]`.
fn simple(ty: &str) -> String {
    let arrays = ty.matches("[]").count();
    let base = ty
        .split('<')
        .next()
        .unwrap_or(ty)
        .trim_end_matches("[]")
        .trim();
    let base = base.rsplit('.').next().unwrap_or(base);
    format!("{base}{}", "[]".repeat(arrays))
}

/// A node with `type` and `name` fields (parameter, enhanced-for, catch, resource).
fn push_typed(vars: &mut Vec<Var>, n: Node, src: &[u8]) {
    // A catch parameter keeps its type in a `catch_type` child (`A | B`), not a `type` field.
    let t = n
        .child_by_field_name("type")
        .or_else(|| children(n).find(|c| c.kind() == "catch_type"));
    let (Some(t), Some(name)) = (t, n.child_by_field_name("name")) else {
        return;
    };
    vars.push(var(text_of(name, src), simple(&text_of(t, src)), name));
}

/// `T a = …, b;` -> one Var per declarator; `var x = new Foo()` takes `Foo`.
fn push_decl(vars: &mut Vec<Var>, decl: Node, src: &[u8]) {
    let Some(t) = decl.child_by_field_name("type") else {
        return;
    };
    let declared = simple(&text_of(t, src));
    for d in children(decl).filter(|c| c.kind() == "variable_declarator") {
        let Some(name) = d.child_by_field_name("name") else {
            continue;
        };
        let ty = match d.child_by_field_name("value") {
            Some(v) if declared == "var" && v.kind() == "object_creation_expression" => v
                .child_by_field_name("type")
                .map_or(declared.clone(), |t| simple(&text_of(t, src))),
            _ => declared.clone(),
        };
        vars.push(var(text_of(name, src), ty, name));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SRC: &str = "package p;
class Helper {
    Map<String, List<Asset>> fetch(String account, int pages) {
        Map<String, Asset> assets = new HashMap<>();
        for (Asset a : load(account)) {
            assets.put(a.id(), a);
        }
        if (pages > 1) {
            List<Asset> extra = more();
            extra.size();
        }
        var buf = new StringBuilder();
        return null;
    }
    static void run(String[] args) {
        try {
            go();
        } catch (IllegalStateException e) {
            log(e);
        }
    }
    int x = 1;
}
";

    fn names(s: &MethodScope) -> Vec<(&str, &str)> {
        s.vars
            .iter()
            .map(|v| (v.name.as_str(), v.ty.as_str()))
            .collect()
    }

    #[test]
    fn params_and_locals_before_line() {
        let s = vars_at(SRC, 6).unwrap();
        let n = names(&s);
        assert!(
            n.contains(&("account", "String")) && n.contains(&("pages", "int")),
            "{n:?}"
        );
        assert!(n.contains(&("assets", "Map")), "{n:?}");
        assert!(
            !n.iter().any(|(v, _)| *v == "buf"),
            "declared after line 6: {n:?}"
        );
    }

    #[test]
    fn local_out_of_block_is_not_in_scope() {
        let s = vars_at(SRC, 12).unwrap();
        let n = names(&s).into_iter().map(|(v, _)| v).collect::<Vec<_>>();
        assert!(!n.contains(&"extra") && !n.contains(&"a"), "{n:?}");
        assert!(names(&vars_at(SRC, 10).unwrap()).contains(&("extra", "List")));
    }

    #[test]
    fn enhanced_for_var_in_scope() {
        assert!(names(&vars_at(SRC, 6).unwrap()).contains(&("a", "Asset")));
    }

    #[test]
    fn var_takes_the_constructed_type() {
        assert!(names(&vars_at(SRC, 13).unwrap()).contains(&("buf", "StringBuilder")));
    }

    #[test]
    fn static_method_flag() {
        assert!(!vars_at(SRC, 6).unwrap().is_static);
        let s = vars_at(SRC, 19).unwrap();
        assert!(s.is_static);
        let n = names(&s);
        assert!(
            n.contains(&("args", "String[]")) && n.contains(&("e", "IllegalStateException")),
            "{n:?}"
        );
    }

    #[test]
    fn generic_type_simple_name() {
        assert_eq!(simple("Map<String, List<a.Asset>>"), "Map");
        assert_eq!(simple("java.util.List<X>[]"), "List[]");
    }

    #[test]
    fn a_line_nested_past_the_depth_cap_is_not_resolved() {
        // Each parent() re-walks from the root, so an unbounded climb is quadratic in nesting depth.
        let n = 4 * MAX_DEPTH;
        let text = format!(
            "class A {{\nvoid m() {{\n{}\nint x = 1;\n{}\n}}\n}}\n",
            "{".repeat(n),
            "}".repeat(n)
        );
        assert!(vars_at(&text, 4).is_none());
    }

    #[test]
    fn line_outside_method_is_none() {
        assert!(vars_at(SRC, 22).is_none());
        assert!(vars_at(SRC, 999).is_none());
    }
}
