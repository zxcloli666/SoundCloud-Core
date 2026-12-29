#![allow(dead_code)]

pub mod crypto;

#[allow(unused_imports)]
pub use crypto::{encrypt_cbcs, encrypt_cenc, encrypt_hls_aes128};
use sc_cenc::Subsample;

pub fn make_box(kind: &[u8; 4], payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(payload.len() + 8);
    out.extend_from_slice(&((payload.len() + 8) as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(payload);
    out
}

pub fn make_fullbox(kind: &[u8; 4], version: u8, flags: u32, body: &[u8]) -> Vec<u8> {
    let mut payload = Vec::with_capacity(body.len() + 4);
    let f = flags.to_be_bytes();
    payload.push(version);
    payload.extend_from_slice(&f[1..4]);
    payload.extend_from_slice(body);
    make_box(kind, &payload)
}

pub struct InitSpec<'a> {
    pub scheme: &'a [u8; 4],
    pub original_format: &'a [u8; 4],
    pub per_sample_iv_size: u8,
    pub crypt_blocks: u8,
    pub skip_blocks: u8,
    pub constant_iv: Option<&'a [u8]>,
}

pub fn build_init_segment(spec: &InitSpec<'_>) -> Vec<u8> {
    let ftyp = make_box(b"ftyp", b"isom\0\0\x02\0isommp41");

    let frma = make_box(b"frma", spec.original_format);
    let mut schm_body = Vec::new();
    schm_body.extend_from_slice(spec.scheme);
    schm_body.extend_from_slice(&0x0001_0000u32.to_be_bytes());
    let schm = make_fullbox(b"schm", 0, 0, &schm_body);

    let tenc_ver =
        u8::from(spec.crypt_blocks > 0 || spec.skip_blocks > 0 || spec.constant_iv.is_some());
    let mut tenc_body = vec![
        0,
        (spec.crypt_blocks << 4) | (spec.skip_blocks & 0x0f),
        1,
        spec.per_sample_iv_size,
    ];
    tenc_body.extend_from_slice(&[0x11u8; 16]);
    if let Some(civ) = spec.constant_iv {
        tenc_body.push(civ.len() as u8);
        tenc_body.extend_from_slice(civ);
    }
    let tenc = make_fullbox(b"tenc", tenc_ver, 0, &tenc_body);
    let schi = make_box(b"schi", &tenc);

    let sinf = make_box(b"sinf", &[frma, schm, schi].concat());
    let esds = make_fullbox(b"esds", 0, 0, &[0x03, 0x19, 0x00, 0x01, 0x00]);
    let mut enca_payload = vec![0u8; 28];
    enca_payload[7] = 1;
    enca_payload[16..18].copy_from_slice(&2u16.to_be_bytes());
    enca_payload[18..20].copy_from_slice(&16u16.to_be_bytes());
    enca_payload[24..28].copy_from_slice(&(44_100u32 << 16).to_be_bytes());
    enca_payload.extend_from_slice(&esds);
    enca_payload.extend_from_slice(&sinf);
    let stsd = make_fullbox(
        b"stsd",
        0,
        0,
        &[&1u32.to_be_bytes()[..], &make_box(b"enca", &enca_payload)].concat(),
    );
    let trak = make_box(
        b"trak",
        &make_box(b"mdia", &make_box(b"minf", &make_box(b"stbl", &stsd))),
    );
    let mvhd = make_fullbox(b"mvhd", 0, 0, &[0u8; 96]);
    let moov = make_box(b"moov", &[mvhd, trak].concat());
    [ftyp, moov].concat()
}

pub struct SampleInput<'a> {
    pub data: Vec<u8>,
    pub iv: &'a [u8],
    pub subsamples: Option<Vec<Subsample>>,
}

