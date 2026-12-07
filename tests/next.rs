//! `docfit next` on a throwaway git repo: the baseline's debt as tasks, in the
//! shape slimfit's and truefit's `next --all` answer.

mod common;

use common::{docfit, isolated, repo};
use serde_json::{Value, json};
use std::io::Write;
use std::process::{Command, Stdio};

const CODE: &str = "fn main() {\n    let answer = check(repo);\n    print(answer);\n}\n";

/// A repo adopted with `SPEC.md` held to rehome, and `README.md` over its
/// budget and held at one local ref, one copied run and one measurement.
fn indebted() -> tempfile::TempDir {
    let readme = format!(
        "# Readme\n\nThe answer is built by `Answer`, as proj#7 asked.\n\nThe gate runs in 2 min.\n\n{CODE}\n{}\n",
        "Words run on. ".repeat(400).trim_end()
    );
    let dir = repo(&[
        ("docfit.toml", "[documents]\n\"README.md\" = \"readme\"\n"),
        ("README.md", &readme),
        (
            "SPEC.md",
            "# Spec\n\nWe chose globs instead of regexes because they read.\n",
        ),
        ("src/a.rs", &format!("struct Answer;\n{CODE}")),
    ]);
    assert_eq!(docfit(dir.path(), &["init"]).0, 0);
    dir
}

/// That no file is in the `files` of two tasks of `answer`.
fn one_task_per_file(answer: &Value) {
    let mut seen = std::collections::HashSet::new();
    for task in answer["tasks"].as_array().unwrap() {
        for file in task["files"].as_array().unwrap() {
            assert!(seen.insert(file.clone()), "{file} twice: {answer}");
        }
    }
}

