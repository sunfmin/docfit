//! `docfit check`, `ratchet`, `init` and `next` on local tracker refs: by the
//! rule, which needs no list, and by docfit 0.1.3's `local_issue_refs`, with
//! the upgrade from one to the other: their JSON and exit code.

mod common;

use common::{docfit, repo};
use serde_json::{Value, json};
use std::path::Path;

const ON: &str =
    "local_issue_refs = [\"rollmind\", \"lore\"]\n[documents]\n\"README.md\" = \"readme\"\n";

fn check(dir: &Path) -> (i32, Value) {
    docfit(dir, &["check"])
}

#[test]
fn a_new_ref_in_a_code_comment_is_red_naming_its_line_and_the_ref() {
    let dir = repo(&[
        ("docfit.toml", ON),
        (".docfit/baseline.json", "{}\n"),
        ("README.md", "r\n"),
        (
            "src/a.rs",
            "fn a() {}\n\n// fixes rollmind#38, see lore#7\n",
        ),
    ]);
    let (code, answer) = check(dir.path());
    assert_eq!(code, 1, "{answer}");
    let fault = &answer["faults"][0];
    assert_eq!(fault["file"], "src/a.rs");
    assert_eq!(fault["fault"], "local_ref");
    assert_eq!(
        fault["refs"],
        json!([{"line": 3, "ref": "rollmind#38"}, {"line": 3, "ref": "lore#7"}])
    );
    assert_eq!((&fault["size"], &fault["limit"]), (&json!(2), &json!(0)));
    let fix = fault["fix"].as_str().unwrap();
    assert!(
        fix.contains("replace it with what it points at: the person's words with who, date and where; or the command and the number it printed; or delete it"),
        "{fix}"
    );
    assert_eq!(answer["next"], fault["fix"]);
    let (_, answer) = docfit(dir.path(), &["ratchet"]);
    assert_eq!(
        (&answer["changed"], &answer["baseline"]),
        (&json!(false), &json!({}))
    );
}

#[test]
fn a_ref_with_an_owner_or_in_a_url_is_no_ref() {
    let text = "sunfmin/lore#25\nhttps://github.com/sunfmin/rollmind/issues/3\n";
    let dir = repo(&[
        ("docfit.toml", ON),
        (".docfit/baseline.json", "{}\n"),
        ("README.md", text),
    ]);
    let (code, answer) = check(dir.path());
    assert_eq!(code, 0, "{answer}");
}

#[test]
fn the_fits_records_what_ignore_matches_a_binary_file_and_a_tracked_file_gone_are_not_read() {
    let toml = format!("ignore = [\"vendor/**\"]\n{ON}");
    let dir = repo(&[
        ("docfit.toml", &toml),
        (".docfit/baseline.json", "{}\n"),
        ("README.md", "r\n"),
        (".slimfit/growth/x.json", "{\"serves\": \"rollmind#84\"}\n"),
        (".truefit/x.json", "{\"serves\": \"rollmind#84\"}\n"),
        ("vendor/a.c", "// rollmind#1\n"),
        ("a.bin", "\0rollmind#1\n"),
        ("src/gone.rs", "// rollmind#1\n"),
    ]);
    std::fs::remove_file(dir.path().join("src/gone.rs")).unwrap();
    let (code, answer) = check(dir.path());
    assert_eq!(code, 0, "the fault names the file that was read: {answer}");
}

