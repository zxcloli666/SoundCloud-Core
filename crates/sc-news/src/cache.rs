use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use percent_encoding::percent_decode_str;
use sc_app::{Builder, Request, Response};
use sc_net::sniff_content_type;

use crate::catalog::NewsIndex;
use crate::parse::parse_index;
use crate::rules::{INDEX_MAX_BYTES, is_served_media_name, media_ext};

pub const NEWS_MEDIA_ROUTE: &str = "news_media";
pub const NEWS_MEDIA_URL_PREFIX: &str = "/m/news_media/";
const IMMUTABLE: &str = "public, max-age=31536000, immutable";

static NEXT_TMP: AtomicU64 = AtomicU64::new(1);

#[derive(Clone)]
pub struct NewsCache {
    index_path: PathBuf,
    media_dir: PathBuf,
}

impl NewsCache {
    pub fn new(data_dir: &Path) -> Self {
        let news_dir = data_dir.join("news");
        let index_path = news_dir.join("index.json");
        let media_dir = news_dir.join("media");
        Self {
            index_path,
            media_dir,
        }
    }

    pub fn media_dir(&self) -> &Path {
        &self.media_dir
    }

    pub fn load_index_sync(&self) -> Option<NewsIndex> {
        let bytes = fs::read(&self.index_path).ok()?;
        if bytes.len() > INDEX_MAX_BYTES {
            return None;
        }
        let value = serde_json::from_slice(&bytes).ok()?;
        parse_index(&value)
    }

    pub fn scan_media_sync(&self) -> HashSet<String> {
        let mut names = HashSet::new();
        let Ok(entries) = fs::read_dir(&self.media_dir) else {
            return names;
        };
        for entry in entries.flatten() {
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if !meta.is_file() || meta.len() == 0 {
                continue;
            }
            if let Some(name) = entry.file_name().to_str()
                && is_served_media_name(name)
            {
                names.insert(name.to_owned());
            }
        }
        names
    }

    pub async fn save_index(&self, bytes: &[u8]) -> io::Result<()> {
        write_atomic(&self.index_path, bytes).await
    }

    pub async fn save_media(&self, file_name: &str, bytes: &[u8]) -> io::Result<()> {
        if !is_served_media_name(file_name) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "bad media filename",
            ));
        }
        write_atomic(&self.media_dir.join(file_name), bytes).await
    }

    pub async fn gc_media(&self, keep: &HashSet<String>) -> Vec<String> {
        let mut removed = Vec::new();
        let Ok(mut entries) = tokio::fs::read_dir(&self.media_dir).await else {
            return removed;
        };
        while let Ok(Some(entry)) = entries.next_entry().await {
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            if is_served_media_name(&name)
                && !keep.contains(&name)
                && tokio::fs::remove_file(entry.path()).await.is_ok()
            {
                removed.push(name);
            }
        }
        removed
    }
}

pub fn register_route(app: &mut Builder, media_dir: PathBuf) {
    app.route(NEWS_MEDIA_ROUTE, move |_, request| {
        let dir = media_dir.clone();
        async move { serve_media(&dir, &request).await }
    });
    app.share(NEWS_MEDIA_ROUTE);
}

pub fn media_file_name(sha256: &str, path: &str) -> Option<String> {
    let ext = media_ext(path)?;
    Some(format!("{sha256}.{ext}"))
}

pub fn sniff_matches_ext(bytes: &[u8], path: &str) -> bool {
    let Some(ext) = media_ext(path) else {
        return false;
    };
    let sniffed = sniff_content_type(bytes);
    match ext {
        "webp" => sniffed == "image/webp",
        "png" => sniffed == "image/png",
        "jpg" | "jpeg" => sniffed == "image/jpeg",
        "gif" => sniffed == "image/gif",
        "avif" => sniffed == "image/avif",
        _ => false,
    }
}

pub fn content_type_for(filename: &str) -> &'static str {
    let lower = filename.to_ascii_lowercase();
    if lower.ends_with(".webp") {
        "image/webp"
    } else if lower.ends_with(".png") {
        "image/png"
    } else if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        "image/jpeg"
    } else if lower.ends_with(".gif") {
        "image/gif"
    } else if lower.ends_with(".avif") {
        "image/avif"
    } else {
        "application/octet-stream"
    }
}

async fn serve_media(dir: &Path, request: &Request) -> Response {
    let name = percent_decode_str(&request.path)
        .decode_utf8()
        .map(|s| s.into_owned())
        .unwrap_or_default();
    if name.is_empty() || name.contains("..") || name.contains('/') || name.contains('\\') {
        return Response::new(400);
    }
    if !is_served_media_name(&name) {
        return Response::new(404);
    }
    let path = dir.join(&name);
    let Ok(bytes) = tokio::fs::read(&path).await else {
        return Response::new(404);
    };
    Response::bytes(content_type_for(&name), bytes).header("cache-control", IMMUTABLE)
}

async fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    let seq = NEXT_TMP.fetch_add(1, Ordering::Relaxed);
    let tmp = PathBuf::from(format!(
        "{}.tmp-{}-{seq}",
        path.display(),
        std::process::id()
    ));
    if let Err(err) = tokio::fs::write(&tmp, bytes).await {
        let _ = tokio::fs::remove_file(&tmp).await;
        return Err(err);
    }
    if let Err(err) = tokio::fs::rename(&tmp, path).await {
        let _ = tokio::fs::remove_file(&tmp).await;
        return Err(err);
    }
    Ok(())
}
