//! The app shell: starts the engine, forwards its events and exposes it to the UI.

use std::path::PathBuf;

use hop_core::{
    Config, Decision, Device, HopError, Network, Node, Outgoing, Settings, TrustedDevice, doctor,
    logs, qr_svg,
};
use serde::Serialize;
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

impl Engine {
    async fn node(&self) -> Reply<Node> {
        self.0.read().await.clone().map_err(Failure::from)
    }
}

#[derive(Serialize)]
struct Snapshot {
    settings: Settings,
    nearby: Vec<Device>,
    trusted: Vec<TrustedDevice>,
    platform: &'static str,
}

#[tauri::command]
async fn snapshot(engine: State<'_, Engine>) -> Reply<Snapshot> {
    let node = engine.node().await?;
    Ok(Snapshot {
        settings: node.settings(),
        nearby: node.nearby(),
        trusted: node.trusted(),
        platform: std::env::consts::OS,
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
    old.save_settings(settings)?;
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
    use tauri_plugin_opener::OpenerExt;
    app.opener().reveal_item_in_dir(&path).map_err(|e| {
        HopError::File {
            path,
            reason: e.to_string(),
        }
        .into()
    })
}

async fn start(app: &AppHandle) -> Result<Node, HopError> {
    let dirs = app.path();
    let failed = |e: tauri::Error| HopError::Start(e.to_string());
    let data_dir = dirs.app_local_data_dir().map_err(failed)?;
    let download_dir = dirs
        .download_dir()
        .or_else(|_| dirs.app_data_dir().map(|d| d.join("Received")))
        .map_err(failed)?;
    let host = std::env::var("COMPUTERNAME")
        .or_else(|_| std::fs::read_to_string("/etc/hostname"))
        .map(|h| h.trim().to_string())
        .ok()
        .filter(|h| !h.is_empty());
    let node = Node::start(Config {
        data_dir,
        defaults: Settings {
            device_name: host.unwrap_or_else(|| format!("My {} device", std::env::consts::OS)),
            download_dir,
            ..Default::default()
        },
        network: Network::Normal,
    })
    .await?;
    let (mut events, app) = (node.events(), app.clone());
    tokio::spawn(async move {
        loop {
            match events.recv().await {
                Ok(event) => drop(app.emit("hop", event)),
                Err(RecvError::Lagged(n)) => tracing::warn!("the UI missed {n} events"),
                Err(RecvError::Closed) => break,
            }
        }
    });
    Ok(node)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            if let Ok(dir) = app.path().app_local_data_dir()
                && let Ok(guard) = logs::init(&dir, cfg!(debug_assertions))
            {
                app.manage(guard);
            }
            let handle = app.handle().clone();
            let node = tauri::async_runtime::block_on(async move { start(&handle).await });
            app.manage(Engine(RwLock::new(node)));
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
            checks,
            reveal
        ])
        .run(tauri::generate_context!())
        .expect("the window could not be opened");
}
