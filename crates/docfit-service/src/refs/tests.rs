use super::*;

/// Why it is a case, a text, and the refs (line, ref) in it.
type Case<'a> = (&'a str, &'a str, &'a [(usize, &'a str)]);

/// Each of `cases` finds its refs in `file` by `rule`.
fn finds(file: &str, rule: &Rule, cases: &[Case]) {
    for (why, text, refs) in cases {
        let found = find(file, text, rule);
        let found: Vec<_> = found.iter().map(|r| (r.line, r.text.as_str())).collect();
        assert_eq!(found, *refs, "{why}: {text}");
    }
}

#[test]
fn a_listed_ref_is_a_listed_name_then_hash_digits() {
    let rule = Rule::Listed(vec!["rollmind".to_string(), "lore".to_string()]);
    finds(
        "a.md",
        &rule,
        &[
            (
                "listed names only",
                "x\n(rollmind#38), lore#7. guild#66\n",
                &[(2, "rollmind#38"), (2, "lore#7")],
            ),
            ("in backticks", "`rollmind#1`", &[(1, "rollmind#1")]),
            (
                "after a URL, not in it",
                "https://x.example/a rollmind#2 (rollmind#3",
                &[(1, "rollmind#2"), (1, "rollmind#3")],
            ),
            ("an owner", "sunfmin/lore#25", &[]),
            ("a URL's fragment", "https://x.example/rollmind#3", &[]),
            (
                "an issue's URL",
                "https://github.com/sunfmin/rollmind/issues/3",
                &[],
            ),
            ("a URL's query", "https://x.example/?q=rollmind#3", &[]),
            ("a longer name", "xrollmind#4 my-lore#5 a.lore#6", &[]),
            (
                "a word after, or no digits or name",
                "rollmind#38x rollmind#3_ rollmind# #12",
                &[],
            ),
        ],
    );
}

#[test]
fn by_the_rule_any_lowercase_name_then_hash_digits_is_a_ref() {
    finds(
        "a.md",
        &Rule::Unlisted(vec!["closure".to_string()]),
        &[
            (
                "any lowercase name",
                "x\n// (guild#66), my-tool_2#7. `kiln#1`\n",
                &[(2, "guild#66"), (2, "my-tool_2#7"), (2, "kiln#1")],
            ),
            (
                "after a URL, not in it",
                "https://x.example/a kiln#2",
                &[(1, "kiln#2")],
            ),
            ("an owner", "sunfmin/kiln#25", &[]),
            (
                "a URL",
                "https://x/issues/3 https://x.example/kiln#3 https://x.example/?q=kiln#3",
                &[],
            ),
            (
                "a symbol, a path or a capital",
                "{closure#0} {shim#1} a.md#3 C#1 Lore#4 x:kiln#5",
                &[],
            ),
            ("a named non-tracker", "closure#2", &[]),
            (
                "a word after, or no digits or name",
                "kiln#38x kiln#3_ kiln# #12 _x#1 -x#1 9x#1",
                &[],
            ),
            ("a letter before", "日本kiln#1", &[]),
        ],
    );
}

#[test]
fn in_a_code_file_a_ref_in_a_string_literal_is_test_data_and_one_in_a_comment_is_a_ref() {
    let rule = Rule::default();
    finds(
        "tests/a.rs",
        &rule,
        &[
            ("in a literal", "assert_eq!(x, [\"c#3\"]);", &[]),
            ("in a comment", "// see c#3", &[(1, "c#3")]),
            (
                "between literals and after them",
                "f(\"a#1\", b#2, \"c#3\") // d#4",
                &[(1, "b#2"), (1, "d#4")],
            ),
            (
                "an escaped quote ends no literal",
                "\"say \\\"x\\\" c#3\"",
                &[],
            ),
            (
                "an escaped backslash escapes no quote",
                "\"a\\\\\" c#3",
                &[(1, "c#3")],
            ),
            (
                "an escaped quote opens no literal",
                "\\\" c#3",
                &[(1, "c#3")],
            ),
            ("a literal ends with its line", "\"open\nc#3", &[(2, "c#3")]),
        ],
    );
    let listed = Rule::Listed(vec!["c".to_string()]);
    finds(
        "tests/a.rs",
        &listed,
        &[("a listed name in a literal", "[\"c#3\"]", &[])],
    );
    finds(
        "docs/a.md",
        &rule,
        &[("Markdown reads quotes as text", "\"c#3\"", &[(1, "c#3")])],
    );
}

fn held_at(file: &str, refs: usize, bytes: Option<usize>) -> Baseline {
    let hold = Hold {
        bytes,
        local_refs: Some(refs).filter(|r| *r > 0),
        ..Hold::default()
    };
    BTreeMap::from([(file.to_string(), Held::Over(hold))])
}

fn found_refs(file: &str, rule: &Rule, text: &str) -> Found {
    BTreeMap::from([(file.to_string(), find(file, text, rule))])
}

#[test]
fn adopt_holds_the_refs_beside_a_hold_of_none_and_leaves_refs_already_held() {
    let rule = Rule::default();
    let found = found_refs("a.md", &rule, "lore#1 lore#2 lore#3\n");

    let mut next = held_at("a.md", 0, Some(9));
    adopt(&found, &mut next);
    assert_eq!(next, held_at("a.md", 3, Some(9)));

    let mut next = held_at("a.md", 1, None);
    adopt(&found, &mut next);
    assert_eq!(next, held_at("a.md", 1, None));
}
