//! `docfit check`, `ratchet` and `init` on throwaway git repos: their JSON and exit code.

use serde_json::{Value, json};
use std::path::Path;
use std::process::Command;

mod common;
#[path = "common/history.rs"]
mod history;

use common::{docfit, git, isolated, repo};
use history::imported;

fn check(dir: &Path) -> (i32, Value) {
    docfit(dir, &["check"])
}

const README_ONLY: &str = "[documents]\n\"README.md\" = \"readme\"\n";

#[test]
fn an_unregistered_markdown_file_is_red_with_the_line_that_registers_it() {
    let dir = repo(&[
        ("docfit.toml", README_ONLY),
        ("README.md", "# r\n"),
        ("docs/agents/tracker.md", "x\n"),
        ("notes.md", "x\n"),
        ("docs/adr/0001-one.md", "x\n"),
        ("src/main.rs", "fn main() {}\n"),
    ]);
    std::fs::write(dir.path().join("untracked.md"), "x\n").unwrap();
    let (code, answer) = check(dir.path());
    assert_eq!(code, 1, "{answer}");
    let faults = answer["faults"].as_array().unwrap();
    assert_eq!(faults.len(), 3, "{answer}");
    assert_eq!(faults[0]["file"], "docs/adr/0001-one.md");
    assert_eq!(faults[0]["kinds"], serde_json::json!(["adr"]));
    let faults = &faults[1..];
    assert_eq!(faults[0]["file"], "docs/agents/tracker.md");
    assert_eq!(faults[0]["fault"], "unregistered");
    assert_eq!(faults[0]["kinds"], serde_json::json!(["agent"]));
    assert_eq!(
        faults[0]["fix"],
        "add `\"docs/agents/tracker.md\" = \"agent\"` under `[documents]` in docfit.toml"
    );
    assert_eq!(faults[1]["file"], "notes.md");
    assert_eq!(
        faults[1]["kinds"],
        serde_json::json!([
            "readme",
            "agent",
            "adr",
            "glossary",
            "design-note",
            "skill",
            "product"
        ])
    );
    assert_eq!(
        faults[1]["fix"],
        "add `\"notes.md\" = \"<kind>\"` under `[documents]` in docfit.toml, <kind> one of readme, agent, adr, glossary, design-note, skill, product"
    );
    assert_eq!(answer["next"], answer["faults"][0]["fix"]);
}

#[test]
fn every_markdown_file_registered_under_a_kind_is_green() {
    let toml = "[documents]\n\"README.md\" = \"readme\"\n\"docs/**/*.md\" = \"agent\"\n";
    let dir = repo(&[
        ("docfit.toml", toml),
        ("README.md", "r\n"),
        ("docs/agents/a.md", "a\n"),
        ("docs/b.md", "b\n"),
    ]);
    let (code, answer) = check(dir.path());
    assert_eq!(code, 0, "{answer}");
    assert_eq!(answer["faults"], serde_json::json!([]));
    assert_eq!(answer["documents"]["docs/agents/a.md"], "agent");
    assert_eq!(answer["documents"]["README.md"], "readme");
    assert!(answer["next"].is_string());
    // A repo that registers no ADR has no next number.
    assert_eq!(answer["next_adr"], Value::Null, "{answer}");
}

#[test]
fn a_file_registered_under_two_kinds_is_red() {
    let toml = "[documents]\n\"*.md\" = \"readme\"\n\"GLOSSARY.md\" = \"glossary\"\n";
    let dir = repo(&[
        ("docfit.toml", toml),
        ("README.md", "r\n"),
        ("GLOSSARY.md", "g\n"),
    ]);
    let (code, answer) = check(dir.path());
    assert_eq!(code, 1, "{answer}");
    assert_eq!(answer["faults"][0]["file"], "GLOSSARY.md");
    assert_eq!(answer["faults"][0]["fault"], "two_kinds");
    assert_eq!(
        answer["faults"][0]["kinds"],
        serde_json::json!(["readme", "glossary"])
    );
}

/// A repo registering `docs/adr/*.md`, its one commit on `main` holding
/// `files`, and another local branch, `other`, whose one ADR is `elsewhere`.
fn beside(files: &[(&str, &str)], elsewhere: &str) -> tempfile::TempDir {
    let toml = "[documents]\n\"docs/adr/*.md\" = \"adr\"\n";
    let dir = repo(&[&[("docfit.toml", toml)], files].concat());
    let top = dir.path();
    commit(top);
    git(top, &["branch", "-M", "main"]);
    git(top, &["switch", "-qc", "other"]);
    git(top, &["rm", "-qr", "docs/adr"]);
    std::fs::create_dir_all(top.join("docs/adr")).unwrap();
    std::fs::write(top.join(elsewhere), "# o\n").unwrap();
    git(top, &["add", "-A"]);
    commit(top);
    git(top, &["switch", "-q", "main"]);
    dir
}

fn commit(dir: &Path) {
    let who = ["-c", "user.name=t", "-c", "user.email=t@example.com"];
    git(dir, &[&who[..], &["commit", "-qm", "c"]].concat());
}

/// A commit on the ref `name`, of `parents`, for `imported`: its tree is a
/// `docfit.toml` registering `docs/adr/*.md`, and `files`, each the same text.
fn commit_of(name: &str, parents: &[&str], files: &[&str]) -> String {
    let mut stream = format!("commit {name}\ncommitter t <t@example.com> 0 +0000\ndata 1\nc\n");
    for (i, parent) in parents.iter().enumerate() {
        stream += &format!("{} {parent}\n", if i == 0 { "from" } else { "merge" });
    }
    let toml = "[documents]\n\"docs/adr/*.md\" = \"adr\"\n";
    stream += "deleteall\n";
    for (path, text) in [("docfit.toml", toml)]
        .into_iter()
        .chain(files.iter().map(|f| (*f, "# x\n")))
    {
        stream += &format!("M 644 inline {path}\ndata {}\n{text}\n", text.len());
    }
    stream
}

const TWICE: [(&str, &str); 3] = [
    ("docs/adr/0001-a.md", "# a\n"),
    ("docs/adr/0001-b.md", "# b\n"),
    ("docs/adr/template.md", "# t\n"),
];

