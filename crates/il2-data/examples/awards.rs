//! Runs a campaign awards class for a few scores: `awards il2.game.campaign.AwardsRUfighter`.
fn main() {
    let name = std::env::args().nth(1).expect("usage: awards <class>");
    let vfs = il2_vfs::Vfs::open_install(std::env::var("IL2_ROOT").expect("IL2_ROOT")).unwrap();
    let fms = il2_data::FlightModels::open(&vfs).unwrap();
    let classes = il2_data::Classes::new(&vfs, &fms.keys);
    for score in [0, 500, 1000, 2000, 4000, 8000, 16000, 50000] {
        println!("{score}: {:?}", classes.awards(&name, score));
    }
}
