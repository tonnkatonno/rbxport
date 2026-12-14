//! Where the stem player lives: a second address on the link's adapter.
//!
//! The stem player (`beacon::StemPlayer`) is a device of its own to the
//! players, and a deck keeps what it has mounted by address, so it cannot
//! share ours. [`hold`] finds it one for as long as LINK is on: an address
//! the adapter already has beside ours, or else one from the top of our
//! network that nothing answers to, added to the adapter and taken off again
//! when the link stops.
//!
//! An address is the system's to give. On Linux `NetworkManager` gives it, for
//! the running connection only, to whoever sits at the computer:
//!
//! ```text
//! nmcli device modify <adapter> +ipv4.addresses 192.168.8.254/32
//! ```
//!
//! It is added as a single host's (`/32`), not as a second address in the
//! network, so nothing else on the computer notices: there is no second
//! route to the network, and everything goes on being sent from the address
//! it was sent from. The connection as it is saved stays as it was, so the
//! address is gone at the next reconnect whatever happens to us. Until then
//! one left behind by a run that was killed is known by a note ([`Note`]) and
//! taken over by the next. Where there is no `NetworkManager` the address has
//! to be there already.

use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
#[cfg(target_os = "linux")]
use std::time::{Duration, Instant};

use alphatheta_connect::utils::{network_interfaces, InterfaceInfo};
use parking_lot::Mutex;

use crate::Interface;

/// Every IPv4 address this computer has, on any adapter.
pub fn own_addresses() -> Vec<Ipv4Addr> {
    network_interfaces().iter().map(|i| i.address).collect()
}

/// The addresses LINK can run at: of those an adapter has in one network,
/// only the network's own. One that sits inside the network of another
/// address of the same adapter is an extra, the stem player's among them.
pub fn without_extras(found: Vec<InterfaceInfo>) -> Vec<InterfaceInfo> {
    let extra: Vec<bool> = found
        .iter()
        .enumerate()
        .map(|(at, one)| {
            found.iter().enumerate().any(|(other_at, other)| {
                let wider = u32::from(other.netmask) < u32::from(one.netmask);
                let earlier = other.netmask == one.netmask && other_at < at;
                other.name == one.name && (wider || earlier) && in_network(one.address, other.address, other.netmask)
            })
        })
        .collect();
    found.into_iter().zip(extra).filter_map(|(one, extra)| (!extra).then_some(one)).collect()
}

/// Whether `address` is in the network of `of` and its `netmask`.
fn in_network(address: Ipv4Addr, of: Ipv4Addr, netmask: Ipv4Addr) -> bool {
    let mask = u32::from(netmask);
    u32::from(address) & mask == u32::from(of) & mask
}

/// Another address of the same adapter inside our network, the first one
/// listed.
fn beside(interface: &Interface, found: &[InterfaceInfo]) -> Option<Ipv4Addr> {
    found
        .iter()
        .filter(|other| other.name == interface.name && other.address != interface.address)
        .map(|other| other.address)
        .find(|address| in_network(*address, interface.address, interface.netmask))
}

/// How many addresses are looked at for a free one.
const CANDIDATES: usize = 6;

/// The addresses to try, from the top of our network down: a router hands
/// out leases from below there as a rule. In a `/16` and wider they start at
/// `.254.254`, as the last 256 addresses of the `169.254` network players
/// fall back to are not for use (RFC 3927).
fn candidates(interface: &Interface) -> Vec<Ipv4Addr> {
    let mask = u32::from(interface.netmask);
    let network = u32::from(interface.address) & mask;
    let hosts = !mask;
    // The last address of a network is its broadcast.
    let top = if hosts >= 0xffff { 0xfefe } else { hosts.saturating_sub(1) };
    (1..=top)
        .rev()
        .map(|host| Ipv4Addr::from(network | host))
        .filter(|address| *address != interface.address)
        .take(CANDIDATES)
        .collect()
}

/// An address added to an adapter, and how many hold it.
struct Added {
    /// Tells it from the same address added again after a reconnect took
    /// this one away.
    id: u64,
    adapter: String,
    address: Ipv4Addr,
    holders: usize,
}

impl Added {
    fn new(interface: &Interface, address: Ipv4Addr) -> Self {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        Self { id, adapter: interface.name.clone(), address, holders: 1 }
    }

