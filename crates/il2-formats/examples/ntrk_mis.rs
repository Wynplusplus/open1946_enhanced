fn main() {
    let r = il2_formats::ntrk_play::read_recording(
        &std::fs::read(std::env::args().nth(1).unwrap()).unwrap(),
    )
    .unwrap();
    print!("{}", r.mission);
}
