import { api } from "./api";
import { followRemote } from "./remote";
import { theme } from "./theme.svelte";
import type { Decision, Device, Failure, HistoryRecord, HopEvent, Known, Outgoing, PathInfo, Peer, PickKind, Settings, Summary } from "./types";

export interface Transfer {
  id: string;
  peer: Peer | null;
  sending: boolean;
  summary: Summary;
  phase: "waiting" | "active" | "reconnecting" | "done" | "failed";
  moved: number;
  total: number;
  speed: number;
  path: PathInfo | null;
  seconds: number;
  paths: string[];
  /** Received files that can be opened while others are still coming. */
  ready: Set<string>;
  texts: string[];
  failure: Failure | null;
  /** On hold by this device, or by the other one. */
  here: boolean;
  there: boolean;
  /** What to send again if it fails. */
  again: { to: string; items: Outgoing[] } | null;
}

export type Question =
  | { kind: "verify"; id: string; peer: Peer; code: string; sending: boolean }
  | { kind: "offer"; id: string; peer: Peer; code: string; summary: Summary };

const empty: Summary = { files: 0, folders: 0, texts: 0, bytes: 0, names: [], types: {} };

/** Someone to send to. Favorites are listed even when they aren't around. */
export interface Target extends Device { away: boolean }

export type Tab = "send" | "history" | "settings";
/** The pages within the settings. */
export type Section = "device" | "look" | "receiving" | "connection" | "devices" | "history" | "updates";
export type SheetName = "code" | "trouble" | "text" | "apps" | "what";

export const isRunning = (t: Transfer) => t.phase !== "done" && t.phase !== "failed";

class Hop {
  settings = $state<Settings | null>(null);
  platform = $state("");
  version = $state("");
  update = $state<{ version: string; phase: "found" | "downloading" | "ready" | "installing"; percent: number } | null>(null);
  /** The update the user doesn't want to hear of again until the next start. */
  later = $state("");
  tv = $state(false);
  files = $state(true);
  folders = $state(true);
  camera = $state(false);
  /** Ends the scan that is running. */
  stopScan = $state<(() => void) | null>(null);
  nearby = $state<Device[]>([]);
  known = $state<Known[]>([]);
  history = $state<HistoryRecord[]>([]);
  id = $state("");
  addresses = $state<string[]>([]);
  tab = $state<Tab>("send");
  section = $state<Section | null>(null);
  sheet = $state<SheetName | null>(null);
  /** A device chosen before anything to send. It gets whatever is picked next. */
  aim = $state<Target | null>(null);
  /** The devices ticked while sending to several, or null when not doing that. */
  several = $state<string[] | null>(null);
  tray = $state<Outgoing[]>([]);
  transfers = $state<Transfer[]>([]);
  questions = $state<Question[]>([]);
  startError = $state<Failure | null>(null);
  notice = $state("");
  dragging = $state(false);
  targets = $derived.by<Target[]>(() => {
    const near = this.nearby.map((d) => ({ ...d, away: false }));
    const away = this.known.filter((k) => k.favorite && !this.nearby.some((d) => d.id === k.id));
    const all = [...near, ...away.map((k) => ({ ...k, name: k.label || k.name, away: true }))];
    return all.sort((a, b) => Number(b.favorite) - Number(a.favorite) || Number(a.away) - Number(b.away));
  });
  /** This device, as its icon shows it. */
  kind = $derived(this.tv ? "androidtv" : this.platform);
  running = $derived(this.transfers.filter((t) => isRunning(t)).length);

  async start() {
    await api.listen((e) => this.on(e));
    await api.onDrop((a) => (this.dragging = a), (paths) => this.add(paths.map((path) => ({ kind: "path", path }))));
    await this.refresh();
    const unsaved = this.settings && theme.restore(this.settings);
    if (unsaved) void this.change(unsaved);
    await api.onShared((items) => this.add(items), (e) => this.show(e));
    let looked = 0;
    const look = () => {
      if (!this.settings?.auto_update || Date.now() - looked < 3600 * 1000) return;
      looked = Date.now();
      // Without a connection, it tries again on the next occasion.
      this.checkUpdate().catch(() => (looked = 0));
    };
    look();
    setInterval(look, 6 * 3600 * 1000);
    document.addEventListener("visibilitychange", () => document.hidden || look());
  }

