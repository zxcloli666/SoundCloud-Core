mod common;

use common::{
    InitSpec, SampleInput, build_init_segment, build_media_segment, encrypt_cbcs, encrypt_cenc,
    encrypt_hls_aes128, extract_mdat, make_box, make_fullbox,
};
use sc_cenc::{CencError, CencSession, decrypt_cenc_segment, decrypt_hls_aes128};

const KEY: [u8; 16] = [
    0x2b, 0x7e, 0x15, 0x16, 0x28, 0xae, 0xd2, 0xa6, 0xab, 0xf7, 0x15, 0x88, 0x09, 0xcf, 0x4f, 0x3c,
];

#[test]
fn cbcs_constant_iv_without_senc_box() {
    const CONST_IV: [u8; 16] = [0x77u8; 16];
    let init = build_init_segment(&InitSpec {
        scheme: b"cbcs",
        original_format: b"mp4a",
        per_sample_iv_size: 0,
        crypt_blocks: 2,
        skip_blocks: 2,
        constant_iv: Some(&CONST_IV),
    });
    let session = CencSession::from_init(&init, KEY).unwrap();
    let plain: Vec<u8> = (0..133u8).collect();
    let mut cipher = plain.clone();
    encrypt_cbcs(&KEY, &CONST_IV, &mut cipher, 2, 2, None);

    let seg = build_media_segment(
        &[SampleInput {
            data: cipher,
            iv: &[],
            subsamples: None,
        }],
        false,
    );
    assert_eq!(extract_mdat(&session.decrypt_segment(&seg).unwrap()), plain);
}

#[test]
fn hls_aes128_pkcs7_roundtrip_and_padding_errors() {
    let iv = [0x01u8; 16];
    for len in [0usize, 1, 15, 16, 17, 32, 100] {
        let plain: Vec<u8> = (0..len).map(|i| (i * 19) as u8).collect();
        let ct = encrypt_hls_aes128(&plain, &KEY, &iv);
        assert_eq!(decrypt_hls_aes128(&ct, &KEY, &iv).unwrap(), plain);
    }
    assert_eq!(
        decrypt_hls_aes128(&[], &KEY, &iv),
        Err(CencError::InvalidInputLen(0))
    );
    assert_eq!(
        decrypt_hls_aes128(&[0u8; 15], &KEY, &iv),
        Err(CencError::InvalidInputLen(15))
    );

    let mut bad_last = encrypt_hls_aes128(b"hello world", &KEY, &iv);
    let last = bad_last.len() - 1;
    bad_last[last] ^= 0xff;
    assert_eq!(
        decrypt_hls_aes128(&bad_last, &KEY, &iv),
        Err(CencError::InvalidPadding)
    );

    let mut bad_interior = encrypt_hls_aes128(b"0123456789abcdefhello", &KEY, &iv);
    bad_interior[11] ^= 0x01;
    assert_eq!(
        decrypt_hls_aes128(&bad_interior, &KEY, &iv),
        Err(CencError::InvalidPadding)
    );
}

#[test]
fn negative_cases_on_corrupt_boxes() {
    assert_eq!(
        CencSession::from_init(&[], KEY).unwrap_err(),
        CencError::MissingBox("moov")
    );
    assert_eq!(
        CencSession::from_init(&[0, 0, 0, 4, b'f', b't', b'y', b'p'], KEY).unwrap_err(),
        CencError::InvalidBox("box size smaller than header")
    );
    assert_eq!(
        CencSession::from_init(&[0, 0, 0, 99, b'f', b't', b'y', b'p'], KEY).unwrap_err(),
        CencError::InvalidBox("box exceeds parent")
    );
    let unsupported = build_init_segment(&InitSpec {
        scheme: b"cbc1",
        original_format: b"mp4a",
        per_sample_iv_size: 16,
        crypt_blocks: 0,
        skip_blocks: 0,
        constant_iv: None,
    });
    assert_eq!(
        CencSession::from_init(&unsupported, KEY).unwrap_err(),
        CencError::UnsupportedScheme(*b"cbc1")
    );
    assert_eq!(
        decrypt_cenc_segment(&make_box(b"ftyp", b"isom"), &KEY).unwrap_err(),
        CencError::MissingBox("moof")
    );
}

