use std::{
    fs,
    path::{Path, PathBuf},
};

use tracing_subscriber::{EnvFilter, fmt, layer::SubscriberExt, util::SubscriberInitExt};

/// Keep the returned guard alive: dropping it flushes and stops the log file.
pub type Guard = tracing_appender::non_blocking::WorkerGuard;

/// Logs to a daily file (a week is kept) and optionally to the terminal.
/// `HOP_LOG` overrides the level, for example `HOP_LOG=hop_core=trace,iroh=debug`.
pub fn init(data_dir: &Path, terminal: bool) -> std::io::Result<Guard> {
    let dir = dir(data_dir);
    fs::create_dir_all(&dir)?;
    let file = tracing_appender::rolling::Builder::new()
        .rotation(tracing_appender::rolling::Rotation::DAILY)
        .filename_prefix("hop")
        .filename_suffix("log")
        .max_log_files(7)
        .build(&dir)
        .map_err(std::io::Error::other)?;
    let (writer, guard) = tracing_appender::non_blocking(file);
    let filter = EnvFilter::try_from_env("HOP_LOG")
        .unwrap_or_else(|_| EnvFilter::new("warn,hop_core=debug,iroh::_events::path=debug"));
    tracing_subscriber::registry()
        .with(filter)
        .with(fmt::layer().with_ansi(false).with_writer(writer))
        .with(terminal.then(|| fmt::layer().with_writer(std::io::stderr)))
        .try_init()
        .ok();
    Ok(guard)
}

fn dir(data_dir: &Path) -> PathBuf {
    data_dir.join("logs")
}

/// The last `lines` lines of the newest log file.
pub fn tail(data_dir: &Path, lines: usize) -> String {
    let newest = fs::read_dir(dir(data_dir))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .max();
    let text = newest
        .and_then(|p| fs::read(p).ok())
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_default();
    let all: Vec<_> = text.lines().collect();
    all[all.len().saturating_sub(lines)..].join("\n")
}