#[test]
fn a_file_held_at_4_and_cut_to_3_is_green_and_ratchet_lowers_it_then_drops_it_at_0() {
    let refs = |n: usize| "// rollmind#1\n".repeat(n);
    let dir = repo(&[
        ("docfit.toml", ON),
        (
            ".docfit/baseline.json",
            "{\"src/a.rs\": {\"local_refs\": 4}}\n",
        ),
        ("README.md", "r\n"),
        ("src/a.rs", &refs(3)),
    ]);
    let (code, answer) = check(dir.path());
    assert_eq!(code, 0, "{answer}");
    let next = answer["next"].as_str().unwrap();
    assert!(
        next.starts_with("run `docfit ratchet`: a file shrank")
            && next.contains("docfit ratchet --local-refs"),
        "on local_issue_refs, a baseline that can tighten says ratchet beside the upgrade: {next}"
    );
    let (code, answer) = docfit(dir.path(), &["ratchet"]);
    assert_eq!(code, 0, "{answer}");
    assert_eq!(answer["baseline"], json!({"src/a.rs": {"local_refs": 3}}));

    std::fs::write(dir.path().join("src/a.rs"), refs(4)).unwrap();
    let (code, answer) = check(dir.path());
    assert_eq!(code, 1, "{answer}");
    assert_eq!(
        (
            &answer["faults"][0]["refs"][3],
            &answer["faults"][0]["limit"]
        ),
        (&json!({"line": 4, "ref": "rollmind#1"}), &json!(3))
    );

    std::fs::write(dir.path().join("src/a.rs"), "").unwrap();
    let (_, answer) = docfit(dir.path(), &["ratchet"]);
    assert_eq!(answer["baseline"], json!({}));
}

#[test]
fn a_hold_beside_a_budgets_and_a_rehome_is_kept_and_lowered() {
    let toml = "local_issue_refs = [\"rollmind\"]\n[documents]\n\"README.md\" = { kind = \"readme\", bytes = 10 }\n";
    let held = "{\"README.md\": {\"bytes\": 40, \"local_refs\": 2}, \"SPEC.md\": {\"rehome\": 40, \"local_refs\": 2}}\n";
    let dir = repo(&[
        ("docfit.toml", toml),
        (".docfit/baseline.json", held),
        ("README.md", "rollmind#1 rollmind#2 xxxxxxxxxx\n"),
        ("SPEC.md", "rollmind#1\n"),
    ]);
    let (code, answer) = check(dir.path());
    assert_eq!(code, 0, "{answer}");
    let (_, answer) = docfit(dir.path(), &["ratchet"]);
    assert_eq!(
        answer["baseline"],
        json!({"README.md": {"bytes": 33, "local_refs": 2}, "SPEC.md": {"rehome": 11, "local_refs": 1}})
    );
}

#[test]
fn init_holds_each_files_refs_at_adoption_so_check_is_green_that_day() {
    let toml = "local_issue_refs = [\"rollmind\"]\n";
    let dir = repo(&[
        ("docfit.toml", toml),
        ("README.md", "r\n"),
        ("src/a.rs", "// rollmind#1 rollmind#2\n"),
    ]);
    let (code, answer) = docfit(dir.path(), &["init"]);
    assert_eq!(code, 0, "{answer}");
    assert_eq!(answer["baseline"], json!({"src/a.rs": {"local_refs": 2}}));
    assert_eq!(check(dir.path()).0, 0);
}

#[test]
fn init_on_a_baseline_holding_no_refs_adopts_them_and_once_held_leaves_them() {
    let dir = repo(&[
        ("docfit.toml", ON),
        (
            ".docfit/baseline.json",
            "{\"README.md\": {\"bytes\": 40}}\n",
        ),
        ("README.md", "r\n"),
        ("src/a.rs", "// rollmind#1\n"),
    ]);
    let (code, answer) = docfit(dir.path(), &["init"]);
    assert_eq!(code, 0, "{answer}");
    assert_eq!(answer["changed"], true);
    assert_eq!(
        answer["baseline"],
        json!({"README.md": {"bytes": 40}, "src/a.rs": {"local_refs": 1}})
    );
    std::fs::write(dir.path().join("src/b.rs"), "// rollmind#2\n").unwrap();
    common::git(dir.path(), &["add", "-A"]);
    let (_, answer) = docfit(dir.path(), &["init"]);
    assert_eq!(answer["changed"], false, "{answer}");
    assert_eq!(answer["faults"][0]["fault"], "local_ref");
}

const RULE: &str = "[documents]\n\"README.md\" = \"readme\"\n";

