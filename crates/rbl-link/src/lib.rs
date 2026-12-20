//! Link export: the library served to players over Pro DJ Link, the way
//! rekordbox serves it.
//!
//! Three servers and a beacon, all measured against rekordbox 7.2.11 and a
//! CDJ-3000 (`docs/pre-release/design-notes/link-export-capture.md`) and
//! built to rekordbox's own join and file service as read out of its
//! binary (`docs/pre-release/rekordbox/link-export-internals.md`): the
//! join and the keep-alive and status packets that put us on the network
//! as `rekordbox` (`join`, `beacon`), the database server a player browses
//! (`rbl-dbserver`, fed by `catalog`), and the NFS server it reads the
//! audio file from (`rbl-nfs`, fed by `files`). `blobs` builds the
//! analysis replies out of the ANLZ files. [`LinkExport::start`] binds all
//! of it; nothing is announced or served until the join hears a player and
//! settles a number; dropping it unbinds.
//!
//! The player's side of the protocol comes from
//! [alphatheta-connect](https://github.com/chrisle/alphatheta-connect-rs):
//! interface discovery, and the status packet that says what a player has
//! loaded. Its remote-database and NFS clients are what the integration
//! tests browse this server with — an implementation that was written
//! against real players, not against this crate.

pub mod beacon;
mod interface_mode;
pub mod blobs;
pub mod catalog;
pub mod files;
pub mod join;
pub mod stem_address;
pub mod watch;

use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, Ipv4Addr};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rbl_dbserver::session::CatalogHandler;
use rbl_index::Library;

pub use beacon::{LinkState, Player, StemAddress, StemPlayer};
pub use catalog::{IndexCatalog, KeyNotation, KeyOrder, Played, Source};
pub use rbl_dbserver::catalog::{ArtistRole, Edit, HotCueColour, PlayerCue, RootCategory, Sort, TrackColumn};
pub use rbl_prolink::DeviceType;
pub use watch::Watcher;

/// Reports a generic unsupported database request from a player. Arguments are
/// transaction ID, request kind, and player number.
pub type UnsupportedCommandReporter = Arc<dyn Fn(u32, u16, u8) + Send + Sync>;

/// The ports rekordbox uses, which a player expects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ports {
    pub announce: u16,
    pub status: u16,
    /// The port-query service. Fixed: a player asks here first.
    pub query: u16,
    /// The database server. rekordbox picks an ephemeral one per session.
    pub database: u16,
    /// rekordbox's portmap: 50111, not the privileged 111.
    pub portmap: u16,
    /// mountd; ephemeral on rekordbox.
    pub mount: u16,
    pub nfs: u16,
    /// Where the players listen, for what is sent to them.
    pub player: u16,
}

impl Ports {
    /// rekordbox's own.
    pub const REKORDBOX: Self = Self {
        announce: rbl_prolink::PORT_ANNOUNCE,
        status: rbl_prolink::PORT_STATUS,
        query: rbl_dbserver::PORT_QUERY,
        database: 0,
        portmap: rbl_nfs::REKORDBOX_PORTMAP_PORT,
        mount: 0,
        nfs: rbl_nfs::NFS_PORT,
        player: rbl_prolink::PORT_STATUS,
    };

    /// Every port of ours ephemeral, for tests on loopback.
    pub const EPHEMERAL: Self = Self {
        announce: 0,
        status: 0,
        query: 0,
        database: 0,
        portmap: 0,
        mount: 0,
        nfs: 0,
        player: rbl_prolink::PORT_STATUS,
    };
}

/// A network interface link export can run on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Interface {
    /// The OS name: `en0`, `Ethernet 2`.
    pub name: String,
    pub address: Ipv4Addr,
    pub netmask: Ipv4Addr,
    pub mac: [u8; 6],
}

impl Interface {
    /// The subnet's directed broadcast, which is where the beacons go.
    pub fn broadcast(&self) -> Ipv4Addr {
        Ipv4Addr::from(u32::from(self.address) | !u32::from(self.netmask))
    }

    /// Loopback, for tests: no MAC, no other hosts.
    pub fn loopback() -> Self {
        Self {
            name: "lo0".to_owned(),
            address: Ipv4Addr::LOCALHOST,
            netmask: Ipv4Addr::new(255, 0, 0, 0),
            mac: [0; 6],
        }
    }
}

/// The interface the OS would send to `peer` from, out of `interfaces`:
/// with two interfaces on the players' subnet, the one its routing table
/// prefers for them. `None` when no route reaches `peer` or the address it
/// picks is none of theirs.
///
/// Asked of a socket, which connecting tells the local address it would
/// use; connecting a UDP socket sends nothing.
pub fn interface_toward(interfaces: &[Interface], peer: Ipv4Addr) -> Option<Interface> {
    let socket = std::net::UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    socket.connect((peer, rbl_prolink::PORT_STATUS)).ok()?;
    let IpAddr::V4(local) = socket.local_addr().ok()?.ip() else {
        return None;
    };
    interfaces.iter().find(|i| i.address == local).cloned()
}

/// The interfaces a link network could be on: every IPv4 one that is not
/// loopback, in the order the OS lists them.
pub fn interfaces() -> Vec<Interface> {
    link_candidates(alphatheta_connect::utils::network_interfaces())
}

/// Which of the discovered adapters a link network could be on: everything
/// but loopback. Link-local (169.254.x.x) addresses stay: that is where a
/// player's USB LINK adapter sits when nothing hands it a lease.
fn link_candidates(found: Vec<alphatheta_connect::utils::InterfaceInfo>) -> Vec<Interface> {
    stem_address::without_extras(found)
        .into_iter()
        .filter(|i| !i.internal)
        .map(|i| Interface {
            name: i.name,
            address: i.address,
            netmask: i.netmask,
            mac: i.mac,
        })
        .collect()
}

#[derive(Debug, thiserror::Error)]
pub enum LinkError {
    #[error("{0}")]
    Bind(String),
    #[error("the library has not loaded")]
    NoLibrary,
}

/// What the app shows about a running link session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub interface: Interface,
    pub database_port: u16,
    pub players: Vec<Player>,
    /// Our tempo-master state: whether we are master and at what BPM.
    pub master: beacon::MasterState,
    /// Where the join is: waiting for a player, probing, up as a number,
    /// or down and why.
    pub link: LinkState,
    /// The players that have mounted the library, by address: the ones a
    /// track can be sent to.
    pub mounted: Vec<Ipv4Addr>,
    /// The stem player's number, while it is on the link.
    pub stem_player: Option<u8>,
    /// The players a track that has stems is sent to with them, by address.
    pub stem_ready: Vec<Ipv4Addr>,
}

