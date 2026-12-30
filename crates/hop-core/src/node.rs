use std::{
    collections::{BTreeMap, HashMap},
    net::{Ipv4Addr, SocketAddr},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use futures_util::StreamExt;
use iroh::{
    Endpoint, EndpointAddr, EndpointId, RelayMode, TransportAddr, Watcher,
    address_lookup::{EndpointInfo, MemoryLookup},
    endpoint::{Connection, QuicTransportConfig, RecvStream, SendStream, VarInt, presets},
};
use iroh_mdns_address_lookup::DiscoveryEvent;
use serde::{Deserialize, Serialize};
use tokio::{
    sync::{Semaphore, broadcast, oneshot, watch},
    time::{Instant, timeout},
};
use tokio_util::sync::CancellationToken;

use crate::{
    beacon::{self, Beacon, Heard},
    discovery::{self, NamedMdns},
    error::{HopError, Result},
    protocol::{self as proto, Hello, Item, Notice, Offer, Reply, Reveal, close},
    store::{Known, Record, Settings, Store},
    ticket, transfer,
};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(15);
const DECISION_TIMEOUT: Duration = Duration::from_secs(180);
const RECONNECTS: u32 = 6;
/// A connection that held this long earns a fresh set of retries.
const STEADY: Duration = Duration::from_secs(30);
/// How long a receiver waits for a dropped sender to come back.
const COMEBACK: Duration = Duration::from_secs(90);
/// Strangers that may be asking for attention at the same time.
const MAX_STRANGERS: usize = 4;
const PARTIAL_DIR: &str = ".hop-partial";
const PARTIAL_MAX_AGE: Duration = Duration::from_secs(7 * 24 * 3600);

pub type TransferId = String;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Network {
    /// Follow the user's settings.
    Normal,
    /// This machine only. For tests and the self-test.
    Loopback,
}

pub struct Config {
    pub data_dir: PathBuf,
    /// Used on first start, before the user has changed anything.
    pub defaults: Settings,
    pub network: Network,
    /// The kind of device, as others are told: the system, or "androidtv".
    pub platform: String,
    /// Opens the `uri` of [`Shared`] entries. Needed on Android, where picked
    /// files are handles rather than paths.
    pub opener: Option<Opener>,
}

pub type Opener = Arc<dyn Fn(&str) -> std::io::Result<std::fs::File> + Send + Sync>;

/// One file or folder behind a handle.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Shared {
    pub uri: String,
    /// Relative path the receiver sees, separated by `/`.
    pub path: String,
    pub size: u64,
    pub modified: Option<u64>,
    #[serde(default)]
    pub dir: bool,
    /// A small picture for the sender's own screen. It isn't sent.
    #[serde(default)]
    pub thumb: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Outgoing {
    Path { path: PathBuf },
    Text { text: String },
    Shared { entries: Vec<Shared> },
}

#[derive(Debug, Clone, Serialize)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub platform: String,
    pub trusted: bool,
    pub favorite: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Peer {
    pub id: String,
    pub name: String,
    pub platform: String,
    pub trusted: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ItemSummary {
    pub files: usize,
    /// Folders the user picked, not the ones inside them.
    pub folders: usize,
    pub texts: usize,
    pub bytes: u64,
    /// A few names to show; the full list can be very long.
    pub names: Vec<String>,
    /// Files by lowercase extension, for icons and labels.
    pub types: BTreeMap<String, usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PathKind {
    Direct,
    Relay,
}

#[derive(Debug, Clone, Serialize)]
pub struct PathInfo {
    pub kind: PathKind,
    pub rtt_ms: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    Nearby {
        devices: Vec<Device>,
    },
    /// Both people should see this same code. `respond` is only expected on
    /// the sending side; the receiver answers the offer that follows.
    Verify {
        id: TransferId,
        peer: Peer,
        code: String,
        sending: bool,
    },
    Offer {
        id: TransferId,
        peer: Peer,
        code: String,
        summary: ItemSummary,
    },
    Started {
        id: TransferId,
        peer: Peer,
        sending: bool,
        summary: ItemSummary,
    },
    Progress {
        id: TransferId,
        moved: u64,
        total: u64,
        bytes_per_sec: u64,
        path: Option<PathInfo>,
    },
    /// These files are complete and in the download folder, while others are
    /// still on their way. After a reconnect, earlier ones are named again.
    Arrived {
        id: TransferId,
        paths: Vec<PathBuf>,
    },
    Reconnecting {
        id: TransferId,
        attempt: u32,
    },
    /// Either side can pause; it continues when neither wants it paused.
    Paused {
        id: TransferId,
        here: bool,
        there: bool,
    },
    Finished {
        id: TransferId,
        paths: Vec<PathBuf>,
        texts: Vec<String>,
        seconds: f64,
    },
    Failed {
        id: TransferId,
        code: String,
        message: String,
        hint: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    Accept,
    AcceptAndTrust,
    Decline,
}

/// Whether a transfer is on hold, by this side's wish or the other's.
#[derive(Default)]
pub(crate) struct Pause {
    here: watch::Sender<bool>,
    there: watch::Sender<bool>,
}

impl Pause {
    /// Returns once this side doesn't want to wait. A receiver that held back
    /// for the other side too could fill the connection with unread data, and
    /// the word to continue wouldn't fit through.
    pub(crate) async fn wait_here(&self) {
        self.here.subscribe().wait_for(|on| !on).await.ok();
    }

    /// Returns once neither side wants to wait.
    pub(crate) async fn wait(&self) {
        while *self.here.borrow() || *self.there.borrow() {
            for side in [&self.here, &self.there] {
                side.subscribe().wait_for(|on| !on).await.ok();
            }
        }
    }
}

/// What the user can do to a running transfer.
#[derive(Default)]
struct Control {
    cancel: CancellationToken,
    pause: Pause,
}

/// A receive that may be resumed by the same peer without asking again.
#[derive(Clone)]
struct Session {
    /// Stays the same across reconnects, so the user sees one transfer.
    id: TransferId,
    control: Arc<Control>,
    current: CancellationToken,
    lock: Arc<tokio::sync::Mutex<()>>,
    accepted: Option<Instant>,
}

struct Inner {
    platform: String,
    data_dir: PathBuf,
    store: Store,
    endpoint: Endpoint,
    mdns: Option<NamedMdns>,
    beacon: Option<Beacon>,
    /// Where the beacon heard other devices.
    heard: MemoryLookup,
    /// Makes the beacon ask around again right away.
    kick: tokio::sync::Notify,
    closing: CancellationToken,
    /// Counts network changes, so discovery can follow along.
    generation: tokio::sync::watch::Sender<u64>,
    opener: Option<Opener>,
    network: Network,
    settings: Mutex<Settings>,
    known: Mutex<Vec<Known>>,
    history: Mutex<Vec<Record>>,
    /// Started transfers, on their way to becoming history.
    running: Mutex<HashMap<TransferId, Record>>,
    nearby: Mutex<HashMap<EndpointId, Seen>>,
    events: broadcast::Sender<Event>,
    pending: Mutex<HashMap<TransferId, oneshot::Sender<Decision>>>,
    active: Mutex<HashMap<TransferId, Arc<Control>>>,
    sessions: Mutex<HashMap<(EndpointId, blake3::Hash), Session>>,
    strangers: Arc<Semaphore>,
}

/// A running Hop device. Cheap to clone.
/// A device on this network, found in either of two ways or both.
struct Seen {
    /// Platform and name.
    label: (String, String),
    mdns: bool,
    beacon: Option<Instant>,
}

#[derive(Clone)]
pub struct Node(Arc<Inner>);

pub(crate) fn transport() -> QuicTransportConfig {
    // Windows sized for fast LANs: 1 Gbit/s at 100 ms is about 12 MB in flight.
    QuicTransportConfig::builder()
        .stream_receive_window(VarInt::from_u32(16 << 20))
        .receive_window(VarInt::from_u32(64 << 20))
        .send_window(32 << 20)
        .max_concurrent_uni_streams(VarInt::from_u32(transfer::PARALLEL as u32 * 2))
        // One for the transfer, one to say goodbye.
        .max_concurrent_bidi_streams(VarInt::from_u32(2))
        .keep_alive_interval(Duration::from_secs(4))
        .max_idle_timeout(Some(Duration::from_secs(20).try_into().expect("fits")))
        .build()
}

impl Node {
    pub async fn start(config: Config) -> Result<Self> {
        let store = Store::open(&config.data_dir)?;
        let settings = store.settings()?.unwrap_or(config.defaults);
        let known = store.devices()?;
        let history = store.history();
        let key = store.secret_key()?;
        let start = |e: &dyn std::fmt::Display| HopError::Start(e.to_string());

        let builder = match config.network {
            Network::Loopback => Endpoint::builder(presets::Minimal)
                .relay_mode(RelayMode::Disabled)
                .clear_ip_transports()
                .bind_addr("127.0.0.1:0")
                .map_err(|e| start(&e))?,
            Network::Normal if settings.internet => Endpoint::builder(presets::N0).proxy_from_env(),
            Network::Normal => Endpoint::builder(presets::Minimal).relay_mode(RelayMode::Disabled),
        };
        let endpoint = builder
            .secret_key(key)
            .alpns(vec![proto::ALPN.to_vec()])
            .transport_config(transport())
            .bind()
            .await
            .map_err(|e| start(&e))?;

        let mdns = if config.network == Network::Normal {
            // Discovery is a convenience: without it, Hop codes still work.
            let label = discovery::label(&config.platform, &settings.device_name);
            match NamedMdns::new(endpoint.id(), label, settings.discoverable) {
                Ok(mdns) => {
                    if let Ok(services) = endpoint.address_lookup() {
                        services.add(mdns.clone());
                    }
                    Some(mdns)
                }
                Err(e) => {
                    tracing::warn!("nearby discovery is off: {e}");
                    None
                }
            }
        } else {
            None
        };
        let heard = MemoryLookup::with_provenance("beacon");
        let port = endpoint
            .bound_sockets()
            .iter()
            .find(|a| a.is_ipv4())
            .map(SocketAddr::port);
        let beacon = match port {
            Some(port) if config.network == Network::Normal => {
                if let Ok(services) = endpoint.address_lookup() {
                    services.add(heard.clone());
                }
                let me = beacon::Who {
                    id: endpoint.id(),
                    port,
                    platform: config.platform.clone(),
                    name: discovery::short(&settings.device_name).into(),
                    ips: Vec::new(),
                };
                Beacon::open(me, settings.discoverable)
                    .inspect_err(|e| tracing::warn!("asking around is off: {e}"))
                    .ok()
            }
            _ => None,
        };

        let node = Self(Arc::new(Inner {
            data_dir: config.data_dir,
            platform: config.platform,
            store,
            endpoint,
            mdns,
            beacon,
            heard,
            kick: tokio::sync::Notify::new(),
            closing: CancellationToken::new(),
            generation: tokio::sync::watch::channel(0).0,
            opener: config.opener,
            network: config.network,
            settings: Mutex::new(settings),
            known: Mutex::new(known),
            history: Mutex::new(history),
            running: Mutex::default(),
            nearby: Mutex::default(),
            events: broadcast::channel(4096).0,
            pending: Mutex::default(),
            active: Mutex::default(),
            sessions: Mutex::default(),
            strangers: Arc::new(Semaphore::new(MAX_STRANGERS)),
        }));
        tokio::spawn(node.clone().accept_loop());
        tokio::spawn(node.clone().discovery_loop());
        tokio::spawn(node.clone().beacon_loop());
        tokio::spawn(node.clone().network_loop());
        let downloads = node.settings().download_dir;
        tokio::task::spawn_blocking(move || clean_partials(&downloads));
        tracing::info!(id = %node.0.endpoint.id().fmt_short(), "started");
        Ok(node)
    }

    pub fn id(&self) -> String {
        self.0.endpoint.id().to_string()
    }

    pub fn data_dir(&self) -> &Path {
        &self.0.data_dir
    }

    pub(crate) fn endpoint(&self) -> &Endpoint {
        &self.0.endpoint
    }

    pub(crate) fn discovery_running(&self) -> bool {
        self.0.mdns.is_some() || self.0.beacon.is_some()
    }

    pub fn events(&self) -> broadcast::Receiver<Event> {
        self.0.events.subscribe()
    }

    pub fn settings(&self) -> Settings {
        self.0.settings.lock().unwrap().clone()
    }

    /// Saves settings. Name, visibility and internet changes apply on restart.
    pub fn save_settings(&self, new: Settings) -> Result<()> {
        self.0.store.save_settings(&new)?;
        *self.0.settings.lock().unwrap() = new;
        Ok(())
    }

    /// Devices this one has dealt with: favorites first, then the latest.
    pub fn known(&self) -> Vec<Known> {
        let mut list = self.0.known.lock().unwrap().clone();
        list.sort_by_key(|d| std::cmp::Reverse((d.favorite, d.last_used)));
        list
    }

    fn change_known(&self, change: impl FnOnce(&mut Vec<Known>)) -> Result<()> {
        let mut list = self.0.known.lock().unwrap();
        let mut next = list.clone();
        change(&mut next);
        self.0.store.save_devices(&next)?;
        *list = next;
        Ok(())
    }

    pub fn forget(&self, id: &str) -> Result<()> {
        self.change_known(|list| list.retain(|d| d.id.to_string() != id))
    }

    /// Applies what the user decided about a device. Trust can only be taken
    /// away here; giving it needs the number check.
    pub fn edit_device(&self, id: &str, label: &str, favorite: bool, trusted: bool) -> Result<()> {
        self.change_known(|list| {
            if let Some(d) = list.iter_mut().find(|d| d.id.to_string() == id) {
                d.label = label.trim().chars().take(60).collect();
                d.favorite = favorite;
                d.trusted &= trusted;
            }
        })
    }

    /// Notes a device the user has agreed to deal with.
    fn remember(
        &self,
        id: EndpointId,
        hello: &Hello,
        change: impl FnOnce(&mut Known),
    ) -> Result<()> {
        self.change_known(|list| {
            let at = list.iter().position(|d| d.id == id).unwrap_or_else(|| {
                list.push(Known {
                    id,
                    name: String::new(),
                    label: String::new(),
                    platform: String::new(),
                    trusted: false,
                    favorite: false,
                    last_used: 0,
                    addresses: vec![],
                });
                list.len() - 1
            });
            let d = &mut list[at];
            d.name = proto::clean_name(&hello.name);
            d.platform = clean_platform(&hello.platform);
            d.last_used = now();
            change(d);
        })
    }

    fn find_known(&self, id: EndpointId) -> Option<Known> {
        let list = self.0.known.lock().unwrap();
        list.iter().find(|d| d.id == id).cloned()
    }

    fn is_trusted(&self, id: EndpointId) -> bool {
        self.find_known(id).is_some_and(|d| d.trusted)
    }

    /// Past transfers, newest first.
    pub fn history(&self) -> Vec<Record> {
        self.0.history.lock().unwrap().clone()
    }

    fn change_history(&self, change: impl FnOnce(&mut Vec<Record>)) -> Result<()> {
        let mut list = self.0.history.lock().unwrap();
        change(&mut list);
        self.0.store.save_history(&mut list)
    }

    pub fn pin(&self, id: &str, pinned: bool) -> Result<()> {
        self.change_history(|list| {
            if let Some(r) = list.iter_mut().find(|r| r.id == id) {
                r.pinned = pinned;
            }
        })
    }

    /// Removes one record, or every unpinned one. Files stay where they are.
    pub fn clear_history(&self, id: Option<&str>) -> Result<()> {
        self.change_history(|list| list.retain(|r| id.map_or(r.pinned, |id| r.id != id)))
    }

    /// This device's own addresses, to show the user.
    pub fn addresses(&self) -> Vec<String> {
        let addr = self.0.endpoint.addr();
        addr.ip_addrs().map(|a| a.to_string()).collect()
    }

    pub fn nearby(&self) -> Vec<Device> {
        let mut out: Vec<_> = self
            .0
            .nearby
            .lock()
            .unwrap()
            .iter()
            .map(|(id, seen)| {
                let (platform, name) = &seen.label;
                let known = self.find_known(*id);
                Device {
                    id: id.to_string(),
                    name: known
                        .as_ref()
                        .map(|k| k.label.clone())
                        .filter(|l| !l.is_empty())
                        .unwrap_or_else(|| name.clone()),
                    platform: platform.clone(),
                    trusted: known.as_ref().is_some_and(|k| k.trusted),
                    favorite: known.is_some_and(|k| k.favorite),
                }
            })
            .collect();
        out.sort_by(|a, b| (&a.name, &a.id).cmp(&(&b.name, &b.id)));
        out
    }

    /// This device's Hop code, for another device to scan or paste.
    pub fn ticket(&self) -> String {
        let addr = match self.0.network {
            Network::Loopback => EndpointAddr::new(self.0.endpoint.id()).with_addrs(
                self.0
                    .endpoint
                    .bound_sockets()
                    .into_iter()
                    .map(TransportAddr::Ip),
            ),
            Network::Normal => self.0.endpoint.addr(),
        };
        ticket::encode(&addr)
    }

    /// Starts sending to a nearby device id or a Hop code. Progress and
    /// problems arrive as events carrying the returned id.
    pub fn send(&self, to: &str, items: Vec<Outgoing>) -> Result<TransferId> {
        let (addr, from_code) = match to.trim().parse::<EndpointId>() {
            Ok(id) => {
                let last = self.find_known(id).map(|k| k.addresses);
                let last = last.into_iter().flatten().map(TransportAddr::Ip);
                (EndpointAddr::new(id).with_addrs(last), false)
            }
            Err(_) => (ticket::decode(to)?, true),
        };
        if addr.id == self.0.endpoint.id() {
            return Err(HopError::BadTicket);
        }
        let (id, control) = self.track();
        let (node, tid) = (self.clone(), id.clone());
        // Only real paths can be opened again from the history.
        let paths = items.iter().filter_map(|i| match i {
            Outgoing::Path { path } => Some(path.clone()),
            _ => None,
        });
        let paths: Vec<_> = paths.collect();
        tokio::spawn(async move {
            let result = node.run_send(&tid, addr, from_code, items, &control).await;
            node.untrack(&tid);
            node.report(tid, result, paths);
        });
        Ok(id)
    }

    /// Answers a `Verify` (sending side) or an `Offer`.
    pub fn respond(&self, id: &str, decision: Decision) -> bool {
        let waiting = self.0.pending.lock().unwrap().remove(id);
        waiting.is_some_and(|tx| tx.send(decision).is_ok())
    }

    pub fn cancel(&self, id: &str) {
        if let Some(control) = self.0.active.lock().unwrap().get(id) {
            control.cancel.cancel();
        }
    }

    /// Puts a transfer on hold or lets it continue. The other side follows.
    pub fn pause(&self, id: &str, on: bool) {
        let control = self.0.active.lock().unwrap().get(id).cloned();
        if let Some(control) = control
            && control.pause.here.send_replace(on) != on
        {
            self.tell_paused(id, &control.pause);
        }
    }

    fn tell_paused(&self, id: &str, pause: &Pause) {
        self.emit(Event::Paused {
            id: id.into(),
            here: *pause.here.borrow(),
            there: *pause.there.borrow(),
        });
    }

    /// Tell Hop the network may have changed. Needed on Android, where native
    /// code can't notice by itself.
    pub async fn network_changed(&self) {
        self.0.endpoint.network_change().await;
        self.0.kick.notify_one();
    }

    pub async fn shutdown(&self) {
        self.0.closing.cancel();
        self.0.endpoint.close().await;
    }

    fn emit(&self, event: Event) {
        self.0.events.send(event).ok();
    }

    fn track(&self) -> (TransferId, Arc<Control>) {
        let id = data_encoding::HEXLOWER.encode(&proto::random::<8>());
        let control = Arc::new(Control::default());
        let mut active = self.0.active.lock().unwrap();
        active.insert(id.clone(), control.clone());
        (id, control)
    }

    fn untrack(&self, id: &str) {
        self.0.active.lock().unwrap().remove(id);
        self.0.pending.lock().unwrap().remove(id);
    }

    /// Announces a transfer and starts its history record.
    fn begin(&self, id: &str, peer: Peer, sending: bool, summary: ItemSummary) {
        let record = Record {
            id: id.into(),
            at: now(),
            sending,
            peer: peer.clone(),
            summary: summary.clone(),
            paths: vec![],
            seconds: 0.0,
            problem: None,
            pinned: false,
        };
        self.0.running.lock().unwrap().insert(id.into(), record);
        self.emit(Event::Started {
            id: id.into(),
            peer,
            sending,
            summary,
        });
    }

    /// Ends a transfer. `sources` are the files it came from, if it was sent.
    fn report(&self, id: TransferId, result: Result<Outcome>, sources: Vec<PathBuf>) {
        let record = self.0.running.lock().unwrap().remove(&id);
        if let Some(mut record) = record.filter(|_| self.settings().keep_history) {
            match &result {
                Ok(done) => {
                    record.seconds = done.seconds;
                    record.paths = done.paths.clone();
                }
                Err(e) => record.problem = Some(e.to_string()),
            }
            if record.sending {
                record.paths = sources;
            }
            let saved = self.change_history(|list| {
                // A transfer that came back after failing keeps one record.
                list.retain(|r| r.id != record.id);
                list.insert(0, record);
            });
            if let Err(e) = saved {
                tracing::warn!("history not saved: {e}");
            }
        }
        match result {
            Ok(done) => {
                tracing::info!(id, seconds = done.seconds, "transfer finished");
                self.emit(Event::Finished {
                    id,
                    paths: done.paths,
                    texts: done.texts,
                    seconds: done.seconds,
                });
            }
            Err(e) => {
                tracing::warn!(
                    id,
                    code = e.code(),
                    detail = e.detail(),
                    "transfer failed: {e}"
                );
                self.emit(Event::Failed {
                    id,
                    code: e.code().into(),
                    message: e.to_string(),
                    hint: e.hint().into(),
                });
            }
        }
    }

    fn peer(&self, id: EndpointId, hello: &Hello) -> Peer {
        let known = self.find_known(id);
        Peer {
            id: id.to_string(),
            name: known
                .as_ref()
                .map(|k| k.label.clone())
                .filter(|l| !l.is_empty())
                .unwrap_or_else(|| proto::clean_name(&hello.name)),
            platform: clean_platform(&hello.platform),
            trusted: known.is_some_and(|k| k.trusted),
        }
    }

    fn hello(&self, value: [u8; 32], compare: bool) -> Hello {
        Hello {
            version: proto::VERSION,
            name: self.settings().device_name,
            platform: self.0.platform.clone(),
            value,
            compare,
        }
    }

    /// Shows a question and waits for the answer.
    async fn ask(&self, id: &str, event: Event) -> Result<Decision> {
        let (tx, rx) = oneshot::channel();
        self.0.pending.lock().unwrap().insert(id.into(), tx);
        self.emit(event);
        let answer = timeout(DECISION_TIMEOUT, rx).await;
        self.0.pending.lock().unwrap().remove(id);
        match answer {
            Ok(Ok(d)) => Ok(d),
            _ => Err(HopError::TimedOut),
        }
    }

    // ---- Sending ----

    async fn run_send(
        &self,
        id: &str,
        addr: EndpointAddr,
        mut verified: bool,
        items: Vec<Outgoing>,
        control: &Control,
    ) -> Result<Outcome> {
        let opener = self.0.opener.clone();
        let build = tokio::task::spawn_blocking(move || transfer::build_manifest(&items, opener));
        let manifest = Arc::new(build.await.map_err(internal)??);
        let session = proto::random();
        let mut begun = false;
        let mut attempt = 0;
        loop {
            let since = Instant::now();
            let once = self.send_once(
                id,
                &addr,
                &mut verified,
                &mut begun,
                session,
                &manifest,
                control,
            );
            let result = once.await;
            if since.elapsed() > STEADY {
                attempt = 0;
            }
            match result {
                Err(e)
                    if begun
                        && attempt < RECONNECTS
                        && (e.retryable() || matches!(e, HopError::Unreachable(_))) =>
                {
                    attempt += 1;
                    tracing::info!(id, attempt, detail = e.detail(), "reconnecting");
                    self.emit(Event::Reconnecting {
                        id: id.into(),
                        attempt,
                    });
                    tokio::select! {
                        _ = tokio::time::sleep(Duration::from_millis(500 << attempt.min(4))) => {}
                        _ = control.cancel.cancelled() => return Err(HopError::Cancelled),
                    }
                }
                other => return other,
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn send_once(
        &self,
        id: &str,
        addr: &EndpointAddr,
        verified: &mut bool,
        begun: &mut bool,
        session: [u8; 16],
        manifest: &Arc<transfer::Manifest>,
        control: &Control,
    ) -> Result<Outcome> {
        let knocking = self.knock(addr);
        let connect = timeout(
            CONNECT_TIMEOUT,
            self.0.endpoint.connect(addr.clone(), proto::ALPN),
        );
        let conn = tokio::select! {
            r = connect => r
                .map_err(|_| HopError::Unreachable("connecting timed out".into()))?
                .map_err(|e| HopError::Unreachable(format!("{e:#}")))?,
            _ = control.cancel.cancelled() => return Err(HopError::Cancelled),
        };
        drop(knocking);
        let work = self.send_on(
            id,
            &conn,
            verified,
            begun,
            session,
            manifest,
            &control.pause,
        );
        // The receiver opens no stream of its own, except to say goodbye.
        let ready = CancellationToken::new();
        ready.cancel();
        guarded(&conn, &control.cancel, &ready, work).await
    }

    #[allow(clippy::too_many_arguments)]
    async fn send_on(
        &self,
        id: &str,
        conn: &Connection,
        verified: &mut bool,
        begun: &mut bool,
        session: [u8; 16],
        manifest: &Arc<transfer::Manifest>,
        pause: &Pause,
    ) -> Result<Outcome> {
        let (me, them) = (self.0.endpoint.id(), conn.remote_id());
        let (mut tx, mut rx) = conn.open_bi().await.map_err(lost)?;
        let nonce = proto::random();
        proto::write_msg(&mut tx, &self.hello(proto::commitment(&nonce), false)).await?;
        let hello: Hello = timeout(HANDSHAKE_TIMEOUT, proto::read_hello(&mut rx))
            .await
            .map_err(|_| HopError::ConnectionLost("handshake timed out".into()))??;
        check_version(hello.version)?;
        // One screen must never ask for a number that the other doesn't show.
        let compare = !*verified && (hello.compare || !self.is_trusted(them));
        proto::write_msg(&mut tx, &Reveal { nonce, compare }).await?;
        let code = proto::short_code(me, them, &nonce, &hello.value);
        let peer = self.peer(them, &hello);

        // Nothing about the files, not even their names, leaves before this.
        if compare {
            let question = Event::Verify {
                id: id.into(),
                peer: peer.clone(),
                code,
                sending: true,
            };
            match self.ask(id, question).await? {
                Decision::Accept => {}
                Decision::AcceptAndTrust => self.remember(them, &hello, |d| d.trusted = true)?,
                Decision::Decline => return Err(HopError::Cancelled),
            }
        }
        *verified = true;

        let offer = Offer {
            session,
            items: manifest.items.clone(),
        };
        proto::write_msg(&mut tx, &offer).await?;
        // The other side repeats a pause on every new connection.
        pause.there.send_replace(false);
        let have = match proto::read_msg(&mut rx).await? {
            Reply::Accept { have } => have,
            Reply::Error { message } => return Err(HopError::Remote(proto::clean_name(&message))),
            Reply::Done | Reply::Paused { .. } => {
                return Err(HopError::Protocol("reply before start".into()));
            }
        };

        let summary = summarise(&manifest.items);
        let total = summary.bytes;
        if !*begun {
            *begun = true;
            self.met(them, &hello, conn);
            self.begin(id, peer, true, summary);
        }
        let started = Instant::now();
        let moved = Arc::new(transfer::Moved::default());
        let _ticker = self.watch(id, conn, moved.clone(), total);
        let sending = async {
            let result = transfer::send_files(conn, manifest.clone(), have, moved, pause).await;
            if matches!(result, Err(HopError::ConnectionLost(_))) {
                // The receiver may have stopped reading on purpose. Give its
                // explanation, read below, time to arrive first.
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
            result
        };
        // The receiver can report a problem, such as a full disk, at any time.
        let ended = CancellationToken::new();
        let listening = async {
            loop {
                match proto::read_msg(&mut rx).await? {
                    Reply::Done => break,
                    Reply::Paused { on } => {
                        pause.there.send_replace(on);
                        self.tell_paused(id, pause);
                    }
                    Reply::Error { message } => {
                        return Err(HopError::Remote(proto::clean_name(&message)));
                    }
                    Reply::Accept { .. } => {
                        return Err(HopError::Protocol("second accept".into()));
                    }
                }
            }
            ended.cancel();
            Ok(())
        };
        let telling = async {
            self.tell_pauses(id, pause, &mut tx, &ended, |on| Notice::Paused { on })
                .await;
            Ok(())
        };
        tokio::try_join!(sending, listening, telling)?;
        Ok(Outcome {
            paths: vec![],
            texts: vec![],
            seconds: started.elapsed().as_secs_f64(),
        })
    }

    // ---- Receiving ----

    async fn accept_loop(self) {
        while let Some(incoming) = self.0.endpoint.accept().await {
            let node = self.clone();
            tokio::spawn(async move {
                match timeout(HANDSHAKE_TIMEOUT, incoming).await {
                    Ok(Ok(conn)) => node.serve(conn).await,
                    Ok(Err(e)) => tracing::debug!("incoming connection failed: {e:#}"),
                    Err(_) => tracing::debug!("incoming connection timed out"),
                }
            });
        }
    }

    async fn serve(self, conn: Connection) {
        let them = conn.remote_id();
        let _permit = if self.is_trusted(them) {
            None
        } else {
            match self.0.strangers.clone().try_acquire_owned() {
                Ok(p) => Some(p),
                Err(_) => {
                    tracing::warn!("too many unknown devices at once, turning one away");
                    conn.close(close::BUSY.into(), b"busy");
                    return;
                }
            }
        };
        let (mut id, control) = self.track();
        let mut shown = false;
        let mut accepted = None;
        let ready = CancellationToken::new();
        let work = self.receive_on(&mut id, &conn, &control, &ready, &mut shown, &mut accepted);
        let mut result = guarded(&conn, &control.cancel, &ready, work).await;
        drop(_permit);
        if let (Some(current), Err(HopError::ConnectionLost(_))) = (accepted, &result) {
            // The sender reconnects by itself. The connection that takes over
            // also takes over this id, and with it the job of reporting.
            self.emit(Event::Reconnecting {
                id: id.clone(),
                attempt: 1,
            });
            tokio::select! {
                _ = current.cancelled() => return,
                _ = control.cancel.cancelled() => result = Err(HopError::Cancelled),
                _ = tokio::time::sleep(COMEBACK) => {}
            }
        }
        self.untrack(&id);
        if matches!(result, Err(HopError::Cancelled)) {
            // Stopped on purpose, so a new attempt has to ask again.
            let mut sessions = self.0.sessions.lock().unwrap();
            sessions.retain(|(peer, _), _| *peer != them);
        }
        // A connection that never got as far as the screen stays in the log.
        match &result {
            Err(e) if !shown => tracing::debug!(detail = e.detail(), "dropped early: {e}"),
            _ => self.report(id, result, vec![]),
        }
    }

    /// Cancels `ready` when the next stream the sender opens can only be a goodbye.
    /// Sets `accepted` once the user agreed, to a token that is cancelled when
    /// another connection continues this transfer.
    async fn receive_on(
        &self,
        id: &mut TransferId,
        conn: &Connection,
        control: &Arc<Control>,
        ready: &CancellationToken,
        shown: &mut bool,
        accepted: &mut Option<CancellationToken>,
    ) -> Result<Outcome> {
        let (me, them) = (self.0.endpoint.id(), conn.remote_id());
        let handshake = async {
            let (mut tx, mut rx) = conn.accept_bi().await.map_err(lost)?;
            ready.cancel();
            let hello: Hello = proto::read_hello(&mut rx).await?;
            let nonce = proto::random();
            proto::write_msg(&mut tx, &self.hello(nonce, !self.is_trusted(them))).await?;
            check_version(hello.version)?;
            let reveal: Reveal = proto::read_hello(&mut rx).await?;
            Ok((tx, rx, hello, nonce, reveal))
        };
        let (mut tx, mut rx, hello, nonce, reveal) =
            timeout(HANDSHAKE_TIMEOUT, handshake)
                .await
                .map_err(|_| HopError::ConnectionLost("handshake timed out".into()))??;
        if proto::commitment(&reveal.nonce) != hello.value {
            return Err(HopError::Security("the commitment doesn't match".into()));
        }
        let code = proto::short_code(them, me, &reveal.nonce, &nonce);
        let peer = self.peer(them, &hello);
        if reveal.compare {
            *shown = true;
            self.emit(Event::Verify {
                id: id.clone(),
                peer: peer.clone(),
                code: code.clone(),
                sending: false,
            });
        }

        let offer: Offer = timeout(DECISION_TIMEOUT, proto::read_msg(&mut rx))
            .await
            .map_err(|_| HopError::TimedOut)??;
        let total = transfer::check_offer(&offer.items)?;
        let summary = summarise(&offer.items);

        // The same peer, session and file list: a reconnect, or a manual retry.
        let key = {
            let mut h = blake3::Hasher::new();
            h.update(them.as_bytes());
            h.update(&serde_json::to_vec(&offer.items).map_err(internal)?);
            h.finalize()
        };
        let session_key = (them, blake3::keyed_hash(key.as_bytes(), &offer.session));
        let (resuming, session) = {
            let mut all = self.0.sessions.lock().unwrap();
            all.retain(|_, s| {
                Arc::strong_count(&s.lock) > 1
                    || s.accepted
                        .is_some_and(|t| t.elapsed() < Duration::from_secs(600))
            });
            let s = all.entry(session_key).or_insert_with(|| Session {
                current: CancellationToken::new(),
                lock: Arc::default(),
                accepted: None,
                id: id.clone(),
                control: control.clone(),
            });
            // An older connection of this session is dead even if we haven't
            // noticed yet, so make it let go of the files.
            s.current.cancel();
            s.current = CancellationToken::new();
            let before = std::mem::replace(&mut s.control, control.clone());
            if s.id != *id {
                let mut active = self.0.active.lock().unwrap();
                active.remove(&*id);
                active.insert(s.id.clone(), control.clone());
                control.pause.here.send_replace(*before.pause.here.borrow());
                *id = s.id.clone();
            }
            (s.accepted.is_some(), s.clone())
        };
        let id = id.as_str();
        let accept = resuming || (peer.trusted && self.settings().auto_accept_trusted);
        if !accept {
            *shown = true;
            let question = Event::Offer {
                id: id.into(),
                peer: peer.clone(),
                code,
                summary: summary.clone(),
            };
            match self.ask(id, question).await? {
                Decision::Accept => {}
                Decision::AcceptAndTrust => self.remember(them, &hello, |d| d.trusted = true)?,
                Decision::Decline => return Err(HopError::Declined),
            }
        }

        let work = async {
            let _files = session.lock.lock().await;
            let touch = || {
                if let Some(s) = self.0.sessions.lock().unwrap().get_mut(&session_key) {
                    s.accepted = Some(Instant::now());
                }
            };
            touch();
            *accepted = Some(session.current.clone());
            *shown = true;
            self.met(them, &hello, conn);
            self.begin(id, peer, false, summary);
            let result = self
                .receive_offer(
                    id,
                    conn,
                    &mut tx,
                    &mut rx,
                    &control.pause,
                    offer,
                    total,
                    &key,
                )
                .await;
            match &result {
                Ok(_) => drop(self.0.sessions.lock().unwrap().remove(&session_key)),
                // It may have run for hours; the time to return starts now.
                Err(_) => touch(),
            }
            result
        };
        tokio::select! {
            r = work => r,
            _ = session.current.cancelled() => {
                conn.close(close::REPLACED.into(), b"replaced");
                Err(HopError::ConnectionLost("replaced by a newer connection".into()))
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn receive_offer(
        &self,
        id: &str,
        conn: &Connection,
        tx: &mut SendStream,
        rx: &mut RecvStream,
        pause: &Pause,
        offer: Offer,
        total: u64,
        key: &blake3::Hash,
    ) -> Result<Outcome> {
        let started = Instant::now();
        let items = Arc::new(offer.items);
        let downloads = self.settings().download_dir;
        let dir = downloads.join(PARTIAL_DIR).join(&key.to_hex()[..32]);

        let result = async {
            let has_files = items.iter().any(|i| !matches!(i, Item::Text { .. }));
            let moved = Arc::new(transfer::Moved::default());
            let (shelf, have) = if has_files {
                let (dir, items) = (dir.clone(), items.clone());
                let (shelf, have) = tokio::task::spawn_blocking(move || {
                    let shelf = transfer::Shelf::open(&dir, items, &downloads)?;
                    enough_space(&dir, shelf.have(), total).map(|have| (Arc::new(shelf), have))
                })
                .await
                .map_err(internal)??;
                moved.arrive(shelf.arrived());
                (Some(shelf), have)
            } else {
                (None, vec![])
            };
            pause.there.send_replace(false);
            proto::write_msg(tx, &Reply::Accept { have }).await?;

            let _ticker = self.watch(id, conn, moved.clone(), total);
            let mut paths = vec![];
            if let Some(shelf) = shelf {
                let ended = CancellationToken::new();
                let files = async {
                    let result = transfer::receive_files(conn, &shelf, moved.clone(), pause).await;
                    self.arrived(id, &moved);
                    ended.cancel();
                    result
                };
                // The stream ending is no news here: the files tell.
                let listening = async {
                    while let Ok(Notice::Paused { on }) = proto::read_msg(rx).await {
                        pause.there.send_replace(on);
                        self.tell_paused(id, pause);
                    }
                    std::future::pending().await
                };
                let telling = self.tell_pauses(id, pause, tx, &ended, |on| Reply::Paused { on });
                tokio::select! {
                    (result, ()) = async { tokio::join!(files, telling) } => result?,
                    () = listening => {}
                }
                let dir = dir.clone();
                paths = tokio::task::spawn_blocking(move || {
                    let placed = shelf.finish()?;
                    drop(shelf); // Windows can't remove a folder with open files.
                    std::fs::remove_dir_all(&dir).ok();
                    Ok(placed)
                })
                .await
                .map_err(internal)??;
            }
            Ok(paths)
        }
        .await;

        match result {
            Ok(paths) => {
                // The files are safe already, so a lost goodbye isn't a failure.
                if proto::write_msg(tx, &Reply::Done).await.is_ok() {
                    tx.finish().ok();
                    timeout(Duration::from_secs(5), conn.closed()).await.ok();
                }
                let texts = items.iter().filter_map(|i| match i {
                    Item::Text { text } => Some(text.clone()),
                    _ => None,
                });
                Ok(Outcome {
                    paths,
                    texts: texts.collect(),
                    seconds: started.elapsed().as_secs_f64(),
                })
            }
            Err(e) => {
                if !matches!(e, HopError::ConnectionLost(_)) {
                    let message = match &e {
                        // Don't tell the sender where things live on this device.
                        HopError::File { .. } => "It couldn't save the files".to_string(),
                        other => other.to_string(),
                    };
                    if proto::write_msg(tx, &Reply::Error { message })
                        .await
                        .is_ok()
                    {
                        tx.finish().ok();
                        timeout(Duration::from_secs(2), conn.closed()).await.ok();
                    }
                }
                Err(e)
            }
        }
    }

    /// Notes who this was and where it was reached.
    fn met(&self, id: EndpointId, hello: &Hello, conn: &Connection) {
        let addresses: Vec<SocketAddr> = conn
            .paths()
            .iter()
            .filter_map(|p| match p.remote_addr() {
                TransportAddr::Ip(a) => Some(*a),
                _ => None,
            })
            .collect();
        let saved = self.remember(id, hello, |d| {
            if !addresses.is_empty() {
                d.addresses = addresses;
            }
        });
        if let Err(e) = saved {
            tracing::warn!("device not remembered: {e}");
        }
    }

    /// Passes this side's pauses on until the transfer has ended. Stops only
    /// between messages, since half of one would garble what follows.
    async fn tell_pauses<T: Serialize>(
        &self,
        id: &str,
        pause: &Pause,
        tx: &mut SendStream,
        ended: &CancellationToken,
        message: impl Fn(bool) -> T,
    ) {
        let mut here = pause.here.subscribe();
        let mut on = *here.borrow_and_update();
        if on {
            self.tell_paused(id, pause);
        } else if wait_change(&mut here, ended).await {
            on = *here.borrow_and_update();
        } else {
            return;
        }
        // A failed write means the connection is gone, which others report.
        while proto::write_msg(tx, &message(on)).await.is_ok()
            && wait_change(&mut here, ended).await
        {
            on = *here.borrow_and_update();
        }
        ended.cancelled().await;
    }

    /// Emits progress ten times a second until dropped.
    fn watch(
        &self,
        id: &str,
        conn: &Connection,
        moved: Arc<transfer::Moved>,
        total: u64,
    ) -> AbortOnDrop {
        let (node, id, conn) = (self.clone(), id.to_string(), conn.clone());
        AbortOnDrop(tokio::spawn(async move {
            let mut tick = tokio::time::interval(Duration::from_millis(100));
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            tick.tick().await;
            let mut last = (Instant::now(), moved.fresh());
            let mut speed = 0.0;
            loop {
                tick.tick().await;
                node.arrived(&id, &moved);
                let now = (Instant::now(), moved.fresh());
                let current = (now.1 - last.1) as f64 / (now.0 - last.0).as_secs_f64();
                speed = if speed == 0.0 {
                    current
                } else {
                    speed * 0.8 + current * 0.2
                };
                last = now;
                node.emit(Event::Progress {
                    id: id.clone(),
                    moved: moved.all(),
                    total,
                    bytes_per_sec: speed as u64,
                    path: path_info(&conn),
                });
            }
        }))
    }

    /// Passes on which files are ready since the last time.
    fn arrived(&self, id: &str, moved: &transfer::Moved) {
        let paths = moved.take_arrived();
        if paths.is_empty() {
            return;
        }
        // If the rest never comes, the history still knows these.
        if let Some(record) = self.0.running.lock().unwrap().get_mut(id) {
            let new = paths.iter().filter(|p| !record.paths.contains(p)).take(20);
            let new: Vec<_> = new.cloned().collect();
            record.paths.extend(new);
            record.paths.truncate(20);
        }
        self.emit(Event::Arrived {
            id: id.into(),
            paths,
        });
    }

    /// Reopens discovery whenever this device joins or leaves a network.
    async fn network_loop(self) {
        let mut addresses = self.0.endpoint.watch_addr();
        let mut known = local_ips();
        while addresses.updated().await.is_ok() {
            // Several updates arrive together when a network comes up.
            tokio::time::sleep(Duration::from_millis(500)).await;
            let now = local_ips();
            if now == known {
                continue;
            }
            known = now;
            self.0.kick.notify_one();
            let Some(mdns) = &self.0.mdns else { continue };
            match mdns.restart() {
                Ok(()) => {
                    tracing::info!("network changed, discovery restarted");
                    self.0.generation.send_modify(|n| *n += 1);
                }
                Err(e) => tracing::warn!("discovery could not restart: {e}"),
            }
        }
    }

    async fn discovery_loop(self) {
        let Some(mdns) = &self.0.mdns else { return };
        let mut changes = self.0.generation.subscribe();
        let mut events = mdns.current().subscribe().await;
        loop {
            let event = tokio::select! {
                changed = changes.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    events = mdns.current().subscribe().await;
                    self.0.nearby.lock().unwrap().clear();
                    self.emit(Event::Nearby { devices: vec![] });
                    self.0.kick.notify_one();
                    continue;
                }
                event = events.next() => match event {
                    Some(event) => event,
                    None => return,
                },
            };
            {
                let mut nearby = self.0.nearby.lock().unwrap();
                match event {
                    DiscoveryEvent::Discovered { endpoint_info, .. } => {
                        let id = endpoint_info.endpoint_id;
                        let label = discovery::parse_label(endpoint_info.user_data());
                        if id == self.0.endpoint.id() {
                            continue;
                        }
                        let beacon = nearby.get(&id).and_then(|s| s.beacon);
                        let seen = Seen {
                            label: label.clone(),
                            mdns: true,
                            beacon,
                        };
                        if nearby
                            .insert(id, seen)
                            .is_some_and(|old| old.label == label)
                        {
                            continue;
                        }
                    }
                    DiscoveryEvent::Expired { endpoint_id } => {
                        match nearby.get_mut(&endpoint_id) {
                            Some(seen) if seen.beacon.is_some() => {
                                seen.mdns = false;
                                continue;
                            }
                            _ => nearby.remove(&endpoint_id),
                        };
                    }
                    _ => continue,
                }
            }
            self.emit(Event::Nearby {
                devices: self.nearby(),
            });
        }
    }
}

/// The second way of finding devices, see [`beacon`].
impl Node {
    async fn beacon_loop(self) {
        let Some(beacon) = &self.0.beacon else { return };
        let last_knock = Mutex::new(None::<Instant>);
        let ask = beacon.run(&self.0.kick, |heard| match heard {
            Heard::Device(who, ip) => self.beacon_heard(who, ip),
            Heard::Knock(who, ip) => {
                // Answering costs a connection attempt, so not without limit.
                let mut last = last_knock.lock().unwrap();
                if last.is_none_or(|t| t.elapsed() > Duration::from_millis(250)) {
                    *last = Some(Instant::now());
                    tokio::spawn(self.clone().open_to(who.port, ip));
                }
            }
        });
        let forget = async {
            loop {
                tokio::time::sleep(Duration::from_secs(5)).await;
                self.beacon_expire();
            }
        };
        tokio::select! {
            () = ask => {}
            () = forget => {}
            () = self.0.closing.cancelled() => {}
        }
    }

    fn beacon_heard(&self, who: beacon::Who, ip: Ipv4Addr) {
        let mut addr = EndpointAddr::new(who.id);
        for ip in who.reached_at(ip) {
            addr = addr.with_ip_addr((ip, who.port).into());
        }
        self.0.heard.set_endpoint_info(EndpointInfo::from(addr));
        let label = (clean_platform(&who.platform), proto::clean_name(&who.name));
        let changed = {
            let mut nearby = self.0.nearby.lock().unwrap();
            let mdns = nearby.get(&who.id).is_some_and(|s| s.mdns);
            let seen = Seen {
                label: label.clone(),
                mdns,
                beacon: Some(Instant::now()),
            };
            nearby
                .insert(who.id, seen)
                .is_none_or(|old| old.label != label)
        };
        if changed {
            self.emit(Event::Nearby {
                devices: self.nearby(),
            });
        }
    }

    fn beacon_expire(&self) {
        let gone = {
            let mut nearby = self.0.nearby.lock().unwrap();
            let before = nearby.len();
            nearby.retain(|id, seen| {
                if seen.beacon.is_some_and(|t| t.elapsed() > beacon::GONE) {
                    seen.beacon = None;
                    self.0.heard.remove_endpoint_info(*id);
                }
                seen.mdns || seen.beacon.is_some()
            });
            nearby.len() < before
        };
        if gone {
            self.emit(Event::Nearby {
                devices: self.nearby(),
            });
        }
    }

    /// A firewall lets in replies to what its own computer sent, so this sends
    /// something. It looks for a device that doesn't exist: a second connection
    /// to the real one could get in the way of the one it is opening.
    async fn open_to(self, port: u16, ip: Ipv4Addr) {
        let nobody = iroh::SecretKey::from_bytes(&proto::random::<32>()).public();
        let addr = EndpointAddr::new(nobody).with_ip_addr((ip, port).into());
        let attempt = self.0.endpoint.connect(addr, b"hop/knock");
        timeout(Duration::from_secs(2), attempt).await.ok();
    }

    /// Asks the device at `addr` for that, until the result is dropped.
    fn knock(&self, addr: &EndpointAddr) -> Option<AbortOnDrop> {
        let beacon = self.0.beacon.clone()?;
        let heard = self.0.heard.get_endpoint_info(addr.id);
        let mut ips: Vec<Ipv4Addr> = heard
            .iter()
            .flat_map(|i| i.ip_addrs())
            .chain(addr.ip_addrs())
            .filter_map(|a| match a.ip() {
                std::net::IpAddr::V4(ip) if ip.is_private() || ip.is_link_local() => Some(ip),
                _ => None,
            })
            .collect();
        ips.sort();
        ips.dedup();
        ips.truncate(8);
        Some(AbortOnDrop(tokio::spawn(async move {
            // Most connections are through before the first one.
            for wait in [250, 400, 1000, 2000, 4000] {
                tokio::time::sleep(Duration::from_millis(wait)).await;
                for ip in &ips {
                    beacon.knock(*ip).await;
                }
            }
        })))
    }
}

struct Outcome {
    paths: Vec<PathBuf>,
    texts: Vec<String>,
    seconds: f64,
}

async fn wait_change(rx: &mut watch::Receiver<bool>, ended: &CancellationToken) -> bool {
    tokio::select! {
        _ = ended.cancelled() => false,
        changed = rx.changed() => changed.is_ok(),
    }
}

fn now() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |d| d.as_secs())
}

fn clean_platform(platform: &str) -> String {
    let letters = platform.chars().filter(char::is_ascii_alphanumeric);
    letters.take(20).collect()
}

struct AbortOnDrop(tokio::task::JoinHandle<()>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Runs one side of a transfer, stopping when the user cancels or the
/// connection ends, and tells the other side why it closed. From `ready` on, a
/// new stream from the other side is its goodbye.
async fn guarded<T>(
    conn: &Connection,
    cancel: &CancellationToken,
    ready: &CancellationToken,
    work: impl Future<Output = Result<T>>,
) -> Result<T> {
    let mut told = std::pin::pin!(async {
        ready.cancelled().await;
        hear_goodbye(conn).await
    });
    let result = {
        let mut work = std::pin::pin!(work);
        tokio::select! {
            biased;
            r = &mut work => r,
            _ = cancel.cancelled() => Err(HopError::Cancelled),
            e = &mut told => return close(conn, Err(e)),
            // The other side also hangs up when everything has arrived, so
            // let the work say how it went. Without a connection it ends soon.
            e = conn.closed() => timeout(Duration::from_secs(1), work)
                .await
                .unwrap_or_else(|_| Err(HopError::ConnectionLost(e.to_string()))),
        }
    };
    let result = match result {
        Err(HopError::ConnectionLost(detail)) => {
            // Streams can end just before the message that explains why.
            let told = timeout(Duration::from_secs(2), async {
                tokio::select! {
                    e = told => Some(e),
                    _ = conn.closed() => why_closed(conn),
                }
            });
            let why = told.await.ok().flatten();
            Err(why.unwrap_or(HopError::ConnectionLost(detail)))
        }
        Err(e @ (HopError::Cancelled | HopError::Declined)) => {
            say_goodbye(conn, close_code(&e)).await;
            Err(e)
        }
        other => other,
    };
    close(conn, result)
}

/// The message that closes a connection is sent once. If it gets lost, the
/// other side would wait for a reconnect that never comes. Resetting a stream
/// says the same, is repeated until it arrives, and never waits behind files.
async fn say_goodbye(conn: &Connection, code: u32) {
    let goodbye = async {
        let (mut tx, _rx) = conn.open_bi().await.ok()?;
        tx.reset(code.into()).ok()?;
        // The other side closes as soon as it knows.
        conn.closed().await;
        Some(())
    };
    timeout(Duration::from_secs(3), goodbye).await.ok();
}

async fn hear_goodbye(conn: &Connection) -> HopError {
    if let Ok((_tx, mut rx)) = conn.accept_bi().await
        && let Ok(Some(code)) = rx.received_reset().await
        && let Some(e) = u32::try_from(code.into_inner()).ok().and_then(from_code)
    {
        return e;
    }
    // Nothing understandable: leave it to the connection itself.
    std::future::pending().await
}

fn close<T>(conn: &Connection, result: Result<T>) -> Result<T> {
    let (code, reason): (u32, &[u8]) = match &result {
        Ok(_) => (close::DONE, b"done"),
        Err(e) => (close_code(e), b"stopped"),
    };
    conn.close(code.into(), reason);
    result
}

fn close_code(e: &HopError) -> u32 {
    match e {
        HopError::Cancelled => close::CANCELLED,
        HopError::Declined => close::DECLINED,
        _ => close::FAILED,
    }
}

fn why_closed(conn: &Connection) -> Option<HopError> {
    use iroh::endpoint::ConnectionError::ApplicationClosed;
    let Some(ApplicationClosed(reason)) = conn.close_reason() else {
        return None;
    };
    from_code(u32::try_from(reason.error_code.into_inner()).ok()?)
}

fn from_code(code: u32) -> Option<HopError> {
    match code {
        close::CANCELLED => Some(HopError::Cancelled),
        close::DECLINED => Some(HopError::Declined),
        close::BUSY => Some(HopError::Busy),
        close::FAILED => Some(HopError::Remote("it stopped the transfer".into())),
        _ => None,
    }
}

fn local_ips() -> std::collections::BTreeSet<std::net::IpAddr> {
    let all = if_addrs::get_if_addrs().unwrap_or_default();
    all.iter()
        .filter(|i| !i.is_loopback())
        .map(|i| i.ip())
        .collect()
}

fn check_version(theirs: u16) -> Result<()> {
    if theirs == proto::VERSION {
        return Ok(());
    }
    Err(HopError::Version {
        ours: proto::VERSION,
        theirs,
    })
}

fn lost(e: impl std::fmt::Display) -> HopError {
    HopError::ConnectionLost(e.to_string())
}

fn internal(e: impl std::fmt::Display) -> HopError {
    HopError::Protocol(e.to_string())
}

pub(crate) fn path_info(conn: &Connection) -> Option<PathInfo> {
    let paths = conn.paths();
    let path = paths.iter().find(|p| p.is_selected())?;
    Some(PathInfo {
        kind: if path.is_relay() {
            PathKind::Relay
        } else {
            PathKind::Direct
        },
        rtt_ms: path.rtt().as_secs_f64() * 1000.0,
    })
}

fn summarise(items: &[Item]) -> ItemSummary {
    let mut s = ItemSummary::default();
    for item in items {
        let name = match item {
            Item::File { path, size, .. } => {
                s.files += 1;
                s.bytes += size;
                let ext = Path::new(path).extension().and_then(|e| e.to_str());
                let ext = ext.unwrap_or_default().to_ascii_lowercase();
                if ext.len() <= 8 && (s.types.len() < 40 || s.types.contains_key(&ext)) {
                    *s.types.entry(ext).or_default() += 1;
                }
                path
            }
            Item::Dir { path } => {
                s.folders += usize::from(!path.contains('/'));
                path
            }
            Item::Text { .. } => {
                s.texts += 1;
                continue;
            }
        };
        if s.names.len() < 5 && !name.contains('/') {
            s.names.push(proto::clean_name(name));
        }
    }
    s
}

/// Passes `have` on if the rest fits on the disk.
fn enough_space(dir: &Path, have: Vec<proto::Have>, total: u64) -> Result<Vec<proto::Have>> {
    let kept: u64 = have.iter().map(|h| h.offset).sum();
    let needed = total.saturating_sub(kept);
    match fs4::available_space(dir) {
        Ok(free) if free < needed => Err(HopError::NoSpace { needed, free }),
        _ => Ok(have),
    }
}

fn clean_partials(downloads: &Path) {
    let entries = std::fs::read_dir(downloads.join(PARTIAL_DIR));
    for entry in entries.into_iter().flatten().flatten() {
        let age = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok());
        if age.is_some_and(|a| a > PARTIAL_MAX_AGE) {
            std::fs::remove_dir_all(entry.path()).ok();
        }
    }
}
