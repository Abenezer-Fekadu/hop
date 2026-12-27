import type { Api } from "./api";
import type { Decision, Device, HopEvent, Settings, Summary } from "./types";

const devices: Device[] = [
  { id: "a", name: "Pixel 9", platform: "android", trusted: true },
  { id: "b", name: "Living room PC", platform: "windows", trusted: false },
  { id: "c", name: "Sara's MacBook", platform: "macos", trusted: false },
];
const settings: Settings = {
  device_name: "This laptop", download_dir: "/home/me/Downloads",
  discoverable: true, internet: true, auto_accept_trusted: false, background: false, auto_update: true,
};

/** A fake engine. `window.hop` lets tests and designers trigger any event. */
export function simulated(): Api {
  let emit: (e: HopEvent) => void = () => {};
  let answer: ((d: Decision) => void) | undefined;
  let next = 0;
  const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
  const run = async (id: string, peer: Device, sending: boolean, summary: Summary) => {
    emit({ type: "started", id, peer, sending, summary });
    for (let i = 1; i <= 40; i++) {
      await sleep(100);
      emit({ type: "progress", id, moved: (summary.bytes * i) / 40, total: summary.bytes, bytes_per_sec: 84e6, path: { kind: "direct", rtt_ms: 3.1 } });
    }
    emit({ type: "finished", id, seconds: 4, texts: [], paths: sending ? [] : summary.names.map((n) => `/home/me/Downloads/${n}`) });
  };
  Object.assign(window, { hop: { emit: (e: HopEvent) => emit(e) } });
  return {
    listen: async (on) => { emit = on; },
    onDrop: async () => {},
    snapshot: async () => ({ settings: { ...settings }, nearby: devices, trusted: [{ id: "a", name: "Pixel 9" }], platform: new URLSearchParams(location.search).get("platform") ?? "linux", version: "0.1.0" }),
    pick: async (folder) => (folder ? ["/home/me/Pictures/Lalibela trip"] : ["/home/me/Report.pdf", "/home/me/IMG_2041.jpg"]).map((path) => ({ kind: "path", path })),
    onShared: async () => {},
    scan: (stop) => stop.then(() => null),
    checkUpdate: async () => (location.search.includes("update") ? { version: "0.3.0", notes: "" } : null),
    downloadUpdate: async (progress) => { for (let i = 1; i <= 10; i++) { await sleep(60); progress(i, 10); } },
    installUpdate: async () => { throw { code: "HOP-UPD-1", message: "Hop couldn't update itself", hint: "This is a simulation." }; },
    send: async (to, items) => {
      const id = String(++next);
      const peer = devices.find((d) => d.id === to) ?? devices[1]!;
      void (async () => {
        await sleep(150);
        if (!peer.trusted) {
          emit({ type: "verify", id, peer, code: "482 913", sending: true });
          if ((await new Promise<Decision>((r) => (answer = r))) === "decline") {
            return emit({ type: "failed", id, code: "HOP-USER-2", message: "The transfer was cancelled", hint: "Nothing more was sent." });
          }
        }
        await sleep(600);
        await run(id, peer, true, { files: items.length, texts: 0, bytes: 340e6, names: [] });
      })();
      return id;
    },
    respond: async (_, decision) => answer?.(decision),
    cancel: async (id) => emit({ type: "failed", id, code: "HOP-USER-2", message: "The transfer was cancelled", hint: "Nothing more was sent." }),
    code: async () => ({ text: "hop1SIMULATED", svg: "" }),
    saveSettings: async (s) => void Object.assign(settings, s),
    forget: async () => {},
    checks: async () => {
      await sleep(900);
      return {
        report: "Hop 0.1.0 (simulated)",
        checks: [
          { name: "Download folder", status: "ok", summary: "Writable, 212 GB free", fix: "" },
          { name: "Local network", status: "ok", summary: "Connected", fix: "" },
          { name: "Nearby devices", status: "warn", summary: "Discovery works here, but no other device has been found", fix: "Open Hop on the other device and join the same Wi-Fi. Guest and office networks often block this; use a Hop code there." },
          { name: "Beyond this network", status: "ok", summary: "Relay reachable", fix: "" },
          { name: "Device speed", status: "ok", summary: "Can encrypt and move 410 MB per second", fix: "" },
        ],
      };
    },
    reveal: async () => {},
  };
}