  async refresh() {
    try {
      const s = await api.snapshot();
      Object.assign(this, { settings: s.settings, platform: s.platform, version: s.version, nearby: s.nearby, known: s.known, history: s.history, id: s.id, addresses: s.addresses, startError: null, tv: s.tv, files: s.files, folders: s.folders, camera: s.camera });
      if (s.tv) followRemote();
    } catch (e) {
      this.startError = asFailure(e);
    }
  }

  add(items: Outgoing[]) {
    if (this.aim) {
      const { id } = this.aim;
      const peer = this.aim;
      this.aim = null;
      if (items.length) void this.send(id, peer, items);
      return;
    }
    if (items.length) this.tab = "send";
    const key = (i: Outgoing) => (i.kind === "path" ? i.path : i.kind === "shared" ? i.entries[0]?.uri || i.entries[1]?.uri : null);
    const known = new Set(this.tray.map(key));
    this.tray.push(...items.filter((i) => !key(i) || !known.has(key(i))));
  }

  async pick(kind: PickKind) {
    this.sheet = null;
    await this.try(async () => this.add(await api.pick(kind)));
    this.aim = null;
  }

  /** Runs something the user asked for, and says so if it doesn't work. */
  async try(work: () => Promise<unknown>): Promise<boolean> {
    try {
      await work();
      return true;
    } catch (e) {
      this.show(e);
      return false;
    }
  }

  /** Saves some settings right away. */
  async change(part: Partial<Settings>) {
    await this.try(() => api.saveSettings({ ...($state.snapshot(this.settings) as Settings), ...part }));
    await this.refresh();
  }

  /** Runs a change to devices or history, then shows the result. */
  async edit(work: () => Promise<unknown>) {
    await this.try(work);
    await this.refresh();
  }

  choose(t: Target) {
    if (this.several) {
      this.several = this.several.includes(t.id) ? this.several.filter((id) => id !== t.id) : [...this.several, t.id];
    } else if (this.tray.length) {
      void this.send(t.id, t);
    } else {
      this.aim = t;
      this.sheet = "what";
    }
  }

  async sendToSeveral() {
    const chosen = this.targets.filter((t) => this.several?.includes(t.id));
    const items = $state.snapshot(this.tray) as Outgoing[];
    this.several = null;
    for (const t of chosen) await this.send(t.id, t, items);
  }

  again(t: Transfer) {
    if (!t.again) return;
    const { to, items } = t.again;
    this.clear(t.id);
    void this.send(to, t.peer, items);
  }

  openLabel(path: string): string {
    if (this.platform !== "android") return "Show in folder";
    return /\.apks?$/i.test(path) ? "Install" : "Open";
  }

  clear(id: string) {
    this.transfers = this.transfers.filter((t) => t.id !== id);
  }

  show(e: unknown) {
    const f = asFailure(e);
    this.notice = `${f.message}. ${f.hint}`;
  }

  /** Finds a newer version and downloads it. Installing waits for a tap. */
  async checkUpdate(): Promise<boolean> {
    this.later = "";
    if (this.update && this.update.phase !== "found") return true;
    const found = await api.checkUpdate();
    if (!found) return false;
    this.update = { version: found.version, phase: "downloading", percent: 0 };
    try {
      await api.downloadUpdate((moved, total) => {
        if (total) this.update!.percent = Math.floor((moved * 100) / total);
      });
      this.update.phase = "ready";
    } catch (e) {
      this.update = null;
      throw e;
    }
    return true;
  }

