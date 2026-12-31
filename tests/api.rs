use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::Cursor;

use proptest::prelude::*;
use serde_json::{Map, Value};

use sorted_file_diff::{
    Change, DiffConfig, DiffError, Differ, Duplicates, KeyOrder, Side, Summary, sort_file,
};

fn diff(config: DiffConfig, left: &str, right: &str) -> Result<(Summary, Vec<Change>), DiffError> {
    diff_bytes(config, left.as_bytes(), right.as_bytes())
}

fn diff_bytes(
    config: DiffConfig,
    left: &[u8],
    right: &[u8],
) -> Result<(Summary, Vec<Change>), DiffError> {
    let mut changes = Vec::new();
    let summary = Differ::new(config).compare(
        Cursor::new(left.to_vec()),
        Cursor::new(right.to_vec()),
        |change| {
            changes.push(change);
            Ok(())
        },
    )?;
    Ok((summary, changes))
}

fn csv_config(keys: &[&str]) -> DiffConfig {
    let mut config = DiffConfig::csv();
    for key in keys {
        config = config.key(key);
    }
    config
}

fn jsonl_config(keys: &[&str]) -> DiffConfig {
    let mut config = DiffConfig::jsonl();
    for key in keys {
        config = config.key(key);
    }
    config
}

fn map_to_csv(map: &BTreeMap<u32, u32>) -> String {
    let rows: Vec<String> = map
        .iter()
        .map(|(id, value)| format!("{id},{value}"))
        .collect();
    format!("id,value\n{}", rows.join("\n"))
}

fn row_to_u32(row: &Map<String, Value>, column: &str) -> u32 {
    row.get(column)
        .and_then(Value::as_str)
        .and_then(|value| value.parse().ok())
        .unwrap()
}

#[test]
fn simple_diff_added_removed_changed() {
    // Change::Changed { fields } lists only the columns that really changed.
    let left = "id,name,value\n1,Alice,10\n2,Bob,20\n";
    let right = "id,name,value\n1,Alice,15\n3,Carol,30\n";
    let (summary, changes) = diff(csv_config(&["id"]), left, right).unwrap();
    assert_eq!(summary.added, 1);
    assert_eq!(summary.removed, 1);
    assert_eq!(summary.changed, 1);
    assert_eq!(changes.len(), 3);
    match &changes[0] {
        Change::Changed { fields, .. } => assert_eq!(fields, &vec!["value".to_string()]),
        _ => panic!("expected changed"),
    }
}

#[test]
fn reordered_columns_give_no_changes() {
    let left = "id,name,value\n1,Alice,10\n2,Bob,20\n";
    let right = "value,name,id\n10,Alice,1\n20,Bob,2\n";
    let (summary, changes) = diff(csv_config(&["id"]), left, right).unwrap();
    assert_eq!(summary.added, 0);
    assert_eq!(summary.removed, 0);
    assert_eq!(summary.changed, 0);
    assert_eq!(changes, Vec::<Change>::new());
}

#[test]
fn unsorted_input_returns_error() {
    let left = "id\n1\n3\n2\n";
    let right = "id\n1\n2\n3\n";
    let err = diff(csv_config(&["id"]), left, right).unwrap_err();
    match err {
        DiffError::NotSorted { side, line } => {
            assert_eq!(side, Side::Left);
            assert_eq!(line, 4);
        }
        _ => panic!("expected NotSorted"),
    }
}

#[test]
fn duplicate_key_default_returns_error() {
    let left = "id,name\n1,Alice\n1,Alicia\n";
    let right = "id,name\n1,Alice\n";
    let err = diff(csv_config(&["id"]), left, right).unwrap_err();
    match err {
        DiffError::DuplicateKey { side, line } => {
            assert_eq!(side, Side::Left);
            assert_eq!(line, 3);
        }
        _ => panic!("expected DuplicateKey"),
    }
}