/// A running link export: the beacon and both servers, bound.
pub struct LinkExport {
    interface: Interface,
    ports: Ports,
    source: Arc<dyn Source>,
    beacon: beacon::Beacon,
    database: rbl_dbserver::net::Bound,
    files: rbl_nfs::net::Bound,
    catalog: Arc<IndexCatalog>,
    /// The stem player's side, once it is attached.
    stem: parking_lot::Mutex<Option<StemSide>>,
    /// Per player number, the load [`LinkExport::hand_over_stems`] looked at
    /// last.
    offers: parking_lot::Mutex<HashMap<u8, Offer>>,
    /// Players that did not go back to where their track stood when it was
    /// loaded again: their `AUTO CUE` level is not `MEMORY`. A track moved in
    /// is left alone on them for as long as they stay on the link.
    loses_place: parking_lot::Mutex<HashSet<u8>>,
    /// Per player number, the load someone last asked of it, until the player
    /// has taken it ([`LinkExport::retry_declined_loads`]).
    asked: parking_lot::Mutex<HashMap<u8, Asked>>,
    /// Per player number, the load someone asked of a player that had not
    /// mounted the library yet, until it has ([`LinkExport::send_waiting_loads`]).
    waiting: parking_lot::Mutex<HashMap<u8, Waiting>>,
}

/// A load someone asked of a player, kept for as long as the player may have
/// to be asked again.
#[derive(Debug, Clone, Copy)]
struct Asked {
    track: u32,
    /// It went off the stem player's USB, not from `rekordbox`.
    stem: bool,
    /// When the first command went out, and when the last one did, and how
    /// many have.
    first_sent_at: std::time::Instant,
    sent_at: std::time::Instant,
    sends: u8,
}

/// A load someone asked of a player that had not mounted the library yet: it
/// is sent once the player has, as it was asked.
#[derive(Debug, Clone, Copy)]
struct Waiting {
    track: u32,
    /// When it was asked.
    since: std::time::Instant,
}

/// What [`LinkExport::hand_over_stems`] keeps of one player, for the track it
/// holds. A player that takes a load it is sent and falls back to what it had
/// is not sent it again; one that shows nothing of it is sent it a few times
/// more ([`TAKES_BY`], [`SENDS`]).
#[derive(Debug, Default, Clone, Copy)]
#[allow(clippy::struct_excessive_bools, reason = "independent things done with one player's track")]
struct Offer {
    track: u32,
    /// The load looked at last.
    load: u64,
    /// That load came with its stems.
    has_them: bool,
    /// Sent `rekordbox`'s, to have it from somewhere else than the stem
    /// player's USB.
    put_back: bool,
    /// Sent off the stem player's USB.
    sent: bool,
    /// The beat the player is to stand at again, when its track had been
    /// moved in before it was sent.
    stand_at: Option<u32>,
    /// Sent a load that it has not shown yet.
    awaited: bool,
    /// The load the last command was sent for (the one the player held then),
    /// when it was sent, and how many times it has been sent for that load.
    sent_for: u64,
    sent_at: Option<std::time::Instant>,
    sends: u8,
    /// Why the track is left alone, for this load, has been logged.
    noted: bool,
}

/// How long a load is in before a player not standing where it was sent back
/// to is taken not to go back.
const BACK_BY: std::time::Duration = std::time::Duration::from_secs(3);

/// How long a player is given to show a load it was sent. [OBS, 2026-12-18,
/// CDJ-2000NXS2 1.87] One that takes it shows the new load within a tenth of
/// a second (and then asks the source's database for the track: thirty to
/// fifty requests); one that does not take it says `1a` with `[n, 0, 0, 0]`
/// where a taking one says `[n, 1, 0, 0]`, and does nothing at all. The three
/// seen on 2026-12-18 were each sent while the deck was asking for the
/// track's waveform and beat grid, 0.6 to 0.8 s after its last request for
/// them.
const TAKES_BY: std::time::Duration = std::time::Duration::from_secs(2);

/// How many times a load is sent for one load a player holds, before it is
/// left as it is.
const SENDS: u8 = 4;

/// How long a player has to answer a load command: one answers within a few
/// milliseconds ([`rbl_prolink::load_track_command_from`]).
const ANSWERS_BY: std::time::Duration = std::time::Duration::from_secs(2);

/// How long after a player said it did not take a load it is asked again.
/// [OBS, 2026-12-18 and 19, CDJ-2000NXS2 1.87] One that does not is busy: the
/// two of the first loads asked after LINK was started were each taken by the
/// next, five to nine seconds later. How long a busy spell lasts is not known.
const ASK_AGAIN_AFTER: std::time::Duration = std::time::Duration::from_millis(1500);

/// How many times a load someone asks for is sent to a player that does not
/// take it, the first included, when the player is playing: a load is not to
/// land on a deck at the moment its track stops.
const ASKS: u8 = 4;

/// How long a load someone asks for goes on being asked of a player that is
/// not playing, once it has been sent [`ASKS`] times. [OBS, 2026-12-17 to 20,
/// CDJ-2000NXS2 1.87] Of 141 load commands 28 were declined, and nearly all
/// of those in one of two moments: within about 25 seconds after a deck
/// (re)joined the link, in runs of up to eight, and about a second after a
/// deck reached `Cued`. The loads asked of a deck that had joined were taken
/// 27 to 38 seconds after it had, so the six seconds of [`ASKS`] left three
/// loads in four days dropped (2026-12-19 05:27, 11:16 and 2026-12-20
/// 10:29), each taken by the next ask a half minute on.
const ASK_FOR: std::time::Duration = std::time::Duration::from_secs(45);

/// How long after a decline a player is asked again once it has been asked
/// [`ASKS`] times and goes on being asked ([`ASK_FOR`]).
const ASK_AGAIN_LATER: std::time::Duration = std::time::Duration::from_secs(3);

/// How long a load asked of a player that has not mounted the library waits
/// for it to. [OBS, 2026-12-19, CDJ-2000NXS2 1.87] A deck mounts the export
/// 6 to 9 seconds after it joins the link, and 20 to 60 seconds in all went
/// by before the first load was asked of the decks that did (the errors of
/// 2026-12-19 03:15, 05:27 and 11:16 were such loads).
const WAIT_FOR_MOUNT: std::time::Duration = std::time::Duration::from_secs(60);

/// What is to be done about a load someone asked of a player.
#[derive(Debug, PartialEq, Eq)]
enum Ask {
    /// Nothing yet.
    Wait,
    /// It was taken, or it is not to be asked again.
    Done,
    /// Send it once more.
    Again,
    /// It has been sent as often as it is to be.
    GiveUp,
}

/// What to do about `asked`, given what the player last `reply`ed and whether
/// it has `shown` a load since the command went out. A load shown since is
/// the command taken, whatever the player said of it, or one of its own: in
/// either case it is not to be taken over. A player that is not playing
/// (`idle`) goes on being asked past the [`ASKS`] ([`ASK_FOR`]).
fn next_ask(asked: &Asked, reply: Option<beacon::LoadReply>, shown: bool, idle: bool, now: std::time::Instant) -> Ask {
    if shown {
        return Ask::Done;
    }
    // An answer from before the last command is not an answer to it.
    let Some(reply) = reply.filter(|reply| reply.at >= asked.sent_at) else {
        // A player that does not answer is not asked again: what it did not hear is not known.
        return if now.saturating_duration_since(asked.sent_at) < ANSWERS_BY { Ask::Wait } else { Ask::Done };
    };
    let later = asked.sends >= ASKS;
    if !reply.declined {
        Ask::Done
    } else if later && !(idle && now.saturating_duration_since(asked.first_sent_at) < ASK_FOR) {
        Ask::GiveUp
    } else if now.saturating_duration_since(reply.at) < if later { ASK_AGAIN_LATER } else { ASK_AGAIN_AFTER } {
        Ask::Wait
    } else {
        Ask::Again
    }
}

