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
    /// Refused until the player has mounted the export, as rekordbox refuses
    /// a drag to a player (`NG mnt not complete`): a load command to a
    /// player with nothing mounted is a command it cannot follow.
    ///
    /// A track with stems in the stem bank goes to a player that takes them
    /// as a track off the stem player's USB, which is the only source that
    /// player's stems work from ([`StemPlayer`]).
    pub fn load_track(&self, player_number: u8, track_id: u32) -> std::io::Result<()> {
        let player = self
            .beacon
            .players()
            .into_iter()
            .find(|p| p.number == player_number);
        if let Some(player) = &player {
            if !self.files.is_mounted(player.address) {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::NotConnected,
                    format!("player {player_number} has not mounted the library yet"),
                ));
            }
            if self.by_stem_player(player, track_id) {
                return self.beacon.load_stem_track(player_number, track_id);
            }
        }
        self.beacon.load_track(player_number, track_id)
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
