//! Type-name resolution (spec §4) and `code_anchor`.

use crate::index::{CodeAnchor, Confidence, Index, Unresolved};
use crate::parse::{Access, TypeKind};
use std::cell::Cell;
use std::collections::HashSet;

pub(crate) type Hit = (usize, usize, Confidence);

// Bounds the supertype resolutions one lookup makes: each resolves an `extends` in an enclosing
// scope, which may resolve more, and cyclic nesting would otherwise branch exponentially.
const MAX_STEPS: u32 = 64;

// JDK supertypes that declare no member types or accessible fields: missing their source leaves
// nothing unknown. Types that do declare some (Map, Thread, ...) must not be listed.
const MEMBERLESS_JDK: &[&str] = &[
    "java.lang.Object",
    "java.lang.Runnable",
    "java.lang.Cloneable",
    "java.lang.Comparable",
    "java.lang.AutoCloseable",
    "java.lang.Iterable",
    "java.lang.CharSequence",
    "java.lang.Throwable",
    "java.lang.Exception",
    "java.lang.RuntimeException",
    "java.lang.Error",
    "java.lang.IllegalArgumentException",
    "java.lang.IllegalStateException",
    "java.io.Serializable",
    "java.io.Closeable",
    "java.io.IOException",
];

fn numbered(binary: &str) -> bool {
    binary
        .split('$')
        .skip(1)
        .any(|s| s.starts_with(|c: char| c.is_ascii_digit()))
}

impl Index {
    /// Whether supertype `name`, written in `files[file]` and not found in the index, is in
    /// `MEMBERLESS_JDK` (by single-type import, implicit `java.lang`, or as written).
    fn memberless_jdk(&self, file: usize, name: &str) -> bool {
        let Some(d) = self.files.get(file).map(|f| &f.decls) else {
            return false;
        };
        let fqn = if name.contains('.') {
            name.to_string()
        } else if let Some(i) = d
            .imports
            .iter()
            .find(|i| i.rsplit('.').next() == Some(name))
        {
            i.clone()
        } else {
            format!("java.lang.{name}")
        };
        MEMBERLESS_JDK.contains(&fqn.as_str())
    }

    /// The declaration of a binary name after the duplicate rule.
    fn pick(&self, binary: &str) -> Result<Hit, String> {
        let all = self.by_binary.get(binary).map_or(&[][..], Vec::as_slice);
        let Some(best) = all.iter().map(|&(f, _)| self.files[f].priority).min() else {
            return Err(format!("no source for {binary}"));
        };
        let top: Vec<_> = all
            .iter()
            .copied()
            .filter(|&(f, _)| self.files[f].priority == best)
            .collect();
        // javac's `$N` numbering is a rule we follow, not something the source states.
        let conf = if numbered(binary) {
            Confidence::Likely
        } else {
            Confidence::Exact
        };
        if let [(f, t)] = top[..] {
            return Ok((f, t, conf));
        }
        let under = |f: usize, dir: &str| format!("/{}", self.files[f].rel_path).contains(dir);
        let main: Vec<_> = top
            .iter()
            .filter(|&&(f, _)| under(f, "/src/main/"))
            .collect();
        if let [&(f, t)] = main[..]
            && top.iter().all(|&(g, _)| g == f || under(g, "/src/test/"))
        {
            return Ok((f, t, Confidence::Likely));
        }
        Err(format!("{} declarations found", top.len()))
    }

    /// `a.B.C` as a binary name that exists: `a.B.C`, then `a.B$C`, then `a$B$C`.
    fn dotted(&self, name: &str) -> Option<String> {
        let mut s = name.to_string();
        loop {
            if self.by_binary.contains_key(&s) {
                return Some(s);
            }
            let i = s.rfind('.')?;
            s.replace_range(i..=i, "$");
        }
    }