#[test]
fn duplicate_key_on_one_sided_group_returns_error() {
    let err = diff(csv_config(&["id"]), "id\n1\n1\n", "id\n2\n").unwrap_err();
    match err {
        DiffError::DuplicateKey { side, line } => {
            assert_eq!(side, Side::Left);
            assert_eq!(line, 3);
        }
        other => panic!("expected DuplicateKey, got {other:?}"),
    }

    let err = diff(csv_config(&["id"]), "id\n1\n2\n2\n", "id\n1\n").unwrap_err();
    match err {
        DiffError::DuplicateKey { side, line } => {
            assert_eq!(side, Side::Left);
            assert_eq!(line, 4);
        }
        other => panic!("expected DuplicateKey, got {other:?}"),
    }

    let err = diff(csv_config(&["id"]), "id\n2\n", "id\n1\n1\n").unwrap_err();
    match err {
        DiffError::DuplicateKey { side, line } => {
            assert_eq!(side, Side::Right);
            assert_eq!(line, 3);
        }
        other => panic!("expected DuplicateKey, got {other:?}"),
    }
}

#[test]
fn duplicate_pair_in_order_pairs_by_position() {
    let left = "id,name\n1,A\n1,B\n";
    let right = "id,name\n1,C\n1,D\n";
    let config = csv_config(&["id"]).duplicates(Duplicates::PairInOrder);
    let (summary, changes) = diff(config, left, right).unwrap();
    assert_eq!(summary.changed, 2);
    assert_eq!(changes.len(), 2);
    for change in &changes {
        match change {
            Change::Changed { .. } => {}
            _ => panic!("expected changed"),
        }
    }
}

#[test]
fn key_order_bytes_compares_bytewise() {
    let left = "id,value\n10,a\n2,b\n";
    let right = "id,value\n10,a\n2,b\n";
    let config = DiffConfig::csv().key_with_order("id", KeyOrder::Bytes);
    let (summary, changes) = diff(config, left, right).unwrap();
    assert_eq!(summary.matched, 2);
    assert_eq!(changes, Vec::<Change>::new());
}

#[test]
fn key_order_numeric_sorts_numbers() {
    let left = "id,value\n2,b\n10,a\n";
    let right = "id,value\n2,b\n10,a\n";
    let config = DiffConfig::csv().key_with_order("id", KeyOrder::Numeric);
    let (summary, changes) = diff(config, left, right).unwrap();
    assert_eq!(summary.matched, 2);
    assert_eq!(changes, Vec::<Change>::new());
}

#[test]
fn key_order_case_insensitive_matches_keys() {
    let left = "id,value\nabc,1\n";
    let right = "id,value\nABC,1\n";
    let config = DiffConfig::csv().key_with_order("id", KeyOrder::CaseInsensitive);
    let (summary, changes) = diff(config, left, right).unwrap();
    assert_eq!(summary.matched, 1);
    assert_eq!(changes, Vec::<Change>::new());
}

#[test]
fn multiple_keys_with_individual_orders() {
    let left = "region,id,value\na,2,x\na,10,y\n";
    let right = "region,id,value\na,2,x\na,10,z\n";
    let config = DiffConfig::csv()
        .key_with_order("region", KeyOrder::CaseInsensitive)
        .key_with_order("id", KeyOrder::Numeric);
    let (summary, changes) = diff(config, left, right).unwrap();
    assert_eq!(summary.changed, 1);
    assert_eq!(changes.len(), 1);
}

#[test]
fn csv_handles_quoted_newlines() {
    let left = "id,text\n1,\"line1\nline2\"\n2,hello\n";
    let right = "id,text\n1,\"line1\nline2\"\n2,world\n";
    let (summary, _) = diff(csv_config(&["id"]), left, right).unwrap();
    assert_eq!(summary.changed, 1);
}

#[test]
fn jsonl_pointer_and_numeric_equivalence() {
    let left = "{\"user\":{\"id\":1,\"name\":\"Alice\"},\"other\":10}\n";
    let right = "{\"user\":{\"id\":1.0,\"name\":\"Alice\"},\"other\":10}\n";
    let config = jsonl_config(&["/user/id"]);
    let (summary, changes) = diff(config, left, right).unwrap();
    assert_eq!(summary.changed, 0);
    assert_eq!(changes, Vec::<Change>::new());
}

