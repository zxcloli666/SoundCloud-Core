use crate::support;

use image::codecs::jpeg::JpegEncoder;
use image::{ExtendedColorType, ImageEncoder, Rgb, RgbImage};
use sc_chat::media::prepare_backdrop;
use sc_chat::store::{NewUpload, Reserved, Store};
use sc_chat::testkit::fixtures::{summary, view};
use sc_chat::{
    AvatarChange, BackdropChange, BackdropReport, ChatError, ConversationKind, ConversationMeta,
    MediaKind, ReportReason, UploadObject,
};
use serde_json::json;
use support::Kit;
use uuid::Uuid;

const ROOM: Uuid = Uuid::from_u128(0x7e);
const GROUP: Uuid = Uuid::from_u128(0x6a);
const DIRECT: Uuid = Uuid::from_u128(0x6d);
const MEDIA: Uuid = Uuid::from_u128(0x61);

fn jpeg(w: u32, h: u32) -> Vec<u8> {
    let photo = RgbImage::from_fn(w, h, |x, y| {
        Rgb([(x % 251) as u8, (y % 241) as u8, ((x + y) % 239) as u8])
    });
    let mut out = Vec::new();
    JpegEncoder::new_with_quality(&mut out, 90)
        .write_image(&photo, w, h, ExtendedColorType::Rgb8)
        .unwrap();
    out
}

fn seat(id: Uuid, kind: ConversationKind, code: Option<&str>) -> sc_chat::ConversationSummary {
    let mut seat = summary(id, 1);
    seat.kind = kind;
    seat.room_code = code.map(str::to_string);
    seat
}

fn committed_upload(store: &Store, conversation_id: Uuid, kind: MediaKind, media: u128) -> Uuid {
    let prepared = prepare_backdrop(&jpeg(800, 450)).unwrap();
    let id = store
        .enqueue_upload(
            &NewUpload {
                album: Uuid::new_v4(),
                position: 0,
                conversation_id,
                kind,
                image_ref: "media/b.img".into(),
                thumb_ref: None,
                motion_ref: None,
                attachment: prepared.attachment,
            },
            1,
        )
        .unwrap();
    let reserved = Reserved {
        media_id: Uuid::from_u128(media),
        thumb_media_id: None,
        motion_media_id: None,
        presign_expires_at: i64::MAX,
    };
    store.upload_reserved(id, &reserved, 1).unwrap();
    store
        .upload_object_done(id, UploadObject::Image, 2)
        .unwrap();
    store
        .upload_object_done(id, UploadObject::Thumb, 3)
        .unwrap();
    store.upload_committed(id, 4).unwrap();
    id
}

async fn ready_with(seats: &[sc_chat::ConversationSummary]) -> (Kit, sc_chat_runtime::Runtime) {
    let kit = Kit::signed_in();
    let runtime = kit.ready().await;
    runtime
        .core()
        .unwrap()
        .store
        .put_conversations(seats)
        .unwrap();
    (kit, runtime)
}

#[tokio::test]
async fn a_backdrop_or_preset_aimed_at_a_group_is_refused_before_the_network() {
    let (kit, runtime) = ready_with(&[seat(GROUP, ConversationKind::Group, None)]).await;

    let preset = runtime.set_room_preset(GROUP, "aurora".into()).await;
    let clear = runtime
        .set_room_backdrop(GROUP, BackdropChange::Clear)
        .await;

    assert_eq!(preset.err(), Some(ChatError::Invalid));
    assert_eq!(clear.err(), Some(ChatError::Invalid));
    assert!(
        kit.server
            .calls()
            .iter()
            .all(|call| !call.path.contains("backdrop"))
    );
}

#[tokio::test]
async fn an_unknown_conversation_is_refused_as_a_room() {
    let (_kit, runtime) = ready_with(&[]).await;

    let preset = runtime.set_room_preset(ROOM, "aurora".into()).await;

    assert_eq!(preset.err(), Some(ChatError::Invalid));
}

#[tokio::test]
async fn a_room_without_a_known_code_is_not_found_before_the_network() {
    let (kit, runtime) = ready_with(&[seat(ROOM, ConversationKind::Room, None)]).await;
    let before = kit.server.calls().len();

    let preset = runtime.set_room_preset(ROOM, "aurora".into()).await;
    let clear = runtime.set_room_backdrop(ROOM, BackdropChange::Clear).await;

    assert_eq!(preset.err(), Some(ChatError::NotFound));
    assert_eq!(clear.err(), Some(ChatError::NotFound));
    assert_eq!(kit.server.calls().len(), before);
}

