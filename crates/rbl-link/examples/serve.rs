//! READ-ONLY: serves the installed library over the link, as the app does
//! with LINK on, and prints the players until Ctrl-C.
//! `cargo run --release -p rbl-link --example serve [interface] [--stems <bank>]`
//!
//! With `--stems` and a stem bank (`~/.local/share/rbxport/link-stems`) the
//! stem player joins as well, at an address of its own that is added to the
//! adapter while this runs; `quit` on stdin stops everything in order and
//! takes it off again. `RUST_LOG`-style detail goes to stderr with
//! `--log <level>` (`debug`, `trace`).
//!
//! rekordbox must not be running: it holds the ports. Verify from another
//! terminal with `tcpdump -i <interface> udp port 50000` (a keep-alive every
//! 2 s), or with a player on the network.
//!
//! Typing `load <player> <track id>` on stdin tells that player to load the
//! track from us, as dropping it onto the player's deck in the app does.
#![allow(
    clippy::pedantic,
    clippy::print_stdout,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic
)]
// perf-ok: a read-only tool run by hand, not shipped code; printing is its point.

use std::sync::Arc;
use std::time::Duration;

/// Prints the crates' log lines, up to the level asked for.
struct Log(tracing::Level);

impl tracing::Subscriber for Log {
    fn enabled(&self, metadata: &tracing::Metadata<'_>) -> bool {
        *metadata.level() <= self.0
    }
    fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }
    fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
    fn event(&self, event: &tracing::Event<'_>) {
        struct Fields(String);
        impl tracing::field::Visit for Fields {
            fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
                use std::fmt::Write as _;
                let _ = if field.name() == "message" {
                    write!(self.0, " {value:?}")
                } else {
                    write!(self.0, " {}={value:?}", field.name())
                };
            }
        }
        let mut fields = Fields(String::new());
        event.record(&mut fields);
        let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
        let (seconds, millis) = (since.as_secs() % 86_400, since.subsec_millis());
        // perf-ok: a tool run by hand; its log is its point.
        eprintln!(
            "{:02}:{:02}:{:02}.{millis:03}Z {:5} {}:{}",
            seconds / 3600,
            seconds / 60 % 60,
            seconds % 60,
            event.metadata().level(),
            event.metadata().target(),
            fields.0
        );
    }
    fn enter(&self, _: &tracing::span::Id) {}
    fn exit(&self, _: &tracing::span::Id) {}
}

