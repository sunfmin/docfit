//! Decides `local_ref`: the refs to the local tracker in a repo's text files,
//! by the rule `docfit help local-refs` states (or, while `docfit.toml` still
//! has [`KEY`], by the names it lists, as docfit 0.1.3 did), against the count
//! the baseline holds each file at, which only shrinks. Pure: the files'
//! texts, the rule and the baseline arrive as arguments.

use crate::budget::{Baseline, Held, Hold};
use crate::documents::{CONFIG, Refusal};
use crate::tasks::Debt;
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// The key of `docfit.toml`, from docfit 0.1.3, that lists the names whose
/// `<name>#<digits>` cites the local tracker. While it is there the refs are
/// counted by it; `docfit ratchet --local-refs` deletes it.
pub(crate) const KEY: &str = "local_issue_refs";

/// The key of `docfit.toml` that lists the names whose `<name>#<digits>` is
/// no ref: names that are not trackers in this repo (`closure`).
pub(crate) const NOT: &str = "not_issue_refs";

/// How refs are told: by the names [`KEY`] lists (docfit 0.1.3's), or as
/// every name but those [`NOT`] lists.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Rule {
    Listed(Vec<String>),
    Unlisted(Vec<String>),
}

/// The rule `table`, `docfit.toml` read, gives: by [`KEY`]'s names when it
/// has one, else every name but [`NOT`]'s; a refusal for each of them that is
/// not a list of names its grammar allows.
pub(crate) fn read(table: &toml::Table) -> Result<Rule, Vec<Refusal>> {
    let mut refusals = Vec::new();
    let mut names = |key: &str, ok: fn(&str) -> bool, what: &str| {
        let value = table.get(key)?;
        let names = value.clone().try_into::<Vec<String>>().ok();
        let names = names.filter(|n| n.iter().all(|name| ok(name)));
        if names.is_none() {
            refusals.push(Refusal {
                fault: format!("`{key}` = `{value}` is not a list of names"),
                fix: format!(
                    "write `{key} = [\"<name>\", ...]` in {CONFIG}, before its first table: each {what}"
                ),
            });
        }
        names
    };
    let listed = names(
        KEY,
        |n| !n.is_empty() && n.chars().all(named),
        "a name whose `<name>#<digits>` cites the local tracker, of letters, digits, `-`, `_` and `.`",
    );
    let not = names(
        NOT,
        is_name,
        "a name whose `<name>#<digits>` is no ref to a tracker, `[a-z][a-z0-9_-]*`",
    );
    if !refusals.is_empty() {
        return Err(refusals);
    }
    Ok(match listed {
        Some(listed) => Rule::Listed(listed),
        None => Rule::Unlisted(not.unwrap_or_default()),
    })
}

/// A char a listed name is made of: a ref's name runs back over these.
fn named(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')
}

/// A char a name the rule reads is made of, after its first letter.
fn unlisted(c: char) -> bool {
    c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '_')
}

/// Whether `name` is one the rule reads: `[a-z][a-z0-9_-]*`.
fn is_name(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_lowercase()) && name.chars().all(unlisted)
}

/// One local ref: the line (from 1) it is on, and the ref as written.
#[derive(Debug, PartialEq, Serialize)]
pub(crate) struct Ref {
    pub(crate) line: usize,
    #[serde(rename = "ref")]
    pub(crate) text: String,
}

/// Where the name of the ref whose `#` is at `i` in `line` starts, by `rule`;
/// `None` when it is no ref's name.
fn name_at(line: &str, i: usize, rule: &Rule) -> Option<usize> {
    match rule {
        Rule::Listed(names) => {
            let start = line[..i].trim_end_matches(named).len();
            let listed = names.iter().any(|name| *name == line[start..i]);
            (listed && !line[..start].ends_with('/')).then_some(start)
        }
        Rule::Unlisted(not) => {
            let start = line[..i].trim_end_matches(unlisted).len();
            let name = &line[start..i];
            let before = line[..start].chars().next_back();
            let run_on = before.is_some_and(|c| c.is_alphanumeric() || "/.:{".contains(c));
            (is_name(name) && !run_on && !not.iter().any(|n| n == name)).then_some(start)
        }
    }
}

