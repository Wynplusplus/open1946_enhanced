//! Counts filtered messages by sender and size for senders that are not aircraft timelines.
use il2_formats::ntrk::Container;
use il2_formats::ntrk_traffic::{filtered_messages, Packet};
fn main() {
    for path in std::env::args().skip(1) {
        let b = std::fs::read(&path).unwrap();
        let r = il2_formats::ntrk_play::read_recording(&b).unwrap();
        let t = Container::open(&b)
            .unwrap()
            .read("traffic")
            .unwrap()
            .unwrap();
        let mut by =
            std::collections::BTreeMap::<u16, (usize, std::collections::BTreeSet<usize>)>::new();
        for p in Packet::iter(&t) {
            let p = p.unwrap();
            for m in filtered_messages(p.body(), p.guaranted_count).flatten() {
                let id = m.obj_index & 0x7fff;
                if r.aircraft.contains_key(&id) {
                    continue;
                }
                let e = by.entry(id).or_default();
                e.0 += 1;
                e.1.insert(m.data.len());
            }
        }
        let name = std::path::Path::new(&path)
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let s: Vec<String> = by
            .iter()
            .map(|(k, (n, sz))| format!("{k}:{n}x{:?}", sz.iter().take(4).collect::<Vec<_>>()))
            .collect();
        println!(
            "{name:28} {} senders: {}",
            by.len(),
            s.join(" ").chars().take(220).collect::<String>()
        );
    }
}
