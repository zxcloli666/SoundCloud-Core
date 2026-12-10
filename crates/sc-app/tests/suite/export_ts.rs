use crate::common;

use std::sync::Arc;

#[tokio::test]
async fn export_typescript() {
    let app = common::builder(&Arc::default()).build();
    let ts = app.typescript();
    assert!(
        ts.contains("\"app.info\": { args: null, out: AppInfo };"),
        "{ts}"
    );
    assert!(
        ts.contains("\"window.set_fullscreen\": { args: SetFullscreen, out: null };"),
        "{ts}"
    );
    assert!(
        ts.contains("\"opener.open_url\": { args: OpenUrl, out: null };"),
        "{ts}"
    );
    if let Ok(dir) = std::env::var("SC_TS_OUT") {
        let path = app.write_typescript(dir.as_ref()).unwrap();
        println!("wrote {}", path.display());
    }
}
