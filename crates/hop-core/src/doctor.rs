//! Self-tests in the order a connection depends on them, each with a fix a
//! person can act on.

use std::{
    net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket},
    path::Path,
    time::{Duration, Instant},
};

use iroh::{Endpoint, EndpointAddr, EndpointId, RelayMode, Watcher, endpoint::presets};
use serde::Serialize;
use tokio::time::timeout;

use crate::{HopError, Node, PathInfo, Result, logs, node, protocol, ticket};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Ok,
    Warn,
    Fail,
    Skipped,
}

#[derive(Debug, Clone, Serialize)]
pub struct Check {
    pub name: &'static str,
    pub status: Status,
    pub summary: String,
    /// What to do about it, empty when nothing is wrong.
    pub fix: &'static str,
}

fn check(
    name: &'static str,
    status: Status,
    summary: impl Into<String>,
    fix: &'static str,
) -> Check {
    Check {
        name,
        status,
        summary: summary.into(),
        fix: if matches!(status, Status::Ok | Status::Skipped) {
            ""
        } else {
            fix
        },
    }
}

/// Runs every check at once. Takes about ten seconds at worst.
pub async fn run(node: &Node) -> Vec<Check> {
    let downloads = node.settings().download_dir;
    let (storage, multicast, internet, speed) = tokio::join!(
        blocking(move || storage(&downloads)),
        blocking(multicast),
        internet(node),
        speed(),
    );
    vec![
        storage,
        local_network(),
        discovery(node, multicast),
        internet,
        speed,
    ]
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    tokio::task::spawn_blocking(f)
        .await
        .expect("check panicked")
}

fn storage(dir: &Path) -> Check {
    const NAME: &str = "Download folder";
    const FIX: &str = "Choose another download folder in Settings.";
    let probe = dir.join(".hop-write-test");
    let written = std::fs::create_dir_all(dir).and_then(|_| std::fs::write(&probe, b"hop"));
    std::fs::remove_file(&probe).ok();
    if let Err(e) = written {
        return check(
            NAME,
            Status::Fail,
            format!("Hop can't save files there: {e}"),
            FIX,
        );
    }
    match fs4::available_space(dir) {
        Ok(free) if free < 1 << 30 => check(
            NAME,
            Status::Warn,
            format!("Only {} MB free", free >> 20),
            "Free up space, or choose a folder on another drive in Settings.",
        ),
        Ok(free) => check(
            NAME,
            Status::Ok,
            format!("Writable, {} GB free", free >> 30),
            FIX,
        ),
        Err(_) => check(NAME, Status::Ok, "Writable", FIX),
    }
}

fn local_network() -> Check {
    const NAME: &str = "Local network";
    let all = if_addrs::get_if_addrs().unwrap_or_default();
    let usable: Vec<_> = all
        .iter()
        .filter(|i| !i.is_loopback() && !i.is_link_local())
        .collect();
    let vpn = usable.iter().any(|i| {
        let n = i.name.to_lowercase();
        [
            "tun",
            "tap",
            "utun",
            "wg",
            "ppp",
            "tailscale",
            "zt",
            "nordlynx",
        ]
        .iter()
        .any(|p| n.starts_with(p))
    });
    if usable.is_empty() {
        check(
            NAME,
            Status::Fail,
            "This device isn't on a network",
            "Turn on Wi-Fi, plug in a cable, or start a hotspot on one of the devices.",
        )
    } else if vpn {
        check(
            NAME,
            Status::Warn,
            "Connected, and a VPN seems to be on",
            "If devices can't see each other, pause the VPN or allow local network access in its settings.",
        )
    } else {
        check(NAME, Status::Ok, "Connected", "")
    }
}

/// Whether this machine can send and hear multicast at all, which nearby
/// discovery needs. It can't see what the router does with it.
fn multicast() -> std::io::Result<()> {
    const GROUP: Ipv4Addr = Ipv4Addr::new(239, 255, 72, 80);
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
    socket.join_multicast_v4(&GROUP, &Ipv4Addr::UNSPECIFIED)?;
    socket.set_multicast_loop_v4(true)?;
    socket.set_read_timeout(Some(Duration::from_secs(1)))?;
    socket.send_to(b"hop", (GROUP, socket.local_addr()?.port()))?;
    socket.recv_from(&mut [0; 8]).map(drop)
}

