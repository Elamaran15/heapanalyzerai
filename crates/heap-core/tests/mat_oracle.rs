//! Gate: the engine's sizes and dominators against Eclipse MAT's, saved per dump in
//! `testing/oracles/mat/<name>.json` by `testing/harness/mat_oracle.py capture`.
//!
//! ```text
//! HEAPAI_DUMPS_DIR=testing/dumps cargo test -p heap-core --test mat_oracle -- --include-ignored --nocapture
//! ```
//!
//! Dumps are never committed: a reference whose dump is not on disk is skipped, so CI stays green.
//! Tolerances come from docs/06-TEST-STRATEGY.md §7.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use heap_core::HeapDump;
use serde_json::{Value, json};

const TOTAL_TOL: f64 = 0.001;
const OVERALL_TOL: f64 = 0.01;
const RETAINED_TOL: f64 = 0.05;
const TOP_DOMINATORS: usize = 20;
const SMALL_DUMP: u64 = 60 * 1024 * 1024;
const APP_PREFIX: &str = "com.example.";
const CLASS: &str = "java.lang.Class";

/// What the engine says about one dump, in the shape the comparison needs.
struct Ours {
    reachable_bytes: u64,
    /// class -> (objects, shallow bytes)
    histogram: HashMap<String, (u64, u64)>,
    /// object id -> retained bytes, for the virtual root's dominator children
    dominators: HashMap<u64, u64>,
}

#[derive(Debug, PartialEq)]
struct Diff {
    check: &'static str,
    key: String,
    detail: String,
    /// Our measured figure, for checks whose known difference records it.
    ours: Option<u64>,
}

struct Known {
    check: String,
    key: String,
    reason: String,
    /// Recorded figure: the difference is accepted only while ours still equals it.
    ours: Option<u64>,
}

#[derive(Default)]
struct Outcome {
    failures: Vec<Diff>,
    /// Known differences seen again: reported, not failed.
    accepted: Vec<String>,
    summary: Vec<String>,
}

fn off(a: f64, b: f64) -> f64 {
    if b == 0.0 {
        if a == 0.0 { 0.0 } else { 1.0 }
    } else {
        (a - b).abs() / b
    }
}

fn hex(id: &str) -> u64 {
    u64::from_str_radix(id.trim_start_matches("0x"), 16).expect("reference id is hex")
}

