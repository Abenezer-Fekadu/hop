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
    /// -1 when there is nothing to measure.
    pub percent: i32,
}

struct Moving {
    peer: String,
    sending: bool,
    moved: u64,
    total: u64,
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
                };
                self.0.insert(id.clone(), moving);
                true
            }
            Event::Progress { id, moved, .. } => {
                if let Some(m) = self.0.get_mut(id) {
                    m.moved = *moved;
                }
                false
            }
            Event::Finished { id, .. } | Event::Failed { id, .. } => self.0.remove(id).is_some(),
            _ => false,
        }
    }

    pub fn busy(&self) -> bool {
        !self.0.is_empty()
    }

    pub fn status(&self, background: bool) -> Status {
        let (moved, total) = self
            .0
            .values()
            .fold((0, 0), |(m, t), x| (m + x.moved, t + x.total));
        let percent = (moved * 100).checked_div(total).map_or(-1, |p| p as i32);
        let title = match self.0.values().next() {
            None => "Ready to receive".into(),
            Some(_) if self.0.len() > 1 => format!("{} transfers", self.0.len()),
            Some(m) if m.sending => format!("Sending to {}", m.peer),
            Some(m) => format!("Receiving from {}", m.peer),
        };
        Status {
            keep: background || self.busy(),
            busy: self.busy(),
            title,
            text: if percent >= 0 {
                format!("{percent}%")
            } else {
                String::new()
            },
            percent,
        }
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
                bytes: 200,
                ..Default::default()
            },
        }));
        a.follow(&Event::Progress {
            id: "1".into(),
            moved: 50,
            total: 200,
            bytes_per_sec: 1,
            path: None,
        });
        let s = a.status(false);
        assert!(s.keep && s.busy);
        assert_eq!((s.title.as_str(), s.percent), ("Sending to Laptop", 25));
        a.follow(&Event::Finished {
            id: "1".into(),
            paths: vec![],
            texts: vec![],
            seconds: 1.0,
        });
        assert!(!a.busy());
    }
}
