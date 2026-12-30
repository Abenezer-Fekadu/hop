// Mirrors the serialised types in crates/hop-core.
export interface Peer { id: string; name: string; platform: string; trusted: boolean }
export interface Device extends Peer { favorite: boolean }
export interface Known {
  id: string; name: string; label: string; platform: string; trusted: boolean;
  favorite: boolean; last_used: number; addresses: string[];
}
export interface Summary {
  files: number; folders: number; texts: number; bytes: number; names: string[]; types: Record<string, number>;
}
export interface HistoryRecord {
  id: string; at: number; sending: boolean; peer: Peer; summary: Summary;
  paths: string[]; seconds: number; problem: string | null; pinned: boolean;
}
export interface PathInfo { kind: "direct" | "relay"; rtt_ms: number }
export type Outgoing = { kind: "path"; path: string; folder?: boolean } | { kind: "text"; text: string }
  // Files Android hands over as handles; the first entry names the file or folder.
  | { kind: "shared"; entries: { uri: string; path: string; size: number; dir: boolean; thumb?: string | null }[] };
export type PickKind = "media" | "audio" | "files" | "folder";
export interface AppInfo { id: string; name: string; version: string; size: number; icon: string }
export interface Available { version: string; notes: string }
export type Decision = "accept" | "accept_and_trust" | "decline";
export interface Settings {
  device_name: string; download_dir: string; discoverable: boolean; internet: boolean;
  auto_accept_trusted: boolean; background: boolean; auto_update: boolean; keep_history: boolean;
  mode: string; accent: string;
}
export interface Snapshot {
  settings: Settings; nearby: Device[]; known: Known[]; history: HistoryRecord[];
  id: string; addresses: string[]; platform: string; version: string;
  /** Used with a remote, from across the room. */
  tv: boolean;
  /** Whether there is something to choose files or folders with, and a camera. */
  files: boolean; folders: boolean; camera: boolean;
}
export interface Check { name: string; status: "ok" | "warn" | "fail" | "skipped"; summary: string; fix: string }
export interface Failure { code: string; message: string; hint: string }
export type HopEvent =
  | { type: "nearby"; devices: Device[] }
  | { type: "verify"; id: string; peer: Peer; code: string; sending: boolean }
  | { type: "offer"; id: string; peer: Peer; code: string; summary: Summary }
  | { type: "started"; id: string; peer: Peer; sending: boolean; summary: Summary }
  | { type: "progress"; id: string; moved: number; total: number; bytes_per_sec: number; path: PathInfo | null }
  | { type: "arrived"; id: string; paths: string[] }
  | { type: "reconnecting"; id: string; attempt: number }
  | { type: "paused"; id: string; here: boolean; there: boolean }
  | { type: "finished"; id: string; paths: string[]; texts: string[]; seconds: number }
  | ({ type: "failed"; id: string } & Failure);
