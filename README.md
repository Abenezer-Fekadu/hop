# Hop

Send files, folders and text between devices. Direct when possible, encrypted always, no account.

![A device asking to send a file, with the number to compare](docs/screenshot.png)

The design, security model and roadmap are in [docs/PLAN.md](docs/PLAN.md).

## Run it

Needs Rust 1.95+, Node 22+ and the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) for your system.

```bash
cd app && npm install && npm run tauri dev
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