/// What is to be done about a load that waits for its player to mount the
/// library.
#[derive(Debug, PartialEq, Eq)]
enum Wait {
    /// Not yet.
    Keep,
    /// The player has mounted it: send the load.
    Send,
    /// It waited as long as it is to.
    Drop,
}

fn next_wait(waiting: &Waiting, mounted: bool, now: std::time::Instant) -> Wait {
    if mounted {
        Wait::Send
    } else if now.saturating_duration_since(waiting.since) >= WAIT_FOR_MOUNT {
        Wait::Drop
    } else {
        Wait::Keep
    }
}

/// The port a deck asks a player's portmap on: the privileged one, where
/// rekordbox's is 50111. [OBS static, CDJ-2000NXS2 1.87] A deck picks by the
/// devices at the address: 50111 with a rekordbox (17 to 24, 41 to 48)
/// among them, 111 otherwise.
pub const PLAYER_PORTMAP_PORT: u16 = 111;

/// What the stem player ([`StemPlayer`]) needs beside the link it joins.
#[derive(Debug)]
pub struct StemSetup {
    /// The folder the stem maker keeps for the link: `RBX/` and `CDJMODS/`.
    pub bank: PathBuf,
    /// Its address, another one of the link's adapter than ours; given back
    /// when the link stops.
    pub address: stem_address::Held,
    /// Its portmap port: [`PLAYER_PORTMAP_PORT`] on the link, `0` for a test.
    pub portmap: u16,
}

/// Whether the stem player's portmap port can be had here at all: on most
/// systems a port this low is kept from ordinary programs until the system
/// is told otherwise. Asked before the adapter is given an address for
/// nothing.
pub fn stem_port_free() -> Result<(), LinkError> {
    match std::net::UdpSocket::bind((Ipv4Addr::LOCALHOST, PLAYER_PORTMAP_PORT)) {
        Ok(_) => Ok(()),
        Err(error) => Err(LinkError::Bind(explain_stem(&error, "UDP", PLAYER_PORTMAP_PORT, Ipv4Addr::LOCALHOST))),
    }
}

/// The stem player's servers: the library's database again, answering as
/// that player and naming each track by its place on its USB, and a file
/// server exporting that USB.
struct StemSide {
    bank: PathBuf,
    address: stem_address::Held,
    database: rbl_dbserver::net::Bound,
    files: rbl_nfs::net::Bound,
}

/// Where the stem player can be reached, once it is attached.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StemServers {
    pub address: Ipv4Addr,
    pub query: std::net::SocketAddr,
    pub portmap: std::net::SocketAddr,
}

/// The tracks a stem bank holds stems for, by the id a player knows them by:
/// the keys of `tracks` in its `CDJMODS/index.json`, which is the index the
/// Stems firmware mod reads. None for a bank with no index, or one that
/// cannot be read.
pub fn stem_bank_tracks(bank: &Path) -> std::collections::BTreeSet<u32> {
    let index = bank.join(files::STEM_MODS).join("index.json");
    let Ok(bytes) = std::fs::read(&index) else { return std::collections::BTreeSet::new() };
    match serde_json::from_slice::<serde_json::Value>(&bytes) {
        Ok(value) => value
            .get("tracks")
            .and_then(serde_json::Value::as_object)
            .map(|tracks| tracks.keys().filter_map(|id| id.parse().ok()).collect())
            .unwrap_or_default(),
        Err(error) => {
            tracing::warn!(index = %index.display(), %error, "the stem bank's index could not be read");
            std::collections::BTreeSet::new()
        }
    }
}

/// Whether a player of this model takes stems off the stem player: the one
/// the route was measured on, a CDJ-2000NXS2 with the Stems firmware mod.
/// Every other player is sent the track as rekordbox sends it.
pub fn takes_stems(model: &str) -> bool {
    model.contains("NXS2")
}

struct Facts {
    source: Arc<dyn Source>,
}

impl beacon::LibraryFacts for Facts {
    fn track_count(&self) -> u16 {
        self.source
            .library()
            .map_or(0, |l| u16::try_from(l.len()).unwrap_or(u16::MAX))
    }
    fn playlist_count(&self) -> u16 {
        self.source.library().map_or(0, |l| {
            u16::try_from(l.playlists().len()).unwrap_or(u16::MAX)
        })
    }
    fn device_settings(&self) -> rbl_prolink::DeviceSettings {
        self.source.device_settings()
    }
    fn track_loaded(&self, track: u32) {
        self.source.track_loaded(track);
    }
}

impl LinkExport {
    /// Binds every port and starts serving `source`'s library on `interface`.
    ///
    /// The database and file servers listen only on the selected interface.
    /// LINK discovery still binds on every address and is interface-pinned,
    /// because macOS and Linux do not deliver broadcasts to a socket bound
    /// directly to one address.
    pub fn start(
        source: Arc<dyn Source>,
        interface: Interface,
        ports: Ports,
    ) -> Result<Self, LinkError> {
        Self::start_with_unsupported_command_reporter(source, interface, ports, None, Played::default())
    }

