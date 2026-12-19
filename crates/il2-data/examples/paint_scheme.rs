//! Prints the markings an aircraft class's paint scheme picks for a regiment:
//! `paint_scheme <class> <regiment> [squadron wing number]`.
fn main() {
    let root = std::env::var("IL2_ROOT").unwrap();
    let vfs = il2_vfs::Vfs::open_install(&root).unwrap();
    let fms = il2_data::FlightModels::open(&vfs).unwrap();
    let classes = il2_data::Classes::new(&vfs, &fms.keys);
    let a: Vec<String> = std::env::args().skip(1).collect();
    let reg = il2_data::markings::Regiment::load(&vfs, &a[1]).expect("regiment");
    println!("{reg:?}");
    let n = |i: usize, d: i32| a.get(i).and_then(|s| s.parse().ok()).unwrap_or(d);
    println!(
        "scheme {:?}",
        classes.paint_scheme_class(&a[0], &reg.country)
    );
    println!(
        "typed name {:?}",
        classes.typed_name(&a[0], &reg, n(2, 0), n(3, 0), n(4, 1) - 1)
    );
    match classes.markings(&a[0], &reg, n(2, 0), n(3, 0), n(4, 1)) {
        Ok(ch) => ch.iter().for_each(|c| println!("  {c:?}")),
        Err(e) => println!("error: {e}"),
    }
}
