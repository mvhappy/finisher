//! A unified text diff of one file (8J Task 14), for the plan's `agentContent.diff`: what a
//! person reads before approving a changed role, saved prompt or skill. No dependency: the files
//! are small (a few hundred KiB at most), the output is read by people and compared by no tool.

/// Lines of context around a change.
const CONTEXT: usize = 3;
/// The largest differing middle (lines of old × lines of new) aligned by the longest common
/// subsequence; a bigger rewrite is shown as every old line removed and every new line added,
/// which is complete if not minimal.
const MAX_CELLS: usize = 4_000_000;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Op {
    Keep,
    Del,
    Add,
}

/// `text` as lines, keeping a `\r` (a line-ending change is a change) and ignoring only the
/// final newline.
fn lines(text: &str) -> Vec<&str> {
    let mut v: Vec<&str> = text.split('\n').collect();
    if v.last() == Some(&"") {
        v.pop();
    }
    v
}

/// The edit script from `a` to `b`: one `Op` per line of the merged sequence.
fn script<'a>(a: &[&'a str], b: &[&'a str]) -> Vec<(Op, &'a str)> {
    let pre = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let suf = a[pre..]
        .iter()
        .rev()
        .zip(b[pre..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let (ma, mb) = (&a[pre..a.len() - suf], &b[pre..b.len() - suf]);
    let mut out: Vec<(Op, &str)> = a[..pre].iter().map(|l| (Op::Keep, *l)).collect();
    if ma.len().saturating_mul(mb.len()) > MAX_CELLS {
        out.extend(ma.iter().map(|l| (Op::Del, *l)));
        out.extend(mb.iter().map(|l| (Op::Add, *l)));
    } else {
        out.extend(lcs(ma, mb));
    }
    out.extend(a[a.len() - suf..].iter().map(|l| (Op::Keep, *l)));
    out
}

/// The longest-common-subsequence alignment of `a` and `b`, deletions before additions within a
/// change.
fn lcs<'a>(a: &[&'a str], b: &[&'a str]) -> Vec<(Op, &'a str)> {
    let (n, m) = (a.len(), b.len());
    let w = m + 1;
    // `t[i * w + j]`: the common length of `a[i..]` and `b[j..]`.
    let mut t = vec![0u32; (n + 1) * w];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            t[i * w + j] = if a[i] == b[j] {
                t[(i + 1) * w + j + 1] + 1
            } else {
                t[(i + 1) * w + j].max(t[i * w + j + 1])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    let mut out = Vec::with_capacity(n + m);
    while i < n && j < m {
        if a[i] == b[j] {
            out.push((Op::Keep, a[i]));
            i += 1;
            j += 1;
        } else if t[(i + 1) * w + j] >= t[i * w + j + 1] {
            out.push((Op::Del, a[i]));
            i += 1;
        } else {
            out.push((Op::Add, b[j]));
            j += 1;
        }
    }
    out.extend(a[i..].iter().map(|l| (Op::Del, *l)));
    out.extend(b[j..].iter().map(|l| (Op::Add, *l)));
    out
}

/// The diff of one file as unified-diff text, empty when `old` and `new` are equal. `None` is a
/// file that does not exist (`/dev/null`); the headers name `path` otherwise.
pub(super) fn file_diff(path: &str, old: Option<&str>, new: Option<&str>) -> String {
    if old == new {
        return String::new();
    }
    let (a, b) = (
        old.map(lines).unwrap_or_default(),
        new.map(lines).unwrap_or_default(),
    );
    let mut out = format!(
        "--- {}\n+++ {}\n",
        if old.is_some() { path } else { "/dev/null" },
        if new.is_some() { path } else { "/dev/null" },
    );
    let ops = script(&a, &b);
    // Whether the last line lost or gained its newline, which the lines alone do not show.
    let newline =
        matches!((old, new), (Some(o), Some(n)) if o.ends_with('\n') != n.ends_with('\n'));
    if ops.iter().all(|(op, _)| *op == Op::Keep) {
        // Same lines: only the final newline differs, or an empty file appeared or went.
        out.push_str(if newline {
            NEWLINE_CHANGED
        } else {
            "@@ -0,0 +0,0 @@\n"
        });
        return out;
    }
    // Hunks: every change with `CONTEXT` lines around it, overlapping ones joined.
    let changed: Vec<usize> = (0..ops.len()).filter(|&k| ops[k].0 != Op::Keep).collect();
    let mut k = 0;
    while k < changed.len() {
        let start = changed[k].saturating_sub(CONTEXT);
        let mut end = changed[k];
        while k < changed.len() && changed[k] <= end + 2 * CONTEXT + 1 {
            end = changed[k];
            k += 1;
        }
        let end = (end + CONTEXT + 1).min(ops.len());
        hunk(&mut out, &ops, start, end);
    }
    if newline {
        out.push_str(NEWLINE_CHANGED);
    }
    out
}

const NEWLINE_CHANGED: &str = "@@ the final newline changed @@\n";

/// One `@@ -a,b +c,d @@` hunk of `ops[start..end]`.
fn hunk(out: &mut String, ops: &[(Op, &str)], start: usize, end: usize) {
    let before = ops[..start].iter().filter(|(op, _)| *op != Op::Add).count();
    let after = ops[..start].iter().filter(|(op, _)| *op != Op::Del).count();
    let slice = &ops[start..end];
    let old_n = slice.iter().filter(|(op, _)| *op != Op::Add).count();
    let new_n = slice.iter().filter(|(op, _)| *op != Op::Del).count();
    let at = |first: usize, n: usize| if n == 0 { first } else { first + 1 };
    out.push_str(&format!(
        "@@ -{},{old_n} +{},{new_n} @@\n",
        at(before, old_n),
        at(after, new_n)
    ));
    for (op, line) in slice {
        out.push(match op {
            Op::Keep => ' ',
            Op::Del => '-',
            Op::Add => '+',
        });
        out.push_str(line);
        out.push('\n');
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(tag: &str, n: usize) -> String {
        (0..n).map(|i| format!("{tag} {i}\n")).collect()
    }

    #[test]
    fn a_rewrite_too_big_to_align_removes_and_adds_every_line() {
        // 2500 × 2500 lines pass the aligner's cell cap.
        let d = file_diff("f.md", Some(&text("old", 2500)), Some(&text("new", 2500)));
        assert!(
            d.starts_with("--- f.md\n+++ f.md\n@@ -1,2500 +1,2500 @@\n-old 0\n"),
            "{}",
            &d[..80]
        );
        assert_eq!(d.lines().filter(|l| l.starts_with('-')).count(), 2501);
        assert_eq!(d.lines().filter(|l| l.starts_with('+')).count(), 2501);
    }

    #[test]
    fn separate_changes_make_separate_hunks_with_context() {
        let old: String = (0..40).map(|i| format!("l{i}\n")).collect();
        let new = old.replace("l5\n", "five\n").replace("l30\n", "thirty\n");
        let d = file_diff("f.md", Some(&old), Some(&new));
        assert_eq!(d.matches("\n@@ ").count(), 2, "{d}");
        assert!(
            d.contains("@@ -3,7 +3,7 @@\n l2\n l3\n l4\n-l5\n+five\n l6\n l7\n l8\n"),
            "{d}"
        );
        assert_eq!(file_diff("f.md", Some(&old), Some(&old)), "");
    }

    #[test]
    fn a_final_newline_change_and_an_empty_file_are_said() {
        assert!(file_diff("f", Some("a"), Some("a\n")).contains("the final newline changed"));
        // Also when other lines changed too.
        let d = file_diff("f", Some("a\nb"), Some("a\nc\n"));
        assert!(
            d.contains("-b\n+c\n") && d.ends_with("@@ the final newline changed @@\n"),
            "{d}"
        );
        assert!(
            file_diff("f", None, Some("")).starts_with("--- /dev/null\n+++ f\n@@ -0,0 +0,0 @@")
        );
    }
}
