use sc_settings::{merge_patch, reset_keys, to_map};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Sample {
    volume: u8,
    title: String,
    note: Option<String>,
}

impl Default for Sample {
    fn default() -> Self {
        Self {
            volume: 50,
            title: "none".to_owned(),
            note: None,
        }
    }
}

fn patch(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map,
        _ => panic!("patch must be an object"),
    }
}

#[test]
fn to_map_uses_serde_names_and_keeps_null_fields() {
    let map = to_map(&Sample::default());
    assert_eq!(map.len(), 3);
    assert_eq!(map["volume"], json!(50));
    assert_eq!(map["note"], Value::Null);
}

#[test]
fn merge_patch_changes_only_given_keys() {
    let current = Sample::default();
    let next = merge_patch(&current, &patch(json!({"volume": 7, "note": "hi"}))).unwrap();
    assert_eq!(next.volume, 7);
    assert_eq!(next.note.as_deref(), Some("hi"));
    assert_eq!(next.title, "none");
}

#[test]
fn merge_patch_can_set_an_option_back_to_null() {
    let current = Sample {
        note: Some("x".to_owned()),
        ..Sample::default()
    };
    let next = merge_patch(&current, &patch(json!({"note": null}))).unwrap();
    assert_eq!(next.note, None);
}

#[test]
fn merge_patch_refuses_unknown_keys_and_leaves_value_alone() {
    let current = Sample::default();
    let err = merge_patch(&current, &patch(json!({"volume": 1, "bogus": true}))).unwrap_err();
    assert_eq!(err, "unknown setting bogus");
    assert_eq!(current, Sample::default());
}

#[test]
fn merge_patch_reports_wrong_types() {
    let err = merge_patch(&Sample::default(), &patch(json!({"volume": "loud"}))).unwrap_err();
    assert!(err.contains("invalid type"), "{err}");
    let err = merge_patch(&Sample::default(), &patch(json!({"volume": 300}))).unwrap_err();
    assert!(err.contains("invalid value"), "{err}");
}

#[test]
fn merge_patch_with_empty_patch_returns_equal_value() {
    let current = Sample {
        volume: 9,
        ..Sample::default()
    };
    assert_eq!(merge_patch(&current, &Map::new()).unwrap(), current);
}

#[test]
fn reset_keys_restores_only_named_fields() {
    let current = Sample {
        volume: 9,
        title: "kept".to_owned(),
        note: Some("gone".to_owned()),
    };
    let keys = vec!["volume".to_owned(), "note".to_owned()];
    let next = reset_keys(&current, &keys).unwrap();
    assert_eq!(next.volume, 50);
    assert_eq!(next.note, None);
    assert_eq!(next.title, "kept");
}

#[test]
fn reset_keys_refuses_unknown_keys() {
    let keys = vec!["volume".to_owned(), "bogus".to_owned()];
    let err = reset_keys(&Sample::default(), &keys).unwrap_err();
    assert_eq!(err, "unknown setting bogus");
}

#[test]
fn reset_keys_with_no_keys_changes_nothing() {
    let current = Sample {
        volume: 3,
        ..Sample::default()
    };
    assert_eq!(reset_keys(&current, &[]).unwrap(), current);
}
