//! Linear-time validation of `ui.keymaps[].extends` graphs (first-class spec §5.5, §6.4):
//! detects cycles (`keymapExtendsCycle`) and enforces the inheritance depth cap
//! ([`MAX_KEYMAP_EXTENDS_DEPTH`], `keymapExtendsDepth`) in a single iterative DFS pass with
//! white/grey/black colouring and memoisation.

use std::collections::BTreeMap;

use super::super::Invalid;
use crate::content_ref::{ContentRef, is_content_name};
use crate::manifest::Manifest;
use crate::manifest::ui::keys::{Keymap, MAX_KEYMAP_EXTENDS_DEPTH};

const UI: &str = "/contributes/ui";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Color {
    White,
    Grey,
    Black,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum NodeInfo {
    /// On a cycle within the pack's own keymaps.
    InCycle,
    /// Leads into a cycle after `hops` edges (not itself a member of the cycle).
    LeadsToCycle(usize),
    /// Acyclic `extends` chain of length `depth` (0 when `extends` is absent; +1 for a leaf
    /// extending `"default"` or a foreign keymap outside the pack).
    Acyclic(usize),
}

/// Checks local `extends` chains in one O(n) iterative DFS pass (white/grey/black colouring with
/// memoisation): refuses self-extension, cycles (`keymapExtendsCycle`), and chains deeper than
/// [`MAX_KEYMAP_EXTENDS_DEPTH`] (`keymapExtendsDepth`).
pub(super) fn check(m: &Manifest, keymaps: &[Keymap], out: &mut Vec<Invalid>) {
    let n = keymaps.len();
    let mut own: BTreeMap<&str, usize> = BTreeMap::new();
    for (i, km) in keymaps.iter().enumerate() {
        if is_content_name(&km.name) {
            own.entry(km.name.as_str()).or_insert(i);
        }
    }
    // Bare `"default"` always refers to the host's built-in default keymap, never a pack's own.
    let targets: Vec<Option<usize>> = keymaps
        .iter()
        .map(|km| {
            let ext = km.extends.as_deref()?;
            if ext.starts_with('@') {
                ContentRef::parse(ext)
                    .ok()
                    .filter(|cr| cr.id == m.id)
                    .and_then(|cr| own.get(cr.name.as_str()).copied())
            } else if ext != "default" {
                own.get(ext).copied()
            } else {
                None
            }
        })
        .collect();

    let mut color = vec![Color::White; n];
    let mut pos: Vec<Option<usize>> = vec![None; n];
    let mut info = vec![NodeInfo::Acyclic(0); n];
    let mut path = Vec::new();

    for start in 0..n {
        if color[start] != Color::White {
            continue;
        }
        let mut cur = start;
        loop {
            match color[cur] {
                Color::White => {
                    color[cur] = Color::Grey;
                    pos[cur] = Some(path.len());
                    path.push(cur);
                    if let Some(next) = targets[cur] {
                        cur = next;
                    } else {
                        let mut d = usize::from(keymaps[cur].extends.is_some());
                        if let Some(leaf) = path.pop() {
                            info[leaf] = NodeInfo::Acyclic(d);
                            color[leaf] = Color::Black;
                            pos[leaf] = None;
                        }
                        while let Some(node) = path.pop() {
                            d += 1;
                            info[node] = NodeInfo::Acyclic(d);
                            color[node] = Color::Black;
                            pos[node] = None;
                        }
                        break;
                    }
                }
                Color::Grey => {
                    let cycle_start = pos[cur].expect("grey node is on path");
                    for &node in &path[cycle_start..] {
                        info[node] = NodeInfo::InCycle;
                        color[node] = Color::Black;
                        pos[node] = None;
                    }
                    for (dist, &node) in path[..cycle_start].iter().rev().enumerate() {
                        info[node] = NodeInfo::LeadsToCycle(dist + 1);
                        color[node] = Color::Black;
                        pos[node] = None;
                    }
                    path.clear();
                    break;
                }
                Color::Black => {
                    match info[cur] {
                        NodeInfo::Acyclic(mut d) => {
                            while let Some(node) = path.pop() {
                                d += 1;
                                info[node] = NodeInfo::Acyclic(d);
                                color[node] = Color::Black;
                                pos[node] = None;
                            }
                        }
                        NodeInfo::InCycle => {
                            let mut dist = 0;
                            while let Some(node) = path.pop() {
                                dist += 1;
                                info[node] = NodeInfo::LeadsToCycle(dist);
                                color[node] = Color::Black;
                                pos[node] = None;
                            }
                        }
                        NodeInfo::LeadsToCycle(mut dist) => {
                            while let Some(node) = path.pop() {
                                dist += 1;
                                info[node] = NodeInfo::LeadsToCycle(dist);
                                color[node] = Color::Black;
                                pos[node] = None;
                            }
                        }
                    }
                    break;
                }
            }
        }
    }

    for (i, km) in keymaps.iter().enumerate() {
        let Some(ext) = km.extends.as_deref() else {
            continue;
        };
        match info[i] {
            NodeInfo::InCycle => out.push(
                Invalid::manifest(
                    &format!("{UI}/keymaps/{i}/extends"),
                    "keymapExtendsCycle",
                    format!("keymap {} extends itself in a cycle via {ext}", km.name),
                )
                .with("extends", ext),
            ),
            NodeInfo::Acyclic(depth) | NodeInfo::LeadsToCycle(depth)
                if depth > MAX_KEYMAP_EXTENDS_DEPTH =>
            {
                out.push(
                    Invalid::manifest(
                        &format!("{UI}/keymaps/{i}/extends"),
                        "keymapExtendsDepth",
                        format!(
                            "keymap {} extends chain depth {depth} exceeds maximum {MAX_KEYMAP_EXTENDS_DEPTH}",
                            km.name
                        ),
                    )
                    .with("extends", ext)
                    .with("depth", depth)
                    .with("max", MAX_KEYMAP_EXTENDS_DEPTH),
                );
            }
            NodeInfo::Acyclic(_) | NodeInfo::LeadsToCycle(_) => {}
        }
    }
}
