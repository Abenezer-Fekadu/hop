use std::path::PathBuf;

pub type Result<T, E = HopError> = std::result::Result<T, E>;

/// Every failure a user can meet. Each has a stable code for bug reports and a
/// hint that says what to try next.
#[derive(Debug, Clone, thiserror::Error)]
pub enum HopError {
    #[error("Couldn't reach the other device")]
    Unreachable(String),
    #[error("The connection dropped")]
    ConnectionLost(String),
    #[error("The other device declined")]
    Declined,
    #[error("The transfer was cancelled")]
    Cancelled,
    #[error("The other device is busy")]
    Busy,
    #[error("Nobody answered in time")]
    TimedOut,
    #[error("The devices run incompatible versions of Hop")]
    Version { ours: u16, theirs: u16 },
    #[error("That code isn't a valid Hop code")]
    BadTicket,
    #[error("Security check failed")]
    Security(String),
    #[error("Not enough free space: {needed} bytes needed, {free} available")]
    NoSpace { needed: u64, free: u64 },
    #[error("{} can't be used: {reason}", path.display())]
    File { path: PathBuf, reason: String },
    #[error("A file arrived damaged")]
    Corrupt(String),
    #[error("The other device reported a problem: {0}")]
    Remote(String),
    #[error("The other device sent something unexpected")]
    Protocol(String),
    #[error("Hop couldn't update itself")]
    Update(String),
    #[error("Android needs your permission to update Hop")]
    InstallBlocked,
    #[error("Google Play Protect stopped the update")]
    InstallStopped,
    #[error("This copy of Hop can't replace itself")]
    UpdateByHand,
    #[error("A transfer is running")]
    Running,
    #[error("Hop couldn't start")]
    Start(String),
}

impl HopError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Unreachable(_) => "HOP-NET-1",
            Self::ConnectionLost(_) => "HOP-NET-2",
            Self::TimedOut => "HOP-NET-3",
            Self::Busy => "HOP-NET-4",
            Self::Declined => "HOP-USER-1",
            Self::Cancelled => "HOP-USER-2",
            Self::BadTicket => "HOP-CODE-1",
            Self::Version { .. } => "HOP-VER-1",
            Self::Security(_) => "HOP-SEC-1",
            Self::NoSpace { .. } => "HOP-FILE-1",
            Self::File { .. } => "HOP-FILE-2",
            Self::Corrupt(_) => "HOP-FILE-3",
            Self::Remote(_) => "HOP-REMOTE-1",
            Self::Protocol(_) => "HOP-PROTO-1",
            Self::Update(_) => "HOP-UPD-1",
            Self::InstallBlocked => "HOP-UPD-2",
            Self::UpdateByHand => "HOP-UPD-3",
            Self::InstallStopped => "HOP-UPD-4",
            Self::Running => "HOP-USER-3",
            Self::Start(_) => "HOP-START-1",
        }
    }

    pub fn hint(&self) -> &'static str {
        match self {
            Self::Unreachable(_) => {
                "Check that Hop is open on both devices. If they are on the same Wi-Fi, use the Hop code instead of the nearby list: guest networks often hide devices from each other."
            }
            Self::ConnectionLost(_) => "Send the same files again. Hop picks up where it stopped.",
            Self::TimedOut => "Ask the other person to accept, then send again.",
            Self::Busy => "Wait for its current request to finish, then send again.",
            Self::Declined | Self::Cancelled => "Nothing more was sent.",
            Self::BadTicket => "Copy the whole code, starting with \"hop1\".",
            Self::Version { .. } => "Update Hop on both devices.",
            Self::Security(_) => {
                "Don't retry on this network. Use a Hop code shown on the other device's screen."
            }
            Self::NoSpace { .. } => "Free up space or choose another download folder.",
            Self::File { .. } => "Check that the file still exists and that Hop may open it.",
            Self::Corrupt(_) => "Send it again. If it keeps happening, check the disk.",
            Self::Remote(_) => "Look at the message on the other device.",
            Self::Protocol(_) => {
                "Update Hop on both devices, then export a report if it continues."
            }
            Self::Update(_) => {
                "Check the internet connection and try again, or download the newest version from GitHub."
            }
            Self::InstallBlocked => {
                "Turn on \"Allow from this source\" for Hop, come back, and choose Update again."
            }
            Self::InstallStopped => {
                "It doesn't know Hop, which isn't in the Play Store. To go on, choose Update again, then \"More details\" and \"Install anyway\"."
            }
            Self::UpdateByHand => {
                "The download page is open in your browser. The AppImage works on every Linux and updates itself."
            }
            Self::Running => "Let it finish or cancel it, then try again.",
            Self::Start(_) => "Run diagnostics to see which part of the setup failed.",
        }
    }

    /// Technical cause, for logs and reports.
    pub fn detail(&self) -> Option<&str> {
        match self {
            Self::Unreachable(d)
            | Self::ConnectionLost(d)
            | Self::Security(d)
            | Self::Corrupt(d)
            | Self::Protocol(d)
            | Self::Update(d)
            | Self::Start(d) => Some(d),
            _ => None,
        }
    }

    pub(crate) fn retryable(&self) -> bool {
        matches!(self, Self::ConnectionLost(_))
    }

    pub(crate) fn file(path: impl Into<PathBuf>, e: impl std::fmt::Display) -> Self {
        Self::File {
            path: path.into(),
            reason: e.to_string(),
        }
    }
}