/// `without_class`: leave the `java.lang.Class` row out of the totals. Both tools estimate mirror sizes (HPROF has
/// no record of a mirror's size), so their Class rows are not comparable; see testing/oracles/DIFFERENCES.md.
fn compare(golden: &Value, ours: &Ours, known: &[Known], without_class: bool) -> Outcome {
    let mut raw = Vec::new();
    let mut out = Outcome::default();
    let mat_hist: Vec<(String, u64, u64)> = golden["histogram"]
        .as_array()
        .expect("histogram")
        .iter()
        .map(|r| {
            (
                r["class"].as_str().unwrap().to_string(),
                r["objects"].as_u64().unwrap(),
                r["shallow"].as_u64().unwrap(),
            )
        })
        .collect();
    let mat_class = mat_hist.iter().find(|r| r.0 == CLASS).map_or(0, |r| r.2);
    let our_class = ours.histogram.get(CLASS).map_or(0, |r| r.1);

    // Reachable total, reported on both bases.
    let mat_total = golden["reachable_bytes"].as_u64().expect("reachable_bytes");
    let with = off(ours.reachable_bytes as f64, mat_total as f64);
    let without = off(
        ours.reachable_bytes.saturating_sub(our_class) as f64,
        mat_total.saturating_sub(mat_class) as f64,
    );
    out.summary.push(format!(
        "total: ours {} vs MAT {} ({:.3}% with Class, {:.3}% without)",
        ours.reachable_bytes,
        mat_total,
        with * 100.0,
        without * 100.0
    ));
    let used = if without_class { without } else { with };
    // The Class row is left out of the totals but still gated: its known difference records our figure.
    if without_class && off(our_class as f64, mat_class as f64) > OVERALL_TOL {
        raw.push(Diff {
            check: "class_row",
            key: CLASS.into(),
            detail: format!("ours {our_class} B, MAT {mat_class} B"),
            ours: Some(our_class),
        });
    }
    if used > TOTAL_TOL {
        raw.push(Diff {
            ours: None,
            check: "total",
            key: "reachable".into(),
            detail: format!(
                "{:.3}% apart (limit {:.1}%)",
                used * 100.0,
                TOTAL_TOL * 100.0
            ),
        });
    }

    // Histogram: app classes exact, everything together within 1 %.
    let (mut mat_n, mut mat_b, mut our_n, mut our_b) = (0u64, 0u64, 0u64, 0u64);
    for (class, n, b) in &mat_hist {
        if without_class && class == CLASS {
            continue;
        }
        mat_n += n;
        mat_b += b;
        let (on, ob) = ours.histogram.get(class).copied().unwrap_or((0, 0));
        if class.starts_with(APP_PREFIX) {
            let detail = format!("ours {on} objects / {ob} B, MAT {n} / {b} B");
            if on != *n {
                raw.push(Diff {
                    ours: None,
                    check: "class_count",
                    key: class.clone(),
                    detail: detail.clone(),
                });
            }
            if ob != *b {
                raw.push(Diff {
                    ours: None,
                    check: "class_bytes",
                    key: class.clone(),
                    detail,
                });
            }
        }
    }
    for (class, (n, b)) in &ours.histogram {
        if !(without_class && class == CLASS) {
            our_n += n;
            our_b += b;
            if class.starts_with(APP_PREFIX) && !mat_hist.iter().any(|r| &r.0 == class) {
                raw.push(Diff {
                    ours: None,
                    check: "class_count",
                    key: class.clone(),
                    detail: format!("ours {n} objects / {b} B, MAT has no row"),
                });
            }
        }
    }
    let (dn, db) = (
        off(our_n as f64, mat_n as f64),
        off(our_b as f64, mat_b as f64),
    );
    out.summary.push(format!(
        "histogram: {our_n} vs {mat_n} objects ({:.3}%), {our_b} vs {mat_b} B ({:.3}%)",
        dn * 100.0,
        db * 100.0
    ));
    for (check, apart) in [("overall_objects", dn), ("overall_bytes", db)] {
        if apart > OVERALL_TOL {
            raw.push(Diff {
                ours: None,
                check,
                key: "overall".into(),
                detail: format!("{:.3}% apart (limit 1%)", apart * 100.0),
            });
        }
    }

    // Dominators: MAT's largest root children exist in ours with retained within 5 %.
    for d in golden["dominators"]
        .as_array()
        .expect("dominators")
        .iter()
        .take(TOP_DOMINATORS)
    {
        let id = d["id"].as_str().unwrap();
        let theirs = d["retained"].as_u64().unwrap();
        let class = d["class"].as_str().unwrap();
        match ours.dominators.get(&hex(id)) {
            None => raw.push(Diff {
                ours: None,
                check: "dominator_missing",
                key: id.into(),
                detail: format!("{class} retains {theirs} B in MAT, not a root child in ours"),
            }),
            Some(&mine) if off(mine as f64, theirs as f64) > RETAINED_TOL => raw.push(Diff {
                ours: None,
                check: "dominator_retained",
                key: id.into(),
                detail: format!(
                    "{class}: ours {mine} B, MAT {theirs} B ({:.1}%)",
                    off(mine as f64, theirs as f64) * 100.0
                ),
            }),
            Some(_) => {}
        }
    }

    // Known differences: reported when seen, a failure when they no longer occur. Key "*" covers every
    // difference of that check in this dump; an exact key wins over it.
    let mut used = vec![false; known.len()];
    for d in raw {
        let hit = known
            .iter()
            .position(|k| k.check == d.check && k.key == d.key)
            .or_else(|| {
                known
                    .iter()
                    .position(|k| k.check == d.check && k.key == "*")
            });
        match hit {
            Some(i) if known[i].ours.is_some() && known[i].ours != d.ours => {
                used[i] = true;
                out.failures.push(Diff {
                    detail: format!("{}; recorded {}", d.detail, known[i].ours.unwrap()),
                    ..d
                });
            }
            Some(i) => {
                used[i] = true;
                out.accepted.push(format!(
                    "{} {}: {} — {}",
                    d.check, d.key, d.detail, known[i].reason
                ));
            }
            None => out.failures.push(d),
        }
    }
    for (k, _) in known.iter().zip(&used).filter(|(_, u)| !**u) {
        out.failures.push(Diff {
            ours: None,
            check: "known",
            key: format!("{} {}", k.check, k.key),
            detail: "no longer differs: remove it from known-differences.json".into(),
        });
    }
    out
}