#[test]
fn a_baseline_with_debt_answers_one_task_per_file_paying_each_of_its_kinds() {
    let dir = indebted();
    let (code, answer) = docfit(dir.path(), &["next", "--all"]);
    assert_eq!(code, 0, "{answer}");
    assert_eq!(answer["by"], format!("docfit {}", env!("DOCFIT_VERSION")));
    assert_eq!(
        answer["counts"],
        json!({ "drop-local-issue-refs": 0, "rehome": 1, "over-budget": 1, "local-refs": 1, "restates": 1, "measurement": 1, "hot-file": 0, "must_read_bytes": 0 })
    );
    one_task_per_file(&answer);
    let tasks = answer["tasks"].as_array().unwrap();
    assert_eq!(tasks.len(), 2, "{answer}");

    let rehome = &tasks[0];
    assert_eq!(rehome["kind"], "rehome");
    assert_eq!(rehome["pays"], json!(["rehome"]));
    assert_eq!(rehome["files"], json!(["SPEC.md"]));
    let evidence = &rehome["evidence"]["rehome"];
    assert_eq!(evidence["size"], evidence["held"]);
    assert_eq!(evidence["where"]["file"], "SPEC.md");
    assert_eq!(evidence["where"]["paragraphs"][0]["home"], "adr");
    let accept = rehome["accept"].as_str().unwrap();
    assert!(
        accept.contains("docfit ratchet") && accept.contains("`SPEC.md`"),
        "{accept}"
    );
    // The steps are the text `docfit help rehome` prints, one topic.
    let steps = rehome["steps"].as_str().unwrap();
    assert!(!steps.contains("## docfit help"), "one topic: {steps}");
    let rehome_help = help(dir.path(), "rehome");
    assert!(rehome_help.contains(steps), "{rehome_help}\n---\n{steps}");
    assert!(
        steps.contains("The commit that removes the content carries the map in its message"),
        "the map in the commit: {steps}"
    );
    assert!(
        steps.contains("never in a file of the repo"),
        "never in a file: {steps}"
    );

    let readme = &tasks[1];
    let kinds = ["over-budget", "local-refs", "restates", "measurement"];
    assert_eq!(readme["kind"], "over-budget");
    assert_eq!(readme["pays"], json!(kinds));
    assert_eq!(readme["files"], json!(["README.md"]));
    let over = &readme["evidence"]["over-budget"];
    assert_eq!(over["budget"]["bytes"], 4096);
    assert!(over["size"]["bytes"].as_u64().unwrap() > 4096);
    assert!(over["held"]["bytes"].is_u64(), "{over}");
    assert_eq!(over["where"]["kind"], "readme");
    assert_eq!(over["where"]["paragraphs"][0]["home"], "delete");
    assert_eq!(
        readme["evidence"]["local-refs"],
        json!({ "refs": { "README.md": [{ "line": 3, "ref": "proj#7" }] }, "held": { "README.md": 1 } })
    );
    assert_eq!(
        readme["evidence"]["restates"],
        json!({
            "strings": [],
            "copies": [{ "line": 7, "end": 10, "found": "fn main() {", "from": "src/a.rs:2" }],
            "held": { "strings": 0, "copies": 1 },
        })
    );
    assert_eq!(
        readme["evidence"]["measurement"],
        json!({ "measurements": [{ "line": 5, "found": "2 min" }], "held": 1 })
    );
    let summary = readme["summary"].as_str().unwrap();
    let accept = readme["accept"].as_str().unwrap();
    for holds in [
        "over its budget",
        "at a count of local refs",
        "at a count of restatements",
        "at a count of measurements",
    ] {
        assert!(accept.contains(holds), "{holds}: {accept}");
    }
    for names in ["over 4096", "local tracker", "restates", "measured numbers"] {
        assert!(summary.contains(names), "{names}: {summary}");
    }
    // Each kind's steps, in the order of its kinds, under its topic's name.
    let steps = readme["steps"].as_str().unwrap();
    let mut at = 0;
    for topic in ["rehome", "local-refs", "restates", "measurement"] {
        let head = format!("## docfit help {topic}\n\n");
        let found = at
            + steps[at..]
                .find(&head)
                .unwrap_or_else(|| panic!("{topic}: {steps}"));
        let text = steps[found + head.len()..]
            .split("\n\n## docfit help ")
            .next()
            .unwrap();
        assert!(help(dir.path(), topic).contains(text), "{topic}: {text}");
        at = found + head.len();
    }
    assert!(steps.contains("factorium issue show"), "{steps}");
    let (_, first) = docfit(dir.path(), &["next"]);
    assert_eq!(first["task"], *rehome);
}

#[test]
fn a_document_over_its_budget_and_at_a_count_of_local_refs_is_one_task() {
    let readme = format!(
        "# Readme\n\nAs proj#7 asked.\n\n{}\n",
        "Words run on. ".repeat(400).trim_end()
    );
    let dir = repo(&[
        ("docfit.toml", "[documents]\n\"README.md\" = \"readme\"\n"),
        ("README.md", &readme),
    ]);
    assert_eq!(docfit(dir.path(), &["init"]).0, 0);
    let (code, answer) = docfit(dir.path(), &["next", "--all"]);
    assert_eq!(code, 0, "{answer}");
    one_task_per_file(&answer);
    assert_eq!(answer["counts"]["over-budget"], 1, "{answer}");
    assert_eq!(answer["counts"]["local-refs"], 1, "{answer}");
    let tasks = answer["tasks"].as_array().unwrap();
    assert_eq!(tasks.len(), 1, "{answer}");
    let task = &tasks[0];
    assert_eq!(task["kind"], "over-budget");
    assert_eq!(task["pays"], json!(["over-budget", "local-refs"]));
    let summary = task["summary"].as_str().unwrap();
    assert!(
        summary.contains("`README.md` cites the local tracker 1 times"),
        "{summary}"
    );
    assert!(
        task["evidence"]["over-budget"]["size"].is_object(),
        "{task}"
    );
    assert_eq!(
        task["evidence"]["local-refs"]["held"],
        json!({ "README.md": 1 }),
        "{task}"
    );
    let accept = task["accept"].as_str().unwrap();
    assert!(
        accept.contains("over its budget") && accept.contains("at a count of local refs"),
        "{accept}"
    );
}

