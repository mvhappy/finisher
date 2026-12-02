//! The pre-pass's cheap bounds (6D Task 14 review of 34c18953, owner decision 2026-11-15: "the
//! check must be lighter"). Each input below is one of the review's measured blow-ups
//! (`t14r4/gen/gen.py`: up to 4 GB and 50 s inside roxmltree, simplecss or the reference graph),
//! refused `SVG_UNSAFE` in milliseconds by the streaming scan (`prepass/scan.rs`) or the
//! graph's edge budget before the parser or the graph allocates for it; and the benign exports
//! the bounds were set against still pass.
#![cfg(feature = "svg")]

#[cfg(not(target_family = "wasm"))]
use std::sync::mpsc;
use std::time::{Duration, Instant};

use fin_graphics::svg::{MAX_TEXT_CHARS, NODES_LIMIT, sanitise, scan};

const H: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10">"#;

fn rep(s: &str, n: usize) -> String {
    s.repeat(n)
}

fn list(item: &str, n: usize) -> String {
    vec![item; n].join(",")
}

/// `sanitise` and its time: the reason (`None`: accepted).
fn sanitise_timed(text: &str) -> (Result<(), (String, String)>, Duration) {
    let t = Instant::now();
    let r = sanitise(text).map(|_| ()).map_err(|e| {
        let reason = e.details["reason"].as_str().unwrap_or("").to_string();
        (e.code.to_string(), reason)
    });
    (r, t.elapsed())
}

/// `sanitise` on its own thread within 20 s: the reason (`None`: accepted) and the time.
#[cfg(not(target_family = "wasm"))]
fn run(text: String) -> (Result<(), (String, String)>, Duration) {
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(move || {
            let _ = tx.send(sanitise_timed(&text));
        })
        .unwrap();
    rx.recv_timeout(Duration::from_secs(20))
        .expect("the pre-pass took over 20 s")
}

/// wasm32-wasip1 has no threads (#228): inline, and the per-case bounds still hold.
#[cfg(target_family = "wasm")]
fn run(text: String) -> (Result<(), (String, String)>, Duration) {
    sanitise_timed(&text)
}

/// Refused `SVG_UNSAFE` with `reason` in its reason, within 2 s with `FIN_STRICT_TIMING=1` (a
/// debug build on a quiet machine; the old pre-pass took from 1.3 s to past a minute on these),
/// 10 s otherwise: at load average 30 a 1 s refusal took 4.8 s (follow-up review of 455bb558,
/// 3). The reason, which only the scan or the graph's budget gives, is asserted either way.
fn refused_fast(name: &str, text: String, reason: &str) {
    let (r, took) = run(text);
    let (code, why) = r.expect_err(name);
    assert_eq!(code, "SVG_UNSAFE", "{name}: {why}");
    assert!(why.contains(reason), "{name}: {why:?} lacks {reason:?}");
    let strict = std::env::var("FIN_STRICT_TIMING").is_ok_and(|v| v == "1");
    let limit = Duration::from_secs(if strict { 2 } else { 10 });
    assert!(took < limit, "{name} took {took:?}");
}

fn accepted(name: &str, text: String) {
    let (r, took) = run(text);
    r.unwrap_or_else(|e| panic!("{name}: {e:?}"));
    assert!(took < Duration::from_secs(10), "{name} took {took:?}");
}

#[test]
fn selector_lists_are_bounded_before_simplecss_copies_them() {
    // simplecss copied 5,000 declarations into each of 20,000 rules: 4 GB.
    let t = format!(
        "{H}<style>{}{{{}}}</style></svg>",
        list("g", 20_000),
        rep("fill:red;", 5000)
    );
    refused_fast(
        "css_list_decls_20000x5000",
        t,
        "declarations count once per selector",
    );
    // A million selectors in one list: 1.3 GB of rules.
    let t = format!(
        "{H}<style>{}{{fill:url(#z)}}</style>{}</svg>",
        list("g", 100_000),
        rep("<g/>", 40)
    );
    refused_fast("css_selector_list_100k", t, "style selectors");
    let t = format!("{H}<style>{}</style></svg>", rep("a{b:c}", 100_000));
    refused_fast("css_tiny_rules_100000", t, "style selectors");
}

