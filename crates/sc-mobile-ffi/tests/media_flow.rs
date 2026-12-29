mod common;

#[cfg(feature = "cenc")]
#[test]
fn cenc_session_and_hls_aes128_roundtrip() {
    use sc_mobile_ffi::{MobileCencSession, decrypt_hls_aes128};

    let init = common::build_cenc_init();
    let key = (0u8..16).collect::<Vec<_>>();
    let session = MobileCencSession::from_init(init, key).unwrap();
    assert!(session.is_encrypted());
    assert!(session.clear_init().windows(4).any(|w| w == b"mp4a"));

    let plaintext = b"sc-mobile-ffi-cenc-audio-frame-0123456789abcdef";
    let iv8 = [1u8, 2, 3, 4, 5, 6, 7, 8];
    let plain_seg = common::build_cenc_segment(plaintext, &iv8);
    let encrypted_seg = session.decrypt_segment(plain_seg).unwrap();
    let ciphertext = common::extract_mdat(&encrypted_seg);
    assert_ne!(ciphertext, plaintext);

    let rewrapped = common::build_cenc_segment(&ciphertext, &iv8);
    let decrypted_seg = session.decrypt_segment(rewrapped).unwrap();
    assert_eq!(common::extract_mdat(&decrypted_seg), plaintext);

    let hls_key = vec![
        0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd, 0xee,
        0xff,
    ];
    let hls_iv = vec![
        0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c, 0x0d, 0x0e, 0x0f,
        0x10,
    ];
    let hls_cipher = vec![
        0xf8, 0xc3, 0x7f, 0x06, 0x23, 0x33, 0x1b, 0xb6, 0x05, 0x13, 0x68, 0x88, 0x58, 0x2c, 0xa7,
        0x26, 0x53, 0x4e, 0x37, 0x76, 0x15, 0xef, 0xf5, 0x66, 0x59, 0x64, 0x1c, 0x03, 0x08, 0xab,
        0x4f, 0xb1,
    ];
    let clear = decrypt_hls_aes128(hls_cipher, hls_key, hls_iv).unwrap();
    assert_eq!(clear, b"hello mobile hls!");
}

#[cfg(feature = "stream")]
#[test]
fn hls_manifest_parse_and_disk_cache_prefetch() {
    use std::fs;
    use std::sync::Arc;

    use sc_mobile_ffi::{
        MobileDiskCache, MobileError, MobileFetchResponse, MobileSegmentFetcher,
        parse_hls_manifest_json,
    };

    let m3u8 = "#EXTM3U\n#EXT-X-MEDIA-SEQUENCE:0\n#EXTINF:5.0,\nseg0.aac\n#EXTINF:4.5,\nseg1.aac\n";
    let parsed_json =
        parse_hls_manifest_json(m3u8.into(), "https://cdn.scnative.dev/t/index.m3u8".into())
            .unwrap();
    let parsed: serde_json::Value = serde_json::from_str(&parsed_json).unwrap();
    assert_eq!(parsed["segments"].as_array().unwrap().len(), 2);
    assert_eq!(parsed["total_duration_ms"], 9500);

    struct MemFetcher(String);
    impl MobileSegmentFetcher for MemFetcher {
        fn fetch(
            &self,
            url: String,
            _start: Option<u64>,
            _end: Option<u64>,
        ) -> Result<MobileFetchResponse, MobileError> {
            let data = if url.ends_with("index.m3u8") {
                self.0.as_bytes().to_vec()
            } else if url.ends_with("seg0.aac") {
                b"AAAABBBB".to_vec()
            } else {
                b"CCCCDDDD".to_vec()
            };
            Ok(MobileFetchResponse {
                status: 200,
                total_len: Some(data.len() as u64),
                content_range_start: Some(0),
                data,
            })
        }
    }

    let dir = common::unique_tmp_path("cache");
    let cache = MobileDiskCache::open(dir.to_string_lossy().into_owned(), 1024 * 1024).unwrap();
    let fetcher: Arc<dyn MobileSegmentFetcher> = Arc::new(MemFetcher(m3u8.to_owned()));
    let path = cache
        .prefetch_hls(
            fetcher,
            "https://cdn.scnative.dev/t/index.m3u8".into(),
            "track-42".into(),
            None,
        )
        .unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"AAAABBBBCCCCDDDD");
    assert!(cache.contains("track-42".into()));
    assert_eq!(cache.cache_size_bytes(), 16);

    let part_file = dir.join("active.part");
    fs::write(&part_file, b"in-flight").unwrap();
    cache.cache_clear().unwrap();
    assert_eq!(cache.cache_size_bytes(), 0);
    assert!(
        part_file.exists(),
        "cache_clear must keep active .part files"
    );

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap();
    let fetcher2: Arc<dyn MobileSegmentFetcher> = Arc::new(MemFetcher(m3u8.to_owned()));
    let path_in_rt = rt.block_on(async {
        cache
            .prefetch_hls(
                fetcher2,
                "https://cdn.scnative.dev/t/index.m3u8".into(),
                "track-43".into(),
                None,
            )
            .unwrap()
    });
    assert_eq!(fs::read(&path_in_rt).unwrap(), b"AAAABBBBCCCCDDDD");
    let _ = fs::remove_dir_all(&dir);
}
