//! Best-effort go-to-definition at a cursor (spec §4), each target labelled with its confidence.

use crate::index::{Confidence, Index};
use crate::parse::{FileDecls, TypeKind, parse_file, strip_args};
use crate::resolve::Hit;
use Confidence::{Exact, Likely, Possible};
use serde::Serialize;
use std::time::{Duration, Instant};
use tree_sitter::{Node, Parser, Tree};

/// `references` stops after this many hits.
pub const MAX_REFERENCES: usize = 1_000;
/// Identifiers nested deeper are not resolved: tree-sitter keeps no parent links, so every climb
/// re-walks from the root and a crafted `x+x+…+x` would cost quadratic time per lookup.
const MAX_DEPTH: usize = 256;
/// `references` returns what it has found once this much time has passed.
const REFERENCES_TIME: Duration = Duration::from_secs(3);

// Every class inherits these from java.lang.Object, whose source is never indexed.
const OBJECT_METHODS: &[&str] = &[
    "toString",
    "equals",
    "hashCode",
    "getClass",
    "notify",
    "notifyAll",
    "wait",
    "clone",
    "finalize",
];

#[derive(Serialize, Clone, PartialEq, Debug)]
pub struct Target {
    pub path: String,
    pub line: u32,
    pub confidence: Confidence,
    /// The symbol and where it is: `"Repository.ownerId"`, `"PriceRuleRepository"`, `"local r"`.
    pub label: String,
    /// Binary name of the declaring type (for a local: the type whose code declares it).
    pub class_name: String,
}

/// Byte offset of 1-based UTF-16 column `col` (Monaco) in `line_text`; `None` past the end or
/// inside a surrogate pair.
pub(crate) fn utf16_to_byte(line_text: &str, col: u32) -> Option<usize> {
    let want = col.checked_sub(1)? as usize;
    let mut units = 0;
    for (i, c) in line_text.char_indices() {
        if units == want {
            return Some(i);
        }
        units += c.len_utf16();
    }
    (units == want).then_some(line_text.len())
}

fn byte_at(text: &str, line: u32, col: u32) -> Option<usize> {
    let n = line.checked_sub(1)? as usize;
    let start: usize = text.split('\n').take(n).map(|l| l.len() + 1).sum();
    let l = text.split('\n').nth(n)?;
    Some(start + utf16_to_byte(l.strip_suffix('\r').unwrap_or(l), col)?)
}

/// A variable the cursor's name denotes: where it is declared, and its declared type (as written)
/// with the type and byte position it is resolved from.
struct Var {
    targets: Vec<Target>,
    ty: Option<String>,
    scope: Option<usize>,
    at: Option<u32>,
}

/// A local's name node, its declared type node, and whether it is a pattern variable (whose
/// flow scope we only approximate).
type Local<'t> = (Node<'t>, Option<Node<'t>>, bool);

struct Cx<'a> {
    idx: &'a Index,
    file: usize,
    src: &'a [u8],
    // The open text's declarations: map syntax nodes to binary names when it differs from the index.
    fresh: &'a FileDecls,
    at: u32,
}

impl Index {
    /// `line` 1-based, `col` 1-based UTF-16 (Monaco). `path` must be an indexed file; otherwise empty.
    pub fn definition(&self, path: &str, text: &str, line: u32, col: u32) -> Vec<Target> {
        let Some(&file) = self.by_path.get(&path.replace('\\', "/")) else {
            return vec![];
        };
        let Some(tree) = java_tree(text) else {
            return vec![];
        };
        let Some(node) = cursor_ident(&tree, text, line, col) else {
            return vec![];
        };
        self.cx(file, text, &parse_file(text), node)
            .definition(node)
    }

    /// Every occurrence of the cursor's symbol, its declaration included, in path then line order
    /// (one hit per line), at most `MAX_REFERENCES`. `read` supplies other files' text; only files
    /// whose identifiers include the name are read, and `None` skips that file.
    pub fn references(
        &self,
        path: &str,
        text: &str,
        line: u32,
        col: u32,
        read: &dyn Fn(&str) -> Option<String>,
    ) -> Vec<Target> {
        let deadline = Instant::now() + REFERENCES_TIME;
        self.references_until(path, text, line, col, read, deadline)
    }

