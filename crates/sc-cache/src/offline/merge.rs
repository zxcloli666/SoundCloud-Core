use std::collections::HashSet;

pub(crate) fn merge_liked_urns(
    local: &[String],
    server: &[String],
    complete: bool,
    confirmed_empty: bool,
) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut merged: Vec<String> = Vec::new();
    let keep_local = !(complete && (!server.is_empty() || confirmed_empty));
    let from_local = local.iter().filter(|_| keep_local);
    for urn in server.iter().chain(from_local) {
        if seen.insert(urn.as_str()) {
            merged.push(urn.clone());
        }
    }
    merged
}

#[cfg(test)]
mod tests {
    use super::*;

    fn urns(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| item.to_string()).collect()
    }

    #[test]
    fn a_complete_snapshot_replaces_the_local_list() {
        let merged = merge_liked_urns(&urns(&["a", "b"]), &urns(&["c", "a"]), true, false);
        assert_eq!(merged, urns(&["c", "a"]));
    }

    #[test]
    fn an_incomplete_or_empty_snapshot_keeps_what_was_local() {
        let local = urns(&["a", "b"]);
        assert_eq!(
            merge_liked_urns(&local, &urns(&["c"]), false, false),
            urns(&["c", "a", "b"])
        );
        assert_eq!(merge_liked_urns(&local, &[], true, false), local);
        assert!(merge_liked_urns(&local, &[], true, true).is_empty());
    }
}
