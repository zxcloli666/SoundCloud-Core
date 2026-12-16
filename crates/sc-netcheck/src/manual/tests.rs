use sc_i18n::Lang;
use sc_net::fail::{Fail, FailKind, Phase};

use super::{
    Column, ManualAction, Os, cell_title, fix_command, manual_steps, show_manual, speed_text,
    volume_title, volume_tone,
};
use crate::fixture::troubled;
use crate::model::{TargetCheck, TargetId, Tone, Verdict, VolumeProbe};

#[test]
fn manual_steps_and_fix_commands_follow_os() {
    let win = manual_steps(Os::Windows, "r1.relay.scnative.dev");
    assert_eq!(
        win[0].text,
        "curl.exe -v -m 15 https://r1.relay.scnative.dev/health"
    );
    assert_eq!(win[0].action, ManualAction::Copy);
    assert_eq!(win[2].action, ManualAction::Open);
    let mac = manual_steps(Os::Mac, "r1.relay.scnative.dev");
    assert_eq!(
        mac[0].text,
        "curl -v -m 15 https://r1.relay.scnative.dev/health"
    );

    assert_eq!(
        fix_command(Os::Windows),
        Some("netsh interface tcp set global timestamps=enabled")
    );
    assert_eq!(
        fix_command(Os::Linux),
        Some("sudo sysctl -w net.ipv4.tcp_timestamps=1")
    );
    assert_eq!(fix_command(Os::Mac), None);
    assert_eq!(fix_command(Os::Android), None);
    assert_eq!(fix_command(Os::Ios), None);

    assert!(show_manual(Verdict::Reset));
    assert!(show_manual(Verdict::Offline));
    assert!(!show_manual(Verdict::Ok));
    assert!(!show_manual(Verdict::Cut));
}

#[test]
fn cell_and_volume_titles_localize_in_all_languages() {
    let report = troubled();
    let target = &report.targets[0];
    assert_eq!(
        cell_title(Lang::En, Column::Tls, target),
        "TLS: reset after 12 ms"
    );
    assert_eq!(
        cell_title(Lang::Ru, Column::Tls, target),
        "TLS: сброс через 12 мс"
    );
    assert_eq!(speed_text(Lang::Fr, 2 * 1024 * 1024), "2.0 Mo/s");
    assert_eq!(speed_text(Lang::Fr, 512 * 1024), "512 Ko/s");

    let mut with_vol = TargetCheck::pending(
        TargetId::Relay,
        Some("r1".into()),
        "r1.relay.scnative.dev".into(),
    );
    assert_eq!(volume_tone(&with_vol), Tone::Pending);
    with_vol.cells = [Tone::Ok; 4];
    with_vol.volume = Some(VolumeProbe {
        host: "storage.r1.relay.scnative.dev".into(),
        shape: "clear".into(),
        bytes: 64 * 1024,
        ms: 200,
        cut: false,
        speed: 320 * 1024,
    });
    assert_eq!(volume_tone(&with_vol), Tone::Ok);
    for lang in Lang::ALL {
        assert!(!volume_title(lang, &with_vol).is_empty());
    }
    with_vol.volume.as_mut().unwrap().cut = true;
    assert_eq!(volume_tone(&with_vol), Tone::Fail);
    assert_eq!(volume_title(Lang::En, &with_vol), "VOL: cut off at 64 KB");

    let mut cert_target = target.clone();
    cert_target.probe.as_mut().unwrap().fail = Some(Fail {
        kind: FailKind::TlsCert,
        phase: Some(Phase::Tls),
        after_ms: None,
        detail: None,
    });
    cert_target.probe.as_mut().unwrap().cert_issuer = Some("CN=Proxy".into());
    assert_eq!(
        cell_title(Lang::En, Column::Tls, &cert_target),
        "TLS: foreign certificate: CN=Proxy"
    );
}