/// What `docfit help <topic>` prints.
fn help(dir: &std::path::Path, topic: &str) -> String {
    let out = isolated(Command::new(env!("CARGO_BIN_EXE_docfit")), dir)
        .args(["help", topic])
        .output()
        .unwrap();
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn a_task_paid_and_ratcheted_is_gone() {
    let none = json!({ "drop-local-issue-refs": 0, "rehome": 0, "over-budget": 0, "local-refs": 0, "restates": 0, "measurement": 0, "hot-file": 0, "must_read_bytes": 0 });
    let dir = indebted();
    std::fs::remove_file(dir.path().join("SPEC.md")).unwrap();
    std::fs::write(dir.path().join("README.md"), "# Readme\n").unwrap();
    common::git(dir.path(), &["add", "-A"]);
    // Held, but paid: no task even before `docfit ratchet` drops it.
    assert_eq!(docfit(dir.path(), &["next", "--all"]).1["counts"], none);
    assert_eq!(docfit(dir.path(), &["ratchet"]).0, 0);
    let (code, answer) = docfit(dir.path(), &["next", "--all"]);
    assert_eq!(code, 0);
    assert_eq!(answer["tasks"], json!([]));
    assert_eq!(answer["counts"], none);
    // Found anew, but not held: `docfit check` is red on it, and it is no task.
    let readme = format!("# Readme\n\nIt runs in 2 min, as proj#8 asked.\n\n{CODE}");
    std::fs::write(dir.path().join("README.md"), readme).unwrap();
    let (code, check) = docfit(dir.path(), &["check"]);
    assert_eq!(code, 1);
    let faults: Vec<&Value> = check["faults"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| &f["fault"])
        .collect();
    assert_eq!(faults, ["local_ref", "restates", "measurement"], "{check}");
    assert_eq!(docfit(dir.path(), &["next", "--all"]).1["counts"], none);
}

#[test]
fn a_repo_with_no_debt_answers_no_task() {
    let dir = repo(&[("README.md", "# Readme\n")]);
    let (_, before) = docfit(dir.path(), &["next", "--all"]);
    assert!(
        before["error"][0]["fix"]
            .as_str()
            .unwrap()
            .contains("docfit init"),
        "{before}"
    );
    std::fs::write(
        dir.path().join("docfit.toml"),
        "[documents]\n\"README.md\" = \"readme\"\n",
    )
    .unwrap();
    let (code, before) = docfit(dir.path(), &["next", "--all"]);
    assert_eq!(code, 0);
    assert_eq!(before["tasks"], json!([]));
    assert!(
        before["notes"][0].as_str().unwrap().contains("docfit init"),
        "{before}"
    );
    assert_eq!(docfit(dir.path(), &["init"]).0, 0);
    let (code, answer) = docfit(dir.path(), &["next", "--all"]);
    assert_eq!(code, 0);
    assert_eq!(answer["tasks"], json!([]));
    // Nothing committed yet: the total has nothing to be compared with.
    assert_eq!(
        answer["notes"],
        json!([
            "must_read_bytes 0; no commit has written .docfit/baseline.json beside a docfit.toml, so it is compared with nothing"
        ])
    );
    let (_, first) = docfit(dir.path(), &["next"]);
    assert_eq!(first["task"], json!(null));
}

/// A repo of 100 first-parent commits, newest last: `HOT.md` changed in 30
/// of them, `WARM.md` in 20, and `docfit.toml` written as `config`.
fn changed(config: &str) -> tempfile::TempDir {
    shrinking(config, None)
}

/// As [`changed`], `HOT.md` cut to its title (fewer bytes) at commit
/// `shrink`, if given.
fn shrinking(config: &str, shrink: Option<usize>) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    common::git(dir.path(), &["init", "-q"]);
    let mut stream = String::new();
    for i in 0..100 {
        let msg = format!("change {i}");
        stream += &format!(
            "commit refs/heads/work\ncommitter A <a@b> {} +0000\ndata {}\n{msg}\n",
            1_700_000_000 + i,
            msg.len()
        );
        let mut files = vec![("src/n.txt", format!("{i}\n"))];
        if i == 0 {
            files.push(("docfit.toml", config.to_string()));
        }
        if Some(i) == shrink {
            files.push(("HOT.md", "# Hot\n".to_string()));
        } else if i % 10 < 3 {
            files.push(("HOT.md", format!("# Hot\n\nChange {i}.\n")));
        }
        if i % 5 == 0 {
            files.push(("WARM.md", format!("# Warm\n\nChange {i}.\n")));
        }
        for (path, text) in files {
            stream += &format!("M 644 inline {path}\ndata {}\n{text}\n", text.len());
        }
    }
    let mut import = isolated(Command::new("git"), dir.path())
        .args(["fast-import", "--quiet"])
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    import
        .stdin
        .take()
        .unwrap()
        .write_all(stream.as_bytes())
        .unwrap();
    assert!(import.wait().unwrap().success());
    common::git(dir.path(), &["checkout", "-q", "-f", "work"]);
    dir
}

