use std::collections::BTreeSet;

use sc_chat::UserRef;

use super::ChatUser;

fn user_ref(id: &str) -> UserRef {
    UserRef {
        id: id.to_owned(),
        name: "tester".to_owned(),
        avatar_url: None,
        permalink: None,
    }
}

#[test]
fn chat_user_sets_sc_urn_for_soundcloud_and_native_ids() {
    let blocked = BTreeSet::new();

    let sc = ChatUser::of(&user_ref("1053353218"), &blocked, false);
    assert_eq!(sc.sc_urn.as_deref(), Some("soundcloud:users:1053353218"));

    let native = ChatUser::of(&user_ref("scd_797234056932213"), &blocked, true);
    assert_eq!(
        native.sc_urn.as_deref(),
        Some("scd:users:scd_797234056932213")
    );
    assert!(native.mutual);

    for non_user in ["", "wh:bot", "scd_", "scd_abc", "alice"] {
        let view = ChatUser::of(&user_ref(non_user), &blocked, false);
        assert_eq!(view.sc_urn, None, "{non_user:?}");
    }
}
