use std::io::Cursor;

use sc_app::App;
use sc_chat::testkit::fixtures::summary;
use sc_chat::{ConvId, ConversationKind, ConversationSummary};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tokio::time::Instant;
use uuid::Uuid;

use super::support::{QUOTA, WAIT};

pub fn png() -> Vec<u8> {
    let picture = image::RgbImage::from_fn(96, 64, |x, y| {
        image::Rgb([(x * 2) as u8, (y * 3) as u8, ((x + y) % 251) as u8])
    });
    let mut out = Vec::new();
    picture
        .write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png)
        .unwrap();
    out
}

pub fn room_summary(conv: ConvId, code: &str) -> ConversationSummary {
    let mut s = summary(conv, 1);
    s.kind = ConversationKind::Room;
    s.room_code = Some(code.to_owned());
    s
}

pub fn committed(image: Uuid) -> Value {
    json!({"id": image, "bytes": 2_048, "used": 2_048, "quota": QUOTA})
}

pub async fn until_slice<T: DeserializeOwned + std::fmt::Debug>(
    app: &App,
    key: &str,
    what: &str,
    done: impl Fn(&T) -> bool,
) -> T {
    let read = || {
        app.store()
            .get(key)
            .map(|found| serde_json::from_value::<T>((*found.value).clone()).unwrap())
    };
    let mut changes = app.store().bus().subscribe();
    let deadline = Instant::now() + WAIT;
    loop {
        let now = read();
        if let Some(value) = now.as_ref()
            && done(value)
        {
            return now.unwrap();
        }
        if tokio::time::timeout_at(deadline, changes.recv())
            .await
            .is_err()
        {
            panic!("{what}: {key} is {now:?}");
        }
    }
}

pub async fn until_absent(app: &App, key: &str, what: &str) {
    let mut changes = app.store().bus().subscribe();
    let deadline = Instant::now() + WAIT;
    while app.store().get(key).is_some() {
        if tokio::time::timeout_at(deadline, changes.recv())
            .await
            .is_err()
        {
            panic!("{what}: {key} is still present");
        }
    }
}