#[test]
fn by_the_rule_a_ref_in_a_comment_is_red_with_no_list_and_an_owner_a_url_a_symbol_a_path_a_capital_or_a_not_issue_ref_is_none()
 {
    let toml = format!("not_issue_refs = [\"shim\"]\n{RULE}");
    let none = "sunfmin/kiln#25 https://x/issues/3 {closure#0} a.md#3 C#1\n// shim#2 is a symbol\n";
    let dir = repo(&[
        ("docfit.toml", &toml),
        (".docfit/baseline.json", "{}\n"),
        ("README.md", "r\n"),
        ("src/a.rs", none),
    ]);
    let (code, answer) = check(dir.path());
    assert_eq!(code, 0, "{answer}");
    std::fs::write(
        dir.path().join("src/a.rs"),
        "fn a() {}\n// shim#2, as guild#66 asked\n",
    )
    .unwrap();
    let (code, answer) = check(dir.path());
    assert_eq!(code, 1, "{answer}");
    let fault = &answer["faults"][0];
    assert_eq!(
        (&fault["file"], &fault["fault"], &fault["refs"]),
        (
            &json!("src/a.rs"),
            &json!("local_ref"),
            &json!([{"line": 2, "ref": "guild#66"}])
        )
    );
    assert!(
        fault["fix"]
            .as_str()
            .unwrap()
            .contains("docfit help local-refs"),
        "{fault}"
    );
}

#[test]
fn a_not_issue_refs_that_is_not_a_list_of_names_is_refused() {
    for bad in [
        "not_issue_refs = \"shim\"",
        "not_issue_refs = [\"Shim\"]",
        "not_issue_refs = [\"\"]",
    ] {
        let toml = format!("{bad}\n{RULE}");
        let dir = repo(&[("docfit.toml", &toml), ("README.md", "r\n")]);
        let (code, answer) = check(dir.path());
        assert_eq!(code, 2, "{bad}: {answer}");
        let fix = answer["error"][0]["fix"].as_str().unwrap();
        assert!(fix.contains("not_issue_refs = [\"<name>\", ...]"), "{fix}");
    }
}

#[test]
fn init_without_a_config_writes_no_list_and_holds_each_files_refs_by_the_rule() {
    let dir = repo(&[
        ("README.md", "r\n"),
        ("src/a.rs", "// guild#66 kiln#1 sunfmin/kiln#2\n"),
    ]);
    let (code, answer) = docfit(dir.path(), &["init"]);
    assert_eq!(code, 0, "{answer}");
    assert_eq!(answer["baseline"], json!({"src/a.rs": {"local_refs": 2}}));
    let toml = std::fs::read_to_string(dir.path().join("docfit.toml")).unwrap();
    assert!(!toml.contains("local_issue_refs"), "{toml}");
    assert_eq!(check(dir.path()).0, 0);
}

/// A repo docfit 0.1.3 adopted: `local_issue_refs` listed, under a comment
/// naming it, and its baseline holding the listed refs only, beside a ref to
/// a checkout the list lacks and a fixture's made-up one, on a line of a
/// literal that spans lines.
fn upgraded() -> tempfile::TempDir {
    let toml = "# Docs.\n# local_issue_refs: the checkouts when docfit was wired in.\nlocal_issue_refs = [\"mill\"]\n\n[documents]\n\"README.md\" = { kind = \"readme\", bytes = 10 }\n";
    let held =
        "{\"README.md\": {\"bytes\": 37, \"local_refs\": 1}, \"src/a.rs\": {\"local_refs\": 2}}\n";
    repo(&[
        ("docfit.toml", toml),
        (".docfit/baseline.json", held),
        ("README.md", "mill#1 xxxxxxxxxxxxxxxxxxxxxxxxxxxxx\n"),
        ("src/a.rs", "// mill#1 mill#2 guild#66\n"),
        ("tests/data.rs", "const T: &str = \"\nproj#7\n\";\n"),
    ])
}

