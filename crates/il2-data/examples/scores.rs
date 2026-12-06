//! Prints the install's score database (`ScoreRegister`).
fn main() {
    let vfs = il2_vfs::Vfs::open_install(std::env::var("IL2_ROOT").expect("IL2_ROOT")).unwrap();
    let fms = il2_data::FlightModels::open(&vfs).unwrap();
    let classes = il2_data::Classes::new(&vfs, &fms.keys);
    let mut db: Vec<_> = classes.score_register().into_iter().collect();
    db.sort_by(|a, b| a.0.cmp(&b.0));
    println!("{} classes", db.len());
    for (c, (t, e, f)) in &db {
        println!("{c} type {t} enemy {e} friend {f}");
    }
}