    fn take_off(self) {
        match change(&self.adapter, '-', self.address) {
            Ok(()) => tracing::info!(adapter = %self.adapter, address = %self.address, "the stem player's address taken off the adapter"),
            Err(error) => tracing::warn!(adapter = %self.adapter, address = %self.address, %error, "the stem player's address could not be taken off the adapter; it goes at the next reconnect"),
        }
        Note::forget(&self.adapter, self.address);
    }
}

/// The addresses this process has added. Held while one is being added or
/// taken off, so LINK turned off and on again at once finds the address
/// either there or gone, and never going.
static ADDED: Mutex<Vec<Added>> = Mutex::new(Vec::new());
static NEXT_ID: AtomicU64 = AtomicU64::new(0);

/// The address we last added, written down for as long as it is there: a run
/// that is killed takes nothing off, and the next one has to know the address
/// for ours and not the adapter's own. It is kept in the login's own folder,
/// which is gone after a restart, as the address is; without one nothing is
/// written, and such an address stays until the next reconnect.
struct Note;

impl Note {
    fn path() -> Option<PathBuf> {
        let folder = std::env::var_os("XDG_RUNTIME_DIR").filter(|folder| !folder.is_empty())?;
        Some(PathBuf::from(folder).join("rbxport-link-address"))
    }

    fn text(adapter: &str, address: Ipv4Addr) -> String {
        format!("{adapter} {address}\n")
    }

    fn write(adapter: &str, address: Ipv4Addr) {
        let Some(path) = Self::path() else { return };
        if let Err(error) = std::fs::write(&path, Self::text(adapter, address)) {
            tracing::debug!(path = %path.display(), %error, "the stem player's address could not be written down");
        }
    }

    fn names(adapter: &str, address: Ipv4Addr) -> bool {
        Self::path()
            .and_then(|path| std::fs::read_to_string(path).ok())
            .is_some_and(|text| text == Self::text(adapter, address))
    }