#[test]
fn a_repo_on_local_issue_refs_is_green_the_day_it_upgrades_and_the_drop_tasks_steps_delete_the_list_hold_the_rules_counts_once_and_stay_green()
 {
    let dir = upgraded();
    let (code, answer) = check(dir.path());
    assert_eq!(code, 0, "{answer}");
    let next = answer["next"].as_str().unwrap();
    assert!(next.contains("docfit ratchet --local-refs"), "{next}");
    let (_, answer) = docfit(dir.path(), &["ratchet"]);
    assert_eq!(answer["changed"], false, "{answer}");

    let (code, answer) = docfit(dir.path(), &["next", "--all"]);
    assert_eq!(code, 0, "{answer}");
    assert_eq!(answer["counts"]["drop-local-issue-refs"], 1, "{answer}");
    let task = &answer["tasks"][0];
    assert_eq!(task["kind"], "drop-local-issue-refs");
    assert_eq!(task["files"], json!(["docfit.toml"]));
    assert_eq!(
        task["evidence"],
        json!({"drop-local-issue-refs": {"local_issue_refs": ["mill"]}})
    );
    let steps = task["steps"].as_str().unwrap();
    assert!(
        steps.contains("docfit ratchet --local-refs") && !steps.contains("{const:"),
        "{steps}"
    );
    let help = std::process::Command::new(env!("CARGO_BIN_EXE_docfit"))
        .args(["help", "drop-local-issue-refs"])
        .output()
        .unwrap();
    assert!(String::from_utf8(help.stdout).unwrap().contains(steps));

    // The drop task's steps delete the list, hold the rule's counts once and
    // stay green.
    let (code, answer) = docfit(dir.path(), &["ratchet", "--local-refs"]);
    assert_eq!(code, 0, "{answer}");
    assert_eq!(answer["changed"], true);
    assert_eq!(
        answer["baseline"],
        json!({"README.md": {"bytes": 37, "local_refs": 1}, "src/a.rs": {"local_refs": 3}, "tests/data.rs": {"local_refs": 1}})
    );
    let toml = std::fs::read_to_string(dir.path().join("docfit.toml")).unwrap();
    assert_eq!(
        toml,
        "# Docs.\n\n[documents]\n\"README.md\" = { kind = \"readme\", bytes = 10 }\n"
    );
    assert_eq!(check(dir.path()).0, 0);

    // Step 2: the fixture's made-up ref is test data, ignored by glob.
    let ignored = format!("ignore = [\"tests/**\"]\n{toml}");
    std::fs::write(dir.path().join("docfit.toml"), ignored).unwrap();
    let (_, answer) = docfit(dir.path(), &["ratchet"]);
    assert_eq!(
        answer["baseline"],
        json!({"README.md": {"bytes": 37, "local_refs": 1}, "src/a.rs": {"local_refs": 3}})
    );
    let (code, answer) = check(dir.path());
    assert_eq!(code, 0, "{answer}");
    let (_, answer) = docfit(dir.path(), &["next", "--all"]);
    assert_eq!(answer["counts"]["drop-local-issue-refs"], 0, "{answer}");

    // Once: without the list, nothing may move a count up again.
    std::fs::write(
        dir.path().join("src/a.rs"),
        "// guild#1 guild#2 guild#3 guild#4\n",
    )
    .unwrap();
    let (code, answer) = docfit(dir.path(), &["ratchet", "--local-refs"]);
    assert_eq!(code, 2, "{answer}");
    assert_eq!(answer["error"][0]["fix"], "run `docfit ratchet`");
    assert_eq!(check(dir.path()).0, 1);
}

#[test]
fn ratchet_local_refs_on_a_list_written_other_than_as_its_line_is_refused() {
    let toml = format!("\"local_issue_refs\" = [\"mill\"]\n{RULE}");
    let dir = repo(&[("docfit.toml", &toml), ("README.md", "r\n")]);
    let (code, answer) = docfit(dir.path(), &["ratchet", "--local-refs"]);
    assert_eq!(code, 2, "{answer}");
    let fix = answer["error"][0]["fix"].as_str().unwrap();
    assert!(
        fix.contains("`local_issue_refs = [...]` in docfit.toml at the start of a line"),
        "{fix}"
    );
    let kept = std::fs::read_to_string(dir.path().join("docfit.toml")).unwrap();
    assert_eq!(kept, toml);
}

