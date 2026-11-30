use std::net::{IpAddr, Ipv4Addr};
use std::time::Duration;

use futures_util::future::{BoxFuture, FutureExt};
use rustls::RootCertStore;
use rustls::pki_types::CertificateDer;
use sc_net::fail::{FailKind, Phase};
use sc_net::test_server::{GOOD_CERT, acceptor, acceptor_with};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use super::{Budget, Tls, probe, status_of};
use crate::model::{EnvInfo, PhaseProbe};
use crate::probe::{NetProbe, TcpStats};

const OTHER_CERT: &[u8] = include_bytes!("fixtures/other.der");
const OTHER_KEY: &[u8] = include_bytes!("fixtures/other.key.der");
const LOCALHOST: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

fn trusting_good() -> Tls {
    let mut roots = RootCertStore::empty();
    roots.add(CertificateDer::from(GOOD_CERT.to_vec())).unwrap();
    Tls::with_roots(roots).unwrap()
}

struct StubTcpProbe(TcpStats);

impl NetProbe for StubTcpProbe {
    fn detect_env(&self) -> BoxFuture<'static, EnvInfo> {
        async { EnvInfo::default() }.boxed()
    }

    fn tcp_stats(&self, _stream: &TcpStream) -> Option<TcpStats> {
        Some(self.0)
    }
}

#[derive(Clone, Copy)]
enum Mode {
    Healthy(u64),
    ResetOnAccept,
    CloseAfterHello,
    Blackhole,
    StallAfterTls,
    WrongCert,
}

async fn serve(mode: Mode) -> u16 {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let good = acceptor(&[]);
    let other = acceptor_with(OTHER_CERT, OTHER_KEY, &[]);
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let (good, other) = (good.clone(), other.clone());
            tokio::spawn(async move {
                match mode {
                    Mode::ResetOnAccept => {
                        let mut buf = [0u8; 512];
                        let _ = socket.read(&mut buf).await;
                        let _ = socket.set_zero_linger();
                    }
                    Mode::CloseAfterHello => {
                        let mut buf = [0u8; 512];
                        let _ = socket.read(&mut buf).await;
                        let _ = socket.shutdown().await;
                    }
                    Mode::Blackhole => {
                        tokio::time::sleep(Duration::from_secs(30)).await;
                    }
                    Mode::StallAfterTls => {
                        let _held = good.accept(socket).await;
                        tokio::time::sleep(Duration::from_secs(30)).await;
                    }
                    Mode::WrongCert => {
                        let _ = other.accept(socket).await;
                    }
                    Mode::Healthy(delay_ms) => {
                        let Ok(mut tls) = good.accept(socket).await else {
                            return;
                        };
                        let mut buf = [0u8; 512];
                        let _ = tls.read(&mut buf).await;
                        tokio::time::sleep(Duration::from_millis(delay_ms)).await;
                        let _ = tls
                            .write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\nok")
                            .await;
                        let _ = tls.shutdown().await;
                    }
                }
            });
        }
    });
    port
}

fn quick() -> Budget {
    Budget {
        tcp: Duration::from_millis(500),
        tls: Duration::from_millis(600),
        first_byte: Duration::from_millis(600),
    }
}

async fn run(mode: Mode) -> PhaseProbe {
    run_with(mode, None).await
}

async fn run_with(mode: Mode, os_probe: Option<&dyn NetProbe>) -> PhaseProbe {
    let port = serve(mode).await;
    probe(
        "localhost",
        LOCALHOST,
        port,
        "/health",
        &trusting_good(),
        quick(),
        os_probe,
    )
    .await
}

fn kind_and_phase(report: &PhaseProbe) -> Option<(FailKind, Option<Phase>)> {
    report.fail.as_ref().map(|fail| (fail.kind, fail.phase))
}

#[tokio::test]
async fn a_healthy_server_gets_every_phase_timed() {
    let report = run(Mode::Healthy(120)).await;
    assert_eq!(report.fail, None, "{report:?}");
    assert_eq!(report.status, Some(200));
    assert!(report.first_byte_ms.unwrap() >= 120, "{report:?}");
    assert!(report.tcp_ms.is_some() && report.tls_ms.is_some());
    assert_eq!(report.addr, Some(LOCALHOST));
    assert!(report.passed());
    assert_eq!(report.tcp_timestamps, None);
}

#[tokio::test]
async fn tcp_stats_from_os_probe_are_recorded_on_the_phase_probe() {
    let stub = StubTcpProbe(TcpStats {
        timestamps: false,
        syn_retrans: Some(2),
    });
    let report = run_with(Mode::Healthy(10), Some(&stub)).await;
    assert!(report.passed());
    assert_eq!(report.tcp_timestamps, Some(false));
    assert_eq!(report.syn_retrans, Some(2));
}

#[tokio::test]
async fn a_reset_during_the_handshake_is_a_reset_with_its_delay() {
    let report = run(Mode::ResetOnAccept).await;
    assert_eq!(
        kind_and_phase(&report),
        Some((FailKind::Reset, Some(Phase::Tls))),
        "{report:?}"
    );
    assert!(report.fail.unwrap().after_ms.is_some());
}

#[tokio::test]
async fn a_close_after_the_client_hello_is_closed_not_reset() {
    let report = run(Mode::CloseAfterHello).await;
    assert_eq!(
        kind_and_phase(&report),
        Some((FailKind::Closed, Some(Phase::Tls))),
        "{report:?}"
    );
}

#[tokio::test]
async fn silence_after_the_connect_is_a_tls_timeout() {
    let report = run(Mode::Blackhole).await;
    assert_eq!(
        kind_and_phase(&report),
        Some((FailKind::Timeout, Some(Phase::Tls)))
    );
    assert_eq!(report.fail.unwrap().after_ms, Some(600));
    assert!(report.tcp_ms.is_some());
}

#[tokio::test]
async fn a_stall_after_the_handshake_is_a_first_byte_timeout() {
    let report = run(Mode::StallAfterTls).await;
    assert_eq!(
        kind_and_phase(&report),
        Some((FailKind::Timeout, Some(Phase::FirstByte)))
    );
    assert!(report.tls_ms.is_some());
}

#[tokio::test]
async fn a_foreign_certificate_names_its_issuer() {
    let report = run(Mode::WrongCert).await;
    assert_eq!(
        kind_and_phase(&report),
        Some((FailKind::TlsCert, Some(Phase::Tls))),
        "{report:?}"
    );
    assert_eq!(
        report.cert_issuer.as_deref(),
        Some("CN=Test Intercept Root, O=Test Antivirus")
    );
}

#[tokio::test]
async fn a_closed_port_is_refused() {
    let free = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let port = free.local_addr().unwrap().port();
    drop(free);
    let report = probe(
        "localhost",
        LOCALHOST,
        port,
        "/",
        &trusting_good(),
        Budget::default(),
        None,
    )
    .await;
    assert_eq!(
        kind_and_phase(&report),
        Some((FailKind::Refused, Some(Phase::Tcp)))
    );
    assert_eq!(report.tcp_ms, None);
}

#[test]
fn the_status_line_is_parsed() {
    assert_eq!(status_of(b"HTTP/1.1 502 Bad Gateway\r\n"), Some(502));
    assert_eq!(status_of(b"HTTP/2 200\r\n"), Some(200));
    assert_eq!(status_of(b"\x16\x03\x01"), None);
    assert_eq!(status_of(b""), None);
}

#[test]
fn the_public_roots_build() {
    assert!(Tls::public().is_some());
}