// ---- running it on the local dumps ----

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn dumps_dir() -> PathBuf {
    std::env::var_os("HEAPAI_DUMPS_DIR").map_or_else(|| repo().join("testing/dumps"), PathBuf::from)
}

fn known_for(dump: &str) -> Vec<Known> {
    let p = repo().join("testing/oracles/mat/known-differences.json");
    let v: Value =
        serde_json::from_str(&std::fs::read_to_string(p).expect("known-differences.json")).unwrap();
    v.as_array()
        .unwrap()
        .iter()
        .filter(|k| k["dump"] == dump)
        .map(|k| Known {
            check: k["check"].as_str().unwrap().into(),
            key: k["key"].as_str().unwrap().into(),
            reason: k["reason"].as_str().unwrap().into(),
            ours: k["ours"].as_u64(),
        })
        .collect()
}

fn ours(d: &HeapDump) -> Ours {
    let s = d.retention_summary().expect("retention");
    let histogram = d
        .reachable_histogram()
        .unwrap()
        .into_iter()
        .map(|r| (r.class_name, (r.objects, r.shallow_bytes)))
        .collect();
    let dominators = d
        .dominator_children(None, 0, 1000)
        .unwrap()
        .rows
        .into_iter()
        .map(|r| (r.id, r.retained_bytes))
        .collect();
    Ours {
        reachable_bytes: s.reachable_bytes,
        histogram,
        dominators,
    }
}

