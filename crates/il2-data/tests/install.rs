//! Run with `IL2_ROOT=/path/to/game cargo test -- --ignored`.
use il2_data::FlightModels;

#[test]
#[ignore]
fn reads_bf109_flight_model_and_engine() {
    let vfs = il2_vfs::Vfs::open_install(std::env::var("IL2_ROOT").unwrap()).unwrap();
    let fms = FlightModels::open(&vfs).unwrap();
    assert!(fms.len() > 300);
    let fm = fms.sect_file("FlightModels/Bf-109G-6Early.fmd").unwrap();
    assert_eq!(fm.get("Engine", "Engine0Family"), Some("DB-600_Series"));
    assert!(fm.section("Polares").is_some());
    let emd = fms.sect_file("FlightModels/DB-600_Series.emd").unwrap();
    assert!(emd.section("DB605D").is_some());
}

#[test]
#[ignore]
fn aircraft_class_assets() {
    let vfs = il2_vfs::Vfs::open_install(std::env::var("IL2_ROOT").unwrap()).unwrap();
    let fms = FlightModels::open(&vfs).unwrap();
    let c = il2_data::Classes::new(&vfs, &fms.keys)
        .aircraft("air.BF_109G6")
        .expect("class");
    assert_eq!(c.flight_model, "FlightModels/Bf-109G-6Early.fmd");
    assert!(
        c.meshes[0]
            .to_ascii_lowercase()
            .ends_with("bf-109g-6early/hier.him"),
        "{:?}",
        c.meshes
    );
}

#[test]
#[ignore]
fn bf109_animations_import() {
    let vfs = il2_vfs::Vfs::open_install(std::env::var("IL2_ROOT").unwrap()).unwrap();
    let fms = FlightModels::open(&vfs).unwrap();
    let tracks = il2_data::Classes::new(&vfs, &fms.keys).animations("air.BF_109F4");
    for t in &tracks {
        println!(
            "{:?} imported={} nodes={:?}",
            t.channel,
            t.imported,
            t.nodes.keys().collect::<Vec<_>>()
        );
    }
    let gear = tracks
        .iter()
        .find(|t| t.channel == il2_data::anim::Channel::Gear)
        .unwrap();
    assert!(gear.imported);
    let down: Vec<_> = gear.eval(1.0).collect();
    let l3 = down.iter().find(|(n, _)| *n == "GearL3_D0").unwrap().1;
    assert!((l3.angles[1] + 77.5).abs() < 0.01, "{l3:?}");
    let flaps = tracks
        .iter()
        .find(|t| t.channel == il2_data::anim::Channel::Flaps)
        .unwrap();
    assert!(flaps.imported);
}

#[test]
#[ignore]
fn net_key_table_loads() {
    let vfs = il2_vfs::Vfs::open_install(std::env::var("IL2_ROOT").unwrap()).unwrap();
    let fms = FlightModels::open(&vfs).unwrap();
    let t = il2_data::Classes::new(&vfs, &fms.keys)
        .net_key_table()
        .expect("Finger.kTable");
    assert!(t.len() > 256, "{} bytes", t.len());
}

#[test]
#[ignore]
fn finger_tables_load() {
    let vfs = il2_vfs::Vfs::open_install(std::env::var("IL2_ROOT").unwrap()).unwrap();
    let fms = FlightModels::open(&vfs).unwrap();
    let (a, b) = il2_data::Classes::new(&vfs, &fms.keys)
        .finger_tables()
        .expect("Finger tables");
    assert_eq!((a[0], b[0]), (0, 0));
    assert_ne!(a[1], b[1]);
}

#[test]
#[ignore]
fn more_moving_parts() {
    use il2_data::anim::Channel;
    let vfs = il2_vfs::Vfs::open_install(std::env::var("IL2_ROOT").unwrap()).unwrap();
    let fms = FlightModels::open(&vfs).unwrap();
    let classes = il2_data::Classes::new(&vfs, &fms.keys);
    let mut found = std::collections::BTreeMap::<String, usize>::new();
    for class in [
        "air.P_51D20NA",
        "air.BF_109G6",
        "air.A_20C",
        "air.B_25J1",
        "air.JU_87D3",
        "air.IL_2_1943Early",
        "air.SPITFIRE9C",
        "air.FW_190A4",
        "air.MOSQUITO6",
        "air.ME_262A1A",
        "air.PE_2SERIES1",
        "air.YAK_3",
        "air.HE_111H6",
        "air.F4U_1D",
        "air.TU_2S",
    ] {
        let t = std::time::Instant::now();
        let tracks = classes.animations(class);
        let mut line = format!("{class} ({} ms):", t.elapsed().as_millis());
        for tr in tracks.iter().filter(|t| t.imported) {
            if matches!(
                tr.channel,
                Channel::BayDoor
                    | Channel::AirBrake
                    | Channel::Canopy
                    | Channel::Steering
                    | Channel::WheelSink
                    | Channel::Radiator
            ) {
                *found.entry(format!("{:?}", tr.channel)).or_default() += 1;
                let names: Vec<_> = tr.nodes.keys().take(6).cloned().collect();
                line += &format!(" {:?}{names:?}", tr.channel);
            }
        }
        println!("{line}");
    }
    println!("{found:?}");
    assert_eq!(found.len(), 6, "every new channel imports somewhere");
}

#[test]
#[ignore]
fn cockpit_mirrors() {
    let vfs = il2_vfs::Vfs::open_install(std::env::var("IL2_ROOT").unwrap()).unwrap();
    let fms = FlightModels::open(&vfs).unwrap();
    let classes = il2_data::Classes::new(&vfs, &fms.keys);
    let has_mirror = |class: &str| {
        let (_, him) = classes.cockpit(class).unwrap();
        let hier = il2_formats::him::Hier::parse(&vfs.read(&him).unwrap()).unwrap();
        hier.nodes
            .iter()
            .any(|n| n.name.eq_ignore_ascii_case("mirror"))
    };
    for class in ["air.SPITFIRE9C", "air.P_47D27", "air.F4F3"] {
        assert!(has_mirror(class), "{class}");
    }
    assert!(!has_mirror("air.BF_109G6"));
}

#[test]
#[ignore]
fn cockpits_of_all_aircraft() {
    let vfs = il2_vfs::Vfs::open_install(std::env::var("IL2_ROOT").unwrap()).unwrap();
    let fms = FlightModels::open(&vfs).unwrap();
    let classes = il2_data::Classes::new(&vfs, &fms.keys);
    let ini =
        String::from_utf8_lossy(&vfs.read("com/maddox/il2/objects/air.ini").unwrap()).to_string();
    let (mut n, mut with) = (0, 0);
    let mut without = Vec::new();
    for line in ini.lines() {
        let line = line.trim();
        if line.starts_with('[') || line.is_empty() || line.starts_with(';') {
            continue;
        }
        let mut t = line.split_whitespace();
        let (Some(_), Some(class)) = (t.next(), t.next()) else {
            continue;
        };
        n += 1;
        if classes.cockpit(class).is_some() {
            with += 1
        } else {
            without.push(class.to_owned())
        }
    }
    println!("{with} of {n} with a cockpit; without: {without:?}");
    // Classes that name themselves through `CLASS.THIS()` (Yak-15, A-20C) once had none.
    for c in ["air.YAK_15", "air.A_20C", "air.F4UCORSAIR2", "air.BF_109G6"] {
        assert!(classes.cockpit(c).is_some(), "{c}");
    }
    assert!(with >= 300, "{with}");
}
