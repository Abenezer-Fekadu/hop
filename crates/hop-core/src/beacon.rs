//! Finds devices where multicast doesn't get through.
//!
//! Many routers don't pass multicast between Wi-Fi devices, and firewalls on
//! computers drop it. So besides mDNS, Hop asks every address of the local
//! network directly, on a port of its own. A device behind a firewall is found
//! too: it asks first, so its firewall lets the answers in.
//!
//! As with mDNS, nothing here is proof of who a device is. That comes from the
//! encrypted connection and the number both people compare.

use std::{
    collections::HashMap,
    net::{Ipv4Addr, SocketAddr, SocketAddrV4},
    sync::{Arc, Mutex},
    time::Duration,
};

use iroh::EndpointId;
use serde::{Deserialize, Serialize};
use tokio::{net::UdpSocket, time::Instant};

const PORT: u16 = 47653;
/// Silence after which a device counts as gone: three missed questions.
pub const GONE: Duration = Duration::from_secs(35);
const ASK_EVERY: Duration = Duration::from_secs(10);
/// Asking every address is brief but wakes the radio, so it gets rarer.
const SWEEPS: [u64; 4] = [0, 3, 10, 25];
const SWEEP_ALONE: Duration = Duration::from_secs(60);
const SWEEP_IN_COMPANY: Duration = Duration::from_secs(300);
/// More devices than any home has, so nobody can fill the memory.
const MAX_DEVICES: usize = 200;
const MAX_IPS: usize = 8;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Who {
    pub id: EndpointId,
    /// Where this device's encrypted connections arrive.
    pub port: u16,
    pub platform: String,
    pub name: String,
    /// The addresses this device knows as its own, see [`Who::reached_at`].
    #[serde(default)]
    pub ips: Vec<Ipv4Addr>,
}