    /// Starts Link Export and optionally observes generic unsupported database
    /// requests without making the protocol layer depend on telemetry.
    /// Players are told only this session's played tracks; every mark it
    /// sets or clears is copied into `colour`, which the caller keeps so the
    /// window's colouring outlives the session as rekordbox's does.
    ///
    /// Stems go over LINK once the stem player is attached
    /// ([`LinkExport::attach_stems`]).
    pub fn start_with_unsupported_command_reporter(
        source: Arc<dyn Source>,
        interface: Interface,
        ports: Ports,
        unsupported_command_reporter: Option<UnsupportedCommandReporter>,
        colour: Played,
    ) -> Result<Self, LinkError> {
        let library = source.library().ok_or(LinkError::NoLibrary)?;
        let catalog = Arc::new(IndexCatalog::new(Arc::clone(&source), Played::default()).with_colour(colour));

        // Bound first, as rekordbox binds its link stack at launch; but the
        // beacon's join decides when they serve. Its device number, `0`
        // until settled, is what the database server answers with and what
        // opens the port query and the export list to players — rekordbox
        // adds its exports and starts its database server on link-up.
        let beacon = beacon::Beacon::start(
            beacon::BeaconConfig {
                interface: (!interface.address.is_loopback()).then(|| interface.name.clone()),
                address: interface.address,
                netmask: interface.netmask,
                broadcast: interface.broadcast(),
                mac: interface.mac,
                mode: interface_mode::selected(interface.mac),
                announce_port: ports.announce,
                status_port: ports.status,
                player_port: ports.player,
                beat_port: rbl_prolink::PORT_BEAT,
                computer_name: computer_name(),
            },
            Arc::new(Facts { source: Arc::clone(&source) }),
        )
        .map_err(|e| LinkError::Bind(explain(&e, "UDP", ports.announce)))?;
        let number = beacon.number_cell();

        let mut handler = CatalogHandler::new(catalog.clone()).with_device(Arc::clone(&number));
        if let Some(reporter) = unsupported_command_reporter {
            handler = handler.with_unsupported_command_reporter(reporter);
        }
        let handler: Arc<dyn rbl_dbserver::net::Handler> = Arc::new(handler);
        let listen_on = service_bind_address(&interface);
        // A later bind failing stops what is already bound before the error
        // goes back, so the ports are free for the very next try rather than
        // once the dropped servers' threads get round to it (#348).
        let database =
            match rbl_dbserver::net::Bound::start(handler, listen_on, ports.query, ports.database) {
                Ok(database) => database,
                Err(e) => {
                    beacon.stop();
                    return Err(LinkError::Bind(explain(&e, "TCP", ports.query)));
                }
            };
        // The mount EXPORT reply must offer the export to the player's subnet,
        // which rekordbox names as its own `<ip>/<netmask>`; without it a CDJ
        // mounts nothing. Loopback tests have no meaningful subnet, so skip it.
        let export_host = (!interface.address.is_loopback())
            .then(|| format!("{}/{}", interface.address, interface.netmask));
        let files = match rbl_nfs::net::Bound::start(
            files::exports(&library),
            listen_on,
            ports.portmap,
            ports.mount,
            ports.nfs,
            export_host,
            Some(number),
        ) {
            Ok(files) => files,
            Err(e) => {
                database.shutdown();
                beacon.stop();
                return Err(LinkError::Bind(explain(&e, "UDP", ports.portmap)));
            }
        };

        tracing::info!(
            interface = %interface.name,
            address = %interface.address,
            database = %database.database_address(),
            nfs = %files.nfs_address(),
            "link export started"
        );
        Ok(Self {
            interface,
            ports,
            source,
            beacon,
            database,
            files,
            catalog,
            stem: parking_lot::Mutex::new(None),
            offers: parking_lot::Mutex::default(),
            loses_place: parking_lot::Mutex::default(),
            asked: parking_lot::Mutex::default(),
            waiting: parking_lot::Mutex::default(),
        })
    }

    /// Puts the stem player beside us, so stems go over LINK too
    /// ([`StemPlayer`]): its database and file servers and its sockets, all
    /// at `setup.address`. It joins the link once the bank holds a track's
    /// stems ([`LinkExport::stems_changed`]). Done once; a second call
    /// changes nothing.
    ///
    /// The library is an argument rather than asked of the source here: the
    /// app calls this holding the lock the source would want.
    ///
    /// An error leaves the link as it was, without the stem player — most
    /// likely [`PLAYER_PORTMAP_PORT`], which an ordinary program may not
    /// bind unless the system lets it ([`stem_port_free`]).
    pub fn attach_stems(&self, library: &Library, setup: StemSetup) -> Result<(), LinkError> {
        let mut side = self.stem.lock();
        if side.is_some() {
            return Ok(());
        }
        // Both folders exist from the start, so a deck that mounts the stem
        // player's USB finds directories and not names without one.
        for folder in [rbl_dbserver::session::STEM_FOLDER, files::STEM_MODS] {
            if let Err(error) = std::fs::create_dir_all(setup.bank.join(folder)) {
                tracing::warn!(bank = %setup.bank.display(), folder, %error, "the stem bank's folder could not be made");
            }
        }
        let address = setup.address.address();
        let stem = self.beacon.stem_player();
        let handler: Arc<dyn rbl_dbserver::net::Handler> =
            Arc::new(CatalogHandler::new(self.catalog.clone()).with_device(stem.number_cell()).for_stem_player());
        let listen_on = IpAddr::V4(address);
        let database = rbl_dbserver::net::Bound::start(handler, listen_on, self.ports.query, 0)
            .map_err(|e| LinkError::Bind(explain_stem(&e, "TCP", self.ports.query, address)))?;
        let export_host = (!address.is_loopback()).then(|| format!("{address}/{}", self.interface.netmask));
        let files = match rbl_nfs::net::Bound::start(
            files::stem_exports(library, &setup.bank),
            listen_on,
            setup.portmap,
            0,
            self.ports.nfs,
            export_host,
            Some(stem.number_cell()),
        ) {
            Ok(files) => files,
            Err(e) => {
                database.shutdown();
                return Err(LinkError::Bind(explain_stem(&e, "UDP", setup.portmap, address)));
            }
        };
        let at = StemAddress { address, mac: self.interface.mac };
        if let Err(e) = self.beacon.attach_stem(at, Arc::new(Facts { source: Arc::clone(&self.source) })) {
            files.shutdown();
            database.shutdown();
            return Err(LinkError::Bind(explain_stem(&e, "UDP", self.ports.status, address)));
        }
        tracing::info!(
            %address,
            database = %database.database_address(),
            portmap = %files.portmap_address(),
            nfs = %files.nfs_address(),
            bank = %setup.bank.display(),
            "the stem player has its address and its servers"
        );
        *side = Some(StemSide { bank: setup.bank, address: setup.address, database, files });
        drop(side);
        self.stems_changed();
        Ok(())
    }

    /// Where the stem player can be reached, once it is attached.
    pub fn stem_servers(&self) -> Option<StemServers> {
        self.stem.lock().as_ref().map(|side| StemServers {
            address: side.address.address(),
            query: side.database.query_address(),
            portmap: side.files.portmap_address(),
        })
    }

    /// After the stem bank changed: once it holds a track's stems the stem
    /// player is asked for, and joins the link beside us. It stays for as
    /// long as the link is up, with the bank emptied too.
    pub fn stems_changed(&self) {
        let side = self.stem.lock();
        let Some(side) = side.as_ref() else { return };
        let stem = self.beacon.stem_player();
        if !stem.wanted() {
            let tracks = stem_bank_tracks(&side.bank).len();
            if tracks > 0 {
                tracing::info!(tracks, "the stem bank holds stems; the stem player will join the link");
                stem.want();
            }
        }
    }

    /// The stem player's number, while it is on the link.
    pub fn stem_player(&self) -> Option<u8> {
        self.beacon.stem_player().number()
    }

    /// The players a track is sent to with its stems, by address: the ones
    /// that take them and have the stem player's USB mounted.
    fn stem_ready(&self, players: &[Player]) -> Vec<Ipv4Addr> {
        let side = self.stem.lock();
        let Some(side) = side.as_ref().filter(|_| self.stem_player().is_some()) else { return Vec::new() };
        players
            .iter()
            .filter(|player| takes_stems(&player.name) && side.files.has_mounted(files::STEM_EXPORT, player.address))
            .map(|player| player.address)
            .collect()
    }

    /// Whether `track_id` goes to `player` off the stem player's USB: the
    /// player is one that takes stems that way, the bank holds the track's,
    /// and the player has the stem player's USB mounted.
    fn by_stem_player(&self, player: &Player, track_id: u32) -> bool {
        let side = self.stem.lock();
        let (Some(side), Some(stem)) = (side.as_ref(), self.stem_player()) else { return false };
        if !takes_stems(&player.name) || !stem_bank_tracks(&side.bank).contains(&track_id) {
            return false;
        }
        if !side.files.has_mounted(files::STEM_EXPORT, player.address) {
            tracing::info!(
                player = player.number,
                track_id,
                stem_player = stem,
                "the track has stems, but the player has not mounted the stem player's USB; sent without them"
            );
            return false;
        }
        true
    }

