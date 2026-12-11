mod gltf;
mod names;

use clap::{Parser, Subcommand};
use il2_sfs::Archive;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

#[derive(Parser)]
#[command(name = "il2", about = "OpenIL2 asset tools")]
struct Cli {
    /// Game install directory.
    #[arg(long, env = "IL2_ROOT")]
    root: PathBuf,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Decode every block of every archive and report failures.
    Validate,
    /// Print summary statistics for each archive.
    Stat,
    /// Write a file from the archives to stdout.
    Cat { path: String },
    /// Print a decoded flight-model or engine file (e.g. FlightModels/Bf-109G-6Early.fmd).
    Fm { name: String },
    /// Parse every named .msh/.him/.mat file and report failures.
    ParseAll {
        /// Name list produced by `il2 names`.
        #[arg(long, default_value = "names.txt")]
        names: PathBuf,
    },
    /// Export aircraft models as glTF (`<class>.glb` + `index.json`) into `out`. The files are
    /// derived from your install: keep them on your computer, don't share them.
    ExportAircraft {
        #[arg(long)]
        out: PathBuf,
        /// Only these classes (e.g. air.BF_109F4); repeatable.
        #[arg(long = "class")]
        classes: Vec<String>,
        /// Also aircraft without a cockpit (AI-only).
        #[arg(long)]
        include_ai: bool,
    },
    /// Copy an archive to a new file name, re-keying it if its key depends on the name
    /// (version 0xCA). For running the original dedicated server from its `filesserver.SFS`
    /// under a shorter name (`docs/network/original-server.md`).
    SfsRekey { archive: PathBuf, out: PathBuf },
    /// Answer join requests on a UDP port and print what joined clients send
    /// (`docs/network/handshake.md`). Stops after `seconds`.
    NetListen {
        #[arg(long, default_value_t = 21000)]
        port: u16,
        #[arg(long, default_value_t = 60)]
        seconds: u64,
    },
    /// Recover archive path names and write them, one per line, to `out`.
    Names {
        /// Extra candidate names, one per line.
        #[arg(long)]
        seeds: Option<PathBuf>,
        #[arg(long, default_value = "names.txt")]
        out: PathBuf,
    },
}

