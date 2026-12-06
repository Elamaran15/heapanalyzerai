//! Values CSV (FR-RPT-03): RFC 4180 quoting and a guard against spreadsheet formula injection.

use crate::{Input, Preset, Scrub, provenance};

/// Quotes every cell. A leading `= + - @ tab CR` gets a `'` so spreadsheets read it as text, unless it is a number.
pub(crate) fn cell(s: &str) -> String {
    let risky = s.starts_with(['=', '+', '-', '@', '\t', '\r']) && s.trim().parse::<f64>().is_err();
    let body = if risky {
        format!("'{s}")
    } else {
        s.to_string()
    };
    format!("\"{}\"", body.replace('"', "\"\""))
}

pub(crate) fn render(input: &Input, preset: Preset, s: &mut Scrub) -> String {
    let mut o = String::from("# Heap-Analyzer AI values export\n");
    for (k, v) in provenance(input, preset) {
        // One quoted cell: the dump's header string may hold commas and formulas.
        o.push_str(&cell(&format!("# {k}: {v}")));
        o.push('\n');
    }
    o.push_str("finding,object,class,field,type,value,masked,reasons\n");
    for v in input.values {
        s.note(v.masked, &v.reasons);
        let finding = input
            .findings
            .findings
            .iter()
            .find(|f| {
                f.evidence
                    .iter()
                    .any(|c| matches!(c, heap_core::Citation::Object { id, .. } if *id == v.object))
            })
            .map(|f| f.id.as_str())
            .unwrap_or("");
        let reasons: Vec<&str> = v.reasons.iter().map(|r| r.label()).collect();
        let row = [
            s.name(finding),
            format!("0x{:x}", v.object),
            s.name(&v.class_name),
            v.field.as_deref().map(|f| s.name(f)).unwrap_or_default(),
            v.ty.clone(),
            crate::visible(&v.value),
            v.masked.to_string(),
            reasons.join("; "),
        ];
        let cells: Vec<String> = row.iter().map(|c| cell(c)).collect();
        o.push_str(&cells.join(","));
        o.push('\n');
    }
    o
}