#[test]
fn saio_huge_entry_count_fails_without_oom() {
    let mfhd = make_fullbox(b"mfhd", 0, 0, &1u32.to_be_bytes());
    let tfhd = make_fullbox(b"tfhd", 0, 0x020000, &1u32.to_be_bytes());
    let saio = make_fullbox(b"saio", 0, 0, &u32::MAX.to_be_bytes());
    let traf = make_box(b"traf", &[tfhd, saio].concat());
    let moof = make_box(b"moof", &[mfhd, traf].concat());
    let mdat = make_box(b"mdat", &[0u8; 16]);
    assert!(matches!(
        decrypt_cenc_segment(&[moof, mdat].concat(), &KEY),
        Err(CencError::InvalidBox(_))
    ));
}

#[test]
fn saio_count_mismatch_is_rejected() {
    let mfhd = make_fullbox(b"mfhd", 0, 0, &1u32.to_be_bytes());
    let tfhd = make_fullbox(b"tfhd", 0, 0x020000, &1u32.to_be_bytes());
    let trun = make_fullbox(
        b"trun",
        0,
        0x000200,
        &[0, 0, 0, 3, 0, 0, 0, 4, 0, 0, 0, 4, 0, 0, 0, 4],
    );
    let saiz = make_fullbox(b"saiz", 0, 0, &[8, 0, 0, 0, 3]);
    let saio_body = [2u32.to_be_bytes(), 0u32.to_be_bytes(), 8u32.to_be_bytes()].concat();
    let saio = make_fullbox(b"saio", 0, 0, &saio_body);
    let traf = make_box(b"traf", &[tfhd, trun, saiz, saio].concat());
    let moof = make_box(b"moof", &[mfhd, traf].concat());
    let mdat = make_box(b"mdat", &[0u8; 12]);
    assert_eq!(
        decrypt_cenc_segment(&[moof, mdat].concat(), &KEY).unwrap_err(),
        CencError::InvalidBox("saio entry count mismatch")
    );
}

#[test]
fn saiz_zero_default_size_without_senc_decrypts_statelessly() {
    let plain1 = b"first sample data 1234".to_vec();
    let plain2 = b"second sample data 5678".to_vec();
    let (iv1, iv2) = ([0x11u8; 8], [0x22u8; 8]);
    let (mut enc1, mut enc2) = (plain1.clone(), plain2.clone());
    encrypt_cenc(&KEY, &iv1, &mut enc1, None);
    encrypt_cenc(&KEY, &iv2, &mut enc2, None);

    let mfhd = make_fullbox(b"mfhd", 0, 0, &1u32.to_be_bytes());
    let tfhd = make_fullbox(b"tfhd", 0, 0x020000, &1u32.to_be_bytes());
    let aux_box = make_box(b"free", &[&iv1[..], &iv2[..]].concat());
    let saiz = make_fullbox(
        b"saiz",
        0,
        0,
        &[&[0u8][..], &2u32.to_be_bytes(), &[8u8, 8u8]].concat(),
    );
    let trun = make_fullbox(
        b"trun",
        0,
        0x000200,
        &[
            2u32.to_be_bytes(),
            (enc1.len() as u32).to_be_bytes(),
            (enc2.len() as u32).to_be_bytes(),
        ]
        .concat(),
    );
    let saio_len = 20;
    let aux_offset =
        (8 + mfhd.len() + 8 + tfhd.len() + trun.len() + saiz.len() + saio_len + 8) as u32;
    let saio = make_fullbox(
        b"saio",
        0,
        0,
        &[1u32.to_be_bytes(), aux_offset.to_be_bytes()].concat(),
    );
    let traf = make_box(b"traf", &[tfhd, trun, saiz, saio, aux_box].concat());
    let moof = make_box(b"moof", &[mfhd, traf].concat());
    let mdat = make_box(b"mdat", &[enc1, enc2].concat());
    let dec = decrypt_cenc_segment(&[moof, mdat].concat(), &KEY).unwrap();
    assert_eq!(extract_mdat(&dec), [plain1, plain2].concat());
}

#[test]
fn moof_does_not_steal_mdat_across_next_moof() {
    let mfhd = make_fullbox(b"mfhd", 0, 0, &1u32.to_be_bytes());
    let tfhd = make_fullbox(b"tfhd", 0, 0x020000, &1u32.to_be_bytes());
    let trun = make_fullbox(b"trun", 0, 0x000200, &[0, 0, 0, 1, 0, 0, 0, 8]);
    let traf = make_box(b"traf", &[tfhd, trun].concat());
    let moof1 = make_box(b"moof", &[mfhd.clone(), traf].concat());
    let moof2 = make_box(b"moof", &[mfhd].concat());
    let mdat2 = make_box(b"mdat", &[0u8; 8]);
    assert_eq!(
        decrypt_cenc_segment(&[moof1, moof2, mdat2].concat(), &KEY).unwrap_err(),
        CencError::MissingBox("mdat")
    );
}
