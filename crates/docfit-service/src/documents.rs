//! Decides `docfit check`: which of a repo's tracked Markdown files
//! `docfit.toml` registers, under which kind. Pure: the files and the
//! config's text arrive as arguments.

use crate::budget::Size;
use crate::edit;
use crate::hot::{self, Hot};
use crate::kind::Kind;
use crate::refs;
use crate::repo::Adding;
use globset::{GlobBuilder, GlobMatcher};
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// The file a repo declares its documents in, at its top.
pub(crate) const CONFIG: &str = "docfit.toml";
/// The table of `docfit.toml` that maps a glob to a kind.
pub(crate) const TABLE: &str = "documents";
/// The key of `docfit.toml` that lists the globs of the repo's string catalogs.
pub(crate) const CATALOGS: &str = "catalogs";
/// The key of `docfit.toml` that lists the globs of paths that are no document.
pub(crate) const IGNORE: &str = "ignore";
/// What every repo ignores, before its own `ignore` adds to it: the fits'
/// own records.
pub(crate) const IGNORED: [&str; 2] = [".slimfit/**", ".truefit/**"];
/// The directories `docfit init` reads Markdown under as code or a test's
/// data, not a document: a path with one of these as a directory is ignored
/// from that directory down.
pub(crate) const SOURCE: [&str; 6] = [
    "src",
    "tests",
    "test",
    "fixtures",
    "testdata",
    "__fixtures__",
];

/// One fault in `docfit.toml` that stops the check, and its fix.
#[derive(serde::Serialize)]
pub(crate) struct Refusal {
    pub(crate) fault: String,
    pub(crate) fix: String,
}

/// One line of `[documents]`: its glob, its kind, and the measures of the
/// budget it sets itself.
pub(crate) struct Entry {
    matcher: GlobMatcher,
    kind: Kind,
    bytes: Option<usize>,
    paragraph: Option<usize>,
}

/// `docfit.toml`, read: its entries, the globs of its string catalogs, the
/// globs of what it ignores, [`IGNORED`] among them, how its local refs are
/// told, and when a document is hot.
pub(crate) struct Config {
    pub(crate) entries: Vec<Entry>,
    pub(crate) catalogs: Vec<GlobMatcher>,
    ignore: Vec<GlobMatcher>,
    pub(crate) refs: refs::Rule,
    pub(crate) hot: Hot,
}

impl Config {
    /// Whether `file` is ignored: neither a document nor a file to rehome.
    fn ignores(&self, file: &str) -> bool {
        self.ignore.iter().any(|g| g.is_match(file))
    }

    /// The files of `files` it does not ignore.
    pub(crate) fn kept<'a>(&'a self, files: &'a [String]) -> impl Iterator<Item = &'a String> {
        files.iter().filter(|f| !self.ignores(f))
    }

    /// The Markdown files of `files` it does not ignore.
    fn markdown<'a>(&'a self, files: &'a [String]) -> impl Iterator<Item = &'a String> {
        self.kept(files).filter(|f| f.ends_with(".md"))
    }

    /// Whether an entry registers `file`.
    fn registers(&self, file: &str) -> bool {
        self.entries.iter().any(|e| e.matcher.is_match(file))
    }

    /// Whether an entry registers ADRs.
    pub(crate) fn registers_adrs(&self) -> bool {
        self.entries.iter().any(|e| e.kind == Kind::Adr)
    }

    /// The Markdown files of `files` it neither ignores nor registers: what
    /// `check` answers `unregistered`.
    fn unregistered<'a>(&'a self, files: &'a [String]) -> impl Iterator<Item = &'a String> {
        self.markdown(files).filter(|f| !self.registers(f))
    }
}

/// A registered document: its kind, and its budget.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Document {
    pub(crate) kind: Kind,
    pub(crate) budget: Size,
}

/// The check's answer: each document, and each fault with its fix.
pub(crate) struct Answer {
    pub(crate) documents: BTreeMap<String, Document>,
    pub(crate) faults: Vec<Value>,
}

impl Answer {
    /// The bytes of the documents of the kind `agent`, each `bytes(file)`:
    /// what every agent reads on every turn.
    pub(crate) fn must_read(&self, bytes: impl Fn(&str) -> usize) -> usize {
        let agent = self.documents.iter().filter(|(_, d)| d.kind == Kind::Agent);
        agent.map(|(f, _)| bytes(f)).sum()
    }
}

