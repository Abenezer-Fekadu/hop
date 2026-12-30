//! The app shell: starts the engine, forwards its events and exposes it to the UI.

mod activity;
#[cfg(target_os = "android")]
mod phone;
#[cfg(any(mobile, test))]
mod release;
mod update;

use std::{path::PathBuf, sync::Mutex, time::Duration};

use hop_core::{
    Config, Decision, Device, HopError, Known, Network, Node, Outgoing, Record, Settings, doctor,
    logs, qr_svg,
};
use serde::Serialize;
#[cfg(target_os = "android")]
use serde_json::json;
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::sync::{RwLock, broadcast::error::RecvError};

/// The error shape the UI shows.
#[derive(Serialize)]
struct Failure {
    code: &'static str,
    message: String,
    hint: &'static str,
}

impl From<HopError> for Failure {
    fn from(e: HopError) -> Self {
        tracing::warn!(code = e.code(), detail = e.detail(), "{e}");
        Self {
            code: e.code(),
            message: e.to_string(),
            hint: e.hint(),
        }
    }
}

type Reply<T> = Result<T, Failure>;

/// The engine, or why it isn't running.
struct Engine(RwLock<Result<Node, HopError>>);

/// What is moving right now.
#[derive(Default)]
struct Shared(Mutex<activity::Activity>);

impl Engine {
    async fn node(&self) -> Reply<Node> {
        self.0.read().await.clone().map_err(Failure::from)
    }
}

/// What this device offers besides Hop. Known once the engine has started.
#[derive(Clone, Copy, Serialize)]
#[cfg_attr(target_os = "android", derive(serde::Deserialize))]
struct Abilities {
    tv: bool,
    files: bool,
    folders: bool,
    camera: bool,
}

#[derive(Default)]
struct Offers(std::sync::OnceLock<Abilities>);

const COMPUTER: Abilities = Abilities {
    tv: false,
    files: true,
    folders: true,
    camera: false,
};

#[derive(Serialize)]
struct Snapshot {
    settings: Settings,
    nearby: Vec<Device>,
    known: Vec<Known>,
    history: Vec<Record>,
    id: String,
    addresses: Vec<String>,
    platform: &'static str,
    version: String,
    #[serde(flatten)]
    abilities: Abilities,
}

#[tauri::command]
async fn snapshot(app: AppHandle, engine: State<'_, Engine>) -> Reply<Snapshot> {
    let node = engine.node().await?;
    Ok(Snapshot {
        settings: node.settings(),
        nearby: node.nearby(),
        known: node.known(),
        history: node.history(),
        id: node.id(),
        addresses: node.addresses(),
        platform: std::env::consts::OS,
        version: app.package_info().version.to_string(),
        abilities: *app.state::<Offers>().0.get().unwrap_or(&COMPUTER),
    })
}

#[tauri::command]
async fn send(engine: State<'_, Engine>, to: String, items: Vec<Outgoing>) -> Reply<String> {
    Ok(engine.node().await?.send(&to, items)?)
}

#[tauri::command]
async fn respond(engine: State<'_, Engine>, id: String, decision: Decision) -> Reply<bool> {
    Ok(engine.node().await?.respond(&id, decision))
}

#[tauri::command]
async fn cancel(engine: State<'_, Engine>, id: String) -> Reply<()> {
    engine.node().await?.cancel(&id);
    Ok(())
}

#[tauri::command]
async fn pause(engine: State<'_, Engine>, id: String, on: bool) -> Reply<()> {
    engine.node().await?.pause(&id, on);
    Ok(())
}

#[tauri::command]
async fn edit_device(
    engine: State<'_, Engine>,
    id: String,
    label: String,
    favorite: bool,
    trusted: bool,
) -> Reply<()> {
    let node = engine.node().await?;
    Ok(node.edit_device(&id, &label, favorite, trusted)?)
}

#[tauri::command]
async fn pin(engine: State<'_, Engine>, id: String, pinned: bool) -> Reply<()> {
    Ok(engine.node().await?.pin(&id, pinned)?)
}

#[tauri::command]
async fn clear_history(engine: State<'_, Engine>, id: Option<String>) -> Reply<()> {
    Ok(engine.node().await?.clear_history(id.as_deref())?)
}

#[derive(Serialize)]
struct Code {
    text: String,
    svg: String,
}

#[tauri::command]
async fn code(engine: State<'_, Engine>) -> Reply<Code> {
    let text = engine.node().await?.ticket();
    let svg = qr_svg(&text)?;
    Ok(Code { text, svg })
}

#[tauri::command]
async fn save_settings(app: AppHandle, engine: State<'_, Engine>, settings: Settings) -> Reply<()> {
    let mut slot = engine.0.write().await;
    let old = slot.clone()?;
    let restart = settings.needs_restart(&old.settings());
    if restart && app.state::<Shared>().0.lock().unwrap().busy() {
        return Err(HopError::Running.into());
    }
    old.save_settings(settings)?;
    if !restart {
        return Ok(());
    }
    // Name, visibility and internet access are fixed when the engine starts.
    old.shutdown().await;
    *slot = start(&app).await;
    slot.clone().map(drop).map_err(Failure::from)
}

