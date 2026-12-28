use iroh::{
    EndpointId,
    endpoint::{RecvStream, SendStream},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::error::{HopError, Result};

pub const ALPN: &[u8] = b"hop/1";
pub const VERSION: u16 = 1;
/// Covers an offer of [`MAX_ITEMS`] files with ordinary path lengths.
const MAX_MESSAGE: usize = 32 * 1024 * 1024;
const MAX_HELLO: usize = 4 * 1024;
pub const MAX_ITEMS: usize = 100_000;
pub const MAX_TEXT: usize = 1024 * 1024;

/// Close codes, so the other side learns why a connection ended.
pub mod close {
    pub const DONE: u32 = 0;
    pub const CANCELLED: u32 = 1;
    pub const DECLINED: u32 = 2;
    pub const BUSY: u32 = 3;
    pub const REPLACED: u32 = 4;
    pub const FAILED: u32 = 5;
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Hello {
    pub version: u16,
    pub name: String,
    pub platform: String,
    /// Sender: a commitment to its nonce. Receiver: the nonce itself.
    pub value: [u8; 32],
    /// Receiver: its user doesn't trust the sender, so both should see the
    /// number. Older versions don't say.
    #[serde(default)]
    pub compare: bool,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Reveal {
    pub nonce: [u8; 32],
    /// Both screens show the number, and the sender's user has to compare numbers before anything is offered.
    pub compare: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Item {
    File {
        path: String,
        size: u64,
        modified: Option<u64>,
    },
    Dir {
        path: String,
    },
    Text {
        text: String,
    },
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Offer {
    /// Stays the same across automatic reconnects of one transfer.
    pub session: [u8; 16],
    pub items: Vec<Item>,
}

/// What the receiver already holds of a file from an interrupted attempt.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Have {
    pub index: u32,
    pub offset: u64,
    pub hash: [u8; 32],
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Reply {
    Accept {
        have: Vec<Have>,
    },
    Done,
    Error {
        message: String,
    },
    /// The receiver's user paused or continued.
    Paused {
        on: bool,
    },
}

/// What the sender says after its offer.
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Notice {
    Paused { on: bool },
}

pub async fn write_msg<T: Serialize>(s: &mut SendStream, msg: &T) -> Result<()> {
    let body = serde_json::to_vec(msg).map_err(|e| HopError::Protocol(e.to_string()))?;
    let lost = |e: iroh::endpoint::WriteError| HopError::ConnectionLost(e.to_string());
    s.write_all(&(body.len() as u32).to_be_bytes())
        .await
        .map_err(lost)?;
    s.write_all(&body).await.map_err(lost)
}

pub async fn read_hello<T: DeserializeOwned>(r: &mut RecvStream) -> Result<T> {
    read_limited(r, MAX_HELLO).await
}

pub async fn read_msg<T: DeserializeOwned>(r: &mut RecvStream) -> Result<T> {
    read_limited(r, MAX_MESSAGE).await
}

async fn read_limited<T: DeserializeOwned>(r: &mut RecvStream, max: usize) -> Result<T> {
    let lost = |e: iroh::endpoint::ReadExactError| HopError::ConnectionLost(e.to_string());
    let mut len = [0u8; 4];
    r.read_exact(&mut len).await.map_err(lost)?;
    let len = u32::from_be_bytes(len) as usize;
    if len > max {
        return Err(HopError::Protocol(format!("message of {len} bytes")));
    }
    // Grow with what actually arrives instead of trusting the announced length.
    let mut body = Vec::new();
    while body.len() < len {
        let start = body.len();
        body.resize(len.min(start + 64 * 1024), 0);
        r.read_exact(&mut body[start..]).await.map_err(lost)?;
    }
    serde_json::from_slice(&body).map_err(|e| HopError::Protocol(e.to_string()))
}

pub fn random<const N: usize>() -> [u8; N] {
    let mut out = [0; N];
    getrandom::fill(&mut out).expect("system randomness is available");
    out
}

pub fn commitment(nonce: &[u8; 32]) -> [u8; 32] {
    blake3::derive_key("hop v1 nonce commitment", nonce)
}

/// Six digits both screens show. The sender commits to its nonce before seeing
/// the receiver's, so someone in the middle gets one blind guess in a million
/// and can't search for keys that produce a matching number.
pub fn short_code(sender: EndpointId, receiver: EndpointId, a: &[u8; 32], b: &[u8; 32]) -> String {
    let mut h = blake3::Hasher::new_derive_key("hop v1 short code");
    h.update(sender.as_bytes());
    h.update(receiver.as_bytes());
    h.update(a);
    h.update(b);
    let n = u64::from_le_bytes(h.finalize().as_bytes()[..8].try_into().unwrap());
    let n = n % 1_000_000;
    format!("{:03} {:03}", n / 1000, n % 1000)
}

/// Names come from strangers: drop control and text-direction characters that
/// could make one device pass for another.
pub fn clean_name(name: &str) -> String {
    let hidden = |c: char| {
        c.is_control()
            || matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
    };
    let name: String = name.chars().filter(|c| !hidden(*c)).take(60).collect();
    match name.trim() {
        "" => "Unknown device".into(),
        n => n.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_depends_on_every_input() {
        let (x, y) = (
            iroh::SecretKey::generate().public(),
            iroh::SecretKey::generate().public(),
        );
        let base = short_code(x, y, &[1; 32], &[2; 32]);
        assert_eq!(base.len(), 7);
        assert_eq!(base, short_code(x, y, &[1; 32], &[2; 32]));
        assert_ne!(base, short_code(y, x, &[1; 32], &[2; 32]));
        assert_ne!(base, short_code(x, y, &[3; 32], &[2; 32]));
    }

    #[test]
    fn names_are_cleaned() {
        assert_eq!(clean_name("Mum\u{202e}\n's phone"), "Mum's phone");
        assert_eq!(clean_name(" \u{200b} "), "Unknown device");
    }
}