    pub(crate) fn references_until(
        &self,
        path: &str,
        text: &str,
        line: u32,
        col: u32,
        read: &dyn Fn(&str) -> Option<String>,
        deadline: Instant,
    ) -> Vec<Target> {
        let Some(&open) = self.by_path.get(&path.replace('\\', "/")) else {
            return vec![];
        };
        let Some(tree) = java_tree(text) else {
            return vec![];
        };
        let Some(node) = cursor_ident(&tree, text, line, col) else {
            return vec![];
        };
        let name = node.utf8_text(text.as_bytes()).unwrap_or("");
        let targets = self
            .cx(open, text, &parse_file(text), node)
            .definition(node);
        if targets.is_empty() {
            return vec![];
        }
        let mut files: Vec<usize> = (0..self.files.len())
            .filter(|&f| {
                let file = &self.files[f];
                let idents = &file.decls.idents;
                self.by_path.get(&file.rel_path) == Some(&f)
                    && (f == open || idents.binary_search_by(|i| (**i).cmp(name)).is_ok())
            })
            .collect();
        files.sort_by(|&a, &b| self.files[a].rel_path.cmp(&self.files[b].rel_path));
        let mut out = vec![];
        for f in files {
            if Instant::now() >= deadline {
                break;
            }
            let other;
            let src = if f == open {
                text
            } else {
                match read(&self.files[f].rel_path) {
                    Some(s) => {
                        other = s;
                        other.as_str()
                    }
                    None => continue,
                }
            };
            self.refs_in(f, src, name, &targets, &mut out, deadline);
            if out.len() >= MAX_REFERENCES {
                out.truncate(MAX_REFERENCES);
                break;
            }
        }
        out
    }

    /// Appends the occurrences of `name` in file `f` (text `src`) that resolve to one of `targets`.
    fn refs_in(
        &self,
        f: usize,
        src: &str,
        name: &str,
        targets: &[Target],
        out: &mut Vec<Target>,
        deadline: Instant,
    ) {
        let Some(tree) = java_tree(src) else { return };
        let fresh = parse_file(src);
        let same = |a: &Target, b: &Target| {
            (a.path == b.path && a.line == b.line)
                && (a.label == b.label && a.class_name == b.class_name)
        };
        let start = out.len();
        let mut c = tree.walk();
        'walk: loop {
            let n = c.node();
            if matches!(n.kind(), "identifier" | "type_identifier")
                && n.utf8_text(src.as_bytes()) == Ok(name)
            {
                // Each lookup costs at least linear time in a crafted file, so bound the whole walk.
                if out.len() >= MAX_REFERENCES || Instant::now() >= deadline {
                    break;
                }
                let cx = self.cx(f, src, &fresh, n);
                let r = cx.definition(n);
                let hit = r
                    .iter()
                    .filter_map(|o| {
                        let t = targets.iter().find(|t| same(o, t))?;
                        Some(o.confidence.min(t.confidence))
                    })
                    .max();
                if let Some(conf) = hit {
                    // Several candidates: the occurrence may mean another of them.
                    let confidence = if r.len() > 1 { Possible } else { conf };
                    let line = line(n);
                    match out[start..].last_mut() {
                        Some(last) if last.line == line => {
                            last.confidence = last.confidence.max(confidence)
                        }
                        _ => out.push(Target {
                            path: self.files[f].rel_path.clone(),
                            line,
                            confidence,
                            label: line_text(src, n.start_byte()),
                            class_name: cx
                                .enclosing(n)
                                .map(|t| self.files[f].decls.types[t].binary.clone())
                                .or_else(|| self.top_level_class(&self.files[f].rel_path))
                                .unwrap_or_default(),
                        }),
                    }
                }
            }
            if (c.depth() as usize) + 1 < MAX_DEPTH && c.goto_first_child() {
                continue;
            }
            while !c.goto_next_sibling() {
                if !c.goto_parent() {
                    break 'walk;
                }
            }
        }
    }

    fn cx<'a>(&'a self, file: usize, src: &'a str, fresh: &'a FileDecls, at: Node) -> Cx<'a> {
        Cx {
            idx: self,
            file,
            src: src.as_bytes(),
            fresh,
            at: at.start_byte() as u32,
        }
    }

    fn target(&self, (f, t, confidence): Hit, line: u32, member: Option<&str>) -> Target {
        let class_name = self.files[f].decls.types[t].binary.clone();
        let simple = class_name
            .rsplit('.')
            .next()
            .unwrap_or("")
            .replace('$', ".");
        Target {
            path: self.files[f].rel_path.clone(),
            line,
            confidence,
            label: member.map_or(simple.clone(), |m| format!("{simple}.{m}")),
            class_name,
        }
    }
}

