# Hop

Send photos, files, folders, apps and text between Windows, Linux, macOS, Android and Android TV. Direct when possible, encrypted always, no account.

![Sending photos from a laptop to a phone](docs/screenshot.png)

## Install

From the [latest release](https://github.com/Abenezer-Fekadu/hop/releases/latest):

| System | File |
|---|---|
| Windows | `Hop-windows-setup.exe` |
| Linux | `Hop-linux.deb` (Debian, Ubuntu) or `Hop-linux.AppImage` (all others, such as Arch and Manjaro) |
| Android 8 or newer, phones and TVs | `Hop-android.apk` |

Installed copies find new versions themselves and ask before installing. There is no macOS release yet, so build it from source.

## Use it

1. Open Hop on both devices, on the same Wi-Fi.
2. Choose what to send, then tap the other device.
3. The first time, check that both show the same number. Accept on the other device.

To receive, Hop only has to be open with **Ready to receive** at the top. On Android it can also receive in the background, which you turn on in Settings. If a device isn't listed, scan its code or paste its Hop code.

The design, security model and roadmap are in [docs/PLAN.md](docs/PLAN.md).

## Run it

Needs Rust 1.95+, Node 22+ and the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) for your system.

```bash
cd app && npm install && npm run tauri dev
```

On Android, with the SDK, NDK 28.2 and `rustup target add aarch64-linux-android` in place, on a connected phone:

```bash
cd app && npm run tauri android dev
```

UI only, in a browser, with simulated devices:

```bash
cd app && npm run dev
```

In a terminal:

```bash
cargo run --release -p hop-cli -- receive --into ~/Downloads
```

```bash
cargo run --release -p hop-cli -- send photo.jpg --to "Device name"
```

```bash
cargo run --release -p hop-cli -- check
```

## Test it

```bash
cargo test
```

```bash
cargo build --release -p hop-cli && sudo scripts/lan-test.sh
```

The second one needs Linux. It creates two isolated virtual devices and tests discovery, the number check, speed, and a 25-second outage in the middle of a transfer.

CI also runs `scripts/android-test.mjs`, which drives the Android app on emulators: sharing, receiving, pausing and updating itself, and on a TV with the keys of its remote.

## Release it

Set the same version in `Cargo.toml` and `app/package.json`, then open **Actions > Release** on GitHub and choose **Run workflow**, or push a tag such as `v0.2.0`. It builds, signs and publishes every installer. It needs the `HOP_SIGNING` secret.
