pub(crate) fn stamp(text: &str, open: u8, close: u8, strict: bool) -> Option<(f64, usize)> {
    let bytes = text.as_bytes();
    if bytes.first() != Some(&open) {
        return None;
    }
    let (minutes, mut at) = digits(bytes, 1, 1, 3)?;
    if bytes.get(at) != Some(&b':') {
        return None;
    }
    at += 1;
    let (seconds, end) = digits(bytes, at, 2, 2)?;
    if strict && seconds >= 60.0 {
        return None;
    }
    at = end;
    let mut fraction = 0.0;
    if matches!(bytes.get(at), Some(b'.' | b':')) {
        let (value, end) = digits(bytes, at + 1, 1, 3)?;
        let places = end - at - 1;
        fraction = value * 10f64.powi(3 - places as i32) / 1000.0;
        at = end;
    }
    if bytes.get(at) != Some(&close) {
        return None;
    }
    Some((minutes * 60.0 + seconds + fraction, at + 1))
}

fn digits(bytes: &[u8], from: usize, min: usize, max: usize) -> Option<(f64, usize)> {
    let mut end = from;
    while end < bytes.len() && end - from < max && bytes[end].is_ascii_digit() {
        end += 1;
    }
    if end - from < min {
        return None;
    }
    let value = bytes[from..end]
        .iter()
        .fold(0.0, |sum, digit| sum * 10.0 + f64::from(digit - b'0'));
    Some((value, end))
}