    /// Every supertype (superclasses and interfaces, transitively) of `files[file].types[t]` that
    /// resolves through the index, and whether one did not (an unknown supertype may declare any
    /// member type).
    fn supers(&self, file: usize, t: usize, steps: &Cell<u32>) -> (Vec<String>, bool) {
        let (mut out, mut gap) = (vec![], false);
        let mut seen = HashSet::from([(file, t)]);
        let mut queue = vec![(file, t)];
        while let Some((f, t)) = queue.pop() {
            let ty = &self.files[f].decls.types[t];
            for name in ty.extends.iter().chain(&ty.interfaces) {
                if steps.get() == 0 {
                    gap = true;
                    continue;
                }
                steps.set(steps.get() - 1);
                match self.resolve(f, Some(t), name, false, steps, None) {
                    Ok(h) if h.len() == 1 && h[0].2 > Confidence::Possible => {
                        // A revisit is a diamond or a cycle: nothing new to inherit.
                        if seen.insert((h[0].0, h[0].1)) {
                            queue.push((h[0].0, h[0].1));
                            out.push(self.files[h[0].0].decls.types[h[0].1].binary.clone());
                        }
                    }
                    Err(_) if self.memberless_jdk(f, name) => {}
                    _ => gap = true,
                }
            }
        }
        (out, gap)
    }

    /// Whether member type `binary` exists and is inherited by a subclass in package `pkg`.
    fn inherited(&self, binary: &str, pkg: &str) -> bool {
        self.by_binary.get(binary).is_some_and(|v| {
            v.iter()
                .any(|&(f, t)| match self.files[f].decls.types[t].access {
                    Access::Inherited => true,
                    Access::Package => self.files[f].decls.package == pkg,
                    Access::Private => false,
                })
        })
    }

    /// Binary names a type name written in `files[file].types[from_type]` may denote. Java scoping:
    /// local classes and member types (declared or inherited) of the type and its enclosing types,
    /// then a single-type import, the same package, `.*` imports, a qualified name as written.
    /// `own_supers` is false when resolving the type's own `extends` clause. `at` is the byte
    /// position of the reference (default: the type's start), which bounds local classes.
    fn candidates(
        &self,
        file: usize,
        from_type: Option<usize>,
        name: &str,
        own_supers: bool,
        steps: &Cell<u32>,
        at: Option<u32>,
    ) -> Result<Vec<(String, Confidence)>, String> {
        use Confidence::{Exact, Possible};
        let Some(d) = self.files.get(file).map(|f| &f.decls) else {
            return Err(format!("no file {file}"));
        };
        let (head, rest) = name
            .split_once('.')
            .map_or((name, None), |(h, r)| (h, Some(r)));
        let nest = |b: String| match rest {
            Some(r) => format!("{b}${}", r.replace('.', "$")),
            None => b,
        };
        let from = from_type.and_then(|t| d.types.get(t).map(|ty| (t, ty)));
        // Once a supertype in scope is unknown, anything found further out is only possible.
        let mut unsure = false;
        let mut scoped: Vec<String> = vec![];
        if let Some((t0, ty)) = from {
            // Local classes whose block contains the reference and that are declared before it.
            let at = at.unwrap_or(ty.start);
            let local_name = |b: &str| {
                let last = b.rsplit('$').next().unwrap_or("");
                last.trim_start_matches(|c: char| c.is_ascii_digit()) == head
            };
            scoped.extend(
                d.types
                    .iter()
                    .filter(|l| {
                        l.kind == TypeKind::Local
                            && local_name(&l.binary)
                            && l.start <= at
                            && l.scope.is_some_and(|(s, e)| s <= at && at < e)
                    })
                    .map(|l| l.binary.clone()),
            );
            let mut outer = ty.binary.as_str();
            loop {
                let ti = d.types.iter().position(|x| x.binary == outer);
                let b = format!("{outer}${head}");
                let here = self
                    .by_binary
                    .get(&b)
                    .is_some_and(|v| v.iter().any(|&(f, _)| f == file));
                // The own `extends` clause is outside the type's body: its member types are not in scope.
                if ti.is_some() && here && (own_supers || ti != Some(t0)) {
                    scoped.push(b);
                    break;
                }
                if let Some(ti) = ti
                    && (own_supers || ti != t0)
                {
                    let (ss, gap) = self.supers(file, ti, steps);
                    let found: Vec<String> = ss
                        .iter()
                        .map(|s| format!("{s}${head}"))
                        .filter(|b| self.inherited(b, &d.package))
                        .collect();
                    if !found.is_empty() {
                        scoped.extend(found);
                        break;
                    }
                    unsure |= gap;
                }
                let Some(i) = outer.rfind('$') else { break };
                outer = &outer[..i];
            }
        }
        let conf = |n: usize| if n == 1 && !unsure { Exact } else { Possible };
        let spread = |v: Vec<String>| {
            let c = conf(v.len());
            v.into_iter().map(|b| (nest(b), c)).collect()
        };
        if !scoped.is_empty() {
            return Ok(spread(scoped));
        }
        if let Some(imp) = d
            .imports
            .iter()
            .find(|i| i.rsplit('.').next() == Some(head))
        {
            let b = self
                .dotted(imp)
                .ok_or_else(|| format!("no source for {imp}"))?;
            return Ok(spread(vec![b]));
        }
        let same = if d.package.is_empty() {
            head.to_string()
        } else {
            format!("{}.{head}", d.package)
        };
        if self.by_binary.contains_key(&same) {
            return Ok(spread(vec![same]));
        }
        let mut wild: Vec<String> = d
            .wildcards
            .iter()
            .filter_map(|w| self.dotted(&format!("{w}.{head}")))
            .collect();
        wild.sort();
        wild.dedup();
        if !wild.is_empty() {
            return Ok(spread(wild));
        }
        if rest.is_some()
            && let Some(b) = self.dotted(name)
        {
            return Ok(vec![(b, conf(1))]);
        }
        Err(format!("no source for {name}"))
    }

