use std::fs;
use std::path::{Path, PathBuf};

use sc_app::{App, Request, Response};

use crate::local::Local;
use crate::tags::Cover;

pub const COVER_ROUTE: &str = "local";
pub(crate) const MAX_COVER_BYTES: usize = 20 * 1024 * 1024;

const COVERS_DIR: &str = "local-covers";
const NO_STORE: &str = "no-store";
const NO_CACHE: &str = "no-cache";

pub fn covers_dir(data_dir: &Path) -> PathBuf {
    data_dir.join(COVERS_DIR)
}

pub fn cover_url(id: &str) -> String {
    format!("/m/{COVER_ROUTE}/{id}/cover")
}

pub(crate) fn valid_id(id: &str) -> bool {
    (1..=64).contains(&id.len()) && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

pub(crate) fn valid_cover_name(name: &str) -> bool {
    let Some((stem, ext)) = name.split_once('.') else {
        return false;
    };
    valid_id(stem) && content_type_for_ext(ext).is_some()
}

pub(crate) fn content_type_for(name: &str) -> Option<&'static str> {
    let (_, ext) = name.split_once('.')?;
    content_type_for_ext(ext)
}

fn content_type_for_ext(ext: &str) -> Option<&'static str> {
    match ext {
        "jpg" | "jpeg" => Some("image/jpeg"),
        "png" => Some("image/png"),
        "webp" => Some("image/webp"),
        "gif" => Some("image/gif"),
        _ => None,
    }
}

fn real_covers_dir_sync(dir: &Path, create: bool) -> Option<PathBuf> {
    match fs::symlink_metadata(dir) {
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.is_dir() {
                return None;
            }
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound && create => {
            fs::create_dir_all(dir).ok()?;
            let meta = fs::symlink_metadata(dir).ok()?;
            if meta.file_type().is_symlink() || !meta.is_dir() {
                return None;
            }
        }
        Err(_) => return None,
    }
    fs::canonicalize(dir).ok()
}

pub(crate) fn has_real_cover_file(dir: &Path, name: &str) -> bool {
    if !valid_cover_name(name) {
        return false;
    }
    let Some(real_dir) = real_covers_dir_sync(dir, false) else {
        return false;
    };
    let path = real_dir.join(name);
    let Ok(meta) = fs::symlink_metadata(&path) else {
        return false;
    };
    if meta.file_type().is_symlink() || !meta.is_file() || meta.len() == 0 {
        return false;
    }
    fs::canonicalize(&path).is_ok_and(|real| real.starts_with(&real_dir))
}

pub(crate) fn store_cover(dir: &Path, id: &str, cover: &Cover) -> Option<String> {
    if !valid_id(id) || cover.data.is_empty() || cover.data.len() > MAX_COVER_BYTES {
        return None;
    }
    let real_dir = real_covers_dir_sync(dir, true)?;
    let name = format!("{id}.{}", cover.extension);
    if !valid_cover_name(&name) {
        return None;
    }
    let target = real_dir.join(&name);
    if let Ok(meta) = fs::symlink_metadata(&target)
        && meta.file_type().is_symlink()
    {
        return None;
    }
    let tmp_name = format!(".{id}.{}.tmp", fastrand::u64(..));
    let tmp_path = real_dir.join(&tmp_name);
    if fs::write(&tmp_path, &cover.data).is_err() {
        let _ = fs::remove_file(&tmp_path);
        return None;
    }
    if fs::rename(&tmp_path, &target).is_err() {
        let _ = fs::remove_file(&tmp_path);
        return None;
    }
    remove_covers_except(&real_dir, id, Some(&name));
    Some(name)
}

pub(crate) fn remove_covers(dir: &Path, id: &str) {
    if !valid_id(id) {
        return;
    }
    let Some(real_dir) = real_covers_dir_sync(dir, false) else {
        return;
    };
    remove_covers_except(&real_dir, id, None);
}

