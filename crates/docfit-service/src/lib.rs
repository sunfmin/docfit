//! docfit's effect crate: `handle` answers each command, reading git and
//! the repo's files and writing the baseline and `docfit.toml`. The binary
//! crate parses the command line into a `Request` and prints the `Answer`.

mod budget;
mod documents;
mod edit;
mod hot;
mod kind;
mod measurements;
mod paragraph;
mod pointers;
mod refs;
mod repo;
mod restates;
mod survey;
mod tasks;

use budget::{BASELINE, Baseline};
use documents::{CONFIG, Refusal};
use kind::Kind;
use paragraph::Home;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use survey::{Seen, Survey, baseline, config, must_read_then, tracked_text, write, written};

/// The command finished and found nothing wrong.
const EXIT_OK: u8 = 0;
/// The command finished and found faults, each with its fix.
const EXIT_FAULTS: u8 = 1;
/// The command could not finish: a bad command line, or a repo it cannot read.
const EXIT_ERROR: u8 = 2;

/// A command, as the command line gives it.
pub enum Request {
    Check {
        repo: Option<PathBuf>,
    },
    Init {
        repo: Option<PathBuf>,
        dry_run: bool,
    },
    Ratchet {
        repo: Option<PathBuf>,
        local_refs: bool,
        dry_run: bool,
    },
    Next {
        repo: Option<PathBuf>,
        all: bool,
        /// The tool and version that lists the tasks, `docfit <version>`.
        by: String,
        /// The steps of each topic of the manual: what `docfit help <topic>`
        /// prints, without its title.
        steps: BTreeMap<String, String>,
    },
    Where {
        file: PathBuf,
    },
}

/// What a command prints, and the code it exits with.
pub struct Answer {
    pub text: String,
    pub code: u8,
}

/// Answers `request`.
pub fn handle(request: Request) -> Answer {
    let answered = match request {
        Request::Check { repo } => check(repo),
        Request::Init { repo, dry_run } => init(repo, dry_run),
        Request::Ratchet {
            repo,
            local_refs,
            dry_run,
        } => ratchet(repo, local_refs, dry_run),
        Request::Next {
            repo,
            all,
            by,
            steps,
        } => next(repo, all, &by, &steps),
        Request::Where { file } => place(&file),
    };
    let (text, code) =
        answered.unwrap_or_else(|refusals| (pretty(&json!({ "error": refusals })), EXIT_ERROR));
    Answer { text, code }
}

/// A command that could not start: its fault and fix, exit {EXIT_ERROR}.
pub fn refused(fault: &str, fix: &str) -> Answer {
    Answer {
        text: pretty(&json!({ "error": [refusal(fault, fix)] })),
        code: EXIT_ERROR,
    }
}

/// The constants the manual names, `{const:<name>}`, each with its value.
pub fn constants() -> Vec<(&'static str, String)> {
    vec![
        ("KINDS", Kind::table()),
        ("HOMES", Home::table()),
        ("BASELINE", BASELINE.to_string()),
        ("CONFIG", CONFIG.to_string()),
        ("IGNORED", quoted(&documents::IGNORED)),
        ("LOCAL_REFS", refs::KEY.to_string()),
        ("NOT_REFS", refs::NOT.to_string()),
        ("DROP", tasks::DROP.to_string()),
        ("HOT", hot::shown()),
        ("HOT_SHOWN", hot::SHOWN.to_string()),
        ("MUST_READ", MUST_READ.to_string()),
        ("RUN", restates::RUN.to_string()),
        ("UNMEASURED", quoted(&Kind::UNMEASURED.map(Kind::name))),
        ("UNITS", quoted(&paragraph::UNITS)),
        ("SOURCE", quoted(&documents::SOURCE)),
        ("ADRS", pointers::ADRS.to_string()),
        ("EXTENSIONS", pointers::extensions()),
        ("EXIT_OK", EXIT_OK.to_string()),
        ("EXIT_FAULTS", EXIT_FAULTS.to_string()),
        ("EXIT_ERROR", EXIT_ERROR.to_string()),
    ]
}

fn top(repo: Option<PathBuf>) -> Result<PathBuf, Vec<Refusal>> {
    repo::top(&repo.unwrap_or_else(|| PathBuf::from(".")))
}