#[tauri::command]
async fn forget(engine: State<'_, Engine>, id: String) -> Reply<()> {
    Ok(engine.node().await?.forget(&id)?)
}

#[derive(Serialize)]
struct Checkup {
    checks: Vec<doctor::Check>,
    report: String,
}

#[tauri::command]
async fn checks(engine: State<'_, Engine>) -> Reply<Checkup> {
    let node = engine.node().await?;
    let checks = doctor::run(&node).await;
    let report = doctor::report(&node, &checks);
    Ok(Checkup { checks, report })
}

#[tauri::command]
async fn reveal(app: AppHandle, path: PathBuf) -> Reply<()> {
    #[cfg(target_os = "android")]
    let result = {
        let phone = phone_of(&app);
        phone.show(&path).await
    };
    #[cfg(not(target_os = "android"))]
    let result = {
        use tauri_plugin_opener::OpenerExt;
        app.opener().reveal_item_in_dir(&path)
    };
    result.map_err(|e| {
        let reason = e.to_string();
        HopError::File { path, reason }.into()
    })
}

/// Opens the phone's own picker for "media", "audio", "files" or a "folder".
#[cfg(target_os = "android")]
#[tauri::command]
async fn pick(app: AppHandle, kind: String) -> Reply<Vec<Outgoing>> {
    let phone = phone_of(&app);
    Ok(phone.items("pick", json!({ "kind": kind })).await?)
}

/// The apps on this phone, for the user to choose from.
#[cfg(target_os = "android")]
#[tauri::command]
async fn apps(app: AppHandle) -> Reply<serde_json::Value> {
    let phone = phone_of(&app);
    Ok(phone.ask("apps").await?)
}

#[cfg(target_os = "android")]
#[tauri::command]
async fn pick_apps(app: AppHandle, ids: Vec<String>) -> Reply<Vec<Outgoing>> {
    let phone = phone_of(&app);
    Ok(phone.items("pickApps", json!({ "ids": ids })).await?)
}

/// Lets the user choose where received files go. Null when they went back.
#[cfg(target_os = "android")]
#[tauri::command]
async fn choose_folder(app: AppHandle) -> Reply<serde_json::Value> {
    let phone = phone_of(&app);
    Ok(phone.ask("chooseFolder").await?)
}

/// Matches the system bars to the page.
#[cfg(target_os = "android")]
#[tauri::command]
async fn appearance(app: AppHandle, color: String, dark: bool) -> Reply<()> {
    let phone = phone_of(&app);
    phone.appearance(&color, dark).await;
    Ok(())
}

/// Makes sure the scanner has let go of the camera.
#[cfg(target_os = "android")]
#[tauri::command]
async fn stop_camera(app: AppHandle) -> Reply<()> {
    phone_of(&app).stop_camera().await;
    Ok(())
}

/// What another app shared with Hop since the last call.
#[cfg(target_os = "android")]
#[tauri::command]
async fn take_shared(app: AppHandle) -> Reply<Vec<Outgoing>> {
    let phone = phone_of(&app);
    Ok(phone.items("takeShared", json!({})).await?)
}

/// Passes events to the UI and keeps the phone's notification current.
async fn follow(app: AppHandle, node: Node) {
    let mut events = node.events();
    let mut shown = activity::Status::default();
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    loop {
        let event = tokio::select! {
            event = events.recv() => match event {
                Ok(event) => Some(event),
                Err(RecvError::Lagged(n)) => {
                    tracing::warn!("the UI missed {n} events");
                    continue;
                }
                Err(RecvError::Closed) => break,
            },
            _ = tick.tick() => None,
        };
        let status = {
            let shared = app.state::<Shared>();
            let mut activity = shared.0.lock().unwrap();
            let now = event.as_ref().is_none_or(|e| activity.follow(e));
            now.then(|| activity.status(node.settings().background))
        };
        if let Some(status) = status.filter(|s| *s != shown) {
            #[cfg(target_os = "android")]
            phone_of(&app).service(&status).await;
            #[cfg(desktop)]
            show_on_taskbar(&app, &status);
            shown = status;
        }
        if let Some(event) = event {
            #[cfg(target_os = "android")]
            notify(&phone_of(&app), &event).await;
            #[cfg(desktop)]
            if let hop_core::Event::Offer { .. } | hop_core::Event::Verify { .. } = &event
                && let Some(window) = app.get_webview_window("main")
                && !window.is_focused().unwrap_or(true)
            {
                let kind = tauri::UserAttentionType::Informational;
                window.request_user_attention(Some(kind)).ok();
            }
            app.emit("hop", event).ok();
        }
    }
}

