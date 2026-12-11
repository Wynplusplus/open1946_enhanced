//! Integration tests against a real game install. Run with
//! `IL2_ROOT=/path/to/game cargo test -- --ignored`.

use il2_sfs::Archive;
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(std::env::var("IL2_ROOT").expect("set IL2_ROOT to the game directory"))
}

#[test]
#[ignore]
fn files_sfs_known_entries() {
    let a = Archive::open(root().join("files.SFS")).unwrap();
    let e = a
        .find("com/maddox/il2/objects/air.ini")
        .expect("air.ini present");
    let data = a.read(e).unwrap();
    assert!(!data.is_empty());
    assert!(data.iter().all(|&b| b.is_ascii()), "air.ini is plain text");
}

#[test]
#[ignore]
fn rekeyed_copy_reads_the_same() {
    // filesserver.SFS is a version 0xCA archive, keyed by its file name.
    let a = Archive::open(root().join("filesserver.SFS")).unwrap();
    let dir = std::env::temp_dir().join(format!("il2-rekey-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let out = dir.join("fsrv.sfs");
    std::fs::write(&out, a.rekeyed_for("fsrv.sfs")).unwrap();
    let b = Archive::open(&out).unwrap();
    assert_eq!(a.entries(), b.entries());
    let e = a.find(".rcs").expect(".rcs present");
    assert_eq!(a.read(e).unwrap(), b.read(e).unwrap());
    std::fs::remove_dir_all(&dir).unwrap();
}
