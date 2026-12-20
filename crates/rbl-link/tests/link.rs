//! Link export end to end: real sockets on loopback, our servers, and two
//! players — `rbl-fakecdj`, which speaks exactly what the capture showed,
//! and alphatheta-connect's remote-database client, which was written
//! against real rekordbox and real CDJs and has never seen this crate.
//!
//! Every port is ephemeral: rekordbox holds the real ones whenever it runs.
#![allow(
    clippy::pedantic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic
)]

use std::fs;
use std::sync::Arc;

use alphatheta_connect::remotedb::fields::{read_field, Field, FieldType};
use alphatheta_connect::remotedb::message::{control_request, Message};
use alphatheta_connect::remotedb::{queries, Connection, LookupDescriptor, MenuTarget};
use alphatheta_connect::types::{Device, DeviceType as ClientDeviceType, MediaSlot, TrackType};
use rbl_db::fixture::{self, Shape};
use rbl_db::{Library as Db, OpenMode};
use rbl_dbserver::{kind, Argument};
use rbl_fakecdj::{database_port, mount, Database};
use rbl_link::{Interface, LinkExport, Ports, StaticSource};
use tokio::io::AsyncWriteExt;

const DAT: &[u8] = include_bytes!("fixtures/ANLZ0001.DAT");
const EXT: &[u8] = include_bytes!("fixtures/ANLZ0001.EXT");
const LINK_DEVICE_NUMBER: u8 = 0x11;

struct Served {
    _dir: tempfile::TempDir,
    link: LinkExport,
    /// The bytes of track 0's audio file.
    audio: Vec<u8>,
    /// Track 0's `djmdContent.ID`.
    track: u32,
    path: String,
    library: Arc<rbl_index::Library>,
}

/// A three-track fixture library with one real audio file and the captured
/// analysis files behind track 0, served on loopback.
fn serve() -> Served {
    let served = serve_on(Ports::EPHEMERAL);
    bring_up(&served.link);
    served
}

/// The same on other ports, and with no player heard yet.
fn serve_on(ports: Ports) -> Served {
    let dir = tempfile::tempdir().unwrap();
    let audio: Vec<u8> = (0..100_000_u32).map(|i| (i % 253) as u8).collect();
    let audio_dir = dir.path().join("Music").join("Crate");
    fs::create_dir_all(&audio_dir).unwrap();
    let path = audio_dir.join("At Your Best.mp3");
    fs::write(&path, &audio).unwrap();

    let shape = Shape {
        tracks: 3,
        playlists: 1,
        tracks_per_playlist: 2,
        history_sessions: 1,
        start_usn: 1000,
    };
    let location = fixture::build(dir.path(), shape).unwrap();
    fixture::point_at_audio(&location, 0, path.to_str().unwrap(), 290).unwrap();
    let analysis = "/PIONEER/USBANLZ/P001/0000ABCD/ANLZ0000.DAT";
    fixture::set_analysis_path(&location, 0, analysis).unwrap();
    let dat = rbl_anlz::resolve(&location.share_root, analysis);
    fs::create_dir_all(dat.parent().unwrap()).unwrap();
    fs::write(&dat, DAT).unwrap();
    fs::write(rbl_anlz::sibling(&dat, "EXT"), EXT).unwrap();

    let db = Db::open(location.clone(), OpenMode::ReadOnly).unwrap();
    let (library, _) = rbl_index::load(&db).unwrap();
    let track = u32::try_from(library.ids[0]).unwrap();
    let library = Arc::new(library);
    let source = Arc::new(StaticSource {
        library: Arc::clone(&library),
        share_root: location.share_root.clone(),
    });
    let link = LinkExport::start(source, Interface::loopback(), ports).unwrap();
    Served {
        _dir: dir,
        link,
        audio,
        track,
        path: path.to_str().unwrap().to_owned(),
        library,
    }
}

/// A CDJ-3000's keep-alive, the one the beacon tests use.
const CDJ_KEEP_ALIVE: &str =
    "5173707431576d4a4f4c060043444a2d333030300000000000000000000000000103003601012497ed0b4043c0a80198030000000164";

