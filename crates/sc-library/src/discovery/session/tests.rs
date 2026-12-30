use super::*;

#[test]
fn active_station_survives_eviction_but_is_swept_after_departure() {
    let mut waves = Waves::default();
    let live = HashMap::new();
    let key = ListKey::HomeWave;
    let mut session = Session::new();
    session.latched = true;
    waves.sessions.insert(key.clone(), session);
    waves.sweep(&live);
    assert!(waves.sessions.contains_key(&key));
    if let Some(session) = waves.sessions.get_mut(&key) {
        session.latched = false;
    }
    waves.sweep(&live);
    assert!(waves.sessions.is_empty());
}
