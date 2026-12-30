//! The bridge to HopPlugin.kt: what Android only offers to its own code.

use std::{os::fd::FromRawFd, path::PathBuf, sync::Arc};

use hop_core::{HopError, Node, Opener, Outgoing};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use tauri::{
    AppHandle, Emitter, Manager, Wry,
    ipc::{Channel, InvokeResponseBody},
    plugin::{Builder, PluginHandle, TauriPlugin},
};

use crate::{Engine, activity::Status};

#[derive(Clone)]
pub struct Phone(PluginHandle<Wry>);

#[derive(Deserialize)]
pub struct Device {
    pub name: String,
    pub downloads: PathBuf,
    #[serde(flatten)]
    pub abilities: crate::Abilities,
}

pub fn init() -> TauriPlugin<Wry> {
    Builder::new("phone")
        .setup(|app, api| {
            let handle =
                api.register_android_plugin("io.github.abenezerfekadu.hop", "HopPlugin")?;
            app.manage(Phone(handle));
            Ok(())
        })
        .build()
}

fn selection(reason: String) -> HopError {
    HopError::File {
        path: "selection".into(),
        reason,
    }
}

impl Phone {
    async fn call<T: DeserializeOwned>(&self, command: &str, args: Value) -> Result<T, String> {
        let reply = self.0.run_mobile_plugin_async(command, args).await;
        reply.map_err(|e| e.to_string())
    }

    pub async fn device(&self) -> Result<Device, HopError> {
        let reply = self.call("device", json!({})).await;
        reply.map_err(HopError::Start)
    }

    /// Lets the engine read picked files. Called from its worker threads.
    pub fn opener(&self) -> Opener {
        #[derive(Deserialize)]
        struct Reply {
            fd: i32,
        }
        let handle = self.0.clone();
        Arc::new(move |uri| {
            let reply: Reply = handle
                .run_mobile_plugin("open", json!({ "uri": uri }))
                .map_err(std::io::Error::other)?;
            // SAFETY: Kotlin detached the descriptor, so this is its only owner.
            Ok(unsafe { std::fs::File::from_raw_fd(reply.fd) })
        })
    }

    pub async fn items(&self, command: &str, args: Value) -> Result<Vec<Outgoing>, HopError> {
        #[derive(Deserialize)]
        struct Reply {
            items: Vec<Outgoing>,
        }
        let reply: Result<Reply, _> = self.call(command, args).await;
        reply.map(|r| r.items).map_err(selection)
    }

    /// Runs a command that answers `{ "value": … }`.
    pub async fn ask(&self, command: &str) -> Result<Value, HopError> {
        let mut reply: Value = self.call(command, json!({})).await.map_err(selection)?;
        Ok(reply["value"].take())
    }

    pub async fn appearance(&self, color: &str, dark: bool) {
        self.fire("appearance", json!({ "color": color, "dark": dark }))
            .await;
    }

    pub async fn stop_camera(&self) {
        self.fire("stopCamera", json!({})).await;
    }

    pub async fn service(&self, s: &Status) {
        let args = json!({
            "keep": s.keep, "busy": s.busy, "title": s.title, "text": s.text, "percent": s.percent,
            "paused": s.paused,
        });
        self.fire("service", args).await;
    }

    pub async fn attention(&self, title: &str, text: &str) {
        self.fire("attention", json!({ "title": title, "text": text }))
            .await;
    }

    pub async fn index(&self, paths: &[PathBuf]) {
        self.fire("index", json!({ "paths": paths })).await;
    }

    pub async fn show(&self, path: &std::path::Path) -> Result<(), String> {
        self.call::<Option<Value>>("show", json!({ "path": path }))
            .await
            .map(drop)
    }

    /// Only returns when it fails: success replaces the running app.
    pub async fn install(&self, apk: &std::path::Path) -> Result<(), String> {
        self.call::<Option<Value>>("install", json!({ "path": apk }))
            .await
            .map(drop)
    }

    async fn fire(&self, command: &str, args: Value) {
        if let Err(e) = self.call::<Option<Value>>(command, args).await {
            tracing::warn!("{command} failed: {e}");
        }
    }

    /// Follows network changes and content shared from other apps.
    pub async fn watch(&self, app: AppHandle) {
        let channel: Channel = Channel::new(move |body| {
            let InvokeResponseBody::Json(text) = body else {
                return Ok(());
            };
            if text.contains("shared") {
                app.emit("shared", ())?;
            } else if let Some(action) = ["pause", "resume", "cancel"]
                .into_iter()
                .find(|a| text.contains(a))
            {
                // A button on the notification, which covers all transfers.
                let ids = app.state::<crate::Shared>().0.lock().unwrap().ids();
                let app = app.clone();
                tauri::async_runtime::spawn(async move {
                    let Ok(node) = app.state::<Engine>().node().await else {
                        return;
                    };
                    for id in ids {
                        match action {
                            "cancel" => node.cancel(&id),
                            _ => node.pause(&id, action == "pause"),
                        }
                    }
                });
            } else if text.contains("network") {
                let app = app.clone();
                tauri::async_runtime::spawn(async move {
                    let node: Option<Node> = app.state::<Engine>().0.read().await.clone().ok();
                    if let Some(node) = node {
                        node.network_changed().await;
                    }
                });
            }
            Ok(())
        });
        self.fire("watch", json!({ "channel": channel })).await;
    }
}