/// Until a player is heard rekordbox serves nothing: the port query goes
/// unanswered and the export list is empty. A keep-alive from a player
/// starts the join, which settles on 17 about four seconds later.
fn bring_up(link: &LinkExport) {
    use std::net::{Ipv4Addr, UdpSocket};
    use std::time::{Duration, Instant};
    assert_eq!(link.link_state(), rbl_link::LinkState::Waiting);
    assert!(
        database_port(link.query_address()).is_err(),
        "no port query answer before the link is up"
    );
    let player = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let packet: Vec<u8> = (0..CDJ_KEEP_ALIVE.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&CDJ_KEEP_ALIVE[i..i + 2], 16).unwrap())
        .collect();
    player
        .send_to(&packet, (Ipv4Addr::LOCALHOST, link.beacon_ports().0))
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while link.link_state()
        != (rbl_link::LinkState::Up {
            number: LINK_DEVICE_NUMBER,
        })
    {
        assert!(
            Instant::now() < deadline,
            "the link did not come up: {:?}",
            link.link_state()
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn numbers(args: &[u32]) -> Vec<Argument> {
    args.iter().map(|&n| Argument::Number(n)).collect()
}

/// The player's context word, as captured.
const CTX: u32 = 0x0101_0301;

/// Asks for a menu and renders it whole.
fn browse(db: &mut Database, request: u16, args: &[u32]) -> Vec<Vec<Argument>> {
    let header = db.request(request, numbers(args)).unwrap();
    assert_eq!(header[0].kind, kind::MENU_HEADER, "{header:?}");
    let Argument::Number(count) = header[0].arguments[1] else {
        panic!()
    };
    let mut items = Vec::new();
    let mut messages = db
        .request(kind::RENDER, numbers(&[CTX, 0, count, 0, count, 0xc, 1, 0]))
        .unwrap();
    loop {
        for message in messages.drain(..) {
            if message.kind == kind::MENU_FOOTER {
                return items;
            }
            if message.kind == kind::MENU_ITEM {
                items.push(message.arguments);
            }
        }
        messages = db.receive().unwrap();
    }
}

#[test]
fn a_player_browses_loads_and_reads_a_track_as_the_capture_shows() {
    let served = serve();

    // The port query names the database server.
    let port = database_port(served.link.query_address()).unwrap();
    assert_eq!(port, served.link.database_address().port());
    let mut db = Database::connect(served.link.database_address(), 1).unwrap();

    // The root menu and the collection.
    let root = browse(&mut db, kind::ROOT_MENU, &[CTX, 0, 0x5cf_ffff]);
    assert_eq!(root.len(), 9);
    assert_eq!(root[0][6], Argument::Number(0x81));
    let tracks = browse(&mut db, kind::TRACK_MENU, &[CTX, 0]);
    assert_eq!(tracks.len(), 3);
    let Argument::Number(first) = tracks[0][1] else {
        panic!()
    };
    assert_eq!(
        first, served.track,
        "alphabetical: 'At Your Best' before 'Track 001'"
    );

    // A playlist: the fixture's one list, with two tracks in its own order.
    let lists = browse(&mut db, kind::PLAYLIST_MENU, &[CTX, 0, 0, 1]);
    assert_eq!(lists.len(), 1);
    let Argument::Number(playlist) = lists[0][1] else {
        panic!()
    };
    let members = browse(&mut db, kind::PLAYLIST_MENU, &[CTX, 0, playlist, 0]);
    assert_eq!(members.len(), 2);
    assert_eq!(
        members[0][9],
        Argument::Number(1),
        "the first row is position 1"
    );

    // Track info carries the absolute path, which the player then opens over NFS.
    let info = browse(&mut db, kind::TRACK_INFO, &[CTX, served.track]);
    assert_eq!(info.len(), 7);
    assert_eq!(info[4][3], Argument::String(served.path.clone()));
    assert_eq!(
        info[4][0],
        Argument::Number(u32::try_from(served.audio.len()).unwrap()),
        "file size"
    );

    // The analysis blobs are the captured bytes for this track.
    let grid = db
        .request(kind::BEAT_GRID, numbers(&[CTX, served.track]))
        .unwrap();
    assert_eq!(grid[0].kind, kind::BEAT_GRID_REPLY);
    assert_eq!(
        grid[0].arguments[3],
        Argument::Blob(include_bytes!("fixtures/captured-beat-grid.bin").to_vec())
    );
    let preview = db
        .request(kind::WAVEFORM_PREVIEW, numbers(&[CTX, 0, served.track, 0]))
        .unwrap();
    assert_eq!(
        preview[0].arguments[3],
        Argument::Blob(include_bytes!("fixtures/captured-waveform-preview.bin").to_vec())
    );
    let tag = db
        .request(
            kind::ANLZ_TAG,
            numbers(&[CTX, served.track, u32::from_le_bytes(*b"PWV4"), 0x0054_5845]),
        )
        .unwrap();
    assert_eq!(
        tag[0].arguments[3],
        Argument::Blob(include_bytes!("fixtures/captured-tag-PWV4.bin").to_vec())
    );

    // A track the fixture never analysed has no waveform, and says so the
    // way rekordbox does rather than failing.
    let Argument::Number(other) = tracks[1][1] else {
        panic!()
    };
    let none = db.request(kind::BEAT_GRID, numbers(&[CTX, other])).unwrap();
    assert_eq!(none[0].arguments[1], Argument::Number(0x32));

    // The file, read the way a player reads it.
    let (export, relative) = rbl_link::files::split(&served.path).unwrap();
    let mut mounted = mount(served.link.portmap_address(), &export).unwrap();
    assert_eq!(mounted.read_file(&relative).unwrap(), served.audio);

    let snapshot = served.link.snapshot();
    assert_eq!(snapshot.database_port, port);
    served.link.stop();
}

#[test]
fn a_second_player_only_sees_its_own_list() {
    let served = serve();
    let mut one = Database::connect(served.link.database_address(), 1).unwrap();
    let mut two = Database::connect(served.link.database_address(), 2).unwrap();
    let artists = browse(&mut one, kind::ARTIST_MENU, &[CTX, 0]);
    let tracks = browse(&mut two, kind::TRACK_MENU, &[CTX, 0]);
    assert!(artists.is_empty(), "the fixture names no artists");
    assert_eq!(tracks.len(), 3);
    // Player one's menu is still the artist menu: rendering it again is empty,
    // not player two's tracks.
    let again = one
        .request(kind::RENDER, numbers(&[CTX, 0, 25, 0, 25, 0xc, 1, 0]))
        .unwrap();
    assert!(again.iter().all(|m| m.kind != kind::MENU_ITEM));
    served.link.stop();
}

/// The connection alphatheta-connect opens to rekordbox, minus the port
/// query it hard-codes to 12523.
///
/// A one-argument introduction selects the legacy reply and twelve-field
/// rows, as measured against rekordbox 7.2.11 on 2026-09-20.
async fn client_connection(served: &Served) -> (Connection, LookupDescriptor) {
    let mut socket = tokio::net::TcpStream::connect(served.link.database_address())
        .await
        .unwrap();
    socket
        .write_all(&Field::UInt32(1).to_bytes())
        .await
        .unwrap();
    let hello = read_field(&mut socket, FieldType::UInt32).await.unwrap();
    assert_eq!(hello.as_number(), Some(1));
    let intro = Message::with_transaction(
        0xffff_fffe,
        control_request::INTRODUCE,
        vec![Field::UInt32(3)],
    );
    socket.write_all(&intro.to_bytes()).await.unwrap();
    let reply = Message::from_stream(&mut socket, 0x4000).await.unwrap();
    assert_eq!(reply.message_type, 0x4000);
    assert_eq!(
        reply.args.get(1).and_then(Field::as_number),
        Some(u32::from(LINK_DEVICE_NUMBER)),
        "answered as device 17"
    );

    let rekordbox = Device::new(
        "rekordbox",
        LINK_DEVICE_NUMBER,
        ClientDeviceType::Rekordbox,
        [0; 6],
        std::net::Ipv4Addr::LOCALHOST,
    );
    let host = Device::new(
        "CDJ-3000",
        3,
        ClientDeviceType::Cdj,
        [0; 6],
        std::net::Ipv4Addr::LOCALHOST,
    );
    let descriptor = LookupDescriptor {
        menu_target: MenuTarget::Main,
        track_slot: MediaSlot::Rb,
        track_type: TrackType::Rb,
        target_device: rekordbox.clone(),
        host_device: host,
    };
    (Connection::new(rekordbox, socket), descriptor)
}

#[tokio::test]
async fn alphatheta_connects_client_reads_metadata_and_analysis_from_us() {
    let served = tokio::task::spawn_blocking(serve).await.unwrap();
    let (conn, d) = client_connection(&served).await;

    let track = queries::get_metadata(&conn, &d, served.track)
        .await
        .unwrap();
    assert_eq!(track.title, "At Your Best");
    assert_eq!(track.duration, 290.0);
    assert!((track.tempo - 128.0).abs() < 0.01, "{}", track.tempo);
    assert_eq!(track.comment, "");

    let path = queries::get_track_info(&conn, &d, served.track)
        .await
        .unwrap();
    assert_eq!(path, served.path);

    let grid = queries::get_beatgrid(&conn, &d, served.track)
        .await
        .unwrap();
    assert!(!grid.is_empty(), "the captured track's beats");
    assert!((grid[0].bpm - 78.08).abs() < 0.01, "{}", grid[0].bpm);

    let preview = queries::get_waveform_preview(&conn, &d, served.track)
        .await
        .unwrap();
    assert_eq!(preview.len(), 400);

    let detailed = queries::get_waveform_detailed(&conn, &d, served.track)
        .await
        .unwrap();
    assert!(!detailed.is_empty());

    let missing = queries::get_metadata(&conn, &d, 0xdead_beef).await.unwrap();
    assert_eq!(
        missing.duration, 0.0,
        "an unknown track is an empty menu, not an error"
    );

    conn.close().await;
    tokio::task::spawn_blocking(move || served.link.stop())
        .await
        .unwrap();
}

// --- stems ------------------------------------------------------------------

/// A CDJ-2000NXS2 at 127.0.0.1, player 3: it says it is there every second
/// and a half, as one does, and hears what is sent to it.
#[cfg(target_os = "linux")]
struct Deck {
    socket: std::net::UdpSocket,
    stop: Arc<std::sync::atomic::AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

#[cfg(target_os = "linux")]
impl Deck {
    const NUMBER: u8 = 3;

    fn new() -> Self {
        let socket = std::net::UdpSocket::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
        socket.set_read_timeout(Some(std::time::Duration::from_millis(200))).unwrap();
        Self { socket, stop: Arc::default(), thread: None }
    }

    fn port(&self) -> u16 {
        self.socket.local_addr().unwrap().port()
    }

    fn join(&mut self, announce_port: u16) {
        let (socket, stop) = (self.socket.try_clone().unwrap(), Arc::clone(&self.stop));
        self.thread = Some(std::thread::spawn(move || {
            let mac = [0xc8, 0x3d, 0xfc, 0x03, 0x0d, 0x57];
            let localhost = std::net::Ipv4Addr::LOCALHOST;
            let packet = rbl_prolink::player_keep_alive("CDJ-2000NXS2", Self::NUMBER, mac, localhost, 2);
            while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                socket.send_to(&packet, (localhost, announce_port)).unwrap();
                std::thread::sleep(std::time::Duration::from_millis(500));
            }
        }));
    }

    /// The next packet of `kind`, and who sent it; the rest is dropped.
    fn hear(&self, kind: u8) -> (Vec<u8>, std::net::SocketAddr) {
        self.hear_where(|packet, _| rbl_prolink::packet_kind(packet) == Ok(kind))
    }

    fn hear_where(&self, wanted: impl Fn(&[u8], std::net::SocketAddr) -> bool) -> (Vec<u8>, std::net::SocketAddr) {
        let mut buffer = [0_u8; 2048];
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while std::time::Instant::now() < deadline {
            if let Ok((len, from)) = self.socket.recv_from(&mut buffer) {
                if wanted(&buffer[..len], from) {
                    return (buffer[..len].to_vec(), from);
                }
            }
        }
        panic!("the packet did not come");
    }
}

#[cfg(target_os = "linux")]
impl Drop for Deck {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            drop(thread.join());
        }
    }
}

