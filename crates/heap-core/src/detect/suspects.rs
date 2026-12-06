//! Suspects no rule names (spec 2026-11-23-phase2b §4.1): an object that keeps a large share alive, and the
//! accumulation point inside it, from the dominator tree. Own implementation of the published idea.

use std::collections::HashMap;

use super::fixes;
use super::rules::{grouped, human, is_collection, simple_name};
use super::{Citation, Confidence, Ctx, Finding, RouteHop, Stop, WHY_SUSPECT, sampled};
use crate::retention::DominatorRow;

/// Percent of reachable bytes a candidate must keep alive.
pub(crate) const SHARE: u64 = 10;
/// Percent of its parent a child must keep for the walk to go into it.
pub(crate) const STEP: u64 = 80;
pub(crate) const MAX_OBJECT: usize = 5;
pub(crate) const MAX_CHILDREN: usize = 10_000;
const MAX_DEPTH: usize = 10_000;
const PAGE: usize = 1000;

/// JDK plumbing that holds memory on the program's behalf, not the program's own problem.
fn plumbing(class: &str) -> bool {
    matches!(
        class,
        "java.lang.ref.Finalizer" | "java.lang.ref.ReferenceQueue"
    )
}

/// Collection internals the "what piles up" scan looks through.
fn internal(class: &str) -> bool {
    class == "java.lang.Object[]"
        || ["$Node", "$Entry", "$TreeNode"]
            .iter()
            .any(|k| class.contains(k))
}

fn largest_child(ctx: &Ctx, id: u64) -> Result<Option<DominatorRow>, Stop> {
    Ok(ctx
        .d
        .dominator_children(Some(id), 0, 1)?
        .rows
        .into_iter()
        .next())
}

/// Element class -> (count, retained).
type ByClass = HashMap<String, (u64, u64)>;

/// Element objects under `acc`, looking through collection internals: class -> (count, retained), and
/// whether the scan stopped at `MAX_CHILDREN`.
fn piled(ctx: &Ctx, acc: u64) -> Result<(ByClass, bool), Stop> {
    let mut by_class: HashMap<String, (u64, u64)> = HashMap::new();
    let (mut queue, mut visited) = (vec![acc], 0usize);
    while let Some(p) = queue.pop() {
        let mut offset = 0;
        loop {
            ctx.check()?;
            let page = ctx.d.dominator_children(Some(p), offset, PAGE)?;
            for r in &page.rows {
                visited += 1;
                if visited > MAX_CHILDREN {
                    return Ok((by_class, true));
                }
                // A class reached only through its instances is not what piles up.
                if r.kind == crate::inspect::ObjectKind::Class {
                    continue;
                }
                if internal(&r.class_name) {
                    queue.push(r.id);
                } else {
                    let e = by_class.entry(r.class_name.clone()).or_default();
                    e.0 += 1;
                    e.1 += r.retained_bytes;
                }
            }
            offset += page.rows.len();
            if page.rows.is_empty() || offset >= page.total {
                break;
            }
        }
    }
    Ok((by_class, false))
}

/// The shortest strong GC-root path to `id` as route hops, and whether the search was cut short.
pub(crate) fn route(ctx: &Ctx, id: u64) -> Result<Option<(Vec<RouteHop>, bool)>, Stop> {
    let p = ctx.d.retention_paths(id, 1)?;
    let truncated = p.truncated;
    Ok(p.paths.into_iter().next().map(|hops| {
        (
            hops.into_iter()
                .map(|h| RouteHop {
                    class_name: h.class_name,
                    field: h.field,
                    root_kind: h.root_kind,
                })
                .collect(),
            truncated,
        )
    }))
}

/// The object or one of its classes' supers is `java.lang.Thread`.
fn is_thread(d: &crate::HeapDump, id: u64) -> bool {
    let Some(e) = d.index.find(id) else {
        return false;
    };
    let mut cur = d.index.classes.get(e.class as usize);
    for _ in 0..256 {
        let Some(c) = cur else { return false };
        if &*c.name == "java.lang.Thread" {
            return true;
        }
        cur = d.index.class(c.super_id);
    }
    false
}

/// "Export.run" for the topmost frame of `thread` that holds `local`, when `thread` holds it as a local.
/// The frame of `thread` that holds `local`: its "Class.method" label and a citation for it.
fn local_frame(ctx: &Ctx, thread: u64, local: u64) -> Result<Option<(String, Citation)>, Stop> {
    if ctx.d.holder_field(thread, local)?.as_deref() != Some("<local>") {
        return Ok(None);
    }
    let Some(t) = ctx.d.threads().iter().find(|t| t.object_id == thread) else {
        return Ok(None);
    };
    Ok(t.frames
        .iter()
        .enumerate()
        .find(|(_, f)| f.locals.contains(&local))
        .map(|(i, f)| {
            let cite = Citation::Frame {
                thread_serial: t.serial,
                frame_index: i,
                class_name: f.class_name.clone(),
                method: f.method.clone(),
                line: f.line,
            };
            (format!("{}.{}", simple_name(&f.class_name), f.method), cite)
        }))
}