#[cfg(desktop)]
fn show_on_taskbar(app: &AppHandle, status: &activity::Status) {
    use tauri::window::{ProgressBarState, ProgressBarStatus};
    let state = ProgressBarState {
        status: Some(match (status.percent, status.paused) {
            (..0, _) => ProgressBarStatus::None,
            (_, true) => ProgressBarStatus::Paused,
            _ => ProgressBarStatus::Normal,
        }),
        progress: Some(status.percent.max(0) as u64),
    };
    if let Some(window) = app.get_webview_window("main") {
        window.set_progress_bar(state).ok();
    }
}

#[cfg(target_os = "android")]
async fn notify(phone: &phone::Phone, event: &hop_core::Event) {
    use hop_core::Event;
    match event {
        Event::Verify {
            peer,
            code,
            sending: false,
            ..
        } => {
            let title = format!("{} is connecting", peer.name);
            phone
                .attention(&title, &format!("Their screen should show {code}"))
                .await;
        }
        Event::Offer { peer, .. } => {
            let title = format!("{} wants to send you something", peer.name);
            phone.attention(&title, "Tap to accept or decline").await;
        }
        // In the gallery right away, not only when the last one is there.
        Event::Arrived { paths, .. } => phone.index(paths).await,
        Event::Finished { .. } => {
            phone
                .attention("Transfer finished", "Tap to open Hop")
                .await;
        }
        Event::Failed { message, .. } => phone.attention("Transfer stopped", message).await,
        _ => {}
    }
}

async fn start(app: &AppHandle) -> Result<Node, HopError> {
    let dirs = app.path();
    let failed = |e: tauri::Error| HopError::Start(e.to_string());
    let data_dir = dirs.app_local_data_dir().map_err(failed)?;
    #[cfg(target_os = "android")]
    let (platform, device_name, download_dir, opener) = {
        let phone = phone_of(app);
        let device = phone.device().await?;
        app.state::<Offers>().0.set(device.abilities).ok();
        let platform = if device.abilities.tv {
            "androidtv"
        } else {
            "android"
        };
        (
            platform,
            device.name,
            device.downloads,
            Some(phone.opener()),
        )
    };
    #[cfg(not(target_os = "android"))]
    let (platform, device_name, download_dir, opener) = {
        let host = std::env::var("COMPUTERNAME")
            .or_else(|_| std::fs::read_to_string("/etc/hostname"))
            .map(|h| h.trim().to_string())
            .ok()
            .filter(|h| !h.is_empty());
        let downloads = dirs
            .download_dir()
            .or_else(|_| dirs.app_data_dir().map(|d| d.join("Received")))
            .map_err(failed)?;
        let name = host.unwrap_or_else(|| format!("My {} device", std::env::consts::OS));
        (std::env::consts::OS, name, downloads, None)
    };
    let node = Node::start(Config {
        data_dir,
        defaults: Settings {
            device_name,
            download_dir,
            ..Default::default()
        },
        network: Network::Normal,
        platform: platform.into(),
        opener,
    })
    .await?;
    tokio::spawn(follow(app.clone(), node.clone()));
    Ok(node)
}

#[cfg(target_os = "android")]
fn phone_of(app: &AppHandle) -> phone::Phone {
    app.state::<phone::Phone>().inner().clone()
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();
    #[cfg(desktop)]
    let builder = builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build());
    #[cfg(target_os = "android")]
    let builder = builder
        .plugin(phone::init())
        .plugin(tauri_plugin_barcode_scanner::init());
    builder
        .manage(Shared::default())
        .manage(Offers::default())
        .manage(update::Updates::default())
        .setup(|app| {
            if let Ok(dir) = app.path().app_local_data_dir()
                && let Ok(guard) = logs::init(&dir, cfg!(debug_assertions))
            {
                app.manage(guard);
            }
            // The engine starts beside the window, not before it: Android calls
            // answer on the main thread, so waiting here would lock up.
            let handle = app.handle().clone();
            app.manage(Engine(RwLock::new(Err(HopError::Start("starting".into())))));
            let (locked, wait) = std::sync::mpsc::channel();
            tauri::async_runtime::spawn(async move {
                let engine = handle.state::<Engine>();
                let mut slot = engine.0.write().await;
                locked.send(()).ok();
                *slot = start(&handle).await;
                drop(slot);
                #[cfg(target_os = "android")]
                phone_of(&handle).watch(handle.clone()).await;
            });
            // From here on, commands wait for the engine instead of failing.
            wait.recv().ok();
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            snapshot,
            send,
            respond,
            cancel,
            code,
            save_settings,
            forget,
            pause,
            edit_device,
            pin,
            clear_history,
            checks,
            reveal,
            update::check_update,
            update::download_update,
            update::install_update,
            #[cfg(target_os = "android")]
            pick,
            #[cfg(target_os = "android")]
            stop_camera,
            #[cfg(target_os = "android")]
            take_shared,
            #[cfg(target_os = "android")]
            apps,
            #[cfg(target_os = "android")]
            pick_apps,
            #[cfg(target_os = "android")]
            choose_folder,
            #[cfg(target_os = "android")]
            appearance,
        ])
        .run(tauri::generate_context!())
        .expect("the window could not be opened");
}