    /// Declarations a type name resolves to; several mean `Possible` each.
    fn resolve(
        &self,
        file: usize,
        from_type: Option<usize>,
        name: &str,
        own_supers: bool,
        steps: &Cell<u32>,
        at: Option<u32>,
    ) -> Result<Vec<Hit>, String> {
        let mut hits = vec![];
        let mut first_err = None;
        for (b, c) in self.candidates(file, from_type, name, own_supers, steps, at)? {
            match self.pick(&b) {
                Ok((f, t, pc)) => hits.push((f, t, c.min(pc))),
                Err(e) => {
                    first_err.get_or_insert(e);
                }
            }
        }
        match first_err {
            Some(e) if hits.is_empty() => Err(e),
            _ => Ok(hits),
        }
    }

    /// A type name written in the body of `files[file].types[from_type]` (`None`: file level), at
    /// byte `at` (`None`: the type's start). Out-of-range indices give no hits.
    pub(crate) fn resolve_type(
        &self,
        file: usize,
        from_type: Option<usize>,
        name: &str,
        at: Option<u32>,
    ) -> Vec<Hit> {
        self.resolve(file, from_type, name, true, &Cell::new(MAX_STEPS), at)
            .unwrap_or_default()
    }

    fn anchor(&self, (f, t, confidence): Hit, line: u32) -> CodeAnchor {
        CodeAnchor {
            path: self.files[f].rel_path.clone(),
            line,
            confidence,
            source: "repo",
            class_name: self.files[f].decls.types[t].binary.clone(),
        }
    }

    /// `start` and its superclasses through the index (the visited set stops cyclic `extends`),
    /// and why the walk stopped early, if it did.
    pub(crate) fn chain(&self, start: Hit) -> (Vec<Hit>, Option<String>) {
        let mut chain = vec![start];
        let mut seen = HashSet::from([(start.0, start.1)]);
        while let Some(&cur) = chain.last() {
            let Some(ext) = &self.files[cur.0].decls.types[cur.1].extends else {
                break;
            };
            // Each link is a fresh resolve; real hierarchies are far shallower than this.
            if chain.len() > MAX_STEPS as usize {
                return (
                    chain,
                    Some(format!("superclass chain longer than {MAX_STEPS} at {ext}")),
                );
            }
            let steps = Cell::new(MAX_STEPS);
            match self.resolve(cur.0, Some(cur.1), ext, false, &steps, None) {
                Ok(h) if h.len() == 1 && h[0].2 > Confidence::Possible => {
                    if !seen.insert((h[0].0, h[0].1)) {
                        return (chain, Some(format!("cyclic extends at {ext}")));
                    }
                    chain.push((h[0].0, h[0].1, cur.2.min(h[0].2)));
                }
                Ok(_) => return (chain, Some(format!("ambiguous supertype {ext}"))),
                Err(_) if self.memberless_jdk(cur.0, ext) => break,
                Err(r) => return (chain, Some(r)),
            }
        }
        (chain, None)
    }

