// Mirrors the serialised types in crates/hop-core/src/node.rs.
export interface Device { id: string; name: string; platform: string; trusted: boolean }
export interface Summary { files: number; texts: number; bytes: number; names: string[] }
export interface PathInfo { kind: "direct" | "relay"; rtt_ms: number }
export type Outgoing = { kind: "path"; path: string } | { kind: "text"; text: string }
  // Files Android hands over as handles; the first entry names the file or folder.
  | { kind: "shared"; entries: { uri: string; path: string; size: number; dir: boolean }[] };
export interface Available { version: string; notes: string }
export type Decision = "accept" | "accept_and_trust" | "decline";
export interface Settings {
  device_name: string; download_dir: string; discoverable: boolean;
  internet: boolean; auto_accept_trusted: boolean; background: boolean; auto_update: boolean;
}
export interface Snapshot { settings: Settings; nearby: Device[]; trusted: { id: string; name: string }[]; platform: string; version: string }
export interface Check { name: string; status: "ok" | "warn" | "fail" | "skipped"; summary: string; fix: string }
export interface Failure { code: string; message: string; hint: string }
export type HopEvent =
  | { type: "nearby"; devices: Device[] }
  | { type: "verify"; id: string; peer: Device; code: string; sending: boolean }
  | { type: "offer"; id: string; peer: Device; code: string; summary: Summary }
  | { type: "started"; id: string; peer: Device; sending: boolean; summary: Summary }
  | { type: "progress"; id: string; moved: number; total: number; bytes_per_sec: number; path: PathInfo | null }
  | { type: "reconnecting"; id: string; attempt: number }
  | { type: "finished"; id: string; paths: string[]; texts: string[]; seconds: number }
  | ({ type: "failed"; id: string } & Failure);
