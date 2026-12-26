function platform(): string {
  if (typeof navigator === "undefined") return "";
  return (navigator as Navigator & { userAgentData?: { platform?: string } }).userAgentData?.platform ?? navigator.platform ?? "";
}

export function isMac(): boolean {
  return /mac/i.test(platform());
}

export function isLinux(): boolean {
  return /^linux/i.test(platform());
}

export function isWindows(): boolean {
  return /^win/i.test(platform());
}

/** Status icon location on desktops with a tray. */
export function trayWord(): "menu bar" | "tray" {
  return isMac() ? "menu bar" : "tray";
}

/** Ctrl on Windows/Linux, Cmd on macOS. */
export function isModKey(e: { ctrlKey: boolean; metaKey: boolean }): boolean {
  return isMac() ? e.metaKey : e.ctrlKey;
}

export function formatBytes(n: number | null | undefined): string {
  if (n == null || !Number.isFinite(n)) return "—";
  if (n < 1024) return `${n} B`;
  const units = ["KB", "MB", "GB", "TB"];
  let v = n / 1024;
  let i = 0;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i++;
  }
  return `${v >= 100 ? v.toFixed(0) : v >= 10 ? v.toFixed(1) : v.toFixed(2)} ${units[i]}`;
}