    /// The beacon's announce and status ports, as bound.
    pub fn beacon_ports(&self) -> (u16, u16) {
        (self.beacon.announce_port(), self.beacon.status_port())
    }

    /// Whether a player that takes stems ([`takes_stems`]) has been heard
    /// from. It looks at the players and at nothing else, as a request on one
    /// of the servers has no time for the rest of [`Self::snapshot`].
    pub fn has_stem_deck(&self) -> bool {
        self.beacon.players().iter().any(|player| takes_stems(&player.name))
    }

    /// The tracks of ours the players hold, as `(player number, track id)`,
    /// in player order: what each says it has loaded from us.
    pub fn loaded_tracks(&self) -> Vec<(u8, u32)> {
        self.beacon
            .players()
            .into_iter()
            .filter_map(|player| player.loaded.map(|track| (player.number, track)))
            .collect()
    }

    pub fn snapshot(&self) -> Snapshot {
        let players = self.beacon.players();
        let stem_ready = self.stem_ready(&players);
        Snapshot {
            interface: self.interface.clone(),
            database_port: self.database.database_address().port(),
            players,
            master: self.beacon.master_state(),
            link: self.beacon.link_state(),
            mounted: self.files.mounted_hosts(),
            stem_player: self.stem_player(),
            stem_ready,
        }
    }

    /// Where the join is.
    pub fn link_state(&self) -> LinkState {
        self.beacon.link_state()
    }

    /// Become the network's tempo master, or resign.
    pub fn set_master(&self, on: bool) {
        self.beacon.set_master(on);
    }

    /// Nudge the master tempo by `delta_x100` (rekordbox's −/+ is ±100).
    pub fn nudge_master(&self, delta_x100: i32) {
        self.beacon.nudge_master(delta_x100);
    }

    /// Take the tempo of whichever player is currently master as our master
    /// tempo (rekordbox's ⟳ "take the master's tempo" button); does nothing
    /// when no player is master.
    pub fn take_master_tempo(&self) -> bool {
        match self.beacon.current_player_tempo() {
            Some(bpm) => {
                self.beacon.set_master_bpm(bpm);
                true
            }
            None => false,
        }
    }

    /// The port-query service, for a client.
    pub fn query_address(&self) -> std::net::SocketAddr {
        self.database.query_address()
    }

    /// The database server, for a client that skips the port query.
    pub fn database_address(&self) -> std::net::SocketAddr {
        self.database.database_address()
    }

    /// Portmap, for a client.
    pub fn portmap_address(&self) -> std::net::SocketAddr {
        self.files.portmap_address()
    }

    /// After the library's analysis files change: the next request reads
    /// them again rather than serving what was parsed before.
    pub fn analysis_changed(&self) {
        self.catalog.forget_analysis();
    }

    /// Tells a CDJ to load a specific track from our library.
    ///
    /// Not sent until the player has mounted the export, as rekordbox refuses
    /// a drag to a player (`NG mnt not complete`): a load command to a
    /// player with nothing mounted is a command it cannot follow. Where
    /// rekordbox refuses, this waits for the player, up to [`WAIT_FOR_MOUNT`],
    /// and sends the load as it was asked once it has mounted
    /// ([`LinkExport::send_waiting_loads`]): a deck takes a good while after
    /// it joins the link, and a person who has just started LINK has no way to
    /// tell when.
    ///
    /// A track with stems in the stem bank goes to a player that takes them
    /// as a track off the stem player's USB, which is the only source that
    /// player's stems work from ([`StemPlayer`]).
    ///
    /// A player that is busy answers that it did not take the command and does
    /// nothing; it is asked again ([`LinkExport::retry_declined_loads`]).
    pub fn load_track(&self, player_number: u8, track_id: u32) -> std::io::Result<()> {
        let player = self
            .beacon
            .players()
            .into_iter()
            .find(|p| p.number == player_number);
        // This is a load someone asks for: what was tried with the player
        // before does not count, and it starts where a load starts. What was
        // asked of it before is not asked again.
        let tried = self.offers.lock().remove(&player_number);
        self.asked.lock().remove(&player_number);
        self.waiting.lock().remove(&player_number);
        self.catalog.stand_anywhere(player_number);
        let mut stem = false;
        if let Some(player) = &player {
            if !self.files.is_mounted(player.address) {
                tracing::info!(
                    player = player_number,
                    track = track_id,
                    "the player has not mounted the library yet: the load waits for it",
                );
                self.waiting.lock().insert(player_number, Waiting { track: track_id, since: std::time::Instant::now() });
                return Ok(());
            }
            if self.by_stem_player(player, track_id) {
                // A player does not load again what it holds from the same
                // place. Holding this one off the stem player without its
                // stems, it gets `rekordbox`'s, and the stems follow
                // ([`LinkExport::hand_over_stems`]).
                let bare = !player.playing
                    && self.beacon.held().iter().any(|(number, held)| {
                        *number == player_number
                            && held.track == track_id
                            && held.off_stem_player
                            && tried.is_some_and(|offer| offer.load == held.load && !offer.has_them)
                    });
                stem = !bare;
            }
        }
        // Taken before the command goes out, so that the answer, which comes
        // within milliseconds, is never taken for one to an earlier command.
        let sent_at = std::time::Instant::now();
        self.send_load(player_number, track_id, stem)?;
        self.asked.lock().insert(player_number, Asked { track: track_id, stem, first_sent_at: sent_at, sent_at, sends: 1 });
        Ok(())
    }

    /// Sends the loads that were asked of players that had not mounted the
    /// library yet, to the ones that have ([`LinkExport::load_track`]). One
    /// whose player has not mounted it within [`WAIT_FOR_MOUNT`] is let go. To
    /// be called every so often while the link is up; answers with the
    /// players and tracks sent.
    pub fn send_waiting_loads(&self) -> Vec<(u8, u32)> {
        self.send_waiting_loads_at(std::time::Instant::now())
    }

    fn send_waiting_loads_at(&self, now: std::time::Instant) -> Vec<(u8, u32)> {
        let due: Vec<(u8, Waiting)> = {
            let mut waiting = self.waiting.lock();
            if waiting.is_empty() {
                return Vec::new();
            }
            let players = self.beacon.players();
            let mut due = Vec::new();
            waiting.retain(|&number, wait| {
                // A player that is not heard from for a moment is waited for
                // as one that has not mounted.
                let mounted = players
                    .iter()
                    .find(|player| player.number == number)
                    .is_some_and(|player| self.files.is_mounted(player.address));
                match next_wait(wait, mounted, now) {
                    Wait::Keep => true,
                    Wait::Send => {
                        due.push((number, *wait));
                        false
                    }
                    Wait::Drop => {
                        tracing::warn!(
                            player = number,
                            track = wait.track,
                            "the player did not mount the library in time: the load it waited for is dropped",
                        );
                        false
                    }
                }
            });
            due
        };
        // Sent outside the lock, as sending takes it again.
        let mut sent = Vec::new();
        for (number, wait) in due {
            match self.load_track(number, wait.track) {
                Ok(()) => sent.push((number, wait.track)),
                Err(error) => {
                    tracing::warn!(player = number, track = wait.track, %error, "a load that waited for the player could not be sent");
                }
            }
        }
        sent
    }