impl Who {
    /// Where to connect, after a packet from `from`. If the device doesn't know
    /// that address, something in between rewrote it, and it may work in one
    /// direction only. Then its own addresses are the better guess.
    pub fn reached_at(&self, from: Ipv4Addr) -> Vec<Ipv4Addr> {
        let own = || self.ips.iter().copied().filter(|ip| is_nearby(*ip));
        if own().any(|ip| ip == from) || own().next().is_none() {
            return vec![from];
        }
        own().take(MAX_IPS).collect()
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct Packet {
    hop: u8,
    /// Wants an answer.
    #[serde(default)]
    ask: bool,
    /// About to connect, and asks for a packet back, which opens firewalls.
    #[serde(default)]
    knock: bool,
    /// Missing when the sender is hidden.
    who: Option<Who>,
}

pub enum Heard {
    Device(Who, Ipv4Addr),
    Knock(Who, Ipv4Addr),
}

#[derive(Debug, Clone)]
pub struct Beacon {
    socket: Arc<UdpSocket>,
    me: Who,
    /// Changes with the network.
    ips: Arc<Mutex<Vec<Ipv4Addr>>>,
    visible: bool,
}

impl Beacon {
    pub fn open(me: Who, visible: bool) -> std::io::Result<Self> {
        use socket2::{Domain, Protocol, Socket, Type};
        let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
        // Lets the app and the command line tool run side by side.
        socket.set_reuse_address(true)?;
        socket.set_broadcast(true)?;
        socket.set_nonblocking(true)?;
        let any = |port| SocketAddr::from((Ipv4Addr::UNSPECIFIED, port)).into();
        // On another port this device still finds others, just not the reverse.
        socket.bind(&any(PORT)).or_else(|_| socket.bind(&any(0)))?;
        Ok(Self {
            socket: Arc::new(UdpSocket::from_std(socket.into())?),
            me,
            ips: Arc::new(Mutex::new(own_ips())),
            visible,
        })
    }

    async fn tell(&self, to: SocketAddrV4, ask: bool, knock: bool) {
        let who = (self.visible || knock).then(|| Who {
            ips: self.ips.lock().unwrap().clone(),
            ..self.me.clone()
        });
        let packet = Packet {
            hop: 1,
            ask,
            knock,
            who,
        };
        let bytes = serde_json::to_vec(&packet).expect("plain data");
        // An address nobody has is the normal case.
        self.socket.send_to(&bytes, to).await.ok();
    }

    /// Before connecting: has the other device send something this way.
    pub async fn knock(&self, ip: Ipv4Addr) {
        self.tell(SocketAddrV4::new(ip, PORT), false, true).await;
    }

    async fn sweep(self) {
        for net in networks() {
            for (n, ip) in net.others().enumerate() {
                self.tell(SocketAddrV4::new(ip, PORT), true, false).await;
                if n % 16 == 15 {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            }
        }
    }

    /// Asks around until dropped. `kick` starts over, after a network change.
    pub async fn run(&self, kick: &tokio::sync::Notify, mut heard: impl FnMut(Heard)) {
        let mut buffer = [0; 1024];
        let mut peers: HashMap<EndpointId, (Ipv4Addr, Instant)> = HashMap::new();
        let mut began = Instant::now();
        let mut swept: Option<Instant> = None;
        let mut asked: Option<Instant> = None;
        let mut tick = tokio::time::interval(Duration::from_secs(1));
        loop {
            tokio::select! {
                got = self.socket.recv_from(&mut buffer) => {
                    let Ok((n, SocketAddr::V4(from))) = got else {
                        // Windows reports here that an earlier packet found nobody.
                        tokio::time::sleep(Duration::from_millis(1)).await;
                        continue;
                    };
                    let Ok(packet) = serde_json::from_slice::<Packet>(&buffer[..n]) else { continue };
                    if packet.hop != 1 || !is_local(*from.ip()) || packet.who.as_ref().is_some_and(|w| w.id == self.me.id) {
                        continue;
                    }
                    if packet.ask && self.visible {
                        self.tell(from, false, false).await;
                    }
                    match packet.who {
                        Some(who) if packet.knock => heard(Heard::Knock(who, *from.ip())),
                        Some(who) if peers.contains_key(&who.id) || peers.len() < MAX_DEVICES => {
                            peers.insert(who.id, (*from.ip(), Instant::now()));
                            heard(Heard::Device(who, *from.ip()));
                        }
                        _ => {}
                    }
                }
                _ = kick.notified() => {
                    peers.clear();
                    began = Instant::now();
                    (swept, asked) = (None, None);
                }
                _ = tick.tick() => {
                    peers.retain(|_, (_, last)| last.elapsed() < GONE);
                    if asked.is_none_or(|t| t.elapsed() >= ASK_EVERY) {
                        asked = Some(Instant::now());
                        *self.ips.lock().unwrap() = own_ips();
                        for net in networks() {
                            self.tell(SocketAddrV4::new(net.broadcast(), PORT), true, false).await;
                        }
                        for (ip, _) in peers.values() {
                            self.tell(SocketAddrV4::new(*ip, PORT), true, false).await;
                        }
                    }
                    let every = if peers.is_empty() { SWEEP_ALONE } else { SWEEP_IN_COMPANY };
                    let due = |last: Instant| {
                        last.elapsed() >= every
                            || SWEEPS.iter().map(|s| began + Duration::from_secs(*s)).any(|t| last < t && t <= Instant::now())
                    };
                    if swept.is_none_or(due) {
                        swept = Some(Instant::now());
                        tokio::spawn(self.clone().sweep());
                    }
                }
            }
        }
    }
}

fn is_local(ip: Ipv4Addr) -> bool {
    // An emulated phone reaches this computer through its loopback address.
    is_nearby(ip) || ip.is_loopback()
}

fn is_nearby(ip: Ipv4Addr) -> bool {
    ip.is_private() || ip.is_link_local()
}

fn own_ips() -> Vec<Ipv4Addr> {
    let all = if_addrs::get_if_addrs().unwrap_or_default();
    let ips = all.iter().filter_map(|i| match i.ip() {
        std::net::IpAddr::V4(ip) if is_nearby(ip) => Some(ip),
        _ => None,
    });
    ips.take(MAX_IPS).collect()
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Net {
    ip: Ipv4Addr,
    prefix: u8,
}

impl Net {
    fn mask(prefix: u8) -> u32 {
        u32::MAX.checked_shl(32 - u32::from(prefix)).unwrap_or(0)
    }

    fn broadcast(self) -> Ipv4Addr {
        (u32::from(self.ip) | !Self::mask(self.prefix)).into()
    }

    /// Every other address nearby: the 256 around this one in a larger network.
    fn others(self) -> impl Iterator<Item = Ipv4Addr> {
        let mask = Self::mask(self.prefix.max(24));
        let first = u32::from(self.ip) & mask;
        (first + 1..first | !mask)
            .map(Ipv4Addr::from)
            .filter(move |ip| *ip != self.ip)
    }
}

/// The home or office networks this device is on, without tunnels, containers
/// and mobile data.
fn networks() -> Vec<Net> {
    const SKIP: [&str; 11] = [
        "tun", "tap", "wg", "docker", "br-", "veth", "virbr", "rmnet", "ccmni", "ppp", "utun",
    ];
    let all = if_addrs::get_if_addrs().unwrap_or_default();
    all.iter()
        .filter(|i| !SKIP.iter().any(|s| i.name.starts_with(s)))
        .filter_map(|i| match &i.addr {
            if_addrs::IfAddr::V4(a) if is_nearby(a.ip) => Some(Net {
                ip: a.ip,
                prefix: u32::from(a.netmask).count_ones() as u8,
            }),
            _ => None,
        })
        .filter(|n| (8..=30).contains(&n.prefix))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asks_the_neighbours_only() {
        let net = |ip: [u8; 4], prefix| Net {
            ip: ip.into(),
            prefix,
        };
        let home = net([192, 168, 1, 20], 24);
        assert_eq!(home.broadcast(), Ipv4Addr::new(192, 168, 1, 255));
        let all: Vec<_> = home.others().collect();
        assert_eq!(all.len(), 253);
        assert!(!all.contains(&home.ip) && !all.contains(&home.broadcast()));
        // A huge network isn't searched as a whole.
        let office = net([10, 3, 7, 9], 8);
        assert_eq!(office.broadcast(), Ipv4Addr::new(10, 255, 255, 255));
        assert!(office.others().all(|ip| ip.octets()[..3] == [10, 3, 7]));
        assert_eq!(net([192, 168, 1, 1], 30).others().count(), 1);
    }

    #[test]
    fn a_rewritten_address_is_not_used() {
        let ip = |d| Ipv4Addr::new(192, 168, 1, d);
        let who = |ips: &[Ipv4Addr]| Who {
            id: iroh::SecretKey::from_bytes(&[7; 32]).public(),
            port: 1,
            platform: "linux".into(),
            name: "x".into(),
            ips: ips.to_vec(),
        };
        assert_eq!(who(&[ip(5), ip(6)]).reached_at(ip(6)), [ip(6)]);
        assert_eq!(who(&[ip(5), ip(6)]).reached_at(ip(9)), [ip(5), ip(6)]);
        assert_eq!(who(&[]).reached_at(ip(9)), [ip(9)]);
        // Never sends anyone to an address on the internet.
        assert_eq!(who(&[[8, 8, 8, 8].into()]).reached_at(ip(9)), [ip(9)]);
    }

    #[test]
    fn a_packet_fits_and_strangers_data_is_refused() {
        let who = Who {
            id: iroh::SecretKey::from_bytes(&[7; 32]).public(),
            port: 1,
            platform: "android".into(),
            name: "\"".repeat(120),
            ips: vec![Ipv4Addr::new(192, 168, 100, 100); MAX_IPS],
        };
        let packet = Packet {
            hop: 1,
            ask: true,
            knock: false,
            who: Some(who),
        };
        assert!(serde_json::to_vec(&packet).unwrap().len() < 1024);
        assert!(serde_json::from_slice::<Packet>(b"{\"hop\":1,\"who\":{\"id\":\"x\"}}").is_err());
    }
}
