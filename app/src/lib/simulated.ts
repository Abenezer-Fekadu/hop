import type { Api } from "./api";
import type { Decision, Device, HopEvent, Known, Settings, Snapshot, Summary } from "./types";

const day = 86400;
const now = Math.floor(Date.now() / 1000);
let devices: Device[] = [
  { id: "a", name: "Pixel 9", platform: "android", trusted: true, favorite: true },
  { id: "b", name: "Living room PC", platform: "windows", trusted: false, favorite: false },
  { id: "c", name: "Sara's MacBook", platform: "macos", trusted: false, favorite: false },
];
let known: Known[] = [
  { id: "a", name: "Pixel 9", label: "", platform: "android", trusted: true, favorite: true, last_used: now - 600, addresses: ["192.168.1.23:51820"] },
  { id: "d", name: "Office desktop", label: "Work", platform: "linux", trusted: true, favorite: true, last_used: now - 3 * day, addresses: [] },
];
const summary = (part: Partial<Summary>): Summary => ({ files: 0, folders: 0, texts: 0, bytes: 0, names: [], types: {}, ...part });
let history: Snapshot["history"] = [
  { id: "h1", at: now - 600, sending: false, peer: devices[0]!, summary: summary({ files: 24, bytes: 310e6, names: ["IMG_2041.jpg", "IMG_2042.jpg"], types: { jpg: 22, mp4: 2 } }), paths: ["/home/me/Downloads/IMG_2041.jpg"], seconds: 4, problem: null, pinned: false },
  { id: "h2", at: now - day, sending: true, peer: devices[1]!, summary: summary({ files: 1, bytes: 2.4e6, names: ["Lease agreement.pdf"], types: { pdf: 1 } }), paths: ["/home/me/Lease agreement.pdf"], seconds: 1, problem: null, pinned: true },
  { id: "h3", at: now - 2 * day, sending: true, peer: devices[2]!, summary: summary({ files: 212, folders: 1, bytes: 1.9e9, names: ["Lalibela trip"], types: { jpg: 212 } }), paths: [], seconds: 9, problem: "The connection dropped", pinned: false },
];
const settings: Settings = {
  device_name: "This laptop", download_dir: "/home/me/Downloads", discoverable: true, internet: true, mode: "", accent: "",
  auto_accept_trusted: false, background: false, auto_update: true, keep_history: true,
};

/** A fake engine. `window.hop` lets tests and designers trigger any event. */
export function simulated(): Api {
  const params = new URLSearchParams(location.search);
  const platform = params.get("platform") ?? "linux";
  if (params.has("alone")) devices = [];
  let emit: (e: HopEvent) => void = () => {};
  const answers = new Map<string, (d: Decision) => void>();
  const paused = new Set<string>();
  const stopped = new Set<string>();
  let next = 0;
  const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
  const cancelled = (id: string) =>
    emit({ type: "failed", id, code: "HOP-USER-2", message: "The transfer was cancelled", hint: "Nothing more was sent." });
  const run = async (id: string, peer: Device, sending: boolean, s: Summary) => {
    emit({ type: "started", id, peer, sending, summary: s });
    for (let i = 1; i <= 40; i++) {
      do await sleep(100); while (paused.has(id));
      if (stopped.has(id)) return;
      const each = 40 / (s.files || 1);
      if (!sending && i % each < 1) emit({ type: "arrived", id, paths: [`/home/me/Downloads/IMG_${2040 + Math.floor(i / each)}.jpg`] });
      emit({ type: "progress", id, moved: (s.bytes * i) / 40, total: s.bytes, bytes_per_sec: 84e6, path: { kind: "direct", rtt_ms: 3.1 } });
    }
    emit({ type: "finished", id, seconds: 4, texts: [], paths: sending ? [] : s.names.map((n) => `/home/me/Downloads/${n}`) });
  };
  Object.assign(window, { hop: { emit: (e: HopEvent) => emit(e) } });
  return {
    listen: async (on) => { emit = on; },
    onDrop: async () => {},
    snapshot: async () => ({
      settings: { ...settings }, nearby: devices, known, history, platform, version: "0.2.0",
      tv: params.has("tv"), files: !params.has("tv"), folders: !params.has("tv"), camera: platform === "android" && !params.has("tv"),
      id: "2d5edb687e41c0", addresses: ["192.168.1.40:52011"],
    }),
    pick: async (kind) =>
      kind === "folder" ? [{ kind: "path", path: "/home/me/Pictures/Lalibela trip", folder: true }]
      : ["/home/me/Report.pdf", "/home/me/IMG_2041.jpg", "/home/me/Timket.mp4"].map((path) => ({ kind: "path", path })),
    chooseFolder: async () => "/home/me/Documents",
    apps: platform === "android" ? {
      list: async () => ["Hop", "Maps", "Notes", "Telegram"].map((name) => ({ id: name, name, version: "4.2", size: 48e6, icon: "" })),
      pick: async (ids) => ids.map((id) => ({ kind: "shared", entries: [{ uri: `package:${id}`, path: `${id} 4.2.apk`, size: 48e6, dir: false }] })),
    } : null,
    onShared: async () => {},
    scan: (stop) => stop.then(() => null),
    checkUpdate: async () => (params.has("update") ? { version: "0.3.0", notes: "" } : null),
    downloadUpdate: async (progress) => { for (let i = 1; i <= 10; i++) { await sleep(60); progress(i, 10); } },
    installUpdate: async () => { throw { code: "HOP-UPD-1", message: "Hop couldn't update itself", hint: "This is a simulation." }; },
    send: async (to, items) => {
      const id = String(++next);
      const peer = devices.find((d) => d.id === to) ?? devices[1]!;
      void (async () => {
        await sleep(150);
        if (!peer.trusted) {
          emit({ type: "verify", id, peer, code: "482 913", sending: true });
          if ((await new Promise<Decision>((r) => answers.set(id, r))) === "decline") return cancelled(id);
        }
        await sleep(600);
        await run(id, peer, true, summary({ files: items.length, bytes: 340e6, types: { jpg: items.length } }));
      })();
      return id;
    },
    respond: async (id, decision) => answers.get(id)?.(decision),
    cancel: async (id) => { stopped.add(id); cancelled(id); },
    pause: async (id, on) => { if (on) paused.add(id); else paused.delete(id); emit({ type: "paused", id, here: on, there: false }); },
    editDevice: async (id, label, favorite, trusted) => { known = known.map((k) => (k.id === id ? { ...k, label, favorite, trusted } : k)); },
    pin: async (id, pinned) => { history = history.map((h) => (h.id === id ? { ...h, pinned } : h)); },
    clearHistory: async (id) => { history = history.filter((h) => (id ? h.id !== id : h.pinned)); },
    appearance: async () => {},
    code: async () => ({ text: "hop1SIMULATED", svg: "" }),
    saveSettings: async (s) => void Object.assign(settings, s),
    forget: async (id) => { known = known.filter((k) => k.id !== id); },
    checks: async () => {
      await sleep(900);
      return {
        report: "Hop 0.2.0 (simulated)",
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