fn discovery(node: &Node, multicast: std::io::Result<()>) -> Check {
    const NAME: &str = "Nearby devices";
    const FIX: &str = "Allow Hop through the firewall and give it local network permission. Until then, connect with a Hop code.";
    if !node.discovery_running() {
        return check(NAME, Status::Fail, "Discovery couldn't start", FIX);
    }
    if let Err(e) = multicast {
        return check(
            NAME,
            Status::Warn,
            format!("Multicast is blocked on this device, so finding others can take longer: {e}"),
            FIX,
        );
    }
    match (node.nearby().len(), node.settings().discoverable) {
        (_, false) => check(
            NAME,
            Status::Warn,
            "This device is hidden from others",
            "Turn on \"Visible to nearby devices\" in Settings.",
        ),
        (0, _) => check(
            NAME,
            Status::Warn,
            "Discovery works here, but no other device has been found",
            "Open Hop on the other device, join the same Wi-Fi and turn off any VPN. Guest and office networks often keep devices apart; use a Hop code there.",
        ),
        (1, _) => check(NAME, Status::Ok, "1 device found", ""),
        (n, _) => check(NAME, Status::Ok, format!("{n} devices found"), ""),
    }
}

async fn internet(node: &Node) -> Check {
    const NAME: &str = "Beyond this network";
    if !node.settings().internet {
        return check(NAME, Status::Skipped, "Turned off in Settings", "");
    }
    let endpoint = node.endpoint();
    if timeout(Duration::from_secs(8), endpoint.online())
        .await
        .is_ok()
    {
        return check(NAME, Status::Ok, "Relay reachable", "");
    }
    let why = endpoint
        .home_relay_status()
        .get()
        .iter()
        .find_map(|r| r.last_error().map(|e| e.to_string()));
    tracing::warn!(why, "no relay reachable");
    check(
        NAME,
        Status::Warn,
        "No relay reachable, so only devices on this network will work",
        "Check the internet connection. Company firewalls may block it; try a phone hotspot.",
    )
}

/// Encrypts and moves data within this device for a second. This is the
/// ceiling the hardware allows; real transfers are also limited by Wi-Fi.
async fn speed() -> Check {
    const NAME: &str = "Device speed";
    const FIX: &str = "Close heavy apps, or plug in the charger if battery saver is on.";
    match timeout(Duration::from_secs(8), measure(Duration::from_secs(1))).await {
        Ok(Ok(rate)) => {
            let mb = rate / 1e6;
            let status = if mb < 50.0 { Status::Warn } else { Status::Ok };
            check(
                NAME,
                status,
                format!("Can encrypt and move {mb:.0} MB per second"),
                FIX,
            )
        }
        Ok(Err(e)) => check(
            NAME,
            Status::Fail,
            format!("The self-test failed: {e}"),
            "Security software may be blocking Hop. Allow it, then try again.",
        ),
        Err(_) => check(
            NAME,
            Status::Fail,
            "The self-test timed out",
            "Security software may be blocking Hop. Allow it, then try again.",
        ),
    }
}