#[test]
fn jsonl_member_order_does_not_matter() {
    let left = "{\"a\":1,\"b\":2,\"id\":1}\n";
    let right = "{\"b\":2,\"id\":1,\"a\":1}\n";
    let config = jsonl_config(&["/id"]);
    let (summary, changes) = diff(config, left, right).unwrap();
    assert_eq!(summary.changed, 0);
    assert_eq!(changes, Vec::<Change>::new());
}

#[test]
fn jsonl_large_integers_compare_exactly() {
    let left = "{\"id\":9007199254740992,\"v\":1}\n";
    let right = "{\"id\":9007199254740993,\"v\":1}\n";
    let (summary, changes) = diff(jsonl_config(&["/id"]), left, right).unwrap();
    assert_eq!(summary.removed, 1);
    assert_eq!(summary.added, 1);
    assert_eq!(changes.len(), 2);

    let left = "{\"id\":1,\"v\":9007199254740992}\n";
    let right = "{\"id\":1,\"v\":9007199254740993}\n";
    let (summary, changes) = diff(jsonl_config(&["/id"]), left, right).unwrap();
    assert_eq!(summary.changed, 1);
    assert_eq!(changes.len(), 1);
}

#[test]
fn jsonl_key_spelling_is_not_a_field_change() {
    let config = DiffConfig::jsonl().key_with_order("/id", KeyOrder::CaseInsensitive);
    let (summary, changes) = diff(
        config,
        "{\"id\":\"abc\",\"v\":1}\n",
        "{\"id\":\"ABC\",\"v\":1}\n",
    )
    .unwrap();
    assert_eq!(summary.matched, 1);
    assert_eq!(summary.changed, 0);
    assert_eq!(changes, Vec::<Change>::new());
}

#[test]
fn jsonl_nested_key_only_masks_key_path() {
    let config = DiffConfig::jsonl().key_with_order("/user/id", KeyOrder::CaseInsensitive);
    let (summary, changes) = diff(
        config.clone(),
        "{\"user\":{\"id\":\"abc\",\"name\":\"A\"}}\n",
        "{\"user\":{\"id\":\"ABC\",\"name\":\"A\"}}\n",
    )
    .unwrap();
    assert_eq!(summary.matched, 1);
    assert_eq!(changes, Vec::<Change>::new());

    let (summary, changes) = diff(
        config,
        "{\"user\":{\"id\":\"abc\",\"name\":\"A\"}}\n",
        "{\"user\":{\"id\":\"ABC\",\"name\":\"B\"}}\n",
    )
    .unwrap();
    assert_eq!(summary.changed, 1);
    match &changes[0] {
        Change::Changed { fields, .. } => assert_eq!(fields, &vec!["user".to_string()]),
        other => panic!("expected changed, got {other:?}"),
    }
}

#[test]
fn ignore_and_tolerance() {
    let left = "id,price,updated_at\n1,10.0,2020-01-01\n";
    let right = "id,price,updated_at\n1,10.005,2020-01-02\n";
    let config = csv_config(&["id"])
        .ignore("updated_at")
        .tolerance("price", 0.01);
    let (summary, changes) = diff(config, left, right).unwrap();
    assert_eq!(summary.changed, 0);
    assert_eq!(changes, Vec::<Change>::new());
}

#[test]
fn large_streams_peak_buffered_rows_at_most_2() {
    // Summary::peak_buffered_rows must stay <= 2 per side.
    let mut left = String::from("id,value\n");
    let mut right = String::from("id,value\n");
    for i in 0..3_000_000u32 {
        writeln!(left, "{i},{i}").unwrap();
        writeln!(right, "{i},{i}").unwrap();
    }
    let config = DiffConfig::csv().key_with_order("id", KeyOrder::Numeric);
    let (summary, _) = diff(config, &left, &right).unwrap();
    assert!(summary.peak_buffered_rows <= 2);
}