#[test]
fn the_next_free_adr_number_is_one_no_other_branch_holds() {
    let dir = beside(&TWICE, "docs/adr/0007-other.md");
    let top = dir.path();
    let says = |step: &str, free: &str| {
        let (code, answer) = check(top);
        assert_eq!(code, 1, "{step}: {answer}");
        assert_eq!(answer["next_adr"], free, "{step}: {answer}");
    };
    says("another local branch", "0008");
    // The later in path order is the fault, naming the earlier; a file whose
    // name starts with no number has none to share. The free number is one
    // past the highest held, not past how many there are.
    let (_, answer) = check(top);
    let faults = answer["faults"].as_array().unwrap();
    assert_eq!(faults.len(), 1, "{answer}");
    assert_eq!(faults[0]["fault"], "adr_number");
    assert_eq!(faults[0]["file"], "docs/adr/0001-b.md");
    assert_eq!(faults[0]["other"], "docs/adr/0001-a.md");
    let fix = faults[0]["fix"].as_str().unwrap();
    assert!(fix.contains("docs/adr/0001-a.md"), "{fix}");
    // The number is read when the file is renamed: one named here would be as
    // old as the gate that printed it.
    assert!(
        fix.contains("`next_adr` of a `docfit check` run at the time of the rename"),
        "{fix}"
    );
    assert!(!fix.contains("0008"), "{fix}");

    // Another branch's ADR of the same number is no fault.
    let b = top.join("docs/adr/0001-b.md");
    let mine = top.join("docs/adr/0007-b.md");
    std::fs::rename(&b, &mine).unwrap();
    git(top, &["add", "-A"]);
    let (code, answer) = check(top);
    assert_eq!(code, 0, "same number as another branch: {answer}");
    assert_eq!(
        answer["next_adr"], "0008",
        "same number as another branch: {answer}"
    );
    std::fs::rename(&mine, &b).unwrap();
    git(top, &["add", "-A"]);

    // A ref git cannot read is passed over: `lost` holds 0009 in a directory
    // whose tree is gone, `none` names a commit that is gone, and `torn` is
    // no id; `other` is still read.
    let id = |rev: &str| {
        let out = isolated(Command::new("git"), top)
            .args(["rev-parse", rev])
            .output()
            .unwrap();
        String::from_utf8(out.stdout).unwrap().trim().to_string()
    };
    let other = id("other");
    git(top, &["switch", "-qc", "lost"]);
    std::fs::write(top.join("docs/adr/0009-lost.md"), "# l\n").unwrap();
    git(top, &["add", "-A"]);
    commit(top);
    let tree = id("lost:docs/adr");
    std::fs::remove_file(top.join(".git/objects").join(&tree[..2]).join(&tree[2..])).unwrap();
    git(top, &["symbolic-ref", "HEAD", "refs/heads/main"]);
    git(top, &["rm", "-q", "--cached", "docs/adr/0009-lost.md"]);
    std::fs::write(
        top.join(".git/refs/heads/none"),
        format!("{}\n", "1".repeat(other.len())),
    )
    .unwrap();
    std::fs::write(top.join(".git/refs/heads/torn"), "not an id\n").unwrap();
    says("refs git cannot read", "0008");
    std::fs::remove_file(top.join("docs/adr/0009-lost.md")).unwrap();

    // A remote-tracking ref holds its numbers as a local branch does.
    git(top, &["update-ref", "refs/remotes/origin/x", "other"]);
    git(top, &["branch", "-qD", "other"]);
    says("a remote-tracking ref", "0008");

    // The branch checked out holds what the tree checked does, no more.
    git(top, &["update-ref", "-d", "refs/remotes/origin/x"]);
    std::fs::write(top.join("docs/adr/0002-gone.md"), "# g\n").unwrap();
    git(top, &["add", "-A"]);
    commit(top);
    git(top, &["rm", "-q", "docs/adr/0002-gone.md"]);
    says("the branch checked out", "0002");
}

#[test]
fn an_adr_number_another_unlanded_branch_took_is_advised_not_red() {
    let (a, b) = ("docs/adr/0002-a.md", "docs/adr/0002-b.md");
    let (first, renumbered) = ("docs/adr/0001-first.md", "docs/adr/0003-a.md");
    let main = "refs/heads/main";
    // Each `refs/made/` commit is where a step below moves a branch: docfit
    // reads no such ref.
    let mut stream = [
        commit_of(main, &[], &[first]),
        commit_of("refs/heads/other", &[main], &[b]),
        // One that added an ADR of a number no other has: never named.
        commit_of(
            "refs/heads/zero",
            &[main],
            &[first, "docs/adr/0000-zero.md"],
        ),
        commit_of("refs/made/mine", &[main], &[first, a]),
        commit_of("refs/made/landed", &[main], &[first, b]),
        commit_of(
            "refs/made/merged",
            &["refs/made/mine", "refs/made/landed"],
            &[first, a, b],
        ),
        commit_of(
            "refs/made/renumbered",
            &["refs/made/merged"],
            &[first, b, renumbered],
        ),
        commit_of(
            "refs/made/renamed",
            &["refs/made/renumbered"],
            &["docs/adr/0001-one.md", b, renumbered],
        ),
        format!("reset refs/remotes/origin/main\nfrom {main}\n\n"),
    ]
    .concat();
    // Branches holding no document. Trees are read in the order of their ids:
    // of the trees here, those of 5 and 10 come first, that of 4 last.
    for n in [4, 5, 10] {
        let bare = format!("refs/heads/bare{n}");
        stream += &commit_of(&bare, &[main], &[&format!("{n}.txt")]);
    }
    let dir = imported(&stream, "main");
    let top = dir.path();
    // Each piece of advice, as its file, the other and its branches; green.
    let advised = |step: &str| -> Vec<Value> {
        let (code, answer) = check(top);
        assert_eq!(code, 0, "{step}: {answer}");
        let advice = answer["advice"].as_array().unwrap();
        for one in advice {
            assert_eq!(one["advice"], "adr_number_taken", "{step}: {answer}");
            let fix = one["fix"].as_str().unwrap();
            let next = answer["next"].as_str().unwrap();
            assert!(next.contains("`advice`"), "{step}: {next}");
            for said in [&one["file"], &one["other"], &one["branches"][0]] {
                let said = format!("`{}`", said.as_str().unwrap());
                assert!(fix.contains(&said), "{step}: {fix}");
            }
            assert!(fix.contains("`0003`"), "{step}: {fix}");
        }
        (advice.iter())
            .map(|o| json!([o["file"], o["other"], o["branches"]]))
            .collect()
    };
    let none: [Value; 0] = [];
    let target = "refs/remotes/origin/main";
    git(top, &["symbolic-ref", "refs/remotes/origin/HEAD", target]);

    // Two branches off one base, on either; and before the commit.
    git(top, &["switch", "-qc", "mine"]);
    assert_eq!(advised("no ADR added"), none);
    std::fs::write(top.join(a), "# x\n").unwrap();
    git(top, &["add", a]);
    assert_eq!(advised("staged"), [json!([a, b, ["other"]])]);
    git(top, &["reset", "-q", "--soft", "refs/made/mine"]);
    assert_eq!(advised("committed"), [json!([a, b, ["other"]])]);
    git(top, &["switch", "-q", "other"]);
    assert_eq!(advised("the other"), [json!([b, a, ["mine"]])]);

    // With no target, what each added since the two forked.
    git(top, &["symbolic-ref", "-d", "refs/remotes/origin/HEAD"]);
    assert_eq!(advised("no target"), [json!([b, a, ["mine"]])]);
    git(top, &["symbolic-ref", "refs/remotes/origin/HEAD", target]);

    // Landed as one commit of the target's own: the target holds the number,
    // and the branch is not named.
    git(top, &["update-ref", target, "refs/made/landed"]);
    git(top, &["switch", "-q", "mine"]);
    assert_eq!(advised("landed"), [json!([a, b, ["origin/main"]])]);

    // Merged with it: the fault, and no advice.
    let to = |made: &str| {
        git(
            top,
            &["reset", "-q", "--hard", &format!("refs/made/{made}")],
        )
    };
    to("merged");
    let (code, answer) = check(top);
    assert_eq!(code, 1, "{answer}");
    assert_eq!(answer["faults"][0]["fault"], "adr_number", "{answer}");
    assert_eq!(answer["advice"], json!([]), "{answer}");

    // Renumbered: neither the branch that landed nor one merged into HEAD,
    // which still holds the old name, is named.
    git(top, &["branch", "before"]);
    to("renumbered");
    assert_eq!(advised("renumbered"), none);

    // An ADR this change renames is held by the others, but not added.
    to("renamed");
    assert_eq!(advised("renamed"), none);
}

#[test]
fn an_unknown_kind_is_refused_with_the_kinds_listed() {
    let toml =
        "[documents]\n\"README.md\" = \"readme\"\n\"SPEC.md\" = \"spec\"\n\"x/*.md\" = \"notes\"\n";
    let dir = repo(&[("docfit.toml", toml), ("README.md", "r\n")]);
    let (code, answer) = check(dir.path());
    assert_eq!(code, 2, "{answer}");
    let errors = answer["error"].as_array().unwrap();
    assert_eq!(errors.len(), 2, "{answer}");
    assert_eq!(
        errors[0]["fault"],
        "`SPEC.md` names the kind `spec`, which docfit does not know"
    );
    assert_eq!(
        errors[0]["fix"],
        "give `SPEC.md` one of the kinds readme, agent, adr, glossary, design-note, skill, product"
    );
}

#[test]
fn a_repo_without_docfit_toml_is_refused_with_how_to_start_one() {
    let dir = repo(&[("README.md", "r\n")]);
    let (code, answer) = check(dir.path());
    assert_eq!(code, 2, "{answer}");
    assert!(
        answer["error"][0]["fix"]
            .as_str()
            .unwrap()
            .contains("[documents]"),
        "{answer}"
    );
}