fn archives(root: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(root)?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("sfs")))
        .collect();
    v.sort();
    Ok(v)
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    if let Cmd::ExportAircraft {
        out,
        classes,
        include_ai,
    } = &cli.cmd
    {
        let vfs = match il2_vfs::Vfs::open_install(&cli.root) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("{}: {e}", cli.root.display());
                return ExitCode::FAILURE;
            }
        };
        return match gltf::export(&vfs, out, classes, *include_ai) {
            Ok((n, failed)) => {
                println!("done: {n} aircraft exported, {failed} skipped");
                if n > 0 {
                    ExitCode::SUCCESS
                } else {
                    ExitCode::FAILURE
                }
            }
            Err(e) => {
                eprintln!("export failed: {e}");
                ExitCode::FAILURE
            }
        };
    }
    let paths = match archives(&cli.root) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{}: {e}", cli.root.display());
            return ExitCode::FAILURE;
        }
    };
    let mut failures = 0usize;
    match cli.cmd {
        Cmd::Validate => {
            let (mut files, mut blocks) = (0usize, 0usize);
            for p in &paths {
                let a = match Archive::open(p) {
                    Ok(a) => a,
                    Err(e) => {
                        eprintln!("FAIL {e}");
                        failures += 1;
                        continue;
                    }
                };
                let mut buf = Vec::new();
                for b in 0..a.block_count() {
                    if let Err(e) = a.read_block(b, &mut buf) {
                        eprintln!("FAIL {}: {e}", p.display());
                        failures += 1;
                    }
                }
                files += a.entries().iter().filter(|e| !e.is_dir()).count();
                blocks += a.block_count();
            }
            println!(
                "{} archives, {files} files, {blocks} blocks, {failures} failures",
                paths.len()
            );
        }
        Cmd::Stat => {
            for p in &paths {
                match Archive::open(p) {
                    Ok(a) => {
                        let dirs = a.entries().iter().filter(|e| e.is_dir()).count();
                        let bytes: u64 = a.entries().iter().map(|e| e.size as u64).sum();
                        println!(
                            "{:<28} {:>7} files {:>5} dirs {:>12} bytes",
                            p.file_name().unwrap().to_string_lossy(),
                            a.entries().len() - dirs,
                            dirs,
                            bytes
                        );
                    }
                    Err(e) => {
                        eprintln!("FAIL {e}");
                        failures += 1;
                    }
                }
            }
        }
        Cmd::Cat { path } => {
            match il2_vfs::Vfs::open_install(&cli.root).and_then(|v| v.read(&path)) {
                Ok(data) => {
                    std::io::stdout().write_all(&data).ok();
                }
                Err(e) => {
                    eprintln!("{e}");
                    failures += 1;
                }
            }
        }
        Cmd::Fm { name } => {
            match il2_vfs::Vfs::open_install(&cli.root)
                .map_err(il2_data::Error::from)
                .and_then(|v| il2_data::FlightModels::open(&v)?.read(&name))
            {
                Ok(d) => {
                    std::io::stdout().write_all(&d).ok();
                }
                Err(e) => {
                    eprintln!("{e}");
                    failures += 1;
                }
            }
        }
        Cmd::ParseAll { names } => {
            let vfs = match il2_vfs::Vfs::open_install(&cli.root) {
                Ok(v) => v,
                Err(e) => {
                    eprintln!("{e}");
                    return ExitCode::FAILURE;
                }
            };
            let list = std::fs::read_to_string(&names).unwrap_or_default();
            let mut stats: std::collections::BTreeMap<String, (usize, usize)> = Default::default();
            for name in list.lines() {
                let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
                if !matches!(ext.as_str(), "msh" | "him" | "mat") {
                    continue;
                }
                let result =
                    vfs.read(name)
                        .map_err(|e| e.to_string())
                        .and_then(|d| match ext.as_str() {
                            "msh" => il2_formats::msh::Mesh::parse(&d)
                                .map(|_| ())
                                .map_err(|e| e.to_string()),
                            "him" => il2_formats::him::Hier::parse(&d)
                                .map(|_| ())
                                .map_err(|e| e.to_string()),
                            _ => {
                                il2_formats::mat::MatFile::parse(&d);
                                Ok(())
                            }
                        });
                let st = stats.entry(ext).or_default();
                st.0 += 1;
                if let Err(e) = result {
                    st.1 += 1;
                    if st.1 <= 5 {
                        eprintln!("FAIL {name}: {e}");
                    }
                }
            }
            for (ext, (n, f)) in &stats {
                println!("{ext}: {n} parsed, {f} failed");
                failures += f;
            }
        }
        Cmd::ExportAircraft { .. } => unreachable!("handled above"),
        Cmd::NetListen { port, seconds } => {
            if let Err(e) = net_listen(port, seconds) {
                eprintln!("{e}");
                return ExitCode::FAILURE;
            }
        }
        Cmd::SfsRekey { archive, out } => {
            let a = match il2_sfs::Archive::open(&archive) {
                Ok(a) => a,
                Err(e) => {
                    eprintln!("{e}");
                    return ExitCode::FAILURE;
                }
            };
            let name = out
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            if let Err(e) = std::fs::write(&out, a.rekeyed_for(&name)) {
                eprintln!("{}: {e}", out.display());
                return ExitCode::FAILURE;
            }
            match il2_sfs::Archive::open(&out) {
                Ok(b) => println!("{}: {} entries", out.display(), b.entries().len()),
                Err(e) => {
                    eprintln!("written but unreadable: {e}");
                    return ExitCode::FAILURE;
                }
            }
        }
        Cmd::Names { seeds, out } => {
            let vfs = match il2_vfs::Vfs::open_install(&cli.root) {
                Ok(v) => v,
                Err(e) => {
                    eprintln!("{e}");
                    return ExitCode::FAILURE;
                }
            };
            let seeds: Vec<String> = seeds
                .map(|p| {
                    std::fs::read_to_string(p)
                        .unwrap_or_default()
                        .lines()
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default();
            let mut seeds = seeds;
            seeds.extend(names::class_seeds(&vfs));
            seeds.extend(names::regiment_seeds(&vfs));
            let n = names::Names::recover(&vfs, &seeds);
            let mut list: Vec<&String> = n.found.values().collect();
            list.sort();
            let text: String = list.iter().map(|s| format!("{s}\n")).collect();
            if let Err(e) = std::fs::write(&out, text) {
                eprintln!("{}: {e}", out.display());
                failures += 1;
            }
        }
    }
    if failures == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn net_listen(port: u16, seconds: u64) -> std::io::Result<()> {
    use il2_net::{Event, Listener};
    use std::time::{Duration, Instant};
    let sock = std::net::UdpSocket::bind(("0.0.0.0", port))?;
    sock.set_read_timeout(Some(Duration::from_millis(200)))?;
    let mut l = Listener::new(31);
    let start = Instant::now();
    let mut buf = [0u8; 65536];
    let mut traffic = 0usize;
    while start.elapsed().as_secs() < seconds {
        let Ok((n, from)) = sock.recv_from(&mut buf) else {
            continue;
        };
        let t = start.elapsed().as_secs_f64();
        match l.on_datagram(from, &buf[..n]) {
            Event::Opened(ch, reply) => {
                println!(
                    "{t:8.3} {from} joined: client id {}, stamp {}, server id {}",
                    ch.client_id, ch.stamp, ch.server_id
                );
                sock.send_to(&reply, from)?;
            }
            Event::Reply(reply) => {
                sock.send_to(&reply, from)?;
            }
            Event::Dropped(ch) => {
                println!("{t:8.3} {from} restarted, dropped channel {}", ch.server_id)
            }
            Event::Other => {
                traffic += 1;
                if traffic <= 20 {
                    let hex: String = buf[..n].iter().map(|b| format!("{b:02x}")).collect();
                    println!("{t:8.3} {from} {n} bytes: {hex}");
                }
            }
        }
    }
    println!("{traffic} channel datagrams");
    Ok(())
}
