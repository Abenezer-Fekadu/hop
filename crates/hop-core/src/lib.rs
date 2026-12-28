//! Hop's engine: identity, discovery, verification, transfers and diagnostics.
//!
//! Every front end (desktop, mobile, CLI) drives the same [`Node`] and listens
//! to the same stream of [`Event`]s. No UI code belongs in this crate.

mod beacon;
mod discovery;
pub mod doctor;
mod error;
pub mod logs;
mod node;
mod paths;
mod protocol;
mod store;
mod ticket;
mod transfer;

pub use error::{HopError, Result};
pub use node::{
    Config, Decision, Device, Event, ItemSummary, Network, Node, Opener, Outgoing, PathInfo,
    PathKind, Peer, Shared, TransferId,
};
pub use store::{Known, Record, Settings};
pub use ticket::qr_svg;
