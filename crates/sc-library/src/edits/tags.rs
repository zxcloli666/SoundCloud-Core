pub fn parse_tags(tag_list: &str) -> Vec<String> {
    let mut tags = Vec::new();
    let mut rest = tag_list;
    while let Some(start) = rest.find(|c: char| !c.is_whitespace()) {
        rest = &rest[start..];
        let (tag, after) = match rest.strip_prefix('"') {
            Some(inner) => match inner.find('"') {
                Some(end) => (&inner[..end], &inner[end + 1..]),
                None => word(rest),
            },
            None => word(rest),
        };
        push(&mut tags, tag);
        rest = after;
    }
    tags
}

pub fn format_tags(tags: &[String]) -> String {
    tags.iter()
        .map(|tag| tag.replace('"', "").trim().to_string())
        .filter(|tag| !tag.is_empty())
        .map(|tag| {
            if tag.contains(char::is_whitespace) {
                format!("\"{tag}\"")
            } else {
                tag
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn split_tags(input: &str) -> Vec<String> {
    let mut tags = Vec::new();
    for raw in input.split([',', '#', '\n']) {
        push(&mut tags, &raw.replace('"', ""));
    }
    tags
}

fn word(text: &str) -> (&str, &str) {
    let end = text.find(char::is_whitespace).unwrap_or(text.len());
    (&text[..end], &text[end..])
}

fn push(tags: &mut Vec<String>, tag: &str) {
    let tag = tag.trim();
    if !tag.is_empty() && !tags.iter().any(|known| known == tag) {
        tags.push(tag.to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoted_tags_keep_their_spaces() {
        assert_eq!(
            parse_tags(r#"rock "deep house" rock  lofi"#),
            ["rock", "deep house", "lofi"]
        );
        assert!(parse_tags("").is_empty());
        assert_eq!(parse_tags(r#""open quote"#), [r#""open"#, "quote"]);
    }

    #[test]
    fn tags_are_written_back_with_quotes() {
        let tags = vec![
            "deep house".to_string(),
            "rock".to_string(),
            " \"  ".to_string(),
        ];
        assert_eq!(format_tags(&tags), r#""deep house" rock"#);
    }

    #[test]
    fn typed_tags_split_on_commas_hashes_and_lines() {
        assert_eq!(
            split_tags("rock, #lofi\n\"jazz\", rock"),
            ["rock", "lofi", "jazz"]
        );
    }
}
