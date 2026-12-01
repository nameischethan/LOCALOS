// Pure formatting helpers (no imports, so they can be unit-tested with plain Node).

const UNITS = ["B", "KB", "MB", "GB", "TB"];

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes < 0) return "—";
  if (bytes < 1024) return `${Math.round(bytes)} B`;
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < UNITS.length - 1) {
    value /= 1024;
    unit += 1;
  }
  return `${value >= 100 ? value.toFixed(0) : value.toFixed(1)} ${UNITS[unit]}`;
}

export function formatSpeed(bytesPerSec: number): string {
  if (!Number.isFinite(bytesPerSec) || bytesPerSec <= 0) return "—";
  return `${formatBytes(bytesPerSec)}/s`;
}

export function formatEta(secs: number | null | undefined): string {
  if (secs === null || secs === undefined || !Number.isFinite(secs) || secs < 0) return "—";
  if (secs < 1) return "under a second";
  if (secs < 60) return `${Math.ceil(secs)}s left`;
  if (secs < 3600) return `${Math.floor(secs / 60)}m ${Math.ceil(secs % 60)}s left`;
  const h = Math.floor(secs / 3600);
  return `${h}h ${Math.floor((secs % 3600) / 60)}m left`;
}

export function percent(done: number, total: number): number {
  if (!total || total <= 0) return 0;
  return Math.max(0, Math.min(100, (done / total) * 100));
}

/** `nowSecs` is injectable so tests are deterministic. */
export function timeAgo(epochSecs: number, nowSecs: number = Math.floor(Date.now() / 1000)): string {
  const diff = Math.max(0, nowSecs - epochSecs);
  if (diff < 10) return "just now";
  if (diff < 60) return `${diff}s ago`;
  if (diff < 3600) return `${Math.floor(diff / 60)}m ago`;
  if (diff < 86400) return `${Math.floor(diff / 3600)}h ago`;
  return `${Math.floor(diff / 86400)}d ago`;
}

export function deviceKindLabel(kind: string): string {
  switch (kind.toLowerCase()) {
    case "macos":
      return "Mac";
    case "windows":
      return "Windows PC";
    case "linux":
      return "Linux PC";
    case "android":
      return "Android phone";
    case "ios":
      return "iPhone / iPad";
    default:
      return "Device";
  }
}

/** Last path segment, for either `/` or `\` separators. */
export function baseName(path: string): string {
  const parts = path.split(/[\\/]/).filter(Boolean);
  return parts.length ? parts[parts.length - 1] : path;
}

/** Joins a relative browsing path safely: "a" + "b" -> "a/b", "" + "b" -> "b". */
export function joinRel(dir: string, name: string): string {
  return dir ? `${dir}/${name}` : name;
}

export function parentRel(dir: string): string {
  const i = dir.lastIndexOf("/");
  return i < 0 ? "" : dir.slice(0, i);
}

export function isValidPort(value: string): boolean {
  if (!/^\d{1,5}$/.test(value)) return false;
  const n = Number(value);
  return n >= 1 && n <= 65535;
}

/** Strict-enough IPv4/IPv6 check for the manual connection form (the backend validates again). */
export function looksLikeIp(value: string): boolean {
  const v = value.trim();
  const v4 = /^(\d{1,3})\.(\d{1,3})\.(\d{1,3})\.(\d{1,3})$/.exec(v);
  if (v4) return v4.slice(1).every((p) => Number(p) <= 255);
  return /^[0-9a-fA-F:]+$/.test(v) && v.includes(":") && v.length >= 2;
}

export function pluralize(n: number, singular: string, plural = `${singular}s`): string {
  return `${n} ${n === 1 ? singular : plural}`;
}
