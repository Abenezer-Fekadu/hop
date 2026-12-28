import { bytes } from "./format";
import { hop, type Transfer } from "./state.svelte";

export const share = (t: Transfer) => (t.phase === "done" ? 1 : t.total ? t.moved / t.total : 0);
export const onHold = (t: Transfer) => t.phase === "active" && (t.here || t.there);

export function headline(t: Transfer): string {
  const who = t.peer?.name ?? "the other device";
  if (t.phase === "failed") return t.failure!.message;
  if (t.phase === "waiting") return `Waiting for ${who}`;
  if (t.phase === "reconnecting") return `Reconnecting to ${who}`;
  if (t.phase === "done") return t.sending ? `Sent to ${who}` : `Received from ${who}`;
  return t.sending ? `Sending to ${who}` : `Receiving from ${who}`;
}

/** The line that says how it is going. */
export function pace(t: Transfer): string {
  // The other side hears of the offer only after this device's own answer.
  if (hop.questions.some((q) => q.id === t.id)) return "Compare the numbers first";
  if (t.phase === "waiting") return "They need to accept on their device";
  if (t.phase === "reconnecting") return "It continues where it stopped";
  if (t.here) return "Paused. Nothing is lost while it waits";
  if (t.there) return "Paused on the other device";
  // The first moments say nothing about how fast it will go.
  if (!t.speed || t.moved < Math.min(t.total * 0.01, 2_000_000)) return "Starting";
  const s = Math.ceil((t.total - t.moved) / t.speed);
  return `${bytes(t.speed)}/s, ${s < 60 ? `${s} s` : `${Math.ceil(s / 60)} min`} left`;
}

/** How many files are usable already, while the rest is on its way. */
export function saved(t: Transfer): string {
  if (!t.ready.size || t.summary.files < 2) return "";
  return `${t.ready.size} of ${t.summary.files} files saved`;
}