fn java_tree(text: &str) -> Option<Tree> {
    let mut parser = Parser::new();
    parser
        .set_language(&tree_sitter_java::LANGUAGE.into())
        .ok()?;
    parser.parse(text, None)
}

/// The identifier at the cursor; a cursor just past a word's end still means that word.
fn cursor_ident<'t>(tree: &'t Tree, text: &str, line: u32, col: u32) -> Option<Node<'t>> {
    let b = byte_at(text, line, col)?;
    let ident = |b: usize| {
        // Walk down with a cursor: it gives the depth without the costly `parent` calls.
        let mut c = tree.walk();
        while c.goto_first_child_for_byte(b).is_some() {
            if c.depth() as usize >= MAX_DEPTH {
                return None;
            }
        }
        // The cursor also steps into a node that starts after `b` (`b` on whitespace).
        let n = c.node();
        (n.start_byte() <= b && matches!(n.kind(), "identifier" | "type_identifier")).then_some(n)
    };
    ident(b).or_else(|| ident(b.checked_sub(1)?))
}

/// The trimmed text of the line holding byte `b`, at most 200 chars.
fn line_text(src: &str, b: usize) -> String {
    let s = src[..b].rfind('\n').map_or(0, |i| i + 1);
    let e = src[b..].find('\n').map_or(src.len(), |i| b + i);
    src[s..e].trim().chars().take(200).collect()
}

fn line(n: Node) -> u32 {
    n.start_position().row as u32 + 1
}

