use sc_app::{App, Request, Response};
use sc_chat_media::Variant;
use uuid::Uuid;

use crate::chat::Chat;
use crate::media::refused;

pub(crate) async fn serve(app: App, request: Request) -> Response {
    let Some((media_id, variant)) = parse(&request.path) else {
        return refused(400);
    };
    app.state::<Chat>().serve_media(media_id, variant).await
}

fn parse(path: &str) -> Option<(Uuid, Variant)> {
    let mut parts = path.trim_start_matches('/').split('/');
    let media_id = canonical(parts.next()?)?;
    let variant = Variant::parse(parts.next()?)?;
    if parts.next().is_some() {
        return None;
    }
    Some((media_id, variant))
}

fn canonical(raw: &str) -> Option<Uuid> {
    let shaped = raw.len() == 36
        && raw
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() || byte == b'-');
    shaped.then(|| Uuid::parse_str(raw).ok()).flatten()
}

#[cfg(test)]
mod tests {
    use sc_chat_media::Variant;
    use uuid::Uuid;

    use super::parse;

    #[test]
    fn only_a_canonical_id_and_a_known_variant_pass() {
        let id = Uuid::from_u128(7);
        assert_eq!(parse(&format!("{id}/thumb")), Some((id, Variant::Thumb)));
        assert_eq!(parse(&format!("/{id}/image")), Some((id, Variant::Image)));
        assert_eq!(parse(&format!("{id}/huge")), None);
        assert_eq!(parse(&format!("{id}/thumb/more")), None);
        assert_eq!(parse(&format!("{}/thumb", id.simple())), None);
        assert_eq!(parse("thumb"), None);
    }
}
