mod common;

use common::{
    InitSpec, SampleInput, build_init_segment, build_media_segment, encrypt_cbcs, encrypt_cenc,
    extract_mdat, make_box, make_fullbox, validate_box_tree,
};
use sc_cenc::{CencError, CencSession, Scheme, Subsample, decrypt_cenc_segment};

const KEY: [u8; 16] = [
    0x2b, 0x7e, 0x15, 0x16, 0x28, 0xae, 0xd2, 0xa6, 0xab, 0xf7, 0x15, 0x88, 0x09, 0xcf, 0x4f, 0x3c,
];

fn spec(
    scheme: &'static [u8; 4],
    iv: u8,
    crypt: u8,
    skip: u8,
    civ: Option<&'static [u8]>,
) -> InitSpec<'static> {
    InitSpec {
        scheme,
        original_format: b"mp4a",
        per_sample_iv_size: iv,
        crypt_blocks: crypt,
        skip_blocks: skip,
        constant_iv: civ,
    }
}

#[test]
fn cenc_8byte_iv_roundtrip_and_init_rewrite() {
    let init = build_init_segment(&spec(b"cenc", 8, 0, 0, None));
    let session = CencSession::from_init(&init, KEY).unwrap();
    let enc = session.encryption().unwrap();
    assert_eq!(enc.scheme, Scheme::Cenc);
    assert_eq!(enc.per_sample_iv_size, 8);

    let clear_init = session.clear_init();
    assert!(!clear_init.windows(4).any(|w| w == b"enca" || w == b"sinf"));
    let kinds = validate_box_tree(clear_init);
    assert!(kinds.contains(b"mp4a") && kinds.contains(b"esds"));
    assert!(!kinds.contains(b"enca") && !kinds.contains(b"sinf"));

    let plain1: Vec<u8> = (0..73u8).collect();
    let plain2: Vec<u8> = (100..211u8).collect();
    let (iv1, iv2) = (
        [1u8, 2, 3, 4, 5, 6, 7, 8],
        [9u8, 10, 11, 12, 13, 14, 15, 16],
    );
    let (mut enc1, mut enc2) = (plain1.clone(), plain2.clone());
    encrypt_cenc(&KEY, &iv1, &mut enc1, None);
    encrypt_cenc(&KEY, &iv2, &mut enc2, None);
    assert_ne!(enc1, plain1);

    let seg = build_media_segment(
        &[
            SampleInput {
                data: enc1,
                iv: &iv1,
                subsamples: None,
            },
            SampleInput {
                data: enc2,
                iv: &iv2,
                subsamples: None,
            },
        ],
        true,
    );
    let expected = [plain1, plain2].concat();
    assert_eq!(
        extract_mdat(&session.decrypt_segment(&seg).unwrap()),
        expected
    );
    assert_eq!(
        extract_mdat(&decrypt_cenc_segment(&seg, &KEY).unwrap()),
        expected
    );
}

#[test]
fn cenc_16byte_iv_with_subsamples_roundtrip() {
    let session =
        CencSession::from_init(&build_init_segment(&spec(b"cenc", 16, 0, 0, None)), KEY).unwrap();
    let plain: Vec<u8> = (0..120u8).map(|i| i.wrapping_mul(7)).collect();
    let subs = vec![
        Subsample {
            clear_bytes: 10,
            encrypted_bytes: 35,
        },
        Subsample {
            clear_bytes: 12,
            encrypted_bytes: 48,
        },
        Subsample {
            clear_bytes: 5,
            encrypted_bytes: 10,
        },
    ];
    let iv = [0xa1u8; 16];
    let mut cipher = plain.clone();
    encrypt_cenc(&KEY, &iv, &mut cipher, Some(&subs));
    assert_eq!(&cipher[..10], &plain[..10]);
    assert_ne!(&cipher[10..45], &plain[10..45]);
    assert_eq!(&cipher[45..57], &plain[45..57]);

    let seg = build_media_segment(
        &[SampleInput {
            data: cipher,
            iv: &iv,
            subsamples: Some(subs),
        }],
        true,
    );
    assert_eq!(extract_mdat(&session.decrypt_segment(&seg).unwrap()), plain);
    assert_eq!(
        extract_mdat(&decrypt_cenc_segment(&seg, &KEY).unwrap()),
        plain
    );
}

