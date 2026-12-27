export function bytes(n: number): string {
  if (n >= 1e9) return `${(n / 1e9).toFixed(2)} GB`;
  if (n >= 1e6) return `${(n / 1e6).toFixed(n >= 1e8 ? 0 : 1)} MB`;
  return n >= 1e3 ? `${Math.round(n / 1e3)} KB` : `${Math.round(n)} B`;
}

/** Such as "14:02", "yesterday, 14:02" or "3 May". */
export function when(seconds: number): string {
  if (!seconds) return "never";
  const at = new Date(seconds * 1000);
  const days = Math.round((new Date().setHours(0, 0, 0, 0) - new Date(at).setHours(0, 0, 0, 0)) / 864e5);
  const time = at.toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
  if (days <= 0) return time;
  return days === 1 ? `yesterday, ${time}` : at.toLocaleDateString([], { day: "numeric", month: "short", year: days > 300 ? "numeric" : undefined });
}
