pub fn is_name(name: &str) -> bool {
    name.split('.').count() >= 2 && name.split('.').all(is_segment)
}

pub fn is_family(prefix: &str) -> bool {
    prefix.strip_suffix(':').is_some_and(is_segment)
}

pub fn family_of(key: &str) -> Option<&str> {
    key.find(':').map(|end| &key[..=end])
}

pub fn is_segment(segment: &str) -> bool {
    let mut chars = segment.chars();
    chars.next().is_some_and(|first| first.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

pub fn is_header(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}
