import { api } from "./api";

export const accents = ["forest", "ocean", "plum", "clay"] as const;
export type Accent = (typeof accents)[number];
export type Mode = "system" | "light" | "dark";

const system = matchMedia("(prefers-color-scheme: dark)");
const stored = <T extends string>(key: string, options: readonly T[]): T => {
  const got = localStorage.getItem(key) as T;
  return options.includes(got) ? got : options[0]!;
};

/** How Hop looks on this device. The colours themselves are in app.css. */
class Theme {
  mode = $state(stored<Mode>("mode", ["system", "light", "dark"]));
  accent = $state(stored<Accent>("accent", accents));

  set(change: { mode?: Mode; accent?: Accent }) {
    Object.assign(this, change);
    localStorage.setItem("mode", this.mode);
    localStorage.setItem("accent", this.accent);
    this.apply();
  }

  apply() {
    const dark = this.mode === "system" ? system.matches : this.mode === "dark";
    const root = document.documentElement;
    root.dataset.accent = this.accent;
    root.dataset.shade = dark ? "dark" : "light";
    void api.appearance(getComputedStyle(root).getPropertyValue("--paper").trim(), dark).catch(() => {});
  }
}

export const theme = new Theme();
system.addEventListener("change", () => theme.apply());
