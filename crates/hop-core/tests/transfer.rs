//! Two real devices talking over loopback.

use std::{fs, path::Path, time::Duration};

use hop_core::{Config, Decision, Event, Network, Node, Outgoing, Settings, doctor};
use tempfile::TempDir;
use tokio::sync::broadcast::Receiver;

struct Dev {
    node: Node,
    events: Receiver<Event>,
    dir: TempDir,
}

impl Dev {
    async fn new(name: &str) -> Self {
        // Shown when a test fails, or with --nocapture.
        tracing_subscriber::fmt()
            .with_env_filter(
                std::env::var("HOP_LOG").unwrap_or_else(|_| "hop_core=debug,iroh=info".into()),
            )
            .with_test_writer()
            .try_init()
            .ok();
        let dir = tempfile::tempdir().unwrap();
        let downloads = dir.path().join("downloads");
        fs::create_dir(&downloads).unwrap();
        let node = Node::start(Config {
            data_dir: dir.path().join("data"),
            defaults: Settings {
                device_name: name.into(),
                download_dir: downloads,
                ..Default::default()
            },
            platform: std::env::consts::OS.into(),
            network: Network::Loopback,
            opener: Some(std::sync::Arc::new(|uri| {
                fs::File::open(uri.trim_start_matches("test:"))
            })),
        })
        .await
        .unwrap();
        let events = node.events();
        Self { node, events, dir }
    }

    fn downloads(&self) -> std::path::PathBuf {
        self.dir.path().join("downloads")
    }

    async fn until<T>(&mut self, mut pick: impl FnMut(Event) -> Option<T>) -> T {
        tokio::time::timeout(Duration::from_secs(30), async {
            loop {
                if let Some(t) = pick(self.events.recv().await.unwrap()) {
                    return t;
                }
            }
        })
        .await
        .expect("expected event never came")
    }

    async fn offer(&mut self) -> String {
        self.until(|e| match e {
            Event::Offer { id, .. } => Some(id),
            Event::Failed { message, .. } => panic!("{message}"),
            _ => None,
        })
        .await
    }

    async fn finished(&mut self) -> (Vec<std::path::PathBuf>, Vec<String>) {
        self.until(|e| match e {
            Event::Finished { paths, texts, .. } => Some((paths, texts)),
            Event::Failed { code, message, .. } => panic!("{code} {message}"),
            _ => None,
        })
        .await
    }

    async fn failed(&mut self) -> String {
        self.until(|e| match e {
            Event::Failed { code, .. } => Some(code),
            Event::Finished { .. } => panic!("finished"),
            _ => None,
        })
        .await
    }
}

fn file(p: &Path) -> Outgoing {
    Outgoing::Path { path: p.into() }
}

fn noise(len: usize) -> Vec<u8> {
    let mut out = vec![0; len];
    blake3::Hasher::new().finalize_xof().fill(&mut out);
    out
}

#[tokio::test(flavor = "multi_thread")]
async fn sends_folders_files_and_text() {
    let (mut a, mut b) = (Dev::new("A").await, Dev::new("B").await);
    let src = tempfile::tempdir().unwrap();
    let trip = src.path().join("trip");
    fs::create_dir_all(trip.join("day 1/empty")).unwrap();
    fs::write(trip.join("day 1/été.jpg"), noise(3_000_000)).unwrap();
    fs::write(trip.join("zero"), b"").unwrap();
    for i in 0..200 {
        fs::write(trip.join(format!("{i}.txt")), format!("file {i}")).unwrap();
    }
    let note = src.path().join("note.txt");
    fs::write(&note, "hi").unwrap();
    fs::write(b.downloads().join("note.txt"), "already here").unwrap();

    let text = Outgoing::Text {
        text: "https://example.com".into(),
    };
    a.node
        .send(&b.node.ticket(), vec![file(&trip), file(&note), text])
        .unwrap();
    let id = b.offer().await;
    assert!(b.node.respond(&id, Decision::Accept));
    let (paths, texts) = b.finished().await;
    a.finished().await;

    assert_eq!(paths.len(), 2);
    assert_eq!(texts, ["https://example.com"]);
    let got = b.downloads();
    assert_eq!(
        fs::read(got.join("trip/day 1/été.jpg")).unwrap(),
        noise(3_000_000)
    );
    assert!(got.join("trip/day 1/empty").is_dir());
    assert_eq!(fs::read(got.join("trip/zero")).unwrap(), b"");
    assert_eq!(fs::read(got.join("trip/199.txt")).unwrap(), b"file 199");
    assert_eq!(fs::read(got.join("note.txt")).unwrap(), b"already here");
    assert_eq!(fs::read(got.join("note (2).txt")).unwrap(), b"hi");
    assert_eq!(fs::read_dir(got.join(".hop-partial")).unwrap().count(), 0);
}