/// Whether byte `i` of `line` is inside a double-quoted string literal: after
/// an odd count of unescaped `"` (a `\\` escapes the char after it).
fn quoted(line: &str, i: usize) -> bool {
    let (mut inside, mut escaped) = (false, false);
    for c in line[..i].chars() {
        match (escaped, c) {
            (true, _) => escaped = false,
            (false, '\\') => escaped = true,
            (false, '"') => inside = !inside,
            _ => {}
        }
    }
    inside
}

/// The local refs in `text`, the text of `file`, in order: `<name>#<digits>`,
/// not run on by a letter, digit or `_` after it, not in a URL (a word with
/// `://`), and, in a file that is not Markdown (`.md`), not inside a
/// double-quoted string literal on its line (`quoted`): that is test data.
/// By the rule (`Unlisted`), `<name>` is `[a-z][a-z0-9_-]*`, not one it
/// lists, and not after a letter, a digit, `/` (an owner's,
/// `sunfmin/lore#25`), `.` (`a.md#3`), `:` or `{` (`{closure#0}`). By a list
/// (`Listed`), `<name>` is one it lists, not run on by a name's char before
/// it, and not after a `/`.
pub(crate) fn find(file: &str, text: &str, rule: &Rule) -> Vec<Ref> {
    let code = !file.ends_with(".md");
    let mut out = Vec::new();
    for (n, line) in text.lines().enumerate() {
        for (i, _) in line.match_indices('#') {
            let digits = line[i + 1..].len()
                - line[i + 1..]
                    .trim_start_matches(|c: char| c.is_ascii_digit())
                    .len();
            let end = i + 1 + digits;
            if digits == 0
                || line[end..].starts_with(|c: char| c.is_alphanumeric() || c == '_')
                || (code && quoted(line, i))
            {
                continue;
            }
            let Some(start) = name_at(line, i, rule) else {
                continue;
            };
            let word = line[..start]
                .rsplit(|c: char| c.is_whitespace() || "(<[\"'`".contains(c))
                .next()
                .unwrap_or("");
            if !word.contains("://") {
                out.push(Ref {
                    line: n + 1,
                    text: line[start..end].to_string(),
                });
            }
        }
    }
    out
}

/// Each file with a local ref, with its refs in order.
pub(crate) type Found = BTreeMap<String, Vec<Ref>>;

/// The count `held` holds its file's refs at; 0 when it holds none.
fn count(held: &Held) -> usize {
    match held {
        Held::Over(h) => h.local_refs,
        Held::Rehome(r) => r.local_refs,
    }
    .unwrap_or(0)
}

/// The count `baseline` holds `file`'s refs at; 0 when it holds none.
fn held(baseline: &Baseline, file: &str) -> usize {
    baseline.get(file).map_or(0, count)
}

/// `next` holding `file`'s refs at `count`, beside what else it holds it at.
fn hold(next: &mut Baseline, file: &str, count: usize) {
    let entry = next
        .entry(file.to_string())
        .or_insert_with(|| Held::Over(Hold::default()));
    match entry {
        Held::Over(h) => h.local_refs = Some(count),
        Held::Rehome(r) => r.local_refs = Some(count),
    }
}

/// The lines (from 1) the change adds to each file, against its target: what
/// `git diff` of the target shows added.
pub(crate) type Added = BTreeMap<String, BTreeSet<usize>>;

/// The files of `found` with more refs than `baseline` holds each at: the
/// ones `check` faults, whose added lines it needs.
pub(crate) fn over<'a>(found: &'a Found, baseline: Option<&Baseline>) -> Vec<&'a str> {
    found
        .iter()
        .filter(|(file, refs)| refs.len() > baseline.map_or(0, |b| held(b, file)))
        .map(|(file, _)| file.as_str())
        .collect()
}