    fn send_load(&self, player_number: u8, track_id: u32, stem: bool) -> std::io::Result<()> {
        if stem {
            self.beacon.load_stem_track(player_number, track_id)
        } else {
            self.beacon.load_track(player_number, track_id)
        }
    }

    /// Sends a player a load someone asked of it once more, when it answered
    /// that it did not take it: a deck that is busy says so and does nothing
    /// ([`beacon::LoadReply`]), where a person at the deck would have to ask
    /// again. The same command goes out [`ASK_AGAIN_AFTER`] after the answer,
    /// up to [`ASKS`] times in all; to a player that is not playing it goes on
    /// every [`ASK_AGAIN_LATER`] for [`ASK_FOR`] from the first. Not when the player has shown a load
    /// since, whether ours taken or one of its own: that is not to be taken
    /// over. A player that does not answer at all is not asked again. To be
    /// called every so often while the link is up; answers with the players
    /// and tracks sent again.
    pub fn retry_declined_loads(&self) -> Vec<(u8, u32)> {
        self.retry_declined_loads_at(std::time::Instant::now())
    }

    fn retry_declined_loads_at(&self, now: std::time::Instant) -> Vec<(u8, u32)> {
        let mut asked = self.asked.lock();
        if asked.is_empty() {
            return Vec::new();
        }
        let held = self.beacon.held();
        let players = self.beacon.players();
        let mut again = Vec::new();
        asked.retain(|&number, ask| {
            let shown = held.iter().any(|(player, held)| *player == number && held.first_seen() >= ask.sent_at);
            // A player that is playing is asked [`ASKS`] times and no more.
            let idle = players.iter().find(|player| player.number == number).is_some_and(|player| !player.playing);
            match next_ask(ask, self.beacon.load_reply(number), shown, idle, now) {
                Ask::Wait => true,
                Ask::Done => false,
                Ask::GiveUp => {
                    tracing::warn!(
                        player = number,
                        track = ask.track,
                        sends = ask.sends,
                        "the player took none of the loads it was asked: left as it is",
                    );
                    false
                }
                Ask::Again => {
                    let sent_at = std::time::Instant::now();
                    match self.send_load(number, ask.track, ask.stem) {
                        Ok(()) => {
                            (ask.sent_at, ask.sends) = (sent_at, ask.sends.saturating_add(1));
                            again.push((number, ask.track));
                            true
                        }
                        Err(error) => {
                            tracing::warn!(player = number, track = ask.track, %error, "a load could not be asked of the player again");
                            false
                        }
                    }
                }
            }
        });
        again
    }

    /// The players that said they did not take a load someone asked of them,
    /// and are yet to be asked again: what they hold is not to be sent over
    /// the load.
    fn waiting_to_be_asked_again(&self) -> HashSet<u8> {
        let mut players: HashSet<u8> = self
            .asked
            .lock()
            .iter()
            .filter(|(number, ask)| {
                self.beacon.load_reply(**number).is_some_and(|reply| reply.declined && reply.at >= ask.sent_at)
            })
            .map(|(number, _)| *number)
            .collect();
        // A load that waits for the player to mount the library is to be
        // sent first of all.
        players.extend(self.waiting.lock().keys().copied());
        players
    }

