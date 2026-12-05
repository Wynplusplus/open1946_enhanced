//! Probe: decodes each given `.ntrk` into a playback recording and compares its aircraft
//! with the streamed mission's planes.
fn main() {
    for path in std::env::args().skip(1) {
        let name = std::path::Path::new(&path)
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let bytes = std::fs::read(&path).unwrap();
        match il2_formats::ntrk_play::read_recording(&bytes) {
            Ok(r) => {
                let m = il2_formats::mission::Mission::parse(r.mission.as_bytes());
                let planes: u32 = m.wings.iter().map(|w| w.planes).sum();
                let ids: Vec<u16> = r.aircraft.keys().copied().collect();
                let ev: usize = r.aircraft.values().map(|a| a.events.len()).sum();
                println!(
                    "{name:32} {:5.0}s map {:24} planes {planes:3} timelines {:3} ids {:?}..{:?} events {ev}",
                    r.duration_ms as f64 / 1000.0,
                    m.map,
                    ids.len(),
                    ids.first(),
                    ids.last()
                );
            }
            Err(e) => println!("{name:32} ERROR {e:?}"),
        }
    }
}