proptest! {
    #[test]
    fn property_compare_with_btreemap(
        left in proptest::collection::vec((0..100u32, 0..100u32), 0..10),
        right in proptest::collection::vec((0..100u32, 0..100u32), 0..10),
    ) {
        let left_map: BTreeMap<u32, u32> = left.into_iter().collect();
        let right_map: BTreeMap<u32, u32> = right.into_iter().collect();

        let left_csv = map_to_csv(&left_map);
        let right_csv = map_to_csv(&right_map);

        let config = DiffConfig::csv().key_with_order("id", KeyOrder::Numeric);
        let (summary, changes) = diff(config, &left_csv, &right_csv).unwrap();

        let expected_added = right_map
            .keys()
            .filter(|id| !left_map.contains_key(*id))
            .count();
        let expected_removed = left_map
            .keys()
            .filter(|id| !right_map.contains_key(*id))
            .count();
        let expected_changed = left_map
            .iter()
            .filter(|(id, value)| {
                right_map
                    .get(*id)
                    .is_some_and(|right_value| right_value != *value)
            })
            .count();
        prop_assert_eq!(summary.added, expected_added);
        prop_assert_eq!(summary.removed, expected_removed);
        prop_assert_eq!(summary.changed, expected_changed);

        let mut applied = left_map.clone();
        for change in &changes {
            match change {
                Change::Removed { row } => {
                    applied.remove(&row_to_u32(row, "id"));
                }
                Change::Added { row } => {
                    applied.insert(row_to_u32(row, "id"), row_to_u32(row, "value"));
                }
                Change::Changed { right, .. } => {
                    applied.insert(row_to_u32(right, "id"), row_to_u32(right, "value"));
                }
            }
        }
        prop_assert_eq!(applied, right_map);
    }
}

#[test]
fn csv_parse_errors() {
    assert!(matches!(
        diff(csv_config(&["id"]), "", "id\n1\n").unwrap_err(),
        DiffError::Parse(_)
    ));
    assert!(matches!(
        diff(csv_config(&["id"]), "id\n1,\"unterminated", "id\n1,x\n").unwrap_err(),
        DiffError::Parse(_)
    ));
    assert!(matches!(
        diff(
            csv_config(&["id"]),
            "id,value\n1,\"a\"x\n",
            "id,value\n1,a\n"
        )
        .unwrap_err(),
        DiffError::Parse(_)
    ));
    assert!(matches!(
        diff(
            csv_config(&["id"]),
            "id,value\n1,\"a\"\r\"\n",
            "id,value\n1,a\n"
        )
        .unwrap_err(),
        DiffError::Parse(_)
    ));
    assert!(matches!(
        diff(csv_config(&["id"]), "id,value\n1\n", "id,value\n1,a\n").unwrap_err(),
        DiffError::Parse(_)
    ));
    assert!(matches!(
        diff_bytes(
            csv_config(&["id"]),
            b"id,value\n1,\xff\n",
            b"id,value\n1,x\n"
        )
        .unwrap_err(),
        DiffError::Parse(_)
    ));
    assert!(matches!(
        diff(csv_config(&["missing"]), "id\n1\n", "id\n1\n").unwrap_err(),
        DiffError::Parse(_)
    ));
}

#[test]
fn csv_without_trailing_newline_and_quoted_end() {
    let left = "id,value\n1,\"a\"";
    let (summary, changes) = diff(csv_config(&["id"]), left, left).unwrap();
    assert_eq!(summary.matched, 1);
    assert_eq!(changes, Vec::<Change>::new());

    let (summary, _) = diff(csv_config(&["id"]), "id,value\n1,2", "id,value\n1,3").unwrap();
    assert_eq!(summary.changed, 1);
}

