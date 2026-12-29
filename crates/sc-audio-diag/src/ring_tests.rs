use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use super::*;

#[test]
fn ring_preserves_order_and_overwrites_oldest() {
    let ring = AudioTraceRing::new(8);
    for i in 0..12u64 {
        ring.push(TraceKind::HlsSegment, i, i * 10);
    }
    let entries = ring.dump();
    assert_eq!(entries.len(), 8);
    assert_eq!(entries.first().unwrap().seq, 5);
    assert_eq!(entries.last().unwrap().seq, 12);
    assert_eq!(entries.last().unwrap().a, 11);
}

#[test]
fn ring_concurrent_writers_and_readers_never_tear() {
    const MASK: u64 = 0xA5A5_5A5A_1234_5678;
    const WRITES_PER_THREAD: u64 = 20_000;

    let ring = Arc::new(AudioTraceRing::new(16));
    let done = Arc::new(AtomicBool::new(false));
    let observed = Arc::new(AtomicUsize::new(0));

    let readers: Vec<_> = (0..2)
        .map(|_| {
            let ring = Arc::clone(&ring);
            let done = Arc::clone(&done);
            let observed = Arc::clone(&observed);
            std::thread::spawn(move || {
                let mut count = 0usize;
                while !done.load(Ordering::Acquire) {
                    let entries = ring.dump();
                    for pair in entries.windows(2) {
                        assert!(pair[0].seq < pair[1].seq, "non-monotonic: {pair:?}");
                    }
                    for entry in &entries {
                        assert_eq!(entry.kind, TraceKind::HlsSegment);
                        assert_eq!(entry.b, entry.a ^ MASK, "torn entry: {entry:?}");
                        count += 1;
                    }
                }
                observed.fetch_add(count, Ordering::Relaxed);
            })
        })
        .collect();

    let writers: Vec<_> = (0..4u64)
        .map(|id| {
            let ring = Arc::clone(&ring);
            std::thread::spawn(move || {
                for iter in 0..WRITES_PER_THREAD {
                    let tag = (id << 32) | iter;
                    ring.push(TraceKind::HlsSegment, tag, tag ^ MASK);
                }
            })
        })
        .collect();

    for writer in writers {
        writer.join().unwrap();
    }
    done.store(true, Ordering::Release);
    for reader in readers {
        reader.join().unwrap();
    }

    let final_entries = ring.dump();
    assert!(!final_entries.is_empty());
    for pair in final_entries.windows(2) {
        assert!(pair[0].seq < pair[1].seq);
    }
    for entry in &final_entries {
        assert_eq!(entry.kind, TraceKind::HlsSegment);
        assert_eq!(entry.b, entry.a ^ MASK);
    }
    assert!(observed.load(Ordering::Relaxed) > 0);
}
