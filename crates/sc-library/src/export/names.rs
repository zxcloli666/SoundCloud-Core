use std::collections::HashMap;

const MAX_NAME_LENGTH: usize = 120;
const FORBIDDEN: &str = "<>:\"/\\|?*";

pub fn sanitize_filename(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if FORBIDDEN.contains(c) || (c as u32) < 32 {
                '_'
            } else {
                c
            }
        })
        .collect();
    let collapsed = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let clipped: String = collapsed.chars().take(MAX_NAME_LENGTH).collect();
    let tidy = clipped.trim_end_matches(['.', ' ']);
    if tidy.is_empty() {
        return "_".to_string();
    }
    if reserved(tidy) {
        format!("_{tidy}")
    } else {
        tidy.to_string()
    }
}

pub fn numbered_file_names(stems: &[String], extension: &str) -> Vec<String> {
    let width = stems.len().to_string().len().max(2);
    let mut taken: HashMap<String, usize> = HashMap::new();
    stems
        .iter()
        .enumerate()
        .map(|(index, raw)| {
            let stem = sanitize_filename(raw);
            let seen = taken.entry(stem.to_lowercase()).or_default();
            *seen += 1;
            let name = if *seen == 1 {
                format!("{stem}.{extension}")
            } else {
                format!("{stem} ({}).{extension}", *seen)
            };
            format!("{:0width$} - {name}", index + 1)
        })
        .collect()
}

fn reserved(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if matches!(stem.as_str(), "con" | "prn" | "aux" | "nul") {
        return true;
    }
    let mut chars = stem.chars();
    let head: String = chars.by_ref().take(3).collect();
    let rest: Vec<char> = chars.collect();
    matches!(head.as_str(), "com" | "lpt") && rest.len() == 1 && rest[0].is_ascii_digit()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stems(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    #[test]
    fn files_are_numbered_in_list_order() {
        assert_eq!(
            numbered_file_names(&stems(&["Luma - Night", "Okto - Glass"]), "m4a"),
            ["01 - Luma - Night.m4a", "02 - Okto - Glass.m4a"]
        );
    }

    #[test]
    fn the_number_is_as_wide_as_the_list_needs() {
        let many: Vec<String> = (0..120).map(|at| format!("A - {at}")).collect();
        let names = numbered_file_names(&many, "mp3");
        assert_eq!(names[0], "001 - A - 0.mp3");
        assert_eq!(names[119], "120 - A - 119.mp3");
    }

    #[test]
    fn the_same_name_twice_stays_apart_without_the_number() {
        assert_eq!(
            numbered_file_names(&stems(&["A - a", "a - A"]), "m4a"),
            ["01 - A - a.m4a", "02 - a - A (2).m4a"]
        );
    }

    #[test]
    fn a_file_name_is_safe_on_every_system() {
        assert_eq!(sanitize_filename("AC/DC: Live?\n"), "AC_DC_ Live__");
        assert_eq!(
            sanitize_filename("  lots   of\tspace ... "),
            "lots of_space"
        );
        assert_eq!(sanitize_filename("..."), "_");
        assert_eq!(sanitize_filename("con.mp3"), "_con.mp3");
        assert_eq!(sanitize_filename("COM1"), "_COM1");
        assert_eq!(sanitize_filename("com12"), "com12");
        assert_eq!(sanitize_filename(&"x".repeat(200)).len(), 120);
    }
}