async fn measure(
    length: Duration,
) -> std::result::Result<f64, Box<dyn std::error::Error + Send + Sync>> {
    const ALPN: &[u8] = b"hop/speed/1";
    let bind = || async {
        let b = Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .clear_ip_transports()
            .bind_addr("127.0.0.1:0")?;
        let b = b
            .alpns(vec![ALPN.to_vec()])
            .transport_config(node::transport());
        Ok::<_, Box<dyn std::error::Error + Send + Sync>>(b.bind().await?)
    };
    let (a, b) = (bind().await?, bind().await?);
    let addr = b
        .bound_sockets()
        .into_iter()
        .fold(EndpointAddr::new(b.id()), |x, s| x.with_ip_addr(s));
    let server = b.clone();
    let receiver = tokio::spawn(async move {
        let conn = server.accept().await.ok_or("closed")?.await?;
        let mut r = conn.accept_uni().await?;
        let (start, mut total) = (Instant::now(), 0usize);
        while let Some(c) = r.read_chunk(1 << 20).await? {
            total += c.len();
        }
        Ok::<_, Box<dyn std::error::Error + Send + Sync>>(
            total as f64 / start.elapsed().as_secs_f64(),
        )
    });
    let conn = a.connect(addr, ALPN).await?;
    let mut s = conn.open_uni().await?;
    let block = bytes::Bytes::from(vec![7u8; 512 * 1024]);
    let start = Instant::now();
    while start.elapsed() < length {
        s.write_chunk(block.clone()).await?;
    }
    s.finish()?;
    let rate = receiver.await??;
    tokio::join!(a.close(), b.close());
    Ok(rate)
}

#[derive(Debug, Clone, Serialize)]
pub struct Probe {
    pub connect_ms: u64,
    pub path: Option<PathInfo>,
}

/// Connects to one device without sending anything, to find out whether and
/// how it can be reached.
pub async fn probe(node: &Node, to: &str) -> Result<Probe> {
    let addr = match to.trim().parse::<EndpointId>() {
        Ok(id) => EndpointAddr::new(id),
        Err(_) => ticket::decode(to)?,
    };
    let start = Instant::now();
    let connect = node.endpoint().connect(addr, protocol::ALPN);
    let conn = timeout(Duration::from_secs(20), connect)
        .await
        .map_err(|_| HopError::Unreachable("connecting timed out".into()))?
        .map_err(|e| HopError::Unreachable(format!("{e:#}")))?;
    let connect_ms = start.elapsed().as_millis() as u64;
    // A connection can start on a relay and move to a direct path.
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let path = node::path_info(&conn);
    conn.close(protocol::close::DONE.into(), b"probe");
    Ok(Probe { connect_ms, path })
}

/// A plain-text report that is safe to post in public.
pub fn report(node: &Node, checks: &[Check]) -> String {
    let s = node.settings();
    let mut out = format!(
        "Hop {} on {} {}\nInternet: {}  Visible: {}  Trusted devices: {}\n\n",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        s.internet,
        s.discoverable,
        node.known().iter().filter(|d| d.trusted).count(),
    );
    for c in checks {
        out += &format!("[{:?}] {}: {}\n", c.status, c.name, c.summary);
    }
    out += "\nRecent log\n";
    out += &logs::tail(node.data_dir(), 200);
    redact(&out)
}

/// Hides IP addresses and the user's home folder, which names the user.
fn redact(text: &str) -> String {
    let home = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE"));
    let text = match home {
        Ok(h) if h.len() > 1 => text.replace(&h, "~"),
        _ => text.to_string(),
    };
    let address = |c: char| c.is_ascii_hexdigit() || matches!(c, '.' | ':' | '[' | ']' | '%');
    let mut out = String::with_capacity(text.len());
    let mut word = String::new();
    let flush = |word: &mut String, out: &mut String| {
        let core = word.trim_end_matches(['.', ':']);
        let bare = core
            .trim_matches(['[', ']'])
            .split('%')
            .next()
            .unwrap_or("");
        let is_ip = |s: &str| s.parse::<IpAddr>().is_ok() || s.parse::<SocketAddr>().is_ok();
        if core.len() > 3 && (is_ip(core) || is_ip(bare) || is_ip(core.trim_start_matches('['))) {
            out.push_str("<ip>");
            out.push_str(&word[core.len()..]);
        } else {
            out.push_str(word);
        }
        word.clear();
    };
    for c in text.chars() {
        if address(c) {
            word.push(c);
        } else {
            flush(&mut word, &mut out);
            out.push(c);
        }
    }
    flush(&mut word, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_addresses_only() {
        let text =
            "12:30:01 dial 192.168.1.20:4433, then [fe80::1]:99 and 2001:db8::5. v0.1.0 face";
        assert_eq!(
            redact(text),
            "12:30:01 dial <ip>, then <ip> and <ip>. v0.1.0 face"
        );
    }
}
