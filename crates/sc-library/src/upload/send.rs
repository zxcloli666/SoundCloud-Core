use std::path::Path;
use std::time::Duration;

use sc_net::Role;
use sc_net::wreq::multipart::{Form, Part};
use sc_net::wreq::{self, Body, Method, header};
use serde_json::Value;

use crate::library::Library;
use crate::upload::UploadRequest;
use crate::upload::failure::{FailureKind, UploadFailure};
use crate::upload::stream::{Reporter, file_stream};

const UPLOAD_PATH: &str = "/tracks/upload";
const UPLOAD_TIMEOUT: Duration = Duration::from_secs(60 * 60);
const ARTWORK_MAX_BYTES: u64 = 8 * 1024 * 1024;

struct Artwork {
    bytes: Vec<u8>,
    file_name: String,
    mime: &'static str,
}

impl Library {
    pub(super) async fn send_upload(
        &self,
        id: &str,
        request: &UploadRequest,
    ) -> Result<Value, UploadFailure> {
        let path = Path::new(&request.path);
        let total = tokio::fs::metadata(path)
            .await
            .ok()
            .filter(|meta| meta.is_file() && meta.len() > 0)
            .map(|meta| meta.len())
            .ok_or_else(|| UploadFailure::file("audio_unreadable"))?;
        let file_name = file_name_of(path);
        let artwork = match request.artwork.as_deref() {
            Some(artwork) => Some(read_artwork(Path::new(artwork)).await?),
            None => None,
        };
        let reporter = Reporter {
            library: self.clone(),
            id: id.to_string(),
            total,
        };
        reporter.emit(0);
        let api = &self.0.api;
        let net = api.net();
        let url = format!(
            "{}{UPLOAD_PATH}",
            api.base_for(UPLOAD_PATH).trim_end_matches('/')
        );
        let token = api
            .session()
            .map(|session| session.token)
            .unwrap_or_default();
        let fields = request.fields.parts();
        let mut last = UploadFailure::of(FailureKind::Network);
        for (index, hop) in net.edge().upload_plan(&url).into_iter().enumerate() {
            let file = tokio::fs::File::open(path)
                .await
                .map_err(|_| UploadFailure::file("audio_unreadable"))?;
            let body = Body::wrap_stream(file_stream(file, reporter.clone()));
            let form = form(&fields, artwork.as_ref(), body, total, &file_name)?;
            let (builder, flight) = net.tracer().begin(
                net.client(),
                Method::POST,
                &hop,
                Role::of_index(index),
                "upload",
            );
            let sent = builder
                .header("x-session-id", &token)
                .timeout(UPLOAD_TIMEOUT)
                .multipart(form)
                .send()
                .await;
            let response = match sent {
                Ok(response) => response,
                Err(error) if error.is_connect() => {
                    flight.broke(&error);
                    net.edge().note_hop(&hop, false);
                    last = UploadFailure::of(FailureKind::Network);
                    continue;
                }
                Err(error) => {
                    flight.broke(&error);
                    return Err(UploadFailure::of(FailureKind::Network));
                }
            };
            flight.answered(response.status().as_u16(), 0);
            net.edge().note_hop(&hop, true);
            return answer(response).await;
        }
        Err(last)
    }
}

fn form(
    fields: &[(&'static str, String)],
    artwork: Option<&Artwork>,
    body: Body,
    total: u64,
    file_name: &str,
) -> Result<Form, UploadFailure> {
    let mut form = Form::new();
    for (key, value) in fields {
        form = form.text(*key, value.clone());
    }
    if let Some(artwork) = artwork {
        let part = Part::bytes(artwork.bytes.clone())
            .file_name(artwork.file_name.clone())
            .mime_str(artwork.mime)
            .map_err(|_| UploadFailure::file("artwork_unsupported"))?;
        form = form.part("artwork", part);
    }
    Ok(form.part(
        "asset",
        Part::stream_with_length(body, total).file_name(file_name.to_string()),
    ))
}

async fn answer(response: wreq::Response) -> Result<Value, UploadFailure> {
    let status = response.status();
    let retry_after = response
        .headers()
        .get(header::RETRY_AFTER)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse().ok());
    let body: Value = response.json().await.unwrap_or(Value::Null);
    if status.is_success() {
        return Ok(body);
    }
    Err(UploadFailure::server(status.as_u16(), &body, retry_after))
}

async fn read_artwork(path: &Path) -> Result<Artwork, UploadFailure> {
    let mime = match extension_of(path).as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        _ => return Err(UploadFailure::file("artwork_unsupported")),
    };
    let meta = tokio::fs::metadata(path)
        .await
        .map_err(|_| UploadFailure::file("artwork_unreadable"))?;
    if meta.len() > ARTWORK_MAX_BYTES {
        return Err(UploadFailure::file("artwork_too_large"));
    }
    let bytes = tokio::fs::read(path)
        .await
        .map_err(|_| UploadFailure::file("artwork_unreadable"))?;
    Ok(Artwork {
        bytes,
        file_name: file_name_of(path),
        mime,
    })
}

fn extension_of(path: &Path) -> String {
    path.extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
}

pub(super) fn file_name_of(path: &Path) -> String {
    path.file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("track")
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names_and_extensions_come_from_the_path() {
        let path = Path::new("music").join("Night Drive.FLAC");
        assert_eq!(file_name_of(&path), "Night Drive.FLAC");
        assert_eq!(extension_of(&path), "flac");
        assert_eq!(extension_of(Path::new("cover")), "");
    }
}
