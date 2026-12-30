# Hop: plan

Send files, folders, text and links between any two devices. Fast, private, and clear about what went wrong when something does.

"Hop" is a working title. Changing it means the product name and visible strings. The identifier `io.github.abenezerfekadu.hop` has to stay: Android and the desktop settings folder treat another one as a different app.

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
2. **Verify.** Both screens show the same six digits, unless each device trusts the other. Until the sender confirms, not even file names are sent. Hop codes skip this for the sender, because the code contains the receiver's key.
3. **Offer.** The receiver sees names and size, then accepts or declines.
4. **Move.** Up to eight files at once, each with its own stream. Disk and hashing run on separate threads from the network.
5. **Check and place.** Every file's BLAKE3 hash must match before it leaves the staging folder. Each file moves to the download folder as soon as it is complete, and from 32 MB on files go one after another, so the first is usable early. A list of what arrived keeps a retry from sending or saving it twice. Existing files are never overwritten.
6. **Recover.** If the connection drops, the sender reconnects and continues from the last matching byte.

Either side can pause. The connection stays open while it waits, and only the side that paused can continue. Sending to several devices is one transfer for each, so one that declines doesn't hold up the others.

## What is kept on the device

- **Devices** (`devices.json`): name, own label, favorite, trusted, last used and known addresses. Trust can be removed in Settings, but only the number check gives it.
- **History** (`history.json`): the last 300 transfers plus pinned ones. The words of a text message are never stored. It can be turned off.

## Android

- A foreground service keeps a transfer running with the screen off, and shows its progress with Pause, Continue and Cancel. Receiving in the background is optional and uses the same service.
- Apps are sent as their installer. An app delivered in parts goes as one `.apks` file, which Hop on the other phone installs. Parts made for one phone may not fit another.
- Received files go to a folder in Download or Documents, because Android lets apps write nowhere else without broad access.
- Android TV uses the same app. `remote.ts` moves the focus with the arrows of a remote. Tiles for photos and files are hidden where the TV has no file picker, which leaves apps and text to send. TVs show no notifications, so a request is only seen while Hop is open.

## Updates

Each release carries `latest.json` with a signature for every installer. The app checks it, downloads the update, verifies the signature against the key built into it, and then asks. Android's installer also requires the same signing key as the installed copy. Losing that key means existing Android installs can never update, so keep a backup.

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

Nearby devices are found in two ways at once: mDNS, and asking every address of the local network on UDP port 47653. The second works where routers filter multicast or a firewall blocks it.

When the usual way fails, in order: nearby list, Hop code, phone hotspot, internet relay, and later the browser guest mode.

## Phases

**1. Foundation (built).** Engine, terminal app, desktop app, diagnostics, tests. Tested on Linux so far; Windows and macOS build in CI and still need a run on real machines.

**2. Phones.**
- Android (built): tested on emulators in CI; still needs runs on real phones, above all brands that stop background apps.
- iOS: local network and multicast permissions (Apple must approve multicast), share extension, Files access. iOS suspends apps in the background, so long transfers need the app open.
- Done when a 1 GB video goes both ways between Android, iPhone and a computer, and survives a locked screen on Android.

**3. Any device, without installing.** A web page that opens from a QR code. iroh runs in the browser through its relay, so it stays encrypted, at lower speed. Suited to a borrowed computer or a TV.

**4. Daily comfort.** Built: several receivers at once, pause, history, saved devices, themes. Next: tray icon and start at login, system share menus on desktop, clipboard sync between trusted devices, Amharic and other languages.

**5. Release.** Built: auto-update on Windows, Linux and Android. Next: Apple and Windows certificates (they cost money; without one Windows warns about an unknown publisher), own relay, keychain storage, security review, store listings.

## Targets to hold

- A nearby device appears within 3 seconds.
- Three actions from opening the app to sending to a trusted device.
- Wi-Fi is the bottleneck, not Hop: at least 90% of what `iperf3` measures between the same devices.
- An interrupted transfer never starts again from zero.
