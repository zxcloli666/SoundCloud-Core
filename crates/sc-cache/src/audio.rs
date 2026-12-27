use std::path::Path;

pub(crate) const MIN_AUDIO_SIZE: u64 = 8192;
pub(crate) const SNIFF_LEN: usize = 16;

const DURATION_TOLERANCE_MS: u64 = 4000;
const DURATION_TOLERANCE_FRAC: f64 = 0.04;

pub(crate) fn is_valid_audio(prefix: &[u8], total_size: u64) -> bool {
    total_size >= MIN_AUDIO_SIZE && has_audio_magic(prefix)
}

pub(crate) fn has_audio_magic(prefix: &[u8]) -> bool {
    let mpeg_sync = prefix.len() >= 2 && prefix[0] == 0xff && prefix[1] & 0xe0 == 0xe0;
    prefix.starts_with(b"ID3")
        || mpeg_sync
        || is_mp4_container(prefix)
        || prefix.starts_with(b"OggS")
        || prefix.starts_with(b"RIFF")
        || prefix.starts_with(b"fLaC")
}

pub(crate) fn is_mp4_container(prefix: &[u8]) -> bool {
    prefix.len() >= 8 && &prefix[4..8] == b"ftyp"
}

pub(crate) fn is_valid_file(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|meta| meta.len() >= MIN_AUDIO_SIZE)
}

pub(crate) fn file_len(path: &Path) -> u64 {
    std::fs::metadata(path).map_or(0, |meta| meta.len())
}

pub(crate) fn duration_ok(actual: u64, expected: u64) -> bool {
    let tolerance = DURATION_TOLERANCE_MS.max((expected as f64 * DURATION_TOLERANCE_FRAC) as u64);
    actual + tolerance >= expected
}

pub(crate) async fn is_m4a(path: &Path) -> bool {
    use tokio::io::AsyncReadExt;
    let Ok(mut file) = tokio::fs::File::open(path).await else {
        return false;
    };
    let mut head = [0u8; SNIFF_LEN];
    let read = file.read(&mut head).await.unwrap_or(0);
    is_mp4_container(&head[..read])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_mp4_container() {
        assert!(is_mp4_container(b"\x00\x00\x00\x20ftypM4A "));
        assert!(!is_mp4_container(b"ID3\x04\x00\x00\x00\x00"));
        assert!(!is_mp4_container(b"OggS\x00\x02\x00\x00"));
        assert!(!is_mp4_container(b"\xff\xf1\x50\x80"));
    }

    #[test]
    fn only_known_audio_heads_of_enough_size_pass() {
        let big = MIN_AUDIO_SIZE;
        for head in [
            &b"ID3\x04"[..],
            &b"\xff\xfb\x90\x00"[..],
            &b"\x00\x00\x00\x20ftypM4A "[..],
            &b"OggS"[..],
            &b"RIFF"[..],
            &b"fLaC"[..],
        ] {
            assert!(is_valid_audio(head, big), "{head:?}");
            assert!(!is_valid_audio(head, big - 1), "{head:?} too small");
        }
        assert!(!is_valid_audio(b"<html>", big));
        assert!(!is_valid_audio(b"", big));
    }

    #[test]
    fn only_a_shorter_file_reads_as_truncated() {
        assert!(duration_ok(180_000, 181_000));
        assert!(duration_ok(200_000, 30_000));
        assert!(!duration_ok(30_000, 181_000));
        assert!(duration_ok(175_000, 180_000));
        assert!(!duration_ok(170_000, 180_000));
        assert!(!duration_ok(1_000_000, 1_100_000));
    }
}
