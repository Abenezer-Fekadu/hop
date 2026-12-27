//! What is moving right now, summed up for the phone's notification and for
//! deciding whether it is safe to restart into an update.

use std::collections::HashMap;

use hop_core::Event;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Status {
    /// Keep the app running at all.
    pub keep: bool,
    /// Something is moving, so the processor and Wi-Fi have to stay awake.
    pub busy: bool,
    pub title: String,
    pub text: String,
    /// Everything that moves is on hold by this device.
    pub paused: bool,
    /// -1 when there is nothing to measure.
    pub percent: i32,
}

struct Moving {
    peer: String,
    sending: bool,
    moved: u64,
    total: u64,
    speed: u64,
    here: bool,
    there: bool,
    reconnecting: bool,
}

#[derive(Default)]
pub struct Activity(HashMap<String, Moving>);

impl Activity {
    /// Takes in one event. Returns true when it is worth showing right away.
    pub fn follow(&mut self, event: &Event) -> bool {
        match event {
            Event::Started {
                id,
                peer,
                sending,
                summary,
            } => {
                let moving = Moving {
                    peer: peer.name.clone(),
                    sending: *sending,
                    moved: 0,
                    total: summary.bytes,
                    speed: 0,
                    here: false,
                    there: false,
                    reconnecting: false,
                };
                self.0.insert(id.clone(), moving);
                true
            }
            Event::Progress {
                id,
                moved,
                bytes_per_sec,
                ..
            } => {
                if let Some(m) = self.0.get_mut(id) {
                    m.moved = *moved;
                    m.speed = *bytes_per_sec;
                    m.reconnecting = false;
                }
                false
            }
            Event::Paused { id, here, there } => {
                if let Some(m) = self.0.get_mut(id) {
                    (m.here, m.there) = (*here, *there);
                }
                true
            }
            Event::Reconnecting { id, .. } => {
                if let Some(m) = self.0.get_mut(id) {
                    m.reconnecting = true;
                }
                true
            }
            Event::Finished { id, .. } | Event::Failed { id, .. } => self.0.remove(id).is_some(),
            _ => false,
        }
    }

    pub fn busy(&self) -> bool {
        !self.0.is_empty()
    }

    #[cfg_attr(desktop, allow(dead_code))]
    pub fn ids(&self) -> Vec<String> {
        self.0.keys().cloned().collect()
    }

    pub fn status(&self, background: bool) -> Status {
        let (moved, total) = self
            .0
            .values()
            .fold((0, 0), |(m, t), x| (m + x.moved, t + x.total));
        let percent = (moved * 100).checked_div(total).map_or(-1, |p| p as i32);
        let title = match self.0.values().next() {
            None => "Ready to receive".into(),
            Some(_) if self.0.len() > 1 && self.0.values().all(|m| m.sending) => {
                format!("Sending to {} devices", self.0.len())
            }
            Some(_) if self.0.len() > 1 => format!("{} transfers", self.0.len()),
            Some(m) if m.sending => format!("Sending to {}", m.peer),
            Some(m) => format!("Receiving from {}", m.peer),
        };
        let all = |f: fn(&Moving) -> bool| self.busy() && self.0.values().all(f);
        let paused = all(|m| m.here);
        let speed: u64 = self.0.values().map(|m| m.speed).sum();
        let text = if paused {
            "Paused".into()
        } else if all(|m| m.here || m.there) {
            "Paused on the other device".into()
        } else if all(|m| m.reconnecting) {
            "Reconnecting".into()
        } else if percent < 0 {
            String::new()
        } else {
            let left = (total - moved.min(total)).checked_div(speed);
            let left = match left {
                Some(s) if s < 60 => format!(", {s} s left"),
                Some(s) if s < 36_000 => format!(", {} min left", s.div_ceil(60)),
                _ => String::new(),
            };
            format!(
                "{} of {}, {}/s{left}",
                size(moved),
                size(total),
                size(speed)
            )
        };
        Status {
            paused,
            text,
            keep: background || self.busy(),
            busy: self.busy(),
            title,
            percent,
        }
    }
}

fn size(n: u64) -> String {
    match n {
        1_000_000_000.. => format!("{:.2} GB", n as f64 / 1e9),
        1_000_000.. => format!("{:.1} MB", n as f64 / 1e6),
        _ => format!("{} KB", n / 1000),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hop_core::{ItemSummary, Peer};

    #[test]
    fn follows_a_transfer() {
        let mut a = Activity::default();
        assert!(!a.status(false).keep);
        assert_eq!(a.status(true).title, "Ready to receive");
        assert!(a.follow(&Event::Started {
            id: "1".into(),
            peer: Peer {
                id: String::new(),
                name: "Laptop".into(),
                platform: String::new(),
                trusted: false,
            },
            sending: true,
            summary: ItemSummary {
                bytes: 200_000_000,
                ..Default::default()
            },
        }));
        a.follow(&Event::Progress {
            id: "1".into(),
            moved: 50_000_000,
            total: 200_000_000,
            bytes_per_sec: 10_000_000,
            path: None,
        });
        let s = a.status(false);
        assert!(s.keep && s.busy);
        assert_eq!((s.title.as_str(), s.percent), ("Sending to Laptop", 25));
        assert_eq!(s.text, "50.0 MB of 200.0 MB, 10.0 MB/s, 15 s left");
        assert!(a.follow(&Event::Paused {
            id: "1".into(),
            here: true,
            there: false,
        }));
        let s = a.status(false);
        assert!(s.paused && s.busy);
        assert_eq!(s.text, "Paused");
        a.follow(&Event::Finished {
            id: "1".into(),
            paths: vec![],
            texts: vec![],
            seconds: 1.0,
        });
        assert!(!a.busy());
    }
}