#[test]
fn jsonl_parse_errors() {
    assert!(matches!(
        diff(jsonl_config(&["/id"]), "{oops}\n", "{\"id\":1}\n").unwrap_err(),
        DiffError::Parse(_)
    ));
    assert!(matches!(
        diff(jsonl_config(&["/id"]), "[1,2]\n", "{\"id\":1}\n").unwrap_err(),
        DiffError::Parse(_)
    ));
    assert!(matches!(
        diff(jsonl_config(&["/missing"]), "{\"id\":1}\n", "{\"id\":1}\n").unwrap_err(),
        DiffError::Parse(_)
    ));
    assert!(matches!(
        diff(jsonl_config(&["/id/inner"]), "{\"id\":1}\n", "{\"id\":1}\n").unwrap_err(),
        DiffError::Parse(_)
    ));
}

#[test]
fn jsonl_blank_lines_are_skipped() {
    let left = "\n{\"id\":1,\"v\":1}\n\n";
    let right = "{\"id\":1,\"v\":1}\n";
    let (summary, changes) = diff(jsonl_config(&["/id"]), left, right).unwrap();
    assert_eq!(summary.matched, 1);
    assert_eq!(changes, Vec::<Change>::new());
}

#[test]
fn jsonl_pointer_supports_array_index() {
    let row = "{\"list\":[{\"id\":7}],\"v\":1}\n";
    let (summary, changes) = diff(jsonl_config(&["/list/0/id"]), row, row).unwrap();
    assert_eq!(summary.matched, 1);
    assert_eq!(changes, Vec::<Change>::new());
}

#[test]
fn jsonl_non_string_keys_compare() {
    let rows = "{\"id\":null,\"v\":1}\n{\"id\":true,\"v\":2}\n{\"id\":{\"a\":1},\"v\":3}\n";
    let (summary, changes) = diff(jsonl_config(&["/id"]), rows, rows).unwrap();
    assert_eq!(summary.matched, 3);
    assert_eq!(changes, Vec::<Change>::new());
}

#[test]
fn jsonl_nested_values_are_compared() {
    let left = "{\"id\":1,\"arr\":[1,2],\"obj\":{\"a\":1}}\n";
    let right = "{\"id\":1,\"arr\":[1,2],\"obj\":{\"a\":2}}\n";
    let (summary, changes) = diff(jsonl_config(&["/id"]), left, right).unwrap();
    assert_eq!(summary.changed, 1);
    match &changes[0] {
        Change::Changed { fields, .. } => assert_eq!(fields, &vec!["obj".to_string()]),
        other => panic!("expected changed, got {other:?}"),
    }
}

#[test]
fn extra_jsonl_field_is_a_change() {
    let left = "{\"id\":1,\"a\":1}\n";
    let right = "{\"id\":1,\"a\":1,\"b\":2}\n";
    let (summary, changes) = diff(jsonl_config(&["/id"]), left, right).unwrap();
    assert_eq!(summary.changed, 1);
    match &changes[0] {
        Change::Changed { fields, right, .. } => {
            assert_eq!(fields, &vec!["b".to_string()]);
            assert_eq!(right.get("b"), Some(&Value::from(2)));
        }
        other => panic!("expected changed, got {other:?}"),
    }
}

#[test]
fn numeric_key_must_be_numeric() {
    let config = DiffConfig::csv().key_with_order("id", KeyOrder::Numeric);
    assert!(matches!(
        diff(config, "id\nabc\n", "id\n1\n").unwrap_err(),
        DiffError::Parse(_)
    ));
    let config = DiffConfig::jsonl().key_with_order("/id", KeyOrder::Numeric);
    assert!(matches!(
        diff(config, "{\"id\":true}\n", "{\"id\":1}\n").unwrap_err(),
        DiffError::Parse(_)
    ));
}

#[test]
fn right_side_unsorted_and_duplicate() {
    let err = diff(csv_config(&["id"]), "id\n1\n2\n", "id\n2\n1\n").unwrap_err();
    match err {
        DiffError::NotSorted { side, line } => {
            assert_eq!(side, Side::Right);
            assert_eq!(line, 3);
        }
        other => panic!("expected NotSorted, got {other:?}"),
    }

    let err = diff(csv_config(&["id"]), "id\n1\n", "id\n1\n1\n").unwrap_err();
    match err {
        DiffError::DuplicateKey { side, line } => {
            assert_eq!(side, Side::Right);
            assert_eq!(line, 3);
        }
        other => panic!("expected DuplicateKey, got {other:?}"),
    }
}

