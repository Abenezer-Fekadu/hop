import { audioExtensions, mediaExtensions } from "./kinds";
import type { AppInfo, Available, Check, Decision, HopEvent, Outgoing, PickKind, Settings, Snapshot } from "./types";

export interface Api {
  listen(on: (e: HopEvent) => void): Promise<void>;
  onDrop(over: (active: boolean) => void, drop: (paths: string[]) => void): Promise<void>;
  snapshot(): Promise<Snapshot>;
  /** What the user chose, or nothing if they went back. */
  pick(kind: PickKind): Promise<Outgoing[]>;
  /** Where to save received files. Null if they went back. */
  chooseFolder(): Promise<string | null>;
  /** Installed apps that can be sent. Null on computers, whose programs can't be copied like this. */
  apps: { list(): Promise<AppInfo[]>; pick(ids: string[]): Promise<Outgoing[]> } | null;
  /** Items shared from other apps, now and later. */
  onShared(add: (items: Outgoing[]) => void, failed: (e: unknown) => void): Promise<void>;
  /** Reads a QR code with the camera. Null if the user went back. */
  scan(stop: Promise<void>): Promise<string | null>;
  checkUpdate(): Promise<Available | null>;
  downloadUpdate(progress: (moved: number, total: number) => void): Promise<void>;
  installUpdate(): Promise<void>;
  send(to: string, items: Outgoing[]): Promise<string>;
  respond(id: string, decision: Decision): Promise<void>;
  cancel(id: string): Promise<void>;
  pause(id: string, on: boolean): Promise<void>;
  editDevice(id: string, label: string, favorite: boolean, trusted: boolean): Promise<void>;
  pin(id: string, pinned: boolean): Promise<void>;
  /** Removes one record, or all that aren't pinned. */
  clearHistory(id: string | null): Promise<void>;
  /** Matches the phone's own bars to the page. */
  appearance(color: string, dark: boolean): Promise<void>;
  code(): Promise<{ text: string; svg: string }>;
  saveSettings(settings: Settings): Promise<void>;
  forget(id: string): Promise<void>;
  checks(): Promise<{ checks: Check[]; report: string }>;
  reveal(path: string): Promise<void>;
}

const android = /Android/.test(navigator.userAgent);

/** Shows the camera behind the page, which hides itself except for a frame. */
async function scan(stop: Promise<void>): Promise<string | null> {
  const [camera, { invoke }] = await Promise.all([import("@tauri-apps/plugin-barcode-scanner"), import("@tauri-apps/api/core")]);
  let state = await camera.checkPermissions();
  if (state !== "granted") state = await camera.requestPermissions();
  if (state !== "granted") {
    throw { code: "HOP-CAM-1", message: "Hop can't use the camera", hint: "Allow it in the phone's settings, or paste the code." };
  }
  document.documentElement.classList.add("scanning");
  let stopped = false;
  const leave = async () => {
    stopped = true;
    await camera.cancel();
    return null;
  };
  try {
    const found = camera.scan({ windowed: true, formats: [camera.Format.QRCode] }).then(
      (r) => r.content,
      (e) => {
        // Stopping also ends the scan with an error.
        if (stopped) return null;
        const reason = e?.message ?? String(e);
        throw { code: "HOP-CAM-2", message: `The camera didn't start (${reason})`, hint: "Close other apps that use it, or paste the code." };
      },
    );
    return await Promise.race([found, stop.then(leave)]);
  } finally {
    // Stopped while it starts, the scanner alone would leave the camera on.
    await invoke("stop_camera").catch(() => {});
    document.documentElement.classList.remove("scanning");
  }
}

async function native(): Promise<Api> {
  const [{ invoke }, { listen }] = await Promise.all([
    import("@tauri-apps/api/core"),
    import("@tauri-apps/api/event"),
  ]);
  return {
    listen: async (on) => void (await listen<HopEvent>("hop", (e) => on(e.payload))),
    onDrop: async (over, drop) => {
      if (android) return;
      const { getCurrentWebview } = await import("@tauri-apps/api/webview");
      await getCurrentWebview().onDragDropEvent(({ payload }) => {
        over(payload.type === "enter" || payload.type === "over");
        if (payload.type === "drop") drop(payload.paths);
      });
    },
    snapshot: () => invoke("snapshot"),
    pick: async (kind) => {
      if (android) return invoke("pick", { kind });
      const { open } = await import("@tauri-apps/plugin-dialog");
      const folder = kind === "folder";
      const filters =
        kind === "media" ? [{ name: "Photos and videos", extensions: mediaExtensions }]
        : kind === "audio" ? [{ name: "Music", extensions: audioExtensions }]
        : [];
      const got = await open({ multiple: true, directory: folder, filters });
      const paths = got === null ? [] : Array.isArray(got) ? got : [got];
      return paths.map((path) => ({ kind: "path", path, folder }));
    },
    chooseFolder: async () => {
      if (android) return invoke("choose_folder");
      const { open } = await import("@tauri-apps/plugin-dialog");
      return open({ directory: true });
    },
    apps: android ? { list: () => invoke("apps"), pick: (ids) => invoke("pick_apps", { ids }) } : null,
    onShared: async (add, failed) => {
      if (!android) return;
      const take = () => invoke<Outgoing[]>("take_shared").then(add, failed);
      await listen("shared", take);
      await take();
    },
    scan,
    checkUpdate: () => invoke("check_update"),
    downloadUpdate: async (progress) => {
      const stop = await listen<[number, number]>("update", (e) => progress(...e.payload));
      await invoke("download_update").finally(stop);
    },
    installUpdate: () => invoke("install_update"),
    send: (to, items) => invoke("send", { to, items }),
    respond: (id, decision) => invoke("respond", { id, decision }),
    cancel: (id) => invoke("cancel", { id }),
    pause: (id, on) => invoke("pause", { id, on }),
    editDevice: (id, label, favorite, trusted) => invoke("edit_device", { id, label, favorite, trusted }),
    pin: (id, pinned) => invoke("pin", { id, pinned }),
    clearHistory: (id) => invoke("clear_history", { id }),
    appearance: async (color, dark) => void (android && (await invoke("appearance", { color, dark }))),
    code: () => invoke("code"),
    saveSettings: (settings) => invoke("save_settings", { settings }),
    forget: (id) => invoke("forget", { id }),
    checks: () => invoke("checks"),
    reveal: (path) => invoke("reveal", { path }),
  };
}

// `npm run dev` in a plain browser gets a simulated device, for working on the UI.
export const api: Api =
  "__TAURI_INTERNALS__" in window ? await native() : (await import("./simulated")).simulated();
