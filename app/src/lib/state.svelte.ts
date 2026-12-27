import { api } from "./api";
import type { Decision, Device, Failure, HopEvent, Outgoing, PathInfo, Settings, Summary } from "./types";

export interface Transfer {
  id: string;
  peer: Device | null;
  sending: boolean;
  summary: Summary;
  phase: "waiting" | "active" | "reconnecting" | "done" | "failed";
  moved: number;
  total: number;
  speed: number;
  path: PathInfo | null;
  seconds: number;
  paths: string[];
  texts: string[];
  failure: Failure | null;
}

export type Question =
  | { kind: "verify"; id: string; peer: Device; code: string; sending: boolean }
  | { kind: "offer"; id: string; peer: Device; code: string; summary: Summary };

const empty: Summary = { files: 0, texts: 0, bytes: 0, names: [] };

class Hop {
  settings = $state<Settings | null>(null);
  platform = $state("");
  version = $state("");
  update = $state<{ version: string; phase: "found" | "downloading" | "ready" | "installing"; percent: number } | null>(null);
  nearby = $state<Device[]>([]);
  trusted = $state<{ id: string; name: string }[]>([]);
  tray = $state<Outgoing[]>([]);
  transfers = $state<Transfer[]>([]);
  questions = $state<Question[]>([]);
  startError = $state<Failure | null>(null);
  notice = $state("");
  dragging = $state(false);

  async start() {
    await api.listen((e) => this.on(e));
    await api.onDrop((a) => (this.dragging = a), (paths) => this.add(paths.map((path) => ({ kind: "path", path }))));
    await this.refresh();
    await api.onShared((items) => this.add(items), (e) => this.show(e));
    const look = () => this.settings?.auto_update && this.checkUpdate().catch(() => {});
    void look();
    setInterval(look, 6 * 3600 * 1000);
  }

  async refresh() {
    try {
      const s = await api.snapshot();
      Object.assign(this, { settings: s.settings, platform: s.platform, version: s.version, nearby: s.nearby, trusted: s.trusted, startError: null });
    } catch (e) {
      this.startError = asFailure(e);
    }
  }

  add(items: Outgoing[]) {
    const key = (i: Outgoing) => (i.kind === "path" ? i.path : i.kind === "shared" ? i.entries[0]?.uri || i.entries[1]?.uri : null);
    const known = new Set(this.tray.map(key));
    this.tray.push(...items.filter((i) => !key(i) || !known.has(key(i))));
  }

  async pick(folder: boolean) {
    try {
      this.add(await api.pick(folder));
    } catch (e) {
      this.show(e);
    }
  }

  show(e: unknown) {
    const f = asFailure(e);
    this.notice = `${f.message}. ${f.hint}`;
  }

  /** Finds a newer version and downloads it. Installing waits for a tap. */
  async checkUpdate(): Promise<boolean> {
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
      const f = asFailure(e);
      if (f.code === "HOP-NET-4") this.notice = "A transfer is running. Install the update when it is done.";
      else if (f.code !== "HOP-USER-2") this.show(e);
      this.update.phase = "ready";
    }
  }

  /** Returns false when the send couldn't start, so forms can keep their content. */
  async send(to: string, peer: Device | null) {
    const items = $state.snapshot(this.tray) as Outgoing[];
    try {
      const id = await api.send(to, items);
      const t = this.transfer(id, peer, true);
      if (peer && !t.peer) t.peer = peer;
      this.tray = [];
      return true;
    } catch (e) {
      this.show(e);
      return false;
    }
  }

  async answer(q: Question, decision: Decision) {
    this.questions = this.questions.filter((x) => x !== q);
    await api.respond(q.id, decision);
    if (decision === "accept_and_trust") await this.refresh();
  }

  private transfer(id: string, peer: Device | null, sending: boolean): Transfer {
    const found = this.transfers.find((t) => t.id === id);
    if (found) return found;
    this.transfers.unshift({
      id, peer, sending, summary: empty, phase: "waiting", moved: 0, total: 0,
      speed: 0, path: null, seconds: 0, paths: [], texts: [], failure: null,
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
        Object.assign(t, { peer: e.peer, summary: e.summary, total: e.summary.bytes, phase: "active" });
        break;
      }
      case "progress": {
        const t = this.transfer(e.id, null, true);
        if (t.phase === "done" || t.phase === "failed") break;
        Object.assign(t, { moved: e.moved, total: e.total, speed: e.bytes_per_sec, path: e.path ?? t.path, phase: "active" });
        break;
      }
      case "reconnecting":
        this.transfer(e.id, null, true).phase = "reconnecting";
        break;
      case "finished": {
        const t = this.transfer(e.id, null, true);
        Object.assign(t, { phase: "done", moved: t.total, seconds: e.seconds, paths: e.paths, texts: e.texts });
        break;
      }
      case "failed": {
        const t = this.transfers.find((t) => t.id === e.id);
        // Turning down an offer needs no card.
        if (t) Object.assign(t, { phase: "failed", failure: { code: e.code, message: e.message, hint: e.hint } });
        else if (!e.code.startsWith("HOP-USER")) this.notice = `${e.message}. ${e.hint}`;
      }
    }
  }
}

export function asFailure(e: unknown): Failure {
  return e && typeof e === "object" && "hint" in e
    ? (e as Failure)
    : { code: "HOP-APP-1", message: String(e), hint: "Restart Hop and try again." };
}

export const hop = new Hop();

export function bytes(n: number): string {
  if (n >= 1e9) return `${(n / 1e9).toFixed(2)} GB`;
  if (n >= 1e6) return `${(n / 1e6).toFixed(n >= 1e8 ? 0 : 1)} MB`;
  return n >= 1e3 ? `${Math.round(n / 1e3)} KB` : `${Math.round(n)} B`;
}

export function describe(s: Summary): string {
  const parts = [];
  if (s.files) parts.push(`${s.files.toLocaleString()} file${s.files === 1 ? "" : "s"}, ${bytes(s.bytes)}`);
  if (s.texts) parts.push(s.texts === 1 ? "a message" : `${s.texts} messages`);
  return parts.join(" and ") || "a folder";
}

export function itemName(item: Outgoing): string {
  if (item.kind === "text") return item.text;
  if (item.kind === "path") return baseName(item.path);
  const files = item.entries.filter((e) => !e.dir);
  const name = item.entries[0]?.path ?? "File";
  return item.entries[0]?.dir ? `${name} (${files.length} files)` : name;
}

export const baseName = (path: string) => path.split(/[\\/]/).filter(Boolean).pop() ?? path;