fn row_cite(r: &DominatorRow) -> Citation {
    Citation::Object {
        id: r.id,
        class_name: r.class_name.clone(),
        retained_bytes: Some(r.retained_bytes),
    }
}

/// (holder class, field, is_static) of the field in `parent` that points straight at `acc`.
fn holder(
    ctx: &Ctx,
    parent: &DominatorRow,
    acc: u64,
) -> Result<Option<(String, String, bool)>, Stop> {
    Ok(ctx
        .d
        .holder_field(parent.id, acc)?
        // Slot names like "<class>" or "[3]" are not fields.
        .filter(|f| !f.starts_with('<') && !f.starts_with('['))
        .map(|f| match f.strip_prefix("static ") {
            Some(s) => (parent.class_name.clone(), s.to_owned(), true),
            None => (parent.class_name.clone(), f, false),
        }))
}

pub(super) fn suspects(ctx: &Ctx) -> Result<Vec<Finding>, Stop> {
    let d = ctx.d;
    let min = (ctx.reachable()? / 100 * SHARE).max(1);
    let mut out = Vec::new();
    let mut used: HashMap<String, u32> = HashMap::new();
    let roots = d.dominator_children(None, 0, MAX_OBJECT)?.rows;
    for cand in roots.into_iter().filter(|r| r.retained_bytes >= min) {
        ctx.check()?;
        let mut chain = vec![cand.clone()];
        while chain.len() < MAX_DEPTH {
            let cur = chain.last().unwrap();
            // Only JDK collections: a user `FooCache` wrapping a map is walked through, so the field is named.
            if cur.class_name.starts_with("java.util.") && is_collection(&cur.class_name) {
                break;
            }
            match largest_child(ctx, cur.id)? {
                Some(k)
                    if k.retained_bytes.saturating_mul(100)
                        >= cur.retained_bytes.saturating_mul(STEP) =>
                {
                    chain.push(k)
                }
                _ => break,
            }
        }
        if chain.iter().any(|r| plumbing(&r.class_name))
            || chain
                .last()
                .is_some_and(|r| r.class_name.ends_with("ClassLoader"))
        {
            continue;
        }
        let acc = chain.last().unwrap().clone();
        let parent = (chain.len() > 1).then(|| chain[chain.len() - 2].clone());
        let held = match &parent {
            Some(p) => holder(ctx, p, acc.id)?,
            None => None,
        };
        if held
            .as_ref()
            .is_some_and(|(c, f, _)| f == "classes" && c.ends_with("ClassLoader"))
        {
            continue;
        }
        let (by_class, mut was_sampled) = piled(ctx, acc.id)?;
        let elements: u64 = by_class.values().map(|v| v.0).sum();
        let top = by_class
            .into_iter()
            .max_by(|a, b| a.1.1.cmp(&b.1.1).then(b.0.cmp(&a.0)));

        let base = match (&held, &parent) {
            (Some((c, f, _)), _) => format!("suspect:{}:{c}.{f}", acc.class_name),
            (None, Some(p)) => format!("suspect:{}:{}", acc.class_name, p.class_name),
            (None, None) => format!("suspect:{}", acc.class_name),
        };
        let n = used.entry(base.clone()).or_default();
        *n += 1;
        let id = if *n == 1 { base } else { format!("{base}#{n}") };

        let size = human(cand.retained_bytes);
        let subject = held
            .as_ref()
            .map_or(acc.class_name.as_str(), |h| h.0.as_str());
        let local = match &parent {
            Some(p) if held.is_none() => local_frame(ctx, p.id, acc.id)?,
            // Memory split across locals stops the walk at the thread: cite the frame of its biggest local.
            None if is_thread(d, acc.id) => match largest_child(ctx, acc.id)? {
                Some(k) => local_frame(ctx, acc.id, k.id)?,
                None => None,
            },
            _ => None,
        };
        let mut plain = if is_thread(d, cand.id) {
            format!("One thread keeps {size} alive")
        } else {
            format!("{} keeps {size} alive", simple_name(subject))
        };
        if let Some((at, _)) = &local {
            plain += &format!("; it piles up in a local variable of {at}");
        }
        let mut expert = format!(
            "{} retains {size}; accumulation point {}",
            cand.class_name, acc.class_name
        );
        if let Some((c, f, _)) = &held {
            plain += &format!("; it piles up in {f}");
            expert += &format!(" via {c}.{f}");
        }
        if let Some((cls, (count, bytes))) = &top {
            let what = format!("{} {} objects", grouped(*count), simple_name(cls));
            plain += &if held.is_some() || local.is_some() {
                format!(" ({what})")
            } else {
                format!("; most of it is {what}")
            };
            expert += &format!(
                ": {} children, top {cls} x{} ({})",
                grouped(elements),
                grouped(*count),
                human(*bytes)
            );
        }

        let mut evidence = vec![row_cite(&cand)];
        if acc.id != cand.id {
            evidence.push(row_cite(&acc));
        }
        if let Some((_, frame)) = &local {
            evidence.push(frame.clone());
        }
        if let Some((c, f, s)) = &held {
            evidence.push(Citation::Field {
                class_name: c.clone(),
                field: f.clone(),
                is_static: *s,
            });
        }
        if let Some((cls, (count, bytes))) = &top {
            evidence.push(Citation::Class {
                class_name: cls.clone(),
                instances: *count,
                retained_bytes: Some(*bytes),
            });
        }
        evidence.push(Citation::Count {
            label: "children".into(),
            value: elements,
        });
        if let Some((hops, truncated)) = route(ctx, cand.id)? {
            was_sampled |= truncated;
            evidence.push(Citation::Route {
                hops,
                matched: 1,
                sampled: 1,
            });
        }
        // The walk's middle steps go last: the merge reads every Object citation as the chain.
        evidence.extend(
            chain[1..chain.len().saturating_sub(1).max(1)]
                .iter()
                .map(row_cite),
        );

        let mut f = Finding {
            id,
            detector: "suspect",
            severity: ctx.severity(cand.retained_bytes),
            title_plain: plain,
            title_expert: expert,
            evidence,
            retained_bytes: cand.retained_bytes,
            fix: fixes::ACCUMULATION,
            confidence: Confidence::Medium,
            confidence_why: WHY_SUSPECT.into(),
        };
        if was_sampled {
            sampled(&mut f);
        }
        out.push(f);
    }
    let groups = class_groups(ctx, &out, min)?;
    out.extend(groups);
    Ok(out)
}

