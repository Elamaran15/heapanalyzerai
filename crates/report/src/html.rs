//! Self-contained HTML (FR-RPT-01): no scripts, no remote resources, CSP-locked, every string escaped.

use crate::Block;

const CSP: &str =
    "default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'";
const STYLE: &str = "body{font:15px/1.5 system-ui,sans-serif;max-width:60rem;margin:2rem auto;padding:0 1rem;color:#1b1b1b;background:#fff}\
table{border-collapse:collapse;margin:.5rem 0}th,td{border:1px solid #bbb;padding:.25rem .5rem;text-align:left;vertical-align:top}\
pre{background:#f4f4f4;padding:.5rem;overflow:auto}h3{margin-top:2rem}";

pub(crate) fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\'' => o.push_str("&#39;"),
            c => o.push(c),
        }
    }
    o
}

pub(crate) fn render(blocks: &[Block]) -> String {
    let mut o = format!(
        "<!doctype html>\n<html lang=\"en\"><head><meta charset=\"utf-8\">\
         <meta http-equiv=\"Content-Security-Policy\" content=\"{CSP}\">\
         <meta name=\"referrer\" content=\"no-referrer\">\
         <title>Heap analysis report</title><style>{STYLE}</style></head><body><main>\n"
    );
    for b in blocks {
        match b {
            Block::H(n, t) => o.push_str(&format!("<h{n}>{}</h{n}>\n", esc(t))),
            Block::P(t) => o.push_str(&format!("<p>{}</p>\n", esc(t))),
            Block::List(ordered, items) => {
                let tag = if *ordered { "ol" } else { "ul" };
                o.push_str(&format!("<{tag}>"));
                for i in items {
                    o.push_str(&format!("<li>{}</li>", esc(i)));
                }
                o.push_str(&format!("</{tag}>\n"));
            }
            Block::Table(head, rows) => {
                o.push_str("<table><thead><tr>");
                for h in head {
                    o.push_str(&format!("<th scope=\"col\">{}</th>", esc(h)));
                }
                o.push_str("</tr></thead><tbody>");
                for r in rows {
                    o.push_str("<tr>");
                    for c in r {
                        o.push_str(&format!("<td>{}</td>", esc(c)));
                    }
                    o.push_str("</tr>");
                }
                o.push_str("</tbody></table>\n");
            }
            Block::Code(c) => o.push_str(&format!("<pre><code>{}</code></pre>\n", esc(c))),
        }
    }
    o.push_str("</main></body></html>\n");
    o
}
