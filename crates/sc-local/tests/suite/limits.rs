use crate::common;

use std::fs;
use std::time::Duration;

use sc_local::{Deps, LocalSkipReason, ScanLimits};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn scan_caps_visited_entries_failed_details_and_avoids_overlapping_double_walk() {
    let dir = tempfile::tempdir().unwrap();
    let limited_dir = dir.path().join("many");
    fs::create_dir_all(&limited_dir).unwrap();
    for i in 0..20 {
        fs::write(limited_dir.join(format!("note_{i:02}.txt")), b"x").unwrap();
    }

    let rig_limited = common::build_rig_with_deps(
        dir,
        Deps {
            check_on_start: false,
            limits: ScanLimits {
                max_depth: 16,
                max_files: 20_000,
                max_visited: 5,
                max_duration: Duration::from_secs(60),
            },
            ..Deps::default()
        },
        false,
    );
    let capped = rig_limited
        .local
        .import_paths(vec![limited_dir])
        .await
        .unwrap();
    assert!(
        capped
            .skipped
            .iter()
            .any(|s| s.reason == LocalSkipReason::Limit)
    );
    assert!(capped.skipped_total <= 6);

    let rig = common::build_rig(false);
    let corrupt_dir = rig.dir.path().join("corrupt");
    fs::create_dir_all(&corrupt_dir).unwrap();
    for i in 0..205 {
        fs::write(corrupt_dir.join(format!("bad_{i:03}.mp3")), b"garbage").unwrap();
    }
    let failed_res = rig.local.import_paths(vec![corrupt_dir]).await.unwrap();
    assert_eq!(failed_res.failed_total, 205);
    assert_eq!(failed_res.failed.len(), 200);

    let root = rig.dir.path().join("overlap");
    let sub = root.join("sub");
    fs::create_dir_all(&sub).unwrap();
    fs::write(sub.join("readme.txt"), b"skip me once").unwrap();
    fs::write(sub.join("tone.wav"), common::wav_bytes(1.0)).unwrap();

    let overlap_res = rig.local.import_paths(vec![root, sub]).await.unwrap();
    assert_eq!(overlap_res.added_ids.len(), 1);
    let readme_skips = overlap_res
        .skipped
        .iter()
        .filter(|s| s.name == "readme.txt")
        .count();
    assert_eq!(readme_skips, 1, "overlapping root must be walked once");
}