pub(crate) const MAX_CLASS: usize = 3;
pub(crate) const MAX_SAMPLE: usize = 50;
const PATH_DEADLINE: std::time::Duration = std::time::Duration::from_secs(10);
/// Their holders are what matter; they show up as "what piles up" or in routes instead.
const NOT_GROUPS: &[&str] = &[
    "java.lang.String",
    "java.lang.Object",
    "java.lang.Class",
    "java.lang.Integer",
    "java.lang.Long",
    "java.lang.Short",
    "java.lang.Byte",
    "java.lang.Character",
    "java.lang.Boolean",
    "java.lang.Float",
    "java.lang.Double",
];

/// Array slots differ per instance ("[17]"); a route is the same route whichever slot it uses.
fn route_key(hops: &[RouteHop]) -> Vec<RouteHop> {
    hops.iter()
        .map(|h| RouteHop {
            field: h.field.as_ref().map(|f| {
                if f.starts_with('[') {
                    "[]".into()
                } else {
                    f.clone()
                }
            }),
            ..h.clone()
        })
        .collect()
}

/// "Registry.byUser": the last real field on the route, with the class that holds it.
fn route_name(hops: &[RouteHop]) -> Option<String> {
    (1..hops.len()).rev().find_map(|i| {
        let f = hops[i].field.as_deref()?;
        let f = f.strip_prefix("static ").unwrap_or(f);
        (!f.starts_with('[') && !f.starts_with('<'))
            .then(|| format!("{}.{f}", simple_name(&hops[i - 1].class_name)))
    })
}