#[test]
fn cbcs_pattern_with_constant_iv_and_subsamples() {
    const CONST_IV: [u8; 16] = [0x42u8; 16];
    let session = CencSession::from_init(
        &build_init_segment(&spec(b"cbcs", 0, 1, 9, Some(&CONST_IV))),
        KEY,
    )
    .unwrap();
    let enc = session.encryption().unwrap();
    assert_eq!(
        (enc.scheme, enc.crypt_byte_block, enc.skip_byte_block),
        (Scheme::Cbcs, 1, 9)
    );

    let plain: Vec<u8> = (0..400u16)
        .map(|i| (i as u8).wrapping_mul(13).wrapping_add(5))
        .collect();
    let subs = vec![
        Subsample {
            clear_bytes: 8,
            encrypted_bytes: 200,
        },
        Subsample {
            clear_bytes: 12,
            encrypted_bytes: 180,
        },
    ];
    let mut cipher = plain.clone();
    encrypt_cbcs(&KEY, &CONST_IV, &mut cipher, 1, 9, Some(&subs));
    assert_eq!(&cipher[..8], &plain[..8]);
    assert_ne!(&cipher[8..24], &plain[8..24]);
    assert_eq!(&cipher[24..40], &plain[24..40]);

    let seg = build_media_segment(
        &[SampleInput {
            data: cipher,
            iv: &[],
            subsamples: Some(subs),
        }],
        true,
    );
    assert_eq!(extract_mdat(&session.decrypt_segment(&seg).unwrap()), plain);
}

#[test]
fn cbcs_full_encryption_when_crypt_and_skip_are_zero() {
    const CONST_IV: [u8; 16] = [0x33u8; 16];
    let session = CencSession::from_init(
        &build_init_segment(&spec(b"cbcs", 0, 0, 0, Some(&CONST_IV))),
        KEY,
    )
    .unwrap();
    let plain: Vec<u8> = (0..75u8)
        .map(|i| i.wrapping_mul(11).wrapping_add(3))
        .collect();
    let mut cipher = plain.clone();
    encrypt_cbcs(&KEY, &CONST_IV, &mut cipher, 0, 0, None);
    assert_ne!(&cipher[0..16], &plain[0..16]);
    assert_ne!(&cipher[48..64], &plain[48..64]);
    assert_eq!(&cipher[64..75], &plain[64..75]);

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
fn adversarial_trun_huge_sample_count_fails_immediately() {
    let mfhd = make_fullbox(b"mfhd", 0, 0, &1u32.to_be_bytes());
    let tfhd = make_fullbox(b"tfhd", 0, 0x000010, &[0, 0, 0, 1, 0, 0, 0, 16]);
    let trun = make_fullbox(b"trun", 0, 0x000100, &u32::MAX.to_be_bytes());
    let traf = make_box(b"traf", &[tfhd, trun].concat());
    let moof = make_box(b"moof", &[mfhd, traf].concat());
    let mdat = make_box(b"mdat", &[0u8; 32]);
    assert!(matches!(
        decrypt_cenc_segment(&[moof, mdat].concat(), &KEY),
        Err(CencError::InvalidBox(_))
    ));
}

#[test]
fn adversarial_senc_huge_sample_count_fails_immediately() {
    let mfhd = make_fullbox(b"mfhd", 0, 0, &1u32.to_be_bytes());
    let tfhd = make_fullbox(b"tfhd", 0, 0x020000, &1u32.to_be_bytes());
    let senc = make_fullbox(b"senc", 0, 0, &u32::MAX.to_be_bytes());
    let trun = make_fullbox(b"trun", 0, 0x000200, &[0, 0, 0, 1, 0, 0, 0, 16]);
    let traf = make_box(b"traf", &[tfhd, trun, senc].concat());
    let moof = make_box(b"moof", &[mfhd, traf].concat());
    let mdat = make_box(b"mdat", &[0u8; 16]);
    assert!(matches!(
        decrypt_cenc_segment(&[moof, mdat].concat(), &KEY),
        Err(CencError::InvalidBox(_))
    ));
}

#[test]
fn adversarial_trun_data_offset_into_moof_is_rejected() {
    let mfhd = make_fullbox(b"mfhd", 0, 0, &1u32.to_be_bytes());
    let tfhd = make_fullbox(b"tfhd", 0, 0x020000, &1u32.to_be_bytes());
    let trun_body = [1u32.to_be_bytes(), 4i32.to_be_bytes(), 16u32.to_be_bytes()].concat();
    let trun = make_fullbox(b"trun", 0, 0x000201, &trun_body);
    let senc = make_fullbox(
        b"senc",
        0,
        0,
        &[&1u32.to_be_bytes()[..], &[1u8; 8]].concat(),
    );
    let traf = make_box(b"traf", &[tfhd, trun, senc].concat());
    let moof = make_box(b"moof", &[mfhd, traf].concat());
    let mdat = make_box(b"mdat", &[0u8; 16]);
    assert_eq!(
        decrypt_cenc_segment(&[moof, mdat].concat(), &KEY).unwrap_err(),
        CencError::InvalidBox("sample range outside mdat")
    );
}
