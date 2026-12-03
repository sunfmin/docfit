//! Decides `docfit next`'s `hot-file` tasks: a registered document changed in
//! more than a share of the last commits of HEAD's first-parent history,
//! counted only after the newest of them that shrank it, so the task that cut
//! it cools it.
//! Being hot is a signal, not a fault, so `docfit check` never reads it. Pure:
//! the history and the documents measured arrive as arguments.

use crate::budget::Measured;
use crate::documents::{CONFIG, Refusal};
use crate::tasks::Debt;
use serde_json::json;

/// The key of `docfit.toml` that sets [`Hot`].
pub(crate) const KEY: &str = "hot";
/// How many of a hot file's last changes a task shows.
pub(crate) const SHOWN: usize = 10;

/// When a document is hot: changed in more than `share` of the last `window`
/// first-parent commits.
#[derive(Debug, Clone, Copy, PartialEq, serde::Deserialize)]
#[serde(deny_unknown_fields, default)]
pub(crate) struct Hot {
    pub(crate) window: usize,
    pub(crate) share: f64,
}

impl Default for Hot {
    fn default() -> Hot {
        Hot {
            window: 100,
            share: 0.25,
        }
    }
}

/// The default as `docfit.toml` writes it, for the manual.
pub(crate) fn shown() -> String {
    let Hot { window, share } = Hot::default();
    format!("{KEY} = {{ window = {window}, share = {share} }}")
}

/// `hot = { window = <n>, share = <x> }` read; [`Hot::default`] without it.
pub(crate) fn read(value: Option<&toml::Value>) -> Result<Hot, Refusal> {
    let Some(value) = value else {
        return Ok(Hot::default());
    };
    let hot = value.clone().try_into::<Hot>().ok();
    hot.filter(|h| h.window > 0 && h.share > 0.0 && h.share < 1.0)
        .ok_or_else(|| Refusal {
            fault: format!("`{KEY}` = `{value}` is not when a document is hot"),
            fix: format!(
                "write `{}` in {CONFIG}, before its first table: `window` the last first-parent commits read, at least 1, and `share` of them a document changes in to be hot, between 0 and 1",
                shown()
            ),
        })
}

/// One first-parent commit: its short hash, its subject, the files it
/// changed against its first parent, and those of them it left with fewer
/// bytes than its first parent held.
#[derive(Debug, PartialEq)]
pub(crate) struct Commit {
    pub(crate) commit: String,
    pub(crate) subject: String,
    pub(crate) files: Vec<String>,
    pub(crate) shrank: Vec<String>,
}