/// §4.2: many instances of one class that keep a large share alive with no single owner.
fn class_groups(ctx: &Ctx, objects: &[Finding], min: u64) -> Result<Vec<Finding>, Stop> {
    let d = ctx.d;
    let ix = &d.index;
    // A class already named as what piles up under an object suspect is the same culprit.
    let piled: Vec<&str> = objects
        .iter()
        .flat_map(|f| &f.evidence)
        .filter_map(|c| match c {
            Citation::Class { class_name, .. } => Some(class_name.as_str()),
            _ => None,
        })
        .collect();
    let accs: std::collections::HashSet<u64> = objects.iter().filter_map(accumulation).collect();
    let deadline = std::time::Instant::now() + PATH_DEADLINE;
    let mut out = Vec::new();
    for row in d.class_retained()? {
        if out.len() >= MAX_CLASS || row.retained_bytes < min {
            break;
        }
        let name = row.class_name.as_str();
        if NOT_GROUPS.contains(&name)
            || name.ends_with("[]")
            || internal(name)
            || piled.contains(&name)
        {
            continue;
        }
        let Some(ci) = ix.classes.iter().position(|c| &*c.name == name) else {
            continue;
        };
        let mut ids = Vec::new();
        for (i, e) in ix.objects.iter().enumerate() {
            if i % (1 << 14) == 0 {
                ctx.check()?;
            }
            if e.class as usize == ci && ix.kind(e) == crate::ObjKind::Instance {
                ids.push(e.id);
            }
        }
        let mut sized: Vec<(u64, u64)> = d
            .retained_sizes(&ids)?
            .into_iter()
            .filter_map(|r| r.retained_bytes.map(|b| (b, r.id)))
            .collect();
        sized.sort_unstable_by(|a, b| b.cmp(a));
        // One instance this big is an object suspect's business, not a group's.
        if sized.first().is_none_or(|s| s.0 >= min) {
            continue;
        }
        if dominated_by(ctx, sized[0].1, &accs)? {
            continue;
        }
        let (mut groups, mut seen, mut cut) = (HashMap::<Vec<RouteHop>, u64>::new(), 0u64, false);
        // Spread across the class, so the routes speak for all of it, not only its biggest few.
        let step = (sized.len() / MAX_SAMPLE).max(1);
        for &(_, id) in sized.iter().step_by(step).take(MAX_SAMPLE) {
            ctx.check()?;
            if std::time::Instant::now() >= deadline {
                cut = true;
                break;
            }
            if let Some((hops, truncated)) = route(ctx, id)? {
                cut |= truncated;
                seen += 1;
                *groups
                    .entry(route_key(&hops[..hops.len() - 1]))
                    .or_default() += 1;
            }
        }
        let mut groups: Vec<(Vec<RouteHop>, u64)> = groups.into_iter().collect();
        groups.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.len().cmp(&b.0.len())));
        groups.truncate(3);

        let what = format!("{} {} objects", grouped(row.objects), simple_name(name));
        let size = human(row.retained_bytes);
        let mut plain = format!("{what} keep {size} alive");
        let mut expert = format!(
            "{} instances of {name} retain {size} with no single owner",
            grouped(row.objects)
        );
        if let Some((hops, n)) = groups.first()
            && let Some(via) = route_name(hops)
        {
            let most = if n * 2 > seen {
                "most are"
            } else {
                "the largest share is"
            };
            plain += &format!("; {most} held through {via}");
            expert += &format!("; {n} of {seen} sampled paths go through {via}");
        }
        let mut evidence = vec![
            Citation::Class {
                class_name: name.to_owned(),
                instances: row.objects,
                retained_bytes: Some(row.retained_bytes),
            },
            Citation::Count {
                label: "instances".into(),
                value: row.objects,
            },
        ];
        evidence.extend(groups.into_iter().map(|(hops, matched)| Citation::Route {
            hops,
            matched,
            sampled: seen,
        }));
        if let Some(&(b, id)) = sized.first() {
            evidence.push(Citation::Object {
                id,
                class_name: name.to_owned(),
                retained_bytes: Some(b),
            });
        }
        let mut f = Finding {
            id: format!("suspect-class:{name}"),
            detector: "suspect",
            severity: ctx.severity(row.retained_bytes),
            title_plain: plain,
            title_expert: expert,
            evidence,
            retained_bytes: row.retained_bytes,
            fix: fixes::ACCUMULATION,
            confidence: Confidence::Medium,
            confidence_why: WHY_SUSPECT.into(),
        };
        if cut {
            sampled(&mut f);
        }
        out.push(f);
    }
    Ok(out)
}

/// Hops the dominator-ancestor test climbs before giving up.
pub(crate) const MAX_HOPS: usize = 64;

/// The accumulation point of an object suspect: its second Object citation. A candidate that is its own
/// accumulation point counts only when it is a JDK collection; otherwise its memory is spread out and it
/// would claim everything below it (a class loader holding the whole app).
pub(crate) fn accumulation(f: &Finding) -> Option<u64> {
    let mut objs = f.evidence.iter().filter_map(|c| match c {
        Citation::Object { id, class_name, .. } => Some((*id, class_name.as_str())),
        _ => None,
    });
    let (first, class) = objs.next()?;
    match objs.next() {
        Some((acc, _)) => Some(acc),
        None => (class.starts_with("java.util.") && is_collection(class)).then_some(first),
    }
}

/// Whether one of `targets` dominates `id` within `MAX_HOPS` steps up the dominator tree.
pub(crate) fn dominated_by(
    ctx: &Ctx,
    id: u64,
    targets: &std::collections::HashSet<u64>,
) -> Result<bool, Stop> {
    let mut cur = id;
    for _ in 0..MAX_HOPS {
        match ctx.idom(cur)? {
            Some(p) if targets.contains(&p) => return Ok(true),
            Some(p) => cur = p,
            None => return Ok(false),
        }
    }
    Ok(false)
}
