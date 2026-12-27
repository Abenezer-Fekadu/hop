# Hop: plan

Send files, folders, text and links between any two devices. Fast, private, and clear about what went wrong when something does.

"Hop" is a working title. Changing it means the product name and identifier in `app/src-tauri/tauri.conf.json`, plus the visible strings.

## Decisions

| Question | Choice | Why |
|---|---|---|
| Engine | Rust, one crate | Same fast code on every platform, no garbage collector in the data path |
| Transport | iroh 1.x (QUIC) | Direct device-to-device connections, falls back to an encrypted relay, stable API |
| App shell | Tauri 2 | One project for Windows, macOS, Linux, Android and iOS, with small installers |
| UI | Svelte 5 | Compiles to little code; the page never touches file contents |
| Identity | A key pair per device | No accounts and no server holding user data |

### What was considered instead

- **Flutter.** Mature on mobile and the closest rival. The transfer engine would still have to be Rust for this speed, which adds a language bridge. It is the fallback if Tauri disappoints on phones: the engine wouldn't change.
- **Electron.** No phone support, large installers.
- **A website using WebRTC.** Reaches everything, but slower, unreliable for large files, and can't run in the background. Useful as a guest mode (phase 3), not as the product.
- **Native app per platform.** Best polish, five times the work.

## How it fits together

```
app/src            UI (Svelte)
   | commands and events
app/src-tauri      shell: windows, dialogs, start and restart
   |
crates/hop-core    identity, discovery, verification, transfer, diagnostics
   |
crates/hop-cli     the same engine in a terminal
```

Rules that keep it healthy: no UI code in `hop-core`; the UI only receives events and sends commands; every failure is a `HopError` with a code and a hint.

## How a transfer works

1. **Find.** Nearby devices announce themselves on the local network (mDNS). A Hop code or QR does the same job where that is blocked.
2. **Verify.** Both screens show the same six digits. Until the sender confirms, not even file names are sent. Hop codes skip this for the sender, because the code contains the receiver's key.
3. **Offer.** The receiver sees names and size, then accepts or declines.
4. **Move.** Up to eight files at once, each with its own stream. Disk and hashing run on separate threads from the network.
5. **Check and place.** Every file's BLAKE3 hash must match before it leaves the staging folder. Existing files are never overwritten.
6. **Recover.** If the connection drops, the sender reconnects and continues from the last matching byte.

## Security

| Threat | Protection |
|---|---|
| Someone reads the traffic | TLS 1.3 over QUIC, end to end. Relays only forward encrypted data |
| Someone pretends to be your phone | Six digits, with the sender's random value committed first, so an attacker gets one guess in a million |
| Malicious file names (`../../`) | Refused; names unsafe on any platform are rewritten |
| A stranger floods you with requests | At most four unknown devices at a time, and nothing is saved without a yes |
| A partial file is changed on disk | Rehashed before resuming, and sent again if it differs |
| Reports leak private details | IP addresses and the home folder are removed. Read a report before posting it: file or device names can still appear |

Known gaps, to close before a public release:

- The identity key is a file only the user can read (on Windows it relies on the profile folder's permissions). Move it to the system keychain.
- With internet access on, iroh's public servers can see that a device is online, its IP address and its relay. They can't see its name, files or contacts. Running our own relay removes that dependency.
- Hop codes contain the device's local IP addresses. Share them only with the person sending.
- No outside security review yet.

## Troubleshooting

- **Fix a problem** in the app, or `hop check`: tests storage, network, discovery, relay and speed, each with a fix.
- `hop check --to <device>`: shows whether a device is reachable, directly or by relay, and the delay.
- **Copy report**: results and recent log, with addresses removed.
- `HOP_LOG=hop_core=trace,iroh=debug`: detailed logs.
- Error codes such as `HOP-NET-1` are stable, so they can be searched and documented.

When the usual way fails, in order: nearby list, Hop code, phone hotspot, internet relay, and later the browser guest mode.

## Phases

**1. Foundation (built).** Engine, terminal app, desktop app, diagnostics, tests. Tested on Linux so far; Windows and macOS build in CI and still need a run on real machines.

**2. Phones.** The largest unknown, so it comes next.
- Android: generate the project, hold the multicast lock, read shared files through content links, run transfers in a foreground service, appear in the share menu, scan QR codes.
- iOS: local network and multicast permissions (Apple must approve multicast), share extension, Files access. iOS suspends apps in the background, so long transfers need the app open.
- Done when a 1 GB video goes both ways between Android, iPhone and a computer, and survives a locked screen on Android.

**3. Any device, without installing.** A web page that opens from a QR code. iroh runs in the browser through its relay, so it stays encrypted, at lower speed. Suited to a borrowed computer or a TV.

**4. Daily comfort.** Tray icon and start at login, notifications, system share menus on desktop, clipboard sync between trusted devices, several receivers at once, history, Amharic and other languages.

**5. Release.** Signed installers (Apple and Windows certificates cost money), auto-update, own relay, keychain storage, security review, store listings.

## Targets to hold

- A nearby device appears within 3 seconds.
- Three actions from opening the app to sending to a trusted device.
- Wi-Fi is the bottleneck, not Hop: at least 90% of what `iperf3` measures between the same devices.
- An interrupted transfer never starts again from zero.
