//! Prints each track's recording start time (mission seconds).
fn main() {
    for p in std::env::args().skip(1) {
        let r = il2_formats::ntrk_play::read_recording(&std::fs::read(&p).unwrap()).unwrap();
        println!(
            "{:?} {}",
            r.start_time_ms.map(|t| t as f64 / 1000.0),
            std::path::Path::new(&p)
                .file_name()
                .unwrap()
                .to_string_lossy()
        );
    }
}