/// Each of `docs` changed in more than `hot.share` of `hot.window` commits of
/// `history` (newest first, at most `hot.window` of them), in path order,
/// counting only the commits after the newest that shrank it. The share is
/// of the window, so a young repo's few commits, or the few since a shrink,
/// make nothing hot.
pub(crate) fn debt<'a>(docs: &[Measured<'a>], history: &[Commit], hot: Hot) -> Vec<Debt<'a>> {
    let history = &history[..history.len().min(hot.window)];
    let mut out = Vec::new();
    for doc in docs {
        let shrink = history
            .iter()
            .position(|c| c.shrank.iter().any(|f| f == doc.file));
        let changes: Vec<&Commit> = history[..shrink.unwrap_or(history.len())]
            .iter()
            .filter(|c| c.files.iter().any(|f| f == doc.file))
            .collect();
        if changes.len() as f64 <= hot.share * hot.window as f64 {
            continue;
        }
        let shown: Vec<_> = changes
            .iter()
            .take(SHOWN)
            .map(|c| json!({ "commit": c.commit, "subject": c.subject }))
            .collect();
        let since = shrink.map(|i| &history[i].commit);
        let after = since.map_or(String::new(), |c| format!(", after {c} shrank it"));
        out.push(Debt {
            files: vec![doc.file],
            summary: format!(
                "`{}` changed in {} of the last {} first-parent commits{after}, more than {}: move what the changes added to its homes, so the next change need not touch it",
                doc.file,
                changes.len(),
                hot.window,
                hot.share
            ),
            evidence: json!({
                "share": changes.len() as f64 / hot.window as f64,
                "changed": changes.len(),
                "window": hot.window,
                "since": since,
                "commits": shown,
                "size": doc.size,
                "budget": doc.budget,
            }),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::budget::Size;

    fn doc(file: &str) -> Measured<'_> {
        let size = Size {
            bytes: 1,
            paragraph: 1,
        };
        Measured {
            file,
            budget: size,
            size,
            at: 1,
            broken: Vec::new(),
        }
    }

    /// `n` commits, newest first, the `i`th changing `A.md` when `a(i)`.
    fn history(n: usize, a: impl Fn(usize) -> bool) -> Vec<Commit> {
        shrunk(n, a, |_| false)
    }

    /// As [`history`], the `i`th also shrinking `A.md` when `s(i)`.
    fn shrunk(n: usize, a: impl Fn(usize) -> bool, s: impl Fn(usize) -> bool) -> Vec<Commit> {
        (0..n)
            .map(|i| Commit {
                commit: format!("c{i}"),
                subject: format!("change {i}"),
                files: if a(i) || s(i) {
                    vec!["A.md".into()]
                } else {
                    vec![]
                },
                shrank: if s(i) { vec!["A.md".into()] } else { vec![] },
            })
            .collect()
    }

    #[test]
    fn the_count_starts_after_the_newest_commit_that_shrank_the_document() {
        let docs = [doc("A.md")];
        // 40 changes, the 30 newest after c40 shrank it (hot today), then c5
        // shrinks it (a paid task) and 5 more change it: 5 counted, not hot.
        let before = |i: usize| (6..36).contains(&i) || (41..50).contains(&i);
        let paid = shrunk(100, |i| i < 5 || before(i), |i| i == 5 || i == 40);
        assert_eq!(debt(&docs, &paid, Hot::default()), vec![]);
        // 26 changes after c26 shrank it: hot again, counted from it.
        let again = shrunk(100, |i| i < 26 || (27..41).contains(&i), |i| i == 26);
        let hot = debt(&docs, &again, Hot::default());
        assert_eq!(hot[0].evidence["changed"], 26);
        assert_eq!(hot[0].evidence["share"], 0.26);
        assert_eq!(hot[0].evidence["window"], 100);
        assert_eq!(hot[0].evidence["since"], "c26");
        // A shrink of another document is not this one's.
        let other: Vec<Commit> = history(100, |i| i < 26)
            .into_iter()
            .map(|mut c| {
                c.shrank = vec!["B.md".into()];
                c
            })
            .collect();
        assert_eq!(
            debt(&docs, &other, Hot::default())[0].evidence["since"],
            json!(null)
        );
    }

    #[test]
    fn a_shrink_past_the_window_is_not_read() {
        let docs = [doc("A.md")];
        let old = shrunk(120, |i| i < 26, |i| i == 110);
        let hot = debt(&docs, &old, Hot::default());
        assert_eq!(hot[0].evidence["changed"], 26);
        assert_eq!(hot[0].evidence["since"], json!(null));
    }

    #[test]
    fn a_document_is_hot_past_the_share_of_the_window_not_at_it() {
        let docs = [doc("A.md")];
        let at = history(100, |i| i < 25);
        assert_eq!(debt(&docs, &at, Hot::default()), vec![]);
        let past = history(100, |i| i < 26);
        let hot = debt(&docs, &past, Hot::default());
        assert_eq!(hot[0].evidence["changed"], 26);
        assert_eq!(hot[0].evidence["share"], 0.26);
        assert_eq!(hot[0].evidence["since"], json!(null));
        let commits = hot[0].evidence["commits"].as_array().unwrap();
        assert_eq!(commits.len(), SHOWN);
        assert_eq!(commits[0], json!({ "commit": "c0", "subject": "change 0" }));
    }

    #[test]
    fn the_share_is_of_the_window_and_only_the_window_is_read() {
        let docs = [doc("A.md")];
        // 4 of 4 commits: a young repo, nothing hot.
        assert_eq!(debt(&docs, &history(4, |_| true), Hot::default()), vec![]);
        // Every change past the window is not read.
        let old = history(200, |i| i >= 100);
        assert_eq!(debt(&docs, &old, Hot::default()), vec![]);
        let small = Hot {
            window: 4,
            share: 0.5,
        };
        assert_eq!(debt(&docs, &history(4, |i| i < 3), small).len(), 1);
    }

    #[test]
    fn hot_reads_either_number_and_refuses_one_out_of_range() {
        let value = |s: &str| s.parse::<toml::Table>().unwrap()["hot"].clone();
        assert_eq!(read(None).ok(), Some(Hot::default()));
        let share = read(Some(&value("hot = { share = 0.1 }"))).ok().unwrap();
        assert_eq!((share.window, share.share), (100, 0.1));
        for bad in [
            "hot = { share = 1.5 }",
            "hot = { share = 1.0 }",
            "hot = { share = 0.0 }",
            "hot = { window = 0 }",
            "hot = { windows = 9 }",
            "hot = 3",
        ] {
            let refused = read(Some(&value(bad))).unwrap_err();
            assert!(refused.fix.contains("window = 100"), "{bad}");
        }
    }
}