pub fn build_media_segment(samples: &[SampleInput<'_>], include_senc: bool) -> Vec<u8> {
    let mfhd = make_fullbox(b"mfhd", 0, 0, &1u32.to_be_bytes());
    let tfhd = make_fullbox(b"tfhd", 0, 0x020000, &1u32.to_be_bytes());

    let senc = if include_senc {
        let has_subs = samples.iter().any(|s| s.subsamples.is_some());
        let flags = if has_subs { 0x000002 } else { 0 };
        let mut body = Vec::new();
        body.extend_from_slice(&(samples.len() as u32).to_be_bytes());
        for s in samples {
            body.extend_from_slice(s.iv);
            if has_subs {
                let subs = s.subsamples.as_deref().unwrap_or(&[]);
                body.extend_from_slice(&(subs.len() as u16).to_be_bytes());
                for sub in subs {
                    body.extend_from_slice(&sub.clear_bytes.to_be_bytes());
                    body.extend_from_slice(&sub.encrypted_bytes.to_be_bytes());
                }
            }
        }
        Some(make_fullbox(b"senc", 0, flags, &body))
    } else {
        None
    };

    let trun_len = 12 + 4 + 4 + samples.len() * 4;
    let senc_len = senc.as_ref().map_or(0, Vec::len);
    let traf_len = 8 + tfhd.len() + trun_len + senc_len;
    let moof_len = 8 + mfhd.len() + traf_len;
    let data_offset = (moof_len + 8) as i32;

    let mut trun_body = Vec::new();
    trun_body.extend_from_slice(&(samples.len() as u32).to_be_bytes());
    trun_body.extend_from_slice(&data_offset.to_be_bytes());
    for s in samples {
        trun_body.extend_from_slice(&(s.data.len() as u32).to_be_bytes());
    }
    let trun = make_fullbox(b"trun", 0, 0x000201, &trun_body);
    assert_eq!(trun.len(), trun_len);

    let mut traf_payload = Vec::new();
    traf_payload.extend_from_slice(&tfhd);
    traf_payload.extend_from_slice(&trun);
    if let Some(s) = &senc {
        traf_payload.extend_from_slice(s);
    }
    let traf = make_box(b"traf", &traf_payload);

    let mut moof_payload = Vec::new();
    moof_payload.extend_from_slice(&mfhd);
    moof_payload.extend_from_slice(&traf);
    let moof = make_box(b"moof", &moof_payload);
    assert_eq!(moof.len(), moof_len);

    let mut mdat_payload = Vec::new();
    for s in samples {
        mdat_payload.extend_from_slice(&s.data);
    }
    let mdat = make_box(b"mdat", &mdat_payload);

    [moof, mdat].concat()
}

pub fn extract_mdat(segment: &[u8]) -> Vec<u8> {
    let mut pos = 0usize;
    while pos + 8 <= segment.len() {
        let size = u32::from_be_bytes(segment[pos..pos + 4].try_into().unwrap()) as usize;
        if &segment[pos + 4..pos + 8] == b"mdat" {
            return segment[pos + 8..pos + size].to_vec();
        }
        pos += size;
    }
    panic!("mdat not found");
}

pub fn validate_box_tree(data: &[u8]) -> Vec<[u8; 4]> {
    let mut kinds = Vec::new();
    walk_boxes(data, &mut kinds);
    kinds
}

fn walk_boxes(slice: &[u8], kinds: &mut Vec<[u8; 4]>) {
    let mut pos = 0usize;
    while pos < slice.len() {
        assert!(pos + 8 <= slice.len(), "truncated box at {pos}");
        let size = u32::from_be_bytes(slice[pos..pos + 4].try_into().unwrap()) as usize;
        assert!(
            size >= 8 && pos + size <= slice.len(),
            "bad box size {size}"
        );
        let kind: [u8; 4] = slice[pos + 4..pos + 8].try_into().unwrap();
        kinds.push(kind);
        let payload = &slice[pos + 8..pos + size];
        match &kind {
            b"moov" | b"trak" | b"mdia" | b"minf" | b"stbl" => walk_boxes(payload, kinds),
            b"stsd" => walk_boxes(&payload[8..], kinds),
            b"mp4a" => walk_boxes(&payload[28..], kinds),
            _ => {}
        }
        pos += size;
    }
    assert_eq!(pos, slice.len());
}
