use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use url::Url;

use crate::outcome::Outcome;
use crate::testkit::{self, CVV, FakeSg, FakeYuno, NUMBER, PENDING, open_real};
use crate::visit::{PageEnd, Visit, visit};

async fn navigate(entry: &str, url: &str, name: &str) -> Option<Outcome> {
    let params = match entry {
        "bind" => testkit::bind_params(),
        "token" => testkit::yuno_params(),
        _ => json!({}),
    };
    open_real(
        entry,
        params,
        FakeSg::new(PENDING),
        &format!("{name}-{entry}"),
    )
    .navigate(url.into())
    .await
    .unwrap()
}

#[tokio::test]
async fn every_bundle_closes_the_window_on_a_boosty_finishing_page() {
    let done = Some(Outcome::Pending { reason: None });
    let failed = Some(Outcome::Pending {
        reason: Some("confirm_failed".into()),
    });
    for entry in ["bind", "token", "confirm"] {
        for (url, want) in [
            (
                "https://pay.boosty.to/app/payment/result?result=success",
                &done,
            ),
            (
                "https://pay.boosty.to/app/payment/result?result=fail",
                &failed,
            ),
            ("https://pay.boosty.to/app/payment/result", &done),
            ("https://boosty.to/", &done),
            ("https://boosty.to/app/settings/payments?tab=cards", &done),
            ("https://pay.boosty.to/app/payment/status/42", &done),
            ("https://PAY.Boosty.to/app/done", &done),
        ] {
            assert_eq!(
                &navigate(entry, url, "real-nav-end").await,
                want,
                "{entry} {url}"
            );
        }
    }
}

#[tokio::test]
async fn bank_payment_form_and_foreign_pages_keep_the_window_open() {
    for entry in ["bind", "token", "confirm"] {
        for url in [
            "https://acs.payeko.ru/3ds?id=1",
            "https://checkout.y.uno/payment?session=s1&3ds=true",
            "https://pay.boosty.to/new/payment/3ds",
            "https://pay.boosty.to/new/payment/binding?id=1",
            "https://pay.boosty.to/app/payment/3ds-check",
            "https://api-pay.boosty.to/payment/callback",
            "https://api.boosty.to/v1/x",
            "https://boosty.to.evil.example/app/payment/result?result=success",
            "https://evilboosty.to/",
            "https://boosty.to@evil.example/",
            "https://boosty.to:8443/",
            "http://pay.boosty.to/app/payment/result?result=success",
            "about:blank",
        ] {
            assert_eq!(
                navigate(entry, url, "real-nav-stay").await,
                None,
                "{entry} {url}"
            );
        }
    }
}

async fn token(yuno: Arc<FakeYuno>, name: &str) -> Outcome {
    open_real("token", testkit::yuno_params(), yuno, name)
        .submit(testkit::card())
        .await
        .unwrap()
}

#[tokio::test]
async fn the_token_script_turns_the_card_into_a_token() {
    let yuno = FakeYuno::new(
        200,
        json!({"token": "tok-1", "card_data": {"iin": "424242", "lfd": "4242"}}),
    );
    assert_eq!(
        token(yuno.clone(), "real-token").await,
        Outcome::Token {
            token: "tok-1".into()
        }
    );
    let seen = yuno.seen.lock().unwrap();
    assert_eq!(seen.len(), 1);
    let url = Url::parse(&seen[0].url).unwrap();
    assert_eq!(url.host_str(), Some("api.y.uno"));
    assert_eq!(url.path(), "/v1/checkout/sessions/cs-1/token");
    let headers = format!("{:?}", seen[0].headers);
    assert!(headers.contains("pk-1") && !headers.contains(NUMBER));
    let body: Value = serde_json::from_slice(&seen[0].body).unwrap();
    let card = &body["payment_method"]["card"];
    assert_eq!(card["number"], NUMBER);
    assert_eq!(card["security_code"], CVV);
    assert_eq!(
        (
            card["expiration_month"].clone(),
            card["expiration_year"].clone()
        ),
        (json!(12), json!(28))
    );
    assert_eq!(card["holder_name"], "CARD HOLDER");
    let browser = &body["payment_method"]["customer"]["browser_info"];
    assert_eq!(browser["browser_time_difference"], "-180");
    assert_eq!(browser["language"], "ru-RU");
}

#[tokio::test]
async fn the_token_script_sends_a_refused_number_back_and_fails_an_outage() {
    for status in [400, 422] {
        assert_eq!(
            token(FakeYuno::new(status, json!({})), "real-token-refused").await,
            Outcome::Invalid {
                field: "number".into()
            }
        );
    }
    for status in [401, 404, 429, 500] {
        assert_eq!(
            token(FakeYuno::new(status, json!({})), "real-token-outage").await,
            Outcome::failed("token")
        );
    }
    assert_eq!(
        token(
            FakeYuno::new(200, json!({"token": "bad token\n"})),
            "real-token-bad"
        )
        .await,
        Outcome::failed("bad_token")
    );
}

#[tokio::test]
async fn token_pages_open_only_on_its_page_hosts() {
    let session = open_real(
        "token",
        testkit::yuno_params(),
        FakeYuno::new(200, json!({})),
        "real-token-pages",
    );
    assert!(session.takes_page("https://checkout.y.uno/payment?session=s1&3ds=true"));
    assert!(!session.takes_page("https://evil.example/"));
}

#[tokio::test]
async fn the_confirm_bundle_has_no_form_and_ends_where_the_window_says() {
    let session = open_real("confirm", json!({}), FakeSg::new(PENDING), "real-confirm");
    assert!(session.submit(testkit::card()).await.is_err());
    assert!(session.takes_page("https://pay.boosty.to/app/confirm?id=1"));
    assert!(!session.takes_page("https://acs.payeko.ru/3ds"));
    let shown = Mutex::new(vec![]);
    let reached = visit(
        &session,
        "https://pay.boosty.to/app/confirm?id=1",
        Duration::from_secs(5),
        async |url: String| {
            shown.lock().unwrap().push(url);
            PageEnd::Done(Outcome::Pending { reason: None })
        },
    )
    .await;
    assert_eq!(
        reached,
        Visit::Result {
            outcome: Outcome::Pending { reason: None }
        }
    );
    assert_eq!(
        shown.lock().unwrap().as_slice(),
        ["https://pay.boosty.to/app/confirm?id=1"]
    );
}

#[tokio::test]
async fn a_visit_is_refused_off_its_hosts_and_closed_on_close_or_budget() {
    let session = open_real("confirm", json!({}), FakeSg::new(PENDING), "real-visit");
    let never = async |_: String| -> PageEnd { std::future::pending().await };
    assert_eq!(
        visit(
            &session,
            "https://evil.example/",
            Duration::from_secs(5),
            never
        )
        .await,
        Visit::Refused
    );
    assert_eq!(
        visit(
            &session,
            "https://pay.boosty.to/x",
            Duration::from_secs(5),
            async |_: String| PageEnd::Closed
        )
        .await,
        Visit::Closed
    );
    assert_eq!(
        visit(
            &session,
            "https://pay.boosty.to/x",
            Duration::from_millis(50),
            never
        )
        .await,
        Visit::Closed
    );
}

#[test]
fn a_visit_serializes_flat_for_the_front() {
    let shown = serde_json::to_string(&Visit::Result {
        outcome: Outcome::Pending { reason: None },
    })
    .unwrap();
    assert_eq!(shown, r#"{"end":"result","outcome":{"state":"pending"}}"#);
    assert_eq!(
        serde_json::to_string(&Visit::Closed).unwrap(),
        r#"{"end":"closed"}"#
    );
}