#[test]
fn a_local_issue_refs_that_is_not_a_list_of_names_is_refused() {
    for bad in [
        "local_issue_refs = \"rollmind\"",
        "local_issue_refs = [\"a b\"]",
        "local_issue_refs = [\"\"]",
    ] {
        let toml = format!("{bad}\n{RULE}");
        let dir = repo(&[("docfit.toml", &toml), ("README.md", "r\n")]);
        let (code, answer) = check(dir.path());
        assert_eq!(code, 2, "{bad}: {answer}");
        let fix = answer["error"][0]["fix"].as_str().unwrap();
        assert!(
            fix.contains("local_issue_refs = [\"<name>\", ...]"),
            "{fix}"
        );
    }
}

#[test]
fn ratchet_local_refs_deletes_only_the_lists_lines_wherever_it_is() {
    for (toml, kept) in [
        (
            format!("local_issue_refs = [\n  \"mill\",\n]\n{RULE}"),
            RULE.to_string(),
        ),
        (
            format!(
                "ignore = [\"x/local_issue_refs/**\"] # local_issue_refs\nlocal_issue_refs = [\"mill\"]\n{RULE}"
            ),
            format!("ignore = [\"x/local_issue_refs/**\"] # local_issue_refs\n{RULE}"),
        ),
    ] {
        let dir = repo(&[("docfit.toml", &toml), ("README.md", "r\n")]);
        let (code, answer) = docfit(dir.path(), &["ratchet", "--local-refs"]);
        assert_eq!(code, 0, "{answer}");
        let now = std::fs::read_to_string(dir.path().join("docfit.toml")).unwrap();
        assert_eq!(now, kept);
    }
}

#[test]
fn a_ref_in_a_code_files_string_literal_is_test_data_while_a_comments_and_a_markdown_quotes_count()
{
    let dir = repo(&[
        ("docfit.toml", RULE),
        (".docfit/baseline.json", "{}\n"),
        ("README.md", "r\n"),
        (
            "tests/a.rs",
            "assert_eq!(x, [\"c#3\"]);\nf(\"say \\\"x\\\" c#3\");\n",
        ),
    ]);
    let (code, answer) = check(dir.path());
    assert_eq!(code, 0, "{answer}");
    let a = "assert_eq!(x, [\"c#3\"]);\n// see c#3\n";
    std::fs::write(dir.path().join("tests/a.rs"), a).unwrap();
    std::fs::write(dir.path().join("README.md"), "say \"c#3\"\n").unwrap();
    let (code, answer) = check(dir.path());
    assert_eq!(code, 1, "{answer}");
    let faults: Vec<_> = answer["faults"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| {
            (
                f["file"].clone(),
                f["refs"][0]["line"].clone(),
                f["size"].clone(),
            )
        })
        .collect();
    assert_eq!(
        faults,
        [
            (json!("README.md"), json!(1), json!(1)),
            (json!("tests/a.rs"), json!(2), json!(1))
        ]
    );
}

/// A repo whose `src/a.rs` holds two refs, held at 2, committed; then a third
/// written on line 1.
fn held_at_two_then_a_third_on_line_1() -> tempfile::TempDir {
    let dir = repo(&[
        ("docfit.toml", ON),
        (
            ".docfit/baseline.json",
            "{\"src/a.rs\": {\"local_refs\": 2}}\n",
        ),
        ("README.md", "r\n"),
        ("src/a.rs", "// rollmind#1\n// rollmind#2\n"),
    ]);
    let commit = ["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qm"];
    common::git(dir.path(), &[&commit[..], &["held"]].concat());
    std::fs::write(
        dir.path().join("src/a.rs"),
        "// rollmind#3\n// rollmind#1\n// rollmind#2\n",
    )
    .unwrap();
    dir
}

