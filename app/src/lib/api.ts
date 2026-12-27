import type { Check, Decision, HopEvent, Outgoing, Settings, Snapshot } from "./types";

export interface Api {
  listen(on: (e: HopEvent) => void): Promise<void>;
  onDrop(over: (active: boolean) => void, drop: (paths: string[]) => void): Promise<void>;
  snapshot(): Promise<Snapshot>;
  pick(folder: boolean): Promise<string[]>;
  send(to: string, items: Outgoing[]): Promise<string>;
  respond(id: string, decision: Decision): Promise<void>;
  cancel(id: string): Promise<void>;
  code(): Promise<{ text: string; svg: string }>;
  saveSettings(settings: Settings): Promise<void>;
  forget(id: string): Promise<void>;
  checks(): Promise<{ checks: Check[]; report: string }>;
  reveal(path: string): Promise<void>;
}

async function native(): Promise<Api> {
  const [{ invoke }, { listen }, { getCurrentWebview }, dialog] = await Promise.all([
    import("@tauri-apps/api/core"),
    import("@tauri-apps/api/event"),
    import("@tauri-apps/api/webview"),
    import("@tauri-apps/plugin-dialog"),
  ]);
  return {
    listen: async (on) => void (await listen<HopEvent>("hop", (e) => on(e.payload))),
    onDrop: async (over, drop) =>
      void (await getCurrentWebview().onDragDropEvent(({ payload }) => {
        over(payload.type === "enter" || payload.type === "over");
        if (payload.type === "drop") drop(payload.paths);
      })),
    snapshot: () => invoke("snapshot"),
    pick: async (folder) => {
      const got = await dialog.open({ multiple: true, directory: folder });
      return got === null ? [] : Array.isArray(got) ? got : [got];
    },
    send: (to, items) => invoke("send", { to, items }),
    respond: (id, decision) => invoke("respond", { id, decision }),
    cancel: (id) => invoke("cancel", { id }),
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
