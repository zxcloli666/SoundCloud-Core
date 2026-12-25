use super::*;

#[test]
fn natural_order_handles_numbers_case_and_accents() {
    assert_eq!(cmp_natural("Track 2", "Track 10"), Ordering::Less);
    assert_eq!(cmp_natural("Café", "cafe"), Ordering::Equal);
    assert_eq!(cmp_natural("beta", "Alpha"), Ordering::Greater);
}

#[test]
fn date_parser_handles_iso_sc_and_date_only_formats() {
    assert!(parse_date_ms("2024-05-28T12:00:00Z").is_some());
    assert!(parse_date_ms("2024/05/28 12:00:00 +0000").is_some());
    assert!(parse_date_ms("2024-05-28").is_some());
    assert_eq!(parse_date_ms(""), None);
    assert_eq!(parse_date_ms("bad"), None);
    assert!(parse_date_ms("2024-05-28").unwrap() > parse_date_ms("2023-01-01").unwrap());
}
