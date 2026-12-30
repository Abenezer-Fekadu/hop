/** Moves through the page with a TV remote, whose only keys are arrows, OK and Back. */
const usable = "button:not(:disabled), input:not(:disabled), textarea:not(:disabled)";
type Way = "ArrowUp" | "ArrowDown" | "ArrowLeft" | "ArrowRight";

/** How far `to` is from `from` in one direction, or null if it isn't there. */
function distance(from: DOMRect, to: DOMRect, way: Way): number | null {
  const flat = way === "ArrowLeft" || way === "ArrowRight";
  const forward = way === "ArrowDown" || way === "ArrowRight";
  const [near, far] = flat ? (["left", "right"] as const) : (["top", "bottom"] as const);
  const [low, high] = flat ? (["top", "bottom"] as const) : (["left", "right"] as const);
  const ahead = forward ? to[near] - from[far] : from[near] - to[far];
  if (ahead < -4) return null;
  // Straight ahead beats close by.
  const aside = Math.max(0, to[low] - from[high], from[low] - to[high]);
  const middle = Math.abs(to[low] + to[high] - from[low] - from[high]) / 2;
  return ahead + aside * 3 + middle * 0.1;
}

const writing = (e: Element | null): e is HTMLInputElement | HTMLTextAreaElement =>
  e instanceof HTMLTextAreaElement || (e instanceof HTMLInputElement && e.type !== "checkbox");

/** Keeps what the caret can still do in a text field. */
function caretMoves(e: HTMLInputElement | HTMLTextAreaElement, way: Way) {
  if (way === "ArrowLeft") return (e.selectionEnd ?? 0) > 0;
  if (way === "ArrowRight") return (e.selectionStart ?? 0) < e.value.length;
  return false;
}

export function followRemote() {
  if (document.documentElement.classList.contains("tv")) return;
  document.documentElement.classList.add("tv");
  // Where the focus was, for when what had it goes away.
  let last: DOMRect | null = null;
  const focus = (e: HTMLElement) => {
    e.focus({ preventScroll: true });
    e.scrollIntoView({ block: "center", behavior: "smooth" });
    last = e.getBoundingClientRect();
  };

  addEventListener("keydown", (e) => {
    const now = document.activeElement as HTMLElement | null;
    if (e.key === "Enter") {
      // A checkbox only knows the space bar.
      if (!now || writing(now) || !now.matches(usable)) return;
      e.preventDefault();
      if (!e.repeat) now.click();
      return;
    }
    if (!e.key.startsWith("Arrow")) return;
    const way = e.key as Way;
    if (writing(now) && caretMoves(now, way)) return;
    e.preventDefault();
    const room: ParentNode = [...document.querySelectorAll("dialog[open]")].at(-1) ?? document;
    const all = [...room.querySelectorAll<HTMLElement>(usable)].filter((x) => x.checkVisibility({ visibilityProperty: true }));
    const inside = now && all.includes(now);
    const from = inside ? now.getBoundingClientRect() : last;
    if (!inside && !(from && room === document)) {
      const first = all.find((x) => !x.closest(".dock")) ?? all[0];
      if (first) focus(first);
      return;
    }
    let best: HTMLElement | null = null;
    let least = Infinity;
    for (const x of all) {
      const d = x === now ? null : distance(from!, x.getBoundingClientRect(), way);
      if (d !== null && d < least) [best, least] = [x, d];
    }
    if (best) return focus(best);
    // Nothing further to choose, but maybe something to read.
    const page = room === document ? document.querySelector("main") : (room as HTMLElement);
    page?.scrollBy({ top: way === "ArrowDown" ? 240 : way === "ArrowUp" ? -240 : 0, behavior: "smooth" });
  });
}