    /// Sends a player the track it holds once more, off the stem player's
    /// USB, when the load it holds went without the track's stems: from
    /// `rekordbox`, which no player takes stems for, or from the stem
    /// player's USB before the stems were made. A player does not load again
    /// what it holds from the same place, so one of the second kind is first
    /// sent `rekordbox`'s, and gets the stems when it has that in.
    ///
    /// Only while nothing is being done with the track, and each way once: it
    /// still stands where its load left it ([`beacon::Held::stands`]), or it
    /// has been moved in and now rests ([`beacon::Held::rests`]). In that
    /// second case the player is given a memory cue where it rests
    /// ([`IndexCatalog::stand_at`]), which one with `AUTO CUE` on `MEMORY`
    /// loads to; one that does not is only sent what it has not moved in from
    /// then on. A player that shows nothing of a load within [`TAKES_BY`] did
    /// not take it (it was still busy with what it holds) and is sent it
    /// again, up to [`SENDS`] times; a load from `rekordbox` that begins later
    /// than that is the player's own, and starts the offer over. One that
    /// takes it and falls back to what it had is not sent it again. To be
    /// called every so often while the link is up; answers with the players
    /// and tracks sent for their stems.
    pub fn hand_over_stems(&self) -> Vec<(u8, u32)> {
        let Some(bank) = self.stem.lock().as_ref().map(|side| side.bank.clone()) else { return Vec::new() };
        if self.stem_player().is_none() {
            return Vec::new();
        }
        let players = self.beacon.players();
        let waiting = self.waiting_to_be_asked_again();
        let mut offers = self.offers.lock();
        let mut loses_place = self.loses_place.lock();
        loses_place.retain(|number| players.iter().any(|player| player.number == *number));
        let now = std::time::Instant::now();
        let mut sent = Vec::new();
        for (number, held) in self.beacon.held() {
            let Some(player) = players.iter().find(|player| player.number == number) else { continue };
            // A player that did not take a load someone asked of it is asked
            // again: what it holds is not to be sent over that.
            if waiting.contains(&number) {
                continue;
            }
            let offer = offers.entry(number).or_default();
            if offer.track != held.track {
                *offer = Offer { track: held.track, ..Offer::default() };
                self.catalog.stand_anywhere(number);
            }
            // A load from rekordbox that began a good while after the last
            // command is the player's own: it did not take what it was sent
            // (and so is not in the way of a load being sent again), where
            // one that began at once is the answer to it, even when the
            // player falls back to what it had. That is not sent again.
            if !held.off_stem_player
                && offer.sent_for != held.load
                && offer.sent_at.is_some_and(|at| held.first_seen() >= at + TAKES_BY)
            {
                tracing::debug!(player = number, track = held.track, "a load of the player's own: its track is offered again");
                (offer.put_back, offer.sent, offer.awaited) = (false, false, false);
                (offer.sent_at, offer.sends, offer.stand_at) = (None, 0, None);
                self.catalog.stand_anywhere(number);
            }
            if offer.load != held.load {
                offer.load = held.load;
                offer.noted = false;
                // Off the stem player with the stems in the bank, it has them.
                offer.has_them = held.off_stem_player && stem_bank_tracks(&bank).contains(&held.track);
                // A load that is not one of ours starts where it starts.
                if !std::mem::take(&mut offer.awaited) {
                    offer.stand_at = None;
                    self.catalog.stand_anywhere(number);
                }
            }
            if offer.has_them {
                if let Some(beat) = offer.stand_at.filter(|_| held.in_for(BACK_BY)) {
                    let there = |at: Option<u32>| at.is_some_and(|at| at.abs_diff(beat) <= 1);
                    if there(held.stood_at()) || there(held.beat) {
                        tracing::debug!(
                            player = number,
                            beat,
                            stands_at = ?held.beat,
                            "the player went back to where its track stood",
                        );
                    } else {
                        tracing::warn!(
                            player = number,
                            beat,
                            stands_at = ?held.beat,
                            "the player did not go back to where its track stood: AUTO CUE is not on MEMORY",
                        );
                        loses_place.insert(number);
                    }
                    offer.stand_at = None;
                    self.catalog.stand_anywhere(number);
                }
                if held.has_settled() {
                    // All done: a later load without them starts over.
                    (offer.put_back, offer.sent) = (false, false);
                    (offer.sent_at, offer.sends) = (None, 0);
                }
                continue;
            }
            let mut tried = if held.off_stem_player { offer.put_back } else { offer.sent };
            // One that shows nothing in the time a load takes to show did not
            // take it: it was busy with what it holds. It is sent again, a
            // few times, to the same rules as the first.
            if tried
                && offer.sent_for == held.load
                && offer.sent_at.is_some_and(|at| now.saturating_duration_since(at) >= TAKES_BY)
            {
                if offer.sends < SENDS {
                    tracing::info!(
                        player = number,
                        track = held.track,
                        sends = offer.sends,
                        "the player showed nothing of the load it was sent: sending it again",
                    );
                    if held.off_stem_player {
                        offer.put_back = false;
                    } else {
                        offer.sent = false;
                    }
                    offer.awaited = false;
                    tried = false;
                } else if offer.sends == SENDS {
                    tracing::warn!(
                        player = number,
                        track = held.track,
                        sends = offer.sends,
                        "the player took none of the loads it was sent: left as it is",
                    );
                    offer.sends = SENDS + 1;
                }
            }
            if tried || !self.by_stem_player(player, held.track) {
                continue;
            }
            let stand_at = if held.stands() {
                offer.stand_at
            } else if held.rests(now) && held.beat.is_some() && !loses_place.contains(&number) {
                held.beat
            } else {
                // Said once for a load that has settled, with all the deck has
                // told of it: why it is not sent now.
                if held.has_settled() && !std::mem::replace(&mut offer.noted, true) {
                    tracing::debug!(
                        player = number,
                        track = held.track,
                        ?held,
                        loses_place = loses_place.contains(&number),
                        "the track has stems, but the deck has done something with it: left alone for now",
                    );
                }
                continue;
            };
            // A load from rekordbox needs its export mounted.
            if held.off_stem_player && !self.files.is_mounted(player.address) {
                continue;
            }
            match stand_at {
                Some(beat) if !self.catalog.stand_at(number, held.track, beat) => continue,
                Some(beat) => tracing::debug!(player = number, beat, "a track is sent again, to stand where it did"),
                None => self.catalog.stand_anywhere(number),
            }
            // What it holds off the stem player's USB it would not load from
            // there again, so it gets rekordbox's first.
            let loaded = if held.off_stem_player {
                self.beacon.load_track(number, held.track)
            } else {
                self.beacon.load_stem_track(number, held.track)
            };
            match loaded {
                Ok(()) => {
                    (offer.stand_at, offer.awaited) = (stand_at, true);
                    if offer.sent_for != held.load {
                        offer.sends = 0;
                    }
                    offer.sends = offer.sends.saturating_add(1);
                    (offer.sent_for, offer.sent_at) = (held.load, Some(now));
                    if held.off_stem_player {
                        offer.put_back = true;
                    } else {
                        offer.sent = true;
                        sent.push((number, held.track));
                    }
                }
                Err(error) => tracing::warn!(player = number, %error, "a track could not be sent again with its stems"),
            }
        }
        sent
    }

    /// Unbinds everything and waits for the threads. Every part stops on a
    /// flag it polls, so this needs nothing from the network and returns
    /// even after the interface has lost its address.
    pub fn stop(self) {
        self.beacon.stop();
        // The stem player's address goes back once nothing is bound to it.
        if let Some(StemSide { address, database, files, .. }) = self.stem.lock().take() {
            database.shutdown();
            files.shutdown();
            drop(address);
        }
        self.database.shutdown();
        self.files.shutdown();
        tracing::info!("link export stopped");
    }
}

/// The library services are unicast: bind them to the address advertised to
/// players, rather than exposing them on the host's unrelated interfaces.
fn service_bind_address(interface: &Interface) -> IpAddr {
    IpAddr::V4(interface.address)
}

/// A fixed library, for tests and tools.
pub struct StaticSource {
    pub library: Arc<Library>,
    pub share_root: std::path::PathBuf,
}

impl Source for StaticSource {
    fn library(&self) -> Option<Arc<Library>> {
        Some(Arc::clone(&self.library))
    }
    fn share_root(&self) -> std::path::PathBuf {
        self.share_root.clone()
    }
    fn details(&self, _id: &str) -> Option<rbl_db::details::TrackDetails> {
        None
    }
}

/// Why a port could not be bound, in words worth showing.
fn explain(error: &std::io::Error, protocol: &str, port: u16) -> String {
    match error.kind() {
        std::io::ErrorKind::AddrInUse => {
            format!("{protocol} port {port} is already in use — usually by rekordbox itself. Quit it to turn LINK on.")
        }
        std::io::ErrorKind::PermissionDenied => {
            format!("Not allowed to bind {protocol} port {port}.")
        }
        _ => format!("Could not bind {protocol} port {port}: {error}"),
    }
}

/// Why one of the stem player's ports could not be bound, in words worth
/// showing.
fn explain_stem(error: &std::io::Error, protocol: &str, port: u16, address: Ipv4Addr) -> String {
    match error.kind() {
        std::io::ErrorKind::PermissionDenied if port < 1024 && cfg!(target_os = "linux") => format!(
            "No stems over LINK: not allowed to bind {protocol} port {port}, where a deck asks a player for its files. \
             Let ordinary programs have it, once: sudo sysctl -w net.ipv4.ip_unprivileged_port_start={port} \
             (and the same line in a file under /etc/sysctl.d to keep it after a restart)."
        ),
        std::io::ErrorKind::PermissionDenied => {
            format!("No stems over LINK: not allowed to bind {protocol} port {port} at {address}.")
        }
        std::io::ErrorKind::AddrInUse => {
            format!("No stems over LINK: {protocol} port {port} at {address} is already in use.")
        }
        _ => format!("No stems over LINK: could not bind {protocol} port {port} at {address}: {error}"),
    }
}

