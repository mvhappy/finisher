//! The inherited-paint edges of the reference graph (6D Task 14 re-review N1; see `graph.rs`).

use std::collections::HashMap;

use super::{BOTTOM, Edge, Graph, NONE, Own, REFERENCE_COST, TEXT, UNPAINTED, mark_flags};

/// The inherited-paint edges (see the module doc): from each referenced element to a node
/// standing for the paint its nearest ancestor that sets the property names, and from there
/// through `inherit` to the next.
pub(super) fn inherit(g: &mut Graph, elements: &[usvg::roxmltree::Node]) {
    let idx = |node: usvg::roxmltree::Node| node.id().get_usize();
    let n = g.edges.len();
    // The nearest ancestor-or-self that sets each property.
    let mut up = vec![[NONE; 5]; n];
    for e in elements {
        let i = idx(*e);
        let from = e.parent_element().map_or([NONE; 5], |p| up[idx(p)]);
        for p in 0..5 {
            up[i][p] = if g.sets[i] & (1 << p) != 0 {
                i as u32
            } else {
                from[p]
            };
        }
    }
    let parent: Vec<u32> = {
        let mut v = vec![NONE; n];
        for e in elements {
            v[idx(*e)] = e.parent_element().map_or(NONE, |p| idx(p) as u32);
        }
        v
    };
    let inherits = |g: &Graph, a: usize, p: usize| g.sets[a] & (1 << (p + 8)) != 0;
    let above = |a: usize, p: usize| match parent[a] {
        NONE => NONE,
        q => up[q as usize][p],
    };
    let targets: Vec<usize> = elements
        .iter()
        .filter(|t| g.target[idx(**t)] && !UNPAINTED.contains(&t.tag_name().name()))
        .map(|t| idx(*t))
        .collect();
    let mut nodes: HashMap<(usize, usize), Option<usize>> = HashMap::new();
    for t in targets {
        for p in 0..5 {
            let start = match up[t][p] {
                s if s as usize == t && inherits(g, t, p) => above(t, p),
                s if s as usize == t => NONE,
                s => s,
            };
            if start == NONE {
                continue;
            }
            // The chain of ancestors that set the property, through `inherit`, top first.
            let mut chain = vec![start as usize];
            while let Some(&a) = chain.last() {
                if nodes.contains_key(&(a, p)) || !inherits(g, a, p) {
                    break;
                }
                match above(a, p) {
                    NONE => break,
                    b => chain.push(b as usize),
                }
            }
            for &a in chain.iter().rev() {
                if nodes.contains_key(&(a, p)) {
                    continue;
                }
                let next = match above(a, p) {
                    b if b != NONE && inherits(g, a, p) => {
                        nodes.get(&(b as usize, p)).copied().flatten()
                    }
                    _ => None,
                };
                let urls = g.paint.get(&(a, p as u8)).cloned().unwrap_or_default();
                let v = (!urls.is_empty() || next.is_some()).then(|| {
                    let v = g.edges.len();
                    g.edges.push(Vec::new());
                    g.own.push(Own::default());
                    g.target.push(false);
                    for id in urls {
                        g.refer(v, id, REFERENCE_COST, TEXT);
                    }
                    if let Some(next) = next {
                        g.edges[v].push(Edge {
                            to: next as u32,
                            hop: 0,
                            flags: TEXT,
                        });
                    }
                    v
                });
                nodes.insert((a, p), v);
            }
            if let Some(v) = nodes[&(start as usize, p)] {
                g.edges[t].push(Edge {
                    to: v as u32,
                    hop: 0,
                    flags: BOTTOM | TEXT | mark_flags(1 << p),
                });
            }
        }
    }
}
