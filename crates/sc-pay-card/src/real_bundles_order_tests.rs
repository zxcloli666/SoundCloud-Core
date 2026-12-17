use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use crate::bundle::tests::{SERIAL, key, keys, signed};
use crate::bundle::{Bundle, CONTRACT_V3, Flow};
use crate::fetch::{Fetch, Request, Response};
use crate::outcome::Outcome;
use crate::session::{self, Session};
use crate::testkit;

const CISPAY_SBP_LUA: &str = r#"
local BASE = "https://cispay.app/api/merchant/v1"
local POLL_MS = 3000

local params = type(inputs.params) == "table" and inputs.params or {}
local tx_id = type(params.tx_id) == "string" and params.tx_id or ""
local pay_url = type(params.payment_url) == "string" and params.payment_url or nil

local function text_of(v)
  if type(v) == "string" and v ~= "" then return v end
  return nil
end

local function num_of(v)
  if type(v) == "number" and v > 0 then return math.floor(v) end
  return nil
end

local function api(method, path)
  local resp = http({
    url = BASE .. path,
    method = method,
    headers = { ["Accept"] = "application/json" },
  })
  if resp.status == 0 then return 0, nil end
  local parsed = nil
  if type(resp.body) == "string" and resp.body ~= "" then
    local ok, decoded = pcall(json_decode, resp.body)
    if ok and type(decoded) == "table" then parsed = decoded end
  end
  return resp.status, parsed
end

local function fallback_open(reason)
  if pay_url ~= nil then
    return { state = "open", url = pay_url }
  end
  return { state = "failed", reason = reason }
end

local function qr_outcome(qr, expires_in)
  return {
    state = "qr",
    qr = qr,
    url = pay_url,
    expires_in = expires_in,
    can_refresh = true,
    poll_ms = POLL_MS,
  }
end

local function init_sbp(regenerate, expires_in)
  local path = "/payments/" .. urlencode(tx_id) .. "/init-sbp"
  if regenerate then path = path .. "?regenerate=true" end
  local status, body = api("POST", path)
  local qr = type(body) == "table" and text_of(body.sbp_qr_payload) or nil
  if status == 200 and qr ~= nil then
    return qr_outcome(qr, expires_in)
  end
  return fallback_open("init_sbp_" .. tostring(status))
end

local function public_status()
  return api("GET", "/payments/public-status/" .. urlencode(tx_id))
end

local function check_terminal(st)
  if type(st) ~= "table" then return nil end
  if text_of(st.block_reason) ~= nil then
    return { state = "failed", reason = "blocked" }
  end
  if st.status == "PAID" then
    return { state = "succeeded" }
  end
  if st.status == "EXPIRED" then
    return { state = "failed", reason = "expired" }
  end
  if st.status == "FAILED" then
    return { state = "failed", reason = "declined" }
  end
  return nil
end

if tx_id == "" then
  return fallback_open("missing_tx_id")
end

if inputs.action == "refresh" then
  local _, st = public_status()
  local done = check_terminal(st)
  if done ~= nil then return done end
  local exp = type(st) == "table" and num_of(st.expires_in_seconds) or nil
  return init_sbp(true, exp)
end

if inputs.action == "poll" then
  local status, st = public_status()
  if status ~= 200 or type(st) ~= "table" then
    return { state = "pending", poll_ms = POLL_MS }
  end
  local done = check_terminal(st)
  if done ~= nil then return done end
  if st.sbp_retry_available == true then
    return init_sbp(true, num_of(st.expires_in_seconds))
  end
  return { state = "pending", poll_ms = POLL_MS }
end

local status, st = public_status()
if status ~= 200 or type(st) ~= "table" then
  return init_sbp(false, nil)
end
local done = check_terminal(st)
if done ~= nil then return done end

local exp = num_of(st.expires_in_seconds)
local existing = text_of(st.sbp_qr_payload)
if existing ~= nil and st.sbp_retry_available ~= true then
  return qr_outcome(existing, exp)
end
return init_sbp(st.sbp_retry_available == true, exp)
"#;

struct ScriptedFetch {
    replies: Mutex<VecDeque<(u16, Value)>>,
    seen: Mutex<Vec<Request>>,
}