fn main() {
    let mut arguments = std::env::args().skip(1);
    let (mut wanted, mut stems) = (None, None);
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "--stems" => stems = Some(std::path::PathBuf::from(arguments.next().expect("--stems <bank>"))),
            "--log" => {
                let level = arguments.next().and_then(|level| level.parse().ok()).expect("--log <level>");
                tracing::subscriber::set_global_default(Log(level)).expect("the only log");
            }
            _ => wanted = Some(argument),
        }
    }
    let interfaces = rbl_link::interfaces();
    let interface = match &wanted {
        Some(name) => interfaces.iter().find(|i| &i.name == name).cloned(),
        None => interfaces.first().cloned(),
    }
    .unwrap_or_else(|| {
        // perf-ok: a tool run by hand.
        eprintln!(
            "interfaces: {:?}",
            interfaces
                .iter()
                .map(|i| format!("{} {}", i.name, i.address))
                .collect::<Vec<_>>()
        );
        panic!("no such interface");
    });

    // perf-ok: a read-only tool run by hand.
    let db = rbl_db::Library::open_installed_read_only().expect("open");
    let (library, _) = rbl_index::load(&db).expect("index"); // perf-ok: a tool run by hand.
    let share_root = db.location().share_root.clone();
    // perf-ok: printing is the point of a tool.
    println!(
        "{} tracks; {} playlists; share {}",
        library.len(),
        library.playlists().len(),
        share_root.display()
    );

    let library = Arc::new(library);
    let source = Arc::new(rbl_link::StaticSource {
        library: Arc::clone(&library),
        share_root,
    });
    let started = std::time::Instant::now();
    // perf-ok: a tool run by hand; failing to bind is its answer.
    let link =
        rbl_link::LinkExport::start(source, interface.clone(), rbl_link::Ports::REKORDBOX).expect("start");
    if let Some(bank) = stems {
        // perf-ok: a tool run by hand; failing to bind is its answer.
        rbl_link::stem_port_free().unwrap_or_else(|error| panic!("{error}"));
        let address = rbl_link::stem_address::hold(&interface).unwrap_or_else(|error| panic!("{error}"));
        println!("stems: {} tracks, at {}", rbl_link::stem_bank_tracks(&bank).len(), address.address()); // perf-ok: tool output
        link.attach_stems(&library, rbl_link::StemSetup { bank, address, portmap: rbl_link::PLAYER_PORTMAP_PORT })
            .unwrap_or_else(|error| panic!("{error}"));
    }
    let snapshot = link.snapshot();
    println!(
        "serving as rekordbox on {} ({}) in {:?}; database port {}, query {}, portmap {}",
        snapshot.interface.name,
        snapshot.interface.address,
        started.elapsed(),
        snapshot.database_port,
        link.query_address(),
        link.portmap_address()
    );
    let link = Arc::new(link);
    let quit = Arc::new(std::sync::atomic::AtomicBool::new(false));
    {
        let (link, quit) = (Arc::clone(&link), Arc::clone(&quit));
        std::thread::spawn(move || {
            for line in std::io::stdin().lines().map_while(Result::ok) {
                let words: Vec<&str> = line.split_whitespace().collect();
                // perf-ok: a hand tool; printing what each command did is the point.
                match words.as_slice() {
                    // perf-ok: a hand tool; the prints below are its output.
                    ["load", player, track] => match (player.parse::<u8>(), track.parse::<u32>()) {
                        (Ok(player), Ok(track)) => match link.load_track(player, track) {
                            Ok(()) => println!("told player {player} to load {track}"), // perf-ok: tool output
                            Err(error) => println!("load refused: {error}"), // perf-ok: tool output
                        },
                        _ => println!("usage: load <player> <track id>"), // perf-ok: tool output
                    },
                    ["master", "on"] => {
                        link.set_master(true);
                        println!(
                            "master on at {:.2} BPM",
                            f64::from(link.snapshot().master.bpm_x100) / 100.0
                        ); // perf-ok: tool output
                    }
                    ["master", "off"] => {
                        link.set_master(false);
                        println!("master off"); // perf-ok: tool output
                    }
                    ["bpm", value] => match value.parse::<f64>() {
                        Ok(bpm) => {
                            let now = link.snapshot().master.bpm_x100;
                            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                            let target = (bpm * 100.0).round() as i32;
                            link.nudge_master(target - i32::from(now));
                            println!(
                                "bpm {:.2}",
                                f64::from(link.snapshot().master.bpm_x100) / 100.0
                            ); // perf-ok: tool output
                        }
                        Err(_) => println!("usage: bpm <value>"), // perf-ok: tool output
                    },
                    ["recycle"] => {
                        if link.take_master_tempo() {
                            println!(
                                "took the master's tempo: {:.2}",
                                f64::from(link.snapshot().master.bpm_x100) / 100.0
                            ); // perf-ok: tool output
                        } else {
                            println!("no player is master"); // perf-ok: tool output
                        }
                    }
                    ["quit"] => {
                        quit.store(true, std::sync::atomic::Ordering::Relaxed);
                        return;
                    }
                    [] => {}
                    _ => println!(
                        "usage: load <player> <track id> | master on|off | bpm <value> | recycle | quit"
                    ), // perf-ok: tool output
                }
            }
        });
    }
    let mut last = String::new();
    while !quit.load(std::sync::atomic::Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(500));
        let snapshot = link.snapshot();
        let mut now = format!(
            "{:?}; stem player {:?}; library mounted by {:?}, stems by {:?}",
            snapshot.link,
            snapshot.stem_player,
            snapshot.mounted,
            snapshot.stem_ready
        );
        for p in snapshot.players {
            use std::fmt::Write as _;
            // perf-ok: tool output.
            let _ = write!(
                now,
                "\n  {:?} {} #{} at {}: loaded {:?} playing={} master={} bpm={}",
                p.kind, p.name, p.number, p.address, p.loaded, p.playing, p.master, p.bpm_x100
            );
        }
        // perf-ok: a hand tool; printing what changed is its point.
        if now != last {
            println!("{now}");
            last = now;
        }
    }
    // The stdin thread has let go of its copy, or is about to.
    let mut link = link;
    loop {
        match Arc::try_unwrap(link) {
            Ok(link) => return link.stop(),
            Err(shared) => link = shared,
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}
