use super::*;

async fn rendered_level(normalize: bool, moment: bool) -> f32 {
    let engine = Engine::start_stepping(EngineConfig::default(), STEP, None);
    let mut reference = engine.master().attach_reference().unwrap();
    engine.set_normalization(normalize);
    engine.set_volume(0.8);
    let input = Input::Bytes(wav(4.0, 440.0, 0.8).into());
    if moment {
        let request = PreviewRequest {
            volume: 0.8,
            generation: 1,
            start_ms: 500,
            fade_in_ms: 0,
            crossfade_ms: 0,
            end_ms: None,
            report: true,
        };
        engine
            .preview()
            .play_track(input, request, Some("track"))
            .await
            .unwrap();
    } else {
        engine.load(input, LoadOptions::default()).await.unwrap();
    }
    drain(&mut reference);
    let _ = collect_samples(&mut reference, 8_000).await;
    rms(&collect_samples(&mut reference, 16_000).await)
}

#[tokio::test]
async fn moment_follows_main_normalization_setting() {
    for normalize in [true, false] {
        let track = rendered_level(normalize, false).await;
        let moment = rendered_level(normalize, true).await;
        assert!(
            track > 0.05 && (moment / track - 1.0).abs() < 0.03,
            "{normalize}: {track} vs {moment}"
        );
    }
}