#[cfg(target_os = "linux")]
fn until(what: &str, ready: impl Fn() -> bool) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(12);
    while !ready() {
        assert!(std::time::Instant::now() < deadline, "{what}");
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

/// A deck's status: the track it holds, whose it is, and what it is doing.
#[cfg(target_os = "linux")]
fn deck_status(device: u8, slot: u8, track: u32, play: u8) -> Vec<u8> {
    let mut packet = include_bytes!("fixtures/cdj-status-playing-ours.bin").to_vec();
    (packet[0x21], packet[0x24]) = (Deck::NUMBER, Deck::NUMBER);
    (packet[0x28], packet[0x29], packet[0x7b]) = (device, slot, play);
    packet[0x2c..0x30].copy_from_slice(&track.to_be_bytes());
    packet
}

/// Where the memory cues are in the cue list `db` gives for `track`, in the
/// order it gives them.
#[cfg(target_os = "linux")]
fn memory_cues(db: &mut Database, track: u32) -> Vec<u32> {
    let reply = db.request(kind::EXTENDED_CUES, numbers(&[CTX, track, 0])).unwrap();
    let Argument::Blob(entries) = &reply[0].arguments[3] else { panic!("{reply:?}") };
    let word = |at: usize| u32::from_le_bytes(entries[at..at + 4].try_into().unwrap());
    let (mut at, mut positions) = (0, Vec::new());
    while at < entries.len() {
        // An entry: its length, its hot cue slot, and at 12 its position.
        if entries[at + 4] == 0 {
            positions.push(word(at + 12));
        }
        at += word(at) as usize;
    }
    positions
}

/// What a deck asks before it uses a player's USB.
#[cfg(target_os = "linux")]
fn media_query(device: u8, slot: u8) -> Vec<u8> {
    let mut packet = rbl_prolink::MAGIC.to_vec();
    packet.push(0x05);
    let mut name = b"CDJ-2000NXS2".to_vec();
    name.resize(rbl_prolink::NAME_LEN, 0);
    packet.extend_from_slice(&name);
    packet.extend_from_slice(&[0x01, 0x00, Deck::NUMBER, 0x00, 0x0c, 127, 0, 0, 1]);
    packet.extend_from_slice(&[0, 0, 0, device, 0, 0, 0, slot]);
    packet
}

/// Stems over LINK, as a CDJ-2000NXS2 with the Stems mod goes through it:
/// the stem player appears at an address of its own with a USB in, the deck
/// asks for that USB and mounts it, and from then on a track with stems is
/// loaded off it, database, audio and stem files alike. Everything else
/// still comes from rekordbox. (127.0.0.2 needs no setting up on Linux.)
#[cfg(target_os = "linux")]
#[test]
fn a_track_with_stems_is_loaded_off_the_stem_player_and_the_rest_from_rekordbox() {
    use rbl_link::stem_address::Held;
    use rbl_link::{LinkState, StemSetup};
    use rbl_prolink::{load_track_command_from, REKORDBOX_NAME, SLOT_REKORDBOX, SLOT_USB};

    const LOAD_TRACK: u8 = 0x19;
    const STEM_AT: std::net::Ipv4Addr = std::net::Ipv4Addr::new(127, 0, 0, 2);

    let mut deck = Deck::new();
    let served = serve_on(Ports { player: deck.port(), ..Ports::EPHEMERAL });
    let (link, track) = (&served.link, served.track);
    deck.join(link.beacon_ports().0);
    until("the link did not come up", || link.link_state() == LinkState::Up { number: LINK_DEVICE_NUMBER });
    let from_rekordbox = |track| {
        load_track_command_from(REKORDBOX_NAME, LINK_DEVICE_NUMBER, Deck::NUMBER, LINK_DEVICE_NUMBER, SLOT_REKORDBOX, track)
    };
    let off_the_stem_player = |track| {
        load_track_command_from(REKORDBOX_NAME, LINK_DEVICE_NUMBER, Deck::NUMBER, 4, SLOT_USB, track)
    };

    // A bank with the stems of one track, as the stem maker leaves it.
    let bank = served._dir.path().join("link-stems");
    let stems = bank.join("CDJMODS/stems/b8fb4f752ae3befc");
    fs::create_dir_all(&stems).unwrap();
    fs::create_dir_all(bank.join("RBX")).unwrap();
    std::os::unix::fs::symlink(&served.path, bank.join(format!("RBX/{track}.mp3"))).unwrap();
    let index = format!(r#"{{"keyed_by":"rbxport-library","tracks":{{"{track}":{{"bundle":"b8fb4f752ae3befc"}}}}}}"#);
    fs::write(bank.join("CDJMODS/index.json"), &index).unwrap();
    let vocal: Vec<u8> = (0..70_000_u32).map(|i| (i % 251) as u8).collect();
    fs::write(stems.join("stems-sidecar-vocal.s16le.pgz"), &vocal).unwrap();

    link.attach_stems(&served.library, StemSetup { bank, address: Held::existing(STEM_AT), portmap: 0 }).unwrap();
    let stem = link.stem_servers().unwrap();
    assert_eq!((stem.address, stem.query.ip(), stem.portmap.ip()), (STEM_AT, STEM_AT.into(), STEM_AT.into()));
    until("the stem player did not join", || link.stem_player().is_some());
    assert_eq!(link.stem_player(), Some(4));
    assert!(link.snapshot().players.iter().all(|player| player.number == Deck::NUMBER), "it is no deck of ours to show");

    // It speaks from its own address: a player with a USB in.
    let (status, _) = deck.hear_where(|packet, from| rbl_prolink::packet_kind(packet) == Ok(0x0a) && from.ip() == STEM_AT);
    assert_eq!((status[0x21], status[0x6f]), (4, 0), "player 4, USB loaded");
    deck.socket.send_to(&media_query(4, SLOT_USB), (STEM_AT, link.beacon_ports().1)).unwrap();
    let (_, from) = deck.hear(0x06);
    assert_eq!(from.ip(), std::net::IpAddr::V4(STEM_AT), "asked there, answered from there");

    // rekordbox is mounted, the stem player's USB is not yet: no stems, but
    // the track loads.
    let (export, relative) = rbl_link::files::split(&served.path).unwrap();
    let mut main = mount(link.portmap_address(), &export).unwrap();
    assert!(link.snapshot().stem_ready.is_empty());
    link.load_track(Deck::NUMBER, track).unwrap();
    assert_eq!(deck.hear(LOAD_TRACK).0, from_rekordbox(track));

    // The stem player exports its USB and nothing else, rekordbox no USB.
    assert!(mount(stem.portmap, &export).is_err());
    assert!(mount(link.portmap_address(), rbl_link::files::STEM_EXPORT).is_err());
    let mut usb = mount(stem.portmap, rbl_link::files::STEM_EXPORT).unwrap();
    assert_eq!(link.snapshot().stem_ready, [std::net::Ipv4Addr::LOCALHOST]);
    link.load_track(Deck::NUMBER, track).unwrap();
    assert_eq!(deck.hear(LOAD_TRACK).0, off_the_stem_player(track));
    link.load_track(Deck::NUMBER, track + 1).unwrap();
    assert_eq!(deck.hear(LOAD_TRACK).0, from_rekordbox(track + 1), "a track without stems");

    // What the deck takes from rekordbox by its own browsing has no stems:
    // once it stands, it is sent again off the stem player.
    let (cued, loading, playing) = (0x06, 0x02, 0x03);
    let says = |device: u8, slot: u8, id: u32, play: u8| {
        for _ in 0..10 {
            let to = (std::net::Ipv4Addr::LOCALHOST, link.beacon_ports().1);
            deck.socket.send_to(&deck_status(device, slot, id, play), to).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    };
    says(0, 0, 0, 0);
    assert!(link.hand_over_stems().is_empty(), "nothing loaded");
    says(LINK_DEVICE_NUMBER, SLOT_REKORDBOX, track, cued);
    assert_eq!(link.hand_over_stems(), [(Deck::NUMBER, track)]);
    assert_eq!(deck.hear(LOAD_TRACK).0, off_the_stem_player(track));
    assert!(link.hand_over_stems().is_empty(), "once");
    // A deck that could not take it that way, and has rekordbox's once more.
    says(LINK_DEVICE_NUMBER, SLOT_REKORDBOX, track, loading);
    says(LINK_DEVICE_NUMBER, SLOT_REKORDBOX, track, cued);
    assert!(link.hand_over_stems().is_empty(), "not for ever");
    says(4, SLOT_USB, track, cued);
    assert!(link.hand_over_stems().is_empty(), "it has them");
    // One the deck has played is left as it is.
    says(LINK_DEVICE_NUMBER, SLOT_REKORDBOX, track, loading);
    says(LINK_DEVICE_NUMBER, SLOT_REKORDBOX, track, playing);
    says(LINK_DEVICE_NUMBER, SLOT_REKORDBOX, track, cued);
    assert!(link.hand_over_stems().is_empty(), "it has been played");
    // And so is one without stems, until they are made.
    says(LINK_DEVICE_NUMBER, SLOT_REKORDBOX, track + 1, cued);
    assert!(link.hand_over_stems().is_empty());
    let two = format!(r#"{{"keyed_by":"rbxport-library","tracks":{{"{track}":{{}},"{}":{{}}}}}}"#, track + 1);
    fs::write(served._dir.path().join("link-stems/CDJMODS/index.json"), &two).unwrap();
    assert_eq!(link.hand_over_stems(), [(Deck::NUMBER, track + 1)]);
    assert_eq!(deck.hear(LOAD_TRACK).0, off_the_stem_player(track + 1));

    // One the deck took off the stem player's USB before its stems were made:
    // it would not load it from there again, so it is given rekordbox's first,
    // and the stems once it has that in.
    let index_file = served._dir.path().join("link-stems/CDJMODS/index.json");
    fs::write(&index_file, &index).unwrap();
    says(LINK_DEVICE_NUMBER, SLOT_REKORDBOX, track + 2, cued);
    assert!(link.hand_over_stems().is_empty());
    says(4, SLOT_USB, track + 1, cued);
    assert!(link.hand_over_stems().is_empty(), "no stems yet");
    fs::write(&index_file, &two).unwrap();
    assert!(link.hand_over_stems().is_empty());
    assert_eq!(deck.hear(LOAD_TRACK).0, from_rekordbox(track + 1));
    assert!(link.hand_over_stems().is_empty(), "once");
    says(LINK_DEVICE_NUMBER, SLOT_REKORDBOX, track + 1, cued);
    assert_eq!(link.hand_over_stems(), [(Deck::NUMBER, track + 1)]);
    assert_eq!(deck.hear(LOAD_TRACK).0, off_the_stem_player(track + 1));
    says(4, SLOT_USB, track + 1, cued);
    assert!(link.hand_over_stems().is_empty(), "it has them");

    // Dropped on the deck again, such a track goes the same way: here the deck
    // has played it, so it was left alone until asked for.
    fs::write(&index_file, &index).unwrap();
    says(LINK_DEVICE_NUMBER, SLOT_REKORDBOX, track + 2, cued);
    assert!(link.hand_over_stems().is_empty());
    says(4, SLOT_USB, track + 1, cued);
    assert!(link.hand_over_stems().is_empty());
    says(4, SLOT_USB, track + 1, playing);
    says(4, SLOT_USB, track + 1, cued);
    fs::write(&index_file, &two).unwrap();
    assert!(link.hand_over_stems().is_empty(), "it has been played");
    link.load_track(Deck::NUMBER, track + 1).unwrap();
    assert_eq!(deck.hear(LOAD_TRACK).0, from_rekordbox(track + 1));
    says(LINK_DEVICE_NUMBER, SLOT_REKORDBOX, track + 1, cued);
    assert_eq!(link.hand_over_stems(), [(Deck::NUMBER, track + 1)]);
    assert_eq!(deck.hear(LOAD_TRACK).0, off_the_stem_player(track + 1));
    fs::write(&index_file, &index).unwrap();

    // A deck still busy with the track it holds acknowledges the command and
    // does nothing: it shows no new load. That is sent again once it is plain
    // that nothing is coming, and a load the deck makes of its own a good while
    // after is offered from the start.
    let three = format!(r#"{{"keyed_by":"rbxport-library","tracks":{{"{}":{{}}}}}}"#, track + 3);
    fs::write(&index_file, &three).unwrap();
    says(LINK_DEVICE_NUMBER, SLOT_REKORDBOX, track + 3, loading);
    says(LINK_DEVICE_NUMBER, SLOT_REKORDBOX, track + 3, cued);
    assert_eq!(link.hand_over_stems(), [(Deck::NUMBER, track + 3)]);
    assert_eq!(deck.hear(LOAD_TRACK).0, off_the_stem_player(track + 3));
    says(LINK_DEVICE_NUMBER, SLOT_REKORDBOX, track + 3, cued);
    assert!(link.hand_over_stems().is_empty(), "it may still be on its way");
    says(LINK_DEVICE_NUMBER, SLOT_REKORDBOX, track + 3, cued);
    assert_eq!(link.hand_over_stems(), [(Deck::NUMBER, track + 3)], "it showed nothing of it");
    assert_eq!(deck.hear(LOAD_TRACK).0, off_the_stem_player(track + 3));
    says(LINK_DEVICE_NUMBER, SLOT_REKORDBOX, track + 3, cued);
    says(LINK_DEVICE_NUMBER, SLOT_REKORDBOX, track + 3, cued);
    std::thread::sleep(std::time::Duration::from_millis(300));
    says(LINK_DEVICE_NUMBER, SLOT_REKORDBOX, track + 3, loading);
    says(LINK_DEVICE_NUMBER, SLOT_REKORDBOX, track + 3, cued);
    assert_eq!(link.hand_over_stems(), [(Deck::NUMBER, track + 3)], "its own load, offered from the start");
    assert_eq!(deck.hear(LOAD_TRACK).0, off_the_stem_player(track + 3));
    says(4, SLOT_USB, track + 3, cued);
    assert!(link.hand_over_stems().is_empty(), "it has them");
    fs::write(&index_file, &index).unwrap();

    // One the deck has been moved in is sent once it rests, and is to stand
    // where it did: the stem player's database gives the deck a memory cue at
    // that beat, which it loads to with AUTO CUE on MEMORY.
    let paused = 0x05;
    let stands = |device: u8, slot: u8, play: u8, beat: u32, for_ms: u64| {
        let to = (std::net::Ipv4Addr::LOCALHOST, link.beacon_ports().1);
        let mut packet = deck_status(device, slot, track, play);
        packet[0xa0..0xa4].copy_from_slice(&beat.to_be_bytes());
        for _ in 0..for_ms / 100 {
            deck.socket.send_to(&packet, to).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    };
    let beat_nine = rbl_anlz::parse(DAT).unwrap().beat_grid().unwrap()[8].time_ms;
    let port = database_port(stem.query).unwrap();
    let mut stem_db = Database::connect((STEM_AT, port).into(), Deck::NUMBER).unwrap();
    let own = memory_cues(&mut stem_db, track);
    says(LINK_DEVICE_NUMBER, SLOT_REKORDBOX, track, loading);
    stands(LINK_DEVICE_NUMBER, SLOT_REKORDBOX, cued, 1, 1000);
    stands(LINK_DEVICE_NUMBER, SLOT_REKORDBOX, paused, 9, 1000);
    assert!(link.hand_over_stems().is_empty(), "the place is still being looked for");
    stands(LINK_DEVICE_NUMBER, SLOT_REKORDBOX, paused, 9, 4500);
    assert_eq!(link.hand_over_stems(), [(Deck::NUMBER, track)]);
    assert_eq!(deck.hear(LOAD_TRACK).0, off_the_stem_player(track));
    let mut expected = vec![beat_nine];
    expected.extend(own.iter().copied().filter(|at| *at > beat_nine));
    assert_eq!(memory_cues(&mut stem_db, track), expected);
    stands(4, SLOT_USB, loading, 9, 200);
    stands(4, SLOT_USB, cued, 9, 3300);
    assert!(link.hand_over_stems().is_empty());
    assert_eq!(memory_cues(&mut stem_db, track), own, "the track's own again, once it is in");

    // A deck whose AUTO CUE is not on MEMORY starts at the beginning instead:
    // from then on it is left alone when it has been moved in.
    says(LINK_DEVICE_NUMBER, SLOT_REKORDBOX, track, loading);
    stands(LINK_DEVICE_NUMBER, SLOT_REKORDBOX, cued, 1, 1000);
    stands(LINK_DEVICE_NUMBER, SLOT_REKORDBOX, paused, 9, 5500);
    assert_eq!(link.hand_over_stems(), [(Deck::NUMBER, track)]);
    assert_eq!(deck.hear(LOAD_TRACK).0, off_the_stem_player(track));
    stands(4, SLOT_USB, loading, 1, 200);
    stands(4, SLOT_USB, cued, 1, 3300);
    assert!(link.hand_over_stems().is_empty());
    says(LINK_DEVICE_NUMBER, SLOT_REKORDBOX, track, loading);
    stands(LINK_DEVICE_NUMBER, SLOT_REKORDBOX, cued, 1, 1000);
    stands(LINK_DEVICE_NUMBER, SLOT_REKORDBOX, paused, 9, 5500);
    assert!(link.hand_over_stems().is_empty(), "this deck does not go back");

    // The deck asks the stem player's own database, which names the track
    // by its place on the USB; there the audio is, and the stems beside it.
    let port = database_port(stem.query).unwrap();
    let mut db = Database::connect((STEM_AT, port).into(), Deck::NUMBER).unwrap();
    let info = browse(&mut db, kind::TRACK_INFO, &[CTX, track]);
    assert_eq!(info[4][3], Argument::String(format!("/RBX/{track}.mp3")));
    assert_eq!(usb.read_file(&format!("RBX/{track}.mp3")).unwrap(), served.audio);
    assert_eq!(usb.read_file("CDJMODS/index.json").unwrap(), index.as_bytes());
    assert_eq!(usb.read_file("CDJMODS/stems/b8fb4f752ae3befc/stems-sidecar-vocal.s16le.pgz").unwrap(), vocal);

    // rekordbox's side of it is as it always was.
    let port = database_port(link.query_address()).unwrap();
    let mut db = Database::connect((std::net::Ipv4Addr::LOCALHOST, port).into(), Deck::NUMBER).unwrap();
    let info = browse(&mut db, kind::TRACK_INFO, &[CTX, track]);
    assert_eq!(info[4][3], Argument::String(served.path.clone()));
    assert_eq!(main.read_file(&relative).unwrap(), served.audio);

    let Served { link, _dir, .. } = served;
    link.stop();
    assert!(database_port(stem.query).is_err(), "the stem player went with the link");
}

/// A deck that is busy answers a load command that it did not take (`1a` with
/// `[n, 0, 0, 0]`) and does nothing [OBS, 2026-12-19, CDJ-2000NXS2 1.87]: two
/// of the first loads asked by hand after LINK was started went so. It is
/// asked again a moment later, until it takes it.
#[cfg(target_os = "linux")]
#[test]
fn a_load_a_deck_does_not_take_is_asked_again() {
    use rbl_link::LinkState;
    use rbl_prolink::{load_track_command_from, load_track_response, REKORDBOX_NAME, SLOT_REKORDBOX};

    const LOAD_TRACK: u8 = 0x19;

    let mut deck = Deck::new();
    let served = serve_on(Ports { player: deck.port(), ..Ports::EPHEMERAL });
    let (link, track) = (&served.link, served.track);
    deck.join(link.beacon_ports().0);
    until("the link did not come up", || link.link_state() == LinkState::Up { number: LINK_DEVICE_NUMBER });
    let (export, _) = rbl_link::files::split(&served.path).unwrap();
    let _main = mount(link.portmap_address(), &export).unwrap();
    let from_rekordbox = |track| {
        load_track_command_from(REKORDBOX_NAME, LINK_DEVICE_NUMBER, Deck::NUMBER, LINK_DEVICE_NUMBER, SLOT_REKORDBOX, track)
    };
    let to = (std::net::Ipv4Addr::LOCALHOST, link.beacon_ports().1);
    let (declines, takes) = ([Deck::NUMBER, 0, 0, 0], [Deck::NUMBER, 1, 0, 0]);
    let answers = |fields: [u8; 4]| {
        deck.socket.send_to(&load_track_response("CDJ-2000NXS2", Deck::NUMBER, fields), to).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(100));
    };
    // What the deck shows of what it holds, as the status packets say it.
    let (loading, cued) = (0x02, 0x06);
    let shows = |device: u8, slot: u8, id: u32, play: u8| {
        for _ in 0..3 {
            deck.socket.send_to(&deck_status(device, slot, id, play), to).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    };
    // Nothing more is sent to the deck for a while.
    let nothing_more_for = |ms: u64| {
        let end = std::time::Instant::now() + std::time::Duration::from_millis(ms);
        let mut buffer = [0_u8; 2048];
        while std::time::Instant::now() < end {
            assert!(link.retry_declined_loads().is_empty(), "asked again");
            if let Ok((length, _)) = deck.socket.recv_from(&mut buffer) {
                assert_ne!(rbl_prolink::packet_kind(&buffer[..length]), Ok(LOAD_TRACK), "asked again");
            }
        }
    };
    let asked_again = || {
        let again = std::cell::RefCell::new(Vec::new());
        until("the deck was not asked again", || {
            *again.borrow_mut() = link.retry_declined_loads();
            !again.borrow().is_empty()
        });
        again.into_inner()
    };

    // The deck says it did not take it: it is given a moment, and then sent
    // the same command again.
    link.load_track(Deck::NUMBER, track).unwrap();
    assert_eq!(deck.hear(LOAD_TRACK).0, from_rekordbox(track));
    answers(declines);
    let declined = std::time::Instant::now();
    std::thread::sleep(std::time::Duration::from_millis(500));
    assert!(link.retry_declined_loads().is_empty(), "the deck is given a moment");
    assert_eq!(asked_again(), [(Deck::NUMBER, track)]);
    assert!(declined.elapsed() >= std::time::Duration::from_millis(1400), "{:?}", declined.elapsed());
    assert_eq!(deck.hear(LOAD_TRACK).0, from_rekordbox(track));
    // It takes that one: nothing more goes out.
    answers(takes);
    nothing_more_for(2300);

    // What is asked next is what is asked again, not what was asked before.
    link.load_track(Deck::NUMBER, track + 1).unwrap();
    assert_eq!(deck.hear(LOAD_TRACK).0, from_rekordbox(track + 1));
    answers(declines);
    link.load_track(Deck::NUMBER, track + 2).unwrap();
    assert_eq!(deck.hear(LOAD_TRACK).0, from_rekordbox(track + 2));
    answers(declines);
    assert_eq!(asked_again(), [(Deck::NUMBER, track + 2)]);
    assert_eq!(deck.hear(LOAD_TRACK).0, from_rekordbox(track + 2));
    answers(takes);
    nothing_more_for(500);

    // A deck that shows a load meanwhile is not asked again: it took the
    // command after all, or it was given a load at the deck.
    shows(0, 0, 0, 0);
    link.load_track(Deck::NUMBER, track).unwrap();
    assert_eq!(deck.hear(LOAD_TRACK).0, from_rekordbox(track));
    answers(declines);
    shows(LINK_DEVICE_NUMBER, SLOT_REKORDBOX, track + 1, loading);
    shows(LINK_DEVICE_NUMBER, SLOT_REKORDBOX, track + 1, cued);
    nothing_more_for(2300);

    let Served { link, _dir, .. } = served;
    link.stop();
}

/// A load asked of a deck that has not mounted the library yet [OBS,
/// 2026-12-19, CDJ-2000NXS2 1.87: the first loads asked after LINK was started
/// were refused with an error three times] is not an error: it waits for the
/// mount and goes out then, as it was asked. A later ask takes its place.
#[cfg(target_os = "linux")]
#[test]
fn a_load_asked_before_the_deck_has_mounted_the_library_waits_for_it() {
    use rbl_link::LinkState;
    use rbl_prolink::{load_track_command_from, REKORDBOX_NAME, SLOT_REKORDBOX};

    const LOAD_TRACK: u8 = 0x19;

    let mut deck = Deck::new();
    let served = serve_on(Ports { player: deck.port(), ..Ports::EPHEMERAL });
    let (link, track) = (&served.link, served.track);
    deck.join(link.beacon_ports().0);
    until("the link did not come up", || link.link_state() == LinkState::Up { number: LINK_DEVICE_NUMBER });
    let from_rekordbox = |track| {
        load_track_command_from(REKORDBOX_NAME, LINK_DEVICE_NUMBER, Deck::NUMBER, LINK_DEVICE_NUMBER, SLOT_REKORDBOX, track)
    };

    // Nothing is mounted: the ask is taken, and nothing goes out.
    link.load_track(Deck::NUMBER, track).unwrap();
    link.load_track(Deck::NUMBER, track + 1).unwrap();
    assert!(link.send_waiting_loads().is_empty(), "the deck has not mounted the library");
    let end = std::time::Instant::now() + std::time::Duration::from_millis(600);
    let mut buffer = [0_u8; 2048];
    while std::time::Instant::now() < end {
        if let Ok((length, _)) = deck.socket.recv_from(&mut buffer) {
            assert_ne!(rbl_prolink::packet_kind(&buffer[..length]), Ok(LOAD_TRACK), "sent before the mount");
        }
    }

    // Once the deck has mounted the library, the load goes out: the last one
    // asked, once.
    let (export, _) = rbl_link::files::split(&served.path).unwrap();
    let _main = mount(link.portmap_address(), &export).unwrap();
    let sent = std::cell::RefCell::new(Vec::new());
    until("the load that waited was not sent", || {
        *sent.borrow_mut() = link.send_waiting_loads();
        !sent.borrow().is_empty()
    });
    assert_eq!(sent.into_inner(), [(Deck::NUMBER, track + 1)]);
    assert_eq!(deck.hear(LOAD_TRACK).0, from_rekordbox(track + 1));
    assert!(link.send_waiting_loads().is_empty(), "sent once");

    let Served { link, _dir, .. } = served;
    link.stop();
}
