use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering::Relaxed},
    },
    time::Duration,
};

use futures_util::StreamExt;
use iroh::{
    Endpoint, EndpointAddr, EndpointId, RelayMode, TransportAddr, Watcher,
    endpoint::{Connection, QuicTransportConfig, SendStream, VarInt, presets},
};
use iroh_mdns_address_lookup::DiscoveryEvent;
use serde::{Deserialize, Serialize};
use tokio::{
    sync::{Semaphore, broadcast, oneshot},
    time::{Instant, timeout},
};
use tokio_util::sync::CancellationToken;

use crate::{
    discovery::{self, NamedMdns},
    error::{HopError, Result},
    protocol::{self as proto, Hello, Item, Offer, Reply, Reveal, close},
    store::{Settings, Store, TrustedDevice},
    ticket, transfer,
};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(15);
const DECISION_TIMEOUT: Duration = Duration::from_secs(180);
const RECONNECTS: u32 = 6;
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
}

#[derive(Debug, Clone, Serialize)]
pub struct Peer {
    pub id: String,
    pub name: String,
    pub platform: String,
    pub trusted: bool,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct ItemSummary {
    pub files: usize,
    pub texts: usize,
    pub bytes: u64,
    /// A few names to show; the full list can be very long.
    pub names: Vec<String>,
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
    Reconnecting {
        id: TransferId,
        attempt: u32,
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

/// A receive that may be resumed by the same peer without asking again.
#[derive(Clone)]
struct Session {
    current: CancellationToken,
    lock: Arc<tokio::sync::Mutex<()>>,
    accepted: Option<Instant>,
}

struct Inner {
    data_dir: PathBuf,
    store: Store,
    endpoint: Endpoint,
    mdns: Option<NamedMdns>,
    /// Counts network changes, so discovery can follow along.
    generation: tokio::sync::watch::Sender<u64>,
    opener: Option<Opener>,
    network: Network,
    settings: Mutex<Settings>,
    trusted: Mutex<Vec<TrustedDevice>>,
    nearby: Mutex<HashMap<EndpointId, (String, String)>>,
    events: broadcast::Sender<Event>,
    pending: Mutex<HashMap<TransferId, oneshot::Sender<Decision>>>,
    active: Mutex<HashMap<TransferId, CancellationToken>>,
    sessions: Mutex<HashMap<(EndpointId, blake3::Hash), Session>>,
    strangers: Arc<Semaphore>,
}

/// A running Hop device. Cheap to clone.
#[derive(Clone)]
pub struct Node(Arc<Inner>);

pub(crate) fn transport() -> QuicTransportConfig {
    // Windows sized for fast LANs: 1 Gbit/s at 100 ms is about 12 MB in flight.
    QuicTransportConfig::builder()
        .stream_receive_window(VarInt::from_u32(16 << 20))
        .receive_window(VarInt::from_u32(64 << 20))
        .send_window(32 << 20)
        .max_concurrent_uni_streams(VarInt::from_u32(transfer::PARALLEL as u32 * 2))
        .max_concurrent_bidi_streams(VarInt::from_u32(1))
        .keep_alive_interval(Duration::from_secs(4))
        .max_idle_timeout(Some(Duration::from_secs(20).try_into().expect("fits")))
        .build()
}

impl Node {
    pub async fn start(config: Config) -> Result<Self> {
        let store = Store::open(&config.data_dir)?;
        let settings = store.settings()?.unwrap_or(config.defaults);
        let trusted = store.trusted()?;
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
            let label = discovery::label(std::env::consts::OS, &settings.device_name);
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

        let node = Self(Arc::new(Inner {
            data_dir: config.data_dir,
            store,
            endpoint,
            mdns,
            generation: tokio::sync::watch::channel(0).0,
            opener: config.opener,
            network: config.network,
            settings: Mutex::new(settings),
            trusted: Mutex::new(trusted),
            nearby: Mutex::default(),
            events: broadcast::channel(4096).0,
            pending: Mutex::default(),
            active: Mutex::default(),
            sessions: Mutex::default(),
            strangers: Arc::new(Semaphore::new(MAX_STRANGERS)),
        }));
        tokio::spawn(node.clone().accept_loop());
        tokio::spawn(node.clone().discovery_loop());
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
        self.0.mdns.is_some()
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

    pub fn trusted(&self) -> Vec<TrustedDevice> {
        self.0.trusted.lock().unwrap().clone()
    }

    pub fn forget(&self, id: &str) -> Result<()> {
        let mut list = self.0.trusted.lock().unwrap();
        let mut next = list.clone();
        next.retain(|d| d.id.to_string() != id);
        self.0.store.save_trusted(&next)?;
        *list = next;
        Ok(())
    }

    fn trust(&self, id: EndpointId, name: &str) -> Result<()> {
        let mut list = self.0.trusted.lock().unwrap();
        let mut next = list.clone();
        next.retain(|d| d.id != id);
        next.push(TrustedDevice {
            id,
            name: name.into(),
        });
        self.0.store.save_trusted(&next)?;
        *list = next;
        Ok(())
    }

    fn is_trusted(&self, id: EndpointId) -> bool {
        self.0.trusted.lock().unwrap().iter().any(|d| d.id == id)
    }

    pub fn nearby(&self) -> Vec<Device> {
        let mut out: Vec<_> = self
            .0
            .nearby
            .lock()
            .unwrap()
            .iter()
            .map(|(id, (platform, name))| Device {
                id: id.to_string(),
                name: name.clone(),
                platform: platform.clone(),
                trusted: self.is_trusted(*id),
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
            Ok(id) => (EndpointAddr::new(id), false),
            Err(_) => (ticket::decode(to)?, true),
        };
        if addr.id == self.0.endpoint.id() {
            return Err(HopError::BadTicket);
        }
        let (id, cancel) = self.track();
        let (node, tid) = (self.clone(), id.clone());
        tokio::spawn(async move {
            let result = node.run_send(&tid, addr, from_code, items, &cancel).await;
            node.untrack(&tid);
            node.report(tid, result);
        });
        Ok(id)
    }

    /// Answers a `Verify` (sending side) or an `Offer`.
    pub fn respond(&self, id: &str, decision: Decision) -> bool {
        let waiting = self.0.pending.lock().unwrap().remove(id);
        waiting.is_some_and(|tx| tx.send(decision).is_ok())
    }

    pub fn cancel(&self, id: &str) {
        if let Some(token) = self.0.active.lock().unwrap().get(id) {
            token.cancel();
        }
    }

    /// Tell Hop the network may have changed. Needed on Android, where native
    /// code can't notice by itself.
    pub async fn network_changed(&self) {
        self.0.endpoint.network_change().await;
    }

    pub async fn shutdown(&self) {
        self.0.endpoint.close().await;
    }

    fn emit(&self, event: Event) {
        self.0.events.send(event).ok();
    }

    fn track(&self) -> (TransferId, CancellationToken) {
        let id = data_encoding::HEXLOWER.encode(&proto::random::<8>());
        let token = CancellationToken::new();
        self.0
            .active
            .lock()
            .unwrap()
            .insert(id.clone(), token.clone());
        (id, token)
    }

    fn untrack(&self, id: &str) {
        self.0.active.lock().unwrap().remove(id);
        self.0.pending.lock().unwrap().remove(id);
    }

    fn report(&self, id: TransferId, result: Result<Outcome>) {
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
        Peer {
            id: id.to_string(),
            name: proto::clean_name(&hello.name),
            platform: hello.platform.chars().take(20).collect(),
            trusted: self.is_trusted(id),
        }
    }

    fn hello(&self, value: [u8; 32]) -> Hello {
        Hello {
            version: proto::VERSION,
            name: self.settings().device_name,
            platform: std::env::consts::OS.into(),
            value,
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
        cancel: &CancellationToken,
    ) -> Result<Outcome> {
        let opener = self.0.opener.clone();
        let build = tokio::task::spawn_blocking(move || transfer::build_manifest(&items, opener));
        let manifest = Arc::new(build.await.map_err(internal)??);
        let session = proto::random();
        let mut begun = false;
        let mut attempt = 0;
        loop {
            let once = self.send_once(
                id,
                &addr,
                &mut verified,
                &mut begun,
                session,
                &manifest,
                cancel,
            );
            match once.await {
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
                        _ = cancel.cancelled() => return Err(HopError::Cancelled),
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
        cancel: &CancellationToken,
    ) -> Result<Outcome> {
        let connect = timeout(
            CONNECT_TIMEOUT,
            self.0.endpoint.connect(addr.clone(), proto::ALPN),
        );
        let conn = tokio::select! {
            r = connect => r
                .map_err(|_| HopError::Unreachable("connecting timed out".into()))?
                .map_err(|e| HopError::Unreachable(format!("{e:#}")))?,
            _ = cancel.cancelled() => return Err(HopError::Cancelled),
        };
        let work = self.send_on(id, &conn, verified, begun, session, manifest);
        guarded(&conn, cancel, work).await
    }

    async fn send_on(
        &self,
        id: &str,
        conn: &Connection,
        verified: &mut bool,
        begun: &mut bool,
        session: [u8; 16],
        manifest: &Arc<transfer::Manifest>,
    ) -> Result<Outcome> {
        let (me, them) = (self.0.endpoint.id(), conn.remote_id());
        let (mut tx, mut rx) = conn.open_bi().await.map_err(lost)?;
        let nonce = proto::random();
        proto::write_msg(&mut tx, &self.hello(proto::commitment(&nonce))).await?;
        let hello: Hello = timeout(HANDSHAKE_TIMEOUT, proto::read_hello(&mut rx))
            .await
            .map_err(|_| HopError::ConnectionLost("handshake timed out".into()))??;
        check_version(hello.version)?;
        let compare = !*verified && !self.is_trusted(them);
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
                Decision::AcceptAndTrust => self.trust(them, &peer.name)?,
                Decision::Decline => return Err(HopError::Cancelled),
            }
        }
        *verified = true;

        let offer = Offer {
            session,
            items: manifest.items.clone(),
        };
        proto::write_msg(&mut tx, &offer).await?;
        let have = match proto::read_msg(&mut rx).await? {
            Reply::Accept { have } => have,
            Reply::Error { message } => return Err(HopError::Remote(proto::clean_name(&message))),
            Reply::Done => return Err(HopError::Protocol("done before start".into())),
        };

        let summary = summarise(&manifest.items);
        let total = summary.bytes;
        if !*begun {
            *begun = true;
            self.emit(Event::Started {
                id: id.into(),
                peer,
                sending: true,
                summary,
            });
        }
        let started = Instant::now();
        let moved = Arc::new(AtomicU64::new(0));
        let _ticker = self.watch(id, conn, moved.clone(), total);
        let sending = async {
            let result = transfer::send_files(conn, manifest.clone(), have, moved).await;
            if matches!(result, Err(HopError::ConnectionLost(_))) {
                // The receiver may have stopped reading on purpose. Give its
                // explanation, read below, time to arrive first.
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
            result
        };
        // The receiver can report a problem, such as a full disk, at any time.
        tokio::try_join!(sending, async {
            match proto::read_msg(&mut rx).await? {
                Reply::Done => Ok(()),
                Reply::Error { message } => Err(HopError::Remote(proto::clean_name(&message))),
                Reply::Accept { .. } => Err(HopError::Protocol("second accept".into())),
            }
        })?;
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
        let (id, cancel) = self.track();
        let mut shown = false;
        let work = self.receive_on(&id, &conn, &mut shown);
        let result = guarded(&conn, &cancel, work).await;
        self.untrack(&id);
        if matches!(result, Err(HopError::Cancelled)) {
            // Stopped on purpose, so a new attempt has to ask again.
            let mut sessions = self.0.sessions.lock().unwrap();
            sessions.retain(|(peer, _), _| *peer != them);
        }
        // A connection that never got as far as the screen stays in the log.
        match &result {
            Err(e) if !shown => tracing::debug!(detail = e.detail(), "dropped early: {e}"),
            _ => self.report(id, result),
        }
    }

    async fn receive_on(&self, id: &str, conn: &Connection, shown: &mut bool) -> Result<Outcome> {
        let (me, them) = (self.0.endpoint.id(), conn.remote_id());
        let handshake = async {
            let (mut tx, mut rx) = conn.accept_bi().await.map_err(lost)?;
            let hello: Hello = proto::read_hello(&mut rx).await?;
            let nonce = proto::random();
            proto::write_msg(&mut tx, &self.hello(nonce)).await?;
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
                id: id.into(),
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
            });
            // An older connection of this session is dead even if we haven't
            // noticed yet, so make it let go of the files.
            s.current.cancel();
            s.current = CancellationToken::new();
            (s.accepted.is_some(), s.clone())
        };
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
                Decision::AcceptAndTrust => self.trust(them, &peer.name)?,
                Decision::Decline => return Err(HopError::Declined),
            }
        }

        let work = async {
            let _files = session.lock.lock().await;
            if let Some(s) = self.0.sessions.lock().unwrap().get_mut(&session_key) {
                s.accepted = Some(Instant::now());
            }
            *shown = true;
            self.emit(Event::Started {
                id: id.into(),
                peer,
                sending: false,
                summary,
            });
            let result = self
                .receive_offer(id, conn, &mut tx, offer, total, &key)
                .await;
            if result.is_ok() {
                self.0.sessions.lock().unwrap().remove(&session_key);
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
            let have = if has_files {
                let (dir, items) = (dir.clone(), items.clone());
                tokio::task::spawn_blocking(move || prepare(&dir, &items, total))
                    .await
                    .map_err(internal)??
            } else {
                vec![]
            };
            proto::write_msg(tx, &Reply::Accept { have }).await?;

            let moved = Arc::new(AtomicU64::new(0));
            let _ticker = self.watch(id, conn, moved.clone(), total);
            let mut paths = vec![];
            if has_files {
                transfer::receive_files(conn, &items, &dir, moved).await?;
                let (dir, items) = (dir.clone(), items.clone());
                paths = tokio::task::spawn_blocking(move || {
                    let placed = transfer::place(&dir, &items, &downloads)?;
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

    /// Emits progress ten times a second until dropped.
    fn watch(&self, id: &str, conn: &Connection, moved: Arc<AtomicU64>, total: u64) -> AbortOnDrop {
        let (node, id, conn) = (self.clone(), id.to_string(), conn.clone());
        AbortOnDrop(tokio::spawn(async move {
            let mut tick = tokio::time::interval(Duration::from_millis(100));
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            tick.tick().await;
            // The first reading includes resumed bytes, which aren't speed.
            let mut last = (Instant::now(), moved.load(Relaxed));
            let mut speed = 0.0;
            loop {
                tick.tick().await;
                let now = (Instant::now(), moved.load(Relaxed));
                let current = (now.1 - last.1) as f64 / (now.0 - last.0).as_secs_f64();
                speed = if speed == 0.0 {
                    current
                } else {
                    speed * 0.8 + current * 0.2
                };
                last = now;
                node.emit(Event::Progress {
                    id: id.clone(),
                    moved: now.1,
                    total,
                    bytes_per_sec: speed as u64,
                    path: path_info(&conn),
                });
            }
        }))
    }

    /// Reopens discovery whenever this device joins or leaves a network.
    async fn network_loop(self) {
        let Some(mdns) = &self.0.mdns else { return };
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
                        if id == self.0.endpoint.id()
                            || nearby.insert(id, label.clone()).as_ref() == Some(&label)
                        {
                            continue;
                        }
                    }
                    DiscoveryEvent::Expired { endpoint_id } => {
                        nearby.remove(&endpoint_id);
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

struct Outcome {
    paths: Vec<PathBuf>,
    texts: Vec<String>,
    seconds: f64,
}

struct AbortOnDrop(tokio::task::JoinHandle<()>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Runs one side of a transfer, stopping when the user cancels or the
/// connection ends, and tells the other side why it closed.
async fn guarded<T>(
    conn: &Connection,
    cancel: &CancellationToken,
    work: impl Future<Output = Result<T>>,
) -> Result<T> {
    let result = tokio::select! {
        biased;
        r = work => r,
        _ = cancel.cancelled() => Err(HopError::Cancelled),
        e = conn.closed() => Err(HopError::ConnectionLost(e.to_string())),
    };
    let result = match result {
        Err(HopError::ConnectionLost(detail)) => {
            // Streams can end just before the close message that explains why.
            timeout(Duration::from_secs(1), conn.closed()).await.ok();
            Err(why_closed(conn).unwrap_or(HopError::ConnectionLost(detail)))
        }
        other => other,
    };
    let (code, reason): (u32, &[u8]) = match &result {
        Ok(_) => (close::DONE, b"done"),
        Err(HopError::Cancelled) => (close::CANCELLED, b"cancelled"),
        Err(HopError::Declined) => (close::DECLINED, b"declined"),
        Err(_) => (close::FAILED, b"failed"),
    };
    conn.close(code.into(), reason);
    result
}

fn why_closed(conn: &Connection) -> Option<HopError> {
    use iroh::endpoint::ConnectionError::ApplicationClosed;
    let Some(ApplicationClosed(reason)) = conn.close_reason() else {
        return None;
    };
    match u32::try_from(reason.error_code.into_inner()).ok()? {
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
                path
            }
            Item::Dir { path } => path,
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

/// Makes the staging folder, checks space and finds what can be resumed.
fn prepare(dir: &Path, items: &[Item], total: u64) -> Result<Vec<proto::Have>> {
    std::fs::create_dir_all(dir).map_err(|e| HopError::file(dir, e))?;
    let have = transfer::scan_partial(dir, items);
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