const REGISTERED: &str =
    "[documents]\n\"HOT.md\" = \"design-note\"\n\"WARM.md\" = \"design-note\"\n";

/// The files of each `hot-file` task `docfit next --all` answers in `dir`.
fn hot(dir: &std::path::Path) -> Vec<Value> {
    let (code, answer) = docfit(dir, &["next", "--all"]);
    assert_eq!(code, 0, "{answer}");
    one_task_per_file(&answer);
    let tasks = answer["tasks"].as_array().unwrap();
    let hot: Vec<Value> = tasks
        .iter()
        .filter(|t| t["pays"].as_array().unwrap().contains(&json!("hot-file")))
        .cloned()
        .collect();
    assert_eq!(answer["counts"]["hot-file"], hot.len(), "{answer}");
    hot
}

#[test]
fn a_document_changed_in_more_than_a_quarter_of_the_last_100_commits_is_a_hot_file_task() {
    let dir = changed(REGISTERED);
    let hot = hot(dir.path());
    assert_eq!(hot.len(), 1, "{hot:?}");
    let task = &hot[0];
    assert_eq!(task["files"], json!(["HOT.md"]));
    let evidence = &task["evidence"]["hot-file"];
    assert_eq!(
        (
            &evidence["share"],
            &evidence["changed"],
            &evidence["window"]
        ),
        (&json!(0.3), &json!(30), &json!(100))
    );
    let subjects: Vec<&str> = evidence["commits"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["subject"].as_str().unwrap())
        .collect();
    let newest = [92, 91, 90, 82, 81, 80, 72, 71, 70, 62].map(|i| format!("change {i}"));
    assert_eq!(subjects, newest);
    let steps = task["steps"].as_str().unwrap();
    assert!(help(dir.path(), "hot-file").contains(steps), "{steps}");
    let accept = task["accept"].as_str().unwrap();
    assert!(
        accept.contains("`HOT.md` is within its kind's budget"),
        "{accept}"
    );
    // A signal, not a fault: the check is green on it.
    assert_eq!(docfit(dir.path(), &["check"]).0, 0);
}

