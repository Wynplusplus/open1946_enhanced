//! Lists each aircraft's damage and state events in a track (seconds).
fn main() {
    let r = il2_formats::ntrk_play::read_recording(
        &std::fs::read(std::env::args().nth(1).unwrap()).unwrap(),
    )
    .unwrap();
    for (id, a) in &r.aircraft {
        let ev: Vec<String> = a
            .events
            .iter()
            .map(|(t, e)| format!("{:.1}:{e:?}", *t as f32 / 1000.0))
            .collect();
        println!("{id}: {}", ev.join(" "));
    }
}
