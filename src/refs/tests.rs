use super::*;

fn found_in(file: &str, text: &str, rule: &Rule) -> Vec<(usize, String)> {
    find(file, text, rule)
        .into_iter()
        .map(|r| (r.line, r.text))
        .collect()
}

fn found(text: &str, rule: &Rule) -> Vec<(usize, String)> {
    find("a.md", text, rule)
        .into_iter()
        .map(|r| (r.line, r.text))
        .collect()
}

fn listed(text: &str) -> Vec<(usize, String)> {
    let names = vec!["rollmind".to_string(), "lore".to_string()];
    found(text, &Rule::Listed(names))
}

fn refs(text: &str) -> Vec<(usize, String)> {
    found(text, &Rule::Unlisted(vec!["closure".to_string()]))
}

#[test]
fn a_listed_ref_is_a_listed_name_then_hash_digits() {
    assert_eq!(
        listed("x\n(rollmind#38), lore#7. guild#66\n"),
        [(2, "rollmind#38".into()), (2, "lore#7".into())]
    );
    assert_eq!(listed("`rollmind#1`"), [(1, "rollmind#1".into())]);
    assert_eq!(
        listed("https://x.example/a rollmind#2 (rollmind#3"),
        [(1, "rollmind#2".into()), (1, "rollmind#3".into())]
    );
}

#[test]
fn an_owner_a_url_a_longer_name_or_a_word_after_is_no_listed_ref() {
    for text in [
        "sunfmin/lore#25",
        "https://x.example/rollmind#3",
        "https://github.com/sunfmin/rollmind/issues/3",
        "https://x.example/?q=rollmind#3",
        "xrollmind#4 my-lore#5 a.lore#6",
        "rollmind#38x rollmind#3_ rollmind# #12",
    ] {
        assert_eq!(listed(text), [], "{text}");
    }
}

#[test]
fn by_the_rule_any_lowercase_name_then_hash_digits_is_a_ref() {
    assert_eq!(
        refs("x\n// (guild#66), my-tool_2#7. `kiln#1`\n"),
        [
            (2, "guild#66".into()),
            (2, "my-tool_2#7".into()),
            (2, "kiln#1".into())
        ]
    );
    assert_eq!(refs("https://x.example/a kiln#2"), [(1, "kiln#2".into())]);
}

#[test]
fn by_the_rule_an_owner_a_url_a_path_a_symbol_or_a_named_non_tracker_is_no_ref() {
    for text in [
        "sunfmin/kiln#25",
        "https://x/issues/3 https://x.example/kiln#3 https://x.example/?q=kiln#3",
        "{closure#0} {shim#1} a.md#3 C#1 Lore#4 x:kiln#5",
        "closure#2",
        "kiln#38x kiln#3_ kiln# #12 _x#1 -x#1 9x#1",
        "日本kiln#1",
    ] {
        assert_eq!(refs(text), [], "{text}");
    }
}

fn in_code(text: &str) -> Vec<(usize, String)> {
    found_in("tests/a.rs", text, &Rule::Unlisted(vec![]))
}

#[test]
fn in_a_code_file_a_ref_in_a_string_literal_is_test_data_and_one_in_a_comment_is_a_ref() {
    assert_eq!(in_code("assert_eq!(x, [\"c#3\"]);"), []);
    assert_eq!(in_code("// see c#3"), [(1, "c#3".into())]);
    assert_eq!(
        in_code("f(\"a#1\", b#2, \"c#3\") // d#4"),
        [(1, "b#2".into()), (1, "d#4".into())]
    );
    let names = vec!["c".to_string()];
    assert_eq!(
        found_in("tests/a.rs", "[\"c#3\"]", &Rule::Listed(names)),
        []
    );
}

#[test]
fn an_escaped_quote_does_not_end_a_literal_nor_open_one() {
    assert_eq!(in_code("\"say \\\"x\\\" c#3\""), []);
    assert_eq!(in_code("\"a\\\\\" c#3"), [(1, "c#3".into())]);
    assert_eq!(in_code("\\\" c#3"), [(1, "c#3".into())]);
}

#[test]
fn a_literal_ends_with_its_line_and_markdown_reads_quotes_as_text() {
    assert_eq!(in_code("\"open\nc#3"), [(2, "c#3".into())]);
    assert_eq!(
        found_in("docs/a.md", "\"c#3\"", &Rule::Unlisted(vec![])),
        [(1, "c#3".into())]
    );
}

#[test]
fn only_a_listed_rule_answers_its_names() {
    let names = vec!["lore".to_string()];
    assert_eq!(Rule::Listed(names.clone()).listed(), Some(&names[..]));
    assert_eq!(Rule::Unlisted(names).listed(), None);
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