  async installUpdate() {
    if (!this.update) return;
    this.update.phase = "installing";
    try {
      await api.installUpdate();
    } catch (e) {
      if (asFailure(e).code !== "HOP-USER-2") this.show(e);
      this.update.phase = "ready";
    }
  }

  /** Returns false when the send couldn't start, so forms can keep their content. */
  async send(to: string, peer: Peer | null, items = $state.snapshot(this.tray) as Outgoing[]) {
    return this.try(async () => {
      const id = await api.send(to, items);
      const t = this.transfer(id, peer, true);
      t.peer ??= peer;
      t.again = { to, items };
      this.tray = [];
      this.tab = "send";
    });
  }

  async answer(q: Question, decision: Decision) {
    this.questions = this.questions.filter((x) => x !== q);
    await api.respond(q.id, decision);
    if (decision === "accept_and_trust") await this.refresh();
  }

  private transfer(id: string, peer: Peer | null, sending: boolean): Transfer {
    const found = this.transfers.find((t) => t.id === id);
    if (found) return found;
    this.transfers.unshift({
      id, peer, sending, summary: empty, phase: "waiting", moved: 0, total: 0,
      speed: 0, path: null, seconds: 0, paths: [], ready: new Set(), texts: [], failure: null,
      here: false, there: false, again: null,
    });
    return this.transfers[0]!;
  }

  private on(e: HopEvent) {
    if (e.type === "nearby") return void (this.nearby = e.devices);
    // Whatever was asked about this transfer is settled by any later event.
    this.questions = this.questions.filter((q) => q.id !== e.id);
    switch (e.type) {
      case "verify":
        if (e.sending) this.transfer(e.id, e.peer, true).peer = e.peer;
        this.questions.push({ kind: "verify", ...e });
        break;
      case "offer":
        this.questions.push({ kind: "offer", ...e });
        break;
      case "started": {
        // A reconnect replaces the card of the attempt that dropped.
        this.transfers = this.transfers.filter(
          (t) => t.id === e.id || t.peer?.id !== e.peer.id || t.failure?.code !== "HOP-NET-2",
        );
        const t = this.transfer(e.id, e.peer, e.sending);
        Object.assign(t, { peer: e.peer, summary: e.summary, total: e.summary.bytes, phase: "active", failure: null });
        if (!e.sending) this.tab = "send";
        break;
      }
      case "progress": {
        const t = this.transfer(e.id, null, true);
        if (t.phase === "done" || t.phase === "failed") break;
        Object.assign(t, { moved: e.moved, total: e.total, speed: e.bytes_per_sec, path: e.path ?? t.path, phase: "active" });
        break;
      }
      case "arrived": {
        const t = this.transfer(e.id, null, false);
        t.ready = new Set([...t.ready, ...e.paths]);
        break;
      }
      case "paused":
        Object.assign(this.transfer(e.id, null, true), { here: e.here, there: e.there });
        break;
      case "reconnecting":
        this.transfer(e.id, null, true).phase = "reconnecting";
        break;
      case "finished": {
        const t = this.transfer(e.id, null, true);
        Object.assign(t, { phase: "done", moved: t.total, seconds: e.seconds, paths: e.paths, texts: e.texts });
        void this.refresh();
        break;
      }
      case "failed": {
        const t = this.transfers.find((t) => t.id === e.id);
        // Turning down an offer needs no card.
        if (t) Object.assign(t, { phase: "failed", failure: { code: e.code, message: e.message, hint: e.hint } });
        else if (!e.code.startsWith("HOP-USER")) this.notice = `${e.message}. ${e.hint}`;
        void this.refresh();
      }
    }
  }
}

export function asFailure(e: unknown): Failure {
  if (e && typeof e === "object" && "hint" in e) return e as Failure;
  // Parts of the system report with a message alone.
  const message = e && typeof e === "object" ? ("message" in e ? String(e.message) : JSON.stringify(e)) : String(e);
  return { code: "HOP-APP-1", message, hint: "Restart Hop and try again." };
}

export const hop = new Hop();