impl Cx<'_> {
    fn text(&self, n: Node) -> &str {
        n.utf8_text(self.src).unwrap_or("")
    }

    fn definition(&self, node: Node) -> Vec<Target> {
        let name = self.text(node);
        if node.kind() == "type_identifier" {
            return self.types(&self.qualified(node), node);
        }
        let Some(p) = node.parent() else {
            return vec![];
        };
        let is = |field: &str| p.child_by_field_name(field) == Some(node);
        match p.kind() {
            "scoped_identifier" => self.types(&self.qualified(node), node),
            // Labels, annotation element keys and package names are not declarations we index.
            "labeled_statement"
            | "break_statement"
            | "continue_statement"
            | "package_declaration" => {
                vec![]
            }
            "element_value_pair" if is("key") => vec![],
            "field_access" if is("field") => p
                .child_by_field_name("object")
                .map_or(vec![], |o| self.access(o, name, false)),
            "method_invocation" if is("name") => match p.child_by_field_name("object") {
                Some(o) => self.access(o, name, true),
                None => self.bare_method(node, name),
            },
            // `Left::name`: the left side is the first named child.
            "method_reference" if p.named_child(0) != Some(node) => p
                .named_child(0)
                .map_or(vec![], |o| self.access(o, name, true)),
            _ => {
                if let Some(d) = self.declaration(node, p) {
                    return d;
                }
                if let Some(v) = self.var(node, name) {
                    return v.targets;
                }
                let t = self.types(name, node);
                if t.is_empty() {
                    self.possible(name, None)
                } else {
                    t
                }
            }
        }
    }

    /// The cursor is on the name a declaration introduces: that declaration itself.
    fn declaration(&self, node: Node, p: Node) -> Option<Vec<Target>> {
        let named = p.child_by_field_name("name") == Some(node);
        let name = self.text(node);
        let member = || {
            let t = self.enclosing(node);
            t.map(|t| {
                self.idx
                    .target((self.file, t, Exact), line(node), Some(name))
            })
            .into_iter()
            .collect()
        };
        let grand = p.parent().map(|g| g.kind());
        let great = p.parent().and_then(|g| g.parent()).map(|g| g.kind());
        Some(match p.kind() {
            "class_declaration"
            | "interface_declaration"
            | "enum_declaration"
            | "record_declaration"
            | "annotation_type_declaration"
                if named =>
            {
                let t = p
                    .child_by_field_name("body")
                    .and_then(|b| self.body_type(b));
                let types = &self.idx.files[self.file].decls.types;
                t.map(|t| self.idx.target((self.file, t, Exact), types[t].line, None))
                    .into_iter()
                    .collect()
            }
            "method_declaration"
            | "constructor_declaration"
            | "annotation_type_element_declaration"
            | "enum_constant"
                if named =>
            {
                member()
            }
            "variable_declarator"
                if named && matches!(grand, Some("field_declaration" | "constant_declaration")) =>
            {
                member()
            }
            // Record components are fields.
            "formal_parameter" if named && great == Some("record_declaration") => member(),
            "variable_declarator"
            | "formal_parameter"
            | "catch_formal_parameter"
            | "resource"
            | "enhanced_for_statement"
            | "instanceof_expression"
                if named =>
            {
                vec![self.local_target(node, Exact)]
            }
            "inferred_parameters" | "type_pattern" | "record_pattern_component" => {
                vec![self.local_target(node, Exact)]
            }
            "lambda_expression" if p.child_by_field_name("parameters") == Some(node) => {
                vec![self.local_target(node, Exact)]
            }
            _ => return None,
        })
    }

    fn local_target(&self, decl: Node, confidence: Confidence) -> Target {
        let class_name = self.enclosing(decl).map_or(String::new(), |t| {
            self.idx.files[self.file].decls.types[t].binary.clone()
        });
        Target {
            path: self.idx.files[self.file].rel_path.clone(),
            line: line(decl),
            confidence,
            label: format!("local {}", self.text(decl)),
            class_name,
        }
    }

    /// `a.b.C` up to and including `node` when it is part of a qualified name.
    fn qualified(&self, node: Node) -> String {
        let mut top = node;
        while let Some(p) = top
            .parent()
            .filter(|p| matches!(p.kind(), "scoped_identifier" | "scoped_type_identifier"))
        {
            top = p;
        }
        let s = &self.src[top.start_byte()..node.end_byte()];
        let s = String::from_utf8_lossy(s);
        s.chars().filter(|c| !c.is_whitespace()).collect()
    }

    /// The indexed type whose body `body` is.
    fn body_type(&self, body: Node) -> Option<usize> {
        if !matches!(
            body.kind(),
            "class_body" | "interface_body" | "enum_body" | "annotation_type_body"
        ) {
            return None;
        }
        // A declaration starts at its node, an anonymous class at its `new` or enum constant.
        let start = body.parent()?.start_byte() as u32;
        let binary = &self.fresh.types.iter().find(|t| t.start == start)?.binary;
        let types = &self.idx.files[self.file].decls.types;
        types.iter().position(|t| &t.binary == binary)
    }

    fn enclosing(&self, n: Node) -> Option<usize> {
        std::iter::successors(n.parent(), |p| p.parent()).find_map(|p| self.body_type(p))
    }

    fn types(&self, name: &str, node: Node) -> Vec<Target> {
        let from = self.enclosing(node);
        let hits = self.idx.resolve_type(self.file, from, name, Some(self.at));
        hits.into_iter()
            .map(|h| {
                let line = self.idx.files[h.0].decls.types[h.1].line;
                self.idx.target(h, line, None)
            })
            .collect()
    }

    /// Whether type `t` may inherit a field (`method` false) or method `name` from a supertype the
    /// index cannot see: a superclass walk that stopped, any interface (constants, default
    /// methods), and for methods an unindexed JDK superclass, the implicit Enum, or Object's own.
    fn opaque(&self, (f, t): (usize, usize), name: &str, method: bool) -> bool {
        let (chain, stop) = self.idx.chain((f, t, Exact));
        let types = |&(f, t, _): &Hit| &self.idx.files[f].decls.types[t];
        if stop.is_some() || chain.iter().any(|h| !types(h).interfaces.is_empty()) {
            return true;
        }
        let last = chain.last().map(types);
        method
            && (OBJECT_METHODS.contains(&name)
                || last.is_some_and(|l| {
                    l.extends.is_some() || matches!(l.kind, TypeKind::Enum | TypeKind::Annotation)
                }))
    }

    /// The nearest field, or every method, named `name` along `start`'s superclass chain. Overloads
    /// (anywhere in the chain, or possibly in a supertype the index cannot see) are each `Possible`.
    fn members(&self, start: Hit, name: &str, method: bool, cap: Confidence) -> Vec<Target> {
        let (chain, _) = self.idx.chain(start);
        let mut found = self.idx.members(&chain, name, method);
        if !method {
            found.truncate(1);
        }
        let several = found.len() > 1
            || (method && !found.is_empty() && self.opaque((start.0, start.1), name, true));
        found
            .into_iter()
            .map(|((f, t, c), line)| {
                let c = if several { Possible } else { c.min(cap) };
                self.idx.target((f, t, c), line, Some(name))
            })
            .collect()
    }

    /// `object.name`, `object.name(...)` or `object::name`.
    fn access(&self, object: Node, name: &str, method: bool) -> Vec<Target> {
        let own = self.enclosing(object);
        let (ty, scope, at) = match object.kind() {
            "this" => {
                return own.map_or(vec![], |t| {
                    self.members((self.file, t, Exact), name, method, Exact)
                });
            }
            "super" => {
                let Some(t) = own else { return vec![] };
                let (chain, _) = self.idx.chain((self.file, t, Exact));
                let Some(&sup) = chain.get(1) else {
                    return self.possible(name, Some(method));
                };
                return self.members(sup, name, method, Exact);
            }
            "identifier" => {
                let o = self.text(object);
                match self.var(object, o) {
                    Some(v) => (v.ty, v.scope, v.at),
                    // Not a variable: a type name (static access).
                    None => (Some(o.to_string()), own, Some(self.at)),
                }
            }
            "type_identifier" | "scoped_type_identifier" | "generic_type" => {
                (Some(strip_args(self.text(object))), own, Some(self.at))
            }
            _ => (None, None, None),
        };
        if let Some(ty) = ty {
            let hits = self.idx.resolve_type(self.file, scope, &ty, at);
            if let [h] = hits[..]
                && h.2 > Possible
            {
                return self.members(h, name, method, Likely);
            }
        }
        self.possible(name, Some(method))
    }

    /// An unqualified call: a method of the innermost enclosing type (with superclasses) that has
    /// one. Past a type that may inherit `name` unseen, a hit further out is only possible.
    fn bare_method(&self, node: Node, name: &str) -> Vec<Target> {
        let types =
            std::iter::successors(node.parent(), |p| p.parent()).filter_map(|p| self.body_type(p));
        let mut unsure = false;
        for t in types {
            let mut found = self.members((self.file, t, Exact), name, true, Exact);
            if !found.is_empty() {
                if unsure {
                    found.iter_mut().for_each(|f| f.confidence = Possible);
                }
                return found;
            }
            unsure |= self.opaque((self.file, t), name, true);
        }
        self.possible(name, Some(true))
    }

    /// Every indexed field (`method` false) or method (true) named `name`; `None`: both.
    fn possible(&self, name: &str, method: Option<bool>) -> Vec<Target> {
        let all = self.idx.by_member.get(name).map_or(&[][..], Vec::as_slice);
        all.iter()
            .filter(|&&(.., m)| method.is_none_or(|w| w == m))
            .map(|&(f, t, line, _)| self.idx.target((f, t, Possible), line, Some(name)))
            .collect()
    }

    /// A local, parameter or field named `name` in scope at `node`: Java's innermost-first order,
    /// so a local of a method shadows its class's fields, which shadow an outer method's locals.
    fn var(&self, node: Node, name: &str) -> Option<Var> {
        // A supertype on the way out that the index cannot see might declare the name itself.
        let mut unsure = false;
        let mut cur = node;
        while let Some(p) = cur.parent() {
            if let Some(t) = self.body_type(p) {
                let (chain, _) = self.idx.chain((self.file, t, Exact));
                let pkg = &self.idx.files[self.file].decls.package;
                // A superclass field that is not inherited (private, or package-private elsewhere)
                // does not shadow the enclosing scopes.
                let field = self
                    .idx
                    .members(&chain, name, false)
                    .into_iter()
                    .find(|&(h, _)| {
                        (h.0, h.1) == (self.file, t) || self.idx.field_inherited(h, name, pkg)
                    });
                if let Some((h, line)) = field {
                    let c = if unsure { Possible } else { h.2 };
                    let own = (h.0, h.1) == (self.file, t);
                    return Some(Var {
                        targets: vec![self.idx.target((h.0, h.1, c), line, Some(name))],
                        ty: own.then(|| self.field_type(p, name)).flatten(),
                        scope: Some(t),
                        at: None,
                    });
                }
                unsure |= self.opaque((self.file, t), name, false);
            } else if let Some((decl, ty, pattern)) = self.local_in(p, cur, name) {
                let c = if unsure {
                    Possible
                } else if pattern {
                    Likely
                } else {
                    Exact
                };
                return Some(Var {
                    targets: vec![self.local_target(decl, c)],
                    ty: ty.map(|t| strip_args(self.text(t))),
                    scope: self.enclosing(p),
                    at: Some(decl.start_byte() as u32),
                });
            }
            cur = p;
        }
        None
    }

    /// The declared type of field `name` in type body `body`, as written.
    fn field_type(&self, body: Node, name: &str) -> Option<String> {
        let mut decls: Vec<Node> = body.named_children(&mut body.walk()).collect();
        // An enum's fields sit in its `enum_body_declarations`.
        if let Some(d) = decls.iter().find(|d| d.kind() == "enum_body_declarations") {
            decls = d.named_children(&mut d.walk()).collect();
        }
        decls.iter().find_map(|d| {
            let named = d
                .children_by_field_name("declarator", &mut d.walk())
                .any(|v| {
                    v.child_by_field_name("name")
                        .is_some_and(|n| self.text(n) == name)
                });
            (d.kind() == "field_declaration" && named)
                .then(|| d.child_by_field_name("type"))
                .flatten()
                .map(|t| strip_args(self.text(t)))
        })
    }

    /// A local or parameter named `name` that node `p` declares and that is visible from its child
    /// `cur`.
    fn local_in<'t>(&self, p: Node<'t>, cur: Node<'t>, name: &str) -> Option<Local<'t>> {
        let hit = |n: Option<Node<'t>>, ty: Option<Node<'t>>| {
            n.filter(|n| n.kind() == "identifier" && self.text(*n) == name)
                .map(|n| (n, ty, false))
        };
        // A parameter-like node: `T x`, a lambda's bare `x`, or a varargs `T... x`.
        let param = |x: Node<'t>| {
            if x.kind() == "identifier" {
                return hit(Some(x), None);
            }
            let n = x.child_by_field_name("name").or_else(|| {
                let d = x
                    .named_children(&mut x.walk())
                    .find(|c| c.kind() == "variable_declarator");
                d.and_then(|d| d.child_by_field_name("name"))
            });
            hit(n, x.child_by_field_name("type"))
        };
        if p.kind() == "enhanced_for_statement"
            && let Some(h) = hit(p.child_by_field_name("name"), p.child_by_field_name("type"))
        {
            return Some(h);
        }
        let lambda_param = (p.kind() == "lambda_expression")
            .then(|| p.child_by_field_name("parameters"))
            .flatten();
        for c in p.named_children(&mut p.walk()) {
            // Locals are visible after their declaration; parameters precede the body anyway.
            if c.start_byte() > cur.start_byte() {
                break;
            }
            let found = match c.kind() {
                "local_variable_declaration" => c
                    .children_by_field_name("declarator", &mut c.walk())
                    .find_map(|d| {
                        hit(d.child_by_field_name("name"), c.child_by_field_name("type"))
                    }),
                "formal_parameters" | "inferred_parameters" | "resource_specification" => {
                    c.named_children(&mut c.walk()).find_map(param)
                }
                "catch_formal_parameter" | "resource" => param(c),
                "identifier" if Some(c) == lambda_param => param(c),
                _ => None,
            };
            if found.is_some() {
                return found;
            }
            if c != cur
                && let Some(pv) = self.pattern_in(c, name)
            {
                return Some(pv);
            }
        }
        None
    }

    /// A pattern variable named `name` bound inside `n` (an earlier sibling of the cursor's
    /// branch): `x instanceof T v`, `case T v`, record pattern components. Java's flow scoping is
    /// approximated by "bound earlier in an enclosing construct".
    fn pattern_in<'t>(&self, n: Node<'t>, name: &str) -> Option<Local<'t>> {
        let mut stack = vec![n];
        while let Some(x) = stack.pop() {
            let (v, ty) = match x.kind() {
                // Bindings inside these never reach the cursor.
                "lambda_expression" | "class_body" | "block" if x != n => continue,
                "instanceof_expression" => (
                    x.child_by_field_name("name"),
                    x.child_by_field_name("right"),
                ),
                "type_pattern" | "record_pattern_component" => {
                    let k = x.named_child_count();
                    let v = k.checked_sub(1).and_then(|i| x.named_child(i as u32));
                    (v, x.named_child(0).filter(|_| k > 1))
                }
                _ => (None, None),
            };
            if let Some(v) = v.filter(|v| v.kind() == "identifier" && self.text(*v) == name) {
                return Some((v, ty, true));
            }
            stack.extend(x.named_children(&mut x.walk()));
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::{MAX_DEPTH, utf16_to_byte};
    use crate::{Entry, Index, build};
    use std::time::Instant;

    fn one_file(text: &str) -> Index {
        build(vec![Entry {
            source_id: 0,
            priority: 0,
            rel_path: "T.java".into(),
            text: text.into(),
        }])
    }

    #[test]
    fn deep_identifiers_are_not_resolved() {
        let e = vec!["x"; 4 * MAX_DEPTH].join("+");
        let text = format!("class T {{ int x;\nint f() {{ return {e}; }} }}");
        let idx = one_file(&text);
        let l2 = text.lines().nth(1).unwrap();
        let deepest = l2.find("return x").unwrap() as u32 + 8;
        let last = l2.rfind('x').unwrap() as u32 + 1;
        assert!(idx.definition("T.java", &text, 2, deepest).is_empty());
        assert_eq!(idx.definition("T.java", &text, 2, last).len(), 1);
        let r = idx.references("T.java", &text, 2, last, &|_| None);
        assert_eq!(r.first().map(|t| t.line), Some(1), "{r:?}");
        assert!(r.iter().all(|t| t.line <= 2), "{r:?}");
    }

    #[test]
    fn references_stop_at_the_deadline() {
        let text = "class T { int x;\nvoid f() { x = 1; } }";
        let idx = one_file(text);
        let past = Instant::now();
        assert!(
            idx.references_until("T.java", text, 1, 15, &|_| None, past)
                .is_empty()
        );
        assert_eq!(idx.references("T.java", text, 1, 15, &|_| None).len(), 2);
    }

    #[test]
    fn utf16_columns() {
        assert_eq!(utf16_to_byte("é𝄞x", 4), Some(6));
        assert_eq!(utf16_to_byte("é𝄞x", 1), Some(0));
        assert_eq!(utf16_to_byte("é𝄞x", 5), Some(7));
        assert_eq!(utf16_to_byte("é𝄞x", 3), None); // inside the surrogate pair
        assert_eq!(utf16_to_byte("é𝄞x", 6), None);
        assert_eq!(utf16_to_byte("x", 0), None);
    }
}
