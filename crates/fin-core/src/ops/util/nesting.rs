//! The nesting graph of a project's timelines (plan 6D Task 6, 4C Decision 48): an edge
//! `host → target` for every nested item on a track of `host` that shows `target`, on any
//! track kind (eval walks nested audio too). An edit that adds an edge (`item.insert`, and the
//! restores that put nested items back: `item.restore`, `track.restore`, `timeline.restore`)
//! must keep the graph acyclic and every chain at most [`MAX_NESTING`] timelines long (the
//! root counted), the bound eval walks with (`NESTED_CYCLE` either way, structural: eval
//! cannot show what breaks either rule).

use std::collections::{BTreeMap, BTreeSet};

use crate::error::CoreError;
use crate::eval::{MAX_NESTING, nested_cycle};
use crate::model::{ItemBody, Project};

/// Each timeline's nested targets, and the reverse.
struct Graph<'a> {
    down: BTreeMap<&'a str, BTreeSet<&'a str>>,
    up: BTreeMap<&'a str, BTreeSet<&'a str>>,
}

impl<'a> Graph<'a> {
    fn of(project: &'a Project) -> Self {
        let mut g = Graph {
            down: BTreeMap::new(),
            up: BTreeMap::new(),
        };
        for tl in &project.timelines {
            for it in tl.tracks.iter().flat_map(|t| t.items.iter()) {
                if let ItemBody::Nested { timeline, .. } = &it.body {
                    g.down.entry(&tl.id).or_default().insert(timeline);
                    g.up.entry(timeline).or_default().insert(&tl.id);
                }
            }
        }
        g
    }
}

/// The most timelines a chain from `from` along `edges` holds (`from` counted). `path` is the
/// chain walked so far (its first entry the host of the edge being checked): meeting a timeline
/// on it is a cycle; growing it past [`MAX_NESTING`] is too deep.
fn longest<'a>(
    edges: &BTreeMap<&'a str, BTreeSet<&'a str>>,
    from: &'a str,
    path: &mut Vec<&'a str>,
    memo: &mut BTreeMap<&'a str, usize>,
) -> Result<usize, CoreError> {
    if path.contains(&from) || path.len() >= MAX_NESTING {
        return Err(nested_cycle(path, from));
    }
    if let Some(n) = memo.get(from) {
        return Ok(*n);
    }
    path.push(from);
    let mut most = 0;
    for next in edges.get(from).into_iter().flatten() {
        most = most.max(longest(edges, next, path, memo)?);
    }
    path.pop();
    memo.insert(from, most + 1);
    Ok(most + 1)
}

/// `NESTED_CYCLE` when a nested item on `host` that shows `target` would make `host` reach
/// itself, or a chain of more than [`MAX_NESTING`] timelines. The same answer whether or not
/// the project already holds that edge (in an acyclic graph it changes neither what reaches
/// `host` nor what `target` reaches).
pub(crate) fn check_nesting(project: &Project, host: &str, target: &str) -> Result<(), CoreError> {
    let g = Graph::of(project);
    // What `target` reaches, `host` first on the path: meeting it again is the cycle.
    let mut path = vec![host];
    let below = longest(&g.down, target, &mut path, &mut BTreeMap::new())?;
    let above = longest(&g.up, host, &mut Vec::new(), &mut BTreeMap::new())?;
    if above + below > MAX_NESTING {
        return Err(too_deep(host, target, above + below));
    }
    Ok(())
}

/// A chain of more than [`MAX_NESTING`] timelines (no cycle): its own fix, the chain in details.
fn too_deep(host: &str, target: &str, depth: usize) -> CoreError {
    CoreError::new(
        "NESTED_CYCLE",
        format!("timelines nest more than {MAX_NESTING} deep (the root counted)"),
    )
    .with_details(serde_json::json!({
        "timelines": [host, target],
        "depth": depth,
        "maxDepth": MAX_NESTING,
    }))
    .with_fix(format!(
        "nest fewer levels; at most {MAX_NESTING} timelines"
    ))
}
