import { bytes } from "./format";
import type { IconName } from "./icons";
import type { Outgoing, Summary } from "./types";

/** What people call the things they send. The first match wins. */
const table = [
  { icon: "photo", one: "photo", many: "photos", ext: "jpg jpeg png gif webp heic heif avif bmp tif tiff dng raw svg" },
  { icon: "video", one: "video", many: "videos", ext: "mp4 mov mkv webm avi m4v 3gp mpg mpeg wmv" },
  { icon: "music", one: "audio file", many: "audio files", ext: "mp3 m4a aac flac wav ogg opus wma aiff" },
  { icon: "app", one: "app", many: "apps", ext: "apk apks xapk exe msi deb rpm appimage dmg" },
  { icon: "doc", one: "document", many: "documents", ext: "pdf doc docx odt rtf txt md xls xlsx ods csv ppt pptx odp epub pages numbers key" },
  { icon: "zip", one: "archive", many: "archives", ext: "zip rar 7z tar gz bz2 xz zst iso" },
  { icon: "file", one: "file", many: "files", ext: "" },
] as const satisfies readonly { icon: IconName; one: string; many: string; ext: string }[];
export type Kind = (typeof table)[number];

const other = table[table.length - 1]!;
const byExt = new Map<string, Kind>(table.flatMap((k) => k.ext.split(" ").map((e) => [e, k] as const)));
byExt.delete("");

export const mediaExtensions = `${table[0].ext} ${table[1].ext}`.split(" ");
export const audioExtensions = table[2].ext.split(" ");

const kindOfExt = (ext: string): Kind => byExt.get(ext) ?? other;
export const kindOf = (name: string) => kindOfExt(name.includes(".") ? name.split(".").pop()!.toLowerCase() : "");
export const isLink = (text: string) => /^https?:\/\/\S+$/.test(text.trim());

const count = (n: number, one: string, many: string) => `${n.toLocaleString()} ${n === 1 ? one : many}`;

function kindsIn(s: Summary): [Kind, number][] {
  const found = new Map<Kind, number>();
  for (const [ext, n] of Object.entries(s.types)) found.set(kindOfExt(ext), (found.get(kindOfExt(ext)) ?? 0) + n);
  return [...found].sort((a, b) => b[1] - a[1]);
}

/** Such as "3 photos and 1 video, 24 MB". */
export function describe(s: Summary): string {
  const parts: string[] = [];
  const kinds = kindsIn(s);
  if (s.folders) parts.push(count(s.folders, "folder", "folders"));
  if (s.files) {
    const named = !s.folders && kinds.length <= 2 && kinds.reduce((n, k) => n + k[1], 0) === s.files;
    parts.push(...(named ? kinds.map(([k, n]) => count(n, k.one, k.many)) : [count(s.files, "file", "files")]));
  }
  if (s.texts) parts.push(count(s.texts, "message", "messages"));
  const list = parts.length > 1 ? `${parts.slice(0, -1).join(", ")} and ${parts[parts.length - 1]}` : (parts[0] ?? "nothing");
  return s.files ? `${list}, ${bytes(s.bytes)}` : list;
}

export function summaryIcon(s: Summary): IconName {
  if (s.folders) return "folder";
  return s.files ? (kindsIn(s)[0]?.[0].icon ?? "file") : "text";
}

export const baseName = (path: string) => path.split(/[\\/]/).filter(Boolean).pop() ?? path;

/** How one thing in the tray looks. */
export function itemView(item: Outgoing): { name: string; label: string; icon: IconName; thumb?: string | null | undefined } {
  if (item.kind === "text") {
    return isLink(item.text) ? { name: item.text, label: "Link", icon: "link" } : { name: item.text, label: "Text", icon: "text" };
  }
  if (item.kind === "path") {
    const name = baseName(item.path);
    if (item.folder) return { name, label: "Folder", icon: "folder" };
    const kind = kindOf(name);
    return { name, label: kind.one, icon: kind.icon };
  }
  const first = item.entries[0]!;
  const size = bytes(item.entries.reduce((n, e) => n + e.size, 0));
  if (first.dir) return { name: first.path, label: `${count(item.entries.filter((e) => !e.dir).length, "file", "files")}, ${size}`, icon: "folder" };
  const kind = kindOf(first.path);
  return { name: first.path, label: `${kind.one}, ${size}`, icon: kind.icon, thumb: first.thumb };
}