#[test]
fn over_its_held_count_the_fault_names_the_ref_the_change_added_not_the_files_last() {
    let dir = held_at_two_then_a_third_on_line_1();
    // The change's target: origin/HEAD, at the commit that held two.
    common::git(
        dir.path(),
        &["update-ref", "refs/remotes/origin/main", "HEAD"],
    );
    common::git(
        dir.path(),
        &[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/main",
        ],
    );
    let (code, answer) = check(dir.path());
    assert_eq!(code, 1, "{answer}");
    let fault = &answer["faults"][0];
    assert_eq!(
        (&fault["fault"], &fault["refs"]),
        (
            &json!("local_ref"),
            &json!([{"line": 1, "ref": "rollmind#3"}])
        ),
        "{answer}"
    );
    let fix = fault["fix"].as_str().unwrap();
    assert!(
        fix.starts_with(
            "`rollmind#3` at line 1 of `src/a.rs`: the change added each, and each cites the local tracker"
        ),
        "{fix}"
    );
}

#[test]
fn with_no_target_to_diff_against_the_fault_names_every_ref_in_the_file() {
    let dir = held_at_two_then_a_third_on_line_1();
    let (code, answer) = check(dir.path());
    assert_eq!(code, 1, "{answer}");
    let fault = &answer["faults"][0];
    assert_eq!(
        fault["refs"],
        json!([
            {"line": 1, "ref": "rollmind#3"},
            {"line": 2, "ref": "rollmind#1"},
            {"line": 3, "ref": "rollmind#2"},
        ]),
        "{answer}"
    );
    let fix = fault["fix"].as_str().unwrap();
    assert!(
        fix.contains("which of them the change added is not told"),
        "{fix}"
    );
}

/// A repo committed twice: `old`, `src/a.rs` with no ref, then `held`, two
/// refs held at 2; `refs/remotes/origin/<at_old>` at the first and
/// `origin/<at_held>` at the second, `origin/HEAD` -> `origin/main`; then a
/// third ref written on line 1.
fn forked(at_old: &str, at_held: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let git = |args: &[&str]| common::git(dir.path(), args);
    let commit = |msg: &str| {
        git(&["add", "-A"]);
        git(&[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-qm",
            msg,
        ]);
    };
    let write = |path: &str, text: &str| {
        let path = dir.path().join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    git(&["init", "-q"]);
    write("docfit.toml", ON);
    write("README.md", "r\n");
    write(".docfit/baseline.json", "{}\n");
    write("src/a.rs", "fn a() {}\n");
    commit("old");
    git(&[
        "update-ref",
        &format!("refs/remotes/origin/{at_old}"),
        "HEAD",
    ]);
    write(
        ".docfit/baseline.json",
        "{\"src/a.rs\": {\"local_refs\": 2}}\n",
    );
    write("src/a.rs", "// rollmind#1\n// rollmind#2\n");
    commit("held");
    git(&[
        "update-ref",
        &format!("refs/remotes/origin/{at_held}"),
        "HEAD",
    ]);
    git(&[
        "symbolic-ref",
        "refs/remotes/origin/HEAD",
        "refs/remotes/origin/main",
    ]);
    write("src/a.rs", "// rollmind#3\n// rollmind#1\n// rollmind#2\n");
    dir
}

#[test]
fn the_target_is_whichever_of_origin_head_and_origin_proving_head_forks_from_later() {
    for (at_old, at_held) in [("main", "proving"), ("proving", "main")] {
        let dir = forked(at_old, at_held);
        let (code, answer) = check(dir.path());
        assert_eq!(code, 1, "{answer}");
        assert_eq!(
            answer["faults"][0]["refs"],
            json!([{"line": 1, "ref": "rollmind#3"}]),
            "origin/{at_held} is the later fork; against origin/{at_old} all three lines are added: {answer}"
        );
    }
}
