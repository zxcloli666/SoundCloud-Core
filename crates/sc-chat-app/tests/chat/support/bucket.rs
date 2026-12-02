use std::collections::HashMap;
use std::io::Cursor;
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use tokio::sync::watch;
use uuid::Uuid;

use super::{Answer, serve};

pub const QUOTA: u64 = 1_073_741_824;

type Objects = Arc<Mutex<HashMap<String, Vec<u8>>>>;

pub struct Bucket {
    pub base: String,
    objects: Objects,
    open: watch::Sender<bool>,
}

impl Bucket {
    pub async fn start() -> Self {
        let objects: Objects = Arc::default();
        let open = watch::Sender::new(true);
        let (shelf, gate) = (objects.clone(), open.subscribe());
        let base = serve(move |hit| {
            let (shelf, mut gate) = (shelf.clone(), gate.clone());
            async move {
                if hit.body.is_empty() {
                    let found = shelf.lock().unwrap().get(&hit.path).cloned();
                    return found.map_or_else(|| Answer::status(404), Answer::bytes);
                }
                let _ = gate.wait_for(|open| *open).await;
                shelf.lock().unwrap().insert(hit.path, hit.body);
                Answer::status(200)
            }
        })
        .await;
        Self {
            base,
            objects,
            open,
        }
    }

    pub fn hold(&self) {
        self.open.send_replace(false);
    }

    pub fn release(&self) {
        self.open.send_replace(true);
    }

    pub fn put(&self, id: Uuid, bytes: Vec<u8>) {
        self.objects
            .lock()
            .unwrap()
            .insert(format!("/obj/{id}"), bytes);
    }

    pub fn object(&self, id: Uuid) -> Option<Vec<u8>> {
        self.objects
            .lock()
            .unwrap()
            .get(&format!("/obj/{id}"))
            .cloned()
    }

    pub fn url(&self, id: Uuid) -> String {
        format!("{}/obj/{id}?X-Amz-Signature=t", self.base)
    }

    pub fn reserved(&self, image: Uuid, thumb: Option<Uuid>) -> Value {
        let put = |id: Uuid| json!({"url": self.url(id), "headers": {}});
        let mut answer = json!({
            "id": image,
            "put": put(image),
            "expires_in_s": 600,
            "used": 0,
            "quota": QUOTA,
        });
        if let Some(thumb) = thumb {
            answer["thumb"] = json!({"id": thumb, "put": put(thumb)});
        }
        answer
    }
}

pub fn committed(image: Uuid) -> Value {
    json!({"id": image, "bytes": 2_048, "used": 2_048, "quota": QUOTA})
}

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

pub fn noisy() -> Vec<u8> {
    let mut seed: u32 = 7;
    let picture = image::RgbImage::from_fn(640, 480, |_, _| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let [r, g, b, _] = seed.to_le_bytes();
        image::Rgb([r, g, b])
    });
    let mut out = Vec::new();
    picture
        .write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png)
        .unwrap();
    out
}