#[test]
fn pair_in_order_handles_uneven_groups() {
    let config = csv_config(&["id"]).duplicates(Duplicates::PairInOrder);
    let left = "id,name\n1,A\n1,B\n1,C\n";
    let right = "id,name\n1,X\n";

    let (summary, changes) = diff(config.clone(), left, right).unwrap();
    assert_eq!(summary.changed, 1);
    assert_eq!(summary.removed, 2);
    assert_eq!(changes.len(), 3);

    let (summary, changes) = diff(config, right, left).unwrap();
    assert_eq!(summary.changed, 1);
    assert_eq!(summary.added, 2);
    assert_eq!(changes.len(), 3);
}

#[test]
fn leftover_rows_on_either_side() {
    let (summary, changes) = diff(csv_config(&["id"]), "id\n1\n2\n", "id\n1\n").unwrap();
    assert_eq!(summary.removed, 1);
    assert_eq!(summary.added, 0);
    assert_eq!(changes.len(), 1);

    let (summary, changes) = diff(csv_config(&["id"]), "id\n1\n3\n", "id\n1\n2\n").unwrap();
    assert_eq!(summary.added, 1);
    assert_eq!(summary.removed, 1);
    assert_eq!(changes.len(), 2);
}

#[test]
fn tolerance_only_applies_to_numbers() {
    let left = "id,name\n1,Alice\n";
    let right = "id,name\n1,Alicia\n";
    let config = csv_config(&["id"]).tolerance("name", 1.0);
    let (summary, changes) = diff(config, left, right).unwrap();
    assert_eq!(summary.changed, 1);
    assert_eq!(changes.len(), 1);
}

#[test]
fn error_display_messages() {
    use std::error::Error;

    let parse = DiffError::Parse("x".to_string());
    assert!(parse.to_string().contains("parse error"));
    assert!(parse.source().is_none());

    let sorted = DiffError::NotSorted {
        side: Side::Left,
        line: 3,
    };
    assert!(sorted.to_string().contains("left side is not sorted"));

    let duplicate = DiffError::DuplicateKey {
        side: Side::Right,
        line: 4,
    };
    assert!(duplicate.to_string().contains("right side"));

    let io = DiffError::Io(std::io::Error::other("boom"));
    assert!(io.to_string().contains("boom"));
    assert!(io.source().is_some());

    let converted: DiffError = std::io::Error::other("converted").into();
    assert!(converted.to_string().contains("converted"));
}

#[test]
fn sort_file_merges_multiple_chunks() {
    let dir = tempfile::tempdir().unwrap();
    let input_path = dir.path().join("input.txt");
    let output_path = dir.path().join("output.txt");

    std::fs::write(&input_path, "5\n3\n9\n1\n7\n2\n").unwrap();
    let input = std::fs::File::open(&input_path).unwrap();
    let output = std::fs::File::create(&output_path).unwrap();
    sort_file(input, output, 4).unwrap();
    let content = std::fs::read_to_string(&output_path).unwrap();
    assert_eq!(content, "1\n2\n3\n5\n7\n9\n");
}

#[test]
fn sort_file_handles_crlf_empty_and_zero_limit() {
    assert!(sort_file(Cursor::new(Vec::new()), Vec::new(), 16).is_ok());

    let mut output = Vec::new();
    sort_file(Cursor::new(b"3\r\n1\r\n2\r\n".to_vec()), &mut output, 16).unwrap();
    assert_eq!(String::from_utf8(output).unwrap(), "1\n2\n3\n");

    assert!(sort_file(Cursor::new(b"1\n".to_vec()), Vec::new(), 0).is_err());
}

