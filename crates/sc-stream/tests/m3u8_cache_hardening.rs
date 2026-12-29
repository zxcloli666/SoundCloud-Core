use std::fs;
use std::time::Duration;

use sc_stream::{DiskCache, KeyMethod, PartFile, SegmentKey, StreamError, parse_m3u8};

#[test]
fn m3u8_non_ascii_iv_returns_err_without_panic() {
    let body = "#EXTM3U\n#EXT-X-KEY:METHOD=AES-128,URI=\"k.bin\",IV=0xяяяя\n#EXTINF:2.0,\na.ts\n";
    assert!(matches!(
        parse_m3u8(body, "https://cdn.example/p.m3u8"),
        Err(StreamError::Playlist(_))
    ));
}

#[test]
fn m3u8_overflow_extinf_and_media_sequence_never_panic() {
    let huge_extinf = "#EXTM3U\n#EXTINF:1e30,\na.ts\n";
    assert!(matches!(
        parse_m3u8(huge_extinf, "https://cdn.example/p.m3u8"),
        Err(StreamError::Playlist(_))
    ));

    let saturating_total = "#EXTM3U\n#EXTINF:1e19,\na.ts\n#EXTINF:1e19,\nb.ts\n";
    let pl = parse_m3u8(saturating_total, "https://cdn.example/p.m3u8").unwrap();
    assert_eq!(pl.segments.len(), 2);
    assert_eq!(pl.total_duration, Duration::MAX);

    let seq_overflow = "#EXTM3U\n#EXT-X-MEDIA-SEQUENCE:18446744073709551615\n#EXTINF:2.0,\na.ts\n#EXTINF:2.0,\nb.ts\n";
    assert!(matches!(
        parse_m3u8(seq_overflow, "https://cdn.example/p.m3u8"),
        Err(StreamError::Playlist(_))
    ));
}

#[test]
fn m3u8_supports_sample_aes_and_spaced_quoted_attrs() {
    let body = "\
#EXTM3U
#EXT-X-MAP: URI = \"init,v1.mp4\"
#EXT-X-KEY: METHOD = SAMPLE-AES, URI = \"key,1.bin\", IV = 0x0102030405060708090a0b0c0d0e0f10
#EXTINF:4.0,
seg0.m4s
#EXT-X-KEY: METHOD = SAMPLE-AES-CTR, URI = \"key,2.bin\"
#EXTINF:4.0,
seg1.m4s
";
    let pl = parse_m3u8(body, "https://cdn.example/dir/p.m3u8").unwrap();
    assert_eq!(
        pl.init_uri.as_deref(),
        Some("https://cdn.example/dir/init,v1.mp4")
    );
    assert_eq!(pl.segments.len(), 2);
    assert_eq!(pl.segments[0].key.method(), KeyMethod::SampleAes);
    assert_eq!(
        pl.segments[0].key,
        SegmentKey::SampleAes {
            method: KeyMethod::SampleAes,
            uri: Some("https://cdn.example/dir/key,1.bin".into()),
            iv: Some([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16]),
        }
    );
    assert_eq!(pl.segments[1].key.method(), KeyMethod::SampleAesCtr);
}

#[test]
fn disk_cache_safe_keys_orphan_cleanup_and_clear_preserves_parts() {
    let tmp = tempfile::tempdir().unwrap();
    let orphan = tmp.path().join("stale.0.part");
    fs::write(&orphan, b"stale").unwrap();

    let cache = DiskCache::open(tmp.path(), 1024 * 1024).unwrap();
    assert!(!orphan.exists(), "open must clean orphaned .part files");

    let traversal_part = cache.part_path("../etc/passwd");
    assert_eq!(traversal_part.parent(), Some(tmp.path()));
    let traversal_name = traversal_part.file_name().unwrap().to_str().unwrap();
    assert!(!traversal_name.contains(".."));
    assert!(traversal_name.len() < 80);

    let long_key = "a".repeat(400);
    let long_part = cache.part_path(&long_key);
    let long_name = long_part.file_name().unwrap().to_str().unwrap();
    assert!(long_name.len() < 80);

    let pf = PartFile::create_at(long_part).unwrap();
    pf.write_at(0, b"payload-400").unwrap();
    let committed = cache.commit_part(&long_key, &pf).unwrap();
    assert!(committed.is_file());
    assert_eq!(fs::read(&committed).unwrap(), b"payload-400");

    let active_part = PartFile::create_at(cache.part_path("active-dl")).unwrap();
    active_part.write_at(0, b"in-progress").unwrap();

    cache.clear().unwrap();
    assert!(cache.is_empty());
    assert!(!committed.exists());
    assert!(
        active_part.path().is_file(),
        "clear must not delete active .part files"
    );
}