/// The `local_ref` faults of `found`: each file with more refs than
/// `baseline` holds it at, naming the refs on the lines the change adds
/// (`added`), or, when none is told apart that way (no target, `None`, or no
/// added line holds one), every ref in the file.
pub(crate) fn check(
    found: &Found,
    baseline: Option<&Baseline>,
    added: Option<&Added>,
) -> Vec<Value> {
    let mut faults = Vec::new();
    for file in over(found, baseline) {
        let refs = &found[file];
        let limit = baseline.map_or(0, |b| held(b, file));
        let lines = added.and_then(|a| a.get(file));
        let new: Vec<&Ref> = refs
            .iter()
            .filter(|r| lines.is_some_and(|l| l.contains(&r.line)))
            .collect();
        let told = !new.is_empty();
        let named = if told { new } else { refs.iter().collect() };
        let list = named
            .iter()
            .map(|r| format!("`{}` at line {}", r.text, r.line))
            .collect::<Vec<_>>()
            .join(", ");
        let what = "replace it with what it points at: the person's words with who, date and where; or the command and the number it printed; or delete it. Not a tracker? `docfit help local-refs`";
        let fix = if told {
            let (cite, each) = match named.len() {
                1 => ("cites", ""),
                _ => ("each cite", "for each, "),
            };
            format!(
                "{list} of `{file}`, added by the change, {cite} the local tracker, which only this host can open: {each}{what}"
            )
        } else {
            format!(
                "`{file}` holds {} local tracker refs, over the {limit} it is held at, and which of them the change added is not told (no target to diff against, or no added line holds one): {list}. Find the ones it added (`git diff`); for each, {what}",
                refs.len()
            )
        };
        faults.push(json!({
            "file": file, "fault": "local_ref", "refs": named,
            "size": refs.len(), "limit": limit, "fix": fix,
        }));
    }
    faults
}

/// `next` (the baseline the budgets ratchet to) holding each file's refs:
/// with no baseline yet (`held` `None`), at its count now; after that, at the
/// smaller of what `held` holds and its count now, dropped at 0, and never
/// added.
pub(crate) fn ratchet(found: &Found, held: Option<&Baseline>, next: &mut Baseline) {
    for (file, refs) in found {
        let count = held.map_or(refs.len(), |h| self::held(h, file).min(refs.len()));
        if count > 0 {
            hold(next, file, count);
        }
    }
}

/// The `local-refs` debt: the registered documents (`documents`) whose refs
/// `baseline` holds, with every ref and its line. A document that `owes`
/// another debt is a debt of its own, paid in its own task; every other one
/// is in one debt, all of them. A file no kind registers is no debt: its
/// count stays held, `check` keeps it from growing, and `ratchet` lowers it
/// once a change drops a ref.
pub(crate) fn debt<'a>(
    found: &'a Found,
    baseline: &Baseline,
    documents: impl Fn(&str) -> bool,
    owes: impl Fn(&str) -> bool,
) -> Vec<Debt<'a>> {
    let (own, alone): (Vec<_>, Vec<_>) = found
        .iter()
        .filter(|(file, _)| documents(file))
        .filter_map(|(file, refs)| {
            Some((
                file.as_str(),
                refs,
                Some(held(baseline, file)).filter(|h| *h > 0)?,
            ))
        })
        .partition(|(file, ..)| owes(file));
    let alone = Some(alone).filter(|a| !a.is_empty());
    own.into_iter()
        .map(|d| vec![d])
        .chain(alone)
        .map(owed)
        .collect()
}

/// One `local-refs` debt of `files`, each with its refs and the count held:
/// `evidence` keys each by its file.
fn owed<'a>(files: Vec<(&'a str, &'a Vec<Ref>, usize)>) -> Debt<'a> {
    let refs: usize = files.iter().map(|(_, refs, _)| refs.len()).sum();
    let held: usize = files.iter().map(|(.., held)| held).sum();
    let named: Vec<_> = files.iter().map(|(file, ..)| format!("`{file}`")).collect();
    let cite = if files.len() == 1 { "cites" } else { "cite" };
    Debt {
        summary: format!(
            "{} {cite} the local tracker {refs} times, held at {held}: replace each ref with what it points at, or delete it",
            named.join(", ")
        ),
        evidence: json!({
            "refs": files.iter().map(|(file, refs, _)| (*file, refs)).collect::<BTreeMap<_, _>>(),
            "held": files.iter().map(|(file, _, held)| (*file, held)).collect::<BTreeMap<_, _>>(),
        }),
        files: files.into_iter().map(|(file, ..)| file).collect(),
    }
}

/// Whether `baseline` holds any file's refs: a repo whose baseline holds none
/// has not adopted the check yet.
pub(crate) fn adopted(baseline: &Baseline) -> bool {
    baseline.values().any(|h| count(h) > 0)
}

// The tests' inputs are the detector's test data, its refs in string literals, which it reads as none.
#[cfg(test)]
mod tests;