#[test]
fn a_docfit_toml_docfit_cannot_read_is_refused_with_its_fix() {
    let dir = repo(&[("docfit.toml", ""), ("README.md", "r\n")]);
    for (toml, fix) in [
        ("[documents\n", "fix docfit.toml"),
        ("[other]\n", "add a `[documents]` table to docfit.toml"),
        (
            "[documents]\n\"docs/[a.md\" = \"agent\"\n",
            "fix `docs/[a.md` in docfit.toml",
        ),
        (
            "[documents]\n\"README.md\" = 1\n",
            "give `README.md` one of the kinds",
        ),
        (
            "[documents]\n\"README.md\" = { kind = \"readme\", size = 3 }\n",
            "give `README.md` one of the kinds readme, agent, adr, glossary, design-note, skill, product, as `\"<kind>\"` or `{ kind",
        ),
        (
            "[documents]\n\"README.md\" = { kind = \"readme\", line = 100 }\n",
            "give `README.md` one of the kinds readme, agent, adr, glossary, design-note, skill, product, as `\"<kind>\"` or `{ kind = \"<kind>\", bytes = <n>, paragraph = <n> }`",
        ),
        (
            "ignore = \"src/**\"\n[documents]\n",
            "write `ignore = [\"<glob>\", ...]`",
        ),
    ] {
        // One repo, its tracked docfit.toml rewritten for each case.
        std::fs::write(dir.path().join("docfit.toml"), toml).unwrap();
        let (code, answer) = check(dir.path());
        assert_eq!(code, 2, "{toml}: {answer}");
        assert!(
            answer["error"][0]["fix"].as_str().unwrap().starts_with(fix),
            "{toml}: {answer}"
        );
    }
}

#[test]
fn outside_a_git_repository_it_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let (code, answer) = check(dir.path());
    assert_eq!(code, 2, "{answer}");
    assert_eq!(
        answer["error"][0]["fix"],
        "run it in a git repository, or give one with `--repo`"
    );
}

#[test]
fn a_file_whose_name_says_its_kind_is_offered_that_kind() {
    let files = [
        ("docfit.toml", "[documents]\n"),
        ("a/README.md", ""),
        ("AGENTS.md", ""),
        ("GLOSSARY.md", ""),
    ];
    let (code, answer) = check(repo(&files).path());
    assert_eq!(code, 1, "{answer}");
    let kinds: Vec<_> = answer["faults"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| (f["file"].clone(), f["kinds"].clone()))
        .collect();
    assert_eq!(
        serde_json::json!(kinds),
        serde_json::json!([
            ["AGENTS.md", ["agent"]],
            ["GLOSSARY.md", ["glossary"]],
            ["a/README.md", ["readme"]]
        ])
    );
}

#[test]
fn without_git_on_path_it_is_refused_with_its_fix() {
    let dir = repo(&[("docfit.toml", README_ONLY), ("README.md", "r\n")]);
    let mut command = isolated(Command::new(env!("CARGO_BIN_EXE_docfit")), dir.path());
    let out = command
        .arg("check")
        .env("PATH", dir.path().join("no-bin"))
        .output()
        .unwrap();
    let answer: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(out.status.code(), Some(2), "{answer}");
    assert_eq!(answer["error"][0]["fix"], "install git, on PATH");
}

const BIG: &str = "[documents]\n\"README.md\" = { kind = \"readme\", bytes = 10, paragraph = 5 }\n";

fn baseline(dir: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(dir.join(".docfit/baseline.json")).unwrap())
        .unwrap()
}

/// Two paragraphs, of 2 and 7 characters: 12 bytes.
const TWO: &str = "ab\n\nabcdefg\n";

#[test]
fn over_its_budget_with_no_baseline_is_red() {
    let dir = repo(&[("docfit.toml", BIG), ("README.md", TWO)]);
    let (code, answer) = check(dir.path());
    assert_eq!(code, 1, "{answer}");
    let faults = answer["faults"].as_array().unwrap();
    assert_eq!(faults[0]["fault"], "over_budget");
    assert_eq!(
        (&faults[0]["size"], &faults[0]["limit"]),
        (&12.into(), &10.into())
    );
    assert_eq!(faults[1]["fault"], "paragraph_too_long");
    assert_eq!(faults[1]["line"], 3);
    assert_eq!(
        (&faults[1]["size"], &faults[1]["limit"]),
        (&7.into(), &5.into())
    );
    let fix = faults[1]["fix"].as_str().unwrap();
    assert!(
        fix.starts_with("split the paragraph at line 3 of `README.md` into paragraphs of at most 5 characters each (it is 7)"),
        "{fix}"
    );
    assert!(fix.contains("`docfit where README.md` suggests"), "{fix}");
    assert!(
        fix.contains("`docfit ratchet` writes .docfit/baseline.json"),
        "{fix}"
    );
}

/// The faults `docfit check` answers on a README of `text` under `toml`.
fn faults_of(toml: &str, text: &str) -> Value {
    let dir = repo(&[("docfit.toml", toml), ("README.md", text)]);
    check(dir.path()).1["faults"].clone()
}

#[test]
fn the_kinds_default_paragraph_budget_is_600_characters_its_lines_joined_on_a_space() {
    let over = format!("# r\n\n{}\n{}\n", "x".repeat(300), "x".repeat(300));
    let faults = faults_of(README_ONLY, &over);
    assert_eq!(faults.as_array().unwrap().len(), 1, "{faults}");
    assert_eq!(faults[0]["fault"], "paragraph_too_long");
    assert_eq!(
        (&faults[0]["line"], &faults[0]["size"], &faults[0]["limit"]),
        (&3.into(), &601.into(), &600.into())
    );
    let at = format!("# r\n\n{}\n{}\n", "x".repeat(300), "x".repeat(299));
    assert_eq!(faults_of(README_ONLY, &at), serde_json::json!([]));
    let items = format!("- {}\n- {}\n", "x".repeat(590), "x".repeat(590));
    assert_eq!(faults_of(README_ONLY, &items), serde_json::json!([]));
}

#[test]
fn a_fenced_code_block_is_no_paragraph() {
    let code = "let x = 1;\n".repeat(150);
    let text = format!(
        "# r\n\n```rust\n{code}```\n\n~~~\n{}\n~~~\n",
        "y".repeat(900)
    );
    assert_eq!(faults_of(README_ONLY, &text), serde_json::json!([]));
}

#[test]
fn an_entrys_paragraph_budget_holds() {
    let toml = "[documents]\n\"README.md\" = { kind = \"readme\", paragraph = 1000 }\n";
    assert_eq!(faults_of(toml, &"x".repeat(1000)), serde_json::json!([]));
    let faults = faults_of(toml, &"x".repeat(1001));
    assert_eq!(faults[0]["limit"], 1000, "{faults}");
}

#[test]
fn a_baseline_holding_a_line_holds_no_paragraph_and_ratchet_writes_it_anew() {
    let old = "{\"README.md\": {\"bytes\": 12, \"line\": 7}}\n";
    let dir = repo(&[
        ("docfit.toml", BIG),
        ("README.md", TWO),
        (".docfit/baseline.json", old),
    ]);
    let (code, answer) = check(dir.path());
    assert_eq!(code, 1, "{answer}");
    let faults = answer["faults"].as_array().unwrap();
    assert_eq!(faults.len(), 1, "{answer}");
    assert_eq!(
        (&faults[0]["fault"], &faults[0]["limit"]),
        (&"paragraph_too_long".into(), &5.into())
    );
    let (_, answer) = docfit(dir.path(), &["ratchet"]);
    assert_eq!(answer["changed"], true, "{answer}");
    assert_eq!(
        baseline(dir.path()),
        serde_json::json!({ "README.md": { "bytes": 12 } })
    );
    assert_eq!(check(dir.path()).0, 1);
}