fn gate(large: bool) {
    let dir = dumps_dir();
    let mut refs: Vec<PathBuf> = std::fs::read_dir(repo().join("testing/oracles/mat"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| {
            p.extension().is_some_and(|e| e == "json") && !p.ends_with("known-differences.json")
        })
        .collect();
    refs.sort();
    let (mut ran, mut failed) = (0, Vec::new());
    for r in refs {
        let golden: Value = serde_json::from_str(&std::fs::read_to_string(&r).unwrap()).unwrap();
        let name = golden["dump"]["name"].as_str().unwrap().to_string();
        let dump = dir.join(format!("{name}.hprof"));
        let Ok(meta) = std::fs::metadata(&dump) else {
            continue;
        };
        if (meta.len() >= SMALL_DUMP) != large {
            continue;
        }
        ran += 1;
        if meta.len() != golden["dump"]["bytes"].as_u64().unwrap() {
            failed.push(format!(
                "{name}: dump changed, regenerate with mat_oracle.py capture"
            ));
            continue;
        }
        let d = HeapDump::open(&dump).expect("dump opens");
        let o = compare(&golden, &ours(&d), &known_for(&name), true);
        println!("{name}:");
        for s in o.summary.iter().chain(o.accepted.iter().map(|a| a as _)) {
            println!("  {s}");
        }
        for f in &o.failures {
            println!("  FAIL {} {}: {}", f.check, f.key, f.detail);
            failed.push(format!("{name}: {} {}", f.check, f.key));
        }
    }
    if ran == 0 {
        println!("skipped: no dumps in {}", dir.display());
    }
    assert!(
        failed.is_empty(),
        "{} MAT differences:\n{}",
        failed.len(),
        failed.join("\n")
    );
}

#[test]
fn mat_gate_xs() {
    gate(false);
}

#[test]
#[ignore = "large dumps"]
fn mat_gate_large() {
    gate(true);
}

// ---- the rules, on hand-built values ----

fn golden(hist: Value, doms: Value) -> Value {
    json!({"reachable_bytes": 1000, "histogram": hist, "dominators": doms})
}

fn mine(hist: &[(&str, u64, u64)], doms: &[(u64, u64)]) -> Ours {
    Ours {
        reachable_bytes: 1000,
        histogram: hist
            .iter()
            .map(|(c, n, b)| (c.to_string(), (*n, *b)))
            .collect(),
        dominators: doms.iter().copied().collect(),
    }
}

#[test]
fn app_class_count_must_be_exact() {
    // A big JDK row keeps the overall totals within 1 %, so only the exact app-class rule fires.
    let g = golden(
        json!([{"class": "com.example.A", "objects": 10, "shallow": 1000},
               {"class": "byte[]", "objects": 100000, "shallow": 1000000}]),
        json!([]),
    );
    let o = compare(
        &g,
        &mine(
            &[("com.example.A", 11, 1000), ("byte[]", 100000, 1000000)],
            &[],
        ),
        &[],
        false,
    );
    assert_eq!(o.failures.len(), 1, "{:?}", o.failures);
    assert_eq!(o.failures[0].key, "com.example.A");
}

#[test]
fn jdk_class_within_one_percent_overall_passes() {
    let g = golden(
        json!([{"class": "byte[]", "objects": 1000, "shallow": 1000}]),
        json!([]),
    );
    let o = compare(&g, &mine(&[("byte[]", 1005, 1005)], &[]), &[], false);
    assert!(o.failures.is_empty(), "{:?}", o.failures);
}

#[test]
fn dominator_retained_over_5_percent_fails() {
    let g = golden(
        json!([]),
        json!([{"id": "0x10", "class": "X", "retained": 1000}]),
    );
    assert_eq!(
        compare(&g, &mine(&[], &[(0x10, 1060)]), &[], false)
            .failures
            .len(),
        1
    );
    assert!(
        compare(&g, &mine(&[], &[(0x10, 1040)]), &[], false)
            .failures
            .is_empty()
    );
}

#[test]
fn missing_dominator_fails() {
    let g = golden(
        json!([]),
        json!([{"id": "0x10", "class": "X", "retained": 1000}]),
    );
    let o = compare(&g, &mine(&[], &[(0x20, 1000)]), &[], false);
    assert_eq!(o.failures[0].check, "dominator_missing");
}

#[test]
fn wildcard_waives_one_size_check_but_not_missing_dominators() {
    let g = golden(
        json!([]),
        json!([{"id": "0x10", "class": "X", "retained": 1000},
               {"id": "0x20", "class": "Y", "retained": 1000}]),
    );
    let k = [Known {
        check: "dominator_retained".into(),
        key: "*".into(),
        reason: "why".into(),
        ours: None,
    }];
    let o = compare(&g, &mine(&[], &[(0x10, 2000)]), &k, false);
    assert_eq!(o.accepted.len(), 1);
    assert_eq!(o.failures.len(), 1, "{:?}", o.failures);
    assert_eq!(o.failures[0].check, "dominator_missing");
}

#[test]
fn known_difference_is_reported_not_failed() {
    let g = golden(
        json!([]),
        json!([{"id": "0x10", "class": "X", "retained": 1000}]),
    );
    let k = [Known {
        check: "dominator_retained".into(),
        key: "0x10".into(),
        reason: "why".into(),
        ours: None,
    }];
    let o = compare(&g, &mine(&[], &[(0x10, 2000)]), &k, false);
    assert!(o.failures.is_empty(), "{:?}", o.failures);
    assert_eq!(o.accepted.len(), 1);
}

#[test]
fn fixed_known_difference_fails() {
    let g = golden(
        json!([]),
        json!([{"id": "0x10", "class": "X", "retained": 1000}]),
    );
    let k = [Known {
        check: "dominator_retained".into(),
        key: "0x10".into(),
        reason: "why".into(),
        ours: None,
    }];
    let o = compare(&g, &mine(&[], &[(0x10, 1000)]), &k, false);
    assert_eq!(o.failures.len(), 1);
    assert!(o.failures[0].detail.contains("remove it"));
}

#[test]
fn total_compared_with_and_without_class_row() {
    // MAT counts 100 more Class bytes: off by 10 % with the Class row, equal without it.
    let g = golden(
        json!([{"class": "java.lang.Class", "objects": 1, "shallow": 200},
               {"class": "byte[]", "objects": 1, "shallow": 800}]),
        json!([]),
    );
    let mut o = mine(&[("java.lang.Class", 1, 100), ("byte[]", 1, 800)], &[]);
    o.reachable_bytes = 900;
    let with = compare(&g, &o, &[], false);
    assert!(with.failures.iter().any(|f| f.check == "total"));
    let without = compare(&g, &o, &[], true);
    // Only the Class row itself is flagged; the totals agree once it is left out.
    let checks: Vec<_> = without.failures.iter().map(|f| f.check).collect();
    assert_eq!(checks, ["class_row"], "{:?}", without.failures);
    assert!(with.summary[0].contains("without"));
}

// ---- benchmark: top-3 findings vs MAT's Leak Suspects ----

/// Culprits named in the top 3 texts (each culprit counted once), out of min(planted, 3).
/// Matching is on the culprit class names only, so a generic container (`Object[]`) never hits.
fn score(top3: &[String], culprits: &[Vec<String>]) -> (usize, usize) {
    let hits = culprits
        .iter()
        .filter(|names| {
            top3.iter()
                .take(3)
                .any(|t| names.iter().any(|n| t.contains(n.as_str())))
        })
        .count();
    (hits, culprits.len().min(3))
}

fn names(list: &[&[&str]]) -> Vec<Vec<String>> {
    list.iter()
        .map(|c| c.iter().map(|s| s.to_string()).collect())
        .collect()
}

#[test]
fn score_counts_each_culprit_once() {
    let c = names(&[
        &["com.example.leaks.cache.CatalogEntry"],
        &["com.example.leaks.repo.PriceRuleRepository"],
    ]);
    let top = vec![
        "CatalogEntry: com.example.leaks.cache.CatalogEntry".to_string(),
        "com.example.leaks.cache.CatalogEntry[] again".to_string(),
    ];
    assert_eq!(score(&top, &c), (1, 2));
}

#[test]
fn object_array_alone_is_no_hit() {
    let c = names(&[&["com.example.leaks.cache.CatalogEntry"]]);
    assert_eq!(
        score(&["java.lang.Object[] holds 58%".to_string()], &c),
        (0, 1)
    );
}

#[test]
fn only_the_top_three_count() {
    let c = names(&[
        &["com.example.A"],
        &["com.example.B"],
        &["com.example.C"],
        &["com.example.D"],
    ]);
    let top: Vec<String> = ["x", "x", "x", "com.example.A"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    assert_eq!(score(&top, &c), (0, 3));
}

/// Writes testing/oracles/BENCHMARK.md from the local dumps. Needs the dumps and their `.expected.json`.
#[test]
#[ignore = "needs the local dumps; writes testing/oracles/BENCHMARK.md"]
fn mat_benchmark() {
    let culprits: Value = serde_json::from_str(
        &std::fs::read_to_string(repo().join("testing/oracles/culprits.json")).unwrap(),
    )
    .unwrap();
    let dir = dumps_dir();
    let mut rows = Vec::new();
    // scenario -> (our hits, MAT hits, possible, dumps)
    let mut totals: std::collections::BTreeMap<String, (usize, usize, usize, usize)> =
        Default::default();
    let mut refs: Vec<PathBuf> = std::fs::read_dir(repo().join("testing/oracles/mat"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| {
            p.extension().is_some_and(|e| e == "json") && !p.ends_with("known-differences.json")
        })
        .collect();
    refs.sort();
    for r in refs {
        let golden: Value = serde_json::from_str(&std::fs::read_to_string(&r).unwrap()).unwrap();
        let name = golden["dump"]["name"].as_str().unwrap().to_string();
        let Ok(exp) = std::fs::read_to_string(dir.join(format!("{name}.expected.json"))) else {
            continue;
        };
        let scenario = serde_json::from_str::<Value>(&exp).unwrap()["scenario"]
            .as_str()
            .unwrap()
            .to_string();
        let Some(list) = culprits[&scenario].as_array() else {
            continue;
        };
        let planted: Vec<Vec<String>> = list
            .iter()
            .map(|c| {
                c.as_array()
                    .unwrap()
                    .iter()
                    .map(|n| n.as_str().unwrap().to_string())
                    .collect()
            })
            .collect();
        let d = HeapDump::open(dir.join(format!("{name}.hprof"))).expect("dump opens");
        let findings = &d.findings().findings;
        let suspects = golden["suspects"].as_array().unwrap();
        let (ours, mat, possible) = if planted.is_empty() {
            // Healthy: a hit is staying quiet.
            let loud = |f: &&heap_core::Finding| {
                matches!(
                    f.severity,
                    heap_core::Severity::High | heap_core::Severity::Critical
                )
            };
            let calm = !findings.iter().any(|f| loud(&f));
            let mat_calm = !suspects
                .iter()
                .any(|s| s["percent"].as_f64().unwrap_or(0.0) >= 10.0);
            (usize::from(calm), usize::from(mat_calm), 1)
        } else {
            let ours_top: Vec<String> = findings
                .iter()
                .take(3)
                .map(|f| serde_json::to_string(f).unwrap())
                .collect();
            let mat_top: Vec<String> = suspects.iter().take(3).map(|s| s.to_string()).collect();
            let (o, p) = score(&ours_top, &planted);
            (o, score(&mat_top, &planted).0, p)
        };
        let t = totals.entry(scenario.clone()).or_default();
        *t = (t.0 + ours, t.1 + mat, t.2 + possible, t.3 + 1);
        let yes = |n: usize| if n > 0 { "yes" } else { "no" };
        rows.push(format!(
            "| {name} | {scenario} | {} | {ours}/{possible} | {mat}/{possible} | {} | {} |",
            planted.len(),
            yes(ours),
            yes(mat)
        ));
    }
    assert!(
        !rows.is_empty(),
        "no dumps with expected files in {}",
        dir.display()
    );
    let mut md = String::from(
        "# Benchmark: top-3 findings vs Eclipse MAT Leak Suspects\n\n\
         Generated by `mat_benchmark` in `crates/heap-core/tests/mat_oracle.rs` (MAT 1.17.0).\n\
         A hit is a planted culprit (`culprits.json`) named in one of the top 3 findings or suspects; each culprit\n\
         counts once, out of min(planted, 3). For `healthy`, a hit is raising nothing High/Critical (us) or no suspect\n\
         at 10 % or more (MAT).\n\n\
         **Small synthetic sample; directional only, not a statistic.** The `mixed` variants share one scenario.\n\n\
         | Dump | Scenario | Planted | Ours | MAT | Ours ≥ 1 | MAT ≥ 1 |\n|---|---|---|---|---|---|---|\n",
    );
    for r in &rows {
        md.push_str(r);
        md.push('\n');
    }
    md.push_str("\n| Scenario | Dumps | Ours | MAT |\n|---|---|---|---|\n");
    let (mut a, mut b, mut c) = (0, 0, 0);
    for (s, (o, m, p, n)) in &totals {
        md.push_str(&format!("| {s} | {n} | {o}/{p} | {m}/{p} |\n"));
        (a, b, c) = (a + o, b + m, c + p);
    }
    md.push_str(&format!(
        "| **all** | {} | {a}/{c} | {b}/{c} |\n",
        rows.len()
    ));
    md.push_str(
        "\nWhy the misses happen, and what was raised with the founder: `BENCHMARK-NOTES.md`.\n",
    );
    print!("{md}");
    std::fs::write(repo().join("testing/oracles/BENCHMARK.md"), md).unwrap();
}

fn class_golden() -> Value {
    golden(
        json!([{"class": "java.lang.Class", "objects": 1, "shallow": 200},
               {"class": "byte[]", "objects": 1, "shallow": 800}]),
        json!([]),
    )
}

fn class_mine(class_bytes: u64) -> Ours {
    let mut o = mine(
        &[("java.lang.Class", 1, class_bytes), ("byte[]", 1, 800)],
        &[],
    );
    o.reachable_bytes = 800 + class_bytes;
    o
}

#[test]
fn class_row_is_gated_even_without_class_basis() {
    let o = compare(&class_golden(), &class_mine(100), &[], true);
    assert!(
        o.failures.iter().any(|f| f.check == "class_row"),
        "{:?}",
        o.failures
    );
}

#[test]
fn class_row_matching_its_recorded_figure_is_accepted() {
    let k = [Known {
        check: "class_row".into(),
        key: CLASS.into(),
        reason: "why".into(),
        ours: Some(100),
    }];
    let o = compare(&class_golden(), &class_mine(100), &k, true);
    assert!(o.failures.is_empty(), "{:?}", o.failures);
}

#[test]
fn class_row_drifting_from_its_recorded_figure_fails() {
    let k = [Known {
        check: "class_row".into(),
        key: CLASS.into(),
        reason: "why".into(),
        ours: Some(100),
    }];
    let o = compare(&class_golden(), &class_mine(90), &k, true);
    assert!(
        o.failures.iter().any(|f| f.detail.contains("recorded 100")),
        "{:?}",
        o.failures
    );
}
