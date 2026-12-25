use std::f32::consts::PI;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;

use super::*;

fn synth_i16(seconds: f32, sample_rate: u32) -> Vec<i16> {
    let total = (seconds * sample_rate as f32) as usize;
    let chords = [
        [320.0_f32, 740.0, 1750.0, 3900.0],
        [440.0, 990.0, 2350.0, 4450.0],
        [370.0, 830.0, 1980.0, 4150.0],
    ];
    let step = (sample_rate / 4) as usize;
    (0..total)
        .map(|i| {
            let chord = chords[(i / step) % chords.len()];
            let env = (PI * ((i % step) as f32 / step as f32)).sin().powf(0.5);
            let t = i as f32 / sample_rate as f32;
            let s: f32 = chord
                .iter()
                .map(|&f| (2.0 * PI * f * t).sin() * 0.22)
                .sum::<f32>()
                * env;
            (s * 28_000.0).clamp(-32_767.0, 32_767.0) as i16
        })
        .collect()
}

#[test]
fn session_accumulates_pcm_and_produces_probes_and_levels() {
    let session = RecognizeSession::new();
    let pcm = synth_i16(4.0, 44_100);
    for chunk in pcm.chunks(4_410) {
        let level = session.push_pcm_i16(chunk.to_vec(), 44_100, 1);
        assert_eq!(level.bands.len(), 32);
        assert!(level.rms.is_finite());
    }
    assert!(session.elapsed_ms() >= 3_800);
    let probe = session.take_probe(1);
    assert_eq!(probe.attempt, 1);
    assert!(probe.shazam_uri.is_some());
    assert!(probe.local_fp.is_some());

    session.reset();
    assert_eq!(session.elapsed_ms(), 0);
}

struct MockTransport {
    calls: AtomicUsize,
}

#[async_trait]
impl RecognizeTransport for MockTransport {
    async fn send_probe(
        &self,
        request: RecognizeProbeRequest,
    ) -> Result<RecognizeTransportResponse, RecognizeNetError> {
        let n = self.calls.fetch_add(1, Ordering::SeqCst);
        assert!(request.local_fp.is_some());
        if n == 0 {
            Ok(RecognizeTransportResponse {
                status: 200,
                body: r#"{"status":"retry","retry_after_ms":300}"#.to_string(),
            })
        } else {
            Ok(RecognizeTransportResponse {
                status: 200,
                body: r#"{"status":"matched","match":{"title":"Neon","artist":"Pulse","source":"shazam","offset_ms":800,"track":{"urn":"soundcloud:tracks:99"}}}"#.to_string(),
            })
        }
    }
}

struct RecordingListener {
    events: Mutex<Vec<RecognizeClientEvent>>,
}

impl RecognizeListener for RecordingListener {
    fn on_event(&self, event: RecognizeClientEvent) {
        self.events.lock().unwrap().push(event);
    }
}

#[test]
fn client_runs_progressive_state_machine_to_match() {
    let transport = Arc::new(MockTransport {
        calls: AtomicUsize::new(0),
    });
    let listener = Arc::new(RecordingListener {
        events: Mutex::new(Vec::new()),
    });
    let client = RecognizeClient::new(
        RecognizeClientConfig {
            locale: "ru".to_string(),
            probe_schedule_ms: vec![1_000, 1_800, 2_600],
            max_duration_ms: 8_000,
        },
        transport.clone(),
        listener.clone(),
    )
    .unwrap();

    client.start();
    let pcm = synth_i16(3.5, 16_000);
    for chunk in pcm.chunks(1_600) {
        client.push_pcm_i16(chunk.to_vec(), 16_000, 1);
        std::thread::sleep(Duration::from_millis(12));
    }

    let deadline = std::time::Instant::now() + Duration::from_secs(4);
    while std::time::Instant::now() < deadline {
        if client.state().phase == RecognizeClientPhase::Matched {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }

    let final_state = client.state();
    assert_eq!(final_state.phase, RecognizeClientPhase::Matched);
    assert_eq!(final_state.attempt, 2);
    let matched = final_state.matched.as_ref().unwrap();
    assert_eq!(matched.title, "Neon");
    assert_eq!(matched.artist, "Pulse");
    assert_eq!(matched.track_urn.as_deref(), Some("soundcloud:tracks:99"));
    assert_eq!(transport.calls.load(Ordering::SeqCst), 2);
    assert!(!listener.events.lock().unwrap().is_empty());

    client.stop();
    assert_eq!(client.state().phase, RecognizeClientPhase::Idle);
}