#[tokio::test]
async fn a_room_backdrop_goes_to_the_room_settings_before_any_meta_is_queued() {
    let (kit, runtime) = ready_with(&[seat(ROOM, ConversationKind::Room, Some("ROOM42"))]).await;
    let store = runtime.core().unwrap().store.clone();
    let prepared = prepare_backdrop(&jpeg(2400, 1350)).unwrap();
    let mut attachment = prepared.attachment;
    attachment.media_id = MEDIA.to_string();
    let meta = ConversationMeta {
        avatar: Some(attachment),
        ..ConversationMeta::default()
    };
    store.put_room_meta(ROOM, Some(&meta)).unwrap();
    let upload = committed_upload(&store, ROOM, MediaKind::Backdrop, 0x62);

    let refused = runtime
        .set_room_backdrop(ROOM, BackdropChange::Set { upload_id: upload })
        .await;
    let preset = runtime.set_room_preset(ROOM, "aurora".into()).await;

    assert_eq!(refused.err(), Some(ChatError::Offline));
    assert_eq!(preset.err(), Some(ChatError::Offline));
    assert_eq!(kit.calls("PUT", "/chat/rooms/ROOM42/settings"), 2);
    assert!(
        runtime
            .core()
            .unwrap()
            .outbox
            .pending(ROOM)
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        store
            .room_backdrop(ROOM)
            .unwrap()
            .map(|image| image.media_id),
        Some(MEDIA.to_string())
    );
}

#[tokio::test]
async fn an_accepted_room_preset_sends_the_settings_once() {
    let (kit, runtime) = ready_with(&[seat(ROOM, ConversationKind::Room, Some("ROOM42"))]).await;
    kit.server
        .json("PUT", "/chat/rooms/ROOM42/settings", json!({}));

    runtime
        .set_room_preset(ROOM, "aurora".into())
        .await
        .unwrap();

    let calls = kit.server.calls_to("PUT", "/chat/rooms/ROOM42/settings");
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].body["backdrop"]["id"], "aurora");
}

#[tokio::test]
async fn a_group_backdrop_goes_to_the_backdrop_route_before_any_meta_is_queued() {
    let (kit, runtime) = ready_with(&[seat(GROUP, ConversationKind::Group, None)]).await;
    let store = runtime.core().unwrap().store.clone();
    let upload = committed_upload(&store, GROUP, MediaKind::Backdrop, 0x63);

    let refused = runtime
        .set_backdrop(GROUP, BackdropChange::Set { upload_id: upload })
        .await;
    let preset = runtime.set_backdrop_preset(GROUP, "aurora".into()).await;

    assert_eq!(refused.err(), Some(ChatError::Offline));
    assert_eq!(preset.err(), Some(ChatError::Offline));
    assert_eq!(
        kit.calls("PUT", &format!("/chat/conversations/{GROUP}/backdrop")),
        2
    );
    assert!(
        runtime
            .core()
            .unwrap()
            .outbox
            .pending(GROUP)
            .unwrap()
            .is_empty()
    );
    assert_eq!(store.backdrop_image(GROUP).unwrap(), None);
}

#[tokio::test]
async fn a_direct_chat_backdrop_and_its_report_reach_the_network() {
    let (kit, runtime) = ready_with(&[seat(DIRECT, ConversationKind::Direct, None)]).await;

    let cleared = runtime.set_backdrop(DIRECT, BackdropChange::Clear).await;
    let report = runtime
        .report_backdrop(BackdropReport {
            conversation_id: DIRECT,
            media_id: MEDIA,
            reason: ReportReason::Harassment,
            comment: None,
        })
        .await;

    assert_eq!(cleared.err(), Some(ChatError::Offline));
    assert_eq!(report.err(), Some(ChatError::Offline));
    assert_eq!(
        kit.calls("PUT", &format!("/chat/conversations/{DIRECT}/backdrop")),
        1
    );
    assert_eq!(kit.calls("POST", "/chat/reports"), 1);
}