fn check(repo: Option<PathBuf>) -> Result<(String, u8), Vec<Refusal>> {
    let top = top(repo)?;
    let survey = Survey::at(&top)?;
    let judged = survey.judged(&top)?;
    let held = baseline(&top)?;
    let faults = judged.faults(held.as_ref(), repo::added(&top));
    let tighter = held
        .as_ref()
        .is_some_and(|h| &judged.ratcheted(Some(h), Some(h)) != h);
    let off = match survey.config.refs.listed() {
        Some(_) => format!(
            "; {CONFIG} still has `{}`, from docfit 0.1.3: run `docfit ratchet --local-refs` once (`docfit check --help`, What trips you up)",
            refs::KEY
        ),
        None => String::new(),
    };
    let (code, next) = match faults.first() {
        Some(first) => (EXIT_FAULTS, first["fix"].clone()),
        None if tighter => (
            EXIT_OK,
            json!(format!(
                "run `docfit ratchet`: a file shrank or went, and {BASELINE} can hold it tighter{off}"
            )),
        ),
        None => (
            EXIT_OK,
            json!(format!(
                "nothing to do: every Markdown file is registered under one kind, within its budget, or held to rehome{off}"
            )),
        ),
    };
    let kinds: std::collections::BTreeMap<_, _> = survey
        .answer
        .documents
        .iter()
        .map(|(f, d)| (f, d.kind.name()))
        .collect();
    Ok((
        pretty(&json!({ "documents": kinds, "faults": faults, "next": next })),
        code,
    ))
}

fn init(repo: Option<PathBuf>, dry_run: bool) -> Result<(String, u8), Vec<Refusal>> {
    let top = top(repo)?;
    let config = config(&top)?;
    let files = repo::tracked(&top)?;
    let adoption = documents::adopt(config.as_deref(), &files)?;
    let text = adoption.text;
    let survey = Survey::of(&top, &text, files)?;
    let judged = survey.judged(&top)?;
    let held = baseline(&top)?;
    let adopted = held.is_none();
    let next = judged.adopted(held.as_ref());
    let mut writes = Vec::new();
    if held.as_ref() != Some(&next) {
        writes.push((BASELINE, pretty(&json!(next)) + "\n"));
    }
    if config.as_deref() != Some(text.as_str()) {
        writes.push((CONFIG, text));
    }
    let changed = write_all(&top, &writes, dry_run)?;
    let rehome: Vec<Value> = judged
        .strays
        .iter()
        .filter(|_| adopted)
        .map(|s| json!({ "file": s.file, "size": s.bytes, "kinds": s.fault["kinds"], "fix": s.fault["fix"] }))
        .collect();
    let faults = judged.faults(Some(&next), |_| None);
    let then = match faults.first() {
        Some(first) => first["fix"].clone(),
        None if changed => json!(format!(
            "commit {CONFIG} and {BASELINE}, then `docfit check`; register a file in `rehome` under a kind where one fits it"
        )),
        None => json!("nothing to adopt: run `docfit check`"),
    };
    let registered: std::collections::BTreeMap<_, _> = adoption
        .registered
        .iter()
        .map(|(f, k)| (f, k.name()))
        .collect();
    let ignored: Vec<Value> = adoption
        .ignored
        .iter()
        .map(|(glob, files)| json!({ "glob": glob, "files": files }))
        .collect();
    Ok((
        pretty(&json!({
            "registered": registered, "ignored": ignored, "rehome": rehome, "faults": faults, "baseline": next,
            "changed": changed, "next": then,
        })),
        EXIT_OK,
    ))
}

fn ratchet(
    repo: Option<PathBuf>,
    local_refs: bool,
    dry_run: bool,
) -> Result<(String, u8), Vec<Refusal>> {
    let top = top(repo)?;
    let had = written(&top)?;
    // `--local-refs`: the config without `local_issue_refs`, so the refs are
    // counted by the rule, and each file held at its count now.
    let text = if local_refs { dropped(&had)? } else { had };
    let survey = Survey::of(&top, &text, repo::tracked(&top)?)?;
    let judged = survey.judged(&top)?;
    let held = baseline(&top)?;
    // `--local-refs` holds each file's refs as on a repo without a baseline.
    let refs_held = held.as_ref().filter(|_| !local_refs);
    let next = judged.ratcheted(held.as_ref(), refs_held);
    let mut writes = Vec::new();
    if local_refs {
        writes.push((CONFIG, text));
    }
    if held.as_ref() != Some(&next) {
        writes.push((BASELINE, pretty(&json!(next)) + "\n"));
    }
    let changed = write_all(&top, &writes, dry_run)?;
    let then = if local_refs {
        format!("commit {CONFIG} and {BASELINE}, then `docfit check`")
    } else if changed {
        format!("commit {BASELINE} with the change, then `docfit check`")
    } else {
        "nothing to ratchet: run `docfit check`".to_string()
    };
    Ok((
        pretty(&json!({ "changed": changed, "baseline": next, "next": then })),
        EXIT_OK,
    ))
}

/// Writes each file (its path from `top`, its text) in order, or none on a
/// dry run; either way, whether there is any to write.
fn write_all(top: &Path, writes: &[(&str, String)], dry_run: bool) -> Result<bool, Vec<Refusal>> {
    if !dry_run {
        for (file, text) in writes {
            write(&top.join(file), text)?;
        }
    }
    Ok(!writes.is_empty())
}