#[test]
fn ratchet_never_raises_a_number() {
    let toml = "[documents]\n\"*.md\" = { kind = \"readme\", bytes = 10, paragraph = 5 }\n";
    let dir = repo(&[
        ("docfit.toml", toml),
        ("README.md", "abcdefghijkl\n"),
        ("A.md", "a\n"),
    ]);
    let (code, answer) = docfit(dir.path(), &["ratchet"]);
    assert_eq!(code, 0, "{answer}");
    assert_eq!(answer["changed"], true);
    let held = serde_json::json!({ "README.md": { "bytes": 13, "paragraph": 12 } });
    assert_eq!(answer["baseline"], held);
    assert_eq!(baseline(dir.path()), held);
    // Over budget but within the baseline: green.
    let (code, answer) = check(dir.path());
    assert_eq!(code, 0, "{answer}");

    // Grown past the baseline: red, each fix naming the size it is held at.
    std::fs::write(dir.path().join("README.md"), "abcdefghijklmn\n").unwrap();
    let (code, answer) = check(dir.path());
    assert_eq!(code, 1, "{answer}");
    let faults = answer["faults"].as_array().unwrap();
    assert_eq!(
        (&faults[0]["fault"], &faults[0]["limit"]),
        (&"over_budget".into(), &13.into())
    );
    assert!(
        faults[0]["fix"]
            .as_str()
            .unwrap()
            .contains("(it is 15, past the 13 .docfit/baseline.json holds it at)"),
        "{answer}"
    );
    assert_eq!(
        (&faults[1]["fault"], &faults[1]["limit"]),
        (&"paragraph_too_long".into(), &12.into())
    );
    assert!(
        faults[1]["fix"]
            .as_str()
            .unwrap()
            .contains("(it is 14, past the 12 .docfit/baseline.json holds it at)"),
        "{answer}"
    );
    assert!(
        !faults[1]["fix"].as_str().unwrap().contains("adopting"),
        "{answer}"
    );

    // Grown, and a new document over its budget: neither raises the baseline.
    std::fs::write(dir.path().join("A.md"), "abcdefghijklmn\n").unwrap();
    let (code, answer) = docfit(dir.path(), &["ratchet"]);
    assert_eq!((code, &answer["changed"]), (0, &false.into()), "{answer}");
    assert_eq!(
        baseline(dir.path()),
        serde_json::json!({ "README.md": { "bytes": 13, "paragraph": 12 } })
    );
    assert_eq!(check(dir.path()).0, 1);

    // Shrunk: lowered; its paragraph back within budget leaves the baseline.
    std::fs::write(dir.path().join("README.md"), "abc\n\nabc\n\nab\n").unwrap();
    std::fs::write(dir.path().join("A.md"), "a\n").unwrap();
    let (code, answer) = check(dir.path());
    assert_eq!(code, 0, "{answer}");
    assert!(
        answer["next"]
            .as_str()
            .unwrap()
            .starts_with("run `docfit ratchet`"),
        "{answer}"
    );
    let (_, answer) = docfit(dir.path(), &["ratchet"]);
    assert_eq!(answer["changed"], true, "{answer}");
    assert_eq!(
        baseline(dir.path()),
        serde_json::json!({ "README.md": { "bytes": 13 } })
    );
    let (code, answer) = check(dir.path());
    assert_eq!(code, 0, "{answer}");
    assert!(
        answer["next"]
            .as_str()
            .unwrap()
            .starts_with("nothing to do"),
        "{answer}"
    );

    // Within budget whole: the baseline is empty, and stays.
    std::fs::write(dir.path().join("README.md"), "ab\n").unwrap();
    docfit(dir.path(), &["ratchet"]);
    assert_eq!(baseline(dir.path()), serde_json::json!({}));
    std::fs::write(dir.path().join("README.md"), "abcdefghijklmn\n").unwrap();
    docfit(dir.path(), &["ratchet"]);
    assert_eq!(baseline(dir.path()), serde_json::json!({}));
}

#[test]
fn the_smallest_budget_of_the_matching_entries_holds() {
    let toml = "[documents]\n\"*.md\" = { kind = \"readme\", bytes = 10 }\n\"README.md\" = { kind = \"readme\", bytes = 3 }\n";
    let dir = repo(&[("docfit.toml", toml), ("README.md", "abcd\n")]);
    let (code, answer) = check(dir.path());
    assert_eq!(code, 1, "{answer}");
    assert_eq!(answer["faults"][0]["limit"], 3);
}

#[test]
fn a_baseline_or_document_it_cannot_read_is_refused() {
    let dir = repo(&[("docfit.toml", README_ONLY), ("README.md", "r\n")]);
    std::fs::create_dir(dir.path().join(".docfit")).unwrap();
    std::fs::write(
        dir.path().join(".docfit/baseline.json"),
        "{\"README.md\": 3}",
    )
    .unwrap();
    for command in ["check", "ratchet"] {
        let (code, answer) = docfit(dir.path(), &[command]);
        assert_eq!(code, 2, "{answer}");
        assert!(
            answer["error"][0]["fix"]
                .as_str()
                .unwrap()
                .starts_with("restore .docfit/baseline.json from git"),
            "{answer}"
        );
    }
    std::fs::remove_file(dir.path().join("README.md")).unwrap();
    let (code, answer) = check(dir.path());
    assert_eq!(code, 2, "{answer}");
    assert_eq!(
        answer["error"][0]["fix"],
        "restore `README.md` as UTF-8 text, or `git rm` it"
    );
}