#[test]
fn sort_file_merges_more_chunks_than_it_opens_at_once() {
    // A limit of one byte gives one chunk per line: 5000 chunks need three merge passes.
    let mut input = String::new();
    for i in 0..5000u32 {
        writeln!(input, "{:04}", (i * 3331) % 5000).unwrap();
    }
    let mut output = Vec::new();
    sort_file(Cursor::new(input), &mut output, 1).unwrap();

    let mut expected = String::new();
    for i in 0..5000u32 {
        writeln!(expected, "{i:04}").unwrap();
    }
    assert_eq!(String::from_utf8(output).unwrap(), expected);
}

#[test]
fn changed_fields_are_listed_in_name_order() {
    let left = "id,h,g,f,e,d,c,b,a\n1,0,0,0,0,0,0,0,0\n";
    let right = "id,h,g,f,e,d,c,b,a\n1,1,1,1,1,1,1,1,1\n";
    let (_, changes) = diff(DiffConfig::csv().key("id"), left, right).unwrap();
    let [Change::Changed { fields, .. }] = changes.as_slice() else {
        panic!("expected one changed row, got {changes:?}");
    };
    assert_eq!(fields, &["a", "b", "c", "d", "e", "f", "g", "h"]);
}

#[test]
fn json_pointer_keys_decode_escaped_names() {
    let left = r#"{"a/b":{"x~y":1},"v":1}"#;
    let right = r#"{"a/b":{"x~y":1},"v":2}"#;
    let (summary, changes) = diff(DiffConfig::jsonl().key("/a~1b/x~0y"), left, right).unwrap();
    assert_eq!(summary.changed, 1);
    assert!(matches!(&changes[0], Change::Changed { fields, .. } if fields == &["v"]));

    // An escaped name that is itself the key is not reported as a field.
    let (summary, _) = diff(
        DiffConfig::jsonl().key_with_order("/a~1b", KeyOrder::CaseInsensitive),
        r#"{"a/b":"K"}"#,
        r#"{"a/b":"k"}"#,
    )
    .unwrap();
    assert_eq!((summary.matched, summary.changed), (1, 0));
}

#[test]
fn a_json_pointer_needs_its_leading_slash() {
    let row = r#"{"id":1,"b":1}"#;
    for pointer in ["id", "a/b"] {
        assert!(matches!(
            diff(DiffConfig::jsonl().key(pointer), row, row),
            Err(DiffError::Parse(_))
        ));
    }
}

#[test]
fn numeric_keys_reject_nan() {
    let config = || DiffConfig::csv().key_with_order("id", KeyOrder::Numeric);
    let result = diff(config(), "id\nNaN\n", "id\n7\n");
    assert!(matches!(result, Err(DiffError::Parse(_))), "{result:?}");
}

#[test]
fn numeric_keys_keep_large_neighbouring_integers_apart() {
    let config = DiffConfig::csv().key_with_order("id", KeyOrder::Numeric);
    let (summary, _) = diff(config, "id\n9007199254740992\n", "id\n9007199254740993\n").unwrap();
    assert_eq!((summary.removed, summary.added), (1, 1));

    let config = DiffConfig::csv().key_with_order("id", KeyOrder::Numeric);
    let (summary, _) = diff(config, "id\n9007199254740993\n", "id\n9007199254740992.0\n").unwrap();
    assert_eq!((summary.removed, summary.added), (1, 1));
}

#[test]
fn tolerance_must_be_finite_and_not_negative() {
    for tolerance in [f64::NAN, f64::INFINITY, -0.5] {
        let config = DiffConfig::csv().key("id").tolerance("v", tolerance);
        let result = diff(config, "id,v\n1,1\n", "id,v\n1,1\n");
        assert!(matches!(result, Err(DiffError::Parse(_))), "{tolerance}");
    }
}

#[test]
fn tolerance_compares_non_finite_text_as_text() {
    let config = || DiffConfig::csv().key("id").tolerance("v", 0.5);
    let (summary, _) = diff(config(), "id,v\n1,nan\n", "id,v\n1,nan\n").unwrap();
    assert_eq!(summary.matched, 1);
    let (summary, _) = diff(config(), "id,v\n1,inf\n", "id,v\n1,-inf\n").unwrap();
    assert_eq!(summary.changed, 1);
}