/// Android hands over files as handles, with names that aren't their paths.
#[tokio::test(flavor = "multi_thread")]
async fn sends_from_handles() {
    let (mut a, mut b) = (Dev::new("A").await, Dev::new("B").await);
    let src = tempfile::tempdir().unwrap();
    let real = src.path().join("1000042");
    fs::write(&real, noise(2_000_000)).unwrap();
    let entry = |path: &str, dir| hop_core::Shared {
        uri: format!("test:{}", real.display()),
        path: path.into(),
        size: if dir { 0 } else { 2_000_000 },
        modified: Some(1_700_000_000),
        dir,
        thumb: None,
    };
    let entries = vec![entry("Camera", true), entry("Camera/IMG 1.jpg", false)];
    a.node
        .send(&b.node.ticket(), vec![Outgoing::Shared { entries }])
        .unwrap();
    let id = b.offer().await;
    b.node.respond(&id, Decision::Accept);
    b.finished().await;
    a.finished().await;
    assert_eq!(
        fs::read(b.downloads().join("Camera/IMG 1.jpg")).unwrap(),
        noise(2_000_000)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn declining_reaches_the_sender() {
    let (mut a, mut b) = (Dev::new("A").await, Dev::new("B").await);
    a.node
        .send(&b.node.ticket(), vec![Outgoing::Text { text: "x".into() }])
        .unwrap();
    let id = b.offer().await;
    b.node.respond(&id, Decision::Decline);
    assert_eq!(a.failed().await, "HOP-USER-1");
}

/// A trusted device can skip the question, but only when the user turned that on.
#[tokio::test(flavor = "multi_thread")]
async fn trust_and_auto_accept() {
    let (mut a, mut b) = (Dev::new("A").await, Dev::new("B").await);
    let text = || vec![Outgoing::Text { text: "x".into() }];
    a.node.send(&b.node.ticket(), text()).unwrap();
    let id = b.offer().await;
    b.node.respond(&id, Decision::AcceptAndTrust);
    b.finished().await;
    a.finished().await;
    assert_eq!(b.node.known().iter().filter(|d| d.trusted).count(), 1);

    a.node.send(&b.node.ticket(), text()).unwrap();
    let id = b.offer().await;
    b.node.respond(&id, Decision::Accept);
    b.finished().await;
    a.finished().await;

    let mut s = b.node.settings();
    s.auto_accept_trusted = true;
    b.node.save_settings(s).unwrap();
    a.node.send(&b.node.ticket(), text()).unwrap();
    b.finished().await;
    a.finished().await;

    b.node.forget(&a.node.id()).unwrap();
    a.node.send(&b.node.ticket(), text()).unwrap();
    b.offer().await;
}

/// Trust on one side only: the other still wants the number, so both show it.
#[tokio::test(flavor = "multi_thread")]
async fn both_show_the_number_or_neither() {
    let (mut a, mut b) = (Dev::new("A").await, Dev::new("B").await);
    let text = || vec![Outgoing::Text { text: "x".into() }];
    a.node.send(&b.node.ticket(), text()).unwrap();
    let id = b.offer().await;
    b.node.respond(&id, Decision::AcceptAndTrust);
    b.finished().await;
    a.finished().await;
    let number = |e| match e {
        Event::Verify {
            id, code, sending, ..
        } => Some((id, code, sending)),
        Event::Offer { .. } => panic!("offered without the number"),
        _ => None,
    };

    // Both ways between B, who trusts A, and A, who doesn't trust B yet.
    let to_b = a.node.known()[0].id.to_string();
    let to_a = b.node.known()[0].id.to_string();
    let sent = a.node.send(&to_b, text()).unwrap();
    let (id, code, sending) = a.until(number).await;
    assert!(sending && id == sent);
    assert_eq!(b.until(number).await.1, code);
    a.node.respond(&id, Decision::Accept);
    let id = b.offer().await;
    b.node.respond(&id, Decision::Accept);
    b.finished().await;
    a.finished().await;

    b.node.send(&to_a, text()).unwrap();
    let (id, code, sending) = b.until(number).await;
    assert!(sending);
    assert_eq!(a.until(number).await.1, code);
    b.node.respond(&id, Decision::Accept);
    let id = a.offer().await;
    a.node.respond(&id, Decision::AcceptAndTrust);
    a.finished().await;
    b.finished().await;

    // Now that both trust each other, nobody is asked for it.
    b.node.send(&to_a, text()).unwrap();
    a.until(|e| match e {
        Event::Verify { .. } => panic!("asked again"),
        Event::Offer { .. } => Some(()),
        _ => None,
    })
    .await;
}

/// Interrupt a large transfer, then send it again: it must resume and match.
#[tokio::test(flavor = "multi_thread")]
async fn resumes_after_interruption() {
    let (mut a, mut b) = (Dev::new("A").await, Dev::new("B").await);
    let src = tempfile::tempdir().unwrap();
    let big = src.path().join("big.bin");
    let data = noise(300_000_000);
    fs::write(&big, &data).unwrap();

    let sent = a.node.send(&b.node.ticket(), vec![file(&big)]).unwrap();
    let id = b.offer().await;
    b.node.respond(&id, Decision::Accept);
    b.until(|e| matches!(e, Event::Progress { moved, .. } if moved > 60_000_000).then_some(()))
        .await;
    a.node.cancel(&sent);
    assert_eq!(b.failed().await, "HOP-USER-2");
    assert_eq!(a.failed().await, "HOP-USER-2");
    assert!(!b.downloads().join("big.bin").exists());
    let staging = fs::read_dir(b.downloads().join(".hop-partial"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap();
    let kept = fs::metadata(staging.path().join("0")).unwrap().len();
    assert!(kept > 30_000_000, "only {kept} bytes were kept");

    a.node.send(&b.node.ticket(), vec![file(&big)]).unwrap();
    let id = b.offer().await; // Cancelling means it has to ask again.
    b.node.respond(&id, Decision::Accept);
    let first = b
        .until(|e| match e {
            // It stays at zero while the sender checks what is already there.
            Event::Progress { moved, .. } => (moved > 0).then_some(moved),
            Event::Finished { .. } => Some(u64::MAX),
            _ => None,
        })
        .await;
    assert!(
        first >= kept,
        "started again: {first}, though {kept} were there"
    );
    a.finished().await;
    assert!(fs::read(b.downloads().join("big.bin")).unwrap() == data);
}

/// Complete files are usable while others are still coming, and a retry neither
/// sends nor saves them twice.
#[tokio::test(flavor = "multi_thread")]
async fn files_arrive_one_by_one() {
    let (mut a, mut b) = (Dev::new("A").await, Dev::new("B").await);
    let src = tempfile::tempdir().unwrap();
    let trip = src.path().join("trip");
    fs::create_dir(&trip).unwrap();
    let first = noise(60_000_000);
    let last = noise(250_000_000);
    fs::write(src.path().join("a.bin"), &first).unwrap();
    fs::write(src.path().join("empty.txt"), "").unwrap();
    fs::write(trip.join("small.txt"), "small").unwrap();
    fs::write(trip.join("z.bin"), &last).unwrap();
    let all = || {
        let names = ["a.bin", "empty.txt", "trip"];
        names.map(|n| file(&src.path().join(n))).to_vec()
    };
    fs::write(b.downloads().join("a.bin"), "mine").unwrap();
    fs::create_dir(b.downloads().join("trip")).unwrap();

    let sent = a.node.send(&b.node.ticket(), all()).unwrap();
    let id = b.offer().await;
    b.node.respond(&id, Decision::Accept);
    let mut seen = vec![];
    b.until(|e| {
        match e {
            Event::Arrived { paths, .. } => seen.extend(paths),
            Event::Finished { .. } => panic!("finished before anything arrived"),
            _ => {}
        }
        (seen.len() == 3).then_some(())
    })
    .await;
    // The small ones and the first large one, while the last is on its way.
    assert!(fs::read(b.downloads().join("a (2).bin")).unwrap() == first);
    assert!(b.downloads().join("trip (2)/small.txt").exists());
    a.node.cancel(&sent);
    b.failed().await;
    a.failed().await;
    assert!(!b.downloads().join("trip (2)/z.bin").exists());

    // One that was deleted in between comes again.
    fs::remove_file(b.downloads().join("empty.txt")).unwrap();
    a.node.send(&b.node.ticket(), all()).unwrap();
    let id = b.offer().await;
    b.node.respond(&id, Decision::Accept);
    let (paths, _) = b.finished().await;
    a.finished().await;
    let at = |n: &str| b.downloads().join(n);
    assert_eq!(paths, [at("a (2).bin"), at("empty.txt"), at("trip (2)")]);
    assert!(fs::read(at("trip (2)/z.bin")).unwrap() == last);
    let mut names: Vec<_> = fs::read_dir(b.downloads())
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| n != ".hop-partial")
        .collect();
    names.sort();
    assert_eq!(
        names,
        ["a (2).bin", "a.bin", "empty.txt", "trip", "trip (2)"]
    );
}

/// Whoever cancels, the other side has to learn of it at once, not wait for a
/// reconnect. Also meant to be run with packet loss.
#[tokio::test(flavor = "multi_thread")]
async fn cancelling_reaches_the_other_side() {
    let src = tempfile::tempdir().unwrap();
    let big = src.path().join("big.bin");
    fs::write(&big, noise(300_000_000)).unwrap();
    for by_sender in [true, false] {
        let (mut a, mut b) = (Dev::new("A").await, Dev::new("B").await);
        let sent = a.node.send(&b.node.ticket(), vec![file(&big)]).unwrap();
        let id = b.offer().await;
        b.node.respond(&id, Decision::Accept);
        b.until(|e| matches!(e, Event::Progress { moved, .. } if moved > 0).then_some(()))
            .await;
        let other = if by_sender {
            a.node.cancel(&sent);
            &mut b
        } else {
            b.node.cancel(&id);
            &mut a
        };
        let told = tokio::time::timeout(Duration::from_secs(2), other.failed()).await;
        assert_eq!(told.expect("it never heard"), "HOP-USER-2");
    }
}

/// The sender hanging up after a transfer is its normal end, at any moment.
#[tokio::test(flavor = "multi_thread")]
async fn many_in_a_row_all_finish() {
    let (mut a, mut b) = (Dev::new("A").await, Dev::new("B").await);
    let text = || vec![Outgoing::Text { text: "x".into() }];
    a.node.send(&b.node.ticket(), text()).unwrap();
    let id = b.offer().await;
    b.node.respond(&id, Decision::AcceptAndTrust);
    b.finished().await;
    a.finished().await;
    let mut s = b.node.settings();
    s.auto_accept_trusted = true;
    b.node.save_settings(s).unwrap();
    let count = std::env::var("HOP_TEST_COUNT").map_or(200, |n| n.parse().unwrap());
    for _ in 0..count {
        a.node.send(&b.node.ticket(), text()).unwrap();
        b.finished().await;
        a.finished().await;
    }
}

/// Leftovers that no longer match the source must be sent again, not trusted.
#[tokio::test(flavor = "multi_thread")]
async fn a_partial_that_differs_is_not_reused() {
    let (mut a, mut b) = (Dev::new("A").await, Dev::new("B").await);
    let src = tempfile::tempdir().unwrap();
    let big = src.path().join("big.bin");
    let data = noise(200_000_000);
    fs::write(&big, &data).unwrap();
    let sent = a.node.send(&b.node.ticket(), vec![file(&big)]).unwrap();
    let id = b.offer().await;
    b.node.respond(&id, Decision::Accept);
    b.until(|e| matches!(e, Event::Progress { moved, .. } if moved > 5_000_000).then_some(()))
        .await;
    a.node.cancel(&sent);
    b.failed().await;
    a.failed().await;

    let staging = fs::read_dir(b.downloads().join(".hop-partial"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap();
    let part = staging.path().join("0");
    let mut bytes = fs::read(&part).unwrap();
    bytes[1000] ^= 1;
    fs::write(&part, bytes).unwrap();

    a.node.send(&b.node.ticket(), vec![file(&big)]).unwrap();
    let id = b.offer().await;
    b.node.respond(&id, Decision::Accept);
    b.finished().await;
    a.finished().await;
    assert!(fs::read(b.downloads().join("big.bin")).unwrap() == data);
}

#[tokio::test(flavor = "multi_thread")]
async fn receiver_problems_are_explained_not_retried() {
    let (mut a, mut b) = (Dev::new("A").await, Dev::new("B").await);
    // A file where the staging folder has to go makes saving impossible.
    fs::write(b.downloads().join(".hop-partial"), "in the way").unwrap();
    let src = tempfile::tempdir().unwrap();
    let f = src.path().join("f");
    fs::write(&f, "x").unwrap();
    a.node.send(&b.node.ticket(), vec![file(&f)]).unwrap();
    let id = b.offer().await;
    b.node.respond(&id, Decision::Accept);
    assert_eq!(a.failed().await, "HOP-REMOTE-1");
    assert_eq!(b.failed().await, "HOP-FILE-2");
}

#[tokio::test(flavor = "multi_thread")]
async fn bad_input_is_refused() {
    let mut a = Dev::new("A").await;
    let text = || vec![Outgoing::Text { text: "x".into() }];
    assert_eq!(
        a.node.send("nonsense", text()).unwrap_err().code(),
        "HOP-CODE-1"
    );
    assert!(a.node.send(&a.node.ticket(), text()).is_err());
    let b = Dev::new("B").await;
    a.node
        .send(&b.node.ticket(), vec![file(Path::new("/no/such/file"))])
        .unwrap();
    assert_eq!(a.failed().await, "HOP-FILE-2");
}

#[tokio::test(flavor = "multi_thread")]
async fn diagnostics_and_probe() {
    let (a, b) = (Dev::new("A").await, Dev::new("B").await);
    let code = b.node.ticket();
    let (checks, probe) = tokio::join!(doctor::run(&a.node), doctor::probe(&a.node, &code));
    assert_eq!(checks.len(), 5);
    assert_eq!(checks[0].status, doctor::Status::Ok, "{checks:?}");
    assert!(probe.unwrap().path.is_some());
    assert!(doctor::report(&a.node, &checks).contains("Download folder"));
}

/// Either side can hold a transfer, both are told, and nothing is lost.
#[tokio::test(flavor = "multi_thread")]
async fn both_sides_can_pause() {
    let (mut a, mut b) = (Dev::new("A").await, Dev::new("B").await);
    let src = tempfile::tempdir().unwrap();
    let big = src.path().join("big.MP4");
    fs::write(&big, noise(600_000_000)).unwrap();
    let sent = a.node.send(&b.node.ticket(), vec![file(&big)]).unwrap();
    let got = b.offer().await;
    b.node.respond(&got, Decision::Accept);
    for sender_pauses in [true, false] {
        let (me, other, id) = if sender_pauses {
            (&mut a, &mut b, &sent)
        } else {
            (&mut b, &mut a, &got)
        };
        me.until(|e| matches!(e, Event::Progress { .. }).then_some(()))
            .await;
        me.node.pause(id, true);
        other
            .until(|e| {
                matches!(
                    e,
                    Event::Paused {
                        there: true,
                        here: false,
                        ..
                    }
                )
                .then_some(())
            })
            .await;
        // When the sender pauses, what is already on its way still lands.
        let settle = if sender_pauses { 700 } else { 150 };
        tokio::time::sleep(Duration::from_millis(settle)).await;
        let moved = |e| match e {
            Event::Progress { moved, .. } => Some(moved),
            Event::Finished { .. } => panic!("finished while paused"),
            _ => None,
        };
        let mut fresh = b.node.events();
        std::mem::swap(&mut b.events, &mut fresh);
        let before = b.until(moved).await;
        tokio::time::sleep(Duration::from_millis(400)).await;
        let mut fresh = b.node.events();
        std::mem::swap(&mut b.events, &mut fresh);
        assert_eq!(b.until(moved).await, before);
        let me = if sender_pauses { &a } else { &b };
        me.node
            .pause(if sender_pauses { &sent } else { &got }, false);
    }
    let (paths, _) = b.finished().await;
    a.finished().await;
    assert_eq!(fs::read(&paths[0]).unwrap(), noise(600_000_000));

    let (sent, got) = (a.node.history(), b.node.history());
    assert_eq!((sent.len(), got.len()), (1, 1));
    assert!(sent[0].sending && !got[0].sending);
    assert_eq!(sent[0].paths, [big]);
    assert_eq!(got[0].paths, paths);
    assert_eq!(got[0].summary.types["mp4"], 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn remembers_devices_and_history() {
    let (mut a, mut b) = (Dev::new("A").await, Dev::new("B").await);
    let text = || {
        vec![Outgoing::Text {
            text: "secret".into(),
        }]
    };
    for _ in 0..2 {
        a.node.send(&b.node.ticket(), text()).unwrap();
        let id = b.offer().await;
        b.node.respond(&id, Decision::Accept);
        b.finished().await;
        a.finished().await;
    }
    let known = a.node.known();
    assert_eq!(known.len(), 1);
    assert!(!known[0].trusted && !known[0].addresses.is_empty());
    let id = known[0].id.to_string();
    // Trust can't be switched on from a settings screen.
    a.node.edit_device(&id, " Desk ", true, true).unwrap();
    let known = a.node.known();
    assert_eq!(known[0].shown_name(), "Desk");
    assert!(known[0].favorite && !known[0].trusted);

    // The remembered address is enough to reach it, without a code.
    a.node.send(&id, text()).unwrap();
    let ask = a
        .until(|e| match e {
            Event::Verify { id, peer, .. } => Some((id, peer.name)),
            _ => None,
        })
        .await;
    assert_eq!(ask.1, "Desk");
    a.node.respond(&ask.0, Decision::Accept);
    let id = b.offer().await;
    b.node.respond(&id, Decision::Accept);
    b.finished().await;
    a.finished().await;

    let history = b.node.history();
    assert_eq!(history.len(), 3);
    b.node.pin(&history[1].id, true).unwrap();
    b.node.clear_history(None).unwrap();
    let left = b.node.history();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].id, history[1].id);
    let saved = fs::read_to_string(b.dir.path().join("data/history.json")).unwrap();
    assert!(!saved.contains("secret"));
}
