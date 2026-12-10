use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use sc_i18n::{Lang, text};

fn literals(dir: &Path, found: &mut BTreeSet<String>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            literals(&path, found);
            continue;
        }
        if path.extension().is_none_or(|e| e != "rs") {
            continue;
        }
        let source = fs::read_to_string(&path).unwrap();
        for opener in ["plain(\"", "counted(\"", "lang, \"", "key: \""] {
            for chunk in source.split(opener).skip(1) {
                let key = chunk.split('"').next().unwrap_or_default();
                if key.starts_with("pay.") {
                    found.insert(key.to_string());
                }
            }
        }
    }
}

fn resolves(lang: Lang, key: &str) -> bool {
    [
        key.to_string(),
        format!("{key}_one"),
        format!("{key}_other"),
    ]
    .iter()
    .any(|k| text(lang, k) != *k)
}

#[test]
fn every_text_key_used_in_the_crate_exists_in_all_languages() {
    let mut keys = BTreeSet::new();
    literals(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut keys,
    );
    assert!(keys.len() > 15, "{}", keys.len());
    for lang in Lang::ALL {
        for key in &keys {
            assert!(resolves(lang, key), "{} missing {key}", lang.code());
        }
    }
}
