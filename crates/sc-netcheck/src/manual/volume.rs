use sc_i18n::{Lang, text, text_with};

use crate::model::{TargetCheck, TargetId, Tone};

const KB: u64 = 1024;
const MB: u64 = KB * KB;

pub fn speed_text(lang: Lang, bytes_per_sec: u64) -> String {
    if bytes_per_sec >= MB {
        let n = format!("{:.1}", bytes_per_sec as f64 / MB as f64);
        text_with(lang, "netcheck.detail_mbps", &[("n", &n)])
    } else {
        let n = ((bytes_per_sec as f64 / KB as f64).round() as u64).to_string();
        text_with(lang, "netcheck.detail_kbps", &[("n", &n)])
    }
}

pub fn volume_tone(target: &TargetCheck) -> Tone {
    if target.cells[0] == Tone::Pending {
        return Tone::Pending;
    }
    let Some(volume) = &target.volume else {
        return Tone::Skip;
    };
    if volume.cut {
        return Tone::Fail;
    }
    if volume.shape == "clear" || volume.shape == "slow" {
        Tone::Ok
    } else {
        Tone::Skip
    }
}

fn volume_detail(lang: Lang, tone: Tone, target: &TargetCheck) -> String {
    let Some(volume) = &target.volume else {
        return text(lang, "netcheck.detail_skip");
    };
    if tone == Tone::Skip {
        return text(lang, "netcheck.detail_skip");
    }
    let kb = (volume.bytes / KB).to_string();
    if tone == Tone::Fail {
        return text_with(lang, "netcheck.detail_vol_cut", &[("kb", &kb)]);
    }
    let key = if target.id == TargetId::Pro {
        "netcheck.detail_vol_pieces"
    } else {
        "netcheck.detail_vol_whole"
    };
    let whole = text_with(lang, key, &[("ms", &volume.ms.to_string()), ("kb", &kb)]);
    if volume.speed > 0 {
        format!("{whole}, {}", speed_text(lang, volume.speed))
    } else {
        whole
    }
}

pub fn volume_title(lang: Lang, target: &TargetCheck) -> String {
    let label = text(lang, "netcheck.col_vol");
    let tone = volume_tone(target);
    if tone == Tone::Pending {
        label
    } else {
        format!("{label}: {}", volume_detail(lang, tone, target))
    }
}
