use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use sc_vless::{EphemeralKeypair, VerifyKeyRing, VpnBundle, hash_user_id, open_bundle};
use serde::{Deserialize, Serialize};
use wreq::Method;

use super::types::VpnAccountSnapshot;
use crate::edge::{Edge, Tier};
use crate::pro::ProClient;

pub(crate) const DEFAULT_CONFIG_URL: &str = "https://api.scnative.dev/vpn/config";
const FETCH_TIMEOUT: Duration = Duration::from_secs(12);

#[derive(Serialize)]
struct ConfigRequest {
    client_eph_pk: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    version: Option<u64>,
}

#[derive(Deserialize)]
struct ConfigResponse {
    #[serde(default)]
    not_modified: bool,
    #[serde(default)]
    envelope: Option<String>,
}

pub(crate) enum ConfigFetchOutcome {
    NotModified,
    Updated(VpnBundle),
}

pub(crate) fn resolve_verify_keys(override_csv: Option<&str>) -> Option<String> {
    if let Some(csv) = override_csv.map(str::trim).filter(|s| !s.is_empty()) {
        return Some(csv.to_string());
    }
    if let Ok(csv) = std::env::var("VPN_VERIFY_KEYS") {
        let trimmed = csv.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }
    option_env!("SC_VPN_VERIFY_KEYS")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

pub(crate) async fn fetch_config(
    client: &wreq::Client,
    edge: &Edge,
    pro: &ProClient,
    config_url: &str,
    snap: &VpnAccountSnapshot,
    cached_version: Option<u64>,
    verify_keys: &VerifyKeyRing,
) -> Result<ConfigFetchOutcome, String> {
    let eph = EphemeralKeypair::generate()
        .map_err(|err| format!("vpn ephemeral keygen failed: {err}"))?;
    let payload = serde_json::to_vec(&ConfigRequest {
        client_eph_pk: BASE64.encode(eph.public_key()),
        version: cached_version,
    })
    .map_err(|err| format!("vpn config request encode failed: {err}"))?;

    let hops = edge.plan(config_url);
    let mut last_err = "vpn config: no route".to_string();
    let mut body_bytes = None;

    for hop in &hops {
        let req = client
            .request(Method::POST, &hop.url)
            .header("x-session-id", &snap.session_id)
            .header(wreq::header::CONTENT_TYPE, "application/json")
            .body(payload.clone())
            .timeout(FETCH_TIMEOUT);
        match pro.send_for_tier(req, true, hop.tier).await {
            Ok(resp) if resp.status().is_success() => {
                edge.note_hop(hop, true);
                match resp.bytes().await {
                    Ok(bytes) => {
                        body_bytes = Some(bytes);
                        break;
                    }
                    Err(err) => {
                        last_err = format!("vpn config body read failed: {}", err.without_uri());
                    }
                }
            }
            Ok(resp) => {
                let status = resp.status().as_u16();
                if edge.hop_ok(hop, &resp) {
                    if matches!(status, 401 | 403 | 404 | 503) {
                        return Err(format!("vpn config rejected with HTTP {status}"));
                    }
                    last_err = format!("vpn config HTTP {status}");
                } else {
                    last_err = format!("vpn config {} HTTP {status}", hop.tier_label());
                }
            }
            Err(err) => {
                if hop.tier != Tier::Vpn {
                    edge.note_hop(hop, false);
                }
                last_err = format!("vpn config transport error: {}", err.without_uri());
            }
        }
    }

    let bytes = body_bytes.ok_or(last_err)?;
    let parsed: ConfigResponse = serde_json::from_slice(&bytes)
        .map_err(|err| format!("vpn config invalid JSON: {err}"))?;
    if parsed.not_modified {
        return Ok(ConfigFetchOutcome::NotModified);
    }
    let envelope_b64 = parsed
        .envelope
        .ok_or_else(|| "vpn config response missing envelope".to_string())?;
    let envelope = BASE64
        .decode(envelope_b64.as_bytes())
        .map_err(|err| format!("vpn config invalid base64 envelope: {err}"))?;
    let user_hash = hash_user_id(&snap.user_id);
    let now_unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let bundle = open_bundle(&envelope, eph, &user_hash, verify_keys, now_unix)
        .map_err(|err| format!("vpn config open_bundle failed: {err}"))?;
    Ok(ConfigFetchOutcome::Updated(bundle))
}