#[test]
fn a_hot_file_counts_only_the_changes_after_the_commit_that_last_shrank_it() {
    let dir = changed(REGISTERED);
    assert_eq!(
        hot(dir.path())[0]["evidence"]["hot-file"]["since"],
        json!(null)
    );
    // Cut at change 50: 14 changes since, of 30, so no longer past 0.25.
    let shrunk = shrinking(REGISTERED, Some(50));
    assert_eq!(hot(shrunk.path()), Vec::<Value>::new());
    // Past 0.1, it is hot again, counted from the commit that cut it.
    let lower = shrinking(&format!("hot = {{ share = 0.1 }}\n{REGISTERED}"), Some(50));
    let hot = hot(lower.path());
    let evidence = &hot[0]["evidence"]["hot-file"];
    assert_eq!(
        (&evidence["changed"], &evidence["window"]),
        (&json!(14), &json!(100))
    );
    let since = String::from_utf8(
        isolated(Command::new("git"), lower.path())
            .args(["log", "-1", "--format=%h", "--grep=^change 50$"])
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    assert_eq!(evidence["since"], since.trim(), "{evidence}");
    assert!(
        hot[0]["summary"].as_str().unwrap().contains(since.trim()),
        "{}",
        hot[0]["summary"]
    );
}

#[test]
fn hot_in_docfit_toml_moves_the_line() {
    let lower = changed(&format!("hot = {{ share = 0.15 }}\n{REGISTERED}"));
    let files: Vec<Value> = hot(lower.path())
        .iter()
        .map(|t| t["files"][0].clone())
        .collect();
    assert_eq!(files, ["HOT.md", "WARM.md"]);
    // 3 of the last 10 change HOT.md, 2 WARM.md: neither past half.
    let window = changed(&format!(
        "hot = {{ window = 10, share = 0.5 }}\n{REGISTERED}"
    ));
    assert_eq!(hot(window.path()), Vec::<Value>::new());
    let bad = changed(&format!("hot = {{ share = 2 }}\n{REGISTERED}"));
    let (code, answer) = docfit(bad.path(), &["next", "--all"]);
    assert_eq!(code, 2);
    assert!(
        answer["error"][0]["fix"]
            .as_str()
            .unwrap()
            .contains("share = 0.25"),
        "{answer}"
    );
}

#[test]
fn must_read_bytes_is_the_agent_docs_total_and_its_note_the_total_at_the_baselines_commit() {
    let (a, b) = ("# A\n\n".to_string() + &"a".repeat(95), "b".repeat(50));
    let dir = repo(&[
        (
            "docfit.toml",
            "[documents]\n\"docs/agents/*.md\" = \"agent\"\n\"README.md\" = \"readme\"\n",
        ),
        ("docs/agents/a.md", &a),
        ("docs/agents/b.md", &b),
        ("README.md", "# Readme\n"),
    ]);
    let commit = ["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qm"];
    common::git(dir.path(), &[&commit[..], &["first"]].concat());
    // A commit, but none with the baseline: compared with nothing.
    let (_, unwritten) = docfit(dir.path(), &["next", "--all"]);
    assert_eq!(unwritten["counts"]["must_read_bytes"], 150, "{unwritten}");
    assert!(
        unwritten["notes"][1]
            .as_str()
            .unwrap()
            .contains("compared with nothing"),
        "{unwritten}"
    );
    assert_eq!(docfit(dir.path(), &["init"]).0, 0);
    common::git(dir.path(), &["add", "-A"]);
    common::git(
        dir.path(),
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-qm",
            "adopt",
        ],
    );
    let at = String::from_utf8(
        isolated(Command::new("git"), dir.path())
            .args(["rev-parse", "--short", "HEAD"])
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    std::fs::write(dir.path().join("docs/agents/a.md"), a + "\nGrown.\n").unwrap();
    let (code, answer) = docfit(dir.path(), &["next", "--all"]);
    assert_eq!(code, 0, "{answer}");
    assert_eq!(answer["counts"]["must_read_bytes"], 158, "{answer}");
    assert_eq!(answer["tasks"], json!([]), "a trend, never a task");
    let want = format!("must_read_bytes 158, was 150 at {}", at.trim());
    assert!(
        answer["notes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n.as_str().unwrap().starts_with(&want)),
        "{answer}"
    );
    assert_eq!(docfit(dir.path(), &["check"]).0, 0);
}

#[test]
fn only_documents_refs_are_a_task_all_in_one_and_a_code_files_are_held_by_check_alone() {
    let dir = repo(&[
        ("README.md", "# Readme\n\nAs proj#7 asked.\n"),
        ("docs/adr/0001-x.md", "# X\n\nSee proj#8, and proj#9.\n"),
        ("src/a.rs", "// proj#10\nfn a() {}\n"),
    ]);
    assert_eq!(docfit(dir.path(), &["init"]).0, 0);
    let (code, answer) = docfit(dir.path(), &["next", "--all"]);
    assert_eq!(code, 0, "{answer}");
    one_task_per_file(&answer);
    assert_eq!(answer["counts"]["local-refs"], 2, "{answer}");
    let tasks = answer["tasks"].as_array().unwrap();
    assert_eq!(tasks.len(), 1, "{answer}");
    let task = &tasks[0];
    assert_eq!(task["pays"], json!(["local-refs"]));
    assert_eq!(task["files"], json!(["README.md", "docs/adr/0001-x.md"]));
    assert_eq!(
        task["evidence"]["local-refs"],
        json!({
            "refs": {
                "README.md": [{ "line": 3, "ref": "proj#7" }],
                "docs/adr/0001-x.md": [{ "line": 3, "ref": "proj#8" }, { "line": 3, "ref": "proj#9" }],
            },
            "held": { "README.md": 1, "docs/adr/0001-x.md": 2 },
        })
    );
    let accept = task["accept"].as_str().unwrap();
    assert!(
        accept.contains("`README.md`") && accept.contains("`docs/adr/0001-x.md`"),
        "{accept}"
    );
    assert!(!accept.contains("src/a.rs"), "{accept}");
    let summary = task["summary"].as_str().unwrap();
    assert!(
        summary.starts_with(
            "`README.md`, `docs/adr/0001-x.md` cite the local tracker 3 times, held at 3"
        ),
        "{summary}"
    );
    let topic = help(dir.path(), "local-refs");
    assert!(
        topic.contains("A file no kind registers, code among it, gets no task"),
        "{topic}"
    );
    let out = isolated(Command::new(env!("CARGO_BIN_EXE_docfit")), dir.path())
        .args(["next", "--help"])
        .output()
        .unwrap();
    let manual = String::from_utf8(out.stdout).unwrap();
    assert!(
        manual.contains("`local-refs`, a registered document the baseline holds")
            && manual.contains("a file no kind registers, code among it, is no task"),
        "{manual}"
    );

    // A document whose refs the baseline does not hold is no task: check is red on it.
    std::fs::write(
        dir.path().join("docs/adr/0002-y.md"),
        "# Y\n\nAs proj#12 asked.\n",
    )
    .unwrap();
    let config = std::fs::read_to_string(dir.path().join("docfit.toml")).unwrap();
    assert!(
        config
            .trim_end()
            .ends_with("\"docs/adr/0001-x.md\" = \"adr\""),
        "{config}"
    );
    let config = format!("{config}\"docs/adr/0002-y.md\" = \"adr\"\n");
    std::fs::write(dir.path().join("docfit.toml"), config).unwrap();
    common::git(dir.path(), &["add", "-A"]);
    let (_, again) = docfit(dir.path(), &["next", "--all"]);
    assert_eq!(again["tasks"][0]["files"], task["files"], "{again}");
    assert_eq!(again["counts"]["local-refs"], 2, "{again}");
    // The code file's ref is still held, and a new one there is red.
    std::fs::write(
        dir.path().join("src/a.rs"),
        "// proj#10 proj#11\nfn a() {}\n",
    )
    .unwrap();
    let (code, answer) = docfit(dir.path(), &["check"]);
    assert_eq!(code, 1, "{answer}");
    assert!(answer.to_string().contains("proj#11"), "{answer}");
}