fn remove_covers_except(real_dir: &Path, id: &str, keep: Option<&str>) {
    let Ok(entries) = fs::read_dir(real_dir) else {
        return;
    };
    let prefix = format!("{id}.");
    for entry in entries.flatten() {
        let file_name = entry.file_name();
        let Some(name) = file_name.to_str() else {
            continue;
        };
        if !name.starts_with(&prefix) || keep == Some(name) || !valid_cover_name(name) {
            continue;
        }
        let path = entry.path();
        if let Ok(meta) = fs::symlink_metadata(&path)
            && !meta.file_type().is_symlink()
            && meta.is_file()
        {
            let _ = fs::remove_file(path);
        }
    }
}

pub(crate) async fn serve(app: App, request: Request) -> Response {
    let Some(id) = parse_route(&request.path) else {
        return refused(400);
    };
    let local = app.state::<Local>();
    let cover_name = {
        let state = local.lock();
        state
            .stored
            .tracks
            .get(id)
            .and_then(|track| track.cover.clone())
    };
    let Some(name) = cover_name else {
        return refused(404);
    };
    match read_cover_safe(&local.0.covers_dir, &name).await {
        Some((content_type, bytes)) => ok_image(content_type, bytes),
        None => refused(404),
    }
}

pub(crate) fn checked_cover(dir: &Path, name: &str) -> Option<(&'static str, PathBuf)> {
    if !valid_cover_name(name) {
        return None;
    }
    let content_type = content_type_for(name)?;
    let dir_meta = fs::symlink_metadata(dir).ok()?;
    if dir_meta.file_type().is_symlink() || !dir_meta.is_dir() {
        return None;
    }
    let real_dir = fs::canonicalize(dir).ok()?;
    let path = real_dir.join(name);
    let meta = fs::symlink_metadata(&path).ok()?;
    if meta.file_type().is_symlink()
        || !meta.is_file()
        || meta.len() == 0
        || meta.len() > MAX_COVER_BYTES as u64
    {
        return None;
    }
    let real_path = fs::canonicalize(&path).ok()?;
    real_path
        .starts_with(&real_dir)
        .then_some((content_type, real_path))
}

pub(crate) async fn read_cover_safe(dir: &Path, name: &str) -> Option<(&'static str, Vec<u8>)> {
    let (dir, name) = (dir.to_path_buf(), name.to_owned());
    let (content_type, path) = tokio::task::spawn_blocking(move || checked_cover(&dir, &name))
        .await
        .ok()??;
    let bytes = tokio::fs::read(&path).await.ok()?;
    if bytes.is_empty() || bytes.len() > MAX_COVER_BYTES {
        return None;
    }
    Some((content_type, bytes))
}

pub(crate) fn refused(status: u16) -> Response {
    Response::new(status).header("cache-control", NO_STORE)
}

pub(crate) fn ok_image(content_type: &str, bytes: Vec<u8>) -> Response {
    Response::bytes(content_type, bytes)
        .header("cache-control", NO_CACHE)
        .header("x-content-type-options", "nosniff")
}

fn parse_route(path: &str) -> Option<&str> {
    let mut parts = path.trim_start_matches('/').split('/');
    let id = parts.next()?;
    let leaf = parts.next()?;
    if parts.next().is_some() || leaf != "cover" || !valid_id(id) {
        return None;
    }
    Some(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn route_parses_only_canonical_id_and_cover_leaf() {
        let id = "0123456789abcdef0123";
        assert_eq!(parse_route(&format!("{id}/cover")), Some(id));
        assert_eq!(parse_route(&format!("/{id}/cover")), Some(id));
        assert_eq!(parse_route(&format!("{id}/other")), None);
        assert_eq!(parse_route(&format!("{id}/cover/extra")), None);
        assert_eq!(parse_route("UPPER/cover"), None);
        assert_eq!(parse_route("../cover"), None);
        assert_eq!(parse_route("/cover"), None);
    }

    #[test]
    fn valid_cover_name_rejects_drive_prefix_and_bad_stems() {
        assert!(valid_cover_name("0123456789abcdef0123.png"));
        assert!(!valid_cover_name("C:x.png"));
        assert!(!valid_cover_name("0123.extra.png"));
        assert!(!valid_cover_name("0123.PNG"));
        assert!(!valid_cover_name("UPPER.png"));
        assert!(!valid_cover_name("../0123.png"));
    }
}
