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
    await api.onDrop((a) => (this.dragging = a), (paths) => this.addPaths(paths));
    await this.refresh();
  }

  async refresh() {
    try {
      const s = await api.snapshot();
      Object.assign(this, { settings: s.settings, platform: s.platform, nearby: s.nearby, trusted: s.trusted, startError: null });
    } catch (e) {
      this.startError = asFailure(e);
    }
  }

  addPaths(paths: string[]) {
    const known = new Set(this.tray.map((i) => (i.kind === "path" ? i.path : "")));
    this.tray.push(...paths.filter((p) => !known.has(p)).map((path) => ({ kind: "path" as const, path })));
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
      const f = asFailure(e);
      this.notice = `${f.message}. ${f.hint}`;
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

export const baseName = (path: string) => path.split(/[\\/]/).filter(Boolean).pop() ?? path;
