//! Finds, downloads, verifies and installs new versions.
//!
//! Every platform reads the same `latest.json` from the newest GitHub release
//! and accepts only files signed with Hop's key. Windows and Linux use Tauri's
//! updater. It doesn't support Android, so that part lives here.

use hop_core::HopError;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::sync::Mutex;

use crate::{Engine, Reply};

/// Tests build with their own address.
const MANIFEST: &str = match option_env!("HOP_UPDATE_URL") {
    Some(url) => url,
    None => "https://github.com/Abenezer-Fekadu/hop/releases/latest/download/latest.json",
};

#[cfg(desktop)]
const DOWNLOADS: &str = "https://github.com/Abenezer-Fekadu/hop/releases/latest";

#[derive(Default)]
pub struct Updates(Mutex<Option<platform::Found>>);

#[derive(Serialize)]
pub struct Available {
    version: String,
    notes: String,
}

fn failed(e: impl std::fmt::Display) -> HopError {
    HopError::Update(e.to_string())
}

/// Looks for a newer version.
#[tauri::command]
pub async fn check_update(app: AppHandle, updates: State<'_, Updates>) -> Reply<Option<Available>> {
    let found = platform::check(&app).await?;
    let available = found.as_ref().map(|f| Available {
        version: f.version(),
        notes: f.notes(),
    });
    *updates.0.lock().await = found;
    Ok(available)
}

/// Downloads and verifies what `check_update` found.
#[tauri::command]
pub async fn download_update(app: AppHandle, updates: State<'_, Updates>) -> Reply<()> {
    let mut slot = updates.0.lock().await;
    let found = slot.as_mut().ok_or_else(|| failed("nothing to download"))?;
    let progress = move |moved: u64, total: u64| {
        app.emit("update", (moved, total)).ok();
    };
    found.download(progress).await?;
    Ok(())
}

/// Installs what `download_update` fetched, and restarts where possible.
#[tauri::command]
pub async fn install_update(app: AppHandle, updates: State<'_, Updates>) -> Reply<()> {
    if app.state::<crate::Shared>().0.lock().unwrap().busy() {
        return Err(HopError::Running.into());
    }
    let slot = updates.0.lock().await;
    let found = slot.as_ref().ok_or_else(|| failed("nothing to install"))?;
    found.install(&app).await?;
    Ok(())
}

#[cfg(desktop)]
mod platform {
    use tauri_plugin_updater::{Update, UpdaterExt};

    use super::*;

    pub struct Found {
        update: Update,
        ready: Option<Vec<u8>>,
    }

    pub async fn check(app: &AppHandle) -> Result<Option<Found>, HopError> {
        let updater = app
            .updater_builder()
            .endpoints(vec![MANIFEST.parse().map_err(failed)?])
            .and_then(|b| b.build())
            .map_err(failed)?;
        let update = updater.check().await.map_err(failed)?;
        Ok(update.map(|update| Found {
            update,
            ready: None,
        }))
    }

    /// The .deb needs Debian's installer, which other systems lack even when
    /// the package was converted for them.
    fn can_replace_itself() -> bool {
        use tauri::utils::{config::BundleType, platform::bundle_type};
        if !cfg!(target_os = "linux") {
            return true;
        }
        match bundle_type() {
            Some(BundleType::AppImage) => std::env::var_os("APPIMAGE").is_some(),
            Some(BundleType::Deb) => std::path::Path::new("/usr/bin/dpkg").exists(),
            _ => false,
        }
    }

    fn by_hand(app: &AppHandle) -> HopError {
        use tauri_plugin_opener::OpenerExt;
        app.opener().open_url(DOWNLOADS, None::<&str>).ok();
        HopError::UpdateByHand
    }

    impl Found {
        pub fn version(&self) -> String {
            self.update.version.clone()
        }

        pub fn notes(&self) -> String {
            self.update.body.clone().unwrap_or_default()
        }

        pub async fn download(&mut self, progress: impl Fn(u64, u64)) -> Result<(), HopError> {
            let mut moved = 0;
            let chunk = |n: usize, total: Option<u64>| {
                moved += n as u64;
                progress(moved, total.unwrap_or(0));
            };
            let bytes = self.update.download(chunk, || {}).await.map_err(failed)?;
            self.ready = Some(bytes);
            Ok(())
        }

        pub async fn install(&self, app: &AppHandle) -> Result<(), HopError> {
            let bytes = self
                .ready
                .as_ref()
                .ok_or_else(|| failed("not downloaded"))?;
            if !can_replace_itself() {
                return Err(by_hand(app));
            }
            // Tell the other devices goodbye before this process is replaced.
            let engine = app.state::<Engine>();
            let mut slot = engine.0.write().await;
            if let Ok(node) = &*slot {
                node.shutdown().await;
            }
            match self.update.install(bytes) {
                Ok(()) => app.restart(),
                Err(e) => {
                    tracing::warn!("installing the update failed: {e}");
                    *slot = crate::start(app).await;
                    Err(if cfg!(target_os = "linux") {
                        by_hand(app)
                    } else {
                        failed(e)
                    })
                }
            }
        }
    }
}

#[cfg(mobile)]
mod platform {
    use std::path::PathBuf;

    use super::*;
    use crate::{phone::Phone, release};

    pub struct Found {
        release: release::Release,
        cache: PathBuf,
        ready: Option<PathBuf>,
    }

    pub async fn check(app: &AppHandle) -> Result<Option<Found>, HopError> {
        let cache = app.path().app_cache_dir().map_err(failed)?;
        let current = app.package_info().version.to_string();
        let job = move || release::newer(MANIFEST, release::TARGET, &current);
        let release = tokio::task::spawn_blocking(job).await.map_err(failed)?;
        Ok(release.map_err(failed)?.map(|release| Found {
            release,
            cache,
            ready: None,
        }))
    }

    impl Found {
        pub fn version(&self) -> String {
            self.release.version.clone()
        }

        pub fn notes(&self) -> String {
            self.release.notes.clone()
        }

        pub async fn download(
            &mut self,
            progress: impl Fn(u64, u64) + Send + 'static,
        ) -> Result<(), HopError> {
            let release = self.release.clone();
            std::fs::create_dir_all(&self.cache).map_err(failed)?;
            let path = self.cache.join("hop-update.apk");
            let to = path.clone();
            let job = move || release::fetch(&release, release::PUBLIC_KEY, &to, progress);
            let result = tokio::task::spawn_blocking(job).await.map_err(failed)?;
            result.map_err(failed)?;
            self.ready = Some(path);
            Ok(())
        }

        pub async fn install(&self, app: &AppHandle) -> Result<(), HopError> {
            let apk = self
                .ready
                .as_ref()
                .ok_or_else(|| failed("not downloaded"))?;
            let phone = app.state::<Phone>().inner().clone();
            match phone.install(apk).await {
                Err(e) if e.contains("permission") => Err(HopError::InstallBlocked),
                Err(e) if e.contains("verification") => Err(HopError::InstallStopped),
                Err(e) if e.contains("aborted") => Err(HopError::Cancelled),
                other => other.map_err(failed),
            }
        }
    }
}
