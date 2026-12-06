//! Lists a track's mission actors (`Mission` message 3): kind and recorded death.
fn main() {
    for path in std::env::args().skip(1) {
        let r = il2_formats::ntrk_play::read_recording(&std::fs::read(&path).unwrap()).unwrap();
        println!("{path}: {} actors", r.units.len());
        for (k, u) in r.units.iter().enumerate() {
            println!(
                "  #{k} id {} {:?} death {:?} ship msgs {}",
                u.net_id,
                u.kind,
                u.death,
                u.ship.len()
            );
        }
    }
}