    /// Every field (`method` false) or method named `name` declared along `chain`, in chain order,
    /// with their lines. Overloads match by name only (no argument types), so a call picks no single
    /// overload, wherever in the chain they are.
    pub(crate) fn members(&self, chain: &[Hit], name: &str, method: bool) -> Vec<(Hit, u32)> {
        let mut out = vec![];
        for &h in chain {
            let ty = &self.files[h.0].decls.types[h.1];
            if method {
                let ms = ty.methods.iter().filter(|(n, ..)| n == name);
                out.extend(ms.map(|&(_, l, _)| (h, l)));
            } else {
                let fs = ty.fields.iter().filter(|(n, ..)| n == name);
                out.extend(fs.map(|&(_, l, _)| (h, l)));
            }
        }
        out
    }

    /// Whether field `name` of `h`'s type is inherited by a subclass in package `pkg` (JLS 8.2).
    pub(crate) fn field_inherited(&self, h: Hit, name: &str, pkg: &str) -> bool {
        let file = &self.files[h.0];
        let field = file.decls.types[h.1]
            .fields
            .iter()
            .find(|(n, ..)| n == name);
        match field.map(|f| f.2) {
            Some(Access::Inherited) => true,
            Some(Access::Package) => file.decls.package == pkg,
            _ => false,
        }
    }

    /// Where a heap class (binary name), or one of its fields/methods, is declared.
    /// A missing member is unresolved; it never falls back to the class line.
    pub fn code_anchor(&self, class: &str, member: Option<&str>) -> Result<CodeAnchor, Unresolved> {
        let un = |reason| Unresolved { reason };
        let start = self.pick(class).map_err(un)?;
        let Some(m) = member else {
            return Ok(self.anchor(start, self.files[start.0].decls.types[start.1].line));
        };
        let (chain, stop) = self.chain(start);
        match self.members(&chain, m, false)[..] {
            [] => {}
            [(h, line)] => return Ok(self.anchor(h, line)),
            // The heap object holds every one of them; which row is which is not known here.
            ref fs => {
                let reason = format!("{m} declared in {} classes of the hierarchy", fs.len());
                return Err(un(reason));
            }
        }
        match self.members(&chain, m, true)[..] {
            [] => {}
            [(h, line)] => return Ok(self.anchor(h, line)),
            ref ms => return Err(un(format!("{} overloads", ms.len()))),
        }
        let mut reason = format!("no member {m} on {class}");
        if let Some(s) = stop {
            reason += &format!(" (superclass walk stopped: {s})");
        }
        Err(un(reason))
    }
}

#[cfg(test)]
mod tests {
    use crate::{Entry, build};

    #[test]
    fn resolve_type_scopes_and_bounds() {
        let text = "package p; class O { static class X {} static class B {} }";
        let idx = build(vec![Entry {
            source_id: 0,
            priority: 0,
            rel_path: "p/O.java".into(),
            text: text.into(),
        }]);
        assert!(idx.resolve_type(9, None, "X", None).is_empty());
        assert!(idx.resolve_type(0, Some(99), "X", None).is_empty());
        assert!(idx.resolve_type(0, None, "X", None).is_empty());
        // From O$B (type 2), the enclosing O's member X is in scope.
        let hits = idx.resolve_type(0, Some(2), "X", None);
        assert_eq!(hits.len(), 1);
        assert_eq!(idx.files[0].decls.types[hits[0].1].binary, "p.O$X");
    }

    #[test]
    fn a_long_extends_chain_stops_with_a_reason() {
        // Every link is a fresh resolve; a crafted file of 500 classes each extending the next must not walk them all.
        let text: String = (0..500)
            .map(|i| format!("class C{i} extends C{} {{}}\n", i + 1))
            .collect();
        let idx = build(vec![Entry {
            source_id: 0,
            priority: 0,
            rel_path: "C.java".into(),
            text: format!("package p;\n{text}"),
        }]);
        let (chain, stop) = idx.chain((0, 0, crate::Confidence::Exact));
        assert!(
            chain.len() <= super::MAX_STEPS as usize + 1,
            "walked {}",
            chain.len()
        );
        assert!(stop.is_some());
    }
}