/// An entry's value: a kind's name, or a table that also sets a budget.
#[derive(serde::Deserialize)]
#[serde(untagged)]
enum Entered {
    Kind(String),
    Budget(Budgeted),
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Budgeted {
    kind: String,
    bytes: Option<usize>,
    paragraph: Option<usize>,
}

/// How an entry is written, for a fix.
const SHAPES: &str = "`\"<kind>\"` or `{ kind = \"<kind>\", bytes = <n>, paragraph = <n> }`";

/// `docfit.toml` read, every fault in it at once.
pub(crate) fn config(config: &str) -> Result<Config, Vec<Refusal>> {
    let table: toml::Table = config.parse().map_err(|e: toml::de::Error| {
        vec![Refusal {
            fault: format!("{CONFIG} is not TOML: {}", e.message()),
            fix: format!("fix {CONFIG}"),
        }]
    })?;
    let Some(toml::Value::Table(documents)) = table.get(TABLE) else {
        return Err(vec![Refusal {
            fault: format!("{CONFIG} has no `[{TABLE}]` table"),
            fix: format!(
                "add a `[{TABLE}]` table to {CONFIG}, a line `\"<glob>\" = \"<kind>\"` per document"
            ),
        }]);
    };
    let (mut entries, mut refusals) = (Vec::new(), Vec::new());
    let catalogs = globs(
        CATALOGS,
        table.get(CATALOGS),
        "string catalog",
        &mut refusals,
    );
    let ignore = IGNORED
        .iter()
        .map(|g| matcher(g).expect("a glob"))
        .chain(globs(
            IGNORE,
            table.get(IGNORE),
            "path that is no document",
            &mut refusals,
        ))
        .collect();
    let refs = refs::read(&table).unwrap_or_else(|mut r| {
        refusals.append(&mut r);
        refs::Rule::default()
    });
    let hot = hot::read(table.get(hot::KEY)).unwrap_or_else(|r| {
        refusals.push(r);
        Hot::default()
    });
    for (glob, value) in documents {
        let (kind, bytes, paragraph) = match value.clone().try_into() {
            Ok(Entered::Kind(name)) => (name, None, None),
            Ok(Entered::Budget(b)) => (b.kind, b.bytes, b.paragraph),
            Err(_) => {
                refusals.push(Refusal {
                    fault: format!("`{glob}` = `{value}` is not an entry docfit reads"),
                    fix: format!(
                        "give `{glob}` one of the kinds {}, as {SHAPES}",
                        Kind::names(&Kind::ALL)
                    ),
                });
                continue;
            }
        };
        let kind = Kind::named(&kind).ok_or(kind);
        match (kind, matcher(glob)) {
            (Ok(kind), Ok(matcher)) => entries.push(Entry {
                matcher,
                kind,
                bytes,
                paragraph,
            }),
            (Err(name), _) => refusals.push(Refusal {
                fault: format!("`{glob}` names the kind `{name}`, which docfit does not know"),
                fix: format!("give `{glob}` one of the kinds {}", Kind::names(&Kind::ALL)),
            }),
            (_, Err(e)) => refusals.push(Refusal {
                fault: format!("`{glob}` is not a glob: {}", e.kind()),
                fix: format!("fix `{glob}` in {CONFIG}"),
            }),
        }
    }
    if refusals.is_empty() {
        Ok(Config {
            entries,
            catalogs,
            ignore,
            refs,
            hot,
        })
    } else {
        Err(refusals)
    }
}

/// A glob over paths from the repo's top: `*` and `?` within one directory.
fn matcher(glob: &str) -> Result<GlobMatcher, globset::Error> {
    GlobBuilder::new(glob)
        .literal_separator(true)
        .build()
        .map(|g| g.compile_matcher())
}

/// The globs `key` lists, each one a glob per `what`; none when it is absent.
fn globs(
    key: &str,
    value: Option<&toml::Value>,
    what: &str,
    refusals: &mut Vec<Refusal>,
) -> Vec<GlobMatcher> {
    let Some(value) = value else {
        return Vec::new();
    };
    let Ok(globs) = value.clone().try_into::<Vec<String>>() else {
        refusals.push(Refusal {
            fault: format!("`{key}` = `{value}` is not a list of globs"),
            fix: format!("write `{key} = [\"<glob>\", ...]` in {CONFIG}, a glob per {what}"),
        });
        return Vec::new();
    };
    let mut matchers = Vec::new();
    for glob in &globs {
        match matcher(glob) {
            Ok(m) => matchers.push(m),
            Err(e) => refusals.push(Refusal {
                fault: format!("`{glob}` in `{key}` is not a glob: {}", e.kind()),
                fix: format!("fix `{glob}` in {CONFIG}'s `{key}`"),
            }),
        }
    }
    matchers
}

/// The check of `files`, the repo's tracked paths, against `config`: each
/// Markdown file it does not ignore.
pub(crate) fn check(config: &Config, files: &[String]) -> Answer {
    let mut answer = Answer {
        documents: BTreeMap::new(),
        faults: Vec::new(),
    };
    for file in config.markdown(files) {
        let matching = || config.entries.iter().filter(|e| e.matcher.is_match(file));
        let mut kinds: Vec<Kind> = Vec::new();
        for entry in matching() {
            if !kinds.contains(&entry.kind) {
                kinds.push(entry.kind);
            }
        }
        match kinds.as_slice() {
            [kind] => {
                let set = |measure: fn(&Entry) -> Option<usize>, default: usize| {
                    matching().filter_map(measure).min().unwrap_or(default)
                };
                let budget = Size {
                    bytes: set(|e| e.bytes, kind.budget().bytes),
                    paragraph: set(|e| e.paragraph, kind.budget().paragraph),
                };
                answer.documents.insert(
                    file.clone(),
                    Document {
                        kind: *kind,
                        budget,
                    },
                );
            }
            [] => {
                let candidates = Kind::candidates(file);
                let kind = if let [one] = candidates.as_slice() {
                    one.name()
                } else {
                    "<kind>"
                };
                let mut fix =
                    format!("add `\"{file}\" = \"{kind}\"` under `[{TABLE}]` in {CONFIG}");
                if candidates.len() > 1 {
                    fix.push_str(&format!(", <kind> one of {}", Kind::names(&candidates)));
                }
                answer
                    .faults
                    .push(fault(file, "unregistered", &candidates, fix));
            }
            several => {
                let fix = format!(
                    "register `{file}` under one of {} in {CONFIG}, not all",
                    Kind::names(several)
                );
                answer.faults.push(fault(file, "two_kinds", several, fix));
            }
        }
    }
    answer
}

/// Each ADR of `documents` whose file name starts with digits, and the
/// number they are; one that starts with none has no number.
fn numbered(documents: &BTreeMap<String, Document>) -> impl Iterator<Item = (&String, u32)> {
    documents
        .iter()
        .filter(|(_, d)| d.kind == Kind::Adr)
        .filter_map(|(f, _)| Some((f, crate::kind::adr_number(f)?)))
}

/// The next free ADR number, as a file name starts with it: one past the
/// highest of `documents` and of `others`, those other branches hold.
pub(crate) fn next_adr(
    documents: &BTreeMap<String, Document>,
    others: &BTreeMap<String, Document>,
) -> String {
    let held = numbered(documents).chain(numbered(others));
    let highest = held.map(|(_, n)| n).max().unwrap_or(0);
    format!("{:0>4}", highest.saturating_add(1))
}

/// An advice for each ADR of `documents` whose number one of `others`, an
/// ADR `documents` lacks, has too, where `adding` (of theirs, then ours)
/// answers branches that added it. The fix names `free`, [`next_adr`]'s.
pub(crate) fn taken(
    documents: &BTreeMap<String, Document>,
    others: &BTreeMap<String, Document>,
    free: &str,
    adding: impl Fn(&str, &str) -> Adding,
) -> Vec<Value> {
    let mut advice = Vec::new();
    for (file, number) in numbered(documents) {
        let theirs = numbered(others).filter(|(o, n)| *n == number && !documents.contains_key(*o));
        for (other, _) in theirs {
            let Adding { branches, landed } = adding(other, file);
            if branches.is_empty() {
                continue;
            }
            let on = branches.iter().map(|b| format!("`{b}`"));
            let on = on.collect::<Vec<_>>().join(", ");
            let when = if landed {
                "it has landed, so"
            } else {
                "the later of the two to land is red, so unless this one is to land first,"
            };
            let fix = format!(
                "`{other}` on {on} has the ADR number {number:0>4} of `{file}` too: {when} renumber `{file}` to the next free number, `{free}`, and update its citations; run `docfit check` again just before the rename, and commit it at once"
            );
            advice.push(json!({ "file": file, "advice": "adr_number_taken", "other": other, "branches": branches, "fix": fix }));
        }
    }
    advice
}

/// A fault for each ADR whose number an earlier one in path order already
/// has: a citation `ADR <number>` would name both. The fix names no number:
/// a gate's answer is read when another branch may have taken it.
pub(crate) fn adr_numbers(documents: &BTreeMap<String, Document>) -> Vec<Value> {
    let mut first: BTreeMap<u32, &String> = BTreeMap::new();
    let mut faults = Vec::new();
    for (file, number) in numbered(documents) {
        let Some(other) = first.get(&number) else {
            first.insert(number, file);
            continue;
        };
        let fix = format!(
            "`{file}` and `{other}` share the ADR number {number:0>4}: renumber the later to land of them to the next free number, `next_adr` of a `docfit check` run at the time of the rename, and update its citations (`ADR {number:0>4}` that mean it)"
        );
        let mut fault = fault(file, "adr_number", &[Kind::Adr], fix);
        fault["other"] = json!(other);
        faults.push(fault);
    }
    faults
}

fn fault(file: &str, fault: &str, kinds: &[Kind], fix: String) -> Value {
    json!({ "file": file, "fault": fault, "kinds": kinds.iter().map(|k| k.name()).collect::<Vec<_>>(), "fix": fix })
}

/// The `docfit.toml` a repo starts with, before `docfit init` adds its lines.
const STARTED: &str =
    "# This repo's documents, each under its kind (`docfit check --help`).\n[documents]\n";

/// What `docfit init` adopts: `docfit.toml`'s text, each file it registered
/// with its kind, and each glob it added to `ignore` with the files it ignores.
pub(crate) struct Adopted {
    pub(crate) text: String,
    pub(crate) registered: BTreeMap<String, Kind>,
    pub(crate) ignored: BTreeMap<String, Vec<String>>,
}

/// `config` (`None`: the repo has no `docfit.toml` yet) with a glob added to
/// `ignore` for each directory of [`SOURCE`] holding Markdown of `files` that
/// is neither ignored nor registered, unless an entry registers a file under
/// it; then each file that is not registered and whose place says its kind
/// registered, by the line [`glob_of`] gives it. Every other line already
/// there is kept as it is, so on a config that registers them all it answers
/// `config` itself.
pub(crate) fn adopt(config: Option<&str>, files: &[String]) -> Result<Adopted, Vec<Refusal>> {
    let mut text = config.unwrap_or(STARTED).to_string();
    if text
        .parse::<toml::Table>()
        .is_ok_and(|t| !t.contains_key(TABLE))
    {
        text = format!("{}\n\n[{TABLE}]\n", text.trim_end());
    }
    let ignored = sources(&self::config(&text)?, files);
    if !ignored.is_empty() {
        text = edit::ignore_more(&text, ignored.keys())?;
    }
    let config = self::config(&text)?;
    let registered: BTreeMap<String, Kind> = config
        .unregistered(files)
        .filter_map(|f| Some((f.clone(), Kind::conventional(f)?)))
        .collect();
    if !registered.is_empty() {
        let lines = registered
            .iter()
            .map(|(f, kind)| (glob_of(&config, files, f, *kind), *kind))
            .collect();
        text = edit::register_more(&text, &lines)?;
    }
    Ok(Adopted {
        text,
        registered,
        ignored,
    })
}

/// The glob that registers `file` under `kind`: its directory's `*.md` when
/// the directory says that kind, so a file added there later is registered
/// too; its path when the directory does not, or when the glob would put a
/// file of `files` under a second kind.
fn glob_of(config: &Config, files: &[String], file: &str, kind: Kind) -> String {
    let directory = || {
        let (dir, _) = file.rsplit_once('/')?;
        let glob = format!("{dir}/*.md");
        let matches = matcher(&glob).ok()?;
        let second_kind = |f: &String| {
            if config.registers(f) {
                let mut entries = config.entries.iter();
                entries.any(|e| e.kind != kind && e.matcher.is_match(f))
            } else {
                Kind::conventional(f) != Some(kind)
            }
        };
        let fits = Kind::of_directory(dir) == Some(kind)
            && matches.is_match(file)
            && !config
                .markdown(files)
                .any(|f| matches.is_match(f) && second_kind(f));
        fits.then_some(glob)
    };
    directory().unwrap_or_else(|| file.to_string())
}

/// For each directory of [`SOURCE`] (the first in its path) holding Markdown
/// of `files` that `config` neither ignores nor registers, its glob and those
/// files; but not a directory under which an entry registers a file.
fn sources(config: &Config, files: &[String]) -> BTreeMap<String, Vec<String>> {
    let mut globs: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for file in config.unregistered(files) {
        let dirs: Vec<&str> = file.split('/').collect();
        let dirs = &dirs[..dirs.len() - 1];
        if let Some(at) = dirs.iter().position(|d| SOURCE.contains(d)) {
            let glob = format!("{}/**", dirs[..=at].join("/"));
            globs.entry(glob).or_default().push(file.clone());
        }
    }
    globs.retain(|glob, _| {
        let under = matcher(glob).expect("a glob");
        !config
            .markdown(files)
            .any(|f| config.registers(f) && under.is_match(f))
    });
    globs
}
