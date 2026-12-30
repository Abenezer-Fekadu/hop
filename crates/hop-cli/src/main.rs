//! `hop` in a terminal: for servers, scripts, and testing the engine without a UI.

use std::{
    io::{IsTerminal, Write},
    path::PathBuf,
    time::Duration,
};

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use hop_core::{
    Config, Decision, Device, Event, Network, Node, Outgoing, PathKind, Settings, doctor, logs,
};
use tokio::sync::broadcast::error::RecvError;

#[derive(Parser)]
#[command(
    name = "hop",
    version,
    about = "Send files and text between devices, encrypted end to end"
)]
struct Cli {
    /// Where identity, settings and logs live
    #[arg(long, global = true)]
    data_dir: Option<PathBuf>,
    /// Name other devices see
    #[arg(long, global = true)]
    name: Option<String>,
    /// Never use relays or the internet
    #[arg(long, global = true)]
    lan_only: bool,
    /// Print logs to the terminal
    #[arg(long, short, global = true)]
    verbose: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Wait for files and text from other devices
    Receive {
        /// Folder to save into
        #[arg(long, short)]
        into: Option<PathBuf>,
        /// Accept everything without asking (anyone who can reach you can send)
        #[arg(long)]
        yes: bool,
    },
    /// Send files, folders or text
    Send {
        paths: Vec<PathBuf>,
        #[arg(long, short)]
        text: Option<String>,
        /// A nearby device's name, or a Hop code
        #[arg(long)]
        to: String,
        /// Skip the number check for nearby devices (only safe on a network you trust)
        #[arg(long)]
        yes: bool,
    },
    /// Show devices on this network
    List,
    /// Find out why devices can't connect
    Check {
        /// Also try to reach this device (name or Hop code)
        #[arg(long)]
        to: Option<String>,
        /// Print a full report to share; addresses are removed
        #[arg(long)]
        report: bool,
    },
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    let data_dir = match &cli.data_dir {
        Some(d) => d.clone(),
        // Separate from the app: two programs can't share one identity at once.
        None => dirs::data_dir().context("no data folder")?.join("hop-cli"),
    };
    let _guard = logs::init(&data_dir, cli.verbose)?;
    let hostname = std::env::var("HOSTNAME")
        .or_else(|_| std::env::var("COMPUTERNAME"))
        .or_else(|_| std::fs::read_to_string("/etc/hostname"));
    let mut settings = Settings {
        device_name: hostname.map_or("Terminal".into(), |h| h.trim().to_string()),
        download_dir: std::env::current_dir()?,
        ..Default::default()
    };
    if let Some(name) = &cli.name {
        settings.device_name = name.clone();
    }
    settings.internet = !cli.lan_only;
    settings.discoverable = matches!(cli.command, Command::Receive { .. });
    if let Command::Receive {
        into: Some(dir), ..
    } = &cli.command
    {
        std::fs::create_dir_all(dir)?;
        settings.download_dir = dir.canonicalize()?;
    }
    let node = Node::start(Config {
        data_dir,
        defaults: settings,
        platform: std::env::consts::OS.into(),
        network: Network::Normal,
        opener: None,
    })
    .await
    .map_err(explain)?;

    let result = tokio::select! {
        r = run(&node, cli.command) => r,
        _ = tokio::signal::ctrl_c() => Err(anyhow::anyhow!("stopped")),
    };
    tokio::time::timeout(Duration::from_secs(3), node.shutdown())
        .await
        .ok();
    result
}

async fn run(node: &Node, command: Command) -> Result<()> {
    match command {
        Command::Receive { yes, .. } => {
            let mut events = node.events();
            if node.settings().internet {
                tokio::time::timeout(Duration::from_secs(5), wait_for_address(node))
                    .await
                    .ok();
            }
            println!(
                "Ready as \"{}\". Your Hop code:\n\n{}\n",
                node.settings().device_name,
                node.ticket()
            );
            loop {
                show(node, &mut events, yes, None).await?;
            }
        }
        Command::Send {
            paths,
            text,
            to,
            yes,
        } => {
            let mut items: Vec<_> = paths
                .into_iter()
                .map(|path| Outgoing::Path { path })
                .collect();
            items.extend(text.map(|text| Outgoing::Text { text }));
            if items.is_empty() {
                bail!("nothing to send: give a file, a folder or --text");
            }
            let to = resolve(node, &to).await?;
            let mut events = node.events();
            let id = node.send(&to, items).map_err(explain)?;
            show(node, &mut events, yes, Some(&id)).await
        }
        Command::List => {
            println!("Looking for 4 seconds...");
            tokio::time::sleep(Duration::from_secs(4)).await;
            let devices = node.nearby();
            for d in &devices {
                println!(
                    "  {}  ({}){}",
                    d.name,
                    d.platform,
                    if d.trusted { "  trusted" } else { "" }
                );
            }
            if devices.is_empty() {
                println!("None found. Run `hop check` to find out why, or use a Hop code.");
            }
            Ok(())
        }
        Command::Check { to, report } => {
            let target = match &to {
                Some(t) => Some(resolve(node, t).await?),
                None => {
                    tokio::time::sleep(Duration::from_secs(3)).await;
                    None
                }
            };
            let checks = doctor::run(node).await;
            if report {
                println!("{}", doctor::report(node, &checks));
            } else {
                for c in &checks {
                    let mark = match c.status {
                        doctor::Status::Ok => "ok  ",
                        doctor::Status::Warn => "warn",
                        doctor::Status::Fail => "FAIL",
                        doctor::Status::Skipped => "skip",
                    };
                    println!("{mark}  {}: {}", c.name, c.summary);
                    if !c.fix.is_empty() {
                        println!("      {}", c.fix);
                    }
                }
            }
            if let Some(t) = target {
                let p = doctor::probe(node, &t).await.map_err(explain)?;
                let path = p.path.map_or("unknown path".into(), |p| {
                    let kind = if p.kind == PathKind::Direct {
                        "directly"
                    } else {
                        "through a relay"
                    };
                    format!("{kind}, {:.1} ms round trip", p.rtt_ms)
                });
                println!("ok    Other device: reached in {} ms, {path}", p.connect_ms);
            }
            Ok(())
        }
    }
}

