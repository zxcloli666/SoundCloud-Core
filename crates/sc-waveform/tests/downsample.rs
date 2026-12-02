use sc_waveform::{
    BAR_FLOOR, BAR_SCALE, BAR_SPAN, DEFAULT_HEIGHT, EMPTY_LEVEL, downsample, normalize_url,
    window_slice,
};

#[test]
fn empty_samples_produce_flat_default_level() {
    assert_eq!(downsample(&[], 140.0, 52), vec![EMPTY_LEVEL; 52]);
    assert_eq!(downsample(&[], 140.0, 0), Vec::<f64>::new());
    assert_eq!(downsample(&[70.0, 140.0], 140.0, 0), Vec::<f64>::new());
}

#[test]
fn exact_count_matches_the_old_formula() {
    let samples = [0.0, 70.0, 140.0, 280.0];
    let bars = downsample(&samples, 140.0, 4);
    assert_eq!(bars.len(), 4);
    let expected = [
        BAR_FLOOR,
        BAR_FLOOR + (0.5 * BAR_SCALE).min(BAR_SPAN),
        BAR_FLOOR + BAR_SPAN,
        BAR_FLOOR + BAR_SPAN,
    ];
    for (got, want) in bars.iter().zip(expected) {
        assert!((got - want).abs() < 1e-9, "got {got}, want {want}");
    }
}

#[test]
fn fewer_samples_than_bars_expands_into_valid_bars() {
    let samples = [0.0, 70.0, 140.0, 35.0];
    let bars = downsample(&samples, 140.0, 52);
    assert_eq!(bars.len(), 52);
    assert!((bars[0] - BAR_FLOOR).abs() < 1e-9);
    assert!((bars[26] - (BAR_FLOOR + BAR_SPAN)).abs() < 1e-9);
    for bar in bars {
        assert!(bar.is_finite() && (BAR_FLOOR..=1.0).contains(&bar), "{bar}");
    }
}

#[test]
fn many_samples_average_into_requested_bar_counts() {
    let mut samples = Vec::with_capacity(1800);
    for i in 0..1800 {
        samples.push((i % 141) as f32);
    }
    for count in [32, 52, 64, 120, 160] {
        let bars = downsample(&samples, 140.0, count);
        assert_eq!(bars.len(), count);
        for bar in bars {
            assert!(bar.is_finite() && (BAR_FLOOR..=1.0).contains(&bar), "{bar}");
        }
    }
    let halves = downsample(&[0.0, 0.0, 140.0, 140.0, 70.0, 70.0], 140.0, 3);
    assert!((halves[0] - BAR_FLOOR).abs() < 1e-9);
    assert!((halves[1] - (BAR_FLOOR + BAR_SPAN)).abs() < 1e-9);
    assert!((halves[2] - (BAR_FLOOR + 0.5 * BAR_SCALE)).abs() < 1e-9);
}

#[test]
fn bad_heights_and_non_finite_or_negative_samples_stay_within_unit_range() {
    let samples = [-50.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 70.0];
    for height in [0.0, -10.0, f32::NAN, f32::INFINITY] {
        let bars = downsample(&samples, height, 5);
        assert_eq!(bars.len(), 5);
        for bar in &bars {
            assert!(bar.is_finite() && (0.0..=1.0).contains(bar), "{bar}");
        }
        let last_expected =
            BAR_FLOOR + ((70.0 / f64::from(DEFAULT_HEIGHT)) * BAR_SCALE).min(BAR_SPAN);
        assert!((bars[4] - last_expected).abs() < 1e-9);
    }
}

#[test]
fn window_slice_clamps_bounds_and_handles_degenerate_ranges() {
    let samples: Vec<f32> = (0..100).map(|i| i as f32).collect();
    let mid = window_slice(&samples, 25_000, 25_000, 100_000);
    assert_eq!(mid.len(), 25);
    assert_eq!(mid[0], 25.0);
    assert_eq!(mid[24], 49.0);

    let past = window_slice(&samples, 200_000, 10_000, 100_000);
    assert_eq!(past, &[99.0]);

    assert!(window_slice(&[], 0, 1000, 10_000).is_empty());
    assert!(window_slice(&samples, 0, 1000, 0).is_empty());
    assert!(window_slice(&samples, 0, 0, 10_000).is_empty());
}

#[test]
fn normalize_url_swaps_png_and_http_and_rejects_unsafe_urls() {
    assert_eq!(
        normalize_url("https://wave.sndcdn.com/abc_m.png").as_deref(),
        Some("https://wave.sndcdn.com/abc_m.json")
    );
    assert_eq!(
        normalize_url("http://wave.sndcdn.com/abc_m.PNG?v=1#top").as_deref(),
        Some("https://wave.sndcdn.com/abc_m.json?v=1#top")
    );
    assert_eq!(
        normalize_url("  http://wave.sndcdn.com/legacy_m.json  ").as_deref(),
        Some("https://wave.sndcdn.com/legacy_m.json")
    );
    for bad in [
        "",
        "   ",
        "not a url",
        "javascript:alert(1)",
        "file:///etc/passwd",
        "ftp://wave.sndcdn.com/a.png",
        "http://localhost/a.png",
        "http://127.0.0.1:8080/a.png",
        "https://images.scnative.dev/a.png",
    ] {
        assert_eq!(normalize_url(bad), None, "{bad}");
    }
}