#[tokio::test]
async fn a_backdrop_report_comment_is_capped_before_the_network() {
    let (kit, runtime) = ready_with(&[seat(DIRECT, ConversationKind::Direct, None)]).await;

    let report = runtime
        .report_backdrop(BackdropReport {
            conversation_id: DIRECT,
            media_id: MEDIA,
            reason: ReportReason::Spam,
            comment: Some("x".repeat(sc_chat_runtime::COMMENT_MAX + 1)),
        })
        .await;

    assert_eq!(report.err(), Some(ChatError::Invalid));
    assert_eq!(kit.calls("POST", "/chat/reports"), 0);
}

#[tokio::test]
async fn clearing_a_group_avatar_queues_a_meta_message() {
    let mut group = seat(GROUP, ConversationKind::Group, None);
    group.title = Some("Crew".into());
    let (_kit, runtime) = ready_with(&[group]).await;

    let queued = runtime
        .set_group_avatar(GROUP, AvatarChange::Clear)
        .await
        .unwrap();

    assert!(queued.mine);
    assert_eq!(queued.seq, None);
}

#[tokio::test]
async fn an_avatar_for_a_chat_that_is_not_a_group_is_refused() {
    let (_kit, runtime) = ready_with(&[seat(DIRECT, ConversationKind::Direct, None)]).await;

    let refused = runtime.set_group_avatar(DIRECT, AvatarChange::Clear).await;

    assert_eq!(refused.err(), Some(ChatError::Invalid));
}

#[tokio::test]
async fn an_avatar_from_an_upload_that_never_committed_is_refused() {
    let (_kit, runtime) = ready_with(&[seat(GROUP, ConversationKind::Group, None)]).await;

    let refused = runtime
        .set_group_avatar(
            GROUP,
            AvatarChange::Set {
                upload_id: Uuid::new_v4(),
            },
        )
        .await;

    assert!(refused.is_err());
}

#[tokio::test]
async fn a_group_avatar_from_a_committed_upload_is_queued() {
    let mut group = seat(GROUP, ConversationKind::Group, None);
    group.title = Some("Crew".into());
    let (_kit, runtime) = ready_with(&[group]).await;
    let store = runtime.core().unwrap().store.clone();
    let upload = committed_upload(&store, GROUP, MediaKind::Avatar, 0x64);

    let queued = runtime
        .set_group_avatar(GROUP, AvatarChange::Set { upload_id: upload })
        .await;

    assert!(queued.is_ok());
}

#[tokio::test]
async fn an_own_backdrop_photo_resolves_at_once_without_a_sync() {
    let (kit, runtime) = ready_with(&[
        seat(DIRECT, ConversationKind::Direct, None),
        seat(ROOM, ConversationKind::Room, Some("ROOM42")),
    ])
    .await;
    let store = runtime.core().unwrap().store.clone();
    kit.server.json(
        "PUT",
        &format!("/chat/conversations/{DIRECT}/backdrop"),
        view(DIRECT, 1),
    );
    kit.server
        .json("PUT", "/chat/rooms/ROOM42/settings", json!({}));
    let (direct, room) = (Uuid::from_u128(0x65), Uuid::from_u128(0x66));
    let direct_upload = committed_upload(&store, DIRECT, MediaKind::Backdrop, 0x65);
    let room_upload = committed_upload(&store, ROOM, MediaKind::Backdrop, 0x66);
    assert_eq!(store.attachment(DIRECT, direct).unwrap(), None);

    runtime
        .set_backdrop(
            DIRECT,
            BackdropChange::Set {
                upload_id: direct_upload,
            },
        )
        .await
        .unwrap();
    runtime
        .set_room_backdrop(
            ROOM,
            BackdropChange::Set {
                upload_id: room_upload,
            },
        )
        .await
        .unwrap();

    let found = |conv: Uuid, media: Uuid| {
        store
            .attachment(conv, media)
            .unwrap()
            .map(|image| image.media_id)
    };
    assert_eq!(found(DIRECT, direct), Some(direct.to_string()));
    assert_eq!(found(ROOM, room), Some(room.to_string()));
    assert_eq!(
        kit.calls("GET", &format!("/chat/conversations/{DIRECT}")),
        0
    );
    assert_eq!(kit.calls("GET", &format!("/chat/conversations/{ROOM}")), 0);
}