/// This computer's name, for the identity reply a player asks for. Windows
/// hands it out in the environment; elsewhere `hostname` does, trimmed of any
/// domain. Falls back to `rekordbox` — the reply's presence is what a player
/// waits on, not the exact name.
fn computer_name() -> String {
    if let Ok(name) = std::env::var("COMPUTERNAME") {
        if !name.is_empty() {
            return name;
        }
    }
    if let Ok(output) = std::process::Command::new("hostname").output() {
        if let Ok(name) = String::from_utf8(output.stdout) {
            let name = name.trim().split('.').next().unwrap_or("").trim();
            if !name.is_empty() {
                return name.to_owned();
            }
        }
    }
    rbl_prolink::REKORDBOX_NAME.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct NotationSource(KeyNotation);

    impl Source for NotationSource {
        fn library(&self) -> Option<Arc<Library>> {
            None
        }

        fn key_notation(&self) -> KeyNotation {
            self.0
        }

        fn share_root(&self) -> std::path::PathBuf {
            std::path::PathBuf::new()
        }

        fn details(&self, _id: &str) -> Option<rbl_db::details::TrackDetails> {
            None
        }
    }

    fn found(
        name: &str,
        address: Ipv4Addr,
        internal: bool,
    ) -> alphatheta_connect::utils::InterfaceInfo {
        alphatheta_connect::utils::InterfaceInfo {
            name: name.into(),
            address,
            netmask: if address.is_link_local() {
                Ipv4Addr::new(255, 255, 0, 0)
            } else {
                Ipv4Addr::new(255, 255, 255, 0)
            },
            mac: [0, 1, 2, 3, 4, 5],
            internal,
        }
    }

    #[test]
    fn a_load_a_player_declines_is_asked_again_a_few_times() {
        use std::time::{Duration, Instant};
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let reply = |ms: u64, declined| Some(beacon::LoadReply { at: at(ms), declined });
        let mut asked = Asked { track: 7, stem: true, first_sent_at: start, sent_at: start, sends: 1 };
        // No answer yet: waited for, and then let go, as a player that does not
        // answer is not asked again.
        assert_eq!(next_ask(&asked, None, false, false, at(500)), Ask::Wait);
        assert_eq!(next_ask(&asked, None, false, false, at(2000)), Ask::Done);
        // Taken.
        assert_eq!(next_ask(&asked, reply(5, false), false, false, at(2000)), Ask::Done);
        // Declined: given a moment, and then asked again.
        assert_eq!(next_ask(&asked, reply(5, true), false, false, at(1000)), Ask::Wait);
        assert_eq!(next_ask(&asked, reply(5, true), false, false, at(1505)), Ask::Again);
        // Not when it has shown a load since, ours or one of its own.
        assert_eq!(next_ask(&asked, reply(5, true), true, false, at(1600)), Ask::Done);
        // An answer from before the last command is not an answer to it.
        asked = Asked { sent_at: at(1600), sends: 2, ..asked };
        assert_eq!(next_ask(&asked, reply(5, true), false, false, at(1700)), Ask::Wait);
        assert_eq!(next_ask(&asked, reply(5, true), false, false, at(3700)), Ask::Done);
        // The last of the asks, declined, is not followed by another when the
        // player is playing.
        asked.sends = ASKS;
        assert_eq!(next_ask(&asked, reply(1650, true), false, false, at(1700)), Ask::GiveUp);
        assert_eq!(next_ask(&asked, reply(1650, false), false, false, at(1700)), Ask::Done);
    }

    #[test]
    fn a_player_that_is_not_playing_goes_on_being_asked_for_a_good_while() {
        use std::time::{Duration, Instant};
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let reply = |ms: u64, declined| Some(beacon::LoadReply { at: at(ms), declined });
        // The fourth ask, declined ten seconds in: a deck that has just joined
        // the link, as the logs of 2026-12-17 to 20 show them.
        let fourth = Asked { track: 7, stem: false, first_sent_at: start, sent_at: at(9_900), sends: ASKS };
        // One that is playing is not asked a fifth time.
        assert_eq!(next_ask(&fourth, reply(10_000, true), false, false, at(14_000)), Ask::GiveUp);
        // One that is not is, after a longer moment than the first ones.
        assert_eq!(next_ask(&fourth, reply(10_000, true), false, true, at(11_000)), Ask::Wait);
        assert_eq!(next_ask(&fourth, reply(10_000, true), false, true, at(12_900)), Ask::Wait);
        assert_eq!(next_ask(&fourth, reply(10_000, true), false, true, at(13_005)), Ask::Again);
        // Taken at last, or a load shown: nothing more is sent.
        assert_eq!(next_ask(&fourth, reply(10_000, false), false, true, at(13_005)), Ask::Done);
        assert_eq!(next_ask(&fourth, reply(10_000, true), true, true, at(13_005)), Ask::Done);
        // Until forty-five seconds from the first ask, and not after.
        let late = Asked { sent_at: at(43_900), sends: 15, ..fourth };
        assert_eq!(next_ask(&late, reply(44_000, true), false, true, at(44_700)), Ask::Wait);
        assert_eq!(next_ask(&late, reply(44_000, true), false, true, at(47_100)), Ask::GiveUp);
    }

    #[test]
    fn a_load_waits_for_the_player_to_mount_the_library_and_not_for_ever() {
        use std::time::{Duration, Instant};
        let start = Instant::now();
        let waiting = Waiting { track: 7, since: start };
        assert_eq!(next_wait(&waiting, false, start + Duration::from_secs(5)), Wait::Keep);
        assert_eq!(next_wait(&waiting, true, start + Duration::from_secs(5)), Wait::Send);
        // Mounted in the last moment, it is still sent.
        assert_eq!(next_wait(&waiting, true, start + Duration::from_secs(61)), Wait::Send);
        assert_eq!(next_wait(&waiting, false, start + Duration::from_secs(59)), Wait::Keep);
        assert_eq!(next_wait(&waiting, false, start + Duration::from_secs(60)), Wait::Drop);
    }

    #[test]
    fn link_candidates_keep_link_local_and_ordinary_adapters_but_not_loopback() {
        let candidates = link_candidates(vec![
            found("Loopback", Ipv4Addr::LOCALHOST, true),
            found("Ethernet", Ipv4Addr::new(192, 168, 1, 10), false),
            found("Ethernet 2", Ipv4Addr::new(169, 254, 210, 13), false),
        ]);

        let names: Vec<_> = candidates.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, ["Ethernet", "Ethernet 2"]);
        let link_local = &candidates[1];
        assert_eq!(link_local.address, Ipv4Addr::new(169, 254, 210, 13));
        assert_eq!(link_local.netmask, Ipv4Addr::new(255, 255, 0, 0));
        assert_eq!(link_local.broadcast(), Ipv4Addr::new(169, 254, 255, 255));
    }

    #[test]
    fn library_services_bind_to_the_selected_interface_address() {
        let interface = Interface {
            name: "link0".into(),
            address: Ipv4Addr::new(192, 168, 22, 7),
            netmask: Ipv4Addr::new(255, 255, 255, 0),
            mac: [0; 6],
        };

        assert_eq!(
            service_bind_address(&interface),
            IpAddr::V4(interface.address)
        );
    }

    #[test]
    fn link_device_settings_follow_the_catalog_key_notation() {
        for (notation, display) in [
            (KeyNotation::Classic, rbl_prolink::KeyDisplay::Classic),
            (
                KeyNotation::Alphanumeric,
                rbl_prolink::KeyDisplay::Alphanumeric,
            ),
        ] {
            let facts = Facts {
                source: Arc::new(NotationSource(notation)),
            };

            assert_eq!(
                beacon::LibraryFacts::device_settings(&facts).key_display,
                display
            );
        }
    }
}