#[test]
fn simplecss_position_scans_are_bounded() {
    // Each declaration ends in an error whose position is a scan from the text's start.
    let t = format!(
        "{H}<style>g{{{}}}</style><g/></svg>",
        rep("fill:red;", 100_000)
    );
    refused_fast("css_decls_100000", t, "style text too long");
    let t = format!(r#"{H}<g style="{}"/></svg>"#, rep("fill:red;", 100_000));
    refused_fast("style_attr_red_100000", t, "style text too long");
    let t = format!(
        r##"{H}<g style="{}"/><rect id="a"/></svg>"##,
        rep("fill:url(#a);", 50_000)
    );
    refused_fast("style_attr_paint_50000", t, "style text too long");
    let t = format!("{H}<style>{}</style></svg>", rep("@media x{", 200_000));
    refused_fast("css_media_nest_200k", t, "style text too long");
    let t = format!("{H}<style>{}</style></svg>", rep("{", 2 << 20));
    refused_fast("css_braces_2mb", t, "style text too long");
    let t = format!("{H}<style>{}</style></svg>", rep("a{", 1 << 20));
    refused_fast("css_open_rules_2mb", t, "style text too long");
}

#[test]
fn duplicate_ids_times_references_are_bounded() {
    // 20,000 elements sharing an id, 20,000 `<use>`s of it: 400M edges, aborted at 2.8 GB.
    let t = format!(
        "{H}<defs>{}</defs>{}</svg>",
        rep(r#"<g id="a"/>"#, 20_000),
        rep(r##"<use href="#a"/>"##, 20_000)
    );
    refused_fast("dupid_use_20000", t, "repeat an id");
    let t = format!(
        "{H}<defs>{}</defs><text>{}</text></svg>",
        rep(r#"<g id="a"/>"#, 20_000),
        rep(r##"<tref href="#a"/>"##, 20_000)
    );
    refused_fast("tref_dupid_20000", t, "repeat an id");
    // Under the scan's bound, the graph's edge budget refuses it as the edges are made.
    let t = format!(
        "{H}<defs>{}</defs>{}</svg>",
        rep(r#"<g id="a"/>"#, 3000),
        rep(r##"<use href="#a"/>"##, 3000)
    );
    refused_fast("dupid_use_3000", t, "edges");
}

#[test]
fn rule_urls_on_many_elements_are_bounded_as_edges() {
    // One rule with 10,000 `url(#a)` matched on 10,000 elements: 100M edges, 2.8 GB.
    let t = format!(
        "{H}<style>g{{fill:{}}}</style><rect id=\"a\"/>{}</svg>",
        rep("url(#a)", 10_000),
        rep("<g/>", 10_000)
    );
    refused_fast("rule_urls_10000x10000", t, "copy more than");
    // Fewer `url`s copy less but still make 2M edges.
    let t = format!(
        "{H}<style>g{{fill:{}}}</style><rect id=\"a\"/>{}</svg>",
        rep("url(#a)", 200),
        rep("<g/>", 10_000)
    );
    refused_fast("rule_urls_200x10000", t, "edges");
}

#[test]
fn roxmltree_attributes_and_namespaces_are_bounded() {
    let attrs = |n: usize| {
        (0..n)
            .map(|i| format!(r#"a{i}="""#))
            .collect::<Vec<_>>()
            .join(" ")
    };
    let t = format!("{H}<g {}/></svg>", attrs(100_000));
    refused_fast("many_attrs_100000", t, "more than 1000 attributes");
    let t = format!("{H}{}</svg>", rep(&format!("<g {}/>", attrs(900)), 200));
    refused_fast("attrs_900x200", t, "too many attributes");
    let ns = |n: usize| {
        (0..n)
            .map(|i| format!(r#"xmlns:p{i}="u{i}""#))
            .collect::<Vec<_>>()
            .join(" ")
    };
    let root = |n: usize| {
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10" {}>"#,
            ns(n)
        )
    };
    refused_fast(
        "many_ns_20000x1",
        format!("{}<g/></svg>", root(20_000)),
        "attributes",
    );
    let t = format!("{}{}</svg>", root(900), rep(r#"<g xmlns:q="v"/>"#, 100));
    refused_fast("many_ns_900x100", t, "namespace");
}

#[test]
fn a_compound_selector_costs_each_simple_selector() {
    // `g[a][a]…` of 50,000 attribute selectors on 50,000 elements: one step each before.
    let t = format!(
        "{H}<style>g{}{{fill:url(#z)}}</style>{}</svg>",
        rep("[a]", 50_000),
        rep(r#"<g a=""/>"#, 50_000)
    );
    refused_fast("compound_attr_50000x50000", t, "selector-matching steps");
    let t = format!(
        "{H}<style>x g{}{{fill:red}}</style>{}</svg>",
        rep("[a]", 20_000),
        rep(r#"<g a=""/>"#, 20_000)
    );
    refused_fast(
        "compound_attr_nourl_20000x20000",
        t,
        "selector-matching steps",
    );
}

#[test]
fn long_attribute_values_weight_the_steps_that_read_them() {
    // 10,000 class rules against one element whose class is 1 MiB long: `~=` splits it each time.
    let rules: String = (0..3_000)
        .map(|i| format!(".q{i}{{fill:url(#z)}}"))
        .collect();
    let t = format!(
        r#"{H}<style>{rules}</style><g class="{}"/></svg>"#,
        rep("a ", 1 << 19)
    );
    refused_fast("class_long_3000x1048576", t, "selector-matching steps");
    let rules: String = (0..3_000).map(|i| format!("x .q{i}{{fill:red}}")).collect();
    let t = format!(
        r#"{H}<style>{rules}</style><g class="{}"/></svg>"#,
        rep("a ", 1 << 19)
    );
    refused_fast("class_long_desc_3000x1048576", t, "selector-matching steps");
    // A long value nothing reads (a path's `d`) weighs nothing.
    let rules: String = (0..1_000).map(|i| format!(".q{i}{{fill:red}}")).collect();
    let d = format!("M0 0{}", rep(" L1 1", 200_000));
    accepted(
        "long_d_1000_rules",
        format!(
            r#"{H}<style>{rules}</style>{}</svg>"#,
            rep(&format!(r#"<path class="q1" d="{d}"/>"#), 5)
        ),
    );
}

#[test]
fn what_usvg_copies_into_elements_is_bounded() {
    // One 1 MiB declaration matched on 20,000 elements: usvg stores it per element, 20 GB.
    let t = format!(
        "{H}<style>g{{fill:url(#a) {}}}</style><rect id=\"a\"/>{}</svg>",
        rep("x", 1 << 20),
        rep("<g/>", 20_000)
    );
    refused_fast("css_rule_decl_long_url", t, "copy more than");
    // A `style` copied again for each `<use>` of its element.
    let style = format!("fill:red;{}", rep("stroke-dasharray:1 2;", 100));
    let t = format!(
        r##"{H}<defs><g id="g"><rect style="{style}"/></g></defs>{}</svg>"##,
        rep(r##"<use href="#g"/>"##, 40_000)
    );
    refused_fast("style_used_40000", t, "copy more than");
}

/// usvg copies a `<use>` target but converts a shared paint server once: only copies count
/// towards `MAX_ELEMENTS`; drawing (every reference) towards `MAX_DRAWN_ELEMENTS`.
#[test]
fn usvg_tree_copies_and_drawn_references_are_bounded_apart() {
    let grad = r#"<defs><linearGradient id="g"><stop offset="0" stop-color="red"/><stop offset="1"/></linearGradient></defs>"#;
    let shapes: String = (0..160_000)
        .map(|i| {
            format!(
                r#"<rect x="{}" width="2" height="2" fill="url(#g)"/>"#,
                i % 4000
            )
        })
        .collect();
    accepted(
        "rects_160k_one_gradient",
        format!("{H}{grad}{shapes}</svg>"),
    );
    let t = format!(
        r##"{H}<defs><g id="a"><rect/><rect/></g></defs>{}</svg>"##,
        rep(r##"<use href="#a"/>"##, 100_000)
    );
    refused_fast("use_100k_of_2", t, "<use> copies");
    // Patterns drawn per use: 5 levels of 20 references are 3.2M drawn elements.
    let mut body = String::from(
        r#"<defs><pattern id="p0" width="1" height="1"><rect width="1" height="1"/></pattern>"#,
    );
    for i in 1..=5 {
        body.push_str(&format!(r#"<pattern id="p{i}" width="1" height="1">"#));
        body.push_str(&rep(
            &format!(r#"<rect width="1" height="1" fill="url(#p{})"/>"#, i - 1),
            20,
        ));
        body.push_str("</pattern>");
    }
    body.push_str(r#"</defs><rect width="10" height="10" fill="url(#p5)"/>"#);
    refused_fast(
        "pattern_fanout_20x5",
        format!("{H}{body}</svg>"),
        "through references",
    );
}

#[test]
fn nesting_and_node_limits_are_checked_while_scanning() {
    let deep = format!("{H}{}{}</svg>", rep("<g>", 300), rep("</g>", 300));
    refused_fast("deep_300", deep, "deeper than 256");
    let r = scan::check(&format!(
        "{H}{}</svg>",
        rep("<g/>", NODES_LIMIT as usize + 1)
    ));
    assert!(r.unwrap_err().contains(&format!("{NODES_LIMIT} nodes")));
}

/// Benign exports the bounds were set against (plan 6D Decision 13): far under every bound.
#[test]
fn benign_exports_pass() {
    // A chart of 5,000 positioned labels: 9 weighted characters each, under the 200,000 cap.
    let labels: String = (0..5000)
        .map(|i| {
            format!(
                r#"<text x="{}" y="{}" font-family="X">L{i:06}</text>"#,
                i % 100 * 10,
                i / 100 * 10
            )
        })
        .collect();
    accepted("benign_chart_labels", format!("{H}{labels}</svg>"));
    // Illustrator: 2,000 `.cls-N` rules on 20,000 paths.
    let rules: String = (0..2000)
        .map(|i| format!(".cls-{i}{{fill:#{:02x}0000}}", i % 256))
        .collect();
    let paths: String = (0..20_000)
        .map(|i| format!(r#"<path class="cls-{}" d="M0 0L1 1"/>"#, i % 2000))
        .collect();
    accepted(
        "benign_css_classes",
        format!("{H}<style>{rules}</style>{paths}</svg>"),
    );
    // Inkscape: a root with its namespaces, 20,000 paths with a 12-declaration `style` and
    // prefixed attributes each.
    let root = r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:svg="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape" xmlns:sodipodi="http://sodipodi.sourceforge.net/DTD/sodipodi-0.dtd" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:cc="http://creativecommons.org/ns#" xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" width="10" height="10">"#;
    let style = "fill:#ff0000;fill-opacity:1;fill-rule:nonzero;stroke:#000000;stroke-width:0.26458;stroke-linecap:butt;stroke-linejoin:miter;stroke-miterlimit:4;stroke-dasharray:none;stroke-opacity:1;paint-order:normal;opacity:1";
    let paths: String = (0..20_000).map(|i| format!(r#"<path id="path{i}" style="{style}" inkscape:label="p{i}" sodipodi:nodetypes="cc" d="M0 0L1 1"/>"#)).collect();
    let r = scan::check(&format!(
        r#"{root}<g inkscape:groupmode="layer">{paths}</g></svg>"#
    ))
    .unwrap();
    assert!(r.namespace_work < scan::MAX_NAMESPACE_WORK / 10, "{r:?}");
    assert!(r.css_scan < scan::MAX_CSS_SCAN / 10, "{r:?}");
    accepted(
        "benign_inkscape",
        format!(r#"{root}<g inkscape:groupmode="layer">{paths}</g></svg>"#),
    );
    // Inline SVGs nested in one (each declaring its namespaces), as chart tools write them.
    let cell = r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="5" height="5"><rect width="5" height="5"/></svg>"#;
    accepted(
        "benign_nested_svgs",
        format!("{H}{}</svg>", rep(cell, 5000)),
    );
    // Text at the new cap: 200,000 weighted characters in 2,000 plain `<text>`s.
    let per = (MAX_TEXT_CHARS as usize) / 2000 - 1;
    accepted(
        "text_at_cap",
        format!(
            "{H}{}</svg>",
            rep(&format!("<text>{}</text>", rep("a", per)), 2000)
        ),
    );
}

/// simplecss computes an error position (a scan from the text's start) for every number or `#`
/// term that no ident or `%` follows (Task 14 re-review of fd583fd4, S1): `stroke-dasharray:1 1 …`
/// is one declaration but N scans. 200 KB of them took 4.8 s in the pre-pass and again in usvg.
#[test]
fn simplecss_term_scans_are_bounded() {
    let terms = |sep: &str, n: usize| vec!["1"; n].join(sep);
    let n = 100_000;
    let attr = |v: String| format!(r#"{H}<rect width="5" height="5" style="{v}"/></svg>"#);
    let sheet =
        |v: String| format!(r#"{H}<style>rect{{{v}}}</style><rect width="5" height="5"/></svg>"#);
    let why = "style text too long";
    refused_fast(
        "q_numterms_attr",
        attr(format!("stroke-dasharray:{}", terms(" ", n))),
        why,
    );
    refused_fast(
        "q_numterms_sheet",
        sheet(format!("stroke-dasharray:{}", terms(" ", n))),
        why,
    );
    refused_fast(
        "q_numterms_commas",
        attr(format!("stroke-dasharray:{}", terms(",", n))),
        why,
    );
    refused_fast(
        "q_hashterms_attr",
        attr(format!("fill:{}", rep("#0", n))),
        why,
    );
    // Terms need no space between them: each `-`, `+` or `.` after a number starts another.
    for sep in ["-", "+", "."] {
        refused_fast(
            &format!("q_numterms_{sep}"),
            attr(format!("stroke-dasharray:1{}", rep(&format!("{sep}1"), n))),
            why,
        );
    }
    refused_fast(
        "q_hashterms_hex_dash",
        attr(format!("fill:{}", rep("#0a- ", n / 2))),
        why,
    );
    // roxmltree normalises an attribute value (follow-up review of 455bb558, blocker 1): a raw
    // `\n`, `\r` or `\t` is a space and a `\r\n` pair one space, so simplecss sees one line and
    // walks each error's column back to its start. Before: accepted, simplecss alone 4.8 s.
    for (name, sep) in [("lf", "\n"), ("crlf", "\r\n"), ("cr", "\r"), ("tab", "\t")] {
        refused_fast(
            &format!("q_numterms_attr_raw_{name}"),
            attr(format!("stroke-dasharray:{}", terms(sep, n))),
            why,
        );
    }
    // A `&#10;` is a newline the parser keeps: each line's column walk stays short.
    let c = scan::check(&attr(format!("stroke-dasharray:{}", terms("&#10;", n)))).unwrap();
    assert!(c.css_cols <= 2 * n as u64, "{c:?}");
    // A `\r&#10;` is a space then a newline (half as many terms: three bytes each, their rows
    // alone would pass the bound); a `\n` in a style sheet's text stays a newline.
    let c = scan::check(&attr(format!(
        "stroke-dasharray:{}",
        terms("\r&#10;", n / 2)
    )))
    .unwrap();
    assert!(c.css_cols <= 2 * n as u64, "{c:?}");
    let c = scan::check(&sheet(format!("stroke-dasharray:{}", terms("\n", n)))).unwrap();
    assert!(c.css_cols <= 2 * n as u64, "{c:?}");
}

/// The scan reads character references as the parser does (S5): `&#58;`, `&#123;`, `&#44;` and
/// `&#125;` are CSS punctuation to simplecss, and `&#97;` is the id `a`.
#[test]
fn character_references_do_not_hide_style_or_ids() {
    let enc = |s: &str| {
        s.replace(':', "&#58;")
            .replace('{', "&#123;")
            .replace(',', "&#x2C;")
            .replace('}', "&#125;")
    };
    // 20,000 × 5,000 reached 3.9 GB and was accepted in the harness; 2,000 × 1,000 copies 2M.
    let css = format!(
        "{}{{{}}}",
        list("g", 2000),
        vec!["fill:red"; 1000].join(";")
    );
    refused_fast(
        "ent_css_list_decls_2000x1000",
        format!("{H}<style>{}</style></svg>", enc(&css)),
        "declarations count once per selector",
    );
    let css = format!("a{{{}}}", vec!["fill:red"; 100_000].join(";"));
    refused_fast(
        "ent_css_decls_100000",
        format!("{H}<style>{}</style></svg>", enc(&css)),
        "style text too long",
    );
    let style = format!("stroke-dasharray:{}", vec!["1"; 100_000].join(" "));
    refused_fast(
        "ent_style_attr_terms",
        format!(
            r#"{H}<rect style="{}"/></svg>"#,
            style.replace(' ', "&#32;")
        ),
        "style text too long",
    );
    // One id spelled 20,000 ways (each letter plain, decimal or hex), `<use>`d 20,000 times.
    let spell = |mut k: usize| -> String {
        "abcdefghij"
            .chars()
            .map(|c| {
                let s = match k % 3 {
                    0 => c.to_string(),
                    1 => format!("&#{};", c as u32),
                    _ => format!("&#x{:x};", c as u32),
                };
                k /= 3;
                s
            })
            .collect()
    };
    let ids: String = (0..20_000)
        .map(|k| format!(r#"<g id="{}"/>"#, spell(k)))
        .collect();
    refused_fast(
        "ent_dupid_use_20000",
        format!(
            "{H}<defs>{ids}</defs>{}</svg>",
            rep(r##"<use href="#abcdefghij"/>"##, 20_000)
        ),
        "repeat an id",
    );
    // `url(` spelled with a reference is still a reference.
    refused_fast(
        "ent_url_dupid_20000",
        format!(
            "{H}<defs>{}</defs>{}</svg>",
            rep(r#"<g id="a"/>"#, 20_000),
            rep(r##"<rect fill="&#117;rl(#a)"/>"##, 20_000)
        ),
        "repeat an id",
    );
}

/// An internal DTD subset has no use left (`<!ENTITY` is refused), and a quote inside one of its
/// comments made the scan skip the whole document (S5).
#[test]
fn internal_dtd_subsets_are_refused() {
    let css = format!("{}{{{}}}", list("g", 2000), rep("fill:red;", 1000));
    for (name, dtd) in [
        ("dtd_quote_comment", "<!DOCTYPE svg [ <!-- ' --> ]>"),
        ("dtd_quote_pi", "<!DOCTYPE svg [ <?x ' ?> ]>"),
        ("dtd_empty_subset", "<!DOCTYPE svg []>"),
        (
            "dtd_public_subset",
            r#"<!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN" "x.dtd" [ ]>"#,
        ),
    ] {
        refused_fast(
            name,
            format!("{dtd}\n{H}<style>{css}</style></svg>\n<!-- ' ]> -->"),
            "internal DTD subset",
        );
    }
    // A plain DOCTYPE (Illustrator's and Inkscape's older exports) is fine.
    accepted(
        "dtd_public",
        format!(
            r#"<!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN" "http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd">{H}<rect width="5" height="5"/></svg>"#
        ),
    );
}

/// roxmltree reserves a node per `<` and an attribute per `=` in the text, whatever they are
/// (Optional item of the re-review of fd583fd4): 20 MB of `=` in a `<desc>` or 50 MB of an
/// unterminated comment of `<!` aborted under the address-space limit.
#[test]
fn roxmltree_reservations_are_bounded() {
    let (r, took) = run(format!("{H}<desc>{}</desc></svg>", rep("=", 20 << 20)));
    let (code, why) = r.expect_err("eq_text_20mb");
    assert_eq!(code, "SVG_UNSAFE", "{why}");
    assert!(why.contains(&format!("{} `=`", scan::MAX_EQUALS)), "{why}");
    assert!(took < Duration::from_secs(5), "eq_text_20mb took {took:?}");
    let (r, took) = run(format!("{H}<!--{}", rep("<!", 25 << 20)));
    let (code, why) = r.expect_err("unterminated_comment_50mb");
    assert_eq!(code, "SVG_UNSAFE", "{why}");
    assert!(why.contains(&format!("{} `<`", scan::MAX_MARKUP)), "{why}");
    assert!(
        took < Duration::from_secs(5),
        "unterminated_comment_50mb took {took:?}"
    );
}

/// simplecss's position scans of real exports, with the term starts counted (S1): each stays at
/// least 3× under `MAX_CSS_SCAN`.
#[test]
fn benign_exports_scan_well_under_the_css_bound() {
    // Illustrator, 2,400 classes on 20,000 paths (the review's `illustrator_2400x20000`).
    let rules: String = (0..2400)
        .map(|i| format!(".cls-{i}{{fill:#{:02x}0000;stroke:none}}", i % 256))
        .collect();
    let paths: String = (0..20_000)
        .map(|i| {
            format!(
                r#"<path class="cls-{}" d="M{} 0L{} 4000"/>"#,
                i % 2400,
                i % 4000,
                i % 4000 + 3
            )
        })
        .collect();
    let c = scan::check(&format!(
        "{H}<defs><style>{rules}</style></defs>{paths}</svg>"
    ))
    .unwrap();
    assert!(
        c.css_scan < scan::MAX_CSS_SCAN / 3,
        "illustrator_2400: {c:?}"
    );
    // Illustrator's stroked classes, four declarations each, 1,000 of them.
    let rules: String = (0..1000)
        .map(|i| {
            format!(
                ".cls-{i}{{fill:none;stroke:#{:06x};stroke-miterlimit:10;stroke-width:0.{}px}}",
                i * 997,
                i % 9 + 1
            )
        })
        .collect();
    let c = scan::check(&format!("{H}<defs><style>{rules}</style></defs></svg>")).unwrap();
    assert!(
        c.css_scan < scan::MAX_CSS_SCAN / 3,
        "illustrator_stroked_1000: {c:?}"
    );
}

/// A refusal quotes at most a short piece of the file: 20 MB of `url(` made the worker's error
/// past the job result's size limit, so the check ended `SVG_UNCHECKED {failed}` (found by the
/// re-review corpus's `parens_20mb` through the full path).
#[test]
fn refusal_reasons_quote_little_of_the_file() {
    let big = rep("x", 1 << 20);
    for (name, text) in [
        ("url", format!(r#"{H}<rect fill="url({big})"/></svg>"#)),
        ("event", format!(r#"{H}<rect on{big}="x"/></svg>"#)),
        (
            "size",
            format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="{big}" height="1"/>"#),
        ),
    ] {
        let (r, _) = run(text);
        let (_, why) = r.expect_err(name);
        assert!(why.len() <= 300, "{name}: a {}-byte reason", why.len());
    }
}

/// Each bare `@` of a style sheet is an at-rule whose name simplecss fails to read, an error
/// whose position it scans from the text's start (follow-up review of 6b3cffbb, 1): 120 KB of
/// `@` were accepted at 6.9 s.
#[test]
fn nameless_at_rules_are_bounded() {
    refused_fast(
        "at_bare_100000",
        format!(
            "{H}<style>{}</style><rect width=\"5\" height=\"5\"/></svg>",
            rep("@", 100_000)
        ),
        "style text too long",
    );
    // A named at-rule costs nothing.
    let c = scan::check(&format!(
        "{H}<style>{}</style></svg>",
        rep("@media x{}", 2000)
    ))
    .unwrap();
    assert!(c.css_scan < 100_000_000, "{c:?}");
}

/// usvg reads the first attribute whose local name is `style`, whatever its prefix (roxmltree's
/// `attribute("style")`), and an `id` in any of its namespaces (follow-up review of 6b3cffbb, 2).
#[test]
fn prefixed_style_and_id_attributes_are_read_as_usvg_reads_them() {
    let x = r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:x="urn:x" xmlns:xlink="http://www.w3.org/1999/xlink" width="10" height="10">"#;
    refused_fast(
        "fx_style_terms_100000",
        format!(
            r#"{x}<rect width="5" height="5" x:style="stroke-dasharray:{}"/></svg>"#,
            vec!["1"; 100_000].join(" ")
        ),
        "style text too long",
    );
    // The review's 286 B inherited-paint cycle, its paint in an `x:style`: usvg overflowed its stack.
    let inh = format!(
        r##"{x}<g x:style="fill:url(#p0)"><pattern id="p0" width="10" height="10" patternUnits="userSpaceOnUse"><rect width="5" height="5"/></pattern></g><rect width="10" height="10" fill="url(#p0)"/></svg>"##
    );
    refused_fast("inh1_xstyle", inh, "cycle");
    refused_fast(
        "xlink_id_dupid_use_20000",
        format!(
            "{x}<defs>{}</defs>{}</svg>",
            rep(r#"<g xlink:id="a"/>"#, 20_000),
            rep(r##"<use href="#a"/>"##, 20_000)
        ),
        "repeat an id",
    );
}

/// A `}` inside a CSS comment or string does not end simplecss's block (follow-up review of
/// 6b3cffbb: `rect{/* } */stroke-dasharray:1 1 …}` was accepted at 4.8 s).
#[test]
fn css_comments_and_strings_hide_nothing() {
    let terms = vec!["1"; 100_000].join(" ");
    for (name, open) in [("comment", "/* } */"), ("string", r#"font-family:"}";"#)] {
        refused_fast(
            name,
            format!("{H}<style>rect{{{open}stroke-dasharray:{terms}}}</style><rect/></svg>"),
            "style text too long",
        );
    }
    let css = format!("{}{{/* }} */{}}}", list("g", 2000), rep("fill:red;", 1000));
    refused_fast(
        "comment_list_decls_2000x1000",
        format!("{H}<style>{css}</style></svg>"),
        "declarations count once per selector",
    );
}

/// A function opener simplecss never reads as one (in a comment or a string) hides no terms
/// (second review of 455bb558, A): `/*a(*/` made the scan skip every term after it as a function
/// body (accepted at a `css_scan` of 2 × 10⁵), while simplecss skips the comment and pays for each.
/// The same through a string, and through a quote count thrown off by a body cut at a `;`.
#[test]
fn function_openers_in_comments_and_strings_hide_no_terms() {
    let terms = vec!["1"; 100_000].join(" ");
    let why = "style text too long";
    for (name, open) in [
        ("comment", "/*a(*/"),
        ("string", "'a(' "),
        ("cut", r#"a(;")"x(" "#),
    ] {
        let attr = format!(
            r#"{H}<rect style="stroke-dasharray:{}{terms}"/></svg>"#,
            open.replace('"', "&quot;")
        );
        refused_fast(&format!("fn_{name}_attr"), attr, why);
        let sheet =
            format!("{H}<style>rect{{stroke-dasharray:{open}{terms}}}</style><rect/></svg>");
        refused_fast(&format!("fn_{name}_sheet"), sheet, why);
    }
    refused_fast(
        "fn_comment_before_name_attr",
        format!(r#"{H}<rect style="/*a(*/stroke-dasharray:{terms}"/></svg>"#),
        why,
    );
    // A plain body is still skipped: `rgba(…)` and `url(…)` cost nothing.
    let c = scan::check(&format!(
        r#"{H}<rect style="fill:{}"/></svg>"#,
        rep("rgba(0,0,0,.5) url(#a) ", 10_000)
    ))
    .unwrap();
    // Only the `:`, at offset 4, is an error.
    assert_eq!(c.css_rows, 4, "{c:?}");
}

/// A `{` or `}` in a comment or a string closes or opens no block for the cost of the terms after
/// it (third review of 455bb558: 120 KB of terms behind a `/*}*/` or `"}"` were accepted and took
/// the real worker 4.8–5.3 s), in a sheet's selector, value or function body and in a `style`.
#[test]
fn braces_in_comments_and_strings_hide_no_terms() {
    let terms = vec!["1"; 60_000].join(" ");
    let why = "style text too long";
    for (name, hide) in [
        ("comment_close", "/*}*/"),
        ("dq_close", r#""}""#),
        ("sq_close", "'}'"),
        ("comment_open", "/*{*/"),
        ("dq_open", r#""{""#),
    ] {
        let sheets = [
            format!("rect{hide}{{stroke-dasharray:{terms}}}"),
            format!("rect{{{hide}stroke-dasharray:{terms}}}"),
            format!("rect{{stroke-dasharray:{hide} {terms}}}"),
            format!("rect{{stroke-dasharray:a({hide} {terms})}}"),
        ];
        for (k, css) in sheets.iter().enumerate() {
            refused_fast(
                &format!("brace_{name}_sheet{k}"),
                format!("{H}<style>{css}</style><rect/></svg>"),
                why,
            );
        }
        let hide = hide.replace('"', "&quot;");
        for (k, v) in [
            format!("{hide}stroke-dasharray:{terms}"),
            format!("stroke-dasharray:{hide} {terms}"),
            format!("stroke-dasharray:a({hide} {terms})"),
        ]
        .iter()
        .enumerate()
        {
            refused_fast(
                &format!("brace_{name}_attr{k}"),
                format!(r#"{H}<rect style="{v}"/></svg>"#),
                why,
            );
        }
    }
}

/// simplecss's column count walks back only to the last newline and its row count is a fast
/// forward loop, so a pretty-printed sheet is cheap (follow-up review of 6b3cffbb, 3:
/// `ill_stroked_pretty_2400` parses in 169 ms and was refused).
#[test]
fn pretty_printed_exports_are_cheap() {
    let rule = |i: usize| {
        format!(
            "\n      .cls-{i} {{\n        fill: none;\n        stroke: #{:06x};\n        stroke-miterlimit: 10;\n        stroke-width: 0.{}px;\n      }}",
            (i * 997) & 0xff_ffff,
            i % 9 + 1
        )
    };
    let rules: String = (0..2400).map(rule).collect();
    let c = scan::check(&format!("{H}<defs><style>{rules}</style></defs></svg>")).unwrap();
    assert!(
        c.css_scan < scan::MAX_CSS_SCAN / 3,
        "ill_stroked_pretty_2400: {c:?}"
    );
}

/// A large Inkscape-like map: 200,000 paths of 10 attributes is 2,000,000 `=` (optional item of
/// the follow-up review of 6b3cffbb).
#[test]
fn a_large_map_is_under_the_equals_bound() {
    let path = r##"<path id="p" class="c" d="M0 0h1" fill="#000" stroke="none" opacity="1" data-a="1" data-b="2" data-c="3" data-d="4"/>"##;
    let r = scan::check(&format!("{H}{}</svg>", rep(path, 200_000)));
    let c = r.unwrap();
    assert_eq!(c.elements, 200_001);
}
