use std::path::PathBuf;

use sc_app::testing::{Asked, ScriptedPicker};
use sc_app::{FileFilter, FilePicker, NoPicker, OpenSpec, PickError, PickKind, SaveSpec};
use sc_rpc::RpcError;

fn open_spec() -> OpenSpec {
    OpenSpec {
        kind: PickKind::Files,
        title: Some("Pick".into()),
        filter: Some(FileFilter::new(None, &["png", "jpg"])),
        directory: None,
    }
}

fn save_spec() -> SaveSpec {
    SaveSpec {
        title: None,
        name: "out.txt".into(),
        filter: Some(FileFilter::new(Some("Text".into()), &["txt"])),
        directory: Some(PathBuf::from("/music")),
    }
}

#[tokio::test]
async fn the_no_picker_always_cancels() {
    assert!(NoPicker.open(open_spec()).await.unwrap().is_empty());
    assert_eq!(NoPicker.save(save_spec()).await.unwrap(), None);
}

#[tokio::test]
async fn the_scripted_picker_answers_in_order_and_cancels_when_out_of_answers() {
    let picker = ScriptedPicker::default();
    picker.answer([PathBuf::from("/a.png"), PathBuf::from("/b.jpg")]);
    picker.cancel();
    picker.answer([PathBuf::from("/out.txt")]);
    assert_eq!(
        picker.open(open_spec()).await.unwrap(),
        [PathBuf::from("/a.png"), PathBuf::from("/b.jpg")]
    );
    assert_eq!(picker.save(save_spec()).await.unwrap(), None);
    assert_eq!(
        picker.save(save_spec()).await.unwrap(),
        Some(PathBuf::from("/out.txt"))
    );
    assert!(picker.open(open_spec()).await.unwrap().is_empty());
    assert_eq!(
        picker.asked(),
        [
            Asked::Open(open_spec()),
            Asked::Save(save_spec()),
            Asked::Save(save_spec()),
            Asked::Open(open_spec()),
        ]
    );
}

#[test]
fn a_pick_error_keeps_its_rpc_code() {
    let busy = RpcError::from(PickError::Busy);
    assert_eq!(busy.code, PickError::BUSY);
    let gone = RpcError::from(PickError::Unavailable("no window".into()));
    assert_eq!(gone.code, PickError::UNAVAILABLE);
    assert_eq!(gone.message, "no window");
}
