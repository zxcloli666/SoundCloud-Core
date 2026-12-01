use super::*;

fn guard() -> Guard {
    Guard::new(&["proxy-ee.smart-glocal.com".into(), "Fp-Gw.com".into()], 3)
}

fn get(url: &str) -> Request {
    Request {
        url: url.into(),
        method: "GET".into(),
        headers: vec![],
        body: vec![],
    }
}

#[test]
fn listed_https_hosts_pass_in_any_letter_case() {
    let guard = guard();
    assert_eq!(
        guard.check(&get("https://proxy-ee.smart-glocal.com/widget/v1/init")),
        Ok(())
    );
    assert_eq!(
        guard.check(&get("https://FP-GW.com/static/fp.js?x=1")),
        Ok(())
    );
}

#[test]
fn a_host_outside_the_list_is_denied() {
    for url in [
        "https://evil.example/",
        "https://proxy-ee.smart-glocal.com.evil.example/",
        "https://evil.example/proxy-ee.smart-glocal.com",
        "https://sub.proxy-ee.smart-glocal.com/",
        "https://smart-glocal.com/",
    ] {
        assert_eq!(guard().check(&get(url)), Err(Denied::ForeignHost), "{url}");
    }
}

#[test]
fn plain_http_and_other_schemes_are_denied() {
    for url in [
        "http://proxy-ee.smart-glocal.com/",
        "ftp://proxy-ee.smart-glocal.com/",
        "file:///etc/passwd",
        "wss://proxy-ee.smart-glocal.com/",
    ] {
        assert_eq!(guard().check(&get(url)), Err(Denied::NotHttps), "{url}");
    }
}

#[test]
fn ip_literals_and_private_ranges_are_denied() {
    for url in [
        "https://127.0.0.1/",
        "https://10.0.0.1/",
        "https://192.168.1.1/",
        "https://172.16.0.1/",
        "https://169.254.169.254/latest/meta-data",
        "https://0.0.0.0/",
        "https://[::1]/",
        "https://[fd00::1]/",
        "https://[::ffff:10.0.0.1]/",
        "https://2130706433/",
        "https://0x7f.1/",
        "https://8.8.8.8/",
    ] {
        assert_eq!(guard().check(&get(url)), Err(Denied::IpLiteral), "{url}");
    }
}

#[test]
fn local_names_are_never_on_a_list() {
    for host in [
        "localhost",
        "printer.local",
        "db.internal",
        "nas.lan",
        "a.localhost",
        "router.home.arpa",
    ] {
        assert!(!valid_host_list(&[host.to_string()]), "{host}");
    }
}

#[test]
fn a_list_needs_real_domains() {
    assert!(valid_host_list(&[
        "proxy-ee.smart-glocal.com".into(),
        "fp-gw.com".into()
    ]));
    assert!(valid_host_list(&[]));
    for bad in [
        vec!["".to_string()],
        vec!["10.0.0.1".to_string()],
        vec!["[::1]".to_string()],
        vec!["a.example/path".to_string()],
        vec!["a.example:8443".to_string()],
        vec!["user@a.example".to_string()],
        vec!["single".to_string()],
        vec!["a.example.".to_string()],
    ] {
        assert!(!valid_host_list(&bad), "{bad:?}");
    }
}

#[test]
fn ports_and_credentials_in_the_url_are_denied() {
    for url in [
        "https://proxy-ee.smart-glocal.com:8443/",
        "https://proxy-ee.smart-glocal.com:443@evil.example/",
        "https://user:pass@proxy-ee.smart-glocal.com/",
        "not a url",
    ] {
        assert!(guard().check(&get(url)).is_err(), "{url}");
    }
}

#[test]
fn the_call_cap_is_enforced() {
    let guard = guard();
    for _ in 0..3 {
        assert_eq!(guard.check(&get("https://fp-gw.com/")), Ok(()));
    }
    assert_eq!(
        guard.check(&get("https://fp-gw.com/")),
        Err(Denied::TooManyCalls)
    );
}

#[test]
fn methods_headers_and_body_are_bounded() {
    let mut request = get("https://fp-gw.com/");
    request.method = "TRACE".into();
    assert_eq!(guard().check(&request), Err(Denied::BadMethod));
    let mut request = get("https://fp-gw.com/");
    request.headers = vec![("Host".into(), "evil.example".into())];
    assert_eq!(guard().check(&request), Err(Denied::BadHeader));
    let mut request = get("https://fp-gw.com/");
    request.method = "post".into();
    request.body = vec![0; MAX_BODY + 1];
    assert_eq!(guard().check(&request), Err(Denied::BodyTooBig));
}

#[test]
fn only_https_pages_on_real_domains_open_in_the_confirm_window() {
    assert!(acceptable_page("https://acs.payeko.ru/3ds?x=1"));
    for bad in [
        "http://acs.payeko.ru/",
        "https://127.0.0.1/",
        "https://localhost/",
        "javascript:alert(1)",
        "file:///etc/passwd",
        "https://user@acs.payeko.ru/",
        "nonsense",
    ] {
        assert!(!acceptable_page(bad), "{bad}");
    }
}

#[test]
fn a_page_opens_only_on_its_hosts_or_their_subdomains() {
    let hosts = vec!["y.uno".to_string()];
    for good in [
        "https://checkout.y.uno/payment?session=s&3ds=true",
        "https://api.y.uno/x",
        "https://y.uno/",
    ] {
        assert!(page_on(good, &hosts), "{good}");
    }
    for bad in [
        "https://checkout.y.uno.evil.example/",
        "https://evil-y.uno/",
        "https://evil.example/?next=https://checkout.y.uno/",
        "http://checkout.y.uno/",
        "https://checkout.y.uno:8443/",
        "https://user@checkout.y.uno/",
        "https://uno/",
    ] {
        assert!(!page_on(bad, &hosts), "{bad}");
    }
    assert!(page_on("https://acs.payeko.ru/3ds", &[]));
    assert!(!page_on("http://acs.payeko.ru/3ds", &[]));
    assert!(!page_on("https://10.0.0.1/", &[]));
}