    fn forget(adapter: &str, address: Ipv4Addr) {
        if let Some(path) = Self::path().filter(|_| Self::names(adapter, address)) {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// The stem player's address, for as long as this is held. One we added to
/// the adapter is taken off it again when the last holder drops it.
#[derive(Debug)]
pub struct Held {
    address: Ipv4Addr,
    /// The [`Added`] it is, when we added it.
    added: Option<u64>,
}

impl Held {
    /// An address that is there already and stays there.
    #[must_use]
    pub const fn existing(address: Ipv4Addr) -> Self {
        Self { address, added: None }
    }

    #[must_use]
    pub const fn address(&self) -> Ipv4Addr {
        self.address
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        let Some(id) = self.added else { return };
        let mut added = ADDED.lock();
        let Some(at) = added.iter().position(|one| one.id == id) else { return };
        if let Some(one) = added.get_mut(at) {
            one.holders -= 1;
            if one.holders > 0 {
                return;
            }
        }
        added.swap_remove(at).take_off();
    }
}

/// Takes off every address this process has added, held or not: for an
/// application that ends with LINK on.
pub fn give_back() {
    ADDED.lock().drain(..).for_each(Added::take_off);
}

/// Finds the stem player an address beside `interface`'s, adding one to the
/// adapter when it has none. Takes about a second when it has to, so not
/// for a thread anyone waits on.
pub fn hold(interface: &Interface) -> Result<Held, String> {
    let mut added = ADDED.lock();
    if let Some(address) = beside(interface, &network_interfaces()) {
        let ours = if let Some(one) = added.iter_mut().find(|one| one.adapter == interface.name && one.address == address) {
            one.holders += 1;
            Some(one.id)
        } else if Note::names(&interface.name, address) {
            let one = Added::new(interface, address);
            let id = one.id;
            added.push(one);
            Some(id)
        } else {
            None
        };
        tracing::debug!(adapter = %interface.name, %address, ours = ours.is_some(), "the adapter has an address for the stem player");
        return Ok(Held { address, added: ours });
    }
    // One of ours that is no longer there went with a reconnect.
    added.retain(|one| one.adapter != interface.name);
    let address = add(interface)?;
    Note::write(&interface.name, address);
    let one = Added::new(interface, address);
    let id = one.id;
    added.push(one);
    Ok(Held { address, added: Some(id) })
}

/// How long a device on the network has to say an address is its own. They
/// take milliseconds; one on Wi-Fi that is saving power takes longer.
#[cfg(target_os = "linux")]
const ANSWER_WITHIN: Duration = Duration::from_millis(700);
/// How long the system has to put an added address on the adapter.
#[cfg(target_os = "linux")]
const ADDED_WITHIN: Duration = Duration::from_secs(5);

#[cfg(target_os = "linux")]
fn add(interface: &Interface) -> Result<Ipv4Addr, String> {
    let tried = candidates(interface);
    let Some(address) = unanswered(interface, &tried) else {
        return Err(format!(
            "The stem player needs an address of its own on {}, and none of the ones tried is free ({tried:?}).",
            interface.name
        ));
    };
    change(&interface.name, '+', address)?;
    let asked = Instant::now();
    while !own_addresses().contains(&address) {
        if asked.elapsed() > ADDED_WITHIN {
            let _ = change(&interface.name, '-', address);
            return Err(format!("{address} was added to {} for the stem player, but did not appear there.", interface.name));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    tracing::info!(adapter = %interface.name, %address, took_ms = asked.elapsed().as_millis(), "an address for the stem player added to the adapter");
    Ok(address)
}

#[cfg(not(target_os = "linux"))]
fn add(interface: &Interface) -> Result<Ipv4Addr, String> {
    Err(format!(
        "The stem player needs an address of its own: give {} a second one in the network of {} (for example {}).",
        interface.name,
        interface.address,
        candidates(interface).first().map_or_else(|| "none is left".to_owned(), ToString::to_string)
    ))
}

/// The first of `addresses` no device on the network answers for. Each is
/// sent an empty datagram, which makes the system ask the network who has
/// the address, and its table of neighbours then says who answered.
#[cfg(target_os = "linux")]
fn unanswered(interface: &Interface, addresses: &[Ipv4Addr]) -> Option<Ipv4Addr> {
    const DISCARD: u16 = 9;
    let socket = std::net::UdpSocket::bind((interface.address, 0)).ok()?;
    for address in addresses {
        let _ = socket.send_to(&[], (*address, DISCARD));
    }
    std::thread::sleep(ANSWER_WITHIN);
    let table = std::fs::read_to_string("/proc/net/arp").ok()?;
    let taken = answered(&table);
    tracing::debug!(tried = ?addresses, ?taken, "addresses nobody has, for the stem player");
    addresses.iter().copied().find(|address| !taken.contains(address))
}

/// The addresses someone answered for, in the system's table of neighbours:
/// a line per address, its third field the flags, where `0x2` means known.
#[cfg(target_os = "linux")]
fn answered(table: &str) -> Vec<Ipv4Addr> {
    table
        .lines()
        .skip(1)
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let address = fields.next()?.parse().ok()?;
            let flags = u32::from_str_radix(fields.nth(1)?.trim_start_matches("0x"), 16).ok()?;
            (flags & 0x2 != 0).then_some(address)
        })
        .collect()
}

/// Has `NetworkManager` put `address` on the adapter (`+`) or take it off
/// (`-`), for the running connection only.
fn change(adapter: &str, sign: char, address: Ipv4Addr) -> Result<(), String> {
    let output = std::process::Command::new("nmcli")
        .env("LC_ALL", "C")
        .args(["--wait", "5", "device", "modify", adapter, &format!("{sign}ipv4.addresses"), &format!("{address}/32")])
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|error| format!("NetworkManager could not be asked for an address for the stem player: {error}"))?;
    if output.status.success() {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&output.stderr);
    Err(format!("NetworkManager would not change the addresses of {adapter}: {}", said.trim()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(name: &str, address: [u8; 4], prefix: u32) -> InterfaceInfo {
        InterfaceInfo {
            name: name.to_owned(),
            address: Ipv4Addr::from(address),
            netmask: Ipv4Addr::from(u32::MAX.checked_shl(32 - prefix).unwrap_or(0)),
            mac: [0xa8, 0xa1, 0x59, 0, 0, 1],
            internal: false,
        }
    }

    fn interface(address: [u8; 4], prefix: u32) -> Interface {
        let info = found("eth0", address, prefix);
        Interface { name: info.name, address: info.address, netmask: info.netmask, mac: info.mac }
    }

    fn addresses(list: &[InterfaceInfo]) -> Vec<(&str, [u8; 4])> {
        list.iter().map(|i| (i.name.as_str(), i.address.octets())).collect()
    }

    #[test]
    fn link_is_offered_an_adapters_own_address_and_not_the_stem_players() {
        // However the system lists them: an address saved with the
        // connection comes before the one its router gave it.
        let ours = found("eth0", [192, 168, 8, 121], 24);
        let stem = found("eth0", [192, 168, 8, 254], 32);
        let others = [found("eth0", [10, 0, 0, 5], 24), found("wlan0", [192, 168, 8, 77], 24)];
        for pair in [[ours.clone(), stem.clone()], [stem, ours.clone()]] {
            let mut all = pair.to_vec();
            all.extend(others.clone());
            assert_eq!(
                addresses(&without_extras(all)),
                [("eth0", [192, 168, 8, 121]), ("eth0", [10, 0, 0, 5]), ("wlan0", [192, 168, 8, 77])]
            );
        }
        // Two of one network: the first, which the system sends from.
        let second = found("eth0", [192, 168, 8, 200], 24);
        assert_eq!(addresses(&without_extras(vec![ours, second])), [("eth0", [192, 168, 8, 121])]);
        // A host address by itself is an adapter's own (a tunnel's).
        assert_eq!(addresses(&without_extras(vec![found("tun0", [10, 8, 0, 2], 32)])), [("tun0", [10, 8, 0, 2])]);
    }

    #[test]
    fn an_address_beside_ours_is_on_the_same_adapter_and_in_our_network() {
        let ours = interface([192, 168, 8, 121], 24);
        let all = [
            found("lo", [127, 0, 0, 1], 8),
            found("eth0", [192, 168, 8, 121], 24),
            found("wlan0", [192, 168, 8, 77], 24),
            found("eth0", [10, 0, 0, 5], 24),
        ];
        assert_eq!(beside(&ours, &all), None);
        let mut with = all.to_vec();
        with.push(found("eth0", [192, 168, 8, 254], 32));
        assert_eq!(beside(&ours, &with), Some(Ipv4Addr::new(192, 168, 8, 254)));
    }

    #[test]
    fn the_addresses_tried_come_from_the_top_of_our_network() {
        let octets = |interface: &Interface| candidates(interface).iter().map(Ipv4Addr::octets).collect::<Vec<_>>();
        assert_eq!(
            octets(&interface([192, 168, 8, 252], 24)),
            [[192, 168, 8, 254], [192, 168, 8, 253], [192, 168, 8, 251], [192, 168, 8, 250], [192, 168, 8, 249], [192, 168, 8, 248]],
            "ours is not among them"
        );
        // Where players give themselves addresses, the last 256 are kept
        // free by the standard (RFC 3927).
        assert_eq!(octets(&interface([169, 254, 20, 2], 16)).first(), Some(&[169, 254, 254, 254]));
        assert_eq!(octets(&interface([10, 1, 2, 3], 8)).first(), Some(&[10, 0, 254, 254]));
        // Small networks: what there is, and never the broadcast.
        assert_eq!(octets(&interface([10, 0, 0, 1], 30)), [[10, 0, 0, 2]]);
        let none: [[u8; 4]; 0] = [];
        assert_eq!(octets(&interface([10, 0, 0, 1], 32)), none);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_neighbour_table_says_which_addresses_were_answered_for() {
        let table = "\
IP address       HW type     Flags       HW address            Mask     Device
192.168.8.132    0x1         0x2         c8:3d:fc:03:0d:57     *        enp10s0
192.168.8.254    0x1         0x0         00:00:00:00:00:00     *        enp10s0
192.168.8.253    0x1         0x6         94:83:c4:b7:8d:bd     *        enp10s0
";
        assert_eq!(answered(table), [Ipv4Addr::new(192, 168, 8, 132), Ipv4Addr::new(192, 168, 8, 253)]);
    }

    #[test]
    fn an_address_goes_with_its_last_holder_and_only_if_we_added_it() {
        // An adapter there is none of: taking an address off it fails and
        // is put in the log, and the list still says what is held.
        let address = Ipv4Addr::new(192, 0, 2, 254);
        let of = |id| ADDED.lock().iter().find(|one| one.id == id).map(|one| one.holders);
        ADDED.lock().push(Added { id: u64::MAX, adapter: "no-such-adapter".to_owned(), address, holders: 2 });
        drop(Held::existing(address));
        assert_eq!(of(u64::MAX), Some(2), "one that was there already is not ours to take");
        drop(Held { address, added: Some(u64::MAX) });
        assert_eq!(of(u64::MAX), Some(1));
        drop(Held { address, added: Some(u64::MAX) });
        assert_eq!(of(u64::MAX), None);
        // Held since before a reconnect, which took it away: nothing to do.
        drop(Held { address, added: Some(u64::MAX) });
    }
}
