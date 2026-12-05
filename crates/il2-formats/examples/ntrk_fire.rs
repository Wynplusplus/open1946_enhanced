//! Lists when each aircraft of a track holds its triggers (seconds, trigger bits).
fn main() {
    let r = il2_formats::ntrk_play::read_recording(
        &std::fs::read(std::env::args().nth(1).unwrap()).unwrap(),
    )
    .unwrap();
    for (id, a) in &r.aircraft {
        let mut spans = Vec::new();
        let mut start: Option<(u32, u8)> = None;
        for (t, u) in &a.updates {
            let b = u.wct & 15;
            match (start, b) {
                (None, b) if b != 0 => start = Some((*t, b)),
                (Some((s, sb)), 0) => {
                    spans.push(format!(
                        "{:.1}-{:.1}s:{sb}",
                        s as f32 / 1000.0,
                        *t as f32 / 1000.0
                    ));
                    start = None;
                }
                _ => {}
            }
        }
        println!("{id}: {}", spans.join(" "));
    }
}