async fn wait_for_address(node: &Node) {
    let empty = node.ticket().len();
    while node.ticket().len() == empty {
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

/// Finds a nearby device by name, or passes a Hop code through.
async fn resolve(node: &Node, to: &str) -> Result<String> {
    if to.starts_with("hop1") {
        return Ok(to.into());
    }
    let matches = |d: &Device| d.name.eq_ignore_ascii_case(to) || d.id == to;
    for _ in 0..50 {
        let found: Vec<_> = node.nearby().into_iter().filter(matches).collect();
        match found.as_slice() {
            [] => tokio::time::sleep(Duration::from_millis(200)).await,
            [one] => return Ok(one.id.clone()),
            _ => bail!("several devices are called \"{to}\"; use a Hop code instead"),
        }
    }
    bail!("no nearby device called \"{to}\". Try `hop list`, `hop check`, or a Hop code.")
}

/// Follows events. With `only`, returns when that transfer ends.
async fn show(
    node: &Node,
    events: &mut tokio::sync::broadcast::Receiver<Event>,
    yes: bool,
    only: Option<&str>,
) -> Result<()> {
    let live = std::io::stderr().is_terminal();
    let mut route = None;
    loop {
        let event = match events.recv().await {
            Ok(e) => e,
            Err(RecvError::Lagged(_)) => continue,
            Err(RecvError::Closed) => bail!("Hop stopped"),
        };
        match event {
            Event::Verify {
                id,
                peer,
                code,
                sending: true,
            } => {
                println!("Check that {} shows this number: {code}", peer.name);
                let same = yes || ask("Same number?").await;
                node.respond(
                    &id,
                    if same {
                        Decision::Accept
                    } else {
                        Decision::Decline
                    },
                );
            }
            Event::Verify { peer, code, .. } => {
                println!("{} wants to send something. Number: {code}", peer.name);
            }
            Event::Offer {
                id, peer, summary, ..
            } => {
                println!(
                    "{} offers {} file(s), {} text(s), {}: {}",
                    peer.name,
                    summary.files,
                    summary.texts,
                    size(summary.bytes),
                    summary.names.join(", ")
                );
                let ok = yes || ask("Accept?").await;
                node.respond(
                    &id,
                    if ok {
                        Decision::Accept
                    } else {
                        Decision::Decline
                    },
                );
            }
            Event::Started { peer, sending, .. } => {
                println!(
                    "{} {}",
                    if sending {
                        "Sending to"
                    } else {
                        "Receiving from"
                    },
                    peer.name
                );
            }
            Event::Progress {
                moved,
                total,
                bytes_per_sec,
                path,
                ..
            } => {
                route = path.or(route);
                if live && total > 0 {
                    eprint!("\r{:3}%  {}/s   ", moved * 100 / total, size(bytes_per_sec));
                    std::io::stderr().flush().ok();
                }
            }
            Event::Paused { here, there, .. } => {
                println!(
                    "{}",
                    if here || there {
                        "Paused"
                    } else {
                        "Continuing"
                    }
                );
            }
            Event::Reconnecting { attempt, .. } => {
                println!("Connection dropped, reconnecting (try {attempt})")
            }
            Event::Finished {
                id,
                paths,
                texts,
                seconds,
            } => {
                let how = route.take().map_or("", |p| match p.kind {
                    PathKind::Direct => ", direct",
                    PathKind::Relay => ", through a relay",
                });
                println!("Done in {seconds:.1} s{how}");
                for p in paths {
                    println!("  {}", p.display());
                }
                for t in texts {
                    println!("{t}");
                }
                if only == Some(id.as_str()) {
                    return Ok(());
                }
            }
            Event::Failed {
                id,
                code,
                message,
                hint,
            } => {
                if only == Some(id.as_str()) {
                    bail!("{message} [{code}]\n{hint}");
                }
                println!("{message} [{code}]\n{hint}");
            }
            Event::Nearby { .. } | Event::Arrived { .. } => {}
        }
    }
}

async fn ask(question: &str) -> bool {
    print!("{question} [y/N] ");
    std::io::stdout().flush().ok();
    let line = tokio::task::spawn_blocking(|| {
        let mut s = String::new();
        std::io::stdin().read_line(&mut s).map(|_| s)
    });
    matches!(line.await, Ok(Ok(s)) if s.trim().eq_ignore_ascii_case("y"))
}

fn size(bytes: u64) -> String {
    match bytes {
        b if b >= 1_000_000_000 => format!("{:.2} GB", b as f64 / 1e9),
        b if b >= 1_000_000 => format!("{:.1} MB", b as f64 / 1e6),
        b if b >= 1_000 => format!("{:.0} KB", b as f64 / 1e3),
        b => format!("{b} B"),
    }
}

fn explain(e: hop_core::HopError) -> anyhow::Error {
    anyhow::anyhow!("{e} [{}]\n{}", e.code(), e.hint())
}