/// `text`, a `docfit.toml`, without its `local_issue_refs`: refused when it
/// has none, so the refs are held anew by the rule once.
fn dropped(text: &str) -> Result<String, Vec<Refusal>> {
    let key = refs::KEY;
    let has = text
        .parse::<toml::Table>()
        .is_ok_and(|t| t.contains_key(key));
    if !has {
        return Err(vec![refusal(
            &format!(
                "{CONFIG} has no `{key}`: its refs are already held by the rule (`docfit help local-refs`), and only that once may they move up"
            ),
            "run `docfit ratchet`",
        )]);
    }
    edit::without(text, key).map_err(|mut r| {
        r.fix.push_str(", then run `docfit ratchet --local-refs`");
        vec![r]
    })
}

fn next(
    repo: Option<PathBuf>,
    all: bool,
    by: &str,
    steps: &BTreeMap<String, String>,
) -> Result<(String, u8), Vec<Refusal>> {
    let top = top(repo)?;
    let seen = Seen::at(&top)?;
    let survey = &seen.survey;
    let judged = survey.judged(&top)?;
    let (held, mut notes) = match baseline(&top)? {
        Some(held) => (held, Vec::<String>::new()),
        None => (
            Baseline::new(),
            vec![format!(
                "no {BASELINE}: nothing is held, so no debt is listed; `docfit init` adopts docfit and writes it"
            )],
        ),
    };
    let history = repo::history(&top, survey.config.hot.window)?;
    let (listed, mut counts) = tasks::list(
        &judged,
        &held,
        &survey.config.refs,
        &history,
        survey.config.hot,
    );
    let mut tasks = Vec::new();
    for task in listed {
        let (mut kinds, mut summaries, mut accepts) = (Vec::new(), Vec::new(), Vec::new());
        let (mut topics, mut evidence) = (Vec::new(), Map::new());
        for mut pays in task.pays {
            // A rehome's steps start from `docfit where`: its answer is evidence.
            // A rehome's task is of its one file.
            if pays.topic == tasks::REHOME {
                let file = task.files[0];
                let text = tracked_text(&top, file).map_err(|r| vec![r])?;
                pays.evidence["where"] = seen.place(file, &text);
            }
            if !topics.contains(&pays.topic) {
                topics.push(pays.topic);
            }
            kinds.push(pays.kind);
            summaries.push(pays.summary);
            accepts.push(pays.accept);
            evidence.insert(pays.kind.to_string(), pays.evidence);
        }
        // One topic's steps are its text; several are each under its name.
        let steps = match topics[..] {
            [topic] => steps[topic].clone(),
            _ => topics
                .iter()
                .map(|t| format!("## docfit help {t}\n\n{}", steps[*t]))
                .collect::<Vec<_>>()
                .join("\n\n"),
        };
        tasks.push(json!({
            "kind": kinds[0], "pays": kinds, "summary": summaries.join("; "), "files": task.files,
            "steps": steps, "accept": accepts.join("; and "), "evidence": evidence,
        }));
    }
    let must_read = judged.must_read();
    counts.insert(MUST_READ.to_string(), json!(must_read));
    notes.push(match must_read_then(&top) {
        Some((commit, then)) => format!("{MUST_READ} {must_read}, was {then} at {commit}, the commit {BASELINE} was last written in"),
        None => format!("{MUST_READ} {must_read}; no commit has written {BASELINE} beside a {CONFIG}, so it is compared with nothing"),
    });
    let then = if tasks.is_empty() {
        "nothing to do: the baseline holds no debt that is still there"
    } else {
        "do the first task by its steps, then its accept, and commit; then `docfit next` again"
    };
    let mut answer = json!({
        "by": by,
        "counts": counts, "notes": notes, "next": then,
    });
    if all {
        answer["tasks"] = json!(tasks);
    } else {
        answer["task"] = tasks.into_iter().next().unwrap_or(Value::Null);
    }
    Ok((pretty(&answer), EXIT_OK))
}

/// The count of the agent documents' bytes in `docfit next`'s `counts`.
const MUST_READ: &str = "must_read_bytes";

fn place(file: &Path) -> Result<(String, u8), Vec<Refusal>> {
    let unreadable = |e: std::io::Error| {
        vec![refusal(
            &format!("cannot read `{}`: {e}", file.display()),
            "give the path of a document in a git repository, from the current directory",
        )]
    };
    let path = file.canonicalize().map_err(unreadable)?;
    let text = std::fs::read_to_string(&path).map_err(unreadable)?;
    let top = repo::top(path.parent().expect("a file is in a directory"))?;
    let top = top.canonicalize().map_err(unreadable)?;
    let name = path
        .strip_prefix(&top)
        .expect("git's top holds the file")
        .to_string_lossy()
        .into_owned();
    let seen = Seen::at(&top)?;
    Ok((pretty(&seen.place(&name, &text)), EXIT_OK))
}

/// `names`, each in backticks, comma-separated.
fn quoted(names: &[&str]) -> String {
    names
        .iter()
        .map(|n| format!("`{n}`"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn refusal(fault: &str, fix: &str) -> Refusal {
    Refusal {
        fault: fault.to_string(),
        fix: fix.to_string(),
    }
}

fn pretty(value: &Value) -> String {
    serde_json::to_string_pretty(value).expect("json")
}
