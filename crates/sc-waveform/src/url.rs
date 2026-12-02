use sc_net::constants::is_domain_whitelisted;
use url::Url;

pub fn normalize_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut url = Url::parse(trimmed).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    let host = url.host_str()?.to_ascii_lowercase();
    if host.is_empty() || is_domain_whitelisted(&host) {
        return None;
    }
    url.set_scheme("https").ok()?;
    let path = url.path();
    if path.len() >= 4 && path[path.len() - 4..].eq_ignore_ascii_case(".png") {
        let next = format!("{}.json", &path[..path.len() - 4]);
        url.set_path(&next);
    }
    Some(url.into())
}