impl ScriptedFetch {
    fn new(replies: Vec<(u16, Value)>) -> Arc<Self> {
        Arc::new(Self {
            replies: Mutex::new(replies.into()),
            seen: Mutex::new(Vec::new()),
        })
    }
}

impl Fetch for ScriptedFetch {
    fn call(&self, request: Request) -> Response {
        self.seen.lock().unwrap().push(request);
        let (status, body) = self
            .replies
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or((500, json!({})));
        Response {
            status,
            body: serde_json::to_vec(&body).unwrap(),
            error: None,
        }
    }
}

fn cispay_session(fetch: Arc<dyn Fetch>, name: &str) -> Session {
    let bundle = signed(
        Bundle {
            contract: CONTRACT_V3,
            serial: SERIAL + 1,
            not_after: 2_000,
            kid: "k1".into(),
            entry: "cispay_sbp".into(),
            flow: Flow::Order,
            allowed_hosts: vec!["cispay.app".into()],
            page_hosts: vec!["cispay.app".into()],
            qr_hosts: vec!["sub.nspk.ru".into(), "qr.nspk.ru".into()],
            script: CISPAY_SBP_LUA.into(),
            sig: String::new(),
        },
        &key(1),
    );
    session::open(
        bundle,
        json!({
            "tx_id": "tx-1",
            "payment_url": "https://cispay.app/pay/tx-1",
            "is_subscription": true,
        }),
        testkit::env(),
        &keys(1),
        &testkit::serials(name),
        1_000,
        fetch,
    )
    .unwrap()
}

#[tokio::test]
async fn cispay_sbp_start_poll_refresh_and_paid() {
    let fetch = ScriptedFetch::new(vec![
        (200, json!({"status": "PENDING", "expires_in_seconds": 840})),
        (200, json!({"sbp_qr_payload": "https://sub.nspk.ru/qr1"})),
        (
            200,
            json!({"status": "PENDING", "sbp_retry_available": false}),
        ),
        (200, json!({"status": "PENDING", "expires_in_seconds": 600})),
        (200, json!({"sbp_qr_payload": "https://sub.nspk.ru/qr2"})),
        (200, json!({"status": "PAID"})),
    ]);
    let session = cispay_session(fetch.clone(), "cispay-happy");

    let started = session.call("start").await.unwrap();
    assert_eq!(
        started,
        Outcome::Qr {
            qr: "https://sub.nspk.ru/qr1".into(),
            url: Some("https://cispay.app/pay/tx-1".into()),
            expires_in: Some(840),
            can_refresh: Some(true),
            poll_ms: Some(3000),
        }
    );

    assert_eq!(
        session.call("poll").await.unwrap(),
        Outcome::Pending { reason: None }
    );

    let refreshed = session.call("refresh").await.unwrap();
    assert_eq!(
        refreshed,
        Outcome::Qr {
            qr: "https://sub.nspk.ru/qr2".into(),
            url: Some("https://cispay.app/pay/tx-1".into()),
            expires_in: Some(600),
            can_refresh: Some(true),
            poll_ms: Some(3000),
        }
    );

    assert_eq!(
        session.call("poll").await.unwrap(),
        Outcome::Succeeded { reason: None }
    );

    let seen = fetch.seen.lock().unwrap();
    assert!(seen[1].url.ends_with("/payments/tx-1/init-sbp"));
    assert!(
        seen[4]
            .url
            .ends_with("/payments/tx-1/init-sbp?regenerate=true")
    );
}

#[tokio::test]
async fn cispay_sbp_falls_back_to_open_and_refuses_foreign_qr_host() {
    let fallback_fetch = ScriptedFetch::new(vec![
        (200, json!({"status": "PENDING"})),
        (502, json!({"detail": "upstream"})),
    ]);
    let s1 = cispay_session(fallback_fetch, "cispay-fallback");
    assert_eq!(
        s1.call("start").await.unwrap(),
        Outcome::Open {
            url: "https://cispay.app/pay/tx-1".into(),
            alt: vec![],
        }
    );

    let spoofed = ScriptedFetch::new(vec![
        (200, json!({"status": "PENDING"})),
        (200, json!({"sbp_qr_payload": "https://evil.example/steal"})),
    ]);
    let s2 = cispay_session(spoofed, "cispay-spoof");
    assert_eq!(s2.call("start").await.unwrap(), Outcome::failed("bad_qr"));
}
