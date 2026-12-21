//! Reproducible foreground benchmark. The window must remain visible.
//! Measures one IME commit through GPUI paint (CPU scene construction).
//! Excludes input-device and DWM scan-out latency.
use super::{Entity, EntityInputHandler, Sheet, Window};
use std::time::Instant;
pub fn sample() -> String {
    let p = "# Notes\n\nA short paragraph with **bold** and inline code.\n\n- first\n- second\n\n> quote\n\n";
    let mut s = p.repeat(1_048_576 / p.len());
    s.push_str(&"x".repeat(1_048_576 - s.len()));
    s
}
pub fn start(e: Entity<Sheet>, w: &mut Window) {
    measure(e, w, Vec::new());
}
fn measure(e: Entity<Sheet>, w: &mut Window, mut samples: Vec<u128>) {
    w.on_next_frame(move |w, cx| {
        if samples.is_empty() {
            // Validate the same layout used for normal editing before timing it.
            for n in [2, 4, 6, 0] {
                e.update(cx, |s, cx| s.move_caret(s.doc.line_start(n), false, w, cx));
                w.refresh();
                w.draw(cx).clear(cx);
                let rows = &e.read(cx).rows;
                assert!(rows[n].active);
                assert_eq!(
                    rows[0].text.text.as_ref(),
                    if n == 0 { "# Notes" } else { "Notes" }
                );
                assert_eq!(rows[5].active, n == 4);
            }
            assert_eq!(e.read(cx).doc.revision, 0);
            eprintln!("block switch smoke test: pass");
        }
        let start = Instant::now();
        e.update(cx, |s, cx| s.replace_text_in_range(None, "a", w, cx));
        w.refresh();
        let arena = w.draw(cx);

        samples.push(start.elapsed().as_micros());
        assert!(
            e.read(cx).rows[0]
                .text
                .text
                .starts_with(&"a".repeat(samples.len()))
        );
        arena.clear(cx);
        if samples.len() < 35 {
            measure(e, w, samples);
            return;
        }
        let timings = &mut samples[5..];
        timings.sort_unstable();
        let report = format!(
            "bytes=1048576 warmup=5 n=30 edit_to_draw_us p50={} p95={} max={} samples={timings:?}",
            timings[14], timings[28], timings[29]
        );
        eprintln!("{report}");
        cx.quit();
    });
}
#[test]
fn input_size() {
    assert_eq!(sample().len(), 1 << 20);
}