#[cfg(unix)]
#[test]
fn a_baseline_it_cannot_read_or_write_is_refused() {
    let dir = repo(&[("docfit.toml", README_ONLY), ("README.md", "r\n")]);
    use std::os::unix::fs::PermissionsExt;
    let held = dir.path().join(".docfit");
    std::fs::create_dir(&held).unwrap();
    std::fs::set_permissions(&held, std::fs::Permissions::from_mode(0o555)).unwrap();
    let (code, answer) = docfit(dir.path(), &["ratchet"]);
    assert_eq!(code, 2, "{answer}");
    assert!(
        answer["error"][0]["fix"]
            .as_str()
            .unwrap()
            .ends_with("writable, then run it again"),
        "{answer}"
    );
    std::fs::set_permissions(&held, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::create_dir(held.join("baseline.json")).unwrap();
    let (code, answer) = check(dir.path());
    assert_eq!(code, 2, "{answer}");
    assert_eq!(
        answer["error"][0]["fix"],
        "make .docfit/baseline.json readable, or restore it from git"
    );
}

#[test]
fn at_its_budget_exactly_is_within_it() {
    // Two paragraphs of 7, the first reported; 17 bytes, not past a baseline.
    let toml = "[documents]\n\"README.md\" = { kind = \"readme\", bytes = 10, paragraph = 6 }\n";
    let dir = repo(&[("docfit.toml", toml), ("README.md", "abcdefg\n\nabcdefg\n")]);
    let (_, answer) = check(dir.path());
    assert_eq!(answer["faults"][1]["line"], 1, "{answer}");
    assert!(
        answer["faults"][0]["fix"]
            .as_str()
            .unwrap()
            .contains("(it is 17): "),
        "{answer}"
    );
    docfit(dir.path(), &["ratchet"]);
    // Shrunk to its byte budget exactly: that measure leaves the baseline.
    std::fs::write(dir.path().join("README.md"), "abcdefg\n\nb").unwrap();
    docfit(dir.path(), &["ratchet"]);
    assert_eq!(
        baseline(dir.path()),
        serde_json::json!({ "README.md": { "paragraph": 7 } })
    );
}

const POINTED: &str = "[documents]\n\"README.md\" = \"readme\"\n\"docs/**/*.md\" = \"agent\"\n";

/// The `broken_pointer` faults of `readme` (and `docs/agents/a.md`, `guide`),
/// each as (file, line, "<pointer> -> <missing>").
fn broken(readme: &str, guide: &str) -> Vec<(String, u64, String)> {
    let dir = repo(&[
        ("docfit.toml", POINTED),
        ("README.md", readme),
        ("docs/agents/a.md", guide),
        ("docs/adr/0001-one.md", "x\n"),
        ("src/main.rs", "fn main() {}\n"),
    ]);
    let (code, answer) = check(dir.path());
    let faults: Vec<_> = answer["faults"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["fault"] == "broken_pointer")
        .map(|f| {
            let fix = f["fix"].as_str().unwrap();
            assert!(fix.contains(f["missing"].as_str().unwrap()), "{fix}");
            (
                f["file"].as_str().unwrap().to_string(),
                f["line"].as_u64().unwrap(),
                format!(
                    "{} -> {}",
                    f["pointer"].as_str().unwrap(),
                    f["missing"].as_str().unwrap()
                ),
            )
        })
        .collect();
    assert_eq!(code, if faults.is_empty() { 0 } else { 1 }, "{answer}");
    faults
}

fn at(file: &str, line: u64, missing: &str) -> (String, u64, String) {
    (file.to_string(), line, missing.to_string())
}

#[test]
fn a_backticked_path_that_exists_is_green_and_one_that_does_not_red() {
    let readme = "Run `src/main.rs:1`, see `docs/agents/`, `docfit.toml` and `docs/adr`.\n\
        Not paths: `docfit --help`, `*.md`, `<dir>/x`, `~/a/b`, `/usr/bin`, `.md`, `Kind::ALL`, `a.b`, `nowhere.md:x`.\n\
        Gone: `src/gone.rs` and `notes.toml`.\n";
    assert_eq!(
        broken(
            readme,
            "Here `a.md`, from the top `README.md`; not `b.md`.\n"
        ),
        [
            at("README.md", 3, "src/gone.rs -> src/gone.rs"),
            at("README.md", 3, "notes.toml -> notes.toml"),
            at("docs/agents/a.md", 1, "b.md -> b.md"),
        ]
    );
}

#[test]
fn a_backticked_name_with_a_slash_points_only_into_what_git_tracks_at_its_first_segment() {
    let readme = "Names: `google/siglip2-base-patch16-224`, `origin/proving`, `foo/bar`, `models/`.\n\
        Gone: `src/missing.rs`, `docs/adr/0099-x.md`, `src/gone`, `foo/bar.rs`.\n";
    assert_eq!(
        broken(
            readme,
            "Here `adr/`, `agents/x`, `a.md/x`, `../adr/0002`; not `origin/main`.\n"
        ),
        [
            at("README.md", 2, "src/missing.rs -> src/missing.rs"),
            at("README.md", 2, "docs/adr/0099-x.md -> docs/adr/0099-x.md"),
            at("README.md", 2, "src/gone -> src/gone"),
            at("README.md", 2, "foo/bar.rs -> foo/bar.rs"),
            at("docs/agents/a.md", 1, "a.md/x -> a.md/x"),
            at("docs/agents/a.md", 1, "../adr/0002 -> ../adr/0002"),
        ]
    );
}

#[test]
fn a_link_to_a_missing_file_is_red_and_a_url_is_not_checked() {
    let readme = "[a](docs/agents/a.md#top), [`src`](src/), [t](</src/main.rs> \"title\")\n\
        [web](https://example.com/x.md), [mail](mailto:a@b.c), [anchor](#here)\n\
        ```\n[in a fence](nowhere.md) `nowhere.md`\n```\n\
        [gone](docs/gone.md)\n";
    let guide =
        "[up](../../README.md), [adr](../adr/0001-one.md), [out](../../../x.md), [no](c.md)\n";
    assert_eq!(
        broken(readme, guide),
        [
            at("README.md", 6, "docs/gone.md -> docs/gone.md"),
            at("docs/agents/a.md", 1, "../../../x.md -> ../../../x.md"),
            at("docs/agents/a.md", 1, "c.md -> docs/agents/c.md"),
        ]
    );
}

#[test]
fn a_pointer_git_ignores_is_a_generated_path_and_no_fault() {
    let dir = repo(&[
        ("docfit.toml", POINTED),
        (".gitignore", "/gen/\n/tool/out\n"),
        (
            "README.md",
            "Made: `gen/out.json`, `gen/`, `tool/out`, `tool/out/x.json`, [link](gen/a.md).\n\
             Typos: `gne/out.json`, `tool/typo`, `src/missing.rs`; a name: `gne/out`.\n",
        ),
        ("docs/agents/a.md", "From here `../../gen/b.md`.\n"),
        ("tool/config.toml", "x = 1\n"),
        ("src/main.rs", "fn main() {}\n"),
    ]);
    let (code, answer) = check(dir.path());
    let faults: Vec<_> = answer["faults"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| (f["line"].as_u64().unwrap(), f["pointer"].as_str().unwrap()))
        .collect();
    assert_eq!(
        faults,
        [(2, "gne/out.json"), (2, "tool/typo"), (2, "src/missing.rs")],
        "{answer}"
    );
    assert_eq!(code, 1);
}

#[test]
fn an_adr_named_by_a_number_with_no_file_of_it_is_red() {
    let readme =
        "Per ADR 0001 and ADR-1, ADRs, `ADR 0002`, BADR 0003, ADR 0004x, ADR-.\nBut ADR 0009.\n";
    assert_eq!(
        broken(readme, "Or ADR-0010.\n"),
        [
            at("README.md", 2, "ADR 0009 -> docs/adr/0009-*"),
            at("docs/agents/a.md", 1, "ADR-0010 -> docs/adr/0010-*"),
        ]
    );
}

#[test]
fn init_registers_each_file_by_its_place_and_holds_the_rest_to_rehome_green_that_day() {
    let big = "xx\n\n".repeat(1250);
    let dir = repo(&[
        ("README.md", &big),
        ("CLAUDE.md", "c\n"),
        ("AGENTS.md", "a\n"),
        ("docs/agents/tracker.md", "t\n"),
        ("docs/adr/0001-one.md", "d\n"),
        ("GLOSSARY.md", "g\n"),
        ("SPEC.md", "spec\n"),
    ]);
    let (code, answer) = docfit(dir.path(), &["init"]);
    assert_eq!(code, 0, "{answer}");
    assert_eq!(
        answer["registered"],
        serde_json::json!({
            "AGENTS.md": "agent", "CLAUDE.md": "agent", "GLOSSARY.md": "glossary",
            "README.md": "readme", "docs/adr/0001-one.md": "adr", "docs/agents/tracker.md": "agent"
        })
    );
    let rehome = answer["rehome"].as_array().unwrap();
    assert_eq!(rehome.len(), 1, "{answer}");
    assert_eq!(rehome[0]["file"], "SPEC.md");
    assert_eq!(rehome[0]["size"], 5);
    assert_eq!(
        rehome[0]["kinds"],
        serde_json::json!([
            "readme",
            "agent",
            "adr",
            "glossary",
            "design-note",
            "skill",
            "product"
        ])
    );
    assert_eq!(answer["faults"], serde_json::json!([]), "{answer}");
    assert_eq!(answer["changed"], true);
    assert_eq!(
        answer["next"],
        "commit docfit.toml and .docfit/baseline.json, then `docfit check`; register a file in `rehome` under a kind where one fits it"
    );
    assert_eq!(
        baseline(dir.path()),
        serde_json::json!({ "README.md": { "bytes": 5000 }, "SPEC.md": { "rehome": 5 } })
    );
    assert_eq!(answer["baseline"], baseline(dir.path()));
    let (code, checked) = check(dir.path());
    assert_eq!(code, 0, "{checked}");
    assert_eq!(checked["faults"], serde_json::json!([]), "{checked}");

    let toml = std::fs::read_to_string(dir.path().join("docfit.toml")).unwrap();
    let (code, again) = docfit(dir.path(), &["init"]);
    assert_eq!(code, 0, "{again}");
    assert_eq!(again["registered"], serde_json::json!({}), "{again}");
    assert_eq!(again["rehome"], serde_json::json!([]), "{again}");
    assert_eq!(again["changed"], false, "{again}");
    assert_eq!(again["next"], "nothing to adopt: run `docfit check`");
    assert_eq!(
        std::fs::read_to_string(dir.path().join("docfit.toml")).unwrap(),
        toml
    );

    std::fs::write(dir.path().join("SPEC.md"), "spec!\n").unwrap();
    let (code, checked) = check(dir.path());
    assert_eq!(code, 1, "{checked}");
    assert_eq!(checked["faults"][0]["file"], "SPEC.md");
    assert_eq!(checked["faults"][0]["fault"], "rehome_grew");
    assert_eq!(checked["faults"][0]["size"], 6);
    assert_eq!(checked["faults"][0]["limit"], 5);
    assert_eq!(
        checked["faults"][0]["fix"],
        "cut `SPEC.md` back to at most 5 bytes (it is 6), the size .docfit/baseline.json holds it at to rehome: move its content to the documents whose kinds it holds, or register it under a kind"
    );

    std::fs::write(dir.path().join("notes.md"), "n\n").unwrap();
    std::fs::write(dir.path().join("SPEC.md"), "sp\n").unwrap();
    git(dir.path(), &["add", "-A"]);
    let (code, checked) = check(dir.path());
    assert_eq!(code, 1, "{checked}");
    assert_eq!(checked["faults"].as_array().unwrap().len(), 1, "{checked}");
    assert_eq!(checked["faults"][0]["fault"], "unregistered");
    assert_eq!(checked["faults"][0]["file"], "notes.md");
    docfit(dir.path(), &["ratchet"]);
    assert_eq!(
        baseline(dir.path())["SPEC.md"],
        serde_json::json!({ "rehome": 3 })
    );
    assert_eq!(baseline(dir.path()).get("notes.md"), None);

    git(dir.path(), &["rm", "-qf", "SPEC.md", "notes.md"]);
    let (code, checked) = check(dir.path());
    assert_eq!(code, 0, "{checked}");
    assert!(
        checked["next"]
            .as_str()
            .unwrap()
            .starts_with("run `docfit ratchet`"),
        "{checked}"
    );
    let (_, ratcheted) = docfit(dir.path(), &["ratchet"]);
    assert_eq!(ratcheted["changed"], true);
    assert_eq!(
        baseline(dir.path()),
        serde_json::json!({ "README.md": { "bytes": 5000 } })
    );
}

#[test]
fn init_registers_a_directory_whose_place_says_the_kind_by_a_glob_so_an_adr_added_later_is_green() {
    let dir = repo(&[
        ("README.md", "r\n"),
        ("docs/adr/0001-one.md", "d\n"),
        ("docs/agents/tracker.md", "t\n"),
        ("skills/x/SKILL.md", "s\n"),
        ("skills/x/references/a.md", "a\n"),
    ]);
    let (code, answer) = docfit(dir.path(), &["init"]);
    assert_eq!(code, 0, "{answer}");
    let toml = std::fs::read_to_string(dir.path().join("docfit.toml")).unwrap();
    assert!(
        toml.ends_with(
            "[documents]\n\"README.md\" = \"readme\"\n\"docs/adr/*.md\" = \"adr\"\n\"docs/agents/*.md\" = \"agent\"\n\"skills/x/*.md\" = \"skill\"\n\"skills/x/references/*.md\" = \"skill\"\n"
        ),
        "{toml}"
    );

    std::fs::write(dir.path().join("docs/adr/0002-two.md"), "e\n").unwrap();
    git(dir.path(), &["add", "-A"]);
    let (code, checked) = check(dir.path());
    assert_eq!(code, 0, "{checked}");
    assert_eq!(checked["documents"]["docs/adr/0002-two.md"], "adr");
}

#[test]
fn init_adds_after_the_last_entry_a_directorys_glob_or_a_path_where_the_glob_would_give_a_file_two_kinds()
 {
    let entries = "[documents]\n\"docs/adr/0001-one.md\" = \"adr\"\n\"docs/agents/map.md\" = \"design-note\"\n";
    let later = "[later]\nx = 1\n";
    let dir = repo(&[
        ("docfit.toml", &format!("{entries}{later}")),
        ("AGENTS.md", "a\n"),
        ("docs/adr/0001-one.md", "d\n"),
        ("docs/adr/0002-two.md", "e\n"),
        ("docs/agents/map.md", "m\n"),
        ("docs/agents/tracker.md", "t\n"),
        ("old/adr/0003-three.md", "f\n"),
        ("old/adr/README.md", "r\n"),
        ("tool/SKILL.md", "s\n"),
    ]);
    let (code, answer) = docfit(dir.path(), &["init"]);
    assert_eq!(code, 0, "{answer}");
    let written = std::fs::read_to_string(dir.path().join("docfit.toml")).unwrap();
    let mut added = String::new();
    for (line, why) in [
        ("\"AGENTS.md\" = \"agent\"\n", "its name says its kind"),
        (
            "\"docs/adr/*.md\" = \"adr\"\n",
            "the glob, beside an ADR listed by its path",
        ),
        (
            "\"docs/agents/tracker.md\" = \"agent\"\n",
            "by path: an entry gives a file beside it another kind",
        ),
        (
            "\"old/adr/0003-three.md\" = \"adr\"\n",
            "by path: the name of a file beside it says another kind",
        ),
        (
            "\"old/adr/README.md\" = \"readme\"\n",
            "by path: its directory says another kind",
        ),
        (
            "\"tool/SKILL.md\" = \"skill\"\n",
            "by path: its directory says no kind",
        ),
    ] {
        assert!(written.contains(line), "{why}: {line}{written}");
        added += line;
    }
    assert_eq!(
        written,
        format!("{entries}{added}{later}"),
        "after the last entry, though a table follows with no blank line"
    );
    let (code, checked) = check(dir.path());
    assert_eq!(code, 0, "{checked}");
}

#[test]
fn init_keeps_what_is_registered_and_adds_only_what_is_not() {
    let toml = "# ours\n[documents]\n\"README.md\" = { kind = \"readme\", bytes = 100 }\n\n[other]\nx = 1\n";
    let big = "yy\n\n".repeat(750);
    let dir = repo(&[
        ("docfit.toml", toml),
        ("README.md", "r\n"),
        ("CLAUDE.md", &big),
    ]);
    let (code, answer) = docfit(dir.path(), &["init"]);
    assert_eq!(code, 0, "{answer}");
    assert_eq!(
        answer["registered"],
        serde_json::json!({ "CLAUDE.md": "agent" })
    );
    assert_eq!(answer["rehome"], serde_json::json!([]));
    assert_eq!(answer["changed"], true);
    let written = std::fs::read_to_string(dir.path().join("docfit.toml")).unwrap();
    assert_eq!(
        written,
        "# ours\n[documents]\n\"README.md\" = { kind = \"readme\", bytes = 100 }\n\"CLAUDE.md\" = \"agent\"\n\n[other]\nx = 1\n"
    );
    assert_eq!(
        baseline(dir.path()),
        serde_json::json!({ "CLAUDE.md": { "bytes": 3000 } })
    );
    let (code, checked) = check(dir.path());
    assert_eq!(code, 0, "{checked}");
    assert_eq!(checked["documents"]["CLAUDE.md"], "agent");
}

#[test]
fn init_refuses_a_docfit_toml_it_cannot_read_and_writes_nothing() {
    let dir = repo(&[("docfit.toml", "[documents\n"), ("README.md", "r\n")]);
    let (code, answer) = docfit(dir.path(), &["init"]);
    assert_eq!(code, 2, "{answer}");
    assert!(
        answer["error"][0]["fault"]
            .as_str()
            .unwrap()
            .contains("not TOML")
    );
    assert!(!dir.path().join(".docfit").exists());
}

#[test]
fn init_refuses_a_documents_table_it_cannot_add_a_line_to() {
    let toml = "documents = { \"README.md\" = \"readme\" }\n";
    let dir = repo(&[
        ("docfit.toml", toml),
        ("README.md", "r\n"),
        ("CLAUDE.md", "c\n"),
    ]);
    let (code, answer) = docfit(dir.path(), &["init"]);
    assert_eq!(code, 2, "{answer}");
    assert_eq!(
        answer["error"][0]["fix"],
        "write `documents` in docfit.toml as a `[documents]` table, a line per glob"
    );
    assert_eq!(
        std::fs::read_to_string(dir.path().join("docfit.toml")).unwrap(),
        toml
    );
}

#[test]
fn a_tracked_file_gone_from_the_working_tree_is_refused_with_its_fix() {
    let dir = repo(&[
        ("docfit.toml", README_ONLY),
        ("README.md", "r\n"),
        ("SPEC.md", "s\n"),
    ]);
    std::fs::remove_file(dir.path().join("SPEC.md")).unwrap();
    for command in ["check", "ratchet", "init"] {
        let (code, answer) = docfit(dir.path(), &[command]);
        assert_eq!(code, 2, "{command}: {answer}");
        assert_eq!(
            answer["error"][0]["fix"],
            "restore `SPEC.md`, or `git rm` it"
        );
    }
}

#[test]
fn init_on_a_repo_with_a_baseline_leaves_it_and_answers_what_check_would() {
    let dir = repo(&[
        ("docfit.toml", "[other]\nx = 1"),
        (".docfit/baseline.json", "{}\n"),
        ("README.md", "r\n"),
        ("notes.md", "n\n"),
    ]);
    let (code, answer) = docfit(dir.path(), &["init"]);
    assert_eq!(code, 0, "{answer}");
    assert_eq!(
        answer["registered"],
        serde_json::json!({ "README.md": "readme" })
    );
    assert_eq!(answer["rehome"], serde_json::json!([]));
    assert_eq!(answer["faults"][0]["fault"], "unregistered", "{answer}");
    assert_eq!(answer["faults"][0]["file"], "notes.md");
    assert_eq!(answer["next"], answer["faults"][0]["fix"]);
    assert_eq!(answer["changed"], true);
    assert_eq!(
        std::fs::read_to_string(dir.path().join("docfit.toml")).unwrap(),
        "[other]\nx = 1\n\n[documents]\n\"README.md\" = \"readme\"\n"
    );
    assert_eq!(baseline(dir.path()), serde_json::json!({}));
}

#[test]
fn a_docfit_toml_it_cannot_read_is_refused_with_its_fix() {
    let dir = repo(&[("README.md", "r\n")]);
    std::fs::create_dir(dir.path().join("docfit.toml")).unwrap();
    for command in ["check", "init"] {
        let (code, answer) = docfit(dir.path(), &[command]);
        assert_eq!(code, 2, "{command}: {answer}");
        assert_eq!(
            answer["error"][0]["fix"],
            "make docfit.toml readable UTF-8 text, or restore it from git"
        );
    }
}

#[test]
fn init_holds_the_broken_pointers_present_so_check_is_green_on_them_that_day() {
    let readme = "# r\n\nSee `docs/gone.md`. Then read on.\n";
    let dir = repo(&[("README.md", readme), ("src/main.rs", "fn main() {}\n")]);
    let (code, answer) = docfit(dir.path(), &["init"]);
    assert_eq!(code, 0, "{answer}");
    assert_eq!(answer["faults"], serde_json::json!([]), "{answer}");
    assert_eq!(
        baseline(dir.path()),
        serde_json::json!({ "README.md": { "pointers": ["docs/gone.md"] } })
    );
    std::fs::write(dir.path().join("README.md"), "# r\n\nSee `docs/gone.md`.\n").unwrap();
    let (code, checked) = check(dir.path());
    assert_eq!(code, 0, "{checked}");

    let two = "# r\n\nSee `docs/gone.md`.\nAnd `docs/lost.md`.\n";
    std::fs::write(dir.path().join("README.md"), two).unwrap();
    let (code, checked) = check(dir.path());
    assert_eq!(code, 1, "{checked}");
    let faults = checked["faults"].as_array().unwrap();
    assert_eq!(faults.len(), 1, "{checked}");
    assert_eq!(faults[0]["fault"], "broken_pointer");
    assert_eq!(faults[0]["pointer"], "docs/lost.md");
    docfit(dir.path(), &["ratchet"]);
    assert_eq!(
        baseline(dir.path()),
        serde_json::json!({ "README.md": { "pointers": ["docs/gone.md"] } }),
        "ratchet never holds a pointer broken after adoption"
    );

    std::fs::write(dir.path().join("README.md"), "# r\n\nSee `src/main.rs`.\n").unwrap();
    let (code, checked) = check(dir.path());
    assert_eq!(code, 0, "{checked}");
    assert!(
        checked["next"]
            .as_str()
            .unwrap()
            .starts_with("run `docfit ratchet`"),
        "{checked}"
    );
    let (_, ratcheted) = docfit(dir.path(), &["ratchet"]);
    assert_eq!(ratcheted["changed"], true);
    assert_eq!(baseline(dir.path()), serde_json::json!({}));

    std::fs::write(dir.path().join("README.md"), readme).unwrap();
    let (code, checked) = check(dir.path());
    assert_eq!(
        code, 1,
        "a pointer dropped from the baseline is red again: {checked}"
    );
}

#[test]
fn a_skill_md_and_the_files_beside_it_under_skills_register_as_skill() {
    let dir = repo(&[
        ("README.md", "r\n"),
        ("roles/coder/skills/tdd/SKILL.md", "s\n"),
        ("roles/coder/skills/tdd/references/loop.md", "l\n"),
        ("tools/SKILL.md", "t\n"),
        ("skills.md", "x\n"),
    ]);
    let (code, answer) = docfit(dir.path(), &["init"]);
    assert_eq!(code, 0, "{answer}");
    assert_eq!(
        answer["registered"],
        serde_json::json!({
            "README.md": "readme",
            "roles/coder/skills/tdd/SKILL.md": "skill",
            "roles/coder/skills/tdd/references/loop.md": "skill",
            "tools/SKILL.md": "skill"
        })
    );
    assert_eq!(answer["rehome"][0]["file"], "skills.md");
    let (code, checked) = check(dir.path());
    assert_eq!(code, 0, "{checked}");
    assert_eq!(checked["documents"]["tools/SKILL.md"], "skill");
}

#[test]
fn a_skills_default_budget_is_6144_bytes() {
    let toml = "[documents]\n\"SKILL.md\" = \"skill\"\n";
    let text = "xx\n\n".repeat(1536);
    let dir = repo(&[("docfit.toml", toml), ("SKILL.md", &text)]);
    assert_eq!(check(dir.path()).0, 0);
    std::fs::write(dir.path().join("SKILL.md"), text + "x").unwrap();
    let (code, answer) = check(dir.path());
    assert_eq!(code, 1, "{answer}");
    assert_eq!(answer["faults"][0]["limit"], 6144);
}

#[test]
fn a_product_document_has_no_default_size_and_an_entrys_bytes_holds() {
    let big = "xx\n\n".repeat(12_500);
    let toml = "[documents]\n\"docs/*.md\" = \"product\"\n";
    let dir = repo(&[("docfit.toml", toml), ("docs/appstore.md", &big)]);
    let (code, answer) = check(dir.path());
    assert_eq!(code, 0, "{answer}");
    assert_eq!(answer["documents"]["docs/appstore.md"], "product");

    let toml = "[documents]\n\"docs/*.md\" = { kind = \"product\", bytes = 20000 }\n";
    let at = "xx\n\n".repeat(5000);
    let dir = repo(&[("docfit.toml", toml), ("docs/appstore.md", &at)]);
    assert_eq!(check(dir.path()).0, 0);
    std::fs::write(dir.path().join("docs/appstore.md"), at + "x").unwrap();
    let (code, answer) = check(dir.path());
    assert_eq!(code, 1, "{answer}");
    assert_eq!(answer["faults"][0]["fault"], "over_budget");
    assert_eq!(answer["faults"][0]["limit"], 20000);

    let long = "x".repeat(601);
    let dir = repo(&[("docfit.toml", toml), ("docs/appstore.md", &long)]);
    let (_, answer) = check(dir.path());
    assert_eq!(
        answer["faults"][0]["fault"], "paragraph_too_long",
        "{answer}"
    );
}

#[test]
fn an_ignored_file_is_no_fault_and_held_by_no_baseline_entry() {
    let toml = "ignore = [\"src/**\"]\n[documents]\n\"README.md\" = \"readme\"\n";
    let dir = repo(&[
        ("docfit.toml", toml),
        ("README.md", "see `src/help.md`\n"),
        ("src/help.md", &"x".repeat(9000)),
        ("src/main.rs", "fn main() {}\n"),
    ]);
    let (code, answer) = check(dir.path());
    assert_eq!(code, 0, "{answer}");
    assert_eq!(answer["faults"], serde_json::json!([]));
    assert_eq!(answer["documents"].get("src/help.md"), None);
    let (code, ratcheted) = docfit(dir.path(), &["ratchet"]);
    assert_eq!(code, 0, "{ratcheted}");
    assert_eq!(ratcheted["baseline"], serde_json::json!({}));

    let both = "ignore = [\"src/**\"]\n[documents]\n\"**/*.md\" = \"readme\"\n";
    std::fs::write(dir.path().join("docfit.toml"), both).unwrap();
    let (code, answer) = check(dir.path());
    assert_eq!(code, 0, "{answer}");
    assert_eq!(answer["documents"].get("src/help.md"), None);
}

#[test]
fn the_fits_records_are_ignored_without_any_entry() {
    let dir = repo(&[
        ("docfit.toml", README_ONLY),
        ("README.md", "r\n"),
        (".slimfit/x.md", "x\n"),
        (".truefit/y/z.md", "x\n"),
    ]);
    let (code, answer) = check(dir.path());
    assert_eq!(code, 0, "{answer}");
    let (_, adopted) = docfit(dir.path(), &["init"]);
    assert_eq!(adopted["ignored"], serde_json::json!([]), "{adopted}");
}

#[test]
fn init_ignores_the_markdown_under_source_and_fixture_directories_and_lists_each_glob() {
    let dir = repo(&[
        ("README.md", "r\n"),
        ("crates/cli/src/help.md", "h\n"),
        ("crates/cli/src/topics/a.md", "a\n"),
        ("crates/cli/src/scaffold/CLAUDE.md", "c\n"),
        ("tests/fixtures/f.md", "f\n"),
        ("docs/guide.md", "g\n"),
    ]);
    let (code, answer) = docfit(dir.path(), &["init"]);
    assert_eq!(code, 0, "{answer}");
    assert_eq!(
        answer["ignored"],
        serde_json::json!([
            { "glob": "crates/cli/src/**", "files": ["crates/cli/src/help.md", "crates/cli/src/scaffold/CLAUDE.md", "crates/cli/src/topics/a.md"] },
            { "glob": "tests/**", "files": ["tests/fixtures/f.md"] }
        ])
    );
    assert_eq!(
        answer["registered"],
        serde_json::json!({ "README.md": "readme" })
    );
    assert_eq!(answer["rehome"].as_array().unwrap().len(), 1, "{answer}");
    assert_eq!(answer["rehome"][0]["file"], "docs/guide.md");
    let toml = std::fs::read_to_string(dir.path().join("docfit.toml")).unwrap();
    assert!(
        toml.starts_with("ignore = [\"crates/cli/src/**\", \"tests/**\"]\n\n# "),
        "{toml}"
    );
    assert_eq!(check(dir.path()).0, 0);
    let (_, again) = docfit(dir.path(), &["init"]);
    assert_eq!(again["ignored"], serde_json::json!([]), "{again}");
    assert_eq!(again["changed"], false, "{again}");
}

#[test]
fn init_adds_to_an_ignore_already_written_and_leaves_a_directory_an_entry_registers() {
    let toml = "# ours\nignore = [\n  \"vendor/**\",\n]\n\n[documents]\n\"README.md\" = \"readme\"\n\"lib/src/guide.md\" = \"readme\"\n";
    let dir = repo(&[
        ("docfit.toml", toml),
        ("README.md", "r\n"),
        ("lib/src/guide.md", "g\n"),
        ("lib/src/other.md", "o\n"),
        ("app/test/x.md", "x\n"),
    ]);
    let (code, answer) = docfit(dir.path(), &["init"]);
    assert_eq!(code, 0, "{answer}");
    assert_eq!(
        answer["ignored"],
        serde_json::json!([{ "glob": "app/test/**", "files": ["app/test/x.md"] }])
    );
    assert_eq!(answer["rehome"][0]["file"], "lib/src/other.md", "{answer}");
    let written = std::fs::read_to_string(dir.path().join("docfit.toml")).unwrap();
    assert_eq!(
        written,
        "# ours\nignore = [\"vendor/**\", \"app/test/**\"]\n\n[documents]\n\"README.md\" = \"readme\"\n\"lib/src/guide.md\" = \"readme\"\n"
    );
}

#[test]
fn init_refuses_an_ignore_it_cannot_add_a_glob_to_and_writes_nothing() {
    let toml = "\"ignore\" = []\n[documents]\n";
    let dir = repo(&[("docfit.toml", toml), ("src/help.md", "h\n")]);
    let (code, answer) = docfit(dir.path(), &["init"]);
    assert_eq!(code, 2, "{answer}");
    assert!(
        answer["error"][0]["fix"]
            .as_str()
            .unwrap()
            .starts_with("write `ignore = [...]` in docfit.toml at the start of a line"),
        "{answer}"
    );
    assert_eq!(
        std::fs::read_to_string(dir.path().join("docfit.toml")).unwrap(),
        toml
    );
    assert!(!dir.path().join(".docfit").exists());
}

#[test]
fn init_writes_ignore_before_a_first_table_on_the_first_line() {
    let dir = repo(&[
        ("docfit.toml", README_ONLY),
        ("README.md", "r\n"),
        ("src/help.md", "h\n"),
    ]);
    let (code, answer) = docfit(dir.path(), &["init"]);
    assert_eq!(code, 0, "{answer}");
    assert_eq!(
        std::fs::read_to_string(dir.path().join("docfit.toml")).unwrap(),
        format!("ignore = [\"src/**\"]\n\n{README_ONLY}")
    );
}

#[test]
fn ratchet_drops_a_held_pointer_once_git_ignores_it() {
    let readme = "# r\n\nSee `.claude/skills/` and `.claude/gone.md`.\n";
    let dir = repo(&[
        ("README.md", readme),
        (".claude/settings.json", "{}\n"),
        ("src/main.rs", "fn main() {}\n"),
    ]);
    let (code, answer) = docfit(dir.path(), &["init"]);
    assert_eq!(code, 0, "{answer}");
    let held =
        serde_json::json!({ "README.md": { "pointers": [".claude/gone.md", ".claude/skills/"] } });
    assert_eq!(baseline(dir.path()), held);

    std::fs::write(dir.path().join(".gitignore"), "/.claude/skills/\n").unwrap();
    git(dir.path(), &["add", ".gitignore"]);
    let (code, checked) = check(dir.path());
    assert_eq!(code, 0, "{checked}");
    assert!(
        checked["next"]
            .as_str()
            .unwrap()
            .starts_with("run `docfit ratchet`"),
        "{checked}"
    );
    let (_, ratcheted) = docfit(dir.path(), &["ratchet"]);
    assert_eq!(ratcheted["changed"], true, "{ratcheted}");
    assert_eq!(
        baseline(dir.path()),
        serde_json::json!({ "README.md": { "pointers": [".claude/gone.md"] } })
    );
}

#[test]
fn a_dry_run_answers_what_the_write_would_and_writes_nothing() {
    let toml = "local_issue_refs = [\"rollmind\"]\n[documents]\n";
    for write in [&["init"][..], &["ratchet", "--local-refs"]] {
        let dir = repo(&[
            ("docfit.toml", toml),
            ("README.md", "r\n"),
            ("SPEC.md", "spec rollmind#1\n"),
        ]);
        let (code, dry) = docfit(dir.path(), &[write, &["--dry-run"]].concat());
        assert_eq!((code, &dry["changed"]), (0, &true.into()), "{dry}");
        let config = || std::fs::read_to_string(dir.path().join("docfit.toml")).unwrap();
        assert_eq!(config(), toml, "{write:?}");
        assert!(!dir.path().join(".docfit").exists(), "{write:?}");

        assert_eq!(docfit(dir.path(), write), (0, dry.clone()), "{write:?}");
        assert_ne!(config(), toml, "{write:?}");
        assert_eq!(baseline(dir.path()), dry["baseline"], "{write:?}");
    }
}
