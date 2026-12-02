use super::*;
use crate::testing::fixture;

fn labels(tiers: Vec<PlaybackQuality>) -> Vec<&'static str> {
    tiers.into_iter().map(PlaybackQuality::label).collect()
}

fn ladder<'a>(
    dir: &'a Path,
    reporter: &'a Reporter,
    session_id: Option<&'a str>,
    background: Option<&'a Notify>,
) -> Ladder<'a> {
    Ladder {
        target_dir: dir,
        reporter,
        urls: &[],
        download_urls: &[],
        storage_urls: &[],
        session_id,
        wanted: PlaybackQuality::Hq,
        stored: PlaybackQuality::Sq,
        above: None,
        background,
        bulk: false,
    }
}

fn climb<'a>(
    ladder: &'a Ladder<'a>,
    storage: &'a StorageJob<'a>,
    candidates: &'a [OnceCell<Vec<Candidate>>; 3],
    receiving: &'a AtomicBool,
    turn_taken: &'a Notify,
) -> Climb<'a> {
    Climb {
        ladder,
        storage,
        candidates,
        receiving,
        turn_taken,
        start: Instant::now(),
    }
}

fn empty_storage<'a>(dir: &'a Path, reporter: &'a Reporter) -> StorageJob<'a> {
    StorageJob {
        target_dir: dir,
        reporter,
        urls: Vec::new(),
        quality: PlaybackQuality::Sq,
        start: Instant::now(),
    }
}

#[test]
fn the_ladder_starts_at_the_asked_tier_and_stops_above_the_floor() {
    use PlaybackQuality::{Hq, Sq, Uq};
    assert_eq!(labels(upper_tiers(Uq, Sq)), ["uq", "hq"]);
    assert_eq!(labels(upper_tiers(Hq, Sq)), ["hq"]);
    assert!(upper_tiers(Sq, Sq).is_empty());
    assert_eq!(labels(upper_tiers(Uq, Hq)), ["uq"]);
    assert!(upper_tiers(Hq, Hq).is_empty());
}

#[test]
fn a_download_ask_names_its_tier_and_uq_skips_download() {
    use PlaybackQuality::{Hq, Sq, Uq};
    let urls = ["https://api.example/download/soundcloud%3Atracks%3A1".to_string()];
    assert_eq!(
        download_urls_at(&urls, Hq),
        ["https://api.example/download/soundcloud%3Atracks%3A1?hq=true&quality=hq"]
    );
    assert_eq!(
        download_urls_at(&urls, Sq),
        ["https://api.example/download/soundcloud%3Atracks%3A1?quality=sq"]
    );
    assert!(download_urls_at(&urls, Uq).is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_queued_background_climb_counts_silence_only_from_its_turn() {
    let rig = fixture("ladder-silence");
    let reporter = Reporter::new(rig.cache.downloads.clone(), "soundcloud:tracks:1");
    let playback_joined = Notify::new();
    let ladder = ladder(Path::new("."), &reporter, None, Some(&playback_joined));
    let storage = empty_storage(ladder.target_dir, &reporter);
    let turn_taken = Notify::new();
    let candidates = Default::default();
    let receiving = AtomicBool::new(false);
    let climb = climb(&ladder, &storage, &candidates, &receiving, &turn_taken);

    let silence = silent_too_long(&climb);
    tokio::pin!(silence);
    let queued = tokio::time::timeout(HQ_ANON_BACKUP * 4, &mut silence).await;
    assert!(queued.is_err());
    turn_taken.notify_one();
    let early = tokio::time::timeout(HQ_ANON_BACKUP / 2, &mut silence).await;
    assert!(early.is_err());
    let silent = tokio::time::timeout(HQ_ANON_BACKUP, &mut silence).await;
    assert!(silent.is_ok());
}

#[tokio::test(start_paused = true)]
async fn silent_quality_sources_on_pro_send_the_media_hosts_back_to_the_relays() {
    let rig = fixture("ladder-pro-silent");
    let cache = &rig.cache;
    let edge = cache.net.edge();
    edge.escalate_all("test");
    assert!(edge.pro_pins().contains(&"stream".to_string()));
    let reporter = Reporter::new(cache.downloads.clone(), "soundcloud:tracks:1");
    let ladder = ladder(rig.dir.path(), &reporter, None, None);
    let storage = empty_storage(ladder.target_dir, &reporter);
    let candidates = Default::default();
    let receiving = AtomicBool::new(false);
    let turn_taken = Notify::new();
    let climb = climb(&ladder, &storage, &candidates, &receiving, &turn_taken);

    for turn in 0..3 {
        let still_pro = edge.pro_pins().contains(&"stream".to_string());
        assert!(still_pro, "left pro after {turn} silent tracks");
        let quality = std::future::pending::<Result<PathBuf, String>>();
        let sq = async { Ok(PathBuf::from("sq")) };
        let got = cache.with_backup(&climb, quality, sq).await;
        assert_eq!(got.unwrap(), PathBuf::from("sq"));
    }
    assert!(!edge.pro_pins().contains(&"stream".to_string()));
    assert!(!edge.pro_pins().contains(&"s3".to_string()));
    assert!(edge.pro_pins().contains(&"api".to_string()));
}

#[tokio::test(start_paused = true)]
async fn a_quality_source_that_is_receiving_is_not_reported_silent() {
    let rig = fixture("ladder-pro-flowing");
    let cache = &rig.cache;
    let edge = cache.net.edge();
    edge.escalate_all("test");
    let reporter = Reporter::new(cache.downloads.clone(), "soundcloud:tracks:1");
    let ladder = ladder(rig.dir.path(), &reporter, None, None);
    let storage = empty_storage(ladder.target_dir, &reporter);
    let candidates = Default::default();
    let receiving = AtomicBool::new(true);
    let turn_taken = Notify::new();
    let climb = climb(&ladder, &storage, &candidates, &receiving, &turn_taken);

    for _ in 0..5 {
        let slow = async {
            tokio::time::sleep(HQ_ANON_BACKUP * 2).await;
            Ok(PathBuf::from("hq"))
        };
        let sq = std::future::pending::<Result<PathBuf, String>>();
        let got = cache.with_backup(&climb, slow, sq).await;
        assert_eq!(got.unwrap(), PathBuf::from("hq"));
    }
    assert!(edge.pro_pins().contains(&"stream".to_string()));
}

#[tokio::test]
async fn a_refused_tier_does_not_wait_for_the_background_turn() {
    let rig = fixture("ladder-refused");
    let cache = &rig.cache;
    let nobody_joins = Notify::new();
    let held = cache.background_turn(&nobody_joins, false).await;
    assert!(held.is_some());
    cache.note_refused(PlaybackQuality::Hq, Some("s1"), Duration::from_secs(60));

    let reporter = Reporter::new(cache.downloads.clone(), "soundcloud:tracks:1");
    let ladder = ladder(rig.dir.path(), &reporter, Some("s1"), Some(&nobody_joins));
    let storage = empty_storage(ladder.target_dir, &reporter);
    let candidates = Default::default();
    let receiving = AtomicBool::new(false);
    let turn_taken = Notify::new();
    let climb = climb(&ladder, &storage, &candidates, &receiving, &turn_taken);

    let upper = cache.climb_upper(&climb, &[PlaybackQuality::Hq]);
    let climbed = tokio::time::timeout(Duration::from_secs(1), upper).await;
    assert_eq!(climbed.unwrap().unwrap_err(), "hq: refused");
}
